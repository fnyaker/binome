//! Le fil qui tient l'index d'un projet : il attend un changement, laisse la
//! rafale finir, range ce qui a changé, puis calcule le sens des passages
//! neufs. Il travaille par petits tours : entre deux, il voit que le projet se
//! ferme, prend ce qui vient de changer et dit où il en est.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use binome_connaissances::index::{Compte, Erreur, Index, Source};
use binome_core::fichiers::{Chemin, Motif, Racine};
use binome_core::memoire::{self, Souvenir};
use binome_core::protocol::ServerMsg;
use binome_store::coffre::Masque;
use binome_store::settings::{Knowledge, KnowledgeModel};
use tokio::runtime::Handle;

use super::fichiers::{self as lecture, ALire, Lecture};
use super::sens::Modele;
use super::sources::{self, Brut, Donnees};
use super::{Ecarte, Etat, Fichiers, Partage, Signal, Vu, signal_fichiers, verrou};
use crate::code::arbre;
use crate::code::disque::{self, Ouvert};
use crate::room::{ENGINE_CONN, Room};

/// Une rafale de changements se range d'un coup.
const CALME: Duration = Duration::from_millis(250);
/// La durée d'un tour de lecture.
const TOUR: Duration = Duration::from_millis(300);
/// Celle d'un tour de calcul : plus long, les fils s'y attendent moins.
const TOUR_SENS: Duration = Duration::from_secs(2);
/// L'état se dit une fois par seconde au plus.
const ANNONCE: Duration = Duration::from_secs(1);
/// Après un échec (disque plein, coffre fermé), le fil réessaie.
const REPRISE: Duration = Duration::from_secs(30);
/// Au plus autant de passages dans un index.
const MAX_PASSAGES: u64 = 200_000;
/// Les derniers messages, relus quand le fil change.
const MESSAGES_RELUS: usize = 200;
/// Passages dont le sens se calcule d'affilée.
const LOT: usize = 16;
/// Tâche de fond : le reste de l'ordinateur passe d'abord.
const POLITESSE: i32 = 15;

/// Baisse la priorité de ce fil (sous Linux, chacun a la sienne).
pub(super) fn passer_apres_les_autres() {
    #[cfg(target_os = "linux")]
    let _ = rustix::process::setpriority_process(None, POLITESSE);
}

/// `souvenirs` : la mémoire à l'ouverture ; ce qui en diffère s'annonce.
pub(super) fn lancer(partage: Arc<Partage>, salle: Weak<Room>, souvenirs: Vec<Souvenir>) {
    let rt = Handle::try_current().ok();
    let fil = std::thread::Builder::new().name("binome-index".into());
    let lance = fil.spawn(move || {
        passer_apres_les_autres();
        // La surveillance du disque se règle depuis ce fil.
        let _ici = rt.as_ref().map(Handle::enter);
        let mut o = Ouvrier {
            rt: rt.clone(),
            souvenirs,
            ..Default::default()
        };
        while let Some(room) = o.attendre(&partage, &salle) {
            let tour = catch_unwind(AssertUnwindSafe(|| o.tour(&partage, &room)));
            if tour.is_err() {
                o.rate(&partage, "l'index s'est arrêté sur une erreur".into());
            }
            o.annoncer(&partage, &room);
        }
    });
    if let Err(e) = lance {
        tracing::warn!("index des connaissances : {e}");
    }
}

/// Ce qui, en changeant, demande de tout relire.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reglages {
    motifs: Vec<String>,
    racines: Vec<(Racine, PathBuf)>,
}

