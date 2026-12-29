//! Les opérations sur une carte du document.

use binome_langue::tr;
use loro::{LoroDoc, LoroMap, LoroText, LoroValue, ValueOrContainer};
use serde_json::Value;

use super::{Champ, Code, Edition, Manifest};
use crate::ops::{self, ElementInfo};
use crate::schema::kind;
use crate::{CoreError, Result};

/// Ce qu'une carte contient, lu d'un coup.
#[derive(Debug, Clone, PartialEq)]
pub struct Carte {
    pub element: ElementInfo,
    pub code: Code,
    /// Le manifeste tel qu'il est rangé (déjà vérifié à l'écriture).
    pub manifeste: Manifest,
    pub etat: serde_json::Map<String, Value>,
    pub createur: Option<String>,
    pub accorde: Option<Vec<String>>,
    pub refuse: Option<Vec<String>>,
    /// Les fichiers que l'humain lui a donnés lui-même : elle les enregistre
    /// sans redemander (`docs/cartes.md` § 5).
    pub confies: Vec<String>,
    pub couleurs: Vec<String>,
    /// Les droits du back-end que l'humain a permis, et ceux qu'il a refusés
    /// (voir [`super::Backend::droits`]).
    pub backend_accorde: Vec<String>,
    pub backend_refuse: Vec<String>,
}

/// Crée une carte ; rend son id.
pub fn creer(
    doc: &LoroDoc,
    canevas: &str,
    (x, y, w, h): (f64, f64, f64, f64),
    titre: &str,
    code: &Code,
    manifeste: &Manifest,
    createur: Option<&str>,
) -> Result<String> {
    let id = ops::create_element(doc, canevas, kind::CARTE, x, y, w, h, titre)?;
    let e = ops::element(doc, &id)?;
    for champ in Champ::TOUS {
        // Une carte qui ne s'en sert pas reste comme avant.
        if champ.facultatif() && code.champ(champ).is_empty() {
            continue;
        }
        let t = e.insert_container(champ.nom(), LoroText::new())?;
        t.insert(0, code.champ(champ))?;
    }
    e.insert("manifeste", loro_value(&manifeste.json()))?;
    e.insert_container("etat", LoroMap::new())?;
    if let Some(agent) = createur {
        e.insert("createur", agent)?;
    }
    Ok(id)
}

/// Une valeur JSON telle que Loro la range.
fn loro_value(v: &Value) -> LoroValue {
    serde_json::from_value(v.clone()).unwrap_or(LoroValue::Null)
}

/// La carte d'un élément qui en est une.
fn carte(doc: &LoroDoc, id: &str) -> Result<LoroMap> {
    let e = ops::element(doc, id)?;
    match e.get("kind") {
        Some(ValueOrContainer::Value(LoroValue::String(k))) if k.as_str() == kind::CARTE => Ok(e),
        _ => Err(CoreError::NotFound(tr!("carte {id}"))),
    }
}

/// La carte `id` (erreur si l'élément n'est pas une carte).
pub fn lire(doc: &LoroDoc, id: &str) -> Result<Carte> {
    let e = carte(doc, id)?;
    let v = serde_json::to_value(e.get_deep_value()).unwrap_or_default();
    let texte = |cle: &str| v[cle].as_str().unwrap_or_default().to_string();
    let liste = |cle: &str| -> Option<Vec<String>> {
        v[cle].as_array().map(|l| {
            l.iter()
                .filter_map(|s| s.as_str().map(String::from))
                .collect()
        })
    };
    Ok(Carte {
        element: ops::element_info(doc, id)?,
        code: Code {
            html: texte("html"),
            css: texte("css"),
            js: texte("js"),
            rust: texte("rust"),
            backend: texte("backend"),
        },
        manifeste: Manifest::lire(&v["manifeste"]).unwrap_or_default(),
        etat: v["etat"].as_object().cloned().unwrap_or_default(),
        createur: v["createur"].as_str().map(String::from),
        accorde: liste("reseauAccorde"),
        refuse: liste("reseauRefuse"),
        confies: liste("fichiersConfies").unwrap_or_default(),
        couleurs: liste("couleursPropres").unwrap_or_default(),
        backend_accorde: liste("backendAccorde").unwrap_or_default(),
        backend_refuse: liste("backendRefuse").unwrap_or_default(),
    })
}

