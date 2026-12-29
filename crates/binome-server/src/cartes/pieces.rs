//! Les documents que les cartes s'échangent (voir `docs/back-end.md` § 5) :
//! des octets nommés par leur empreinte, dans le dossier du projet. Un message
//! n'en porte que la référence. On les dépose au fil de l'eau, on les met en
//! place d'un coup, et ce que plus rien ne cite s'efface.

mod back_end;
pub(crate) mod outils;
pub(crate) mod routes;

use std::collections::HashSet;
use std::fs::File;
use std::io;
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use axum::http::StatusCode;
use binome_core::fichiers::{nettoyer_nom, taille_lisible};
use binome_core::plugins::est_empreinte;
use binome_langue::tr;
use binome_store::pieces::{DOSSIER, relever_empreintes};
use binome_store::{Journal, Store};
use futures_util::{Stream, StreamExt};
use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use tokio::io::AsyncWriteExt;
use tokio::sync::Semaphore;

pub(crate) use back_end::{Garde, servir};

use super::api::Refus;
use crate::code::disque::{self, Ouvert};
use crate::room::Room;

const MIO: u64 = 1 << 20;

/// Un document que rien ne cite s'efface après ce délai : le temps qu'une carte
/// range sa référence.
pub(crate) const DELAI: Duration = Duration::from_secs(24 * 3600);
/// Le même quand l'humain nettoie lui-même (Entretien).
pub(crate) const DELAI_A_LA_MAIN: Duration = Duration::from_secs(3600);
/// Le même quand il n'y a plus de place : le dépôt suivant en a besoin.
const DELAI_PLEIN: Duration = Duration::from_secs(10 * 60);
/// Un dépôt ou une lecture qui n'avance plus est abandonné.
const SILENCE: Duration = Duration::from_secs(60);
/// Au plus autant de dépôts à la fois dans un projet ; les autres attendent.
const DEPOTS: usize = 8;
/// Le début du nom d'un document qui arrive.
const EN_COURS: &str = ".en-cours-";

/// Mettre en place et effacer ne se croisent pas : un document déposé de
/// nouveau ne disparaît pas avec l'ancien.
static POSE: Mutex<()> = Mutex::new(());

/// Ce qu'un projet peut garder.
#[derive(Debug, Clone, Copy)]
struct Bornes {
    document: u64,
    projet: u64,
}

/// Un projet s'exporte avec ses documents : ces bornes tiennent dans celles de
/// l'export (`crate::echange`).
const BORNES: Bornes = Bornes {
    document: 512 * MIO,
    projet: 2048 * MIO,
};

/// La référence d'un document, telle que les messages la portent (type
/// d'échange `document`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Reference {
    pub(crate) document: String,
    pub(crate) nom: String,
    #[serde(rename = "type")]
    pub(crate) sorte: String,
    pub(crate) taille: u64,
}

/// Les dépôts en cours d'un projet.
pub(crate) struct EnCours(Semaphore);

impl Default for EnCours {
    fn default() -> Self {
        Self(Semaphore::new(DEPOTS))
    }
}

fn panne(e: impl std::fmt::Display) -> Refus {
    let texte = tr!("Document impossible à garder : {e}.");
    Refus(StatusCode::INTERNAL_SERVER_ERROR, texte)
}

fn trop_gros(max: u64) -> Refus {
    let texte = tr!("Document trop gros : {} au plus.", taille_lisible(max));
    Refus(StatusCode::PAYLOAD_TOO_LARGE, texte)
}

fn plein(max: u64) -> Refus {
    let texte = tr!(
        "Plus de place pour ce document : les cartes de ce projet s'en servent déjà pour {}. Retire des cartes ou de leur état ceux qui ne servent plus.",
        taille_lisible(max)
    );
    Refus(StatusCode::INSUFFICIENT_STORAGE, texte)
}

fn introuvable() -> Refus {
    let texte = tr!(
        "Document introuvable : il n'est pas dans ce projet, ou plus rien ne le citait et il s'est effacé."
    );
    Refus(StatusCode::NOT_FOUND, texte.into())
}

