//! La carte Code (docs/code.md) : les fichiers du projet, leurs versions, et
//! les propositions de l'humain aux agents. Git est dans `depot`.
//!
//! [`Code`] ne sait rien du fil ni du canevas : il reçoit de quoi lire les
//! réglages et de quoi annoncer un changement. Tout ce qui touche le disque
//! ou les versions passe sous le verrou de l'historique, l'un après l'autre,
//! et jamais sur l'exécuteur tokio.

mod actions;
pub(crate) mod api;
pub(crate) mod api_fichier;
pub(crate) mod arbre;
mod classeur;
pub(crate) mod contenu;
pub(crate) mod copies;
pub(crate) mod disque;
pub(crate) mod fusion;
mod lecture;
mod mesure;
pub(crate) mod outils;
mod propositions;
mod reserves;
pub(crate) mod service;
mod tours;
mod veille;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};

use axum::http::StatusCode;
use binome_core::protocol::ServerMsg;
use binome_langue::tr;
use binome_store::StoreError;
use binome_store::versions::Historique;
use serde::Serialize;

use crate::fichiers::Racines;
use crate::surveillance::Commune;

pub(crate) use lecture::{Fichier, refuser_git};
pub(crate) use tours::EnTour;

/// Où travaille le projet, et ce qu'il permet, au moment où on le demande.
pub(crate) struct Reglages {
    pub(crate) racines: Racines,
    /// La place des versions, en octets ; 0 : ne rien garder.
    pub(crate) limite: u64,
    /// Pourquoi rien ne s'écrit (projet archivé, lecture seule).
    pub(crate) refus: Option<String>,
    /// Minutes sans nouvelles d'un agent avant que ses réservations tombent ;
    /// 0 : jamais.
    pub(crate) reserve: u32,
}

type Source = Box<dyn Fn() -> Result<Reglages, String> + Send + Sync>;
type Annonce = Box<dyn Fn(&ServerMsg) + Send + Sync>;
/// Reçoit les fichiers changés sur le disque ; `None` : beaucoup, ou des
/// dossiers, tout est à relire.
pub(crate) type Suivi = std::sync::Arc<dyn Fn(Option<Vec<String>>) + Send + Sync>;

/// Les fichiers et les versions d'un projet ouvert.
pub(crate) struct Code {
    /// Où les versions se rangent.
    dossier: PathBuf,
    source: Source,
    annonce: Annonce,
    /// Ouvert au premier besoin.
    historique: Mutex<Option<Historique>>,
    /// Les tours en cours.
    tours: Mutex<Vec<tours::Tour>>,
    prochain: AtomicU64,
    /// Un fichier changé à partir de cette date peut l'être par un agent.
    depart: AtomicI64,
    /// Le projet se ferme : plus rien ne se mesure ni ne s'écrit.
    ferme: AtomicBool,
    /// Une carte Code existe.
    carte: AtomicBool,
    /// L'index des connaissances suit le disque aussi : qui prévenir.
    suivi: Mutex<Option<Suivi>>,
    veille: Mutex<Option<Commune>>,
    /// Les dossiers du projet à la dernière surveillance réglée.
    surveilles: Mutex<Option<veille::Dossiers>>,
    /// Une seule action à la fois sur les copies de travail ; pris avant
    /// l'historique.
    copies: Mutex<()>,
    reserves: Mutex<reserves::Reserves>,
}

/// Le fichier du disque n'est plus celui que l'humain a lu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Conflit {
    pub(crate) disque: Fichier,
    pub(crate) fusion: fusion::Fusion,
}

/// Pourquoi une action n'a pas eu lieu.
#[derive(Debug)]
pub(crate) enum Echec {
    Refus(StatusCode, String),
    Conflit(Box<Conflit>),
}

impl Echec {
    /// En une phrase, pour qui ne montre pas de fusion.
    pub(crate) fn texte(&self) -> String {
        match self {
            Echec::Refus(_, t) => t.clone(),
            Echec::Conflit(_) => tr!("le fichier a changé entre-temps, au même endroit").into(),
        }
    }
}

fn invalide(texte: impl Into<String>) -> Echec {
    Echec::Refus(StatusCode::BAD_REQUEST, texte.into())
}

fn interdit(texte: impl Into<String>) -> Echec {
    Echec::Refus(StatusCode::FORBIDDEN, texte.into())
}

fn introuvable(texte: impl Into<String>) -> Echec {
    Echec::Refus(StatusCode::NOT_FOUND, texte.into())
}

impl From<StoreError> for Echec {
    fn from(e: StoreError) -> Self {
        let texte = match e {
            StoreError::Io(e) => return e.into(),
            e => tr!("Versions illisibles : {e}."),
        };
        Echec::Refus(StatusCode::INTERNAL_SERVER_ERROR, texte)
    }
}

impl From<std::io::Error> for Echec {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind::{NotADirectory, NotFound, PermissionDenied};
        match e.kind() {
            NotFound | NotADirectory => introuvable(tr!("Fichier introuvable.")),
            PermissionDenied => interdit(tr!("Le PC refuse l'accès à ce fichier.")),
            _ => Echec::Refus(
                StatusCode::INTERNAL_SERVER_ERROR,
                tr!("Le disque a répondu : {e}."),
            ),
        }
    }
}

