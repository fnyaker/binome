//! Les messages : le fichier `vecteurs.json`, partagé avec la page, et le reste.

use binome_hublot::messages::{
    Bouton, Codec, Refus, VersBureau, VersPage, Zone, borner_taille, reduite,
};
use binome_hublot::qualite::Qualite;
use serde_json::{Value, json};

fn vecteurs() -> Value {
    serde_json::from_str(include_str!("../vecteurs.json")).unwrap()
}

fn octets(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

fn n<T: TryFrom<u64>>(m: &Value, champ: &str) -> T {
    T::try_from(m[champ].as_u64().unwrap()).ok().unwrap()
}

/// Le message que décrit une ligne de `vers_page`.
fn vers_page(m: &Value) -> VersPage {
    let codec = || match m["codec"].as_str().unwrap() {
        "h264" => Codec::H264,
        _ => Codec::Jpeg,
    };
    let hex = |champ: &str| octets(m[champ].as_str().unwrap());
    match m["sorte"].as_str().unwrap() {
        "image" => VersPage::Image {
            codec: codec(),
            cle: m["cle"].as_bool().unwrap(),
            numero: n(m, "numero"),
            largeur: n(m, "largeur"),
            hauteur: n(m, "hauteur"),
            haut: n(m, "haut"),
            bande: n(m, "bande"),
            octets: hex("octets"),
        },
        "pointeur" => VersPage::Pointeur {
            x: n(m, "x"),
            y: n(m, "y"),
            png: hex("png"),
        },
        "etat" => VersPage::Etat {
            largeur: n(m, "largeur"),
            hauteur: n(m, "hauteur"),
            codec: codec(),
            images: n(m, "images"),
            debit: n(m, "debit"),
        },
        "capture" => VersPage::Capture {
            id: n(m, "id"),
            png: hex("png"),
        },
        _ => VersPage::Reponse {
            id: n(m, "id"),
            erreur: m["erreur"].as_str().map(str::to_owned),
        },
    }
}

#[test]
fn les_vecteurs_vers_la_page_dans_les_deux_sens() {
    let v = vecteurs();
    for ligne in v["vers_page"].as_array().unwrap() {
        let message = vers_page(&ligne["message"]);
        let attendus = octets(ligne["hex"].as_str().unwrap());
        assert_eq!(message.en_octets(), attendus, "{}", ligne["nom"]);
        assert_eq!(VersPage::lire(&attendus), Ok(message), "{}", ligne["nom"]);
    }
}

#[test]
fn les_vecteurs_refuses() {
    for ligne in vecteurs()["refuses"].as_array().unwrap() {
        let lu = VersPage::lire(&octets(ligne["hex"].as_str().unwrap()));
        assert!(!lu.unwrap_err().is_empty(), "{}", ligne["nom"]);
    }
}

#[test]
fn une_image_ou_un_pointeur_coupes_partout_sont_refuses() {
    let image = octets("0101010000000707800438000004380000000167");
    for fin in 0..15 {
        assert!(VersPage::lire(&image[..fin]).is_err(), "{fin}");
    }
    assert!(VersPage::lire(&image[..15]).is_ok());
    for fin in 0..5 {
        assert!(
            VersPage::lire(&octets("0200040005")[..fin]).is_err(),
            "{fin}"
        );
    }
    assert!(VersPage::lire(b"\x05{}").is_err());
}

#[test]
fn seul_le_bit_0_des_drapeaux_dit_l_image_cle() {
    let cle = |drapeaux: u8| {
        let mut o = octets("010100000000070001000100000001");
        o[2] = drapeaux;
        match VersPage::lire(&o) {
            Ok(VersPage::Image { cle, .. }) => cle,
            autre => panic!("{autre:?}"),
        }
    };
    assert!(!cle(0) && cle(1) && !cle(2) && cle(3));
}

/// Le JSON d'un message vers le bureau, tel que la page l'écrit.
fn bureau(json: &Value) -> Vec<u8> {
    let mut o = vec![16];
    o.extend(serde_json::to_vec(json).unwrap());
    o
}

#[test]
fn les_vecteurs_vers_le_bureau() {
    let attendus = vec![
        VersBureau::Regarder {
            codecs: vec![Codec::H264, Codec::Jpeg],
            qualite: Qualite::Auto,
        },
        VersBureau::Regarder {
            codecs: vec![Codec::Jpeg],
            qualite: Qualite::Manuelle {
                images: 30,
                debit: 4000,
                nettete: 25,
            },
        },
        VersBureau::Arreter,
        VersBureau::Cle,
        VersBureau::Recu {
            numero: 7,
            octets: 51234,
            ms: 250,
        },
        VersBureau::Taille {
            largeur: 1281,
            hauteur: 800,
        },
        VersBureau::Souris { x: 10.0, y: 20.0 },
        VersBureau::Bouton {
            bouton: Bouton::Gauche,
            bas: true,
        },
        VersBureau::Molette { dx: 0.0, dy: 1.5 },
        VersBureau::Touche {
            code: "KeyA".into(),
            bas: false,
        },
        VersBureau::Texte {
            texte: "é€".into()
        },
        VersBureau::Gestes {
            id: 3,
            gestes: json!([
                { "action": "left_click", "coordinate": [10, 20] },
                { "action": "type", "text": "salut" }
            ]),
        },
        VersBureau::Capture {
            id: 12,
            zone: Some(Zone {
                x: 0,
                y: 0,
                largeur: 100,
                hauteur: 50,
            }),
            cote: None,
        },
        VersBureau::Capture {
            id: 13,
            zone: None,
            cote: None,
        },
        VersBureau::Capture {
            id: 14,
            zone: None,
            cote: Some(1366),
        },
        VersBureau::Lancer {
            id: 15,
            commande: "foot -e htop".into(),
        },
        VersBureau::Relacher,
    ];
    let v = vecteurs();
    let lignes = v["vers_bureau"].as_array().unwrap();
    assert_eq!(lignes.len(), attendus.len());
    for (ligne, attendu) in lignes.iter().zip(attendus) {
        assert_eq!(VersBureau::lire(&bureau(ligne)).as_ref(), Ok(&attendu));
        // Ce que le Rust écrit porte les mêmes champs, et se relit.
        let ecrit = attendu.en_octets();
        assert_eq!(ecrit[0], 16);
        let json: Value = serde_json::from_slice(&ecrit[1..]).unwrap();
        assert_eq!(champs(&json), champs(ligne));
        assert_eq!(VersBureau::lire(&ecrit), Ok(attendu));
    }
}

fn champs(v: &Value) -> Vec<String> {
    let mut c: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
    c.sort();
    c
}

#[test]
fn un_codec_inconnu_est_ignore() {
    let lu = VersBureau::lire(&bureau(
        &json!({ "t": "regarder", "codecs": ["av1", "jpeg", 3], "qualite": { "mode": "auto" } }),
    ));
    assert_eq!(
        lu,
        Ok(VersBureau::Regarder {
            codecs: vec![Codec::Jpeg],
            qualite: Qualite::Auto
        })
    );
}

#[test]
fn un_refus_porte_l_id_s_il_y_en_a_un() {
    let refus = |o: &[u8]| -> Refus { VersBureau::lire(o).unwrap_err() };
    let id = |json: Value| {
        let r = refus(&bureau(&json));
        assert!(!r.raison.is_empty());
        r.id
    };
    assert_eq!(id(json!({ "t": "inconnu", "id": 9 })), Some(9));
    assert_eq!(id(json!({ "t": "gestes", "id": 4 })), Some(4));
    assert_eq!(id(json!({ "t": "inconnu" })), None);
    // Un id qui ne tient pas dans un u32 n'en est pas un.
    assert_eq!(id(json!({ "t": "capture", "id": 4294967296u64 })), None);
    assert_eq!(id(json!([1])), None);
    assert_eq!(refus(b"").id, None);
    assert_eq!(refus(b"\x10{").id, None);
    // Une autre sorte n'est pas lue, même avec un bon JSON derrière.
    assert_eq!(refus(b"\x01{\"t\":\"cle\"}").id, None);
}

#[test]
fn la_taille_est_bornee_et_paire() {
    assert_eq!(borner_taille(1281, 801), (1280, 800));
    assert_eq!(borner_taille(0, 0), (320, 240));
    assert_eq!(borner_taille(u32::MAX, u32::MAX), (3840, 2160));
}

#[test]
fn a_reduced_image_keeps_its_shape() {
    assert_eq!(reduite(1920, 1200, Some(1366)), (1366, 854));
    assert_eq!(reduite(1080, 2160, Some(1000)), (500, 1000));
    assert_eq!(reduite(3840, 3, Some(100)), (100, 1));
    for cote in [None, Some(1280), Some(1281)] {
        assert_eq!(reduite(1280, 800, cote), (1280, 800));
    }
    assert_eq!(reduite(1280, 800, Some(0)), (1, 1));
}
