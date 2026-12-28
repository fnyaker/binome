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
use binome_core::protocol::{ChatMessage, ServerMsg};
use binome_langue::tr;
use binome_store::coffre::Masque;
use binome_store::historique::{Fiche, Historique};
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
/// Les conversations importées s'arrêtent là : le reste attend le projet.
const PLACE_CONVERSATIONS: u64 = 150_000;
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
                o.rate(&partage, tr!("l'index s'est arrêté sur une erreur").into());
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
    /// Les conversations importées qui restent à lire, la plus récente à la fin.
    conversations: Vec<Fiche>,
    /// Celles qui n'ont pas trouvé de place.
    en_trop: u64,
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

/// Ce qui se lit ensuite.
#[derive(Debug, PartialEq, Eq)]
enum Suite {
    Projet,
    Conversations,
    Rien,
}

/// Les conversations importées dans ce projet, la plus récente d'abord.
fn conversations(room: &Room) -> binome_store::Result<Vec<Fiche>> {
    match room.chat().store().historique(&room.id)? {
        Some(h) => h.liste(None, 0, u32::MAX),
        None => Ok(Vec::new()),
    }
}

fn empreinte(b: &Brut) -> u64 {
    let mut h = DefaultHasher::new();
    (&b.titre, &b.texte, &b.portee, b.donnees.texte()).hash(&mut h);
    h.finish()
}

/// La place qui reste dans un index, en passages.
struct Place(u64);

impl Place {
    fn dans(compte: Compte, max: u64) -> Place {
        Place(max.saturating_sub(compte.passages))
    }

    /// Prend la place de `neufs` passages ; `false` : ils n'y tiennent pas.
    fn prendre(&mut self, neufs: usize) -> bool {
        let reste = self.0.checked_sub(neufs as u64);
        self.0 = reste.unwrap_or(self.0);
        reste.is_some()
    }
}

/// Un tour de travail : court, et fini dès que le projet se ferme.
struct Tour<'a> {
    partage: &'a Partage,
    fin: Instant,
}

impl Tour<'_> {
    fn de(partage: &Partage, duree: Duration) -> Tour<'_> {
        let fin = Instant::now() + duree;
        Tour { partage, fin }
    }

    fn fini(&self) -> bool {
        self.partage.est_ferme() || passe(self.fin)
    }
}

/// Cet instant est-il passé ?
fn passe(quand: Instant) -> bool {
    quand.saturating_duration_since(Instant::now()).is_zero()
}

impl Ouvrier {
    /// Attend du travail ; `None` : le projet est fermé.
    fn attendre(&mut self, p: &Partage, salle: &Weak<Room>) -> Option<Arc<Room>> {
        if !self.occupe() {
            let annonce = self.a_dire(&p.etat());
            let echeance = [annonce, self.reprise].into_iter().flatten().min();
            p.attendre(echeance);
            p.souffler(CALME);
        }
        self.a_faire.ajouter(p.prendre());
        if p.est_ferme() {
            return None;
        }
        salle.upgrade()
    }

    /// Reste-t-il des fichiers à lire, ou un sens à calculer ?
    fn occupe(&self) -> bool {
        self.calcule || !self.file.is_empty() || !self.conversations.is_empty()
    }

    /// Quand dire cet état ; `None` : il n'apprend rien.
    fn a_dire(&self, etat: &Etat) -> Option<Instant> {
        let Some((dit, quand)) = &self.dit else {
            return Some(Instant::now());
        };
        let neuf = self.memoire_changee || dit != etat;
        neuf.then(|| *quand + ANNONCE)
    }

