//! Surveiller des dossiers du disque (crate `notify`) et regrouper les
//! rafales : un éditeur qui enregistre écrit souvent plusieurs fois de suite,
//! et une copie produit des dizaines d'événements ; on n'en rend qu'un lot,
//! après un court calme (au plus `max` après le premier). Rien ici ne sait
//! ce qu'on surveille : les cartes (`docs/cartes.md` § 14) s'en servent, la
//! gestion du code (chantier 7) aussi, par la surveillance commune.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use notify::event::{AccessKind, AccessMode};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

mod commune;
pub(crate) use commune::Commune;

/// Un dossier surveillé, et s'il faut descendre dans ses sous-dossiers.
pub(crate) type Cible = (PathBuf, bool);

/// Les chemins qui ont changé depuis le dernier lot.
#[derive(Debug)]
pub(crate) struct Regroupement {
    calme: Duration,
    max: Duration,
    lot: BTreeSet<PathBuf>,
    /// Le premier et le dernier changement du lot en cours.
    premier: Option<Instant>,
    dernier: Option<Instant>,
}

impl Regroupement {
    pub(crate) fn nouveau(calme: Duration, max: Duration) -> Regroupement {
        Regroupement {
            calme,
            max,
            lot: BTreeSet::new(),
            premier: None,
            dernier: None,
        }
    }

    pub(crate) fn ajouter(&mut self, chemins: impl IntoIterator<Item = PathBuf>, t: Instant) {
        let mut chemins = chemins.into_iter().peekable();
        // Un fichier réécrit prolonge le calme : on l'écrit encore.
        if chemins.peek().is_some() {
            self.lot.extend(chemins);
            self.premier.get_or_insert(t);
            self.dernier = Some(t);
        }
    }

    /// Combien attendre avant que le lot soit prêt ; `None` : rien n'attend.
    pub(crate) fn attente(&self, t: Instant) -> Option<Duration> {
        let (premier, dernier) = (self.premier?, self.dernier?);
        let calme = self.calme.saturating_sub(t.duration_since(dernier));
        let max = self.max.saturating_sub(t.duration_since(premier));
        Some(calme.min(max))
    }

    /// Le lot, s'il est prêt (calme atteint, ou `max` dépassé) ; il repart vide.
    pub(crate) fn pret(&mut self, t: Instant) -> Option<Vec<PathBuf>> {
        if self.attente(t)? > Duration::ZERO {
            return None;
        }
        self.premier = None;
        self.dernier = None;
        Some(std::mem::take(&mut self.lot).into_iter().collect())
    }
}

/// Un événement qui dit un changement : lire un fichier n'en est pas un
/// (sinon une carte qui relit ce qui a changé se réveillerait sans fin).
pub(crate) fn est_changement(kind: &EventKind) -> bool {
    match kind {
        EventKind::Access(AccessKind::Close(AccessMode::Write)) => true,
        EventKind::Access(_) => false,
        _ => true,
    }
}

