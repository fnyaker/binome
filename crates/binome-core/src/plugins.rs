//! Ce qu'on retient d'un plugin (voir `docs/plugins.md`) : son nom, sa version
//! et l'empreinte de son contenu.

use serde::{Deserialize, Serialize};

/// La part de Binome dans un paquet, et sa clé dans `extensions`.
pub const PART: &str = "io.github.fnyaker.binome";

const MAX_NOM: usize = 64;

/// Un nom de plugin, tel que le format Agent Plugins le permet. Il sert aussi de
/// nom de dossier : ni `/`, ni point au début.
pub fn est_nom(nom: &str) -> bool {
    let bout = |c: Option<char>| c.is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    nom.len() <= MAX_NOM
        && bout(nom.chars().next())
        && bout(nom.chars().next_back())
        && nom.chars().all(|c| bout(Some(c)) || c == '-' || c == '.')
        && !nom.contains("--")
        && !nom.contains("..")
}

/// Une empreinte SHA-256, en minuscules.
pub fn est_empreinte(texte: &str) -> bool {
    texte.len() == 64
        && texte
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// Un plugin tel qu'un projet, ou l'application, le retient.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Retenu {
    pub nom: String,
    pub version: String,
    pub empreinte: String,
    /// D'où il a été pris, pour le retrouver ailleurs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adresse: Option<String>,
    pub allume: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_also_a_safe_folder() {
        for bon in ["a", "7", "meteo", "io.github.x", "a-b.c-1", &"a".repeat(64)] {
            assert!(est_nom(bon), "{bon}");
        }
        for faux in [
            "",
            ".a",
            "a.",
            "-a",
            "a-",
            "a--b",
            "a..b",
            "A",
            "é",
            "a/b",
            "a b",
            "a_b",
            &"a".repeat(65),
        ] {
            assert!(!est_nom(faux), "{faux}");
        }
    }

    #[test]
    fn a_fingerprint_is_sixty_four_lowercase_digits() {
        let bonne = "0123456789abcdef".repeat(4);
        assert!(est_empreinte(&bonne));
        assert!(!est_empreinte(&bonne[1..]));
        assert!(!est_empreinte(&bonne.replace('a', "g")));
        assert!(!est_empreinte(&bonne.replace('a', "A")));
        assert!(!est_empreinte(&bonne.replace('a', "/")));
    }
}
