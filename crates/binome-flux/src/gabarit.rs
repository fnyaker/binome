//! Les gabarits : `{{ juge.sortie.verdict }}` dans le texte d'une étape est
//! remplacé par la valeur. Une seule passe : une valeur qui contient elle-même
//! des accolades n'est jamais relue.

use binome_core::modeles::identifiant;
use binome_langue::tr;
use serde_json::{Map, Value};

/// Ce que le flux a reçu, et ce que donne l'étape d'avant.
pub const ENTREE: &str = "entree";
pub const PRECEDENT: &str = "precedent";

/// Un morceau de gabarit : du texte, ou le chemin d'une valeur.
#[derive(Debug, PartialEq)]
enum Morceau<'a> {
    Texte(&'a str),
    Chemin(Vec<&'a str>),
}

/// Découpe un gabarit ; `Err` : des accolades jamais fermées, ou vides.
fn decouper(texte: &str) -> Result<Vec<Morceau<'_>>, String> {
    let mut out = Vec::new();
    let mut reste = texte;
    while let Some((avant, suite)) = reste.split_once("{{") {
        let (dedans, apres) = suite
            .split_once("}}")
            .ok_or(tr!("Des accolades « {{{{ » ne sont pas refermées."))?;
        let chemin: Vec<&str> = dedans.trim().split('.').map(str::trim).collect();
        if chemin.iter().any(|c| c.is_empty()) {
            return Err(tr!("« {{{{{dedans}}}}} » ne désigne aucune valeur."));
        }
        if !avant.is_empty() {
            out.push(Morceau::Texte(avant));
        }
        out.push(Morceau::Chemin(chemin));
        reste = apres;
    }
    if !reste.is_empty() {
        out.push(Morceau::Texte(reste));
    }
    Ok(out)
}

/// Les chemins cités dans tous les textes de `v`, et les gabarits mal écrits.
pub fn citations(v: &Value) -> Result<Vec<Vec<String>>, String> {
    match v {
        Value::String(t) => Ok(decouper(t)?
            .into_iter()
            .filter_map(|m| match m {
                Morceau::Chemin(c) => Some(c.into_iter().map(String::from).collect()),
                Morceau::Texte(_) => None,
            })
            .collect()),
        Value::Array(l) => l
            .iter()
            .map(citations)
            .collect::<Result<Vec<_>, _>>()
            .map(|l| l.concat()),
        Value::Object(o) => o
            .values()
            .map(citations)
            .collect::<Result<Vec<_>, _>>()
            .map(|l| l.concat()),
        _ => Ok(Vec::new()),
    }
}

/// La valeur au bout d'un chemin ; `null` si elle n'existe pas (une branche
/// qui n'a pas été prise, un premier tour de boucle).
fn chercher<'a>(contexte: &'a Map<String, Value>, chemin: &[&str]) -> &'a Value {
    static RIEN: Value = Value::Null;
    let mut v = contexte.get(&identifiant(chemin[0])).unwrap_or(&RIEN);
    for cle in &chemin[1..] {
        v = match v {
            Value::Object(o) => o.get(*cle),
            Value::Array(l) => cle.parse().ok().and_then(|i: usize| l.get(i)),
            _ => None,
        }
        .unwrap_or(&RIEN);
    }
    v
}

/// Une valeur dans un texte : le texte tel quel, rien pour `null`, sinon son JSON.
pub fn en_texte(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(t) => t.clone(),
        Value::Array(_) | Value::Object(_) => serde_json::to_string_pretty(v).unwrap_or_default(),
        v => v.to_string(),
    }
}

/// Remplit un gabarit. Seul dans son texte, un chemin rend la valeur telle
/// quelle : une liste reste une liste.
pub fn remplir(texte: &str, contexte: &Map<String, Value>) -> Result<Value, String> {
    let morceaux = decouper(texte.trim())?;
    if let [Morceau::Chemin(c)] = morceaux.as_slice() {
        return Ok(chercher(contexte, c).clone());
    }
    let morceaux = decouper(texte)?;
    let rempli = morceaux
        .iter()
        .map(|m| match m {
            Morceau::Texte(t) => t.to_string(),
            Morceau::Chemin(c) => en_texte(chercher(contexte, c)),
        })
        .collect::<String>();
    Ok(Value::String(rempli))
}