#[derive(Default)]
struct Ouvrier {
    rt: Option<Handle>,
    a_faire: Signal,
    reglages: Option<Reglages>,
    motifs: Vec<Motif>,
    masque: Option<Arc<Masque>>,
    /// L'empreinte de chaque texte du document et du fil déjà rangé.
    connus: HashMap<String, u64>,
    /// Les fichiers de l'index, et ce qu'on en a noté.
    fiches: BTreeMap<String, Donnees>,
    /// Les fichiers qui restent à lire.
    file: BTreeSet<String>,
    /// Ce que le dernier parcours a laissé de côté sans le lire.
    laisses: BTreeMap<&'static str, u64>,
    souvenirs: Vec<Souvenir>,
    memoire_changee: bool,
    dit: Option<(Etat, Instant)>,
    /// Il reste des vecteurs à calculer.
    calcule: bool,
    /// Le modèle ne marche pas : il ne se recharge pas à chaque tour.
    modele_casse: Option<(PathBuf, String)>,
    reprise: Option<Instant>,
    /// L'index est à effacer avant de s'en resservir.
    abime: bool,
}

fn empreinte(b: &Brut) -> u64 {
    let mut h = DefaultHasher::new();
    (&b.titre, &b.texte, &b.portee, b.donnees.texte()).hash(&mut h);
    h.finish()
}

/// Un index à `compte` passages en reçoit-il `neufs` de plus ?
fn tient(compte: u64, neufs: usize, max: u64) -> bool {
    compte + neufs as u64 <= max
}

impl Ouvrier {
    /// Attend du travail ; `None` : le projet est fermé.
    fn attendre(&mut self, p: &Partage, salle: &Weak<Room>) -> Option<Arc<Room>> {
        let occupe = !self.file.is_empty() || self.calcule;
        let annonce = self.dit.as_ref().and_then(|(etat, quand)| {
            let a_dire = self.memoire_changee || *etat != p.etat();
            a_dire.then(|| *quand + ANNONCE)
        });
        let echeance = if occupe {
            Some(Instant::now())
        } else {
            [annonce, self.reprise].into_iter().flatten().min()
        };
        let signal = p.attendre(echeance);
        if !occupe && signal != Signal::default() {
            p.souffler(CALME);
        }
        self.a_faire.ajouter(signal);
        self.a_faire.ajouter(p.attendre(Some(Instant::now())));
        if p.est_ferme() {
            return None;
        }
        salle.upgrade()
    }

    fn annoncer(&mut self, p: &Partage, room: &Room) {
        let etat = p.etat();
        let change = match &self.dit {
            None => true,
            Some((dit, quand)) => {
                (self.memoire_changee || *dit != etat) && quand.elapsed() >= ANNONCE
            }
        };
        if !change || p.est_ferme() {
            return;
        }
        let msg = ServerMsg::Connaissances {
            etat: serde_json::to_value(&etat).unwrap_or_default(),
            memoire: std::mem::take(&mut self.memoire_changee),
        };
        room.broadcast_json(ENGINE_CONN, &msg);
        self.dit = Some((etat, Instant::now()));
    }

    /// Un échec : tout se relira, depuis un index vide, un peu plus tard.
    fn rate(&mut self, p: &Partage, pourquoi: String) {
        tracing::warn!("index des connaissances : {pourquoi}");
        self.oublier();
        *verrou(&p.index) = None;
        self.a_faire = Signal::tout();
        self.abime = true;
        self.attendre_avant_de_reprendre(p, pourquoi);
    }

    fn attendre_avant_de_reprendre(&mut self, p: &Partage, pourquoi: String) {
        self.reprise = Some(Instant::now() + REPRISE);
        // Seule une nouvelle demande, ou un nouveau réglage, presse la suite.
        self.abime |= std::mem::take(&mut self.a_faire.refaire);
        self.a_faire.reglages = false;
        *verrou(&p.vu) = Vu {
            erreur: Some(pourquoi),
            ..Default::default()
        };
    }

    /// L'index est vide ou va l'être : plus rien n'est connu.
    fn oublier(&mut self) {
        self.connus.clear();
        self.fiches.clear();
        self.file.clear();
        self.laisses.clear();
        self.calcule = false;
        self.reglages = None;
        self.masque = None;
    }