impl Code {
    pub(crate) fn new(dossier: PathBuf, source: Source, annonce: Annonce) -> Code {
        Code {
            dossier,
            source,
            annonce,
            historique: Mutex::new(None),
            tours: Mutex::default(),
            prochain: AtomicU64::new(1),
            depart: AtomicI64::new(i64::MAX),
            ferme: AtomicBool::new(false),
            carte: AtomicBool::new(false),
            suivi: Mutex::new(None),
            veille: Mutex::new(None),
            surveilles: Mutex::new(None),
            copies: Mutex::new(()),
            reserves: Mutex::default(),
        }
    }

    /// Le projet se ferme : ce qui est en cours finit, rien ne commence.
    pub(crate) fn fermer(&self) {
        self.ferme.store(true, Ordering::Release);
        *verrou(&self.suivi) = None;
        *verrou(&self.veille) = None;
        // Une mesure en cours s'abrège, puis le dossier peut disparaître.
        *verrou(&self.historique) = None;
        // De même pour une copie en cours.
        drop(verrou(&self.copies));
    }

    fn est_ferme(&self) -> bool {
        self.ferme.load(Ordering::Acquire)
    }

    fn reglages(&self) -> Result<Reglages, Echec> {
        if self.est_ferme() {
            return Err(interdit(tr!("Le projet est fermé.")));
        }
        (self.source)().map_err(interdit)
    }

    /// Les réglages d'un projet où l'on peut écrire.
    fn reglages_pour_ecrire(&self) -> Result<Reglages, Echec> {
        let r = self.reglages()?;
        match r.refus {
            Some(refus) => Err(interdit(refus)),
            None => Ok(r),
        }
    }

    /// L'historique reste-t-il pris plus d'un instant ?
    fn occupe(&self) -> bool {
        for _ in 0..10 {
            if !matches!(self.historique.try_lock(), Err(TryLockError::WouldBlock)) {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        true
    }

    /// Fait `f` avec l'historique, ouvert s'il ne l'est pas encore, sans que
    /// personne d'autre s'en serve.
    fn avec<T>(&self, f: impl FnOnce(&Historique) -> Result<T, Echec>) -> Result<T, Echec> {
        let mut garde = verrou(&self.historique);
        // Fermé pendant l'attente : le dossier du projet n'est peut-être plus.
        if self.est_ferme() {
            return Err(interdit(tr!("Le projet est fermé.")));
        }
        if garde.is_none() {
            *garde = Some(Historique::ouvrir(&self.dossier)?);
        }
        f(garde.as_ref().expect("ouvert juste avant"))
    }

    /// Comme [`Code::avec`] : tout ce que `f` range, ou rien.
    fn en_lot<T>(&self, f: impl FnOnce(&Historique) -> Result<T, Echec>) -> Result<T, Echec> {
        self.avec(|h| h.lot(|| f(h)))
    }

    /// Dit aux clients ce qui a changé.
    fn annoncer(&self, fichiers: Option<Vec<String>>, versions: bool, propositions: bool) {
        (self.annonce)(&ServerMsg::Code {
            fichiers,
            versions,
            git: false,
            propositions,
            copies: false,
            reserves: false,
        });
    }

    /// Dit aux clients que les copies de travail ont changé.
    pub(crate) fn annoncer_copies(&self) {
        (self.annonce)(&ServerMsg::Code {
            fichiers: Some(Vec::new()),
            versions: false,
            git: false,
            propositions: false,
            copies: true,
            reserves: false,
        });
    }

    /// Dit aux clients que les fichiers réservés ont changé.
    fn annoncer_reserves(&self) {
        (self.annonce)(&ServerMsg::Code {
            fichiers: Some(Vec::new()),
            versions: false,
            git: false,
            propositions: false,
            copies: false,
            reserves: true,
        });
    }
}

/// Une panique dans une mesure ne condamne pas les suivantes : la base des
/// versions défait seule ce qui n'était pas fini.
fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod banc;

#[cfg(test)]
mod tests {
    use std::io::{Error, ErrorKind};

    use super::*;

    #[test]
    fn a_disk_error_has_its_status() {
        let statut = |k| match Echec::from(Error::from(k)) {
            Echec::Refus(s, _) => s.as_u16(),
            Echec::Conflit(_) => 0,
        };
        assert_eq!(statut(ErrorKind::NotFound), 404);
        assert_eq!(statut(ErrorKind::NotADirectory), 404);
        assert_eq!(statut(ErrorKind::PermissionDenied), 403);
        assert_eq!(statut(ErrorKind::StorageFull), 500);
        let io = StoreError::Io(ErrorKind::PermissionDenied.into());
        assert!(matches!(Echec::from(io), Echec::Refus(s, _) if s == 403));
        assert!(matches!(
            Echec::from(StoreError::NotFound("x".into())),
            Echec::Refus(s, _) if s == 500
        ));
    }
}