/// Un texte du code d'une carte (créé s'il manque).
pub fn texte(doc: &LoroDoc, id: &str, champ: Champ) -> Result<LoroText> {
    let e = carte(doc, id)?;
    match e.get(champ.nom()) {
        Some(ValueOrContainer::Container(c)) if c.is_text() => c
            .into_text()
            .map_err(|_| CoreError::NotFound(format!("{} de {id}", champ.nom()))),
        _ => Ok(e.insert_container(champ.nom(), LoroText::new())?),
    }
}

/// Écrit une clé de l'état (`None` ou `null` : la retire).
pub fn ecrire_etat(doc: &LoroDoc, id: &str, cle: &str, valeur: Option<&Value>) -> Result<()> {
    let e = carte(doc, id)?;
    let etat = match e.get("etat") {
        Some(ValueOrContainer::Container(c)) if c.is_map() => c
            .into_map()
            .map_err(|_| CoreError::NotFound(tr!("état de {id}")))?,
        _ => e.insert_container("etat", LoroMap::new())?,
    };
    match valeur {
        None | Some(Value::Null) => etat.delete(cle)?,
        Some(v) => etat.insert(cle, loro_value(v))?,
    }
    Ok(())
}

/// Écrit une valeur de la carte (`manifeste`, `reseauAccorde`…) ; `None` la
/// retire.
pub fn ecrire_valeur(doc: &LoroDoc, id: &str, cle: &str, valeur: Option<&Value>) -> Result<()> {
    let e = carte(doc, id)?;
    match valeur {
        None => e.delete(cle)?,
        Some(v) => e.insert(cle, loro_value(v))?,
    }
    Ok(())
}

/// Applique des éditions, dans l'ordre, aux textes de la carte.
pub fn editer(doc: &LoroDoc, id: &str, editions: &[Edition]) -> Result<()> {
    carte(doc, id)?;
    for ed in editions {
        texte(doc, id, ed.champ)?.splice(ed.debut, ed.longueur, &ed.texte)?;
    }
    Ok(())
}

