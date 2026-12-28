//! Les modèles de projet livrés avec Binome, dans `crates/binome-core/projets/`,
//! et leurs traductions (`projets/<langue>/<id>.json`, voir `docs/langues.md` § 5).

use binome_langue::donnees::{self, ParLangue};
use serde_json::{Value, json};

use super::ModeleDeProjet;
use crate::modeles::identifiant;

/// `(modèle, ses traductions par langue)`.
type Source = (&'static str, [(&'static str, &'static str); 1]);

const SOURCES: [Source; 4] = [
    (
        include_str!("../../projets/logiciel.json"),
        [("en", include_str!("../../projets/en/logiciel.json"))],
    ),
    (
        include_str!("../../projets/hardware.json"),
        [("en", include_str!("../../projets/en/hardware.json"))],
    ),
    (
        include_str!("../../projets/jeu-video.json"),
        [("en", include_str!("../../projets/en/jeu-video.json"))],
    ),
    (
        include_str!("../../projets/apprentissage.json"),
        [("en", include_str!("../../projets/en/apprentissage.json"))],
    ),
];

static LIVRES: ParLangue<Vec<ModeleDeProjet>> = ParLangue::new(|code| {
    SOURCES
        .iter()
        .filter_map(|(source, traductions)| {
            let mut v: Value = serde_json::from_str(source).ok()?;
            garder_les_ids(&mut v);
            if let Some((_, json)) = traductions.iter().find(|(c, _)| *c == code) {
                donnees::traduire(&mut v, "", &donnees::catalogue(json));
            }
            ModeleDeProjet::lire(&v).ok()
        })
        .collect()
});

/// Les modèles livrés dans la langue de Binome, dans l'ordre où on les propose.
pub fn livres() -> &'static [ModeleDeProjet] {
    LIVRES.lire()
}

/// Les mêmes dans la langue `code`.
pub fn livres_en(code: &str) -> &'static [ModeleDeProjet] {
    LIVRES.lire_en(code)
}

/// L'id d'une colonne vient de son nom français : les lignes livrées la
/// désignent par lui, dans toutes les langues.
fn garder_les_ids(v: &mut Value) {
    match v {
        Value::Object(o) => {
            for (cle, x) in o.iter_mut() {
                for c in x.as_array_mut().into_iter().flatten() {
                    if let (true, Some(nom), None) =
                        (cle == "colonnes", c["nom"].as_str(), c.get("id"))
                    {
                        c["id"] = json!(identifiant(nom));
                    }
                }
                garder_les_ids(x);
            }
        }
        Value::Array(l) => l.iter_mut().for_each(garder_les_ids),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shipped_text_has_its_translation() {
        let mut fautes = Vec::new();
        for (source, traductions) in SOURCES {
            let v: Value = serde_json::from_str(source).unwrap();
            for (langue, json) in traductions {
                let id = v["id"].as_str().unwrap();
                let fichier = format!("crates/binome-core/projets/{langue}/{id}.json");
                let textes: donnees::Textes = serde_json::from_str(json).expect(&fichier);
                fautes.extend(donnees::fautes(&v, "", &[], &textes, &fichier));
            }
        }
        assert!(fautes.is_empty(), "{}", fautes.join("\n"));
        assert_eq!(livres_en("en").len(), SOURCES.len());
        assert_eq!(livres_en("en")[0].nom, "Software");
    }

    #[test]
    fn a_column_keeps_the_id_of_its_french_name() {
        let mut v = json!({ "x": [{ "colonnes": [
            { "nom": "Vérifiée" }, { "nom": "Prix", "id": "p" }, 3] }], "autres": [{ "nom": "A" }] });
        garder_les_ids(&mut v);
        assert_eq!(
            v,
            json!({ "x": [{ "colonnes": [
                { "nom": "Vérifiée", "id": "verifiee" }, { "nom": "Prix", "id": "p" }, 3] }],
                "autres": [{ "nom": "A" }] })
        );
    }
}