/// Le fil qui regroupe ce que donne `rx`, et le rend par lots ; il finit avec
/// ce qui lui envoie.
fn regrouper(
    calme: Duration,
    max: Duration,
    rx: Receiver<notify::Result<Event>>,
    rappel: impl Fn(Vec<PathBuf>) + Send + 'static,
) -> notify::Result<()> {
    let fil = std::thread::Builder::new().name("binome-surveillance".into());
    fil.spawn(move || {
        let mut r = Regroupement::nouveau(calme, max);
        loop {
            let recu = match r.attente(Instant::now()) {
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(d) => rx.recv_timeout(d),
            };
            match recu {
                Ok(Ok(e)) if est_changement(&e.kind) => r.ajouter(e.paths, Instant::now()),
                Ok(_) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if let Some(lot) = r.pret(Instant::now()) {
                rappel(lot);
            }
        }
    })
    .map(drop)
    .map_err(|e| notify::Error::generic(&e.to_string()))
}

/// Une surveillance : des dossiers, et une fonction appelée avec chaque lot
/// (dans son propre fil d'exécution). Elle s'arrête quand on la lâche.
pub(crate) struct Surveillance {
    observateur: Mutex<RecommendedWatcher>,
    cibles: Mutex<BTreeSet<Cible>>,
}

impl Surveillance {
    pub(crate) fn demarrer(
        calme: Duration,
        max: Duration,
        rappel: impl Fn(Vec<PathBuf>) + Send + 'static,
    ) -> notify::Result<Surveillance> {
        let (tx, rx) = mpsc::channel::<notify::Result<Event>>();
        let observateur = notify::recommended_watcher(tx)?;
        regrouper(calme, max, rx, rappel)?;
        Ok(Surveillance {
            observateur: Mutex::new(observateur),
            cibles: Mutex::new(BTreeSet::new()),
        })
    }

    /// Surveille exactement `cibles` : les nouvelles sont ajoutées, celles
    /// qui n'y sont plus retirées. Un dossier impossible à surveiller (il
    /// vient de disparaître) est réessayé au prochain réglage.
    pub(crate) fn regler(&self, cibles: BTreeSet<Cible>) {
        let mut actuelles = self.cibles.lock().unwrap();
        let mut o = self.observateur.lock().unwrap();
        for (chemin, _) in actuelles.difference(&cibles) {
            let _ = o.unwatch(chemin);
        }
        let mut gardees: BTreeSet<Cible> = actuelles.intersection(&cibles).cloned().collect();
        for cible in cibles.difference(&actuelles) {
            let mode = if cible.1 {
                RecursiveMode::Recursive
            } else {
                RecursiveMode::NonRecursive
            };
            match o.watch(&cible.0, mode) {
                Ok(()) => {
                    gardees.insert(cible.clone());
                }
                Err(e) => {
                    tracing::debug!(chemin = %cible.0.display(), "surveillance impossible : {e}")
                }
            }
        }
        *actuelles = gardees;
    }

    /// Les dossiers surveillés.
    #[cfg(test)]
    pub(crate) fn cibles(&self) -> BTreeSet<Cible> {
        self.cibles.lock().unwrap().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn a_burst_becomes_one_batch_after_a_calm() {
        let t0 = Instant::now();
        let mut r = Regroupement::nouveau(100 * MS, 1000 * MS);
        assert_eq!(r.attente(t0), None, "rien n'attend");
        assert_eq!(r.pret(t0), None);
        r.ajouter([PathBuf::from("b"), PathBuf::from("a")], t0);
        assert_eq!(r.attente(t0), Some(100 * MS));
        r.ajouter(Vec::<PathBuf>::new(), t0 + 50 * MS);
        assert_eq!(
            r.attente(t0 + 50 * MS),
            Some(50 * MS),
            "un événement sans chemin ne compte pas"
        );
        r.ajouter([PathBuf::from("a")], t0 + 60 * MS);
        assert_eq!(r.pret(t0 + 60 * MS), None);
        assert_eq!(
            r.attente(t0 + 60 * MS),
            Some(100 * MS),
            "le même fichier réécrit prolonge le calme"
        );
        r.ajouter([PathBuf::from("c")], t0 + 60 * MS);
        assert_eq!(
            r.attente(t0 + 100 * MS),
            Some(60 * MS),
            "le calme repart du dernier"
        );
        assert_eq!(r.pret(t0 + 159 * MS), None);
        assert_eq!(
            r.pret(t0 + 160 * MS),
            Some(vec!["a".into(), "b".into(), "c".into()])
        );
        assert_eq!(r.attente(t0 + 160 * MS), None, "le lot repart vide");
        assert_eq!(r.pret(t0 + 500 * MS), None);
    }

    #[test]
    fn a_burst_that_never_stops_is_cut() {
        let t0 = Instant::now();
        let mut r = Regroupement::nouveau(100 * MS, 300 * MS);
        for i in 0..10u32 {
            r.ajouter([PathBuf::from(i.to_string())], t0 + i * 50 * MS);
        }
        // Le dernier changement est à 450 ms : sans le maximum, on attendrait 550.
        assert_eq!(r.attente(t0 + 250 * MS), Some(50 * MS));
        assert_eq!(r.pret(t0 + 299 * MS), None);
        assert_eq!(r.pret(t0 + 300 * MS).map(|l| l.len()), Some(10));
        r.ajouter([PathBuf::from("x")], t0 + 320 * MS);
        assert_eq!(r.attente(t0 + 320 * MS), Some(100 * MS), "un nouveau lot");
    }

    #[test]
    fn reading_a_file_is_not_a_change() {
        use notify::event::{CreateKind, ModifyKind, RemoveKind};
        assert!(est_changement(&EventKind::Create(CreateKind::File)));
        assert!(est_changement(&EventKind::Modify(ModifyKind::Any)));
        assert!(est_changement(&EventKind::Remove(RemoveKind::File)));
        assert!(est_changement(&EventKind::Access(AccessKind::Close(
            AccessMode::Write
        ))));
        assert!(!est_changement(&EventKind::Access(AccessKind::Open(
            AccessMode::Any
        ))));
        assert!(!est_changement(&EventKind::Access(AccessKind::Close(
            AccessMode::Read
        ))));
        assert!(!est_changement(&EventKind::Access(AccessKind::Read)));
    }

    /// Le dossier temporaire, normalisé (les événements donnent le vrai chemin).
    fn dossier() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let chemin = tmp.path().canonicalize().unwrap();
        (tmp, chemin)
    }

    fn surveiller(calme: Duration) -> (Surveillance, mpsc::Receiver<Vec<PathBuf>>) {
        let (tx, rx) = mpsc::channel();
        let s = Surveillance::demarrer(calme, 2000 * MS, move |lot| {
            let _ = tx.send(lot);
        })
        .unwrap();
        (s, rx)
    }

    #[test]
    fn a_changed_file_is_seen_once_for_a_burst() {
        let (_tmp, d) = dossier();
        // Un calme large : sur une machine chargée, les écritures de la
        // rafale peuvent s'espacer.
        let (s, rx) = surveiller(1000 * MS);
        s.regler([(d.clone(), false)].into());
        assert_eq!(s.cibles(), [(d.clone(), false)].into());
        let f = d.join("a.txt");
        for i in 0..5 {
            std::fs::write(&f, i.to_string()).unwrap();
        }
        let lot = rx.recv_timeout(Duration::from_secs(5)).expect("un lot");
        assert_eq!(lot, std::slice::from_ref(&f), "un seul lot, un seul chemin");
        assert!(
            rx.recv_timeout(1500 * MS).is_err(),
            "la rafale ne donne qu'un lot"
        );
        // Lire n'est pas changer.
        let _ = std::fs::read(&f).unwrap();
        assert!(rx.recv_timeout(1500 * MS).is_err());
    }

    #[test]
    fn sub_folders_are_seen_only_when_asked() {
        let (_tmp, d) = dossier();
        std::fs::create_dir_all(d.join("sous")).unwrap();
        let (s, rx) = surveiller(50 * MS);
        s.regler([(d.clone(), false)].into());
        std::fs::write(d.join("sous/x.txt"), "x").unwrap();
        assert!(
            rx.recv_timeout(500 * MS).is_err(),
            "sans descendre, un fichier d'un sous-dossier n'est pas vu"
        );
        s.regler([(d.clone(), true)].into());
        assert_eq!(s.cibles(), [(d.clone(), true)].into(), "remplacée");
        std::fs::write(d.join("sous/y.txt"), "y").unwrap();
        let lot = rx.recv_timeout(Duration::from_secs(5)).expect("un lot");
        assert!(lot.contains(&d.join("sous/y.txt")), "{lot:?}");
        // Plus rien de surveillé : plus rien de vu.
        s.regler(BTreeSet::new());
        assert!(s.cibles().is_empty());
        std::fs::write(d.join("z.txt"), "z").unwrap();
        assert!(rx.recv_timeout(500 * MS).is_err());
    }

    #[test]
    fn a_folder_that_does_not_exist_is_tried_again_later() {
        let (_tmp, d) = dossier();
        let (s, _rx) = surveiller(50 * MS);
        let plus_tard = d.join("plus-tard");
        s.regler([(plus_tard.clone(), true)].into());
        assert!(s.cibles().is_empty(), "pas encore là");
        std::fs::create_dir(&plus_tard).unwrap();
        s.regler([(plus_tard.clone(), true)].into());
        assert_eq!(s.cibles(), [(plus_tard, true)].into());
    }
}
