//! Les modèles livrés avec Binome, dans `crates/binome-core/livres/`.

use super::Modele;
pub use super::langues::{livres, livres_en};

/// `(modele.json, html, css, js)` de chaque modèle.
const SOURCES: [(&str, &str, &str, &str); 30] = [
    (
        include_str!("../../livres/kanban/modele.json"),
        include_str!("../../livres/kanban/carte.html"),
        include_str!("../../livres/kanban/carte.css"),
        include_str!("../../livres/kanban/carte.js"),
    ),
    // La même carte, réglée autrement au départ.
    (
        include_str!("../../livres/file-de-taches/modele.json"),
        include_str!("../../livres/kanban/carte.html"),
        include_str!("../../livres/kanban/carte.css"),
        include_str!("../../livres/kanban/carte.js"),
    ),
    (
        include_str!("../../livres/tableau/modele.json"),
        include_str!("../../livres/tableau/carte.html"),
        include_str!("../../livres/tableau/carte.css"),
        include_str!("../../livres/tableau/carte.js"),
    ),
    (
        include_str!("../../livres/graphique/modele.json"),
        include_str!("../../livres/graphique/carte.html"),
        include_str!("../../livres/graphique/carte.css"),
        include_str!("../../livres/graphique/carte.js"),
    ),
    (
        include_str!("../../livres/diagramme/modele.json"),
        include_str!("../../livres/diagramme/carte.html"),
        include_str!("../../livres/diagramme/carte.css"),
        include_str!("../../livres/diagramme/carte.js"),
    ),
    (
        include_str!("../../livres/vue-2d/modele.json"),
        include_str!("../../livres/vue-2d/carte.html"),
        include_str!("../../livres/vue-2d/carte.css"),
        include_str!("../../livres/vue-2d/carte.js"),
    ),
    (
        include_str!("../../livres/vue-3d/modele.json"),
        include_str!("../../livres/vue-3d/carte.html"),
        include_str!("../../livres/vue-3d/carte.css"),
        include_str!("../../livres/vue-3d/carte.js"),
    ),
    (
        include_str!("../../livres/electronique/modele.json"),
        include_str!("../../livres/electronique/carte.html"),
        include_str!("../../livres/electronique/carte.css"),
        include_str!("../../livres/electronique/carte.js"),
    ),
    (
        include_str!("../../livres/idees/modele.json"),
        include_str!("../../livres/idees/carte.html"),
        include_str!("../../livres/idees/carte.css"),
        include_str!("../../livres/idees/carte.js"),
    ),
    (
        include_str!("../../livres/quiz/modele.json"),
        include_str!("../../livres/quiz/carte.html"),
        include_str!("../../livres/quiz/carte.css"),
        include_str!("../../livres/quiz/carte.js"),
    ),
    (
        include_str!("../../livres/predictions/modele.json"),
        include_str!("../../livres/predictions/carte.html"),
        include_str!("../../livres/predictions/carte.css"),
        include_str!("../../livres/predictions/carte.js"),
    ),
    (
        include_str!("../../livres/debat/modele.json"),
        include_str!("../../livres/debat/carte.html"),
        include_str!("../../livres/debat/carte.css"),
        include_str!("../../livres/debat/carte.js"),
    ),
    // L'interface dessine elle-même ces cartes : elles n'ont pas de code.
    (include_str!("../../livres/croquis/modele.json"), "", "", ""),
    (include_str!("../../livres/image/modele.json"), "", "", ""),
    (include_str!("../../livres/flux/modele.json"), "", "", ""),
    (include_str!("../../livres/apercu/modele.json"), "", "", ""),
    (include_str!("../../livres/code/modele.json"), "", "", ""),
    (
        include_str!("../../livres/terminal/modele.json"),
        "",
        "",
        "",
    ),
    (include_str!("../../livres/fichier/modele.json"), "", "", ""),
    (include_str!("../../livres/qualite/modele.json"), "", "", ""),
    (include_str!("../../livres/equipe/modele.json"), "", "", ""),
    (include_str!("../../livres/tournoi/modele.json"), "", "", ""),
    (include_str!("../../livres/hublot/modele.json"), "", "", ""),
    (
        include_str!("../../livres/navigateur/modele.json"),
        "",
        "",
        "",
    ),
    (
        include_str!("../../livres/appareil-electronique/modele.json"),
        "",
        "",
        "",
    ),
    (
        include_str!("../../livres/connaissances/modele.json"),
        "",
        "",
        "",
    ),
    (
        include_str!("../../livres/methodes/modele.json"),
        "",
        "",
        "",
    ),
    (
        include_str!("../../livres/recherche/modele.json"),
        "",
        "",
        "",
    ),
    (
        include_str!("../../livres/thermique/modele.json"),
        include_str!("../../livres/thermique/carte.html"),
        include_str!("../../livres/thermique/carte.css"),
        include_str!("../../livres/thermique/carte.js"),
    ),
    (
        include_str!("../../livres/rust/modele.json"),
        include_str!("../../livres/rust/carte.html"),
        include_str!("../../livres/rust/carte.css"),
        include_str!("../../livres/rust/carte.js"),
    ),
];

