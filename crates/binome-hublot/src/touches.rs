//! Les touches : celles du navigateur (`KeyboardEvent.code`), et celles que
//! nomme un modèle, à la manière de xdotool.

use crate::extrait;

/// Une touche à enfoncer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touche {
    /// Une position du clavier : le code evdev de Linux.
    Evdev(u16),
    /// Un caractère, où qu'il soit sur le clavier : son keysym X11.
    Keysym(u32),
}

/// Les touches d'une combinaison, au plus.
const TOUCHES_MAX: usize = 10;

/// `KeyboardEvent.code` et le code evdev (`linux/input-event-codes.h`).
#[rustfmt::skip]
const CODES: &[(&str, u16)] = &[
    ("Escape", 1),
    ("Digit1", 2), ("Digit2", 3), ("Digit3", 4), ("Digit4", 5), ("Digit5", 6),
    ("Digit6", 7), ("Digit7", 8), ("Digit8", 9), ("Digit9", 10), ("Digit0", 11),
    ("Minus", 12), ("Equal", 13), ("Backspace", 14), ("Tab", 15),
    ("KeyQ", 16), ("KeyW", 17), ("KeyE", 18), ("KeyR", 19), ("KeyT", 20),
    ("KeyY", 21), ("KeyU", 22), ("KeyI", 23), ("KeyO", 24), ("KeyP", 25),
    ("BracketLeft", 26), ("BracketRight", 27), ("Enter", 28), ("ControlLeft", 29),
    ("KeyA", 30), ("KeyS", 31), ("KeyD", 32), ("KeyF", 33), ("KeyG", 34),
    ("KeyH", 35), ("KeyJ", 36), ("KeyK", 37), ("KeyL", 38),
    ("Semicolon", 39), ("Quote", 40), ("Backquote", 41),
    ("ShiftLeft", 42), ("Backslash", 43),
    ("KeyZ", 44), ("KeyX", 45), ("KeyC", 46), ("KeyV", 47), ("KeyB", 48),
    ("KeyN", 49), ("KeyM", 50),
    ("Comma", 51), ("Period", 52), ("Slash", 53), ("ShiftRight", 54),
    ("NumpadMultiply", 55), ("AltLeft", 56), ("Space", 57), ("CapsLock", 58),
    ("F1", 59), ("F2", 60), ("F3", 61), ("F4", 62), ("F5", 63),
    ("F6", 64), ("F7", 65), ("F8", 66), ("F9", 67), ("F10", 68),
    ("NumLock", 69), ("ScrollLock", 70),
    ("Numpad7", 71), ("Numpad8", 72), ("Numpad9", 73), ("NumpadSubtract", 74),
    ("Numpad4", 75), ("Numpad5", 76), ("Numpad6", 77), ("NumpadAdd", 78),
    ("Numpad1", 79), ("Numpad2", 80), ("Numpad3", 81), ("Numpad0", 82),
    ("NumpadDecimal", 83), ("IntlBackslash", 86), ("F11", 87), ("F12", 88),
    ("IntlRo", 89), ("Convert", 92), ("KanaMode", 93), ("NonConvert", 94),
    ("NumpadEnter", 96), ("ControlRight", 97), ("NumpadDivide", 98),
    ("PrintScreen", 99), ("AltRight", 100),
    ("Home", 102), ("ArrowUp", 103), ("PageUp", 104), ("ArrowLeft", 105),
    ("ArrowRight", 106), ("End", 107), ("ArrowDown", 108), ("PageDown", 109),
    ("Insert", 110), ("Delete", 111),
    ("AudioVolumeMute", 113), ("AudioVolumeDown", 114), ("AudioVolumeUp", 115),
    // Les noms que Firefox leur donne.
    ("VolumeMute", 113), ("VolumeDown", 114), ("VolumeUp", 115),
    ("NumpadEqual", 117), ("Pause", 119), ("NumpadComma", 121),
    ("Lang1", 122), ("Lang2", 123), ("IntlYen", 124),
    ("MetaLeft", 125), ("MetaRight", 126), ("OSLeft", 125), ("OSRight", 126),
    ("ContextMenu", 127),
    ("BrowserStop", 128), ("Again", 129), ("Undo", 131), ("Copy", 133),
    ("Open", 134), ("Paste", 135), ("Find", 136), ("Cut", 137), ("Help", 138),
    ("LaunchApp2", 140), ("LaunchMail", 155), ("BrowserFavorites", 156),
    ("BrowserBack", 158), ("BrowserForward", 159),
    ("MediaTrackNext", 163), ("MediaPlayPause", 164),
    ("MediaTrackPrevious", 165), ("MediaStop", 166),
    ("BrowserHome", 172), ("BrowserRefresh", 173),
    ("NumpadParenLeft", 179), ("NumpadParenRight", 180),
    ("F13", 183), ("F14", 184), ("F15", 185), ("F16", 186), ("F17", 187),
    ("F18", 188), ("F19", 189), ("F20", 190), ("F21", 191), ("F22", 192),
    ("F23", 193), ("F24", 194),
    ("BrowserSearch", 217), ("MediaSelect", 226),
];

