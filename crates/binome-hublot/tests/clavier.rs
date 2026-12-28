//! Le clavier virtuel : disposition américaine, plus des places pour les
//! caractères qu'elle n'a pas.

use binome_hublot::clavier::{Clavier, Envoi, PLACES};
use binome_hublot::touches::Touche;

const MAJ: u32 = 1;
const VERR_MAJ: u32 = 2;
const CTRL: u32 = 4;
const ALT: u32 = 8;
const VERR_NUM: u32 = 16;
const SUPER: u32 = 64;
const ALTGR: u32 = 128;

fn t(code: u16, bas: bool) -> Envoi {
    Envoi::Touche { code, bas }
}

fn m(tenus: u32) -> Envoi {
    mv(tenus, VERR_NUM)
}

fn mv(tenus: u32, verrouilles: u32) -> Envoi {
    Envoi::Modificateurs { tenus, verrouilles }
}

/// Un clavier dont le premier envoi (l'état de départ) est déjà parti.
fn clavier() -> Clavier {
    let mut c = Clavier::new();
    assert_eq!(c.demarrer()[1..], [m(0)]);
    c
}

#[test]
fn part_de_la_disposition_americaine_et_du_pave_numerique_actif() {
    let mut c = Clavier::new();
    let depart = c.demarrer();
    let [
        Envoi::Carte(carte),
        Envoi::Modificateurs {
            tenus: 0,
            verrouilles,
        },
    ] = &depart[..]
    else {
        panic!("{depart:?}");
    };
    assert_eq!(*verrouilles, VERR_NUM);
    assert!(carte.contains("pc+us+inet(evdev)"), "{carte}");
    assert!(!carte.contains("key <H"), "aucune place prise : {carte}");
}

#[test]
fn enfonce_et_relache_une_touche() {
    let mut c = clavier();
    assert_eq!(c.touche(Touche::Evdev(30), true), [t(30, true)]);
    assert_eq!(c.touche(Touche::Evdev(30), true), [], "déjà enfoncée");
    assert_eq!(c.touche(Touche::Evdev(30), false), [t(30, false)]);
    assert_eq!(c.touche(Touche::Evdev(30), false), [], "déjà relâchée");
}

#[test]
fn les_modificateurs_suivent_leurs_touches() {
    for (code, masque) in [
        (42, MAJ),
        (54, MAJ),
        (29, CTRL),
        (97, CTRL),
        (56, ALT),
        (100, ALTGR),
        (125, SUPER),
        (126, SUPER),
    ] {
        let mut c = clavier();
        assert_eq!(
            c.touche(Touche::Evdev(code), true),
            [t(code, true), m(masque)]
        );
        assert_eq!(c.touche(Touche::Evdev(code), false), [t(code, false), m(0)]);
    }
}

#[test]
fn deux_touches_du_meme_modificateur_le_tiennent_jusqu_a_la_derniere() {
    let mut c = clavier();
    c.touche(Touche::Evdev(42), true);
    assert_eq!(c.touche(Touche::Evdev(54), true), [t(54, true)]);
    assert_eq!(
        c.touche(Touche::Evdev(29), true),
        [t(29, true), m(MAJ | CTRL)]
    );
    assert_eq!(c.touche(Touche::Evdev(42), false), [t(42, false)]);
    assert_eq!(c.touche(Touche::Evdev(54), false), [t(54, false), m(CTRL)]);
}

#[test]
fn les_verrous_basculent_a_l_appui() {
    let mut c = clavier();
    assert_eq!(
        c.touche(Touche::Evdev(58), true),
        [t(58, true), mv(0, VERR_NUM | VERR_MAJ)]
    );
    assert_eq!(c.touche(Touche::Evdev(58), false), [t(58, false)]);
    assert_eq!(c.touche(Touche::Evdev(58), true), [t(58, true), m(0)]);
    assert_eq!(c.touche(Touche::Evdev(69), true), [t(69, true), mv(0, 0)]);
}

