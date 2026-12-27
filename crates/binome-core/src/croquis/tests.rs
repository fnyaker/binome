use super::*;

fn etat(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}

/// Un seul trait, avec ces champs.
fn un(v: Value) -> Option<Trait> {
    lire(&etat(json!({ "trait:a": v }))).pop()
}

#[test]
fn the_sheet_is_read_from_back_to_front() {
    let l = lire(&etat(json!({
        "trait:c": { "forme": "ligne", "x": 1, "y": 2, "x2": 3, "y2": 4, "ordre": 1 },
        "trait:b": { "forme": "fleche", "x": 1, "y": 2, "x2": 3, "y2": 4, "ordre": 2, "couleur": "rouge", "epaisseur": "epais", "auteur": "a1" },
        "trait:a": { "forme": "texte", "x": 0, "y": 800, "texte": " <b> ", "ordre": 2, "couleur": "mauve", "epaisseur": 3 },
        "trait:d": { "forme": "stylo", "points": "1,2,50 3.5,-4" },
        "autre": { "forme": "ligne", "x": 1, "y": 2, "x2": 3, "y2": 4 },
    })));
    let ids: Vec<&str> = l.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["d", "c", "a", "b"]);
    assert_eq!(l[0].forme, Forme::Stylo(vec![(1.0, 2.0), (3.5, -4.0)]));
    assert_eq!(l[1].forme, Forme::Ligne((1.0, 2.0), (3.0, 4.0)));
    assert_eq!(
        (l[1].couleur, l[1].epais, l[1].auteur.as_str()),
        ("encre", false, "")
    );
    assert_eq!(l[2].forme, Forme::Texte((0.0, 800.0), " <b> ".into()));
    assert_eq!((l[2].couleur, l[2].epais), ("encre", false));
    assert_eq!(
        (l[3].couleur, l[3].epais, l[3].auteur.as_str()),
        ("rouge", true, "a1")
    );
    assert_eq!(textes(&l), " <b> ");
}

#[test]
fn what_is_not_a_stroke_is_ignored() {
    let coin = |x: Value| json!({ "forme": "ligne", "x": x, "y": 0, "x2": 9, "y2": 9 });
    for bon in [json!(-1200), json!(2400), json!(0)] {
        assert!(un(coin(bon.clone())).is_some(), "{bon}");
    }
    for faux in [
        json!(-1200.1),
        json!(2400.1),
        json!(1e300),
        json!("3"),
        json!(null),
    ] {
        assert!(un(coin(faux.clone())).is_none(), "{faux}");
    }
    let y = |y: f64| json!({ "forme": "ligne", "x": 0, "y": 0, "x2": 9, "y2": y });
    assert!(un(y(1600.0)).is_some() && un(y(1601.0)).is_none());
    let boite =
        |l: f64, h: f64| json!({ "forme": "ellipse", "x": 0, "y": 0, "largeur": l, "hauteur": h });
    assert_eq!(
        un(boite(5.0, 6.0)).unwrap().forme,
        Forme::Ellipse((0.0, 0.0), (5.0, 6.0))
    );
    assert!(un(boite(0.0, 6.0)).is_none() && un(boite(5.0, 0.0)).is_none());
    let stylo = |p: &str| un(json!({ "forme": "stylo", "points": p }));
    for faux in [
        "", "1", "1,x", "NaN,1", "inf,1", "1,2  3,4", "1,2 3", "9999,1", "1,9999",
    ] {
        assert!(stylo(faux).is_none(), "{faux}");
    }
    let n = |n: usize| vec!["1,2"; n].join(" ");
    assert!(stylo(&n(2000)).is_some() && stylo(&n(2001)).is_none());
    let texte = |t: String| un(json!({ "forme": "texte", "x": 0, "y": 0, "texte": t }));
    assert!(texte("é".repeat(500)).is_some() && texte("é".repeat(501)).is_none());
    assert!(texte(" \n".into()).is_none());
    for faux in [
        json!({ "forme": "script", "x": 0, "y": 0 }),
        json!({}),
        json!("x"),
        json!(null),
    ] {
        assert!(un(faux.clone()).is_none(), "{faux}");
    }
}

