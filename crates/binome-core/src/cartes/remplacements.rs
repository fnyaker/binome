//! Les remplacements ciblés de `modifier_carte` : chaque `avant` doit
//! apparaître exactement une fois ; tout s'applique, ou rien.

use serde_json::Value;

use super::{Champ, Code};

/// Un remplacement demandé par l'agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remplacement {
    /// Absent : tous les champs sont cherchés.
    pub champ: Option<Champ>,
    pub avant: String,
    pub apres: String,
}

/// Une édition d'un texte : `longueur` caractères retirés à partir de
/// `debut` (en caractères Unicode), remplacés par `texte`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edition {
    pub champ: Champ,
    pub debut: usize,
    pub longueur: usize,
    pub texte: String,
}

/// Lit l'argument `remplacements` : une liste de `{ champ?, avant, après }`
/// (`apres` sans accent est lu aussi).
pub fn lire_remplacements(v: &Value) -> Result<Vec<Remplacement>, String> {
    let liste = v.as_array().ok_or(
        "Argument « remplacements » invalide (liste de { champ?, avant, après } attendue).",
    )?;
    liste
        .iter()
        .enumerate()
        .map(|(i, item)| lire_un(i + 1, item))
        .collect()
}

fn lire_un(n: usize, item: &Value) -> Result<Remplacement, String> {
    let objet = item.as_object().ok_or_else(|| {
        format!("Remplacement {n} : un objet {{ champ?, avant, après }} est attendu.")
    })?;
    let texte = |cles: &[&str]| cles.iter().find_map(|c| objet.get(*c)?.as_str());
    let avant = texte(&["avant"])
        .ok_or_else(|| format!("Remplacement {n} : « avant » manquant (texte attendu)."))?;
    let apres = texte(&["après", "apres"])
        .ok_or_else(|| format!("Remplacement {n} : « après » manquant (texte attendu)."))?;
    let champ = match objet.get("champ") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let nom = v.as_str().map_or_else(|| v.to_string(), str::to_string);
            Some(Champ::depuis(&nom).ok_or_else(|| {
                format!(
                    "Remplacement {n} : champ « {nom} » inconnu (html, css, js, rust ou backend)."
                )
            })?)
        }
    };
    Ok(Remplacement {
        champ,
        avant: avant.to_string(),
        apres: apres.to_string(),
    })
}

/// « html », « html et js », « html, css et js ».
fn noms(champs: &[Champ]) -> String {
    let noms: Vec<&str> = champs.iter().map(|c| c.nom()).collect();
    match noms.split_last() {
        Some((dernier, debut)) if !debut.is_empty() => format!("{} et {dernier}", debut.join(", ")),
        _ => noms.join(""),
    }
}

