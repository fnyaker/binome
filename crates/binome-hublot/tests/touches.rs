//! Les touches du navigateur et celles que nomme un modèle.

use Touche::{Evdev, Keysym};
use binome_hublot::touches::{Touche, code_evdev, combinaison, keysym_du_caractere};

#[test]
fn les_codes_du_navigateur() {
    for (code, evdev) in [
        ("Escape", 1),
        ("Digit1", 2),
        ("Digit0", 11),
        ("KeyQ", 16),
        ("KeyA", 30),
        ("KeyM", 50),
        ("Enter", 28),
        ("ControlLeft", 29),
        ("ControlRight", 97),
        ("ShiftRight", 54),
        ("AltRight", 100),
        ("MetaLeft", 125),
        ("Space", 57),
        ("Backquote", 41),
        ("IntlBackslash", 86),
        ("Numpad0", 82),
        ("Numpad5", 76),
        ("NumpadEnter", 96),
        ("NumpadDivide", 98),
        ("F1", 59),
        ("F10", 68),
        ("F11", 87),
        ("F12", 88),
        ("F13", 183),
        ("F24", 194),
        ("ArrowUp", 103),
        ("Delete", 111),
        ("ContextMenu", 127),
        ("AudioVolumeUp", 115),
        ("MediaPlayPause", 164),
    ] {
        assert_eq!(code_evdev(code), Some(evdev), "{code}");
    }
    // Un code du navigateur est exact.
    assert_eq!(code_evdev("keya"), None);
    assert_eq!(code_evdev(""), None);
    assert_eq!(code_evdev("Unidentified"), None);
}

#[test]
fn le_clavier_usuel_y_est_sans_doublon() {
    let mut codes: Vec<String> = ('A'..='Z').map(|c| format!("Key{c}")).collect();
    codes.extend((0..10).flat_map(|n| [format!("Digit{n}"), format!("Numpad{n}")]));
    codes.extend((1..=24).map(|n| format!("F{n}")));
    let mut evdev: Vec<_> = codes
        .iter()
        .map(|c| code_evdev(c).unwrap_or_else(|| panic!("{c}")))
        .collect();
    evdev.sort();
    evdev.dedup();
    assert_eq!(evdev.len(), codes.len());
}

#[test]
fn les_combinaisons() {
    for (texte, touches) in [
        ("Return", vec![Evdev(28)]),
        ("ctrl+shift+Return", vec![Evdev(29), Evdev(42), Evdev(28)]),
        ("alt+F4", vec![Evdev(56), Evdev(62)]),
        ("CTRL+Page_Down", vec![Evdev(29), Evdev(109)]),
        ("ctrl + s", vec![Evdev(29), Keysym(0x73)]),
        ("S", vec![Keysym(0x53)]),
        ("ctrl+plus", vec![Evdev(29), Keysym(0x2b)]),
        ("+", vec![Keysym(0x2b)]),
        ("ctrl++", vec![Evdev(29), Keysym(0x2b)]),
        ("-", vec![Keysym(0x2d)]),
        ("é", vec![Keysym(0xe9)]),
        ("€", vec![Keysym(0x0100_20ac)]),
        (" ", vec![Keysym(0x20)]),
        ("space", vec![Evdev(57)]),
        ("super", vec![Evdev(125)]),
        ("cmd+c", vec![Evdev(125), Keysym(0x63)]),
        ("ISO_Level3_Shift+e", vec![Evdev(100), Keysym(0x65)]),
        ("KP_Enter", vec![Evdev(96)]),
        ("XF86AudioRaiseVolume", vec![Evdev(115)]),
        ("KeyA", vec![Evdev(30)]),
        ("arrowleft", vec![Evdev(105)]),
        ("shift+f13", vec![Evdev(42), Evdev(183)]),
    ] {
        assert_eq!(combinaison(texte), Ok(touches), "{texte}");
    }
}

#[test]
fn les_combinaisons_refusees_disent_pourquoi() {
    let refus = |t: &str| combinaison(t).unwrap_err();
    assert_eq!(
        refus("ctrl+foo"),
        "Touche inconnue : « foo ». Exemples : « Return », « ctrl+s », « alt+F4 », « Page_Down », « a »."
    );
    for vide in ["", "  ", "ctrl+", "+a", "a++b", "ctrl+++"] {
        assert!(refus(vide).contains("Touche vide"), "{vide}");
    }
    assert!(refus("\u{7}").contains("Touche inconnue"));
    // Un nom interminable ne revient pas en entier.
    assert_eq!(
        refus(&"é".repeat(5_000)).split('»').next().unwrap(),
        format!("Touche inconnue : « {}… ", "é".repeat(40))
    );
    assert!(refus(&"x".repeat(41)).contains('…'));
    assert!(!refus(&"x".repeat(40)).contains('…'));
}

#[test]
fn dix_touches_a_la_fois_au_plus() {
    assert_eq!(combinaison("a+b+c+d+e+f+g+h+i+j").unwrap().len(), 10);
    assert!(
        combinaison("a+b+c+d+e+f+g+h+i+j+k")
            .unwrap_err()
            .contains("10")
    );
}

#[test]
fn les_keysyms_des_caracteres() {
    for (c, keysym) in [
        (' ', Some(0x20)),
        ('~', Some(0x7e)),
        ('\u{7f}', None),
        ('\u{9f}', None),
        ('\u{a0}', Some(0xa0)),
        ('ÿ', Some(0xff)),
        ('Ā', Some(0x0100_0100)),
        ('€', Some(0x0100_20ac)),
        ('😀', Some(0x0101_f600)),
        ('\n', Some(0xff0d)),
        ('\t', Some(0xff09)),
        ('\r', None),
        ('\0', None),
        ('\u{1f}', None),
    ] {
        assert_eq!(keysym_du_caractere(c), keysym, "{c:?}");
    }
}