    fn tour(&mut self, p: &Arc<Partage>, room: &Room) {
        if self.a_faire.document {
            let lus = room.read(memoire::souvenirs);
            self.memoire_changee |= lus != self.souvenirs;
            self.souvenirs = lus;
        }
        // Un échec récent : on attend, sauf si l'humain y a fait quelque chose.
        if let Some(reprise) = self.reprise {
            let insiste = self.a_faire.refaire || self.a_faire.reglages;
            if Instant::now() < reprise && !insiste {
                return;
            }
            self.reprise = None;
        }
        match self.ranger(p, room) {
            Ok(()) => {}
            Err(e) => self.rate(p, e.to_string()),
        }
    }

    fn ranger(&mut self, p: &Arc<Partage>, room: &Room) -> Result<(), Erreur> {
        let chat = room.chat();
        let Some(effectif) = chat.effective_project() else {
            return Ok(());
        };
        let Ok(dossier) = chat.store().dossier_connaissances(&room.id) else {
            return Ok(());
        };
        if effectif.knowledge == Knowledge::Off {
            chat.code().suivre(None);
            let mut index = verrou(&p.index);
            if !p.est_ferme() {
                *index = None;
                let _ = std::fs::remove_dir_all(&dossier);
                self.oublier();
                self.a_faire = Signal::default();
                *verrou(&p.vu) = Vu {
                    pret: true,
                    eteint: true,
                    ..Default::default()
                };
            }
            return Ok(());
        }
        // Ce que le coffre garde se masque avant d'entrer dans l'index.
        if let Some(rt) = &self.rt {
            rt.block_on(chat.ensure_masque());
        }
        if self.rt.is_some() && !chat.masque_pret() {
            let pourquoi =
                "les secrets du projet ne se lisent pas : l'index attend de pouvoir les masquer";
            self.attendre_avant_de_reprendre(p, pourquoi.into());
            return Ok(());
        }
        let mut signal = std::mem::take(&mut self.a_faire);
        let racines = {
            let mut index = verrou(&p.index);
            // Lire les racines crée le dossier de travail d'un projet neuf.
            if p.est_ferme() {
                return Ok(());
            }
            let racines = room.racines_de(None).map_err(std::io::Error::other)?;
            if signal.refaire || self.abime {
                *index = None;
                let _ = std::fs::remove_dir_all(&dossier);
            }
            if index.is_none() {
                self.oublier();
                self.abime = false;
                let neuf = Index::ouvrir(&dossier)?;
                for (cle, d) in neuf.sources(sources::FICHIER)? {
                    if let Some(chemin) = cle.strip_prefix("fichier:") {
                        self.fiches.insert(chemin.into(), Donnees::lire(&d));
                    }
                }
                *index = Some(neuf);
                signal = Signal::tout();
                *verrou(&p.vu) = Vu::default();
            }
            racines
        };
        if signal.reglages {
            self.modele_casse = None;
        }
        // Un secret de plus à masquer : même ce qui n'a pas changé se relit.
        let masque = chat.masque();
        let forcer = self.masque.as_ref().is_some_and(|m| *m != masque);
        if forcer {
            self.connus.clear();
            signal = Signal::tout();
        }
        self.masque = Some(Arc::clone(&masque));
        let reglages = Reglages {
            motifs: effectif.knowledge_exclude.clone(),
            racines: racines
                .toutes()
                .into_iter()
                .map(|(r, d, _)| (r, d.to_path_buf()))
                .collect(),
        };
        if self.reglages.as_ref() != Some(&reglages) {
            let motifs = reglages.motifs.iter();
            self.motifs = motifs.filter_map(|m| Motif::lire(m).ok()).collect();
            self.reglages = Some(reglages);
            signal.fichiers = Fichiers::Tout;
        }
        let suivi = Arc::downgrade(p);
        chat.code().suivre(Some(Arc::new(move |lesquels| {
            if let Some(p) = suivi.upgrade() {
                p.signaler(signal_fichiers(lesquels));
            }
        })));

        if signal.document {
            let bruts = room.read(sources::du_document);
            let genres = [sources::CARTE, sources::DOCUMENT, sources::MEMOIRE];
            self.ranger_textes(p, &bruts, &genres, &masque)?;
        }
        if signal.messages {
            let premier = !self.connus.keys().any(|c| c.starts_with("message:"));
            let combien = if premier {
                i64::MAX as usize
            } else {
                MESSAGES_RELUS
            };
            let lus = room.journal().recent_messages(combien);
            let bruts: Vec<Brut> = lus
                .unwrap_or_default()
                .iter()
                .filter_map(sources::du_message)
                .collect();
            self.ranger_textes(p, &bruts, &[], &masque)?;
        }
        match std::mem::take(&mut signal.fichiers) {
            Fichiers::Rien => {}
            Fichiers::Ceux(lesquels) => self.reperer(p, lesquels)?,
            Fichiers::Tout => self.parcourir(p, forcer)?,
        }
        self.lire(p, room, &masque)?;
        let sans_modele = effectif.knowledge_model == KnowledgeModel::Off;
        if self.file.is_empty() {
            self.calculer(p, sans_modele)?;
        }
        self.constater(p, sans_modele)
    }

