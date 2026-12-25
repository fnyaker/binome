use super::*;
use crate::cartes::{Code, Manifest};
use crate::ops;

fn sujet(nom: &str) -> Sujet {
    Sujet {
        nom: nom.into(),
        schema: None,
    }
}

fn evenement(sujet: &str, canevas: Option<&str>, horodatage: u64) -> Evenement {
    Evenement {
        sujet: sujet.into(),
        donnees: json!(horodatage),
        de: Source {
            id: "carte:c".into(),
            nom: "carte « C »".into(),
        },
        portee: canevas.unwrap_or("projet").into(),
        canevas: canevas.map(String::from),
        horodatage,
        appel: false,
    }
}

#[test]
fn a_project_topic_reaches_the_whole_project_by_default() {
    for vide in [None, Some(""), Some("  ")] {
        assert_eq!(Portee::de_carte(vide, "projet/x"), Portee::Projet);
        assert_eq!(Portee::de_carte(vide, "projets/x"), Portee::Canevas);
        assert_eq!(Portee::de_carte(vide, "x"), Portee::Canevas);
    }
    assert_eq!(
        Portee::de_carte(Some("canevas"), "projet/x"),
        Portee::Canevas
    );
    assert_eq!(
        Portee::de_carte(Some("c1"), "projet/x"),
        Portee::Id("c1".into())
    );
}

#[test]
fn a_question_is_kept_in_the_history_but_is_never_the_last_value() {
    let mut bus = Bus::default();
    bus.ranger(evenement("x", None, 1));
    bus.ranger(Evenement {
        appel: true,
        ..evenement("x", None, 2)
    });
    assert_eq!(bus.derniere("x", "c1").unwrap().horodatage, 1);
    assert_eq!(bus.lire(Some("x"), None, 10).len(), 2);
    let j = serde_json::to_value(evenement("x", None, 1)).unwrap();
    assert!(j.get("appel").is_none(), "absent : pas une question");
}

#[test]
fn a_card_reads_the_recent_events_it_can_see() {
    let mut bus = Bus::default();
    for (sujet, canevas, t) in [
        ("x", None, 1),
        ("x", Some("c1"), 2),
        ("x", Some("c2"), 3),
        ("y", None, 4),
        ("x", None, 5),
    ] {
        bus.ranger(evenement(sujet, canevas, t));
    }
    bus.ranger(Evenement {
        appel: true,
        ..evenement("x", None, 6)
    });
    let vus = |c, n| -> Vec<u64> {
        let l = bus.passes("x", c, n);
        l.iter().map(|e| e.horodatage).collect()
    };
    assert_eq!(vus("c1", 10), [1, 2, 5]);
    assert_eq!(vus("c1", 2), [2, 5]);
    assert_eq!(vus("c2", 10), [1, 3, 5]);
}

#[test]
fn a_topic_name_is_trimmed_short_and_without_spaces() {
    assert_eq!(
        verifier_sujet(" projet/brochage ").unwrap(),
        "projet/brochage"
    );
    let long = "a".repeat(MAX_SUJET);
    assert_eq!(verifier_sujet(&long).unwrap(), long);
    assert_eq!(
        verifier_sujet(&format!("{long}é")).unwrap_err(),
        format!("Un sujet fait de 1 à 200 caractères : « {long}é ».")
    );
    assert_eq!(
        verifier_sujet("  ").unwrap_err(),
        "Un sujet ne peut pas être vide."
    );
    assert_eq!(
        verifier_sujet("deux mots").unwrap_err(),
        "Un sujet s'écrit sans espace : « deux mots » (par exemple projet/brochage)."
    );
    assert!(verifier_sujet("a\u{7}b").is_err(), "contrôle");
    assert!(verifier_sujet("a\tb").is_err());
}