/// Remet tout le code d'une carte (retour à une version) : chaque texte est
/// changé par la plus petite différence.
pub fn remettre(doc: &LoroDoc, id: &str, code: &Code) -> Result<()> {
    let e = carte(doc, id)?;
    for champ in Champ::TOUS {
        if champ.facultatif() && code.champ(champ).is_empty() && e.get(champ.nom()).is_none() {
            continue;
        }
        // Sans délai imparti, le calcul de la différence ne peut pas échouer.
        texte(doc, id, champ)?
            .update(code.champ(champ), Default::default())
            .map_err(|_| CoreError::NotFound(format!("{} de {id}", champ.nom())))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ops, schema};
    use serde_json::json;

    fn projet() -> LoroDoc {
        let doc = LoroDoc::new();
        ops::init_project(&doc, "p").unwrap();
        doc
    }

    fn code(html: &str, css: &str, js: &str) -> Code {
        Code {
            html: html.into(),
            css: css.into(),
            js: js.into(),
            ..Code::default()
        }
    }

    fn json(doc: &LoroDoc) -> Value {
        serde_json::to_value(doc.get_deep_value()).unwrap()
    }

    #[test]
    fn a_card_is_created_with_its_code_and_read_back() {
        let doc = projet();
        let m = Manifest {
            lit: vec!["n1".into()],
            reseau: vec!["https://a.fr".into()],
            ..Default::default()
        };
        let id = creer(
            &doc,
            "root",
            (10.0, 20.0, 300.0, 200.0),
            "Météo",
            &code("<p>x</p>", "p{}", "go()"),
            &m,
            Some("a1"),
        )
        .unwrap();
        let v = json(&doc);
        let e = &v["elements"][&id];
        assert_eq!(e["kind"], "carte");
        assert_eq!(e["text"], "Météo");
        assert_eq!(e["html"], "<p>x</p>");
        assert_eq!(e["css"], "p{}");
        assert_eq!(e["js"], "go()");
        assert_eq!(
            e["manifeste"],
            json!({ "lit": ["n1"], "reseau": ["https://a.fr"] })
        );
        assert_eq!(e["etat"], json!({}));
        assert_eq!(e["createur"], "a1");
        assert_eq!(e["w"], 300.0);
        let c = lire(&doc, &id).unwrap();
        assert_eq!(c.element.kind, "carte");
        assert_eq!(c.element.text, "Météo");
        assert_eq!((c.element.x, c.element.y), (10.0, 20.0));
        assert_eq!(c.code, code("<p>x</p>", "p{}", "go()"));
        assert_eq!(c.manifeste, m);
        assert!(c.etat.is_empty());
        assert_eq!(c.createur.as_deref(), Some("a1"));
        assert_eq!((c.accorde, c.refuse), (None, None));
        assert!(c.couleurs.is_empty());
        // Une carte de l'humain n'a pas de créateur.
        let h = creer(
            &doc,
            "root",
            (0.0, 0.0, 1.0, 1.0),
            "",
            &Code::default(),
            &Manifest::default(),
            None,
        )
        .unwrap();
        assert!(json(&doc)["elements"][&h].get("createur").is_none());
        assert_eq!(lire(&doc, &h).unwrap().createur, None);
        assert!(
            creer(
                &doc,
                "absent",
                (0.0, 0.0, 1.0, 1.0),
                "",
                &Code::default(),
                &Manifest::default(),
                None
            )
            .is_err()
        );
    }

    #[test]
    fn a_card_has_a_rust_module_only_when_it_needs_one() {
        let doc = projet();
        let place = (0.0, 0.0, 1.0, 1.0);
        let vide = Manifest::default();
        let id = creer(&doc, "root", place, "", &code("a", "", ""), &vide, None).unwrap();
        let a_rust = |id: &str| {
            let e = &json(&doc)["elements"][id];
            assert_eq!(e.get("rust").is_some(), e.get("backend").is_some());
            e.get("rust").is_some()
        };
        remettre(&doc, &id, &code("b", "", "")).unwrap();
        assert!(!a_rust(&id));
        let avec = Code {
            rust: "fn f() {}".into(),
            backend: "import binome".into(),
            ..code("b", "", "")
        };
        remettre(&doc, &id, &avec).unwrap();
        assert_eq!(lire(&doc, &id).unwrap().code, avec);
        // Le retirer vide son texte.
        remettre(&doc, &id, &code("b", "", "")).unwrap();
        assert_eq!(lire(&doc, &id).unwrap().code, code("b", "", ""));
        let id = creer(&doc, "root", place, "", &avec, &vide, None).unwrap();
        assert!(a_rust(&id));
        assert_eq!(lire(&doc, &id).unwrap().code, avec);
    }

    #[test]
    fn only_cards_are_read_as_cards() {
        let doc = projet();
        let note = ops::create_note(&doc, schema::ROOT_CANVAS, 0.0, 0.0, "x").unwrap();
        assert!(lire(&doc, &note).is_err());
        assert!(lire(&doc, "absent").is_err());
        assert!(texte(&doc, &note, Champ::Js).is_err());
        assert!(ecrire_etat(&doc, &note, "a", Some(&json!(1))).is_err());
        assert!(ecrire_valeur(&doc, &note, "manifeste", None).is_err());
    }

    #[test]
    fn the_state_and_the_values_are_written_and_removed() {
        let doc = projet();
        let id = creer(
            &doc,
            "root",
            (0.0, 0.0, 1.0, 1.0),
            "t",
            &Code::default(),
            &Manifest::default(),
            None,
        )
        .unwrap();
        ecrire_etat(&doc, &id, "ville", Some(&json!("Lyon"))).unwrap();
        ecrire_etat(&doc, &id, "liste", Some(&json!([1, { "a": true }]))).unwrap();
        ecrire_etat(&doc, &id, "rien", Some(&json!(null))).unwrap();
        assert_eq!(
            json(&doc)["elements"][&id]["etat"],
            json!({ "ville": "Lyon", "liste": [1, { "a": true }] })
        );
        ecrire_etat(&doc, &id, "ville", None).unwrap();
        ecrire_etat(&doc, &id, "liste", Some(&Value::Null)).unwrap();
        assert_eq!(lire(&doc, &id).unwrap().etat, serde_json::Map::new());

        ecrire_valeur(&doc, &id, "reseauAccorde", Some(&json!(["https://a.fr"]))).unwrap();
        ecrire_valeur(&doc, &id, "reseauRefuse", Some(&json!(["https://b.fr"]))).unwrap();
        ecrire_valeur(&doc, &id, "couleursPropres", Some(&json!(["red"]))).unwrap();
        ecrire_valeur(&doc, &id, "manifeste", Some(&json!({ "modifie": ["n"] }))).unwrap();
        ecrire_valeur(&doc, &id, "backendAccorde", Some(&json!(["reseau"]))).unwrap();
        ecrire_valeur(&doc, &id, "backendRefuse", Some(&json!(["toujours"]))).unwrap();
        let c = lire(&doc, &id).unwrap();
        assert_eq!(c.accorde, Some(vec!["https://a.fr".to_string()]));
        assert_eq!(c.refuse, Some(vec!["https://b.fr".to_string()]));
        assert_eq!(c.couleurs, ["red"]);
        assert_eq!(
            (c.backend_accorde, c.backend_refuse),
            (vec!["reseau".to_string()], vec!["toujours".to_string()])
        );
        assert_eq!(c.manifeste.modifie, ["n"]);
        ecrire_valeur(&doc, &id, "reseauAccorde", None).unwrap();
        ecrire_valeur(&doc, &id, "couleursPropres", None).unwrap();
        let c = lire(&doc, &id).unwrap();
        assert_eq!((c.accorde, c.couleurs.len()), (None, 0));
        assert!(json(&doc)["elements"][&id].get("reseauAccorde").is_none());
    }

    #[test]
    fn a_state_that_is_not_a_map_is_replaced() {
        let doc = projet();
        let id = creer(
            &doc,
            "root",
            (0.0, 0.0, 1.0, 1.0),
            "t",
            &Code::default(),
            &Manifest::default(),
            None,
        )
        .unwrap();
        // Un client a écrit l'état comme une simple valeur.
        let e = doc
            .get_map(schema::ELEMENTS)
            .get(&id)
            .unwrap()
            .into_container()
            .unwrap()
            .into_map()
            .unwrap();
        e.insert("etat", 3).unwrap();
        assert!(lire(&doc, &id).unwrap().etat.is_empty());
        ecrire_etat(&doc, &id, "a", Some(&json!(1))).unwrap();
        assert_eq!(json(&doc)["elements"][&id]["etat"], json!({ "a": 1 }));
        // Un état d'une autre sorte de conteneur aussi.
        e.insert_container("etat", loro::LoroList::new()).unwrap();
        ecrire_etat(&doc, &id, "b", Some(&json!(2))).unwrap();
        assert_eq!(json(&doc)["elements"][&id]["etat"], json!({ "b": 2 }));
        // Un champ du code qui n'est pas un texte est remplacé par un texte.
        e.insert_container("js", LoroMap::new()).unwrap();
        texte(&doc, &id, Champ::Js)
            .unwrap()
            .insert(0, "ok")
            .unwrap();
        assert_eq!(lire(&doc, &id).unwrap().code.js, "ok");
        // Un manifeste illisible se lit vide.
        e.insert("manifeste", "n'importe").unwrap();
        assert_eq!(lire(&doc, &id).unwrap().manifeste, Manifest::default());
    }

    #[test]
    fn editions_and_restores_change_the_texts() {
        let doc = projet();
        let id = creer(
            &doc,
            "root",
            (0.0, 0.0, 1.0, 1.0),
            "t",
            &code("<p>été</p>", "", "a();"),
            &Manifest::default(),
            None,
        )
        .unwrap();
        editer(
            &doc,
            &id,
            &[
                Edition {
                    champ: Champ::Html,
                    debut: 3,
                    longueur: 3,
                    texte: "hiver".into(),
                },
                Edition {
                    champ: Champ::Css,
                    debut: 0,
                    longueur: 0,
                    texte: "p{}".into(),
                },
                Edition {
                    champ: Champ::Js,
                    debut: 0,
                    longueur: 1,
                    texte: "b".into(),
                },
            ],
        )
        .unwrap();
        assert_eq!(
            lire(&doc, &id).unwrap().code,
            code("<p>hiver</p>", "p{}", "b();")
        );
        assert_eq!(texte(&doc, &id, Champ::Css).unwrap().to_string(), "p{}");
        remettre(&doc, &id, &code("<p>été</p>", "", "a();")).unwrap();
        assert_eq!(
            lire(&doc, &id).unwrap().code,
            code("<p>été</p>", "", "a();")
        );
        assert!(editer(&doc, "absent", &[]).is_err());
        assert!(remettre(&doc, "absent", &Code::default()).is_err());
    }
}
