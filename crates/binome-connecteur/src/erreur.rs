//! Ce qui peut échouer. Les refus voyagent d'un bout à l'autre comme des
//! codes, jamais comme des phrases : c'est l'interface qui les traduit.

use std::io;

use serde::{Deserialize, Serialize};

pub type Result<T, E = Erreur> = std::result::Result<T, E>;

/// Pourquoi le serveur ne prend pas une machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "camelCase")]
pub enum Refus {
    #[error("le code est faux, périmé ou déjà utilisé")]
    CodeInvalide,
    #[error("cette machine n'est pas inscrite")]
    Inconnue,
    #[error("cette machine a été retirée")]
    Revoquee,
    #[error("le serveur et le connecteur n'ont pas des versions compatibles")]
    Version,
    #[error("le serveur ne peut pas répondre pour l'instant")]
    Indisponible,
}

impl Refus {
    /// Réessayer ne changera rien sans l'humain.
    pub fn definitif(self) -> bool {
        match self {
            Self::CodeInvalide | Self::Inconnue | Self::Revoquee => true,
            Self::Version | Self::Indisponible => false,
        }
    }
}

/// Pourquoi l'autre bout n'ouvre pas un flux.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "camelCase")]
pub enum RefusFlux {
    #[error("cette machine ne permet pas ce genre de travail")]
    NonPermis,
}

/// Pourquoi un fichier n'est pas reçu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "camelCase")]
pub enum RefusFichier {
    #[error("annonce de fichier illisible")]
    Annonce,
    #[error("il n'y a plus la place prévue pour recevoir ce fichier")]
    Place,
    #[error("le fichier reçu n'est pas celui annoncé")]
    Abime,
    #[error("le fichier n'a pas pu être écrit")]
    Ecriture,
}

#[derive(Debug, thiserror::Error)]
pub enum Erreur {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("message illisible : {0}")]
    Message(String),
    #[error("chiffrement : {0}")]
    Chiffrement(String),
    #[error("pas de réponse à temps")]
    Delai,
    #[error("la connexion est coupée")]
    Coupee,
    #[error("{0}")]
    Refus(#[from] Refus),
    #[error("{0}")]
    Flux(#[from] RefusFlux),
    #[error("{0}")]
    Fichier(#[from] RefusFichier),
    #[error("invitation illisible : {0}")]
    Invitation(&'static str),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seul_l_humain_leve_un_refus_definitif() {
        for r in [Refus::CodeInvalide, Refus::Inconnue, Refus::Revoquee] {
            assert!(r.definitif(), "{r}");
        }
        for r in [Refus::Version, Refus::Indisponible] {
            assert!(!r.definitif(), "{r}");
        }
    }

    #[test]
    fn un_refus_voyage_comme_un_code() {
        assert_eq!(
            serde_json::to_string(&Refus::CodeInvalide).unwrap(),
            "\"codeInvalide\""
        );
        assert_eq!(
            serde_json::to_string(&RefusFlux::NonPermis).unwrap(),
            "\"nonPermis\""
        );
    }
}