#[test]
fn a_sheet_keeps_its_first_five_thousand_strokes() {
    let v: Map<String, Value> = (0..5001)
        .map(|i| {
            (
                format!("trait:{i}"),
                json!({ "forme": "stylo", "points": "1,1", "ordre": i }),
            )
        })
        .collect();
    let l = lire(&v);
    assert_eq!((l.len(), l[4999].ordre), (5000, 4999.0));
}

#[test]
fn a_sheet_is_told_in_words() {
    assert_eq!(
        decrire(&[], ""),
        "Feuille de 1200 × 800, x vers la droite, y vers le bas. Rien n'y est dessiné."
    );
    let l = lire(&etat(json!({
        "trait:a": { "forme": "rectangle", "x": 10, "y": 20, "largeur": 100.4, "hauteur": 50, "ordre": 1, "couleur": "bleu" },
        "trait:b": { "forme": "ellipse", "x": 10, "y": 20, "largeur": 100, "hauteur": 50, "ordre": 2 },
        "trait:c": { "forme": "fleche", "x": 1, "y": 2, "x2": 3, "y2": 4, "ordre": 3, "epaisseur": "epais", "couleur": "rouge" },
        "trait:d": { "forme": "ligne", "x": 1, "y": 2, "x2": 3, "y2": 4, "ordre": 4 },
        "trait:e": { "forme": "texte", "x": 5, "y": 6, "texte": "un\ndeux", "ordre": 5 },
        "trait:f": { "forme": "stylo", "points": "10,40 60,10 30,90", "ordre": 6 },
        "trait:g": { "forme": "stylo", "points": "0,0 100,0 100,50 0,19", "ordre": 7 },
        "trait:h": { "forme": "stylo", "points": "3,3 9,10", "ordre": 8 },
        "trait:i": { "forme": "stylo", "points": "0,0 100,0 100,50 0,20", "ordre": 9 },
        "trait:j": { "forme": "stylo", "points": "0,0 8,0", "ordre": 10 },
    })));
    assert_eq!(
        decrire(&l, "plan.png"),
        "Feuille de 1200 × 800, x vers la droite, y vers le bas, sur l'image plan.png. 10 formes, du fond au devant :\n\
         - rectangle de (10, 20) à (110, 70), bleu [a]\n\
         - ellipse de (10, 20) à (110, 70) [b]\n\
         - flèche de (1, 2) vers (3, 4), rouge, épais [c]\n\
         - ligne de (1, 2) à (3, 4) [d]\n\
         - texte « un / deux » en (5, 6) [e]\n\
         - tracé libre de (10, 40) à (30, 90), dans la zone (10, 10) à (60, 90) [f]\n\
         - tracé fermé autour de (0, 0) à (100, 50) [g]\n\
         - point en (3, 3) [h]\n\
         - tracé libre de (0, 0) à (0, 20), dans la zone (0, 0) à (100, 50) [i]\n\
         - tracé libre de (0, 0) à (8, 0), dans la zone (0, 0) à (8, 0) [j]"
    );
    assert!(decrire(&l[..1], "").contains(". 1 forme, du fond"));
}

#[test]
fn a_closed_stroke_is_closed_wherever_it_is() {
    let t = un(json!({ "forme": "stylo", "points": "200,300 300,300 300,350 200,310" }));
    assert_eq!(
        t.unwrap().dire(),
        "- tracé fermé autour de (200, 300) à (300, 350) [a]"
    );
}

#[test]
fn a_crowded_sheet_still_tells_its_texts() {
    let feuille = |n: usize, dernier: Value| {
        let mut v: Map<String, Value> = (0..n)
            .map(|i| {
                (
                    format!("trait:{i}"),
                    json!({ "forme": "stylo", "points": "1,1", "ordre": i }),
                )
            })
            .collect();
        v.insert("trait:z".into(), dernier);
        decrire(&lire(&v), "")
    };
    let texte = json!({ "forme": "texte", "x": 1, "y": 1, "texte": "à la fin", "ordre": 9999 });
    let plein = feuille(199, texte.clone());
    assert!(
        plein.ends_with("texte « à la fin » en (1, 1) [z]"),
        "{plein}"
    );
    let trop = feuille(201, texte);
    assert!(
        trop.ends_with("[199]\n(2 de plus.) Leurs textes :\nà la fin"),
        "{trop}"
    );
    let muet = feuille(
        200,
        json!({ "forme": "stylo", "points": "1,1", "ordre": 9999 }),
    );
    assert!(muet.ends_with("[199]\n(1 de plus.)"), "{muet}");
}

