//! La § 4 du contrat : une suite vérifiée en entier, puis dépliée.

use binome_hublot::gestes::{Pas, preparer, relacher};
use binome_hublot::messages::Bouton::{self, Droit, Gauche, Milieu};
use binome_hublot::touches::Touche::{self, Evdev, Keysym};
use serde_json::{Value, json};

fn faire(gestes: Value) -> Vec<Pas> {
    preparer(&gestes, 1280, 800).unwrap()
}

fn refus(gestes: Value) -> String {
    preparer(&gestes, 1280, 800).unwrap_err()
}

fn souris(x: u16, y: u16) -> Pas {
    Pas::Souris { x, y }
}

fn bouton(bouton: Bouton, bas: bool) -> Pas {
    Pas::Bouton { bouton, bas }
}

fn touche(touche: Touche, bas: bool) -> Pas {
    Pas::Touche { touche, bas }
}

/// Les pas sans les pauses.
fn sans_pauses(pas: &[Pas]) -> Vec<Pas> {
    pas.iter()
        .filter(|p| !matches!(p, Pas::Attendre(_)))
        .cloned()
        .collect()
}

fn duree(pas: &[Pas]) -> u64 {
    pas.iter()
        .map(|p| if let Pas::Attendre(ms) = p { *ms } else { 0 })
        .sum()
}

#[test]
fn bouger_et_cliquer() {
    assert_eq!(
        faire(json!([{ "action": "mouse_move", "coordinate": [1279, 799] }])),
        [souris(1279, 799)]
    );
    // Un clic : laisser l'application voir la souris arriver, puis le bouton.
    assert_eq!(
        faire(json!([{ "action": "left_click", "coordinate": [10, 20] }])),
        [
            souris(10, 20),
            Pas::Attendre(20),
            bouton(Gauche, true),
            Pas::Attendre(20),
            bouton(Gauche, false),
        ]
    );
    // Sans coordonnées : là où est la souris.
    for (action, b) in [("right_click", Droit), ("middle_click", Milieu)] {
        assert_eq!(
            faire(json!([{ "action": action, "coordinate": null }])),
            [bouton(b, true), Pas::Attendre(20), bouton(b, false)]
        );
    }
}

#[test]
fn double_et_triple_clic() {
    for (action, fois) in [("double_click", 2), ("triple_click", 3)] {
        let pas = faire(json!([{ "action": action }]));
        let clic = [bouton(Gauche, true), bouton(Gauche, false)];
        assert_eq!(sans_pauses(&pas), vec![clic; fois].concat());
        // Entre deux clics, une pause, assez courte pour un double clic.
        assert_eq!(
            pas[..5],
            [
                bouton(Gauche, true),
                Pas::Attendre(20),
                bouton(Gauche, false),
                Pas::Attendre(60),
                bouton(Gauche, true),
            ]
        );
        assert_eq!(pas.last(), Some(&bouton(Gauche, false)));
    }
}

#[test]
fn des_touches_tenues_pendant_le_clic() {
    assert_eq!(
        sans_pauses(&faire(
            json!([{ "action": "left_click", "coordinate": [0, 0], "text": "ctrl+shift" }])
        )),
        [
            souris(0, 0),
            touche(Evdev(29), true),
            touche(Evdev(42), true),
            bouton(Gauche, true),
            bouton(Gauche, false),
            touche(Evdev(42), false),
            touche(Evdev(29), false),
        ]
    );
}

#[test]
fn appuyer_et_relacher_le_bouton() {
    assert_eq!(
        faire(json!([{ "action": "left_mouse_down", "coordinate": [1, 2] }])),
        [souris(1, 2), Pas::Attendre(20), bouton(Gauche, true)]
    );
    assert_eq!(
        faire(json!([{ "action": "left_mouse_up" }])),
        [bouton(Gauche, false)]
    );
}

#[test]
fn glisser_passe_par_des_positions_intermediaires() {
    let pas = faire(json!([
        { "action": "left_click_drag", "start_coordinate": [100, 300], "coordinate": [200, 0] }
    ]));
    let mut attendus = vec![souris(100, 300), bouton(Gauche, true)];
    attendus.extend((1..=10).map(|i| souris(100 + 10 * i, 300 - 30 * i)));
    attendus.push(bouton(Gauche, false));
    assert_eq!(sans_pauses(&pas), attendus);
    // Chaque position a le temps d'être vue : une pause entre deux pas.
    assert_eq!(pas.len(), 2 * attendus.len() - 1);
    assert_eq!(duree(&pas), 20 + 50 + 9 * 10 + 50);
}