#[test]
fn un_caractere_d_une_combinaison_prend_sa_touche_americaine() {
    let mut c = clavier();
    c.touche(Touche::Evdev(29), true);
    assert_eq!(c.touche(Touche::Keysym('s'.into()), true), [t(31, true)]);
    assert_eq!(c.touche(Touche::Keysym('s'.into()), false), [t(31, false)]);
    // « ctrl++ » : la majuscule le temps de l'appui.
    assert_eq!(
        c.touche(Touche::Keysym('+'.into()), true),
        [m(CTRL | MAJ), t(13, true), m(CTRL)]
    );
    assert_eq!(c.touche(Touche::Keysym('+'.into()), false), [t(13, false)]);
}

#[test]
fn majuscule_tenue_reste_tenue_dans_une_combinaison() {
    let mut c = clavier();
    c.touche(Touche::Evdev(42), true);
    assert_eq!(c.touche(Touche::Keysym('s'.into()), true), [t(31, true)]);
    assert_eq!(c.touche(Touche::Keysym('A'.into()), true), [t(30, true)]);
}

#[test]
fn tape_un_texte_americain() {
    let mut c = clavier();
    assert_eq!(
        c.texte("aB \n\t"),
        [
            t(30, true),
            t(30, false),
            m(MAJ),
            t(48, true),
            t(48, false),
            m(0),
            t(57, true),
            t(57, false),
            t(28, true),
            t(28, false),
            t(15, true),
            t(15, false),
        ]
    );
}

#[test]
fn chaque_caractere_ascii_a_sa_touche() {
    // Rangées d'un clavier américain : sans et avec majuscule.
    let rangees = [
        (2, "1234567890-=", "!@#$%^&*()_+"),
        (16, "qwertyuiop[]", "QWERTYUIOP{}"),
        (30, "asdfghjkl;'`", "ASDFGHJKL:\"~"),
        (43, "\\zxcvbnm,./", "|ZXCVBNM<>?"),
    ];
    let mut vus = 0;
    for (debut, sans, avec) in rangees {
        for (rang, (bas, haut)) in sans.chars().zip(avec.chars()).enumerate() {
            let code = debut + rang as u16;
            let mut c = clavier();
            assert_eq!(
                c.texte(&bas.to_string()),
                [t(code, true), t(code, false)],
                "{bas}"
            );
            let mut c = clavier();
            assert_eq!(
                c.texte(&haut.to_string()),
                [m(MAJ), t(code, true), t(code, false), m(0)],
                "{haut}"
            );
            vus += 2;
        }
    }
    assert_eq!(vus, 94);
}

#[test]
fn les_modificateurs_tenus_ne_changent_pas_un_texte() {
    let mut c = clavier();
    c.touche(Touche::Evdev(58), true);
    c.touche(Touche::Evdev(29), true);
    c.touche(Touche::Evdev(100), true);
    // Le verrouillage des majuscules et AltGr s'effacent, puis reviennent.
    assert_eq!(
        c.texte("a"),
        [
            m(0),
            t(30, true),
            t(30, false),
            mv(CTRL | ALTGR, VERR_NUM | VERR_MAJ)
        ]
    );
}

#[test]
fn une_touche_deja_tenue_se_retape_dans_un_texte() {
    let mut c = clavier();
    c.touche(Touche::Evdev(30), true);
    assert_eq!(c.texte("a"), [t(30, false), t(30, true), t(30, false)]);
    assert_eq!(
        c.touche(Touche::Evdev(30), false),
        [],
        "le texte l'a relâchée"
    );
}

fn carte_de(envois: &[Envoi]) -> Vec<&str> {
    envois
        .iter()
        .filter_map(|e| match e {
            Envoi::Carte(c) => Some(c.as_str()),
            _ => None,
        })
        .collect()
}

fn codes(envois: &[Envoi]) -> Vec<u16> {
    envois
        .iter()
        .filter_map(|e| match e {
            Envoi::Touche { code, bas: true } => Some(*code),
            _ => None,
        })
        .collect()
}