/// Calcule les éditions de `remplacements` appliqués dans l'ordre à `code`,
/// et le code qui en résulte.
pub fn planifier(
    code: &Code,
    remplacements: &[Remplacement],
) -> Result<(Vec<Edition>, Code), String> {
    let mut courant = code.clone();
    let mut editions = Vec::new();
    for (i, r) in remplacements.iter().enumerate() {
        let n = i + 1;
        let champs: Vec<Champ> = match r.champ {
            Some(c) => vec![c],
            None => (Champ::TOUS.into_iter())
                .filter(|c| !c.facultatif() || !code.champ(*c).is_empty())
                .collect(),
        };
        let edition = if r.avant.is_empty() {
            match r.champ {
                Some(c) if courant.champ(c).is_empty() => Edition {
                    champ: c,
                    debut: 0,
                    longueur: 0,
                    texte: r.apres.clone(),
                },
                _ => {
                    return Err(format!(
                        "Remplacement {n} : « avant » est vide : il ne sert qu'à remplir un champ vide nommé par « champ »."
                    ));
                }
            }
        } else {
            let trouves: Vec<(Champ, usize)> = champs
                .iter()
                .flat_map(|&c| {
                    courant
                        .champ(c)
                        .match_indices(&r.avant)
                        .map(move |(at, _)| (c, at))
                })
                .collect();
            match trouves.as_slice() {
                [] => {
                    return Err(format!(
                        "Remplacement {n} : « avant » est introuvable dans {}.",
                        noms(&champs)
                    ));
                }
                [(c, at)] => {
                    let texte = courant.champ(*c);
                    Edition {
                        champ: *c,
                        debut: texte[..*at].chars().count(),
                        longueur: r.avant.chars().count(),
                        texte: r.apres.clone(),
                    }
                }
                plusieurs => {
                    let mut ou: Vec<Champ> = Vec::new();
                    for (c, _) in plusieurs {
                        if !ou.contains(c) {
                            ou.push(*c);
                        }
                    }
                    return Err(format!(
                        "Remplacement {n} : « avant » apparaît {} fois dans {} : donne un passage plus long.",
                        plusieurs.len(),
                        noms(&ou)
                    ));
                }
            }
        };
        let texte = courant.champ_mut(edition.champ);
        let debut: usize = texte.chars().take(edition.debut).map(char::len_utf8).sum();
        let fin = debut
            + texte[debut..]
                .chars()
                .take(edition.longueur)
                .map(char::len_utf8)
                .sum::<usize>();
        texte.replace_range(debut..fin, &edition.texte);
        editions.push(edition);
    }
    Ok((editions, courant))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn code(html: &str, css: &str, js: &str) -> Code {
        Code {
            html: html.into(),
            css: css.into(),
            js: js.into(),
            ..Code::default()
        }
    }

    fn r(champ: Option<Champ>, avant: &str, apres: &str) -> Remplacement {
        Remplacement {
            champ,
            avant: avant.into(),
            apres: apres.into(),
        }
    }

    #[test]
    fn replacements_are_read_with_or_without_the_accent() {
        let lus = lire_remplacements(&json!([
            { "avant": "a", "après": "b" },
            { "champ": "css", "avant": "c", "apres": "d" },
            { "champ": "js", "avant": "", "après": "" }
        ]))
        .unwrap();
        assert_eq!(
            lus,
            [
                r(None, "a", "b"),
                r(Some(Champ::Css), "c", "d"),
                r(Some(Champ::Js), "", "")
            ]
        );
        assert_eq!(lire_remplacements(&json!([])).unwrap(), []);
    }

    #[test]
    fn bad_replacements_are_refused() {
        let err = |v: Value| lire_remplacements(&v).unwrap_err();
        let liste =
            "Argument « remplacements » invalide (liste de { champ?, avant, après } attendue).";
        assert_eq!(err(json!({ "avant": "a" })), liste);
        assert_eq!(
            err(json!([3])),
            "Remplacement 1 : un objet { champ?, avant, après } est attendu."
        );
        assert_eq!(
            err(json!([{ "avant": "a", "après": "b" }, { "après": "b" }])),
            "Remplacement 2 : « avant » manquant (texte attendu)."
        );
        assert_eq!(
            err(json!([{ "avant": "a" }])),
            "Remplacement 1 : « après » manquant (texte attendu)."
        );
        assert_eq!(
            err(json!([{ "avant": "a", "après": 1 }])),
            "Remplacement 1 : « après » manquant (texte attendu)."
        );
        assert_eq!(
            err(json!([{ "champ": "manifeste", "avant": "a", "après": "b" }])),
            "Remplacement 1 : champ « manifeste » inconnu (html, css, js, rust ou backend)."
        );
        assert_eq!(
            err(json!([{ "champ": 2, "avant": "a", "après": "b" }])),
            "Remplacement 1 : champ « 2 » inconnu (html, css, js, rust ou backend)."
        );
    }

    #[test]
    fn a_passage_found_once_is_replaced_in_its_field() {
        let c = code(
            "<p>Bonjour</p>",
            "p { margin: 0 }",
            "let été = 1;\nlet b = 2;",
        );
        let (editions, apres) = planifier(&c, &[r(None, "été = 1", "été = 10")]).unwrap();
        // Les positions sont en caractères : « été » compte trois caractères.
        assert_eq!(
            editions,
            [Edition {
                champ: Champ::Js,
                debut: 4,
                longueur: 7,
                texte: "été = 10".into()
            }]
        );
        assert_eq!(apres.js, "let été = 10;\nlet b = 2;");
        assert_eq!(apres.html, c.html);
        assert_eq!(apres.css, c.css);
    }

    #[test]
    fn replacements_apply_in_order_on_the_text_left_by_the_previous_one() {
        let c = code("<b>x</b>", "", "a();");
        let (editions, apres) = planifier(
            &c,
            &[
                r(Some(Champ::Html), "x", "yy"),
                r(None, "yy", "z"),
                r(Some(Champ::Js), "a()", "b()"),
            ],
        )
        .unwrap();
        assert_eq!(apres.html, "<b>z</b>");
        assert_eq!(apres.js, "b();");
        assert_eq!(editions.len(), 3);
        assert_eq!(
            editions[1],
            Edition {
                champ: Champ::Html,
                debut: 3,
                longueur: 2,
                texte: "z".into()
            }
        );
        assert_eq!(editions[2].debut, 0);
    }

    #[test]
    fn a_missing_or_repeated_passage_applies_nothing() {
        let c = code("<i>a</i><i>a</i>", "a {}", "const a = 1;");
        assert_eq!(
            planifier(&c, &[r(None, "absent", "x")]).unwrap_err(),
            "Remplacement 1 : « avant » est introuvable dans html, css et js."
        );
        assert_eq!(
            planifier(&c, &[r(Some(Champ::Css), "b", "x")]).unwrap_err(),
            "Remplacement 1 : « avant » est introuvable dans css."
        );
        assert_eq!(
            planifier(
                &c,
                &[
                    r(Some(Champ::Js), "const", "let"),
                    r(Some(Champ::Html), "<i>a</i>", "x")
                ]
            )
            .unwrap_err(),
            "Remplacement 2 : « avant » apparaît 2 fois dans html : donne un passage plus long."
        );
        assert_eq!(
            planifier(&c, &[r(None, "a", "x")]).unwrap_err(),
            "Remplacement 1 : « avant » apparaît 4 fois dans html, css et js : donne un passage plus long."
        );
        // Une seule fois dans chacun de deux champs : c'est encore ambigu.
        let d = code("ok", "", "ok");
        assert_eq!(
            planifier(&d, &[r(None, "ok", "x")]).unwrap_err(),
            "Remplacement 1 : « avant » apparaît 2 fois dans html et js : donne un passage plus long."
        );
    }

    #[test]
    fn an_empty_passage_only_fills_an_empty_field() {
        let c = code("<p></p>", "", "x");
        let (editions, apres) =
            planifier(&c, &[r(Some(Champ::Css), "", "p { color: var(--text) }")]).unwrap();
        assert_eq!(apres.css, "p { color: var(--text) }");
        assert_eq!(
            editions,
            [Edition {
                champ: Champ::Css,
                debut: 0,
                longueur: 0,
                texte: "p { color: var(--text) }".into()
            }]
        );
        let vide = "Remplacement 1 : « avant » est vide : il ne sert qu'à remplir un champ vide nommé par « champ ».";
        assert_eq!(
            planifier(&c, &[r(Some(Champ::Js), "", "y")]).unwrap_err(),
            vide
        );
        assert_eq!(planifier(&c, &[r(None, "", "y")]).unwrap_err(), vide);
    }

    #[test]
    fn the_rust_module_is_searched_when_there_is_one() {
        let mut c = Code {
            html: "a".into(),
            ..Code::default()
        };
        let r = |champ, avant: &str| Remplacement {
            champ,
            avant: avant.into(),
            apres: "z".into(),
        };
        let e = planifier(&c, &[r(None, "f64")]).unwrap_err();
        assert!(e.ends_with("introuvable dans html, css et js."), "{e}");
        c.rust = "fn f(x: f64) {}".into();
        let (editions, apres) = planifier(&c, &[r(None, "f64")]).unwrap();
        assert_eq!(editions[0].champ, Champ::Rust);
        assert_eq!(apres.rust, "fn f(x: z) {}");
        let e = planifier(&c, &[r(None, "absent")]).unwrap_err();
        assert!(
            e.ends_with("introuvable dans html, css, js et rust."),
            "{e}"
        );
        // Le premier code d'un champ vide.
        c.rust.clear();
        let (_, apres) = planifier(&c, &[r(Some(Champ::Rust), "")]).unwrap();
        assert_eq!(apres.rust, "z");
    }
}