/// Le type que dit celui qui dépose s'il en est un, sinon celui de son nom.
fn sorte_de(dite: &str, nom: &str) -> String {
    let dite = dite.split(';').next().unwrap_or_default().trim();
    let mot = |m: &str| {
        !m.is_empty()
            && m.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-.+_".contains(&b))
    };
    let juste = dite.len() <= 100 && dite.split_once('/').is_some_and(|(a, b)| mot(a) && mot(b));
    if juste {
        return dite.to_ascii_lowercase();
    }
    let devine = mime_guess::from_path(nom).first_raw();
    devine.unwrap_or("application/octet-stream").into()
}

/// Un fichier du dossier.
struct Piece {
    nom: String,
    taille: u64,
    /// Sa date, en secondes depuis 1970.
    date: i64,
}

/// Les documents d'un projet, sur le disque.
#[derive(Debug, Clone)]
pub(crate) struct Rangement {
    projet: PathBuf,
    bornes: Bornes,
}

impl Rangement {
    pub(crate) fn de(store: &Store, projet: &str) -> Self {
        Self {
            projet: store.root().join(projet),
            bornes: BORNES,
        }
    }

    /// Un document, ouvert, et sa taille.
    pub(crate) fn ouvrir(&self, document: &str) -> Result<(File, u64), Refus> {
        if !est_empreinte(document) {
            return Err(introuvable());
        }
        match disque::ouvrir(&self.projet, &format!("{DOSSIER}/{document}")) {
            Ok(Ouvert::Fichier(f, s)) => Ok((f, s.st_size as u64)),
            Ok(_) => Err(introuvable()),
            Err(e) => Err(panne(e)),
        }
    }

