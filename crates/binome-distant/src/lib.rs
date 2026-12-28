//! Lance un sous-conteneur sur une machine reliée, comme s'il tournait ici :
//! voir `docs/conteneurs-distants.md`.
//!
//! Au serveur, [`Comptoir`] rend une commande ordinaire, dont l'entrée, la
//! sortie et le code de fin sont ceux du conteneur. Cette commande est
//! [`passer`]. Sur le PC, [`Atelier`] lance le conteneur et tient les limites
//! que son humain a choisies.

mod atelier;
mod comptoir;
mod limites;
mod passeur;
mod prises;
mod trame;

pub use atelier::{Atelier, Dossiers, DossiersVides, Pret};
pub use comptoir::{Comptoir, Distant, Gel, offre};
pub use limites::Limites;
pub use passeur::{ECHEC, arreter, passer};
pub use trame::{Foyer, Image, Offre, Secrets, Trame, Travail};

/// Le genre des flux que le serveur ouvre sur le PC. Leur champ `projet` se
/// limite dans un [`binome_connecteur::Permis`].
pub const CONTENEUR: &str = "conteneur";
/// Le genre des flux que le PC ouvre au serveur : une connexion d'un conteneur
/// vers une socket que sa demande a citée.
pub const SOCKET: &str = "socket";
/// Le genre des flux où passe le dossier d'un projet (`binome-miroir`). Même
/// champ `projet`.
pub const DOSSIER: &str = "dossier";
/// Le genre du flux où le PC demande à s'éteindre : le serveur y raconte les
/// étapes ([`Trame::Etape`]), jusqu'à [`Trame::Fin`]. Champ `forcer` : arrêter
/// même sans le dernier échange.
pub const ETEINDRE: &str = "eteindre";
/// Le genre d'un flux où le PC dit ce qu'il accepte : une [`Trame::Offre`].
pub const OFFRE: &str = "offre";