/// Le module Rust d'un modèle livré : son id, sa source et ce qu'elle donne,
/// déjà compilé. La carte marche ainsi sans Podman ni Docker. Le refaire :
/// `cargo run -p binome-core --example modules-livres` (docs/rust.md § 7).
const MODULES: [(&str, &str, &[u8]); 2] = [
    (
        "thermique",
        include_str!("../../livres/thermique/carte.rs"),
        include_bytes!("../../livres/thermique/carte.wasm"),
    ),
    (
        "rust",
        include_str!("../../livres/rust/carte.rs"),
        include_bytes!("../../livres/rust/carte.wasm"),
    ),
];

/// Le module déjà compilé de cette source, si c'est celle d'un modèle livré.
pub fn module_livre(source: &str) -> Option<&'static [u8]> {
    MODULES
        .iter()
        .find(|(_, s, _)| *s == source)
        .map(|(_, _, wasm)| *wasm)
}

/// Les modèles livrés tels qu'ils sont écrits, dans l'ordre où l'interface les
/// montre.
pub(super) fn francais() -> Vec<Modele> {
    SOURCES
        .iter()
        .map(|(json, html, css, js)| {
            let mut m: Modele = serde_json::from_str(json).expect("un modèle livré est lisible");
            m.html = html.to_string();
            m.css = css.to_string();
            m.js = js.to_string();
            if let Some((_, rust, _)) = MODULES.iter().find(|(id, ..)| *id == m.id) {
                m.rust = rust.to_string();
            }
            m
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::{Contenu, verifier};
    use super::*;
    use crate::cartes::couleurs_en_dur;

    #[test]
    fn every_shipped_model_is_usable_and_in_the_theme() {
        let ids: Vec<&str> = livres().iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "kanban",
                "file-de-taches",
                "tableau",
                "graphique",
                "diagramme",
                "vue-2d",
                "vue-3d",
                "electronique",
                "idees",
                "quiz",
                "predictions",
                "debat",
                "croquis",
                "image",
                "flux",
                "apercu",
                "code",
                "terminal",
                "fichier",
                "qualite",
                "equipe",
                "tournoi",
                "hublot",
                "navigateur",
                "appareil-electronique",
                "connaissances",
                "methodes",
                "recherche",
                "thermique",
                "rust"
            ]
        );
        for m in livres() {
            let lu = Modele::lire(&serde_json::to_value(m).unwrap()).unwrap();
            assert_eq!(&lu, m);
            assert!(!m.description.is_empty(), "{}", m.id);
            assert_eq!(
                couleurs_en_dur(&m.html, &m.css, &m.js),
                Vec::<String>::new(),
                "{}",
                m.id
            );
            // Sans code : un canevas, ou la carte que l'interface dessine.
            let sans_code = m.canevas.is_some()
                || [
                    "apercu",
                    "code",
                    "terminal",
                    "connaissances",
                    "methodes",
                    "recherche",
                    "qualite",
                    "equipe",
                    "tournoi",
                    "croquis",
                    "image",
                    "fichier",
                    "navigateur",
                    "editeurFlux",
                    "backend",
                ]
                .iter()
                .any(|c| m.manifeste.get(*c).is_some());
            assert_eq!(sans_code, m.js.is_empty(), "{}", m.id);
        }
    }

    #[test]
    fn a_shipped_module_goes_with_its_exact_source() {
        let m = livres().iter().find(|m| m.id == "thermique").unwrap();
        assert!(m.rust.contains("binome::exporter!"));
        assert!(module_livre(&m.rust).unwrap().starts_with(b"\0asm"));
        assert_eq!(module_livre(&format!("{} ", m.rust)), None);
    }

    #[test]
    fn a_shipped_canvas_only_uses_shipped_cards_with_good_parameters() {
        fn parcourir(c: &Contenu) {
            for carte in &c.cartes {
                let m = livres().iter().find(|m| m.id == carte.modele).unwrap();
                let v = verifier(&m.parametres, &Default::default(), &carte.parametres).unwrap();
                m.manifeste(&v).unwrap();
            }
            c.canevas.iter().for_each(|s| parcourir(&s.contenu));
        }
        for m in livres() {
            m.canevas.iter().for_each(parcourir);
        }
    }
}