#[test]
fn topics_are_a_list_or_an_object_of_schemas() {
    assert_eq!(
        lire_sujets("publie", &json!(["a", " a ", "b"])).unwrap(),
        [sujet("a"), sujet("b")],
        "rognés, sans doublon"
    );
    let schema = json!({ "type": "number" });
    let liste = lire_sujets(
        "ecoute",
        &json!({ "a": null, "b": true, "c": schema.clone() }),
    )
    .unwrap();
    assert_eq!(
        liste,
        [
            sujet("a"),
            sujet("b"),
            Sujet {
                nom: "c".into(),
                schema: Some(schema.clone())
            }
        ]
    );
    assert_eq!(
        sujets_json(&liste),
        json!({ "a": null, "b": null, "c": schema })
    );
    assert_eq!(sujets_json(&[sujet("a"), sujet("b")]), json!(["a", "b"]));
    assert_eq!(sujets_json(&[]), json!([]));
    assert_eq!(
        lire_sujets("publie", &json!("a")).unwrap_err(),
        "manifeste.publie doit être une liste de sujets, ou un objet sujet → type d'échange ou schéma JSON."
    );
    assert_eq!(
        lire_sujets("ecoute", &json!(["a", 3])).unwrap_err(),
        "manifeste.ecoute doit être une liste de sujets, ou un objet sujet → type d'échange ou schéma JSON."
    );
    assert_eq!(
        lire_sujets("publie", &json!(["a b"])).unwrap_err(),
        "manifeste.publie : Un sujet s'écrit sans espace : « a b » (par exemple projet/brochage)."
    );
    let err = lire_sujets("ecoute", &json!({ "x": { "type": "nombre" } })).unwrap_err();
    assert!(
        err.starts_with("manifeste.ecoute : le schéma de « x » est invalide : "),
        "{err}"
    );
    assert!(
        lire_sujets(
            "publie",
            &json!({ "x": { "$ref": "https://exemple.fr/s.json" } })
        )
        .is_err(),
        "pas de référence externe"
    );
    let cinquante: Vec<String> = (0..MAX_SUJETS).map(|i| format!("s{i}")).collect();
    assert_eq!(lire_sujets("publie", &json!(cinquante)).unwrap().len(), 50);
    let trop: Vec<String> = (0..=MAX_SUJETS).map(|i| format!("s{i}")).collect();
    assert_eq!(
        lire_sujets("publie", &json!(trop)).unwrap_err(),
        "manifeste.publie : 50 sujets au plus."
    );
}

#[test]
fn data_is_checked_against_a_schema_in_french() {
    let schema = json!({
        "type": "object",
        "properties": {
            "valeur": { "type": "number", "minimum": 0, "maximum": 10 },
            "nom": { "type": "string", "minLength": 2, "maxLength": 4 },
            "sorte": { "enum": ["a", "b"] },
            "fixe": { "const": 1 },
            "deux": { "type": ["string", "null"] },
            "liste": { "type": "array", "minItems": 1 },
            "ferme": { "type": "object", "additionalProperties": false }
        },
        "required": ["valeur"]
    });
    let faute = |v: Value| valider(&schema, &v).unwrap_err();
    assert_eq!(valider(&schema, &json!({ "valeur": 3 })), Ok(()));
    assert_eq!(faute(json!(3)), "à la racine : doit être de type object");
    assert_eq!(faute(json!({})), "à la racine : la clé \"valeur\" manque");
    assert_eq!(
        faute(json!({ "valeur": "a" })),
        "à /valeur : doit être de type number"
    );
    assert_eq!(
        faute(json!({ "valeur": -1 })),
        "à /valeur : doit valoir au moins 0"
    );
    assert_eq!(
        faute(json!({ "valeur": 11 })),
        "à /valeur : doit valoir au plus 10"
    );
    assert_eq!(
        faute(json!({ "valeur": 1, "nom": "a" })),
        "à /nom : doit faire au moins 2 caractères"
    );
    assert_eq!(
        faute(json!({ "valeur": 1, "nom": "abcde" })),
        "à /nom : doit faire au plus 4 caractères"
    );
    assert_eq!(
        faute(json!({ "valeur": 1, "sorte": "c" })),
        "à /sorte : doit être une de ces valeurs : [\"a\",\"b\"]"
    );
    assert_eq!(
        faute(json!({ "valeur": 1, "fixe": 2 })),
        "à /fixe : doit valoir 1"
    );
    assert_eq!(
        faute(json!({ "valeur": 1, "deux": 3 })),
        "à /deux : doit être de type null ou string"
    );
    assert_eq!(
        faute(json!({ "valeur": 1, "liste": [] })),
        "à /liste : la règle « minItems » n'est pas respectée"
    );
    assert_eq!(
        faute(json!({ "valeur": 1, "ferme": { "x": 1, "y": 2 } })),
        "à /ferme : clés en trop : x, y"
    );
    assert!(
        valider(&json!({ "type": 3 }), &json!(1)).is_err(),
        "schéma invalide"
    );
}

