//! Le modèle de la recherche par le sens (docs/connaissances.md § 2) : un seul
//! exemplaire pour toute l'application, chargé au premier besoin ou quand un
//! projet s'ouvre, rendu après cinq minutes sans travail ni projet ouvert.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use binome_connaissances::sens::{Sens, Vecteur};
use binome_voix::catalogue::Usage;
use binome_voix::gestionnaire::{Manager, State};
use rayon::prelude::*;
use rayon::{ThreadPool, ThreadPoolBuilder};

use super::verrou;

/// Le modèle quitte la mémoire après ce temps sans travail.
const REPOS: Duration = Duration::from_secs(300);

/// De quoi charger le modèle d'un dossier.
pub type Charger = Arc<dyn Fn(&Path) -> Result<Box<dyn Sens>, String> + Send + Sync>;

/// Où en est le modèle sur ce PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Modele {
    Absent,
    Installation,
    /// Installé, dans ce dossier.
    Pret(PathBuf),
}

struct Charge {
    chemin: PathBuf,
    sens: Arc<dyn Sens>,
    dernier: Instant,
}

/// Tant qu'il existe, le modèle chargé ne quitte pas la mémoire.
pub(crate) struct Tenu(#[expect(dead_code, reason = "sa durée compte seule")] Arc<()>);

pub struct MoteurSens {
    modeles: Arc<Manager>,
    charger: RwLock<Charger>,
    charge: Arc<Mutex<Option<Charge>>>,
    /// Les fils de l'indexation, à basse priorité : une question passe devant.
    fond: OnceLock<Option<ThreadPool>>,
    repos: Duration,
    /// Partagé par chaque [`Tenu`].
    tenus: Arc<()>,
}

fn charger(dossier: &Path) -> Result<Box<dyn Sens>, String> {
    #[cfg(feature = "granite")]
    return binome_connaissances::granite::Granite::charger(dossier)
        .map(|g| Box::new(g) as Box<dyn Sens>)
        .map_err(|e| e.to_string());
    #[cfg(not(feature = "granite"))]
    Err(binome_langue::tr!(
        "Binome a été compilé sans la fonction « granite » : {} ne se lit pas",
        dossier.display()
    ))
}

/// La moitié des cœurs : le reste de l'ordinateur continue de répondre.
fn fils_de_fond(coeurs: usize) -> usize {
    (coeurs / 2).max(1)
}

/// La mémoire du modèle, libérée par morceaux, resterait à Binome : 400 Mo
/// que glibc ne rend que si on le lui demande.
fn rendre_au_systeme() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: `malloc_trim` ne touche qu'à la mémoire déjà libérée, et se
    // protège des autres fils.
    unsafe {
        libc::malloc_trim(0);
    }
}

impl MoteurSens {
    pub(crate) fn new(modeles: Arc<Manager>) -> Self {
        Self::avec(modeles, Arc::new(charger), REPOS)
    }

    fn avec(modeles: Arc<Manager>, charger: Charger, repos: Duration) -> Self {
        Self {
            modeles,
            charger: RwLock::new(charger),
            charge: Arc::default(),
            fond: OnceLock::new(),
            repos,
            tenus: Arc::default(),
        }
    }

    /// Garde le modèle en mémoire, une fois chargé, tant que dure ce qu'on
    /// rend.
    pub(crate) fn tenir(&self) -> Tenu {
        Tenu(Arc::clone(&self.tenus))
    }

    pub(crate) fn remplacer(&self, charger: Charger) {
        *self.charger.write().unwrap_or_else(|e| e.into_inner()) = charger;
    }

    pub(crate) fn modele(&self) -> Modele {
        let sens = self
            .modeles
            .catalog()
            .iter()
            .filter(|m| m.usage == Usage::Sens);
        let mut etat = Modele::Absent;
        for m in sens {
            if let Some(chemin) = self.modeles.installed_path(&m.id) {
                return Modele::Pret(chemin);
            }
            let ici = self.modeles.progress(&m.id).map(|p| p.state);
            if ici == Some(State::Downloading) {
                etat = Modele::Installation;
            }
        }
        etat
    }

    /// Le sens d'une question, sans attendre l'indexation.
    pub(crate) fn question(&self, chemin: &Path, texte: &str) -> Result<Vecteur, String> {
        self.charge(chemin)?.vecteur(texte)
    }

