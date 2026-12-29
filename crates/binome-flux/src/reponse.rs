//! La réponse structurée d'un agent ou d'un modèle : ce qu'on lui demande
//! d'écrire, et ce qu'on en lit.

use binome_langue::tr;
use serde_json::{Map, Value};

use crate::modele::{Champ, lire_champs, schema};

/// Ce qu'on ajoute à la demande pour recevoir ces champs.
pub fn consigne(champs: &[Champ]) -> String {
    tr!(
        "\n\nTermine par un seul objet JSON, sans rien après, qui suit ce schéma :\n{}",
        serde_json::to_string_pretty(&schema(champs)).unwrap_or_default()
    )
}

/// Ce qu'on redemande une fois si la réponse ne se lit pas.
pub fn reprise(champs: &[Champ], erreur: &str) -> String {
    tr!(
        "Ta réponse ne se lit pas : {erreur} Donne seulement l'objet JSON, sans autre texte.{}",
        consigne(champs)
    )
}

/// Le dernier objet JSON du texte : un modèle écrit souvent autour.
fn dernier_objet(texte: &str) -> Option<Value> {
    let mut trouve = None;
    let mut fin = 0;
    for (ici, _) in texte.match_indices('{') {
        // Une accolade dans l'objet déjà lu.
        if ici < fin {
            continue;
        }
        let mut lecture = serde_json::Deserializer::from_str(&texte[ici..]).into_iter::<Value>();
        if let Some(Ok(v)) = lecture.next() {
            trouve = Some(v);
            fin = ici + lecture.byte_offset();
        }
    }
    trouve
}

/// Les champs lus dans la réponse, ou ce qui ne va pas.
pub fn lire(champs: &[Champ], texte: &str) -> Result<Map<String, Value>, String> {
    let objet = dernier_objet(texte).ok_or(tr!("Il n'y a pas d'objet JSON."))?;
    lire_champs(champs, &objet)
}

/// La sortie d'un script : son JSON s'il en écrit, sinon son texte.
pub fn sortie_de_script(texte: &str) -> Value {
    let texte = texte.trim();
    serde_json::from_str(texte).unwrap_or_else(|_| Value::String(texte.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn champs() -> Vec<Champ> {
        serde_json::from_value(
            json!([{ "nom": "bon", "type": "case" }, { "nom": "mot", "facultatif": true }]),
        )
        .unwrap()
    }

    #[test]
    fn the_last_object_of_an_answer_is_read() {
        for t in [
            r#"{"bon": true}"#,
            "Voici :\n```json\n{ \"bon\": true }\n```\nVoilà.",
            r#"D'abord {"bon": false}, puis {pas du json} et enfin {"bon": "oui"}"#,
            r#"é{{"bon": true}"#,
            r#"xx{"bon": false}{"bon": true}"#,
            r#"Voilà {"bon": true, "mot": "{\"bon\": false}"}"#,
        ] {
            assert_eq!(lire(&champs(), t).unwrap()["bon"], true, "{t}");
        }
        let imbrique = lire(&champs(), r#"{"bon": true, "mot": "a {\"bon\": false}"}"#).unwrap();
        assert_eq!(imbrique["mot"], "a {\"bon\": false}");
    }

    #[test]
    fn a_wrong_answer_is_explained_and_asked_again() {
        assert_eq!(
            lire(&champs(), "oui").unwrap_err(),
            "Il n'y a pas d'objet JSON."
        );
        assert_eq!(lire(&champs(), "{}").unwrap_err(), "« bon » manque.");
        let r = reprise(&champs(), "« bon » manque.");
        assert!(
            r.starts_with("Ta réponse ne se lit pas : « bon » manque. Donne"),
            "{r}"
        );
        assert!(r.ends_with(&consigne(&champs())));
        assert!(consigne(&champs()).contains("\"bon\": {\n      \"type\": \"boolean\""));
    }

    #[test]
    fn a_script_gives_json_or_text() {
        assert_eq!(sortie_de_script(" {\"a\": 1}\n"), json!({ "a": 1 }));
        assert_eq!(sortie_de_script("3"), json!(3));
        assert_eq!(sortie_de_script(" tout va bien\n"), json!("tout va bien"));
        assert_eq!(sortie_de_script(""), json!(""));
    }
}