#[test]
fn a_scope_reads_its_name() {
    assert_eq!(Portee::lire(None), Portee::Canevas);
    assert_eq!(Portee::lire(Some(" ")), Portee::Canevas);
    assert_eq!(Portee::lire(Some("canevas")), Portee::Canevas);
    assert_eq!(Portee::lire(Some(" projet ")), Portee::Projet);
    assert_eq!(Portee::lire(Some(" c1 ")), Portee::Id("c1".into()));
    assert_eq!(Portee::Canevas.nom(), "canevas");
    assert_eq!(Portee::Projet.nom(), "projet");
    assert_eq!(Portee::Id("c1".into()).nom(), "c1");
}

#[test]
fn an_event_reaches_its_canvas_or_the_whole_project() {
    assert!(evenement("s", None, 1).atteint("a"));
    assert!(evenement("s", Some("a"), 1).atteint("a"));
    assert!(!evenement("s", Some("a"), 1).atteint("b"));
    let e = evenement("s", Some("a"), 7);
    assert_eq!(
        serde_json::to_value(&e).unwrap(),
        json!({
            "sujet": "s", "donnees": 7, "de": { "id": "carte:c", "nom": "carte « C »" },
            "portee": "a", "canevas": "a", "horodatage": 7
        })
    );
    let projet = serde_json::to_value(evenement("s", None, 1)).unwrap();
    assert!(
        projet.get("canevas").is_none(),
        "absent pour tout le projet"
    );
    assert_eq!(
        serde_json::from_value::<Evenement>(projet).unwrap(),
        evenement("s", None, 1)
    );
}

/// Un projet avec deux sous-canevas et des cartes : (doc, a, b).
fn projet() -> (LoroDoc, String, String) {
    let doc = LoroDoc::new();
    ops::init_project(&doc, "p").unwrap();
    let (a, _) = ops::create_subcanvas(&doc, "root", "A", 0.0, 0.0).unwrap();
    let (b, _) = ops::create_subcanvas(&doc, "root", "B", 0.0, 0.0).unwrap();
    (doc, a, b)
}

fn carte(doc: &LoroDoc, canevas: &str, titre: &str, manifeste: Value) -> String {
    let m = Manifest::lire(&manifeste).unwrap();
    cartes::creer(
        doc,
        canevas,
        (0.0, 0.0, 100.0, 100.0),
        titre,
        &Code::default(),
        &m,
        None,
    )
    .unwrap()
}