#[test]
fn defiler_cran_par_cran() {
    for (direction, dx, dy) in [
        ("up", 0.0, -1.0),
        ("down", 0.0, 1.0),
        ("left", -1.0, 0.0),
        ("right", 1.0, 0.0),
    ] {
        assert_eq!(
            faire(json!([{
                "action": "scroll", "coordinate": [5, 6],
                "scroll_direction": direction, "scroll_amount": 2
            }])),
            [
                souris(5, 6),
                Pas::Attendre(20),
                Pas::Molette { dx, dy },
                Pas::Attendre(10),
                Pas::Molette { dx, dy },
            ]
        );
    }
    let crans = |n: Value| {
        preparer(
            &json!([{ "action": "scroll", "scroll_direction": "up", "scroll_amount": n }]),
            1280,
            800,
        )
        .map(|p| sans_pauses(&p).len())
    };
    assert_eq!(crans(json!(1)), Ok(1));
    assert_eq!(crans(json!(100)), Ok(100));
    for faux in [json!(0), json!(101), json!(1.5), json!(-1), json!("3")] {
        assert!(
            crans(faux.clone()).unwrap_err().contains("de 1 à 100"),
            "{faux}"
        );
    }
}

#[test]
fn les_touches() {
    assert_eq!(
        faire(json!([{ "action": "key", "text": "ctrl+s" }])),
        [
            touche(Evdev(29), true),
            touche(Keysym(0x73), true),
            Pas::Attendre(20),
            touche(Keysym(0x73), false),
            touche(Evdev(29), false),
        ]
    );
    assert_eq!(
        faire(json!([{ "action": "hold_key", "text": "a", "duration": 1.25 }])),
        [
            touche(Keysym(0x61), true),
            Pas::Attendre(1250),
            touche(Keysym(0x61), false),
        ]
    );
}

#[test]
fn taper() {
    assert_eq!(
        faire(json!([{ "action": "type", "text": "é\n\t€" }])),
        [Pas::Texte("é\n\t€".into())]
    );
    // Des caractères, pas des octets.
    let long = |n| json!([{ "action": "type", "text": "é".repeat(n) }]);
    assert_eq!(faire(long(10_000)).len(), 1);
    assert!(refus(long(10_001)).contains("10 000"));
    assert!(refus(json!([{ "action": "type", "text": "" }])).contains("vide"));
    assert!(refus(json!([{ "action": "type", "text": "a\u{1b}" }])).contains("U+001B"));
}

#[test]
fn attendre_dix_secondes_au_plus() {
    let attendre = |d: Value| json!([{ "action": "wait", "duration": d }]);
    assert_eq!(faire(attendre(json!(10))), [Pas::Attendre(10_000)]);
    assert_eq!(faire(attendre(json!(0))), [Pas::Attendre(0)]);
    for faux in [json!(10.1), json!(-1), json!("1")] {
        assert!(refus(attendre(faux)).contains("de 0 à 10"));
    }
}

#[test]
fn une_pause_entre_deux_gestes_sauf_autour_d_une_attente() {
    assert_eq!(
        faire(json!([
            { "action": "mouse_move", "coordinate": [1, 1] },
            { "action": "type", "text": "a" },
            { "action": "wait", "duration": 1 },
            { "action": "type", "text": "b" }
        ])),
        [
            souris(1, 1),
            Pas::Attendre(50),
            Pas::Texte("a".into()),
            Pas::Attendre(1_000),
            Pas::Texte("b".into()),
        ]
    );
}

#[test]
fn trente_secondes_en_tout() {
    let attendre = |d: f64| json!({ "action": "wait", "duration": d });
    let exactes = json!([attendre(10.0), attendre(10.0), attendre(10.0)]);
    assert_eq!(duree(&faire(exactes)), 30_000);
    let trop = json!([
        attendre(10.0),
        attendre(10.0),
        attendre(10.0),
        attendre(0.001)
    ]);
    assert!(refus(trop).contains("30 secondes"));
}

#[test]
fn cinquante_gestes_au_plus() {
    let n = |n: usize| Value::Array(vec![json!({ "action": "left_mouse_up" }); n]);
    assert_eq!(sans_pauses(&faire(n(50))).len(), 50);
    assert!(refus(n(51)).contains("50 gestes au plus"));
    assert!(refus(json!([])).contains("Aucun geste"));
    assert!(refus(json!({ "action": "key" })).contains("liste"));
}

