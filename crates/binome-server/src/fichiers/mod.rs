//! Les fichiers du dossier de travail et des dossiers supplémentaires, vus
//! d'une carte (voir `docs/cartes.md`, § 14) : chaque chemin est normalisé
//! (`canonicalize`) puis vérifié dans sa racine, pour qu'un lien symbolique
//! ou un détour ne mène jamais dehors. Le module ne sait rien des cartes :
//! la gestion du code (chantier 7) s'en servira aussi.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use binome_core::fichiers::{self, Chemin, Motif, Racine};
use futures_util::{Stream, StreamExt};
use tokio::io::AsyncWriteExt;

/// Au plus 1000 fichiers dans une liste.
pub(crate) const MAX_LISTE: usize = 1000;
/// Au plus 100 000 entrées parcourues pour une liste.
const MAX_PARCOURS: usize = 100_000;
/// Profondeur maximale d'un parcours.
const MAX_PROFONDEUR: usize = 32;

/// Un dossier partagé : son nom, son vrai chemin, et s'il est en écriture.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Dossier {
    nom: String,
    chemin: PathBuf,
    ecriture: bool,
}

/// Les racines qu'une carte voit : le dossier de travail (en écriture) et
/// des dossiers supplémentaires, tous normalisés.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Racines {
    travail: PathBuf,
    dossiers: Vec<Dossier>,
}

/// Ce qu'on rend d'un fichier lu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Contenu {
    Texte(String),
    Binaire(Vec<u8>),
    /// Au-delà du seuil : la carte le lit par une adresse.
    Gros {
        taille: u64,
        texte: bool,
    },
}

/// Pourquoi un dépôt a échoué.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Depot {
    /// Plus gros que la limite (en octets).
    TropGros(u64),
    Erreur(String),
}

impl Depot {
    pub(crate) fn texte(&self) -> String {
        match self {
            Depot::TropGros(max) => format!(
                "Fichier trop gros : {} au plus.",
                fichiers::taille_lisible(*max)
            ),
            Depot::Erreur(e) => e.clone(),
        }
    }
}

fn hors(chemin: &Chemin) -> String {
    format!(
        "« {} » mène hors du dossier de travail et des dossiers supplémentaires : refusé.",
        chemin.texte()
    )
}

impl Racines {
    /// Le dossier de travail (créé s'il n'existe pas encore) et les dossiers
    /// `(nom, chemin, écriture)` ; un dossier qui n'existe plus est laissé de
    /// côté.
    pub(crate) fn nouvelles(
        travail: &Path,
        dossiers: &[(String, PathBuf, bool)],
    ) -> Result<Racines, String> {
        let erreur = |e: std::io::Error| format!("Dossier de travail inutilisable : {e}.");
        std::fs::create_dir_all(travail).map_err(erreur)?;
        let travail = travail.canonicalize().map_err(erreur)?;
        let dossiers = dossiers
            .iter()
            .filter_map(|(nom, chemin, ecriture)| {
                let chemin = chemin.canonicalize().ok().filter(|c| c.is_dir())?;
                Some(Dossier {
                    nom: nom.clone(),
                    chemin,
                    ecriture: *ecriture,
                })
            })
            .collect();
        Ok(Racines { travail, dossiers })
    }

    /// Les mêmes, vues d'une copie du dossier de travail : les autres dossiers
    /// n'y sont plus qu'en lecture. La copie se fait avant, jamais ici.
    pub(crate) fn en_copie(mut self, copie: &Path) -> Result<Racines, String> {
        self.travail = copie
            .canonicalize()
            .map_err(|_| "Ta copie de travail n'est pas prête.".to_string())?;
        for d in &mut self.dossiers {
            d.ecriture = false;
        }
        Ok(self)
    }

    pub(crate) fn travail(&self) -> &Path {
        &self.travail
    }

    /// Toutes les racines : la leur, leur vrai dossier, et si elles sont en
    /// écriture.
    pub(crate) fn toutes(&self) -> Vec<(Racine, &Path, bool)> {
        std::iter::once((Racine::Travail, self.travail.as_path(), true))
            .chain(self.dossiers.iter().map(|d| {
                let racine = Racine::Dossier(d.nom.clone());
                (racine, d.chemin.as_path(), d.ecriture)
            }))
            .collect()
    }

