//! Un bout tenu par le moteur, à la place de la page de la carte : le bureau de
//! Hublot (voir `docs/hublot.md` § 6).

use std::sync::Arc;

use axum::body::Bytes;
use binome_core::cartes;

use super::bouts::{Arrivee, Boite};
use super::{Cote, Inscription, Qui};
use crate::room::Room;

pub(crate) struct Interne {
    bout: Inscription,
    boite: Boite,
}

pub(crate) enum Recu {
    /// Le back-end est en face, ou n'y est plus.
    Ouvert(bool),
    Message(Bytes),
}

impl Interne {
    /// Prend le côté page de ce tunnel ; `None` si la carte ne le déclare pas,
    /// ou si le projet est fermé.
    pub(crate) fn ouvrir(room: &Arc<Room>, carte: &str, nom: &str) -> Option<Interne> {
        let c = room.read(|doc| cartes::lire(doc, carte)).ok()?;
        let qui = Qui::new(&c, c.manifeste.tunnel(nom)?, Cote::Page);
        let (bout, boite) = room.ouvrir_bout(qui)?;
        Some(Interne { bout, boite })
    }

    /// De quoi envoyer pendant qu'on attend la suite.
    pub(crate) fn separer(self) -> (Envoi, Reception) {
        (Envoi(self.bout), Reception(self.boite))
    }
}

pub(crate) struct Envoi(Inscription);

impl Envoi {
    /// `false` : le tunnel est fermé.
    pub(crate) async fn envoyer(&self, message: Bytes) -> bool {
        self.0.diffuser(message).await
    }
}

pub(crate) struct Reception(Boite);

impl Reception {
    /// `None` : le tunnel est fermé.
    pub(crate) async fn suivant(&mut self) -> Option<Recu> {
        loop {
            match self.0.suivante().await? {
                Arrivee::Ouvert(oui) => return Some(Recu::Ouvert(oui)),
                Arrivee::Message(m, _place) => return Some(Recu::Message(m)),
                Arrivee::Direct => {
                    if let Some(m) = self.0.dernier() {
                        return Some(Recu::Message(m));
                    }
                }
            }
        }
    }
}