#[test]
fn events_go_to_the_cards_that_listen_where_the_scope_reaches() {
    let (doc, a, b) = projet();
    let curseur = carte(&doc, &a, "Curseur", json!({ "publie": ["x"] }));
    let ga = carte(&doc, &a, "Graphique A", json!({ "ecoute": ["x"] }));
    let gb = carte(&doc, &b, "Graphique B", json!({ "ecoute": ["x", "y"] }));
    let autre = carte(&doc, &b, "Autre", json!({ "ecoute": ["y"] }));
    ops::create_note(&doc, &a, 0.0, 0.0, "note").unwrap();
    let toutes = cartes_du_projet(&doc);
    let mut attendu = vec![curseur.clone(), ga.clone(), gb.clone(), autre.clone()];
    attendu.sort();
    assert_eq!(
        toutes
            .iter()
            .map(|c| c.element.id.clone())
            .collect::<Vec<_>>(),
        attendu,
        "les cartes seulement, triées"
    );
    let ids = |canevas: Option<&str>, s: &str| -> Vec<String> {
        destinataires(&toutes, s, canevas)
            .iter()
            .map(|c| c.element.id.clone())
            .collect()
    };
    assert_eq!(ids(Some(&a), "x"), std::slice::from_ref(&ga));
    assert_eq!(ids(Some(&b), "x"), std::slice::from_ref(&gb));
    let mut projet = vec![ga.clone(), gb.clone()];
    projet.sort();
    assert_eq!(ids(None, "x"), projet);
    let mut y = vec![gb.clone(), autre.clone()];
    y.sort();
    assert_eq!(ids(None, "y"), y);
    assert!(ids(None, "z").is_empty());
    assert!(ids(Some("root"), "x").is_empty());
}

#[test]
fn data_must_respect_the_publisher_and_the_listeners_in_scope() {
    let (doc, a, b) = projet();
    let nombre = json!({ "type": "number" });
    let petit = json!({ "type": "number", "maximum": 5 });
    let p = carte(&doc, &a, "Curseur", json!({ "publie": { "x": nombre } }));
    carte(&doc, &a, "Libre", json!({ "ecoute": ["x"] }));
    let g = carte(&doc, &b, " Graphique ", json!({ "ecoute": { "x": petit } }));
    let toutes = cartes_du_projet(&doc);
    let publieur = toutes.iter().find(|c| c.element.id == p);
    let ok =
        |canevas: Option<&str>, v: Value| verifier_donnees(&toutes, "x", canevas, publieur, &v);
    assert_eq!(ok(Some(&a), json!(9)), Ok(()), "B n'est pas atteint");
    assert_eq!(
        ok(Some(&a), json!("9")).unwrap_err(),
        format!(
            "Donnée refusée pour « x » : elle ne respecte pas le schéma de la carte « Curseur » ({p}, manifeste.publie) à la racine : doit être de type number."
        )
    );
    assert_eq!(
        ok(None, json!(9)).unwrap_err(),
        format!(
            "Donnée refusée pour « x » : elle ne respecte pas le schéma de la carte « Graphique » ({g}, manifeste.ecoute) à la racine : doit valoir au plus 5."
        )
    );
    assert_eq!(ok(Some(&b), json!(3)), Ok(()));
    // Sans carte qui publie (un agent) : les schémas des cartes qui écoutent.
    assert!(verifier_donnees(&toutes, "x", Some(&b), None, &json!(9)).is_err());
    assert_eq!(
        verifier_donnees(&toutes, "x", Some(&a), None, &json!("a")),
        Ok(())
    );
    // La taille.
    // 64 Kio : 65 536 octets, guillemets compris.
    let gros = json!("a".repeat(65_534));
    assert_eq!(verifier_donnees(&[], "x", None, None, &gros), Ok(()));
    let trop = json!("a".repeat(65_535));
    assert_eq!(
        verifier_donnees(&[], "x", None, None, &trop).unwrap_err(),
        "La donnée de « x » dépasse 64 Kio une fois en JSON."
    );
}

#[test]
fn timestamps_always_grow() {
    let mut bus = Bus::default();
    assert_eq!(bus.horloge(), 0);
    assert_eq!(bus.horodatage(100), 100);
    assert_eq!(bus.horodatage(100), 101, "jamais deux fois le même");
    assert_eq!(bus.horodatage(50), 102, "l'horloge ne recule pas");
    assert_eq!(bus.horodatage(500), 500);
    assert_eq!(bus.horloge(), 500);
}