    /// Le vrai dossier d'une racine, et s'il est en écriture.
    pub(crate) fn racine(&self, racine: &Racine) -> Result<(&Path, bool), String> {
        match racine {
            Racine::Travail => Ok((&self.travail, true)),
            Racine::Dossier(nom) => self
                .dossiers
                .iter()
                .find(|d| &d.nom == nom)
                .map(|d| (d.chemin.as_path(), d.ecriture))
                .ok_or_else(|| {
                    format!(
                        "Dossier supplémentaire inconnu, ou que cette carte ne voit pas : « {nom} »."
                    )
                }),
        }
    }

    /// Le vrai chemin d'un fichier à lire : il existe, c'est un fichier, et
    /// il est dans sa racine une fois les liens résolus.
    pub(crate) fn lire_chemin(&self, chemin: &Chemin) -> Result<PathBuf, String> {
        let (racine, _) = self.racine(&chemin.racine)?;
        let brut = racine.join(&chemin.relatif);
        if brut.symlink_metadata().is_err() {
            return Err(format!("Fichier introuvable : « {} ».", chemin.texte()));
        }
        let reel = brut.canonicalize().map_err(|_| hors(chemin))?;
        if !reel.starts_with(racine) {
            return Err(hors(chemin));
        }
        if !reel.is_file() {
            return Err(format!("« {} » n'est pas un fichier.", chemin.texte()));
        }
        Ok(reel)
    }

    /// La racine du chemin est-elle connue et en écriture ? (Rien n'est créé.)
    pub(crate) fn verifier_ecriture(&self, chemin: &Chemin) -> Result<(), String> {
        match (self.racine(&chemin.racine)?, &chemin.racine) {
            ((_, false), Racine::Dossier(nom)) => Err(format!(
                "Le dossier « {nom} » est en lecture seule : on n'y écrit pas."
            )),
            _ => Ok(()),
        }
    }

    /// Le dossier `relatif` d'une racine en écriture, créé au besoin : le
    /// plus profond de ses parents qui existe est vérifié avant que rien ne
    /// soit créé, et ce qui manque ne peut pas être un lien.
    fn dossier_ecriture(&self, chemin: &Chemin, morceaux: &[&str]) -> Result<PathBuf, String> {
        self.verifier_ecriture(chemin)?;
        let (racine, _) = self.racine(&chemin.racine)?;
        let mut existant = racine.to_path_buf();
        let mut reste: &[&str] = morceaux;
        while let Some((premier, suite)) = reste.split_first() {
            let suivant = existant.join(premier);
            if suivant.symlink_metadata().is_err() {
                break;
            }
            existant = suivant;
            reste = suite;
        }
        let reel = existant.canonicalize().map_err(|_| hors(chemin))?;
        if !reel.starts_with(racine) {
            return Err(hors(chemin));
        }
        if !reel.is_dir() {
            return Err(format!(
                "« {} » : un des dossiers du chemin est un fichier.",
                chemin.texte()
            ));
        }
        let dossier = reste.iter().fold(reel, |d, m| d.join(m));
        std::fs::create_dir_all(&dossier).map_err(|e| {
            format!(
                "Dossier impossible à créer pour « {} » : {e}.",
                chemin.texte()
            )
        })?;
        Ok(dossier)
    }

    /// Le vrai chemin d'un fichier à écrire (ses dossiers sont créés) : dans
    /// une racine en écriture, et un fichier existant y reste une fois les
    /// liens résolus.
    pub(crate) fn chemin_ecriture(&self, chemin: &Chemin) -> Result<PathBuf, String> {
        let morceaux: Vec<&str> = chemin.relatif.split('/').collect();
        let (nom, parents) = morceaux.split_last().expect("un chemin a un nom");
        let (racine, _) = self.racine(&chemin.racine)?;
        let dossier = self.dossier_ecriture(chemin, parents)?;
        let cible = dossier.join(nom);
        if cible.symlink_metadata().is_ok() {
            let reel = cible.canonicalize().map_err(|_| hors(chemin))?;
            if !reel.starts_with(racine) {
                return Err(hors(chemin));
            }
            if reel.is_dir() {
                return Err(format!("« {} » est un dossier.", chemin.texte()));
            }
        }
        Ok(cible)
    }

