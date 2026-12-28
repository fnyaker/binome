//! Les textes d'une carte dans d'autres langues (voir `docs/cartes.md` § 1) :
//! `"textes": { "en": { "Ajouter": "Add" } }` au manifeste. La clé est le texte
//! écrit dans le code de la carte ; le pont en sert `binome.texte` et les
//! textes fixes de la page.

use std::collections::BTreeMap;

use binome_langue::tr;
use serde_json::{Map, Value};

/// Par langue, les traductions : un texte, ou ses formes selon le nombre.
pub type Textes = BTreeMap<String, Map<String, Value>>;

/// Au plus 20 langues, 500 textes par langue, 128 Kio en tout.
const MAX_LANGUES: usize = 20;
const MAX_TEXTES: usize = 500;
const MAX_OCTETS: usize = 128 * 1024;
/// Les formes d'un accord (`Intl.PluralRules`).
const FORMES: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

/// Lit et vérifie les textes d'un manifeste.
pub fn lire(v: &Value) -> Result<Textes, String> {
    let objet = v.as_object().ok_or(tr!(
        "manifeste.textes doit être un objet : une langue (« en »), puis ses textes."
    ))?;
    if objet.len() > MAX_LANGUES {
        return Err(tr!("manifeste.textes : {MAX_LANGUES} langues au plus."));
    }
    if v.to_string().len() > MAX_OCTETS {
        return Err(tr!("manifeste.textes : 128 Kio au plus.").into());
    }
    let mut out = Textes::new();
    for (code, textes) in objet {
        if !(2..=3).contains(&code.len()) || !code.bytes().all(|c| c.is_ascii_lowercase()) {
            return Err(tr!(
                "manifeste.textes : « {code} » n'est pas le code d'une langue (« en », « de »)."
            ));
        }
        let textes = textes.as_object().ok_or_else(|| {
            tr!("manifeste.textes.{code} doit être un objet : le texte de la carte, puis sa traduction.")
        })?;
        if textes.len() > MAX_TEXTES {
            return Err(tr!(
                "manifeste.textes.{code} : {MAX_TEXTES} textes au plus."
            ));
        }
        for (cle, traduction) in textes {
            verifier(cle, traduction)
                .map_err(|e| tr!("manifeste.textes.{code} : « {cle} » {e}"))?;
        }
        if !textes.is_empty() {
            out.insert(code.clone(), textes.clone());
        }
    }
    Ok(out)
}

fn verifier(cle: &str, traduction: &Value) -> Result<(), String> {
    let formes: Vec<&Value> = match traduction {
        Value::Object(o)
            if o.contains_key("other") && o.keys().all(|f| FORMES.contains(&f.as_str())) =>
        {
            o.values().collect()
        }
        autre => vec![autre],
    };
    for f in formes {
        let texte = f.as_str().ok_or(tr!(
            "vaut un texte, ou ses formes selon le nombre (one, other)."
        ))?;
        if let Some(nom) = noms(texte).into_iter().find(|n| !noms(cle).contains(n)) {
            return Err(tr!("n'a pas la valeur {{{nom}}} de sa traduction."));
        }
    }
    Ok(())
}

/// Les noms entre accolades d'un texte.
fn noms(texte: &str) -> Vec<&str> {
    texte
        .split('{')
        .skip(1)
        .filter_map(|m| m.split_once('}'))
        .map(|(nom, _)| nom)
        .filter(|n| !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_'))
        .collect()
}

/// Retire les textes d'un manifeste montré à un agent, et les résume :
/// « en (57) ». Absents du manifeste qu'il renvoie, ils sont gardés.
pub fn resumer(manifeste: &mut Value) -> Option<String> {
    let textes = manifeste.as_object_mut()?.remove("textes")?;
    let langues: Vec<String> = textes
        .as_object()?
        .iter()
        .map(|(code, t)| format!("{code} ({})", t.as_object().map_or(0, Map::len)))
        .collect();
    (!langues.is_empty()).then(|| langues.join(", "))
}

#[cfg(test)]
mod tests {
    use super::super::Manifest;
    use super::*;
    use serde_json::json;

    fn erreur(textes: Value) -> String {
        Manifest::lire(&json!({ "textes": textes })).unwrap_err()
    }

    #[test]
    fn a_manifest_keeps_its_texts() {
        let v = json!({ "textes": { "en": {
            "Ajouter": "Add", "{n} ligne": { "one": "a line", "other": "{n} lines" } } } });
        assert_eq!(Manifest::lire(&v).unwrap().json(), v);
        // Une langue sans texte ne se garde pas.
        let vide = Manifest::lire(&json!({ "textes": { "de": {} } })).unwrap();
        assert_eq!(vide, Manifest::default());
        assert_eq!(vide.json(), json!({}));
    }

    #[test]
    fn bad_texts_are_refused() {
        assert!(erreur(json!(["Ajouter"])).contains("doit être un objet : une langue"));
        for code in ["", "e", "EN", "en-US", "engl"] {
            assert!(
                erreur(json!({ code: {} })).contains("n'est pas le code"),
                "{code}"
            );
        }
        assert!(erreur(json!({ "en": "Add" })).starts_with("manifeste.textes.en doit être"));
        assert_eq!(
            erreur(json!({ "en": { "Pose {n}": "Put {m}" } })),
            "manifeste.textes.en : « Pose {n} » n'a pas la valeur {m} de sa traduction."
        );
        for t in [
            json!(3),
            json!({ "one": "x" }),
            json!({ "other": "x", "beaucoup": "y" }),
            json!({ "other": 1 }),
        ] {
            assert!(erreur(json!({ "en": { "a": t } })).contains("« a » vaut un texte"));
        }
    }

    #[test]
    fn texts_are_bounded() {
        let langue = |n: usize| -> Value {
            (0..n)
                .map(|i| (format!("t{i}"), json!("x")))
                .collect::<Map<_, _>>()
                .into()
        };
        assert!(lire(&json!({ "en": langue(500) })).is_ok());
        assert_eq!(
            erreur(json!({ "en": langue(501) })),
            "manifeste.textes.en : 500 textes au plus."
        );
        let langues = |n: usize| -> Value {
            (0..n)
                .map(|i| (format!("a{}", (b'a' + i as u8) as char), json!({})))
                .collect::<Map<_, _>>()
                .into()
        };
        assert!(lire(&langues(20)).is_ok());
        assert_eq!(
            erreur(langues(21)),
            "manifeste.textes : 20 langues au plus."
        );
        let long = |n: usize| json!({ "en": { "a": "x".repeat(n - r#"{"en":{"a":""}}"#.len()) } });
        assert!(lire(&long(128 * 1024)).is_ok());
        assert_eq!(
            erreur(long(128 * 1024 + 1)),
            "manifeste.textes : 128 Kio au plus."
        );
    }

    #[test]
    fn an_agent_reads_how_many_texts_there_are() {
        let mut m = json!({ "libre": true, "textes": { "de": { "a": "b" }, "en": { "a": "b", "c": "d" } } });
        assert_eq!(resumer(&mut m).as_deref(), Some("de (1), en (2)"));
        assert_eq!(m, json!({ "libre": true }));
        assert_eq!(resumer(&mut m), None);
        assert_eq!(resumer(&mut json!({ "textes": {} })), None);
        assert_eq!(resumer(&mut Value::Null), None);
    }
}