#[test]
fn les_coordonnees_restent_dans_l_ecran() {
    let bouger = |c: Value| json!([{ "action": "mouse_move", "coordinate": c }]);
    assert_eq!(faire(bouger(json!([0, 0]))), [souris(0, 0)]);
    assert_eq!(faire(bouger(json!([10.4, 10.5]))), [souris(10, 11)]);
    for dehors in [json!([1280, 0]), json!([0, 800]), json!([-1, 0])] {
        let r = refus(bouger(dehors));
        assert!(r.contains("1280") && r.contains("800"), "{r}");
    }
    for faux in [json!([1]), json!([1, 2, 3]), json!("1,2"), json!([1, "2"])] {
        assert!(refus(bouger(faux)).contains("[x, y]"));
    }
}

#[test]
fn les_fautes_se_comprennent() {
    assert_eq!(
        refus(json!([
            { "action": "wait", "duration": 1 },
            { "action": "left_click", "coordonnee": [1, 2] }
        ])),
        "Geste 2 (left_click) : champ inconnu « coordonnee ». Champs possibles : coordinate, text."
    );
    let r = refus(json!([{ "action": "screenshot" }]));
    assert!(r.starts_with("Geste 1 : action inconnue « screenshot »."));
    assert!(
        r.contains("left_click_drag") && r.contains("hold_key"),
        "{r}"
    );
    for sans_action in [json!([3]), json!([{}]), json!([{ "action": 3 }])] {
        assert!(refus(sans_action).contains("« action »"));
    }
    // Un champ obligatoire absent, ou d'une autre sorte.
    for (geste, champ) in [
        (json!({ "action": "mouse_move" }), "coordinate"),
        (
            json!({ "action": "left_click_drag", "coordinate": [1, 1] }),
            "start_coordinate",
        ),
        (
            json!({ "action": "left_click_drag", "start_coordinate": [1, 1] }),
            "coordinate",
        ),
        (
            json!({ "action": "scroll", "scroll_amount": 1 }),
            "scroll_direction",
        ),
        (
            json!({ "action": "scroll", "scroll_amount": 1, "scroll_direction": "bas" }),
            "scroll_direction",
        ),
        (
            json!({ "action": "scroll", "scroll_direction": "up" }),
            "scroll_amount",
        ),
        (json!({ "action": "key" }), "text"),
        (json!({ "action": "key", "text": 3 }), "text"),
        (json!({ "action": "left_click", "text": 3 }), "text"),
        (json!({ "action": "type" }), "text"),
        (json!({ "action": "wait" }), "duration"),
        (json!({ "action": "hold_key", "text": "a" }), "duration"),
    ] {
        let r = refus(json!([geste]));
        assert!(r.contains(&format!("« {champ} »")), "{r}");
    }
    assert!(refus(json!([{ "action": "key", "text": "foo" }])).contains("Touche inconnue"));
}

#[test]
fn chaque_action_dit_ses_champs() {
    for (action, champs) in [
        ("mouse_move", "coordinate"),
        ("left_mouse_down", "coordinate"),
        ("left_mouse_up", "coordinate"),
        ("right_click", "coordinate, text"),
        ("left_click_drag", "start_coordinate, coordinate"),
        ("scroll", "coordinate, scroll_direction, scroll_amount"),
        ("key", "text"),
        ("hold_key", "text, duration"),
        ("type", "text"),
        ("wait", "duration"),
    ] {
        let r = refus(json!([{ "action": action, "zzz": 1 }]));
        assert!(
            r.ends_with(&format!("Champs possibles : {champs}.")),
            "{action} : {r}"
        );
    }
}

#[test]
fn relacher_ce_qui_est_encore_tenu() {
    let pas = faire(json!([{ "action": "left_click", "text": "ctrl+shift" }]));
    // Faite en entier : rien.
    assert_eq!(relacher(&pas), []);
    // Coupée juste après le bouton : dans l'ordre inverse.
    let coupee = pas.iter().position(|p| *p == bouton(Gauche, true)).unwrap();
    assert_eq!(
        relacher(&pas[..=coupee]),
        [
            bouton(Gauche, false),
            touche(Evdev(42), false),
            touche(Evdev(29), false),
        ]
    );
    // Appuyé deux fois : relâché une fois.
    let seul = faire(json!([{ "action": "left_mouse_down" }, { "action": "left_mouse_down" }]));
    assert_eq!(relacher(&seul), [bouton(Gauche, false)]);
    assert_eq!(relacher(&[]), []);
}