fn plan(actuels: &[Trait], traits: Value, effacer: Value) -> Result<Plan, String> {
    planifier(actuels, &traits, &effacer, "a1")
}

#[test]
fn an_agent_draws_checked_shapes_in_order() {
    let deja = lire(&etat(
        json!({ "trait:x": { "forme": "stylo", "points": "1,1", "ordre": 7 } }),
    ));
    let p = plan(
        &deja,
        json!([
            { "forme": "flèche", "x": 0, "y": 0, "x2": 1200, "y2": 800, "couleur": "rouge", "epaisseur": "épais", "onload": "x" },
            { "forme": "texte", "x": 1.26, "y": 2, "texte": "  <script>  " },
            { "forme": "rectangle", "x": 200, "y": 0, "largeur": 1000, "hauteur": 800 },
        ]),
        json!(null),
    )
    .unwrap();
    assert_eq!((p.total, p.efface.len()), (4, 0));
    let v: Vec<&Value> = p.ajoute.iter().map(|(_, v)| v).collect();
    assert_eq!(
        *v[0],
        json!({ "forme": "fleche", "x": 0.0, "y": 0.0, "x2": 1200.0, "y2": 800.0, "couleur": "rouge", "epaisseur": "epais", "ordre": 8.0, "auteur": "a1" })
    );
    assert_eq!(
        *v[1],
        json!({ "forme": "texte", "x": 1.3, "y": 2.0, "texte": "<script>", "couleur": "encre", "epaisseur": "fin", "ordre": 9.0, "auteur": "a1" })
    );
    assert_eq!(
        (&v[2]["largeur"], &v[2]["ordre"]),
        (&json!(1000.0), &json!(10.0))
    );
    // Ce qui est dessiné se relit tel quel.
    let relu: Map<String, Value> = p
        .ajoute
        .iter()
        .map(|(id, v)| (cle(id), v.clone()))
        .collect();
    assert_eq!(lire(&relu).len(), 3);
    let premier = plan(
        &[],
        json!([{ "forme": "ellipse", "x": 0, "y": 0, "largeur": 1, "hauteur": 1 }]),
        json!(false),
    );
    assert_eq!(premier.unwrap().ajoute[0].1["ordre"], 1.0);
}

