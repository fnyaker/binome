//! Les flux de travail (voir `docs/flux.md`) : ce qui se calcule sans rien
//! lancer. Un flux est un graphe d'étapes ; ce crate le lit et l'écrit (JSON
//! et document du projet), le vérifie, remplit ses gabarits `{{ … }}`, décide
//! quelle étape part et range ses étapes à l'écran. Exécuter une étape est le
//! travail du serveur.

pub mod condition;
pub mod declencheurs;
pub mod disposition;
pub mod doc;
pub mod ecarts;
pub mod gabarit;
pub mod livres;
pub mod marche;
pub mod modele;
pub mod recettes;
pub mod reponse;
pub mod verifier;

pub use modele::{Champ, Flux, Lien, Noeud, Sorte, Type};
