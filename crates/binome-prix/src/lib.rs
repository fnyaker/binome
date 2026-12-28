//! Ce que coûtent les modèles au prix de l'API (voir `docs/couts.md` § 4).
//!
//! Sans réseau ni base de données : on lui donne le contenu de
//! <https://models.dev/api.json>, ou elle se sert du tarif réduit livré avec
//! elle. Un nom inconnu ou ambigu n'a pas de prix : rien n'est deviné.

mod calcul;
mod lecture;
mod noms;

pub use calcul::{Estimation, Jetons, TOURS_MIN, Tache, estimer};
pub use lecture::{Palier, Prix, Tarif, Tarifs, reduire};
pub use noms::Trouve;
