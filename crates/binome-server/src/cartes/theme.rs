//! `guide_theme` : ce que `/binome.css` donne à une carte, pour un agent qui ne
//! peut pas l'ouvrir (voir `docs/theme.md`). Les jetons se lisent dans la
//! feuille elle-même : la liste ne peut pas vieillir.

use binome_langue::{dire, texte, tr};
use serde_json::{Value, json};

const JETONS: &str = include_str!("../../../../web/src/theme/jetons.css");

/// Les classes, et ce qu'elles font.
const CLASSES: [(&str, &str); 8] = [
    (
        "button.primaire, button.danger, button.discret",
        texte!("bouton principal, qui détruit, sans cadre"),
    ),
    (
        ".puce, .puce[aria-pressed=\"true\"]",
        texte!("puce, et puce choisie (remplie et cochée)"),
    ),
    (
        ".onglets > [aria-selected=\"true\"]",
        texte!("onglets en pilules, et celui qui est ouvert"),
    ),
    (".etiquette", texte!("petite étiquette en capitales")),
    (
        ".mono",
        texte!("données : ids, durées, chiffres de même largeur"),
    ),
    (
        ".carte, .menu, .dialogue",
        texte!("surfaces posées, de la plus basse à la plus haute"),
    ),
    (".vide", texte!("état vide")),
    (
        ".erreur",
        texte!("état d'erreur : un titre, un <p> pour la cause, un bouton"),
    ),
];

pub(crate) fn tool_list() -> Vec<Value> {
    vec![json!({
        "name": "guide_theme",
        "description": tr!("À lire avant d'écrire le style d'une carte : les classes et les jetons (couleurs, tailles, espacements) de /binome.css, que chaque carte charge déjà."),
        "inputSchema": { "type": "object", "properties": {} }
    })]
}

/// Les jetons de la feuille, dans son ordre : leur nom, et leur valeur quand
/// elle ne dépend pas du thème. Les deux palettes n'y sont pas : une carte
/// prend les rôles.
fn jetons(feuille: &str) -> Vec<String> {
    let bloc = feuille.split(":root {").nth(1).unwrap_or_default();
    let bloc = bloc.split("\n}").next().unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    for declaration in bloc.split(';') {
        // Un commentaire peut précéder le nom.
        let declaration = declaration.rsplit("*/").next().unwrap_or_default();
        let Some((nom, valeur)) = declaration.trim().split_once(':') else {
            continue;
        };
        let palette = nom.starts_with("--encre-") || nom.starts_with("--papier-");
        if !nom.starts_with("--") || palette {
            continue;
        }
        let valeur = valeur.trim();
        let calculee = valeur.contains('(') || valeur.contains('\n');
        out.push(if calculee {
            nom.to_string()
        } else {
            format!("{nom} ({valeur})")
        });
    }
    out
}

pub(crate) fn guide() -> String {
    let classes: Vec<String> = CLASSES
        .iter()
        .map(|(c, quoi)| format!("- {c} : {}", dire(quoi)))
        .collect();
    tr!(
        "Chaque carte charge déjà /binome.css : n'ajoute pas de <link>. Boutons, champs, listes, tableaux, titres et liens écrits en HTML simple sont déjà dans le thème, en clair comme en sombre. N'écris aucune couleur : prends un jeton, var(--text) en CSS, ou binome.theme.couleur(\"text\") pour un dessin (Chart.js, D3, canvas).\n\nClasses :\n{}\n\nJetons (leur valeur entre parenthèses quand elle ne dépend pas du thème) :\n{}",
        classes.join("\n"),
        jetons(JETONS).join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMPOSANTS: &str = include_str!("../../../../web/src/theme/composants.css");

    #[test]
    fn the_guide_names_every_token_and_no_palette() {
        assert_eq!(
            jetons(
                "/* x */\n:root {\n  /* a : b; */\n  --encre-x: #000;\n  --papier-x: #fff;\n  color-scheme: light dark;\n  /* Un rôle. */\n  --text: light-dark(var(--a), var(--b));\n  --space-2: 2px;\n  --police:\n    \"A\",\n    \"B\";\n}\n:root { --space-2: 3px; }"
            ),
            ["--text", "--space-2 (2px)", "--police"]
        );
        let guide = guide();
        for jeton in [
            "--text,",
            "--accent-surface,",
            "--space-8 (8px)",
            "--serie-8,",
        ] {
            assert!(guide.contains(jeton), "{jeton} : {guide}");
        }
        assert!(
            !guide.contains("--encre-") && !guide.contains("#"),
            "{guide}"
        );
    }

    #[test]
    fn every_class_of_the_guide_exists() {
        for (classes, _) in CLASSES {
            for c in classes.split(", ") {
                assert!(COMPOSANTS.contains(c), "{c}");
            }
        }
        assert!(guide().contains("- .vide : état vide\n"));
    }
}