    /// Les fichiers qui suivent `motif` et que `permis` accepte, avec leur
    /// taille, triés par chemin ; 1000 au plus.
    pub(crate) fn lister(
        &self,
        motif: &Motif,
        permis: &dyn Fn(&Chemin) -> bool,
    ) -> Vec<(Chemin, u64)> {
        self.lister_au_plus(motif, permis, MAX_LISTE)
    }

    pub(crate) fn lister_au_plus(
        &self,
        motif: &Motif,
        permis: &dyn Fn(&Chemin) -> bool,
        max: usize,
    ) -> Vec<(Chemin, u64)> {
        let Ok((racine, _)) = self.racine(motif.racine()) else {
            return Vec::new();
        };
        let base = racine.join(motif.base());
        // La base elle-même doit rester dedans (elle peut être un lien).
        if !base.canonicalize().is_ok_and(|b| b.starts_with(racine)) {
            return Vec::new();
        }
        let profondeur = if motif.recursif() { MAX_PROFONDEUR } else { 1 };
        let mut out: Vec<(Chemin, u64)> = walkdir::WalkDir::new(&base)
            .min_depth(1)
            .max_depth(profondeur)
            .follow_links(false)
            .sort_by_file_name()
            .into_iter()
            .take(MAX_PARCOURS)
            .filter_map(Result::ok)
            .filter_map(|e| {
                let relatif = e.path().strip_prefix(racine).ok()?.to_str()?.to_string();
                let chemin = Chemin {
                    racine: motif.racine().clone(),
                    relatif,
                };
                if !motif.correspond(&chemin) || !permis(&chemin) {
                    return None;
                }
                let reel = e.path().canonicalize().ok()?;
                let meta = reel.metadata().ok()?;
                (reel.starts_with(racine) && meta.is_file()).then_some((chemin, meta.len()))
            })
            .take(max)
            .collect();
        out.sort();
        out
    }

    /// Les chemins, vus d'une carte, d'un fichier du disque qui a changé :
    /// un par racine qui le contient (aucun s'il est dehors).
    pub(crate) fn chemins_de(&self, absolu: &Path) -> Vec<Chemin> {
        let travail = (Racine::Travail, self.travail.as_path());
        let dossiers = self
            .dossiers
            .iter()
            .map(|d| (Racine::Dossier(d.nom.clone()), d.chemin.as_path()));
        std::iter::once(travail)
            .chain(dossiers)
            .filter_map(|(racine, chemin)| {
                let relatif = absolu.strip_prefix(chemin).ok()?.to_str()?;
                (!relatif.is_empty()).then(|| Chemin {
                    racine,
                    relatif: relatif.to_string(),
                })
            })
            .collect()
    }

    /// Le dossier à surveiller pour un motif, et s'il faut y descendre : sa
    /// base, ou, si elle n'existe pas encore, le plus proche parent qui
    /// existe (sans descendre : on la verra naître). `None` : racine inconnue.
    pub(crate) fn a_surveiller(&self, motif: &Motif) -> Option<(PathBuf, bool)> {
        let (racine, _) = self.racine(motif.racine()).ok()?;
        let base = motif.base();
        let morceaux: Vec<&str> = base.split('/').filter(|m| !m.is_empty()).collect();
        let complet = morceaux.iter().fold(racine.to_path_buf(), |d, m| d.join(m));
        if complet.is_dir() {
            return Some((complet, motif.recursif()));
        }
        let parent = morceaux
            .iter()
            .scan(racine.to_path_buf(), |d, m| {
                *d = d.join(m);
                Some(d.clone())
            })
            .take_while(|d| d.is_dir())
            .last()
            .unwrap_or_else(|| racine.to_path_buf());
        Some((parent, false))
    }
}