    fn annoncer(&mut self, p: &Partage, room: &Room) {
        let etat = p.etat();
        if !self.a_dire(&etat).is_some_and(passe) {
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

    /// Un échec récent fait attendre, sauf si l'humain y a fait quelque chose.
    fn patiente(&self) -> bool {
        let insiste = self.a_faire.refaire || self.a_faire.reglages;
        !insiste && self.reprise.is_some_and(|r| !passe(r))
    }

    /// L'index est vide ou va l'être : plus rien n'est connu.
    fn oublier(&mut self) {
        self.connus.clear();
        self.fiches.clear();
        self.file.clear();
        self.conversations.clear();
        self.en_trop = 0;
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
        if self.patiente() {
            return;
        }
        self.reprise = None;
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
            let pourquoi = tr!(
                "les secrets du projet ne se lisent pas : l'index attend de pouvoir les masquer"
            );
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
            let bruts = self.messages_changes(&|n| {
                let lus = room.journal().recent_messages(n);
                lus.unwrap_or_default()
            });
            self.ranger_textes(p, &bruts, &[], &masque)?;
        }
        match std::mem::take(&mut signal.fichiers) {
            Fichiers::Rien => {}
            Fichiers::Ceux(lesquels) => self.reperer(p, lesquels)?,
            Fichiers::Tout => self.parcourir(p, forcer)?,
        }
        if signal.historique {
            match conversations(room) {
                Ok(l) => self.comparer_conversations(p, l, forcer)?,
                Err(e) => tracing::warn!("conversations importées : {e}"),
            }
        }
        self.lire(p, room, &masque)?;
        // Le projet d'abord : ce qui vient d'ailleurs prend la place qui reste.
        if self.suite() == Suite::Conversations {
            match chat.store().historique(&room.id) {
                Ok(Some(base)) => {
                    self.lire_conversations(p, &base, PLACE_CONVERSATIONS, &masque)?;
                }
                _ => self.conversations.clear(),
            }
        }
        let sans_modele = effectif.knowledge_model == KnowledgeModel::Off;
        if self.suite() == Suite::Rien {
            self.calculer(p, sans_modele)?;
        }
        self.constater(p, sans_modele)
    }

    /// Les derniers messages, ou tous si aucun n'est déjà rangé parmi eux : une
    /// rafale plus longue que [`MESSAGES_RELUS`] se lit depuis son début.
    fn messages_changes(&self, recents: &dyn Fn(usize) -> Vec<ChatMessage>) -> Vec<Brut> {
        let lire = |n| -> Vec<Brut> { recents(n).iter().filter_map(sources::du_message).collect() };
        let derniers = lire(MESSAGES_RELUS);
        let connu = |b: &Brut| self.connus.contains_key(&b.cle);
        if derniers.first().is_some_and(connu) {
            derniers
        } else {
            lire(i64::MAX as usize)
        }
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
            if p.est_ferme() {
                return Ok(());
            }
            let e = empreinte(b);
            if self.connus.get(&b.cle) != Some(&e) {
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
            if self.fiches.contains_key(&texte) {
                self.retirer(p, &texte)?;
            } else {
                // Peut-être un dossier, parti avec ses fichiers : on regarde tout.
                tout = true;
            }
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
        let place = Place::dans(compte, MAX_PASSAGES).prendre(1);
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
                let fiche = self.fiches.get(&chemin);
                let a_jour = fiche.is_some_and(|d| d.a_jour(&f, place));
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
        let tour = Tour::de(p, TOUR);
        let mut place = Place::dans(self.avec(p, Index::compte)?, MAX_PASSAGES);
        while !tour.fini() {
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
                Lecture::Passages(l) => {
                    if place.prendre(l.len()) {
                        (l, None)
                    } else {
                        (Vec::new(), Some(lecture::PLEIN))
                    }
                }
                Lecture::Ecarte(raison) => (Vec::new(), Some(raison)),
            };
            let donnees = Donnees::du_fichier(&disque::fiche(&stat), ecarte);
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

    /// Le projet d'abord, puis ce qui vient d'ailleurs.
    fn suite(&self) -> Suite {
        match (self.file.is_empty(), self.conversations.is_empty()) {
            (false, _) => Suite::Projet,
            (true, false) => Suite::Conversations,
            (true, true) => Suite::Rien,
        }
    }

    /// Ce qui a été importé, comparé à l'index : ce qui a changé se lira, ce
    /// qui n'y est plus s'en va.
    fn comparer_conversations(
        &mut self,
        p: &Partage,
        voulues: Vec<Fiche>,
        forcer: bool,
    ) -> Result<(), Erreur> {
        let mut connues = self.avec(p, |i| i.sources(sources::CONVERSATION))?;
        self.conversations.clear();
        for f in voulues.into_iter().rev() {
            let connue = connues.remove(&sources::cle(sources::CONVERSATION, &f.id.to_string()));
            // Une conversation en trop se relit : une autre a pu lui laisser sa place.
            let a_jour = connue.is_some_and(|d| {
                let d = Donnees::lire(&d);
                d.empreinte.as_ref() == Some(&f.empreinte) && d.ecarte.is_none()
            });
            if forcer || !a_jour {
                self.conversations.push(f);
            }
        }
        for cle in connues.keys() {
            self.avec(p, |i| i.retirer(cle))?;
        }
        self.en_trop = 0;
        Ok(())
    }

    /// Lit des conversations de la file, le temps d'un tour, les plus récentes
    /// d'abord.
    fn lire_conversations(
        &mut self,
        p: &Partage,
        base: &Historique,
        max: u64,
        masque: &Masque,
    ) -> Result<(), Erreur> {
        let tour = Tour::de(p, TOUR);
        let mut place = Place::dans(self.avec(p, Index::compte)?, max);
        while !tour.fini() {
            let Some(f) = self.conversations.pop() else {
                break;
            };
            let messages = match base.messages(f.id, 1, u32::MAX) {
                Ok(m) => m,
                Err(e) => {
                    tracing::warn!("conversation importée {} : {e}", f.id);
                    continue;
                }
            };
            let mut source = sources::de_la_conversation(&f, Some(&messages), masque);
            if !place.prendre(source.passages.len()) {
                source = sources::de_la_conversation(&f, None, masque);
                self.en_trop += 1;
            }
            self.avec(p, |i| i.poser(&source))?;
        }
        Ok(())
    }

    /// Calcule le sens de passages neufs, le temps d'un tour.
    fn calculer(&mut self, p: &Partage, sans_modele: bool) -> Result<(), Erreur> {
        self.calcule = false;
        if sans_modele {
            let compte = self.avec(p, Index::compte)?;
            if compte.sans_vecteur != compte.passages {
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
        if lot.is_empty() {
            return Ok(());
        }
        let tour = Tour::de(p, TOUR_SENS);
        let textes: Vec<&str> = lot.iter().map(|(_, t)| t.as_str()).collect();
        let lus = p.sens.passages(&chemin, &textes, || tour.fini());
        // Le premier échec suffit : le modèle ne marche pas.
        let lus = lus.and_then(|lus| {
            let faits = lot.iter().zip(lus);
            let faits = faits.filter_map(|((id, _), v)| Some(v?.map(|v| (*id, v))));
            faits.collect::<Result<Vec<_>, String>>()
        });
        match lus {
            Ok(faits) => {
                self.avec(p, |i| i.poser_vecteurs(&faits))?;
                self.calcule = true;
            }
            Err(e) => {
                tracing::warn!("recherche par le sens : {e}");
                self.modele_casse = Some((chemin, tr!("Recherche par le sens : {e}")));
            }
        }
        Ok(())
    }

    fn constater(&mut self, p: &Partage, sans_modele: bool) -> Result<(), Erreur> {
        let compte: Compte = self.avec(p, Index::compte)?;
        let mut ecartes: BTreeMap<&str, u64> = self.laisses.iter().map(|(r, n)| (*r, *n)).collect();
        for raison in self.fiches.values().filter_map(|d| d.ecarte.as_deref()) {
            *ecartes.entry(raison).or_default() += 1;
        }
        if self.en_trop > 0 {
            ecartes.insert(lecture::CONVERSATIONS_EN_TROP, self.en_trop);
        }
        let reste = self.file.len() + self.conversations.len();
        let mut vu = verrou(&p.vu);
        *vu = Vu {
            pret: vu.pret || reste == 0,
            eteint: false,
            sans_modele,
            compte,
            reste: reste as u64,
            plein: ecartes.contains_key(lecture::PLEIN),
            ecartes: ecartes
                .into_iter()
                .map(|(raison, nombre)| Ecarte {
                    raison: lecture::en_mots(raison),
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

    const HEURE: Duration = Duration::from_secs(3600);

    #[test]
    fn a_full_index_takes_nothing_more() {
        let compte = |passages| Compte {
            passages,
            sans_vecteur: 0,
        };
        let mut place = Place::dans(compte(1), 4);
        assert!(!place.prendre(4), "trop grand");
        assert!(place.prendre(2));
        assert!(!place.prendre(2), "ce qui vient d'entrer compte");
        assert!(place.prendre(1) && !place.prendre(1));
        assert!(place.prendre(0));
        assert!(!Place::dans(compte(5), 4).prendre(1));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn the_worker_lets_the_others_go_first() {
        // Un fil à part : sous Linux, chacun a sa priorité.
        let fil = std::thread::spawn(|| {
            passer_apres_les_autres();
            rustix::process::getpriority_process(None)
        });
        assert!(fil.join().unwrap().unwrap() >= POLITESSE);
    }

    #[test]
    fn a_round_ends_with_its_time_or_the_project() {
        let p = Partage::essai();
        assert!(Tour::de(&p, Duration::ZERO).fini());
        let long = Tour::de(&p, HEURE);
        assert!(!long.fini());
        p.fermer();
        assert!(long.fini());
    }

    #[test]
    fn work_left_does_not_wait_for_a_change() {
        let mut o = Ouvrier::default();
        assert!(!o.occupe());
        o.file.insert("a.md".into());
        assert!(o.occupe(), "un fichier reste à lire");
        o.file.clear();
        o.calcule = true;
        assert!(o.occupe(), "un sens reste à calculer");
    }

    #[test]
    fn the_newest_imported_conversations_come_first_and_the_others_wait_for_room() {
        use binome_core::historique::{Conversation, Message, Service};
        let d = tempfile::tempdir().unwrap();
        let store = binome_store::Store::open(d.path()).unwrap();
        let id = store.create_project("p").unwrap().id;
        let mut base = store.historique_a_remplir(&id).unwrap();
        let mut ranger = |jour: u32, texte: &str| {
            let quand = format!("2025-01-0{jour}T00:00:00Z");
            let mut i = base.importer().unwrap();
            i.ranger(&Conversation {
                service: Service::Claude,
                origine: jour.to_string(),
                titre: format!("jour {jour}"),
                cree: quand.clone(),
                modifie: quand.clone(),
                messages: vec![Message {
                    humain: true,
                    quand: None,
                    texte: texte.into(),
                    pieces: vec![],
                }],
            })
            .unwrap();
            i.finir("q").unwrap();
            base.liste(None, 0, 10).unwrap()
        };
        ranger(1, "un");
        ranger(3, "trois");
        let voulues = ranger(2, "deux");
        let p = Partage::essai();
        *verrou(&p.index) = Some(Index::ouvrir(&d.path().join("index")).unwrap());
        let mut o = Ouvrier::default();
        let masque = Masque::default();
        let indexees = |p: &Partage| {
            let index = verrou(&p.index);
            index.as_ref().unwrap().compte().unwrap().passages
        };
        o.comparer_conversations(&p, voulues.clone(), false)
            .unwrap();
        assert!(o.occupe(), "des conversations restent à lire");
        assert_eq!(o.suite(), Suite::Conversations);
        o.file.insert("a.rs".into());
        assert_eq!(o.suite(), Suite::Projet, "le projet passe devant");
        o.file.clear();
        let lues = store.historique(&id).unwrap().unwrap();
        o.lire_conversations(&p, &lues, 2, &masque).unwrap();
        assert!(!o.occupe());
        assert_eq!(o.suite(), Suite::Rien);
        assert_eq!((indexees(&p), o.en_trop), (2, 1));
        o.constater(&p, true).unwrap();
        let ecartes = p.etat().ecartes;
        assert_eq!(
            (ecartes[0].raison.as_str(), ecartes[0].nombre),
            (lecture::CONVERSATIONS_EN_TROP, 1)
        );

        // Seule celle qui attendait se relit ; il y a de la place à présent.
        o.comparer_conversations(&p, voulues.clone(), false)
            .unwrap();
        let a_lire = |o: &Ouvrier| -> Vec<String> {
            o.conversations.iter().map(|f| f.titre.clone()).collect()
        };
        assert_eq!(a_lire(&o), ["jour 1"]);
        o.constater(&p, true).unwrap();
        assert_eq!(p.etat().reste, 1);
        o.lire_conversations(&p, &lues, 3, &masque).unwrap();
        assert_eq!((indexees(&p), o.en_trop), (3, 0));

        // Une nouvelle version se relit, un masque de plus relit tout.
        o.comparer_conversations(&p, voulues, true).unwrap();
        assert_eq!(a_lire(&o), ["jour 1", "jour 2", "jour 3"]);
        let changees = ranger(2, "deux et demi");
        o.comparer_conversations(&p, changees, false).unwrap();
        assert_eq!(a_lire(&o), ["jour 2"]);
        o.oublier();
        assert!(!o.occupe());
        // Ce qui a été effacé s'en va.
        o.comparer_conversations(&p, vec![], false).unwrap();
        assert_eq!(indexees(&p), 0);
    }

    #[test]
    fn the_worker_sleeps_only_when_nothing_is_left() {
        let lancer = |reste: &[&str]| {
            let p = Arc::new(Partage::essai());
            let mut o = Ouvrier {
                file: reste.iter().map(|f| f.to_string()).collect(),
                dit: Some((p.etat(), Instant::now())),
                ..Default::default()
            };
            let (dit, recu) = std::sync::mpsc::channel();
            let ici = Arc::clone(&p);
            std::thread::spawn(move || {
                o.attendre(&ici, &Weak::new());
                let _ = dit.send(o.a_faire.document);
            });
            (p, recu)
        };
        let patience = Duration::from_secs(20);
        let (_p, recu) = lancer(&["a.md"]);
        assert_eq!(recu.recv_timeout(patience), Ok(false));
        let (p, recu) = lancer(&[]);
        assert!(recu.recv_timeout(Duration::from_millis(500)).is_err());
        p.signaler(Signal {
            document: true,
            ..Default::default()
        });
        assert_eq!(recu.recv_timeout(patience), Ok(true));
    }

    #[test]
    fn a_state_is_said_when_new_and_once_a_second() {
        let p = Partage::essai();
        let etat = p.etat();
        let mut o = Ouvrier::default();
        assert!(
            o.a_dire(&etat).is_some_and(passe),
            "le premier, tout de suite"
        );
        let quand = Instant::now();
        o.dit = Some((etat.clone(), quand));
        assert_eq!(o.a_dire(&etat), None);
        let autre = Etat {
            passages: 7,
            ..etat.clone()
        };
        let dans_une_seconde = Some(quand + Duration::from_secs(1));
        assert_eq!(o.a_dire(&autre), dans_une_seconde);
        o.memoire_changee = true;
        assert_eq!(o.a_dire(&etat), dans_une_seconde);
    }

    #[test]
    fn a_failure_is_tried_again_later_or_when_the_human_acts() {
        let p = Partage::essai();
        let mut o = Ouvrier::default();
        assert!(!o.patiente());
        o.rate(&p, "disque plein".into());
        assert!(o.abime, "l'index se refera depuis rien");
        assert_eq!(p.etat().erreur.as_deref(), Some("disque plein"));
        assert!(o.patiente(), "les autres changements attendent");
        o.a_faire.reglages = true;
        assert!(!o.patiente());
        o.a_faire.reglages = false;
        o.a_faire.refaire = true;
        assert!(!o.patiente());
        o.a_faire.refaire = false;
        o.reprise = Some(Instant::now());
        assert!(!o.patiente(), "le temps est passé");
    }

    #[test]
    fn asking_again_while_waiting_is_not_lost() {
        let p = Partage::essai();
        let mut o = Ouvrier::default();
        o.a_faire.refaire = true;
        o.attendre_avant_de_reprendre(&p, "coffre fermé".into());
        assert!(o.patiente(), "une demande ne vaut qu'un essai");
        assert!(o.abime, "l'index se refera quand le coffre s'ouvrira");
    }
}
