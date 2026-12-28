//! Ce que partagent le back-end d'une carte, ses tunnels et ses documents (voir
//! `docs/back-end.md` § 2).

use std::path::PathBuf;
use std::sync::Arc;

use binome_core::cartes::Manifest;

use crate::room::Room;

/// Où le dossier de la prise est monté dans le conteneur, en lecture seule.
#[allow(dead_code)] // le lancement du conteneur s'en servira
pub(crate) const MONTAGE: &str = "/run/carte";

/// La prise d'un back-end qui démarre. Les tunnels et les documents y ouvrent
/// leurs sockets avant le lancement, et les ferment quand leur garde est lâchée.
#[allow(dead_code)] // construite par le lancement du conteneur
pub(crate) struct Prise {
    pub(crate) room: Arc<Room>,
    pub(crate) carte: String,
    pub(crate) manifeste: Manifest,
    /// Le dossier du moteur, vide au départ, à ce lancement seulement.
    pub(crate) dossier: PathBuf,
}