/// Comme [`remplir`], toujours en texte.
pub fn remplir_texte(texte: &str, contexte: &Map<String, Value>) -> Result<String, String> {
    remplir(texte, contexte).map(|v| en_texte(&v))
}

/// Remplit tous les textes d'une valeur.
pub fn remplir_tout(v: &Value, contexte: &Map<String, Value>) -> Result<Value, String> {
    match v {
        Value::String(t) => remplir(t, contexte),
        Value::Array(l) => l.iter().map(|v| remplir_tout(v, contexte)).collect(),
        Value::Object(o) => o
            .iter()
            .map(|(c, v)| Ok((c.clone(), remplir_tout(v, contexte)?)))
            .collect(),
        v => Ok(v.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn contexte() -> Map<String, Value> {
        json!({
            "entree": { "sujet": "les chats", "n": 3, "ok": true },
            "precedent": "avant",
            "relecture-finale": { "sortie": { "notes": [{ "v": 7 }], "vide": null } }
        })
        .as_object()
        .unwrap()
        .clone()
    }

    fn r(t: &str) -> Value {
        remplir(t, &contexte()).unwrap()
    }

    #[test]
    fn a_text_receives_the_values_it_cites() {
        assert_eq!(
            r("Parle de {{ entree.sujet }}, {{entree.n}} fois ({{ entree.ok }})."),
            "Parle de les chats, 3 fois (true)."
        );
        assert_eq!(r("  rien à remplir\n"), "  rien à remplir\n");
        // Les noms se lisent comme l'humain les écrit.
        assert_eq!(r("> {{ Relecture finale.sortie.notes.0.v }}"), "> 7");
        assert_eq!(r("a{{ precedent }}{{ precedent }}b"), "aavantavantb");
        assert_eq!(
            r("= {{ relecture-finale.sortie.notes }}"),
            "= [\n  {\n    \"v\": 7\n  }\n]"
        );
    }

    #[test]
    fn alone_a_path_gives_the_value_itself() {
        assert_eq!(
            r(" {{ relecture-finale.sortie.notes }} "),
            json!([{ "v": 7 }])
        );
        assert_eq!(r("{{ entree.n }}"), json!(3));
    }

    #[test]
    fn what_does_not_exist_is_empty() {
        for t in [
            "{{ inconnu.x.y }}",
            "{{ entree.absent }}",
            "{{ precedent.x }}",
            "{{ relecture-finale.sortie.notes.4 }}",
            "{{ relecture-finale.sortie.notes.x }}",
        ] {
            assert_eq!(r(t), Value::Null, "{t}");
        }
        assert_eq!(r("[{{ relecture-finale.sortie.vide }}]"), "[]");
    }

    #[test]
    fn a_value_is_never_read_again_as_a_template() {
        let c = json!({ "entree": { "t": "{{ entree.secret }}", "secret": "x" } });
        assert_eq!(
            remplir("a {{ entree.t }}", c.as_object().unwrap()).unwrap(),
            "a {{ entree.secret }}"
        );
    }

    #[test]
    fn a_badly_written_template_is_an_error() {
        assert_eq!(
            remplir("a {{ entree", &contexte()).unwrap_err(),
            "Des accolades « {{ » ne sont pas refermées."
        );
        assert_eq!(
            remplir("a {{ }}", &contexte()).unwrap_err(),
            "« {{ }} » ne désigne aucune valeur."
        );
        assert!(remplir("{{ entree..x }}", &contexte()).is_err());
        assert!(remplir_tout(&json!([{ "a": "{{" }]), &contexte()).is_err());
        assert!(citations(&json!([{ "a": "{{" }])).is_err());
    }

    #[test]
    fn every_text_of_a_value_is_filled_and_every_citation_found() {
        let v = json!({ "a": ["{{ entree.n }}", 4], "b": { "c": "x {{ precedent }}" } });
        assert_eq!(
            remplir_tout(&v, &contexte()).unwrap(),
            json!({ "a": [3, 4], "b": { "c": "x avant" } })
        );
        assert_eq!(
            citations(&v).unwrap(),
            [
                vec!["entree".to_string(), "n".into()],
                vec!["precedent".into()]
            ]
        );
        assert_eq!(remplir_texte("{{ entree.n }}", &contexte()).unwrap(), "3");
    }
}