    /// Fait `f` avec l'index, sauf si le projet s'est fermé.
    fn avec<T: Default>(
        &self,
        p: &Partage,
        f: impl FnOnce(&Index) -> Result<T, Erreur>,
    ) -> Result<T, Erreur> {
        let index = verrou(&p.index);
        match index.as_ref().filter(|_| !p.est_ferme()) {
            Some(i) => f(i),
            None => Ok(T::default()),
        }
    }

    /// Range les textes qui ont changé ; ceux de `genres` qui n'y sont plus
    /// s'en vont.
    fn ranger_textes(
        &mut self,
        p: &Partage,
        bruts: &[Brut],
        genres: &[&str],
        masque: &Masque,
    ) -> Result<(), Erreur> {
        for b in bruts {
            let e = empreinte(b);
            if self.connus.get(&b.cle) != Some(&e) && !p.est_ferme() {
                let source = b.source(masque);
                self.avec(p, |i| i.poser(&source))?;
                self.connus.insert(b.cle.clone(), e);
            }
        }
        let vus: BTreeSet<&str> = bruts.iter().map(|b| b.cle.as_str()).collect();
        for genre in genres {
            let connues = self.avec(p, |i| i.sources(genre))?;
            for cle in connues.keys().filter(|c| !vus.contains(c.as_str())) {
                self.avec(p, |i| i.retirer(cle))?;
                self.connus.remove(cle);
            }
        }
        Ok(())
    }

    fn retirer(&mut self, p: &Partage, chemin: &str) -> Result<(), Erreur> {
        self.file.remove(chemin);
        if self.fiches.remove(chemin).is_some() {
            let cle = sources::cle(sources::FICHIER, chemin);
            self.avec(p, |i| i.retirer(&cle))?;
        }
        Ok(())
    }

    /// Le dossier d'une racine, si le projet la montre encore.
    fn racine(&self, racine: &Racine) -> Option<PathBuf> {
        let r = self.reglages.as_ref()?;
        let (_, dossier) = r.racines.iter().find(|(ici, _)| ici == racine)?;
        Some(dossier.clone())
    }

