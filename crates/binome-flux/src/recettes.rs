//! Une étape « Script » dont le langage est « recette » : elle lance des
//! recettes du projet (voir `docs/apercu.md`), une par ligne, dans l'ordre.

use binome_core::recettes::{DEPLOYER, est_nom};
use binome_langue::tr;

/// Le langage d'un script fait de recettes.
pub const LANGAGE: &str = "recette";

/// Fabriquer les images des services du projet, sans rien lancer.
pub const IMAGE: &str = "image";

/// Lancer les services du projet, et attendre qu'ils répondent.
pub const SERVICES: &str = "services";

/// Une recette à lancer ; `facultative` : passée si le projet ne l'a pas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Voulue {
    pub nom: String,
    pub facultative: bool,
}

pub fn pas_deployer() -> String {
    tr!("« {DEPLOYER} » publie le projet : elle ne se lance pas depuis un flux.")
}

/// Lit une recette par ligne ; « tester? » : seulement si le projet l'a.
pub fn lire(code: &str) -> Result<Vec<Voulue>, String> {
    let mut out = Vec::new();
    for l in code.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let nom = l.trim_end_matches('?').trim_end();
        if nom == DEPLOYER {
            return Err(pas_deployer());
        }
        if !est_nom(nom) {
            return Err(tr!(
                "« {nom} » n'est pas un nom de recette : une par ligne, comme « tester »."
            ));
        }
        out.push(Voulue {
            nom: nom.into(),
            facultative: l.ends_with('?'),
        });
    }
    Ok(out)
}

/// La recette d'une étape « image » ou « services » ; `None` : la première du
/// projet qui lance un fichier Compose.
pub fn une(code: &str) -> Result<Option<String>, String> {
    let mut lues = lire(code)?;
    if lues.len() > 1 {
        return Err(tr!("Une seule recette de services à la fois.").into());
    }
    Ok(lues.pop().map(|v| v.nom))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipes_are_read_one_per_line() {
        let lues = lire("\n construire? \ntester\nmontrer ?\n").unwrap();
        let lues: Vec<(&str, bool)> = lues
            .iter()
            .map(|v| (v.nom.as_str(), v.facultative))
            .collect();
        assert_eq!(
            lues,
            [("construire", true), ("tester", false), ("montrer", true)]
        );
        assert_eq!(lire("  \n"), Ok(vec![]));
        assert_eq!(
            lire("tester\ncargo test").unwrap_err(),
            "« cargo test » n'est pas un nom de recette : une par ligne, comme « tester »."
        );
        assert!(lire("?").is_err());
        for d in ["deployer", "deployer?"] {
            assert!(lire(d).unwrap_err().starts_with("« deployer » publie"));
        }
    }

    #[test]
    fn a_services_step_names_at_most_one_recipe() {
        assert_eq!(une("  "), Ok(None));
        assert_eq!(une(" boutique \n"), Ok(Some("boutique".into())));
        assert_eq!(
            une("a\nb").unwrap_err(),
            "Une seule recette de services à la fois."
        );
        assert!(une("deployer").unwrap_err().contains("publie"));
        assert!(une("docker compose up").is_err());
    }
}