    /// Ce que contient le dossier, dépôts en cours compris ; vide s'il manque.
    fn lister(&self) -> io::Result<(Option<OwnedFd>, Vec<Piece>)> {
        let ici = match disque::ouvrir_dossier(&self.projet, DOSSIER, false) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((None, Vec::new())),
            autre => autre?,
        };
        let mut tous = Vec::new();
        for entree in Dir::read_from(&ici)? {
            let nom = entree?.file_name().to_string_lossy().into_owned();
            // Mis en place ou effacé entre-temps.
            let Ok(s) = rustix::fs::statat(&ici, &nom, AtFlags::SYMLINK_NOFOLLOW) else {
                continue;
            };
            if disque::sorte(&s) == FileType::RegularFile {
                tous.push(Piece {
                    nom,
                    taille: s.st_size as u64,
                    date: s.st_mtime,
                });
            }
        }
        Ok((Some(ici), tous))
    }

    /// La place que prennent les documents.
    pub(crate) fn poids(&self) -> u64 {
        let tous = self.lister().map(|(_, t)| t).unwrap_or_default();
        tous.iter().map(|g| g.taille).sum()
    }

    /// Les documents plus vieux que `delai` que rien ne cite. `citees` n'est
    /// demandé que s'il y en a d'assez vieux ; `None` : on ne sait pas, tout
    /// reste.
    fn lachees(
        &self,
        delai: Duration,
        citees: impl FnOnce() -> Option<HashSet<String>>,
    ) -> (Option<OwnedFd>, Vec<Piece>) {
        let Ok((ici, mut tous)) = self.lister() else {
            return (None, Vec::new());
        };
        let limite = OffsetDateTime::now_utc().unix_timestamp() - delai.as_secs() as i64;
        tous.retain(|g| g.date <= limite);
        if tous.is_empty() {
            return (ici, tous);
        }
        let Some(citees) = citees() else {
            return (ici, Vec::new());
        };
        tous.retain(|g| !citees.contains(&g.nom));
        (ici, tous)
    }

    /// Ce que [`Rangement::nettoyer`] rendrait.
    pub(crate) fn a_rendre(
        &self,
        delai: Duration,
        citees: impl FnOnce() -> Option<HashSet<String>>,
    ) -> u64 {
        let (_, lachees) = self.lachees(delai, citees);
        lachees.iter().map(|g| g.taille).sum()
    }

    /// Efface les documents plus vieux que `delai` que rien ne cite, et les
    /// dépôts restés en plan ; rend la place retrouvée.
    pub(crate) fn nettoyer(
        &self,
        delai: Duration,
        citees: impl FnOnce() -> Option<HashSet<String>>,
    ) -> u64 {
        let (ici, lachees) = self.lachees(delai, citees);
        let Some(ici) = ici else {
            return 0;
        };
        let _pose = POSE.lock().unwrap_or_else(|e| e.into_inner());
        let mut rendus = 0;
        for g in lachees {
            // Déposé de nouveau pendant qu'on cherchait qui le cite : il reste.
            let date = rustix::fs::statat(&ici, &g.nom, AtFlags::SYMLINK_NOFOLLOW);
            if date.is_ok_and(|s| s.st_mtime == g.date)
                && rustix::fs::unlinkat(&ici, &g.nom, AtFlags::empty()).is_ok()
            {
                rendus += g.taille;
            }
        }
        rendus
    }

    /// Y a-t-il la place de `taille` octets de plus ? `sauf` : un fichier qui
    /// ne compte pas.
    fn tient(&self, taille: u64, sauf: &[&str]) -> io::Result<bool> {
        let (_, tous) = self.lister()?;
        let autres = tous.iter().filter(|g| !sauf.contains(&g.nom.as_str()));
        let pris: u64 = autres.map(|g| g.taille).sum();
        Ok(pris.saturating_add(taille) <= self.bornes.projet)
    }

    /// Un dépôt qui commence.
    fn commencer(&self) -> io::Result<Depot> {
        let ici = disque::ouvrir_dossier(&self.projet, DOSSIER, true)?;
        let temporaire = format!("{EN_COURS}{}", binome_core::new_id());
        let options = OFlags::from_iter([
            OFlags::WRONLY,
            OFlags::CREATE,
            OFlags::EXCL,
            OFlags::CLOEXEC,
        ]);
        let f = rustix::fs::openat(&ici, &temporaire, options, Mode::from_raw_mode(0o600))?;
        Ok(Depot {
            ici,
            temporaire,
            fichier: tokio::fs::File::from_std(File::from(f)),
            calcul: Sha256::new(),
            taille: 0,
        })
    }

    /// Reçoit un document au fil de l'eau. `annoncee` : la taille dite d'avance.
    async fn recevoir<S, O, E>(
        &self,
        annoncee: Option<u64>,
        flux: &mut S,
    ) -> Result<(String, u64), Refus>
    where
        S: Stream<Item = Result<O, E>> + Unpin,
        O: AsRef<[u8]>,
        E: std::fmt::Display,
    {
        let interrompu = |pourquoi: &str| {
            let texte = tr!("Dépôt interrompu : {pourquoi}.");
            Refus(StatusCode::BAD_REQUEST, texte)
        };
        let max = self.bornes.document;
        let mut depot = self.commencer().map_err(panne)?;
        loop {
            let suite = tokio::time::timeout(SILENCE, flux.next()).await;
            let Some(morceau) = suite.map_err(|_| interrompu(tr!("plus rien n'arrive")))? else {
                break;
            };
            let morceau = morceau.map_err(|e| interrompu(&e.to_string()))?;
            depot.taille += morceau.as_ref().len() as u64;
            if depot.taille > max {
                return Err(trop_gros(max));
            }
            depot.calcul.update(morceau.as_ref());
            let ecrit = depot.fichier.write_all(morceau.as_ref()).await;
            ecrit.map_err(panne)?;
        }
        if annoncee.is_some_and(|a| a != depot.taille) {
            return Err(interrompu(tr!("il manque des octets")));
        }
        self.poser(depot).await
    }

    /// Met un dépôt fini en place, sous son empreinte.
    async fn poser(&self, mut depot: Depot) -> Result<(String, u64), Refus> {
        // Sur le disque avant d'avoir un nom : une panne de courant ne laisse pas
        // un document vide sous l'empreinte d'un autre.
        depot.fichier.flush().await.map_err(panne)?;
        depot.fichier.sync_data().await.map_err(panne)?;
        let calcul = std::mem::take(&mut depot.calcul).finalize();
        let document: String = calcul.iter().map(|o| format!("{o:02x}")).collect();
        let _pose = POSE.lock().unwrap_or_else(|e| e.into_inner());
        let siens = [depot.temporaire.as_str(), &document];
        if !self.tient(depot.taille, &siens).map_err(panne)? {
            return Err(plein(self.bornes.projet));
        }
        // Déjà là : le même contenu, avec une date neuve.
        rustix::fs::renameat(&depot.ici, &depot.temporaire, &depot.ici, &document)
            .map_err(panne)?;
        Ok((document, depot.taille))
    }
}