#[test]
fn un_caractere_absent_prend_une_place_et_la_garde() {
    let mut c = clavier();
    let envois = c.texte("é€é");
    let cartes = carte_de(&envois);
    assert_eq!(cartes.len(), 1, "une seule carte pour tout le texte");
    // Le code X11 d'une touche est son code evdev plus huit.
    assert!(cartes[0].contains("<H200> = 208;"), "{}", cartes[0]);
    assert!(
        cartes[0].contains("key <H200> { type = \"ONE_LEVEL\", symbols[Group1] = [ 0xe9 ] };"),
        "{}",
        cartes[0]
    );
    assert!(cartes[0].contains("[ 0x10020ac ]"), "{}", cartes[0]);
    assert_eq!(codes(&envois), [200, 201, 200]);
    assert_eq!(envois[1], m(0), "l'état se redit après une carte");
    // Rien à refaire la fois suivante.
    assert_eq!(c.texte("€"), [t(201, true), t(201, false)]);
}

#[test]
fn les_places_evitent_les_touches_du_navigateur() {
    let distincts: String = (0..PLACES as u32)
        .map(|n| char::from_u32(0x4e00 + n).unwrap())
        .collect();
    let mut c = clavier();
    let envois = c.texte(&distincts);
    assert_eq!(carte_de(&envois).len(), 1);
    let codes = codes(&envois);
    assert_eq!(codes.len(), PLACES);
    let mut uniques = codes.clone();
    uniques.sort_unstable();
    uniques.dedup();
    assert_eq!(uniques.len(), PLACES);
    // 217 et 226 sont BrowserSearch et MediaSelect ; X11 s'arrête à 255.
    assert!(
        codes
            .iter()
            .all(|c| (200..=247).contains(c) && ![217, 226].contains(c))
    );
}

#[test]
fn plus_de_caracteres_que_de_places_recommence_par_la_plus_ancienne() {
    let tous: Vec<char> = (0..=PLACES as u32)
        .map(|n| char::from_u32(0x4e00 + n).unwrap())
        .collect();
    let mut c = clavier();
    let envois = c.texte(&tous.iter().collect::<String>());
    assert_eq!(carte_de(&envois).len(), 2);
    assert_eq!(codes(&envois).last(), Some(&200));
    // Le deuxième est toujours à sa place.
    assert_eq!(codes(&c.texte(&tous[1].to_string())), [201]);
}

#[test]
fn une_place_tenue_ne_change_pas_de_caractere() {
    let mut c = clavier();
    let envois = c.touche(Touche::Keysym(0xe9), true);
    assert_eq!(codes(&envois), [200]);
    assert_eq!(carte_de(&envois).len(), 1);
    let tous: String = (0..PLACES as u32)
        .map(|n| char::from_u32(0x4e00 + n).unwrap())
        .collect();
    let envois = c.texte(&tous);
    assert!(!codes(&envois).contains(&200));
    assert_eq!(codes(&envois).len(), PLACES);
    assert_eq!(c.touche(Touche::Keysym(0xe9), false), [t(200, false)]);
}

#[test]
fn toutes_les_places_tenues_un_caractere_de_plus_est_perdu() {
    let mut c = clavier();
    for n in 0..PLACES as u32 {
        assert_eq!(
            codes(&c.touche(Touche::Keysym(0x0100_4e00 + n), true)).len(),
            1
        );
    }
    assert_eq!(c.texte("éa"), [t(30, true), t(30, false)]);
    assert_eq!(c.touche(Touche::Keysym(0xe9), true), []);
}

#[test]
fn un_caractere_de_controle_est_passe() {
    assert_eq!(clavier().texte("\u{7}a"), [t(30, true), t(30, false)]);
}

#[test]
fn relache_tout_dans_l_ordre_inverse_et_garde_les_verrous() {
    let mut c = clavier();
    c.touche(Touche::Evdev(58), true);
    c.touche(Touche::Evdev(58), false);
    c.touche(Touche::Evdev(29), true);
    c.touche(Touche::Evdev(31), true);
    assert_eq!(
        c.relacher_tout(),
        [t(31, false), t(29, false), mv(0, VERR_NUM | VERR_MAJ)]
    );
    assert_eq!(c.relacher_tout(), []);
}