    /// Ces fichiers ont changé : ils se relisent, ou s'en vont.
    fn reperer(&mut self, p: &Partage, lesquels: BTreeSet<String>) -> Result<(), Erreur> {
        let mut tout = false;
        for brut in lesquels {
            let Ok(chemin) = Chemin::lire(&brut) else {
                continue;
            };
            let texte = chemin.texte();
            let dossier = self.racine(&chemin.racine);
            let la = dossier.is_some_and(|d| {
                let fichier =
                    matches!(disque::ouvrir(&d, &chemin.relatif), Ok(Ouvert::Fichier(..)));
                fichier
                    && !arbre::ecarte(&d, &chemin.relatif, false)
                    && !sources::est_secret(&chemin.relatif)
                    && !sources::est_ecarte(&self.motifs, &chemin.racine, &chemin.relatif)
            });
            if la {
                self.file.insert(texte);
                continue;
            }
            // Peut-être un dossier, apparu ou disparu : on regarde tout.
            tout |= !self.fiches.contains_key(&texte);
            self.retirer(p, &texte)?;
        }
        if tout {
            self.parcourir(p, false)?;
        }
        Ok(())
    }

    /// Regarde tous les dossiers : ce qui a changé se lira, ce qui n'est plus
    /// là, ou ne doit plus y être, s'en va tout de suite.
    fn parcourir(&mut self, p: &Partage, forcer: bool) -> Result<(), Erreur> {
        let compte = self.avec(p, Index::compte)?;
        let place = tient(compte.passages, 1, MAX_PASSAGES);
        let mut vus = BTreeSet::new();
        self.laisses.clear();
        let racines = self.reglages.as_ref().map(|r| r.racines.clone());
        for (racine, dossier) in racines.unwrap_or_default() {
            let Ok(arbre) = arbre::parcourir(&dossier, "") else {
                continue;
            };
            for (relatif, f) in arbre.fichiers {
                let laisse = if sources::est_secret(&relatif) {
                    Some(lecture::SECRETS)
                } else if sources::est_ecarte(&self.motifs, &racine, &relatif) {
                    Some(lecture::REGLAGE)
                } else {
                    None
                };
                if let Some(raison) = laisse {
                    *self.laisses.entry(raison).or_default() += 1;
                    continue;
                }
                let chemin = format!("{}{relatif}", racine.prefixe());
                let a_jour = self.fiches.get(&chemin).is_some_and(|d| {
                    let attendait = d.ecarte.as_deref() == Some(lecture::PLEIN) && place;
                    (d.taille, d.date) == (f.taille, f.date) && !attendait
                });
                if forcer || !a_jour {
                    self.file.insert(chemin.clone());
                }
                vus.insert(chemin);
            }
        }
        let partis: Vec<String> = self
            .fiches
            .keys()
            .chain(&self.file)
            .filter(|c| !vus.contains(*c))
            .cloned()
            .collect();
        for chemin in partis {
            self.retirer(p, &chemin)?;
        }
        Ok(())
    }

    /// Lit des fichiers de la file, le temps d'un tour.
    fn lire(&mut self, p: &Partage, room: &Room, masque: &Masque) -> Result<(), Erreur> {
        let debut = Instant::now();
        let mut passages = self.avec(p, Index::compte)?.passages;
        while debut.elapsed() < TOUR && !p.est_ferme() {
            let Some(chemin) = self.file.pop_first() else {
                break;
            };
            let Ok(c) = Chemin::lire(&chemin) else {
                continue;
            };
            let Some(racine) = self.racine(&c.racine) else {
                continue;
            };
            // La date d'avant la lecture : ce qui change pendant se relira.
            let Ok(Ouvert::Fichier(_, stat)) = disque::ouvrir(&racine, &c.relatif) else {
                self.retirer(p, &chemin)?;
                continue;
            };
            let fiche = disque::fiche(&stat);
            let f = ALire {
                racine: &racine,
                relatif: &c.relatif,
                chemin: &chemin,
            };
            let lu = catch_unwind(AssertUnwindSafe(|| {
                lecture::lire(room, &f, masque, &|| p.est_ferme())
            }));
            let (lus, ecarte) = match lu.unwrap_or(Lecture::Ecarte(lecture::ILLISIBLE)) {
                Lecture::Absent => {
                    self.retirer(p, &chemin)?;
                    continue;
                }
                Lecture::Passages(l) if tient(passages, l.len(), MAX_PASSAGES) => (l, None),
                Lecture::Passages(_) => (Vec::new(), Some(lecture::PLEIN)),
                Lecture::Ecarte(raison) => (Vec::new(), Some(raison)),
            };
            passages += lus.len() as u64;
            let donnees = Donnees {
                taille: fiche.taille,
                date: fiche.date,
                ecarte: ecarte.map(String::from),
                ..Default::default()
            };
            let source = Source {
                cle: sources::cle(sources::FICHIER, &chemin),
                genre: sources::FICHIER.into(),
                portee: sources::portee_racine(&c.racine),
                titre: masque.mask(&chemin),
                donnees: donnees.texte(),
                passages: lus,
            };
            self.avec(p, |i| i.poser(&source))?;
            self.fiches.insert(chemin, donnees);
        }
        Ok(())
    }

