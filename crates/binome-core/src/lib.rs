//! Modèle de données de Binome.
//!
//! Chaque projet est un unique document [Loro](https://loro.dev) partagé entre
//! le moteur, l'interface web et, plus tard, les agents. Ce crate définit :
//!
//! - le **schéma** du document (quels conteneurs, quelles clés) ;
//! - des **opérations typées** pour le modifier côté Rust (utilisées par le
//!   serveur et, au jalon M1, par l'agent) ;
//! - le **protocole** échangé sur le WebSocket.

pub mod apprentissage;
pub mod bus;
pub mod cadres;
pub mod cartes;
pub mod changes;
pub mod compose;
pub mod croquis;
pub mod defauts;
pub mod echange;
pub mod essais;
pub mod fichiers;
pub mod historique;
pub mod images;
pub mod memoire;
pub mod modeles;
pub mod moments;
pub mod observations;
pub mod ops;
pub mod places;
pub mod plugins;
pub mod projets;
pub mod protocol;
pub mod recettes;
pub mod rust;
pub mod schema;

use binome_langue::tr;
pub use loro;
use serde::{Deserialize, Serialize};

/// Qui agit sur un projet : l'humain dans son navigateur ou un agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Actor {
    pub id: String,
    pub name: String,
    pub kind: ActorKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActorKind {
    Human,
    Agent,
    System,
}

impl Actor {
    /// L'acteur utilisé par le moteur lui-même (création de projet, migrations).
    pub fn system() -> Self {
        Self {
            id: "system".into(),
            name: "Binome".into(),
            kind: ActorKind::System,
        }
    }
}

/// Génère un identifiant court et unique pour un objet du projet.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..12].to_string()
}

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("{}", tr!("erreur Loro : {}", .0))]
    Loro(#[from] loro::LoroError),
    #[error("{}", tr!("objet introuvable : {}", .0))]
    NotFound(String),
    #[error("{}", tr!("trame invalide : {}", .0))]
    BadFrame(String),
    /// Une demande refusée, dite telle quelle à qui l'a faite.
    #[error("{0}")]
    Refus(String),
}

pub type Result<T, E = CoreError> = std::result::Result<T, E>;