    /// Le sens de ces passages, sur la moitié des cœurs ; `None` : `assez` a
    /// répondu oui avant son tour.
    pub(crate) fn passages(
        &self,
        chemin: &Path,
        textes: &[&str],
        assez: impl Fn() -> bool + Sync,
    ) -> Result<Vec<Option<Result<Vecteur, String>>>, String> {
        let sens = self.charge(chemin)?;
        let calculer = |texte: &&str| (!assez()).then(|| sens.vecteur(texte));
        let fond = self.fond.get_or_init(|| {
            let coeurs = std::thread::available_parallelism().map_or(1, usize::from);
            let fils = ThreadPoolBuilder::new()
                .num_threads(fils_de_fond(coeurs))
                .thread_name(|_| "binome-sens".into())
                .start_handler(|_| super::ouvrier::passer_apres_les_autres());
            fils.build().ok()
        });
        Ok(match fond {
            Some(fond) => fond.install(|| textes.par_iter().map(calculer).collect()),
            None => textes.iter().map(calculer).collect(),
        })
    }

    /// Le modèle de ce dossier, chargé s'il ne l'est pas.
    fn charge(&self, chemin: &Path) -> Result<Arc<dyn Sens>, String> {
        let mut charge = verrou(&self.charge);
        if let Some(c) = charge.as_mut().filter(|c| c.chemin == chemin) {
            c.dernier = Instant::now();
            return Ok(Arc::clone(&c.sens));
        }
        let charger = Arc::clone(&self.charger.read().unwrap_or_else(|e| e.into_inner()));
        // Jamais deux modèles à la fois en mémoire.
        *charge = None;
        let sens: Arc<dyn Sens> = charger(chemin)?.into();
        *charge = Some(Charge {
            chemin: chemin.to_path_buf(),
            sens: Arc::clone(&sens),
            dernier: Instant::now(),
        });
        self.veiller();
        Ok(sens)
    }

    /// Le modèle n'est plus là : il quitte la mémoire.
    pub(crate) fn rendre(&self) {
        if verrou(&self.charge).take().is_some() {
            rendre_au_systeme();
        }
    }

    /// Un fil rend le modèle quand il ne sert plus, et finit avec lui.
    fn veiller(&self) {
        let (charge, repos) = (Arc::downgrade(&self.charge), self.repos);
        let tenus = Arc::downgrade(&self.tenus);
        let fil = std::thread::Builder::new().name("binome-sens".into());
        let lance = fil.spawn(move || {
            let mut attendre = repos;
            loop {
                std::thread::sleep(attendre);
                let Some(charge) = charge.upgrade() else {
                    return;
                };
                let mut charge = verrou(&charge);
                let Some(c) = charge.as_ref() else { return };
                // Quelqu'un d'autre que le moteur le tient.
                if tenus.strong_count() > 1 {
                    attendre = repos;
                    continue;
                }
                attendre = repos.saturating_sub(c.dernier.elapsed());
                if attendre.is_zero() {
                    *charge = None;
                    drop(charge);
                    rendre_au_systeme();
                    return;
                }
            }
        });
        if let Err(e) = lance {
            tracing::warn!("le modèle de sens restera en mémoire : {e}");
        }
    }

    #[cfg(test)]
    fn en_memoire(&self) -> bool {
        verrou(&self.charge).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_voix::catalogue;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Compteur(Arc<AtomicUsize>);

    impl Sens for Compteur {
        fn vecteur(&self, texte: &str) -> Result<Vecteur, String> {
            self.0.fetch_add(1, Ordering::SeqCst);
            let mut v = vec![0.0; binome_connaissances::sens::DIMENSIONS];
            v[texte.len() % 7] = 1.0;
            Vecteur::de(&v).ok_or_else(|| "nul".into())
        }
    }

    fn catalogue_sens() -> Vec<catalogue::ModelSpec> {
        catalogue::parse(
            &serde_json::json!([{
                "id": "petit", "name": "P", "engine": "granite", "usage": "sens",
                "languages": "fr", "license": "MIT", "page": "https://x", "why": "w",
                "files": [{ "name": "m", "url": "https://h/m", "size": 3, "sha256": "a".repeat(64) }]
            }])
            .to_string(),
        )
        .unwrap()
    }

    fn moteur(dossier: &Path, repos: Duration) -> (Arc<AtomicUsize>, MoteurSens) {
        let charges = Arc::new(AtomicUsize::new(0));
        let n = Arc::clone(&charges);
        let m = MoteurSens::avec(
            Manager::new(catalogue_sens(), dossier.to_path_buf()),
            Arc::new(move |p| {
                n.fetch_add(1, Ordering::SeqCst);
                if p.ends_with("mauvais") {
                    return Err("illisible".into());
                }
                Ok(Box::new(Compteur(Arc::default())))
            }),
            repos,
        );
        (charges, m)
    }

    #[test]
    fn the_passages_take_half_the_cores() {
        let fils = [1, 2, 4, 8].map(fils_de_fond);
        assert_eq!(fils, [1, 1, 2, 4]);
    }

    /// La mémoire que ce processus occupe vraiment, en octets.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    fn occupe() -> usize {
        let etat = fs::read_to_string("/proc/self/status").unwrap();
        let ligne = etat.lines().find_map(|l| l.strip_prefix("VmRSS:"));
        let kio = ligne.unwrap().trim().trim_end_matches(" kB");
        kio.parse::<usize>().unwrap() * 1024
    }

