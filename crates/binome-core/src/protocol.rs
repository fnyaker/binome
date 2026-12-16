//! Protocole WebSocket entre le moteur et ses clients.
//!
//! - Trames **binaires** : un octet d'étiquette suivi d'une charge Loro.
//! - Trames **texte** : messages de contrôle JSON ([`ClientMsg`], [`ServerMsg`]).
//!
//! Déroulé : le client envoie `hello`, le serveur répond par `welcome` puis par
//! un instantané binaire ; ensuite chaque côté envoie ses mises à jour Loro au
//! fil de l'eau.

use serde::{Deserialize, Serialize};

use crate::{Actor, CoreError, Result};

pub const TAG_UPDATE: u8 = 1;
pub const TAG_SNAPSHOT: u8 = 2;

/// Trame binaire décodée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    /// Mise à jour Loro incrémentale.
    Update(Vec<u8>),
    /// État complet du projet, envoyé à la connexion.
    Snapshot(Vec<u8>),
}

impl Frame {
    pub fn encode(&self) -> Vec<u8> {
        let (tag, body) = match self {
            Frame::Update(b) => (TAG_UPDATE, b),
            Frame::Snapshot(b) => (TAG_SNAPSHOT, b),
        };
        let mut out = Vec::with_capacity(body.len() + 1);
        out.push(tag);
        out.extend_from_slice(body);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let (&tag, body) = bytes
            .split_first()
            .ok_or_else(|| CoreError::BadFrame("trame vide".into()))?;
        match tag {
            TAG_UPDATE => Ok(Frame::Update(body.to_vec())),
            TAG_SNAPSHOT => Ok(Frame::Snapshot(body.to_vec())),
            t => Err(CoreError::BadFrame(format!("étiquette inconnue {t}"))),
        }
    }
}

/// Messages de contrôle envoyés par un client.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ClientMsg {
    /// Premier message obligatoire : qui se connecte.
    Hello { actor: Actor },
    /// État de présence libre (canevas affiché, curseur, sélection…).
    Presence { state: serde_json::Value },
}

/// Messages de contrôle envoyés par le serveur.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ServerMsg {
    /// Réponse à `hello` : les acteurs déjà présents.
    Welcome {
        peers: Vec<Peer>,
    },
    /// Un acteur a rejoint le projet ou changé sa présence.
    Presence {
        peer: Peer,
    },
    /// Un acteur a quitté le projet.
    Leave {
        actor_id: String,
    },
    Error {
        message: String,
    },
    /// Le projet n'est plus disponible (supprimé) : le client se déconnecte.
    Closed {
        reason: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Peer {
    pub actor: Actor,
    #[serde(default)]
    pub state: serde_json::Value,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        for f in [Frame::Update(vec![1, 2, 3]), Frame::Snapshot(vec![])] {
            assert_eq!(Frame::decode(&f.encode()).unwrap(), f);
        }
        assert!(Frame::decode(&[]).is_err());
        assert!(Frame::decode(&[9, 1]).is_err());
    }

    #[test]
    fn client_msg_json_shape() {
        let m: ClientMsg = serde_json::from_str(
            r#"{"type":"hello","actor":{"id":"a","name":"Maître","kind":"human"}}"#,
        )
        .unwrap();
        assert!(matches!(m, ClientMsg::Hello { .. }));
        let s = serde_json::to_string(&ServerMsg::Leave {
            actor_id: "a".into(),
        })
        .unwrap();
        assert_eq!(s, r#"{"type":"leave","actorId":"a"}"#);
    }
}