#[test]
fn the_rate_is_limited_per_key_over_one_second() {
    let mut bus = Bus::default();
    for i in 0..3 {
        assert!(bus.permis("c", 1000 + i, 3));
    }
    assert!(!bus.permis("c", 1999, 3), "trois par seconde");
    assert!(bus.permis("d", 1999, 3), "par clé");
    assert!(
        bus.permis("c", 2000, 3),
        "le premier est sorti de la fenêtre"
    );
    assert!(!bus.permis("c", 2000, 3));
    assert!(
        bus.permis("c", 2001, 3),
        "à une seconde pile, le deuxième sort"
    );
    assert!(!bus.permis("c", 2001, 3));
    assert!(!bus.permis("e", 0, 0), "zéro : rien ne passe");
    // Une horloge qui recule ne vide pas la fenêtre.
    let mut bus = Bus::default();
    assert!(bus.permis("c", 5000, 1));
    assert!(!bus.permis("c", 4000, 1));
}

#[test]
fn the_last_value_is_kept_per_topic_and_canvas() {
    let mut bus = Bus::default();
    assert_eq!(bus.derniere("x", "a"), None);
    bus.ranger(evenement("x", Some("a"), 10));
    bus.ranger(evenement("x", None, 20));
    bus.ranger(evenement("x", Some("b"), 30));
    bus.ranger(evenement("y", Some("a"), 40));
    assert_eq!(bus.horloge(), 40);
    assert_eq!(
        bus.derniere("x", "a").unwrap().horodatage,
        20,
        "le projet, plus récent"
    );
    assert_eq!(bus.derniere("x", "b").unwrap().horodatage, 30);
    assert_eq!(bus.derniere("x", "c").unwrap().horodatage, 20);
    assert_eq!(bus.derniere("y", "a").unwrap().horodatage, 40);
    assert_eq!(bus.derniere("y", "b"), None);
    bus.ranger(evenement("x", Some("a"), 50));
    assert_eq!(bus.derniere("x", "a").unwrap().horodatage, 50);
    let toutes: Vec<u64> = bus.dernieres().map(|e| e.horodatage).collect();
    assert_eq!(toutes, [20, 50, 30, 40], "par sujet, puis canevas");
}

#[test]
fn the_history_is_read_by_topic_and_since_a_timestamp() {
    let mut bus = Bus::default();
    for t in 1..=5 {
        bus.ranger(evenement(
            if t % 2 == 0 { "pair" } else { "impair" },
            None,
            t,
        ));
    }
    let h = |s: Option<&str>, d: Option<u64>, n: usize| -> Vec<u64> {
        bus.lire(s, d, n).iter().map(|e| e.horodatage).collect()
    };
    assert_eq!(h(None, None, 10), [1, 2, 3, 4, 5]);
    assert_eq!(h(None, None, 2), [4, 5], "les plus récents");
    assert_eq!(h(Some("pair"), None, 10), [2, 4]);
    assert_eq!(h(None, Some(3), 10), [4, 5], "strictement après");
    assert_eq!(h(Some("impair"), Some(1), 1), [5]);
    assert!(h(None, Some(5), 10).is_empty());
    assert!(h(None, None, 0).is_empty());
}

#[test]
fn the_history_keeps_the_last_thousand_events() {
    let mut bus = Bus::default();
    for t in 1..=(MAX_HISTORIQUE as u64 + 1) {
        bus.ranger(evenement("x", None, t));
    }
    let tout = bus.lire(None, None, usize::MAX);
    assert_eq!(tout.len(), MAX_HISTORIQUE);
    assert_eq!(tout[0].horodatage, 2);
}

#[test]
fn a_bus_reloads_its_last_values() {
    let bus = Bus::charger([evenement("x", None, 30), evenement("y", Some("a"), 10)]);
    assert_eq!(bus.horloge(), 30);
    let h: Vec<u64> = bus
        .lire(None, None, 10)
        .iter()
        .map(|e| e.horodatage)
        .collect();
    assert_eq!(h, [10, 30], "dans l'ordre");
    assert_eq!(bus.derniere("y", "a").unwrap().horodatage, 10);
}
