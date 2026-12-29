//! Ce que partagent le back-end d'une carte, ses tunnels et ses documents (voir
//! `docs/back-end.md` § 2).

use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;

use binome_core::cartes::Manifest;
use tokio::net::UnixListener;

use crate::room::Room;

/// Où le dossier de la prise est monté dans le conteneur, en lecture seule.
pub(crate) const MONTAGE: &str = "/run/carte";

/// La prise d'un back-end qui démarre. Les tunnels et les documents y ouvrent
/// leurs sockets avant le lancement, et les ferment quand leur garde est lâchée.
#[allow(dead_code)] // les tunnels et les documents liront la carte et sa salle
pub(crate) struct Prise {
    pub(crate) room: Arc<Room>,
    pub(crate) carte: String,
    pub(crate) manifeste: Manifest,
    /// Le dossier du moteur, vide au départ, à ce lancement seulement.
    pub(crate) dossier: PathBuf,
}

impl Prise {
    /// Ouvre la socket `nom`. Le conteneur n'a pas toujours l'utilisateur du
    /// moteur, et n'a aucun droit de passer outre : elle s'ouvre à tous, dans un
    /// dossier que seuls le moteur et ce conteneur atteignent.
    pub(crate) fn ecouter(&self, nom: &str) -> io::Result<UnixListener> {
        let chemin = self.dossier.join(nom);
        let ecoute = UnixListener::bind(&chemin)?;
        std::fs::set_permissions(chemin, std::fs::Permissions::from_mode(0o666))?;
        Ok(ecoute)
    }
}
