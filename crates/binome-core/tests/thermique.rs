//! Le calcul du modèle « Thermique », tel que la carte le fait, contre des cas
//! dont le résultat se calcule à la main.

#[path = "../livres/thermique/carte.rs"]
mod carte;

use binome::Json;

/// Appelle une fonction du module, comme la page.
fn appeler(nom: &str, argument: &str) -> (u32, Vec<u8>) {
    let texte = format!("{nom}{argument}");
    let place = carte::binome_place(texte.len());
    // SAFETY: la place fait la longueur du texte ; la réponse se lit à son adresse.
    unsafe {
        std::ptr::copy_nonoverlapping(texte.as_ptr(), place, texte.len());
        let sorte = carte::binome_appeler(nom.len());
        let o = std::slice::from_raw_parts(carte::binome_adresse(), carte::binome_longueur());
        (sorte, o.to_vec())
    }
}

fn json(nom: &str, argument: &str) -> Json {
    let (sorte, o) = appeler(nom, argument);
    assert_eq!(sorte, 0, "{nom}");
    Json::lire(&String::from_utf8(o).unwrap()).unwrap()
}

/// Une plaque d'aluminium de 100 × 50 × 2 mm : 27 g, 24,3 J/K, 0,01 m² d'air.
fn plaque(echange: f64, sources: &str, neuve: bool) -> Json {
    json(
        "preparer",
        &format!(
            r#"{{"largeur":100,"hauteur":50,"epaisseur":2,"conductivite":200,"densite":2700,
            "capacite":900,"ambiante":20,"echange":{echange},"sources":{sources},"neuve":{neuve}}}"#
        ),
    )
}

fn avancer(secondes: f64) -> Vec<f32> {
    let (sorte, o) = appeler("avancer", &format!(r#"{{"secondes":{secondes}}}"#));
    assert_eq!(sorte, 2);
    o.chunks(4)
        .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
        .collect()
}

fn mesure(cle: &str) -> f64 {
    json("mesurer", "null")[cle].nombre().unwrap()
}

const SOURCE: &str = r#"[{"x":25,"y":25,"cote":10,"puissance":10}]"#;

#[test]
fn heat_is_neither_lost_nor_made() {
    let g = plaque(0.0, SOURCE, true);
    assert_eq!(
        (g["colonnes"].nombre(), g["lignes"].nombre()),
        (Some(96.0), Some(48.0))
    );
    let t = avancer(10.0);
    assert_eq!(t.len(), 96 * 48);
    // 10 W pendant 10 s dans 24,3 J/K : la moyenne monte de 4,1 °C.
    let attendu = 20.0 + 10.0 * mesure("temps") / 24.3;
    assert!((mesure("temps") - 10.0).abs() < 0.01);
    assert!((mesure("moyenne") - attendu).abs() < 1e-6, "{attendu}");
    // Le plus chaud est sous la source, à une maille près.
    assert!((mesure("x") - 25.0).abs() < 1.1 && (mesure("y") - 25.0).abs() < 1.1);
    assert!(mesure("max") > mesure("moyenne"));
    assert!(!json("mesurer", "null")["stable"].vrai());
}

#[test]
fn air_takes_the_heat_until_nothing_moves() {
    // Un échange fort, pour finir vite : 10 W dans 0,01 m² à 1000 W/m²K, 1 °C.
    plaque(1000.0, SOURCE, true);
    for _ in 0..20 {
        avancer(5.0);
    }
    let m = mesure("moyenne");
    assert!((m - 21.0).abs() < 1e-3, "{m}");
    assert!(json("mesurer", "null")["stable"].vrai());
}

#[test]
fn moving_a_source_keeps_the_heat_a_new_plate_does_not() {
    plaque(0.0, SOURCE, true);
    avancer(5.0);
    let avant = mesure("moyenne");
    plaque(0.0, "[]", false);
    assert_eq!(mesure("moyenne"), avant);
    avancer(5.0);
    assert!((mesure("moyenne") - avant).abs() < 1e-6);
    plaque(0.0, "[]", true);
    // La somme de milliers de mailles arrondit un peu.
    assert!((mesure("moyenne") - 20.0).abs() < 1e-9);
    assert_eq!(mesure("temps"), 0.0);
}

#[test]
fn a_source_off_the_plate_or_smaller_than_a_cell_still_heats_one() {
    for s in [
        r#"[{"x":-50,"y":900,"cote":1,"puissance":1}]"#,
        r#"[{"x":50,"y":25,"cote":0,"puissance":1}]"#,
        r#"[{"puissance":1}]"#,
    ] {
        plaque(0.0, s, true);
        avancer(2.0);
        let attendu = 20.0 + mesure("temps") / 24.3;
        assert!((mesure("moyenne") - attendu).abs() < 1e-6, "{s}");
    }
}
