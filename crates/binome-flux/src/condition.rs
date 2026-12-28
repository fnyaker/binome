//! Les tests d'une condition ou de l'arrêt d'une boucle : une valeur, une
//! comparaison, ce qui est attendu. Pas de langage à apprendre.

use binome_langue::tr;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::gabarit;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Comparaison {
    Est,
    NEstPas,
    Contient,
    NeContientPas,
    PlusGrand,
    PlusPetit,
    EstVrai,
    EstFaux,
    EstVide,
    NEstPasVide,
}

impl Comparaison {
    /// Compare-t-elle à une valeur attendue ?
    pub fn attend(self) -> bool {
        use Comparaison::*;
        matches!(
            self,
            Est | NEstPas | Contient | NeContientPas | PlusGrand | PlusPetit
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Test {
    /// Un gabarit ; vide : ce que donne l'étape d'avant.
    #[serde(default)]
    pub valeur: String,
    pub test: Comparaison,
    #[serde(default)]
    pub attendu: Value,
}

/// Lit les tests d'une étape ; l'erreur dit lequel est mal écrit.
pub fn lire(liste: &[Value]) -> Result<Vec<Test>, String> {
    liste
        .iter()
        .enumerate()
        .map(|(i, v)| {
            serde_json::from_value(v.clone()).map_err(|_| {
                tr!(
                    "Le test {} est mal écrit : il faut valeur, test (est, n_est_pas, contient, ne_contient_pas, plus_grand, plus_petit, est_vrai, est_faux, est_vide, n_est_pas_vide) et attendu.",
                    i + 1
                )
            })
        })
        .collect()
}

fn nombre(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(t) => t.trim().replace(',', ".").parse().ok(),
        _ => None,
    }
}

fn simple(v: &Value) -> String {
    gabarit::en_texte(v).trim().to_lowercase()
}

fn vide(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(t) => t.trim().is_empty(),
        Value::Array(l) => l.is_empty(),
        Value::Object(o) => o.is_empty(),
        _ => false,
    }
}

fn vrai(v: &Value) -> bool {
    !vide(v) && !matches!(simple(v).as_str(), "false" | "faux" | "non" | "0")
}

fn egal(a: &Value, b: &Value) -> bool {
    match (nombre(a), nombre(b)) {
        (Some(a), Some(b)) => a == b,
        _ => simple(a) == simple(b),
    }
}

fn contient(a: &Value, b: &Value) -> bool {
    match a {
        Value::Array(l) => l.iter().any(|v| egal(v, b)),
        a => simple(a).contains(&simple(b)),
    }
}

fn juger(test: Comparaison, v: &Value, attendu: &Value) -> bool {
    let ordre = |f: fn(&f64, &f64) -> bool| matches!((nombre(v), nombre(attendu)), (Some(a), Some(b)) if f(&a, &b));
    match test {
        Comparaison::Est => egal(v, attendu),
        Comparaison::NEstPas => !egal(v, attendu),
        Comparaison::Contient => contient(v, attendu),
        Comparaison::NeContientPas => !contient(v, attendu),
        Comparaison::PlusGrand => ordre(f64::gt),
        Comparaison::PlusPetit => ordre(f64::lt),
        Comparaison::EstVrai => vrai(v),
        Comparaison::EstFaux => !vrai(v),
        Comparaison::EstVide => vide(v),
        Comparaison::NEstPasVide => !vide(v),
    }
}

/// Les tests passent-ils ? Tous, ou un seul suffit. Sans test, non.
pub fn passe(tests: &[Test], un_seul: bool, contexte: &Map<String, Value>) -> Result<bool, String> {
    let mut resultats = Vec::with_capacity(tests.len());
    for t in tests {
        let source = match t.valeur.trim() {
            "" => "{{ precedent }}",
            s => s,
        };
        let v = gabarit::remplir(source, contexte)?;
        let attendu = gabarit::remplir_tout(&t.attendu, contexte)?;
        resultats.push(juger(t.test, &v, &attendu));
    }
    Ok(if un_seul {
        resultats.contains(&true)
    } else {
        !resultats.is_empty() && !resultats.contains(&false)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn vaut(v: Value, test: &str, attendu: Value) -> bool {
        juger(serde_json::from_value(json!(test)).unwrap(), &v, &attendu)
    }

    #[test]
    fn each_comparison_reads_values_like_a_human() {
        for (v, test, attendu, voulu) in [
            (json!("OK "), "est", json!("ok"), true),
            (json!("ok"), "est", json!("ko"), false),
            (json!(3), "est", json!("3,0"), true),
            (json!(true), "est", json!("true"), true),
            (json!("ok"), "n_est_pas", json!("ok"), false),
            (json!("ok"), "n_est_pas", json!("ko"), true),
            (json!("Tout va BIEN"), "contient", json!("bien"), true),
            (json!(["a", 2]), "contient", json!("2"), true),
            (json!(["abc"]), "contient", json!("a"), false),
            (json!("abc"), "ne_contient_pas", json!("z"), true),
            (json!("abc"), "ne_contient_pas", json!("b"), false),
            (json!("7,5"), "plus_grand", json!(7), true),
            (json!(7), "plus_grand", json!(7), false),
            (json!("sept"), "plus_grand", json!(1), false),
            (json!(6), "plus_petit", json!("7"), true),
            (json!(7), "plus_petit", json!(7), false),
            (json!("oui"), "est_vrai", Value::Null, true),
            (json!("non"), "est_vrai", Value::Null, false),
            (json!(0), "est_vrai", Value::Null, false),
            (json!("Faux"), "est_faux", Value::Null, true),
            (json!(false), "est_faux", Value::Null, true),
            (Value::Null, "est_faux", Value::Null, true),
            (json!([1]), "est_faux", Value::Null, false),
            (json!("  "), "est_vide", Value::Null, true),
            (json!([]), "est_vide", Value::Null, true),
            (json!({}), "est_vide", Value::Null, true),
            (json!(0), "est_vide", Value::Null, false),
            (json!({ "a": 1 }), "est_vide", Value::Null, false),
            (json!("x"), "n_est_pas_vide", Value::Null, true),
            (Value::Null, "n_est_pas_vide", Value::Null, false),
        ] {
            assert_eq!(
                vaut(v.clone(), test, attendu.clone()),
                voulu,
                "{v} {test} {attendu}"
            );
        }
    }

    #[test]
    fn tests_pass_together_or_one_is_enough() {
        let c = json!({ "precedent": "ok", "entree": { "n": 4, "max": 5 } });
        let c = c.as_object().unwrap();
        let bon = json!({ "test": "est", "attendu": "ok" });
        let borne = json!({ "valeur": "{{ entree.n }}", "test": "plus_petit", "attendu": "{{ entree.max }}" });
        let faux = json!({ "valeur": "{{ entree.n }}", "test": "est", "attendu": 9 });
        let passe = |l: &[&Value], un_seul| {
            let l: Vec<Value> = l.iter().map(|v| (*v).clone()).collect();
            passe(&lire(&l).unwrap(), un_seul, c).unwrap()
        };
        assert!(passe(&[&bon, &borne], false));
        assert!(!passe(&[&bon, &faux], false));
        assert!(passe(&[&faux, &bon], true));
        assert!(!passe(&[&faux], true));
        assert!(!passe(&[], false), "sans test, rien ne passe");
        assert!(!passe(&[], true));
    }

    #[test]
    fn a_wrong_test_says_which_one() {
        let e = lire(&[json!({ "test": "est" }), json!({ "test": "ressemble" })]).unwrap_err();
        assert!(e.starts_with("Le test 2 est mal écrit"), "{e}");
        let t = lire(&[json!({ "valeur": "{{", "test": "est" })]).unwrap();
        assert!(super::passe(&t, false, &Map::new()).is_err());
        let t = lire(&[json!({ "test": "est", "attendu": "{{" })]).unwrap();
        assert!(super::passe(&t, false, &Map::new()).is_err());
    }

    #[test]
    fn only_some_comparisons_expect_a_value() {
        assert!(Comparaison::Est.attend() && Comparaison::PlusPetit.attend());
        assert!(!Comparaison::EstVrai.attend() && !Comparaison::NEstPasVide.attend());
    }
}
