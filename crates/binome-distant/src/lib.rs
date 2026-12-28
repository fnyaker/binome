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
pub use comptoir::{Comptoir, Distant};
pub use limites::Limites;
pub use passeur::{ECHEC, arreter, passer};
pub use trame::{Image, Secrets, Trame, Travail};

/// Le genre des flux que le serveur ouvre sur le PC. Leur champ `projet` se
/// limite dans un [`binome_connecteur::Permis`].
pub const CONTENEUR: &str = "conteneur";
/// Le genre des flux que le PC ouvre au serveur : une connexion d'un conteneur
/// vers une socket que sa demande a citée.
pub const SOCKET: &str = "socket";
