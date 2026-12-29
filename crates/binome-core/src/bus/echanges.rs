//! Les échanges standard entre cartes (voir `docs/echanges.md`) : les types
//! de données que le manifeste nomme à la place d'un schéma, le guide que
//! lisent les agents, et les conseils sur les sujets d'une carte.

use binome_langue::donnees::{self, ParLangue};
use binome_langue::tr;
use serde::Deserialize;
use serde_json::Value;

use super::{Carte, Sujet};

/// Un type d'échange : ce qu'une donnée du bus contient.
#[derive(Debug, Deserialize)]
pub struct TypeEchange {
    pub nom: String,
    /// À quoi il sert, en quelques mots.
    pub role: String,
    pub schema: Value,
    pub exemple: Value,
}

/// Les données et les documents livrés, et leur anglais (`docs/langues.md` § 5).
const TYPES: &str = include_str!("echanges.json");
const TYPES_EN: &str = include_str!("echanges.en.json");
const GUIDE: &str = include_str!("guide.md");
const GUIDE_EN: &str = include_str!("guide.en.md");

/// Les types d'échange, dans l'ordre où le guide les montre.
pub fn types() -> &'static [TypeEchange] {
    static LUS: ParLangue<Vec<TypeEchange>> = ParLangue::new(|code| {
        let mut v: Value = serde_json::from_str(TYPES).expect("les types sont lisibles");
        if code == "en" {
            donnees::traduire(&mut v, "champs", &donnees::catalogue(TYPES_EN));
        }
        serde_json::from_value(v).expect("les types sont lisibles")
    });
    LUS.lire()
}

/// Le schéma d'un type ; l'erreur donne les types possibles.
pub fn schema_du_type(nom: &str) -> Result<&'static Value, String> {
    match types().iter().find(|t| t.nom == nom) {
        Some(t) => Ok(&t.schema),
        None => {
            let noms: Vec<&str> = types().iter().map(|t| t.nom.as_str()).collect();
            Err(tr!(
                "type d'échange inconnu : « {nom} » (types : {})",
                noms.join(", ")
            ))
        }
    }
}

/// Le mode d'emploi des échanges, pour les agents.
pub fn guide() -> String {
    let types: Vec<String> = types()
        .iter()
        .map(|t| tr!("- {} : {}. Exemple : {}", t.nom, t.role, t.exemple))
        .collect();
    tr!(
        "{}\nTypes (des clés en plus sont permises ; si aucun ne va, donne ton schéma JSON) :\n{}",
        donnees::document(GUIDE, &[("en", GUIDE_EN)]),
        types.join("\n")
    )
}

impl Sujet {
    /// Le type d'échange que nomme le manifeste.
    pub fn type_echange(&self) -> Option<&str> {
        self.schema.as_ref()?.as_str()
    }
}