/// Un document qui arrive ; ce qui n'est pas mis en place disparaît avec lui.
struct Depot {
    ici: OwnedFd,
    temporaire: String,
    fichier: tokio::fs::File,
    calcul: Sha256,
    taille: u64,
}

impl Drop for Depot {
    fn drop(&mut self) {
        // Mis en place, il n'a plus ce nom : il n'y a rien à effacer.
        let _ = rustix::fs::unlinkat(&self.ici, &self.temporaire, AtFlags::empty());
    }
}

/// Les empreintes que cite un projet : son document, et ce que garde son
/// journal.
fn relever(document: &serde_json::Value, journal: &Journal) -> Option<HashSet<String>> {
    let mut vues = HashSet::new();
    relever_empreintes(&document.to_string(), &mut vues);
    journal.relever_empreintes(&mut vues).ok()?;
    Some(vues)
}

fn valeur(doc: &binome_core::loro::LoroDoc) -> Option<serde_json::Value> {
    serde_json::to_value(doc.get_deep_value()).ok()
}

/// Les empreintes que cite un projet fermé ; `None` : il est illisible.
pub(crate) fn citees_sur_le_disque(store: &Store, projet: &str) -> Option<HashSet<String>> {
    let document = valeur(&store.load_doc(projet).ok()?)?;
    relever(&document, &store.journal(projet).ok()?)
}

impl Room {
    pub(crate) fn rangement(&self) -> Rangement {
        Rangement::de(self.chat().store(), &self.id)
    }

    /// Les empreintes que cite le projet ouvert, derniers événements du bus
    /// compris.
    pub(crate) fn pieces_citees(&self) -> Option<HashSet<String>> {
        let document = self.read(valeur)?;
        let mut vues = relever(&document, &self.journal())?;
        let bus = self.bus.lock().unwrap();
        for e in bus.lire(None, None, usize::MAX) {
            relever_empreintes(&e.donnees.to_string(), &mut vues);
        }
        Some(vues)
    }

    /// Efface les documents que plus rien ne cite.
    pub(crate) fn nettoyer_pieces(&self, delai: Duration) -> u64 {
        if self.lecture_seule() {
            return 0;
        }
        self.rangement().nettoyer(delai, || self.pieces_citees())
    }

    /// Garde un document et rend sa référence. Un projet plein se nettoie
    /// d'abord.
    pub(crate) async fn deposer_piece<S, O, E>(
        &self,
        (nom, sorte): (&str, &str),
        annoncee: Option<u64>,
        flux: &mut S,
    ) -> Result<Reference, Refus>
    where
        S: Stream<Item = Result<O, E>> + Unpin,
        O: AsRef<[u8]>,
        E: std::fmt::Display,
    {
        if self.lecture_seule() || self.chat().is_archived() {
            let texte = tr!("Le projet est en lecture seule : rien n'y est déposé.");
            return Err(Refus(StatusCode::FORBIDDEN, texte.into()));
        }
        let rangement = self.rangement();
        let prevue = annoncee.unwrap_or(0);
        if prevue > rangement.bornes.document {
            return Err(trop_gros(rangement.bornes.document));
        }
        let _place = self.depots.0.acquire().await.map_err(panne)?;
        if !rangement.tient(prevue, &[]).map_err(panne)? {
            // Qui les cite se cherche dans tout le projet : à part.
            if let Some(room) = self.me.upgrade() {
                let nettoyer = move || room.nettoyer_pieces(DELAI_PLEIN);
                let _ = tokio::task::spawn_blocking(nettoyer).await;
            }
            if !rangement.tient(prevue, &[]).map_err(panne)? {
                return Err(plein(rangement.bornes.projet));
            }
        }
        let (document, taille) = rangement.recevoir(annoncee, flux).await?;
        let nom = nettoyer_nom(nom);
        Ok(Reference {
            document,
            sorte: sorte_de(sorte, &nom),
            nom,
            taille,
        })
    }
}

#[cfg(test)]
mod tests;