/// Lit un fichier : son texte, ses octets, ou, au-delà de `seuil` octets,
/// sa taille et s'il est du texte (d'après son début).
pub(crate) fn lire_contenu(chemin: &Path, seuil: u64) -> Result<Contenu, String> {
    let erreur = |e: std::io::Error| format!("Lecture impossible : {e}.");
    let taille = chemin.metadata().map_err(erreur)?.len();
    if taille > seuil {
        use std::io::Read;
        let mut debut = Vec::new();
        std::fs::File::open(chemin)
            .map_err(erreur)?
            .take(fichiers::DEBUT_TEXTE as u64)
            .read_to_end(&mut debut)
            .map_err(erreur)?;
        return Ok(Contenu::Gros {
            taille,
            texte: fichiers::est_texte(&debut),
        });
    }
    let octets = std::fs::read(chemin).map_err(erreur)?;
    if !fichiers::est_texte(&octets) {
        return Ok(Contenu::Binaire(octets));
    }
    Ok(match String::from_utf8(octets) {
        Ok(t) => Contenu::Texte(t),
        Err(e) => Contenu::Binaire(e.into_bytes()),
    })
}

/// Copie un fichier reçu (`morceaux`) dans `sous_dossier` du dossier de
/// travail, sous `nom` ou, s'il est pris, `nom (2)`… ; au plus `max` octets.
/// Rend son chemin. En cas d'échec, rien ne reste.
pub(crate) async fn deposer<S, E>(
    racines: &Racines,
    sous_dossier: &str,
    nom: &str,
    morceaux: S,
    max: u64,
) -> Result<Chemin, Depot>
where
    S: Stream<Item = Result<axum::body::Bytes, E>> + Unpin,
    E: std::fmt::Display,
{
    let erreur = |e: String| Depot::Erreur(e);
    let dossier_chemin = Chemin::lire(sous_dossier).map_err(erreur)?;
    if dossier_chemin.racine != Racine::Travail {
        return Err(erreur(
            "Le dossier des fichiers déposés est dans le dossier de travail.".into(),
        ));
    }
    let morceaux_dossier: Vec<&str> = dossier_chemin.relatif.split('/').collect();
    let dossier = racines
        .dossier_ecriture(&dossier_chemin, &morceaux_dossier)
        .map_err(erreur)?;
    let nom = fichiers::nettoyer_nom(nom);
    let (nom, mut fichier) = ouvrir_libre(&dossier, &nom).await.map_err(erreur)?;
    let cible = dossier.join(&nom);
    let resultat = copier(&mut fichier, morceaux, max).await;
    drop(fichier);
    if let Err(e) = resultat {
        let _ = tokio::fs::remove_file(&cible).await;
        return Err(e);
    }
    Ok(Chemin {
        racine: Racine::Travail,
        relatif: format!("{}/{nom}", dossier_chemin.relatif),
    })
}

/// Crée, dans `dossier`, le premier nom libre parmi `nom`, `nom (2)`… ;
/// une autre erreur qu'un nom pris arrête tout de suite.
async fn ouvrir_libre(dossier: &Path, nom: &str) -> Result<(String, tokio::fs::File), String> {
    for candidat in fichiers::candidats(nom) {
        match tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dossier.join(&candidat))
            .await
        {
            Ok(f) => return Ok((candidat, f)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Copie impossible : {e}.")),
        }
    }
    Err(format!("Trop de fichiers s'appellent « {nom} »."))
}

async fn copier<S, E>(fichier: &mut tokio::fs::File, mut morceaux: S, max: u64) -> Result<(), Depot>
where
    S: Stream<Item = Result<axum::body::Bytes, E>> + Unpin,
    E: std::fmt::Display,
{
    let mut ecrits: u64 = 0;
    while let Some(morceau) = morceaux.next().await {
        let morceau = morceau.map_err(|e| Depot::Erreur(format!("Copie interrompue : {e}.")))?;
        ecrits += morceau.len() as u64;
        if ecrits > max {
            return Err(Depot::TropGros(max));
        }
        fichier
            .write_all(&morceau)
            .await
            .map_err(|e| Depot::Erreur(format!("Copie impossible : {e}.")))?;
    }
    fichier
        .flush()
        .await
        .map_err(|e| Depot::Erreur(format!("Copie impossible : {e}.")))
}

#[cfg(test)]
mod tests;
