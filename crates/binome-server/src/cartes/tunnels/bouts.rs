//! Un bout de tunnel vu du relais : ce qui l'attend, et la place qu'il a.

use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};

use super::Qui;

/// Ce qu'un bout peut avoir en attente avant que l'émetteur attende, en octets.
/// Un message plus gros prend toute la place.
pub(super) const PLACE: usize = 2 * 1024 * 1024;
/// Ce que coûte un message en plus de ses octets : mille petits ont un prix.
const COUT: usize = 1024;

/// La place que prend un message.
pub(super) fn cout(message: &Bytes) -> usize {
    (message.len() + COUT).min(PLACE)
}

/// Ce qui arrive à un bout, dans l'ordre.
#[derive(Debug)]
pub(super) enum Arrivee {
    /// Quelqu'un est en face, ou plus personne.
    Ouvert(bool),
    /// Sa place se rend quand il est lu.
    Message(Bytes, OwnedSemaphorePermit),
    /// Le dernier message direct, à prendre par [`Boite::dernier`] au moment
    /// de l'envoyer.
    Direct,
}

pub(super) struct Bout {
    pub(super) id: u64,
    pub(super) qui: Qui,
    arrivees: mpsc::UnboundedSender<Arrivee>,
    place: Arc<Semaphore>,
    dernier: Arc<Mutex<Option<Bytes>>>,
}

/// L'autre côté d'un [`Bout`] : ce que lit la page ou le back-end.
pub(super) struct Boite {
    arrivees: mpsc::UnboundedReceiver<Arrivee>,
    dernier: Arc<Mutex<Option<Bytes>>>,
}

impl Bout {
    pub(super) fn new(id: u64, qui: Qui) -> (Bout, Boite) {
        let (tx, rx) = mpsc::unbounded_channel();
        let dernier = Arc::new(Mutex::new(None));
        let bout = Bout {
            id,
            qui,
            arrivees: tx,
            place: Arc::new(Semaphore::new(PLACE)),
            dernier: dernier.clone(),
        };
        let boite = Boite {
            arrivees: rx,
            dernier,
        };
        (bout, boite)
    }

    pub(super) fn dire_ouvert(&self, ouvert: bool) {
        let _ = self.arrivees.send(Arrivee::Ouvert(ouvert));
    }

    /// Ajoute un message, une fois qu'il y a de la place ; rien si le bout se
    /// ferme.
    pub(super) async fn ajouter(&self, message: Bytes) {
        let n = cout(&message) as u32;
        if let Ok(place) = self.place.clone().acquire_many_owned(n).await {
            let _ = self.arrivees.send(Arrivee::Message(message, place));
        }
    }

    /// Un message direct : il remplace celui qui n'est pas encore parti.
    pub(super) fn remplacer(&self, message: Bytes) {
        let mut dernier = self.dernier.lock().unwrap();
        if dernier.replace(message).is_none() {
            let _ = self.arrivees.send(Arrivee::Direct);
        }
    }

    /// Personne n'attend plus de place ici.
    pub(super) fn fermer(&self) {
        self.place.close();
    }
}

impl Boite {
    /// Ce qui arrive ensuite ; `None` : le bout est retiré.
    pub(super) async fn suivante(&mut self) -> Option<Arrivee> {
        self.arrivees.recv().await
    }

    pub(super) fn dernier(&self) -> Option<Bytes> {
        self.dernier.lock().unwrap().take()
    }
}