    /// Calcule le sens de passages neufs, le temps d'un tour.
    fn calculer(&mut self, p: &Partage, sans_modele: bool) -> Result<(), Erreur> {
        self.calcule = false;
        if sans_modele {
            let compte = self.avec(p, Index::compte)?;
            if compte.sans_vecteur < compte.passages {
                self.avec(p, Index::oublier_vecteurs)?;
            }
            return Ok(());
        }
        let chemin = match p.sens.modele() {
            Modele::Pret(chemin) => chemin,
            Modele::Absent => {
                p.sens.rendre();
                return Ok(());
            }
            Modele::Installation => return Ok(()),
        };
        if self
            .modele_casse
            .as_ref()
            .is_some_and(|(c, _)| *c == chemin)
        {
            return Ok(());
        }
        let lot = self.avec(p, |i| i.sans_vecteur(LOT))?;
        let debut = Instant::now();
        let textes: Vec<&str> = lot.iter().map(|(_, t)| t.as_str()).collect();
        let assez = || debut.elapsed() >= TOUR_SENS || p.est_ferme();
        let lus = match textes.is_empty() {
            true => Ok(Vec::new()),
            false => p.sens.passages(&chemin, &textes, assez),
        };
        // Le premier échec suffit : le modèle ne marche pas.
        let lus = lus.and_then(|lus| {
            let faits = lot.iter().zip(lus);
            let faits = faits.filter_map(|((id, _), v)| Some(v?.map(|v| (*id, v))));
            faits.collect::<Result<Vec<_>, String>>()
        });
        let faits = lus.unwrap_or_else(|e| {
            tracing::warn!("recherche par le sens : {e}");
            self.modele_casse = Some((chemin, format!("Recherche par le sens : {e}")));
            Vec::new()
        });
        self.avec(p, |i| i.poser_vecteurs(&faits))?;
        self.calcule = !lot.is_empty() && self.modele_casse.is_none();
        Ok(())
    }

    fn constater(&mut self, p: &Partage, sans_modele: bool) -> Result<(), Erreur> {
        let compte: Compte = self.avec(p, Index::compte)?;
        let mut ecartes: BTreeMap<&str, u64> = self.laisses.iter().map(|(r, n)| (*r, *n)).collect();
        for raison in self.fiches.values().filter_map(|d| d.ecarte.as_deref()) {
            *ecartes.entry(raison).or_default() += 1;
        }
        let mut vu = verrou(&p.vu);
        *vu = Vu {
            pret: vu.pret || self.file.is_empty(),
            eteint: false,
            sans_modele,
            compte,
            reste: self.file.len() as u64,
            plein: ecartes.contains_key(lecture::PLEIN),
            ecartes: ecartes
                .into_iter()
                .map(|(raison, nombre)| Ecarte {
                    raison: raison.into(),
                    nombre,
                })
                .collect(),
            erreur: self.modele_casse.as_ref().map(|(_, e)| e.clone()),
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_index_takes_nothing_more() {
        assert!(tient(0, 3, 3) && tient(2, 1, 3) && tient(3, 0, 3));
        assert!(!tient(3, 1, 3) && !tient(0, 4, 3));
    }
}