/// Ce qu'on dit à l'agent des sujets de la carte `id` : ceux qui n'ont pas de
/// type, et ceux qu'une autre carte déclare avec un autre.
pub fn conseils(cartes: &[Carte], id: &str) -> Vec<String> {
    let sujets = |c: &Carte| -> Vec<Sujet> {
        let m = &c.manifeste;
        m.publie.iter().chain(&m.ecoute).cloned().collect()
    };
    let Some(carte) = cartes.iter().find(|c| c.element.id == id) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for s in sujets(carte) {
        // Un schéma à soi dit déjà ce que contient la donnée.
        let mien = s.type_echange();
        if s.schema.is_some() && mien.is_none() {
            continue;
        }
        let autre = cartes.iter().filter(|c| c.element.id != id).find_map(|c| {
            let autre = sujets(c).into_iter().find(|a| {
                a.nom == s.nom && a.type_echange().is_some() && a.type_echange() != mien
            })?;
            Some((autre, c.element.text.trim().to_string()))
        });
        let conseil = match autre {
            Some((a, titre)) => tr!(
                "« {} » est de type {} dans la carte « {titre} » : déclare-le ainsi.",
                s.nom,
                a.type_echange().unwrap_or_default()
            ),
            None if mien.is_none() => tr!(
                "« {} » n'a pas de type d'échange : voir guide_echanges.",
                s.nom
            ),
            None => continue,
        };
        if !out.contains(&conseil) {
            out.push(conseil);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::{compiler, valider};
    use crate::cartes::{self, Code, Manifest};
    use crate::ops;
    use serde_json::json;

    #[test]
    fn the_guide_and_the_types_are_translated() {
        let v: Value = serde_json::from_str(TYPES).unwrap();
        let en = serde_json::from_str(TYPES_EN).unwrap();
        let mut fautes = donnees::fautes(&v, "champs", &[], &en, "bus/echanges.en.json");
        fautes.extend(donnees::fautes_document(GUIDE, GUIDE_EN, "bus/guide.en.md"));
        assert!(fautes.is_empty(), "{}", fautes.join("\n"));
    }

    #[test]
    fn every_type_accepts_its_example_and_is_in_the_guide() {
        let noms: Vec<&str> = types().iter().map(|t| t.nom.as_str()).collect();
        assert_eq!(
            noms,
            [
                "valeur",
                "mesures",
                "table",
                "selection",
                "fichier",
                "document",
                "texte",
                "avancement"
            ]
        );
        let guide = guide();
        for t in types() {
            compiler(&t.schema).unwrap();
            valider(&t.schema, &t.exemple).unwrap();
            assert!(valider(&t.schema, &json!({})).is_err(), "{}", t.nom);
            assert!(guide.contains(&format!("- {} : {}.", t.nom, t.role)));
        }
        for f in [
            "canal",
            "emettre",
            "ecouter",
            "historique",
            "appeler",
            "repondre",
            "flux.lancer",
            "documents.deposer",
            "documents.lire",
            "documents.url",
            "tunnel",
        ] {
            assert!(guide.contains(&format!("binome.{f}")), "{f}");
        }
    }

    #[test]
    fn a_document_is_told_by_its_whole_reference() {
        let bon =
            json!({ "document": "0a".repeat(32), "nom": "a", "type": "text/csv", "taille": 0 });
        assert_eq!(valider(&json!("document"), &bon), Ok(()));
        for (cle, faux) in [
            ("document", json!("0A".repeat(32))),
            ("document", json!("0a".repeat(31))),
            ("document", json!(format!("{}/", "0a".repeat(32)))),
            ("nom", json!("")),
            ("type", json!("")),
            ("taille", json!(-1)),
            ("taille", json!(1.5)),
        ] {
            let mut v = bon.clone();
            v[cle] = faux;
            assert!(valider(&json!("document"), &v).is_err(), "{v}");
        }
        for cle in ["document", "nom", "type", "taille"] {
            let mut v = bon.clone();
            v.as_object_mut().unwrap().remove(cle);
            assert!(valider(&json!("document"), &v).is_err(), "sans {cle}");
        }
    }

    #[test]
    fn a_type_is_named_instead_of_a_schema() {
        let v = json!({ "valeur": 3 });
        assert_eq!(valider(&json!("valeur"), &v), Ok(()));
        assert_eq!(
            valider(&json!("table"), &v).unwrap_err(),
            "à la racine : la clé \"lignes\" manque"
        );
        let m = Manifest::lire(&json!({ "publie": { "projet/x": "valeur", "y": null } })).unwrap();
        assert_eq!(m.publie[0].type_echange(), Some("valeur"));
        assert_eq!(m.publie[1].type_echange(), None);
        assert_eq!(
            m.json(),
            json!({ "publie": { "projet/x": "valeur", "y": null } })
        );
        assert_eq!(
            Manifest::lire(&json!({ "ecoute": { "x": "nombre" } })).unwrap_err(),
            "manifeste.ecoute : le schéma de « x » est invalide : type d'échange inconnu : « nombre » (types : valeur, mesures, table, selection, fichier, document, texte, avancement)"
        );
    }

    #[test]
    fn advice_names_untyped_and_mismatched_subjects() {
        let doc = loro::LoroDoc::new();
        ops::init_project(&doc, "Test").unwrap();
        let poser = |titre: &str, manifeste: Value| {
            let m = Manifest::lire(&manifeste).unwrap();
            let place = (0.0, 0.0, 100.0, 100.0);
            cartes::creer(
                &doc,
                crate::schema::ROOT_CANVAS,
                place,
                titre,
                &Code::default(),
                &m,
                None,
            )
            .unwrap()
        };
        let libre = json!({ "type": "object" });
        let table = poser(
            "Brochage ",
            json!({ "publie": { "a": "table", "s": libre } }),
        );
        let nue = poser("Nue", json!({ "ecoute": ["a", "b", "s"], "publie": ["b"] }));
        let faux = poser("Faux", json!({ "ecoute": { "a": "valeur", "z": "texte" } }));
        let cartes = crate::bus::cartes_du_projet(&doc);
        assert_eq!(
            conseils(&cartes, &nue)
                .iter()
                .filter(|c| !c.starts_with("« a »"))
                .collect::<Vec<_>>(),
            [
                "« b » n'a pas de type d'échange : voir guide_echanges.",
                "« s » n'a pas de type d'échange : voir guide_echanges."
            ]
        );
        assert_eq!(
            conseils(&cartes, &faux),
            ["« a » est de type table dans la carte « Brochage » : déclare-le ainsi."]
        );
        assert_eq!(
            conseils(&cartes, &table),
            ["« a » est de type valeur dans la carte « Faux » : déclare-le ainsi."]
        );
        assert!(conseils(&cartes, "absent").is_empty());
    }
}
