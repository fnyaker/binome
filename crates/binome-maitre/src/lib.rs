//! Le conteneur d'un projet : un conteneur sans droits par projet, avec Podman
//! dedans, où tournent les sous-conteneurs du projet (agents, recettes,
//! services). Voir `docs/conteneur-de-projet.md`.
//!
//! La crate fabrique des lignes de commande et lit des réponses : elle ne lance
//! rien et ne choisit pas la machine. Rien ici ne donne `--privileged`, un droit
//! d'administrateur ou la socket d'un moteur de conteneurs.

pub mod devcontainer;
pub mod image;
pub mod machine;
pub mod modele;
pub mod projet;
pub mod sous;

pub use binome_agents::AcpCommand as Commande;
pub use binome_agents::container::{Mount, Runtime as Moteur, RuntimeKind as Genre};

/// `<moteur> <arguments…>`.
fn commande(moteur: &Moteur, args: Vec<String>) -> Commande {
    Commande {
        program: moteur.path.clone(),
        args,
        env: vec![],
    }
}

/// Des arguments en texte.
fn mots<const N: usize>(mots: [&str; N]) -> [String; N] {
    mots.map(String::from)
}

/// Un nom que les moteurs acceptent, et qui ne peut pas passer pour une option
/// ni sortir d'un dossier : lettres, chiffres, `-`, `_` et `.`, un caractère
/// alphanumérique d'abord, 63 au plus.
pub fn nom_valable(nom: &str) -> bool {
    nom.len() <= 63
        && nom.starts_with(|c: char| c.is_ascii_alphanumeric())
        && nom
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

#[cfg(test)]
pub(crate) mod essais {
    use super::*;

    pub fn podman() -> Moteur {
        Moteur {
            kind: Genre::Podman,
            path: "/usr/bin/podman".into(),
        }
    }

    pub fn docker() -> Moteur {
        Moteur {
            kind: Genre::Docker,
            path: "/usr/bin/docker".into(),
        }
    }

    /// La ligne entière, pour comparer d'un coup.
    pub fn ligne(c: &Commande) -> String {
        c.args.join(" ")
    }

    #[test]
    fn a_name_cannot_pass_for_an_option_or_a_path() {
        for bon in ["a", "web-1", "Base_de.donnees", &"a".repeat(63)] {
            assert!(nom_valable(bon), "{bon}");
        }
        for mauvais in [
            "",
            "-v",
            ".",
            "..",
            "_a",
            "a/b",
            "a b",
            "é",
            "a:b",
            &"a".repeat(64),
        ] {
            assert!(!nom_valable(mauvais), "{mauvais}");
        }
    }
}
