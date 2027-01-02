//! Une surveillance commune : le système n'en donne qu'un petit nombre par
//! personne (128 sous Linux, à partager avec l'éditeur et le reste), et chaque
//! projet ouvert en a besoin. Tous passent donc par la même, et chacun ne
//! reçoit que ce qui arrive dans ses dossiers, sans leurs sous-dossiers.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

use super::{est_changement, regrouper};

type Recu = notify::Result<Event>;

fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Un abonné : ses dossiers, par leur vrai chemin (le système n'en connaît pas
/// d'autre), avec le ou les noms qu'il leur donne.
struct Abonne {
    dossiers: BTreeMap<PathBuf, BTreeSet<PathBuf>>,
    vers: Sender<Recu>,
}

impl Abonne {
    /// Ce chemin, sous les noms que lui donne l'abonné ; vide : pas à lui.
    fn noms(&self, chemin: &Path) -> Vec<PathBuf> {
        let lui_meme = self.dossiers.get(chemin).into_iter().flatten().cloned();
        let dedans = chemin.parent().zip(chemin.file_name());
        let dedans = dedans.and_then(|(d, nom)| Some((self.dossiers.get(d)?, nom)));
        let dedans = dedans.into_iter();
        lui_meme
            .chain(dedans.flat_map(|(noms, nom)| noms.iter().map(move |d| d.join(nom))))
            .collect()
    }
}

type Abonnes = Mutex<HashMap<u64, Abonne>>;

/// Donne à chacun ce qui le regarde. Appelée par le fil du système, que
/// `Commune::regler` attend : rien ici ne prend l'observateur.
fn distribuer(abonnes: &Abonnes, e: &Event) {
    if !est_changement(&e.kind) {
        return;
    }
    for a in verrou(abonnes).values() {
        let paths: Vec<PathBuf> = e.paths.iter().flat_map(|p| a.noms(p)).collect();
        if !paths.is_empty() {
            let _ = a.vers.send(Ok(Event { paths, ..e.clone() }));
        }
    }
}

struct Observateur {
    systeme: RecommendedWatcher,
    abonnes: Arc<Abonnes>,
    suivant: u64,
}

/// Celui de tout Binome, créé au premier besoin.
static OBSERVATEUR: Mutex<Option<Observateur>> = Mutex::new(None);

/// La part d'un abonné ; elle s'arrête quand on la lâche.
pub(crate) struct Commune {
    id: u64,
}

impl Commune {
    pub(crate) fn demarrer(
        calme: Duration,
        max: Duration,
        rappel: impl Fn(Vec<PathBuf>) + Send + 'static,
    ) -> notify::Result<Commune> {
        let mut ici = verrou(&OBSERVATEUR);
        if ici.is_none() {
            let abonnes: Arc<Abonnes> = Arc::default();
            let a_servir = Arc::clone(&abonnes);
            let systeme = notify::recommended_watcher(move |e: Recu| {
                if let Ok(e) = e {
                    distribuer(&a_servir, &e);
                }
            })?;
            *ici = Some(Observateur {
                systeme,
                abonnes,
                suivant: 0,
            });
        }
        let o = ici.as_mut().expect("posé juste avant");
        let (vers, rx) = mpsc::channel();
        regrouper(calme, max, rx, rappel)?;
        let id = o.suivant;
        o.suivant += 1;
        let dossiers = BTreeMap::new();
        verrou(&o.abonnes).insert(id, Abonne { dossiers, vers });
        Ok(Commune { id })
    }

    /// Surveille exactement ces dossiers. Tous sont redemandés au système : un
    /// dossier effacé puis refait (une branche qui change) n'est plus le même
    /// pour lui. Celui qui n'est pas là se réessaie au prochain réglage.
    pub(crate) fn regler(&self, cibles: &BTreeSet<PathBuf>) {
        let mut dossiers: BTreeMap<PathBuf, BTreeSet<PathBuf>> = BTreeMap::new();
        for c in cibles {
            if let Ok(vrai) = c.canonicalize() {
                dossiers.entry(vrai).or_default().insert(c.clone());
            }
        }
        let mut ici = verrou(&OBSERVATEUR);
        let Some(o) = ici.as_mut() else { return };
        for vrai in dossiers.keys() {
            if let Err(e) = o.systeme.watch(vrai, RecursiveMode::NonRecursive) {
                tracing::debug!(chemin = %vrai.display(), "surveillance impossible : {e}");
            }
        }
        let avant = match verrou(&o.abonnes).get_mut(&self.id) {
            Some(a) => std::mem::replace(&mut a.dossiers, dossiers),
            None => return,
        };
        o.liberer(avant);
    }

    /// Les dossiers surveillés.
    #[cfg(test)]
    pub(crate) fn cibles(&self) -> BTreeSet<PathBuf> {
        let ici = verrou(&OBSERVATEUR);
        let abonnes = verrou(&ici.as_ref().unwrap().abonnes);
        abonnes[&self.id]
            .dossiers
            .values()
            .flatten()
            .cloned()
            .collect()
    }
}

impl Observateur {
    /// Rend au système les dossiers que plus personne ne surveille.
    fn liberer(&mut self, dossiers: BTreeMap<PathBuf, BTreeSet<PathBuf>>) {
        let libres: Vec<PathBuf> = {
            let abonnes = verrou(&self.abonnes);
            let sert = |d: &PathBuf| abonnes.values().any(|a| a.dossiers.contains_key(d));
            dossiers.into_keys().filter(|d| !sert(d)).collect()
        };
        for d in libres {
            let _ = self.systeme.unwatch(&d);
        }
    }
}

impl Drop for Commune {
    fn drop(&mut self) {
        if let Some(o) = verrou(&OBSERVATEUR).as_mut() {
            let parti = verrou(&o.abonnes).remove(&self.id);
            if let Some(a) = parti {
                o.liberer(a.dossiers);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::EventKind;
    use std::fs;
    use std::sync::mpsc::Receiver;

    const MS: Duration = Duration::from_millis(1);

    fn dossier() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let chemin = tmp.path().canonicalize().unwrap();
        (tmp, chemin)
    }

    fn surveiller(dossiers: &[&Path]) -> (Commune, Receiver<Vec<PathBuf>>) {
        let (tx, rx) = mpsc::channel();
        let c = Commune::demarrer(50 * MS, 2000 * MS, move |lot| {
            let _ = tx.send(lot);
        })
        .unwrap();
        c.regler(&dossiers.iter().map(|d| d.to_path_buf()).collect());
        (c, rx)
    }

    /// Attend ce chemin ; rien d'autre n'arrive avant.
    #[track_caller]
    fn vu(rx: &Receiver<Vec<PathBuf>>, chemin: &Path) {
        let lot = rx.recv_timeout(Duration::from_secs(10)).expect("un lot");
        assert_eq!(lot, [chemin.to_path_buf()]);
    }

    #[track_caller]
    fn rien(rx: &Receiver<Vec<PathBuf>>) {
        assert!(rx.recv_timeout(400 * MS).is_err());
    }

    #[test]
    fn many_projects_need_one_watch_of_the_system() {
        // Linux en refuse plus de 128 par personne.
        let (_tmp, d) = dossier();
        let tous: Vec<_> = (0..200).map(|_| surveiller(&[&d])).collect();
        fs::write(d.join("a"), "").unwrap();
        vu(&tous[0].1, &d.join("a"));
        vu(&tous[199].1, &d.join("a"));
    }

    #[test]
    fn each_one_sees_its_own_folders_only() {
        // Des dossiers : un fichier écrit se dit deux fois, créé puis fermé, et
        // une machine chargée peut en faire deux lots.
        let (_tmp, d) = dossier();
        let [a, b] = ["a", "b"].map(|n| d.join(n));
        fs::create_dir_all(a.join("sous")).unwrap();
        fs::create_dir(&b).unwrap();
        let (un, vers_un) = surveiller(&[&a]);
        let (deux, vers_deux) = surveiller(&[&a, &b]);
        fs::create_dir(b.join("x")).unwrap();
        vu(&vers_deux, &b.join("x"));
        fs::create_dir(a.join("sous/x")).unwrap();
        rien(&vers_un);
        rien(&vers_deux);
        // Le premier s'en va : l'autre voit toujours le dossier commun.
        un.regler(&BTreeSet::new());
        fs::create_dir(a.join("y")).unwrap();
        vu(&vers_deux, &a.join("y"));
        rien(&vers_un);
        un.regler(&[a.clone()].into());
        drop(deux);
        fs::create_dir(a.join("z")).unwrap();
        vu(&vers_un, &a.join("z"));
    }

    #[test]
    fn reading_wakes_nobody() {
        // Un dossier partagé par tous les projets ouverts, relu par chacun :
        // réveiller tout le monde à chaque lecture retarderait le reste.
        use notify::event::{AccessKind, AccessMode, CreateKind};
        let d = PathBuf::from("/d");
        let (vers, recus) = mpsc::channel();
        let dossiers = BTreeMap::from([(d.clone(), BTreeSet::from([d.clone()]))]);
        let abonnes: Abonnes = Mutex::new(HashMap::from([(1, Abonne { dossiers, vers })]));
        let dire = |kind| distribuer(&abonnes, &Event::new(kind).add_path(d.join("a")));
        dire(EventKind::Access(AccessKind::Open(AccessMode::Any)));
        assert!(recus.try_recv().is_err());
        dire(EventKind::Create(CreateKind::File));
        assert_eq!(recus.try_recv().unwrap().unwrap().paths, [d.join("a")]);
    }

    #[test]
    fn a_folder_nobody_watches_is_given_back() {
        let (_tmp, d) = dossier();
        let [a, b] = ["a", "b"].map(|n| d.join(n));
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        let rendu = |d: &Path| {
            // L'observateur ne connaît plus ce dossier : le rendre échoue.
            let mut o = verrou(&OBSERVATEUR);
            o.as_mut().unwrap().systeme.unwatch(d).is_err()
        };
        let (c, _rx) = surveiller(&[&a, &b]);
        c.regler(&[b.clone()].into());
        assert!(rendu(&a));
        drop(c);
        assert!(rendu(&b));
        let (_c, _rx) = surveiller(&[&a]);
        assert!(!rendu(&a), "surveillé, il se rend");
    }

    #[test]
    fn a_folder_made_again_is_watched_again() {
        let (_tmp, d) = dossier();
        let a = d.join("a");
        fs::create_dir(&a).unwrap();
        let (c, rx) = surveiller(&[&a]);
        fs::remove_dir(&a).unwrap();
        // L'effacement se dit d'abord : en retard, il passerait pour la suite.
        vu(&rx, &a);
        while rx.recv_timeout(400 * MS).is_ok() {}
        fs::create_dir(&a).unwrap();
        c.regler(&[a.clone()].into());
        fs::write(a.join("x"), "").unwrap();
        vu(&rx, &a.join("x"));
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_with_two_names_answers_to_each() {
        let (_tmp, d) = dossier();
        let [vrai, lien] = ["vrai", "lien"].map(|n| d.join(n));
        fs::create_dir(&vrai).unwrap();
        std::os::unix::fs::symlink(&vrai, &lien).unwrap();
        let (_un, vers_un) = surveiller(&[&vrai]);
        let (_deux, vers_deux) = surveiller(&[&lien]);
        fs::write(vrai.join("x"), "").unwrap();
        vu(&vers_un, &vrai.join("x"));
        vu(&vers_deux, &lien.join("x"));
    }
}
