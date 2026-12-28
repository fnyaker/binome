//! Les machines de Binome et ce qui y tourne (voir `docs/machines.md`).
//!
//! Une seule façon de demander un conteneur ([`Demande`]), pour les fils
//! d'agents, les cartes, les bureaux, les services et les recettes. Le
//! [`Parc`] choisit la machine, compte les places et tient la file d'attente.
//! Rien n'est lancé ici : le moteur ou le connecteur exécute la réponse.

mod demande;
mod parc;

pub use demande::{Besoins, Choix, Coeurs, Demande, Genre, Maximum, Reseau, Vie, verifier_nom};
pub use parc::{Depart, Machine, Parc, Reponse, SERVEUR};