    /// Libère 128 Mio par morceaux de 1 Kio, sauf un sur 64 : ce qui reste
    /// empêche glibc de tout rendre de lui-même. Dit ce que le système reprend.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    fn rendus() -> usize {
        let mut morceaux: Vec<Option<Box<[u8]>>> = (0..128 * 1024)
            .map(|_| Some(vec![1u8; 1024].into_boxed_slice()))
            .collect();
        for (i, m) in morceaux.iter_mut().enumerate() {
            if i % 64 != 0 {
                *m = None;
            }
        }
        let avant = occupe();
        rendre_au_systeme();
        let rendus = avant.saturating_sub(occupe());
        assert_eq!(morceaux.iter().flatten().count(), 2048);
        rendus
    }

    #[test]
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    fn freed_pieces_go_back_to_the_system() {
        // Un autre test du même processus peut les rendre avant celui-ci : une
        // fois sur plusieurs suffit.
        assert!((0..8).any(|_| rendus() > 64 << 20));
    }

    #[test]
    fn the_model_is_there_once_installed() {
        let d = tempfile::tempdir().unwrap();
        let (_, m) = moteur(d.path(), REPOS);
        assert_eq!(m.modele(), Modele::Absent);
        fs::create_dir(d.path().join("petit")).unwrap();
        fs::write(d.path().join("petit/m"), "abc").unwrap();
        assert_eq!(m.modele(), Modele::Pret(d.path().join("petit")));
    }

    #[test]
    fn someone_who_holds_it_keeps_it_in_memory() {
        let d = tempfile::tempdir().unwrap();
        let (_, m) = moteur(d.path(), Duration::from_millis(20));
        let (un, deux) = (m.tenir(), m.tenir());
        assert!(!m.en_memoire(), "tenir ne charge rien");
        m.question(Path::new("/a"), "x").unwrap();
        drop(un);
        std::thread::sleep(Duration::from_millis(200));
        assert!(m.en_memoire());
        drop(deux);
        let debut = Instant::now();
        while m.en_memoire() {
            assert!(debut.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn it_is_loaded_once_and_leaves_after_a_rest() {
        let d = tempfile::tempdir().unwrap();
        // Un vrai repos ici : sur une machine chargée, un repos court finirait
        // entre deux lignes, et le modèle se chargerait une fois de plus.
        let (charges, m) = moteur(d.path(), REPOS);
        assert!(!m.en_memoire());
        let a = Path::new("/a");
        let v = m.question(a, "x").unwrap();
        let lus = m.passages(a, &["x", "xx"], || false).unwrap();
        assert_eq!(lus.len(), 2);
        assert_eq!(lus[0], Some(Ok(v.clone())));
        assert!(matches!(&lus[1], Some(Ok(autre)) if *autre != v));
        assert_eq!(m.passages(a, &["x"], || true).unwrap(), [None]);
        assert!(m.en_memoire());
        assert_eq!(charges.load(Ordering::SeqCst), 1);
        // Un autre dossier de modèles : un autre exemplaire à la place.
        let b = Path::new("/b");
        m.passages(b, &["x"], || false).unwrap();
        assert_eq!(charges.load(Ordering::SeqCst), 2);

        let (charges, m) = moteur(d.path(), Duration::from_millis(200));
        m.question(a, "x").unwrap();
        // Le repos part de la fin de cet appel, donc jamais avant `debut`.
        let debut = Instant::now();
        m.passages(b, &["x"], || false).unwrap();
        while m.en_memoire() {
            assert!(debut.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(debut.elapsed() >= Duration::from_millis(100));
        let avant = charges.load(Ordering::SeqCst);
        m.question(b, "x").unwrap();
        assert_eq!(charges.load(Ordering::SeqCst), avant + 1);
        m.rendre();
        assert!(!m.en_memoire());
        assert_eq!(
            m.question(Path::new("/mauvais"), "x"),
            Err("illisible".into())
        );
        assert!(!m.en_memoire());
    }
}
