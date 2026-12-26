//! Le modèle de la recherche par le sens (docs/connaissances.md § 2) : un seul
//! exemplaire pour toute l'application, chargé au premier besoin, rendu après
//! cinq minutes sans travail.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use binome_connaissances::sens::{Sens, Vecteur};
use binome_voix::catalogue::Usage;
use binome_voix::gestionnaire::{Manager, State};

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
    sens: Box<dyn Sens>,
    dernier: Instant,
}

/// Une question en attente, comptée même si le modèle panique.
struct Presse<'a>(&'a AtomicUsize);

impl<'a> Presse<'a> {
    fn nouvelle(n: &'a AtomicUsize) -> Self {
        n.fetch_add(1, Ordering::AcqRel);
        Self(n)
    }
}

impl Drop for Presse<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

pub struct MoteurSens {
    modeles: Arc<Manager>,
    charger: RwLock<Charger>,
    charge: Arc<Mutex<Option<Charge>>>,
    /// Les questions qui attendent le modèle : l'indexation leur laisse la place.
    presses: AtomicUsize,
    repos: Duration,
}

#[cfg(feature = "granite")]
fn charger(dossier: &Path) -> Result<Box<dyn Sens>, String> {
    use binome_connaissances::granite::Granite;
    Granite::charger(dossier)
        .map(|g| Box::new(g) as Box<dyn Sens>)
        .map_err(|e| e.to_string())
}

#[cfg(not(feature = "granite"))]
fn charger(_: &Path) -> Result<Box<dyn Sens>, String> {
    Err("Binome a été compilé sans la fonction « granite »".into())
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
            presses: AtomicUsize::new(0),
            repos,
        }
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

    /// Le sens d'une question : elle passe devant l'indexation.
    pub(crate) fn question(&self, chemin: &Path, texte: &str) -> Result<Vecteur, String> {
        let _presse = Presse::nouvelle(&self.presses);
        self.vecteur(chemin, texte)
    }

    /// Le sens d'un passage, quand aucune question n'attend.
    pub(crate) fn passage(&self, chemin: &Path, texte: &str) -> Result<Vecteur, String> {
        while self.presses.load(Ordering::Acquire) > 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.vecteur(chemin, texte)
    }

    fn vecteur(&self, chemin: &Path, texte: &str) -> Result<Vecteur, String> {
        let mut charge = verrou(&self.charge);
        if charge.as_ref().is_none_or(|c| c.chemin != chemin) {
            let charger = Arc::clone(&self.charger.read().unwrap_or_else(|e| e.into_inner()));
            // Jamais deux modèles à la fois en mémoire.
            *charge = None;
            let sens = charger(chemin)?;
            *charge = Some(Charge {
                chemin: chemin.to_path_buf(),
                sens,
                dernier: Instant::now(),
            });
            self.veiller();
        }
        let c = charge.as_mut().expect("chargé juste avant");
        let v = c.sens.vecteur(texte);
        c.dernier = Instant::now();
        v
    }

    /// Le modèle n'est plus là : il quitte la mémoire.
    pub(crate) fn rendre(&self) {
        *verrou(&self.charge) = None;
    }

    /// Un fil rend le modèle quand il ne sert plus, et finit avec lui.
    fn veiller(&self) {
        let (charge, repos) = (Arc::downgrade(&self.charge), self.repos);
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
                attendre = repos.saturating_sub(c.dernier.elapsed());
                if attendre.is_zero() {
                    *charge = None;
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

    struct Compteur(Arc<AtomicUsize>);

    impl Sens for Compteur {
        fn vecteur(&mut self, texte: &str) -> Result<Vecteur, String> {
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
    fn the_model_is_there_once_installed() {
        let d = tempfile::tempdir().unwrap();
        let (_, m) = moteur(d.path(), REPOS);
        assert_eq!(m.modele(), Modele::Absent);
        fs::create_dir(d.path().join("petit")).unwrap();
        fs::write(d.path().join("petit/m"), "abc").unwrap();
        assert_eq!(m.modele(), Modele::Pret(d.path().join("petit")));
    }

    #[test]
    fn it_is_loaded_once_and_leaves_after_a_rest() {
        let d = tempfile::tempdir().unwrap();
        let (charges, m) = moteur(d.path(), Duration::from_millis(200));
        assert!(!m.en_memoire());
        let a = Path::new("/a");
        let v = m.question(a, "x").unwrap();
        assert_eq!(m.passage(a, "x").unwrap(), v);
        assert!(m.en_memoire());
        assert_eq!(charges.load(Ordering::SeqCst), 1);
        // Un autre dossier de modèles : un autre exemplaire à la place.
        m.passage(Path::new("/b"), "x").unwrap();
        assert_eq!(charges.load(Ordering::SeqCst), 2);
        let debut = Instant::now();
        while m.en_memoire() {
            assert!(debut.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(debut.elapsed() >= Duration::from_millis(100));
        m.question(a, "x").unwrap();
        assert_eq!(charges.load(Ordering::SeqCst), 3);
        m.rendre();
        assert!(!m.en_memoire());
        assert_eq!(
            m.question(Path::new("/mauvais"), "x"),
            Err("illisible".into())
        );
        assert!(!m.en_memoire());
        assert_eq!(m.presses.load(Ordering::SeqCst), 0);
    }
}