#[test]
fn a_wrong_shape_draws_nothing_and_says_which() {
    let bon = json!({ "forme": "ligne", "x": 0, "y": 0, "x2": 5, "y2": 5 });
    let avec = |cle: &str, v: Value| {
        let mut o = bon.clone();
        o[cle] = v;
        o
    };
    for (forme, attendu) in [
        (
            json!("x"),
            "« forme » attendue parmi ligne, fleche, rectangle, ellipse, texte.",
        ),
        (avec("forme", json!("stylo")), "« forme » attendue"),
        (avec("x", json!(-1)), "« x » attendu, de 0 à 1200."),
        (avec("y", json!(801)), "« y » attendu, de 0 à 800."),
        (avec("x2", json!("5")), "« x2 »"),
        (avec("y2", json!(null)), "« y2 »"),
        (
            json!({ "forme": "ligne", "x": 5, "y": 5, "x2": 5, "y2": 5.5 }),
            "même endroit",
        ),
        (
            avec("couleur", json!("#fff")),
            "« couleur » attendue parmi encre, rouge, bleu, vert, ambre.",
        ),
        (
            avec("epaisseur", json!(3)),
            "« epaisseur » attendue parmi fin, epais.",
        ),
        (
            json!({ "forme": "texte", "x": 0, "y": 0, "texte": " " }),
            "« texte » attendu, 500 caractères",
        ),
        (
            json!({ "forme": "texte", "x": 0, "y": 0, "texte": "é".repeat(501) }),
            "« texte »",
        ),
        (
            json!({ "forme": "rectangle", "x": 0, "y": 0, "largeur": 0, "hauteur": 5 }),
            "« largeur » attendu, de 1 à 1200.",
        ),
        (
            json!({ "forme": "rectangle", "x": 0, "y": 0, "largeur": 5 }),
            "« hauteur » attendu, de 1 à 800.",
        ),
        (
            json!({ "forme": "ellipse", "x": 1000, "y": 0, "largeur": 201, "hauteur": 5 }),
            "dépasse de la feuille (1200 × 800)",
        ),
        (
            json!({ "forme": "ellipse", "x": 0, "y": 700, "largeur": 5, "hauteur": 101 }),
            "dépasse",
        ),
    ] {
        let e = plan(&[], json!([bon, forme]), json!(null)).unwrap_err();
        assert!(e.starts_with("Forme 2 : ") && e.contains(attendu), "{e}");
    }
    let long = json!({ "forme": "ligne", "x": 5, "y": 5, "x2": 5, "y2": 6 });
    assert!(plan(&[], json!([long]), json!(null)).is_ok());
    let coin = json!({ "forme": "rectangle", "x": 200, "y": 100, "largeur": 1000, "hauteur": 700 });
    assert!(plan(&[], json!([coin]), json!(null)).is_ok());
    let texte = json!({ "forme": "texte", "x": 0, "y": 0, "texte": "é".repeat(500) });
    assert!(plan(&[], json!([texte]), json!(null)).is_ok());
    let n = |n: usize| json!(vec![bon.clone(); n]);
    assert_eq!(plan(&[], n(500), json!(null)).unwrap().total, 500);
    assert!(
        plan(&[], n(501), json!(null))
            .unwrap_err()
            .starts_with("500 formes au plus")
    );
    assert!(
        plan(&[], json!("x"), json!(null))
            .unwrap_err()
            .contains("« traits »")
    );
}

#[test]
fn an_agent_erases_its_own_shapes_or_the_ones_it_names() {
    let trait_de = |a: &str| json!({ "forme": "stylo", "points": "1,1", "auteur": a });
    let l = lire(&etat(
        json!({ "trait:1": trait_de("a1"), "trait:2": trait_de("moi"), "trait:3": trait_de("a1") }),
    ));
    let efface = |v: Value| plan(&l, json!(null), v);
    let p = efface(json!(true)).unwrap();
    assert_eq!((p.efface, p.total), (vec!["1".to_string(), "3".into()], 1));
    let p = efface(json!(["2", "trait:2", "1"])).unwrap();
    assert_eq!((p.efface, p.total), (vec!["2".to_string(), "1".into()], 1));
    assert!(
        efface(json!(["zz"]))
            .unwrap_err()
            .starts_with("Forme introuvable : « zz »")
    );
    for faux in [json!("1"), json!([1])] {
        assert!(efface(faux).unwrap_err().contains("« effacer » invalide"));
    }
    for rien in [json!(null), json!(false), json!([])] {
        assert!(efface(rien).unwrap_err().starts_with("Rien à faire"));
    }
    let e = plan(&l[1..2], json!([]), json!(true)).unwrap_err();
    assert!(e.starts_with("Tu n'as rien dessiné"), "{e}");
}

#[test]
fn a_full_sheet_refuses_one_more() {
    let v: Map<String, Value> = (0..5000)
        .map(|i| {
            (
                format!("trait:{i}"),
                json!({ "forme": "stylo", "points": "1,1" }),
            )
        })
        .collect();
    let l = lire(&v);
    let un = json!([{ "forme": "ligne", "x": 0, "y": 0, "x2": 5, "y2": 5 }]);
    let e = plan(&l, un.clone(), json!(null)).unwrap_err();
    assert!(
        e.starts_with("La feuille porterait 5001 formes ; 5000 au plus."),
        "{e}"
    );
    assert_eq!(plan(&l, un, json!(["7"])).unwrap().total, 5000);
}