/// Les noms de xdotool et de X11, et ceux qu'un modèle écrit d'habitude, quand
/// ils diffèrent d'un `KeyboardEvent.code`.
#[rustfmt::skip]
const NOMS: &[(&str, u16)] = &[
    ("ctrl", 29), ("control", 29), ("ctrl_l", 29), ("control_l", 29),
    ("ctrl_r", 97), ("control_r", 97),
    ("shift", 42), ("shift_l", 42), ("shift_r", 54),
    ("alt", 56), ("alt_l", 56), ("option", 56),
    ("alt_r", 100), ("altgr", 100), ("iso_level3_shift", 100),
    ("super", 125), ("super_l", 125), ("meta", 125), ("meta_l", 125),
    ("win", 125), ("windows", 125), ("cmd", 125), ("command", 125),
    ("super_r", 126), ("meta_r", 126),
    ("return", 28), ("esc", 1), ("back_space", 14), ("spacebar", 57),
    ("del", 111), ("ins", 110),
    ("up", 103), ("left", 105), ("right", 106), ("down", 108),
    ("page_up", 104), ("pgup", 104), ("prior", 104),
    ("page_down", 109), ("pgdn", 109), ("next", 109),
    ("caps_lock", 58), ("num_lock", 69), ("scroll_lock", 70),
    ("print", 99), ("print_screen", 99), ("sys_req", 99), ("break", 119),
    ("menu", 127),
    ("kp_0", 82), ("kp_1", 79), ("kp_2", 80), ("kp_3", 81), ("kp_4", 75),
    ("kp_5", 76), ("kp_6", 77), ("kp_7", 71), ("kp_8", 72), ("kp_9", 73),
    ("kp_enter", 96), ("kp_add", 78), ("kp_subtract", 74), ("kp_multiply", 55),
    ("kp_divide", 98), ("kp_decimal", 83), ("kp_equal", 117),
    ("xf86audiomute", 113), ("xf86audiolowervolume", 114),
    ("xf86audioraisevolume", 115), ("xf86audionext", 163),
    ("xf86audioplay", 164), ("xf86audioprev", 165), ("xf86audiostop", 166),
    ("xf86back", 158), ("xf86forward", 159), ("xf86reload", 173),
];

/// Les noms X11 des signes : le caractère compte, pas sa place sur le clavier.
#[rustfmt::skip]
const SIGNES: &[(&str, char)] = &[
    ("exclam", '!'), ("quotedbl", '"'), ("numbersign", '#'), ("dollar", '$'),
    ("percent", '%'), ("ampersand", '&'), ("apostrophe", '\''),
    ("parenleft", '('), ("parenright", ')'), ("asterisk", '*'), ("plus", '+'),
    ("comma", ','), ("minus", '-'), ("period", '.'), ("slash", '/'),
    ("colon", ':'), ("semicolon", ';'), ("less", '<'), ("equal", '='),
    ("greater", '>'), ("question", '?'), ("at", '@'), ("bracketleft", '['),
    ("backslash", '\\'), ("bracketright", ']'), ("asciicircum", '^'),
    ("underscore", '_'), ("grave", '`'), ("braceleft", '{'), ("bar", '|'),
    ("braceright", '}'), ("asciitilde", '~'), ("eurosign", '€'),
];

/// Le code evdev d'un `KeyboardEvent.code`.
pub fn code_evdev(code: &str) -> Option<u16> {
    CODES.iter().find(|(c, _)| *c == code).map(|(_, e)| *e)
}

/// Le keysym X11 d'un caractère à taper. Aucun pour les caractères de contrôle,
/// sauf le saut de ligne et la tabulation.
pub fn keysym_du_caractere(c: char) -> Option<u32> {
    match c {
        '\n' => Some(0xff0d),
        '\t' => Some(0xff09),
        _ if c.is_control() => None,
        '\0'..='ÿ' => Some(c.into()),
        _ => Some(0x0100_0000 + u32::from(c)),
    }
}

/// Les touches d'une combinaison, dans l'ordre où les enfoncer : « Return »,
/// « ctrl+s », « ctrl++ », « é ».
pub fn combinaison(texte: &str) -> Result<Vec<Touche>, String> {
    // Un « + » final est la touche elle-même : « + », « ctrl++ ».
    let (avant, plus) = match texte.strip_suffix('+') {
        Some("") => (None, true),
        Some(debut) if debut.ends_with('+') => (debut.strip_suffix('+'), true),
        _ => (Some(texte), false),
    };
    let noms: Vec<&str> = avant
        .into_iter()
        .flat_map(|t| t.split('+'))
        .chain(plus.then_some("+"))
        .take(TOUCHES_MAX + 1)
        .collect();
    if noms.len() > TOUCHES_MAX {
        return Err(format!("{TOUCHES_MAX} touches à la fois au plus."));
    }
    noms.into_iter().map(touche).collect()
}

/// La touche que désigne un nom ou un caractère.
fn touche(nom: &str) -> Result<Touche, String> {
    let mut caracteres = nom.chars();
    if let (Some(c), None) = (caracteres.next(), caracteres.next())
        && let Some(keysym) = keysym_du_caractere(c)
    {
        return Ok(Touche::Keysym(keysym));
    }
    // « ctrl + s » s'écrit aussi.
    let net = nom.trim();
    if net.is_empty() {
        return Err("Touche vide : écrire par exemple « ctrl+s », ou « plus » pour « + ».".into());
    }
    if net.len() < nom.len() {
        return touche(net);
    }
    let meme = |autre: &str| autre.eq_ignore_ascii_case(nom);
    if let Some((_, code)) = NOMS.iter().find(|(n, _)| meme(n)) {
        return Ok(Touche::Evdev(*code));
    }
    if let Some((_, signe)) = SIGNES.iter().find(|(n, _)| meme(n)) {
        return Ok(Touche::Keysym(
            keysym_du_caractere(*signe).expect("un signe s'imprime"),
        ));
    }
    if let Some((_, code)) = CODES.iter().find(|(n, _)| meme(n)) {
        return Ok(Touche::Evdev(*code));
    }
    Err(format!(
        "Touche inconnue : « {} ». Exemples : « Return », « ctrl+s », « alt+F4 », « Page_Down », « a ».",
        extrait(nom)
    ))
}
