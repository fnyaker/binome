//! Le clavier virtuel du bureau : quelles touches enfoncer, avec quels
//! modificateurs, pour une touche ou pour un texte.
//!
//! La disposition est américaine. Un caractère qu'elle n'a pas prend l'une des
//! [`PLACES`] : une touche que personne n'a, à laquelle une nouvelle carte du
//! clavier donne ce caractère.

use crate::touches::{Touche, keysym_du_caractere};

const MAJ: u32 = 1;
const VERR_MAJ: u32 = 1 << 1;
const CTRL: u32 = 1 << 2;
const ALT: u32 = 1 << 3;
const VERR_NUM: u32 = 1 << 4;
const SUPER: u32 = 1 << 6;
const ALTGR: u32 = 1 << 7;

/// Les codes evdev des places. X11 s'arrête à 247 (255 moins 8) ; 217 et 226
/// sont des touches du navigateur (`BrowserSearch`, `MediaSelect`).
const CODES: [u16; PLACES] = {
    let mut codes = [0; PLACES];
    let mut rang = 0;
    let mut code = 200;
    while rang < PLACES {
        if code != 217 && code != 226 {
            codes[rang] = code;
            rang += 1;
        }
        code += 1;
    }
    codes
};

/// Combien de caractères hors de la disposition à la fois.
pub const PLACES: usize = 46;

/// Ce qu'il faut envoyer au bureau, dans l'ordre.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Envoi {
    /// Une nouvelle carte du clavier, au format XKB.
    Carte(String),
    Touche {
        code: u16,
        bas: bool,
    },
    /// L'état des modificateurs, en masques XKB.
    Modificateurs {
        tenus: u32,
        verrouilles: u32,
    },
}

/// Une touche tenue : ce qui l'a demandée, et le code enfoncé.
#[derive(Debug)]
struct Tenue {
    touche: Touche,
    code: u16,
}

#[derive(Debug)]
pub struct Clavier {
    tenues: Vec<Tenue>,
    verrouilles: u32,
    /// Le keysym de chaque place.
    places: [Option<u32>; PLACES],
    /// La place à prendre ensuite, la plus ancienne, au tour près.
    suivante: usize,
    /// Les derniers modificateurs envoyés.
    envoyes: Option<(u32, u32)>,
}

impl Default for Clavier {
    fn default() -> Self {
        Self::new()
    }
}

/// Le modificateur que tient une touche.
fn modificateur(code: u16) -> u32 {
    match code {
        42 | 54 => MAJ,
        29 | 97 => CTRL,
        56 => ALT,
        100 => ALTGR,
        125 | 126 => SUPER,
        _ => 0,
    }
}

/// La touche américaine d'un keysym, et s'il lui faut la majuscule.
fn touche_americaine(keysym: u32) -> Option<(u16, bool)> {
    const RANGEES: [(u16, &str, &str); 4] = [
        (2, "1234567890-=", "!@#$%^&*()_+"),
        (16, "qwertyuiop[]", "QWERTYUIOP{}"),
        (30, "asdfghjkl;'`", "ASDFGHJKL:\"~"),
        (43, "\\zxcvbnm,./", "|ZXCVBNM<>?"),
    ];
    match keysym {
        0x20 => return Some((57, false)),
        0xff0d => return Some((28, false)),
        0xff09 => return Some((15, false)),
        _ => {}
    }
    let c = char::from_u32(keysym)?;
    RANGEES.into_iter().find_map(|(debut, sans, avec)| {
        let rang = |r: &str| (debut..).zip(r.chars()).find(|(_, x)| *x == c);
        rang(sans)
            .map(|(code, _)| (code, false))
            .or_else(|| rang(avec).map(|(code, _)| (code, true)))
    })
}

impl Clavier {
    pub fn new() -> Self {
        Self {
            tenues: Vec::new(),
            verrouilles: VERR_NUM,
            places: [None; PLACES],
            suivante: 0,
            envoyes: None,
        }
    }

    /// Ce qu'il faut envoyer avant toute touche.
    pub fn demarrer(&mut self) -> Vec<Envoi> {
        let mut envois = Vec::new();
        self.envoyer_carte(&mut envois);
        self.remettre(&mut envois);
        envois
    }

    /// Enfonce ou relâche une touche.
    pub fn touche(&mut self, touche: Touche, bas: bool) -> Vec<Envoi> {
        let mut envois = Vec::new();
        let rang = self.tenues.iter().position(|t| t.touche == touche);
        match (rang, bas) {
            (None, true) => {
                let Some((code, maj)) = self.trouver(touche, &mut envois) else {
                    return envois;
                };
                if maj {
                    self.modifier(self.tenus() | MAJ, self.verrouilles, &mut envois);
                }
                envois.push(Envoi::Touche { code, bas });
                self.tenues.push(Tenue { touche, code });
                self.verrouilles ^= match code {
                    58 => VERR_MAJ,
                    69 => VERR_NUM,
                    _ => 0,
                };
            }
            (Some(rang), false) => {
                let code = self.tenues.remove(rang).code;
                envois.push(Envoi::Touche { code, bas });
            }
            _ => return envois,
        }
        self.remettre(&mut envois);
        envois
    }

    /// Tape un texte, quelles que soient les touches tenues. Un caractère de
    /// contrôle est passé, et un caractère sans place libre aussi.
    pub fn texte(&mut self, texte: &str) -> Vec<Envoi> {
        let mut envois = Vec::new();
        let keysyms: Vec<u32> = texte.chars().filter_map(keysym_du_caractere).collect();
        for (rang, &keysym) in keysyms.iter().enumerate() {
            let trouvee = self.code_de(keysym).or_else(|| {
                self.placer(&keysyms[rang..], &mut envois);
                self.code_de(keysym)
            });
            let Some((code, maj)) = trouvee else {
                continue;
            };
            if self.tenues.iter().any(|t| t.code == code) {
                self.tenues.retain(|t| t.code != code);
                envois.push(Envoi::Touche { code, bas: false });
            }
            let tenus = if maj { MAJ } else { 0 };
            self.modifier(tenus, self.verrouilles & !VERR_MAJ, &mut envois);
            envois.push(Envoi::Touche { code, bas: true });
            envois.push(Envoi::Touche { code, bas: false });
        }
        self.remettre(&mut envois);
        envois
    }

    /// Relâche toutes les touches, la dernière d'abord.
    pub fn relacher_tout(&mut self) -> Vec<Envoi> {
        let mut envois: Vec<Envoi> = std::mem::take(&mut self.tenues)
            .into_iter()
            .rev()
            .map(|t| Envoi::Touche {
                code: t.code,
                bas: false,
            })
            .collect();
        self.remettre(&mut envois);
        envois
    }

    /// Le code d'une touche, en prenant une place s'il le faut.
    fn trouver(&mut self, touche: Touche, envois: &mut Vec<Envoi>) -> Option<(u16, bool)> {
        match touche {
            Touche::Evdev(code) => Some((code, false)),
            Touche::Keysym(keysym) => self.code_de(keysym).or_else(|| {
                self.placer(&[keysym], envois);
                self.code_de(keysym)
            }),
        }
    }

    fn code_de(&self, keysym: u32) -> Option<(u16, bool)> {
        touche_americaine(keysym).or_else(|| {
            let rang = self.places.iter().position(|p| *p == Some(keysym))?;
            Some((CODES[rang], false))
        })
    }

    /// Donne une place aux keysyms qui n'en ont pas, les premiers d'abord, sans
    /// toucher à une place tenue ni reprendre deux fois la même.
    fn placer(&mut self, keysyms: &[u32], envois: &mut Vec<Envoi>) {
        let debut = self.suivante;
        let mut libres = (0..PLACES)
            .map(|n| (debut + n) % PLACES)
            .filter(|rang| self.tenues.iter().all(|t| t.code != CODES[*rang]))
            .collect::<Vec<_>>()
            .into_iter();
        let mut change = false;
        for &keysym in keysyms {
            if self.code_de(keysym).is_some() {
                continue;
            }
            let Some(rang) = libres.next() else {
                break;
            };
            self.places[rang] = Some(keysym);
            self.suivante = rang + 1;
            change = true;
        }
        if change {
            self.envoyer_carte(envois);
        }
    }

    fn envoyer_carte(&mut self, envois: &mut Vec<Envoi>) {
        let mut noms = String::new();
        let mut signes = String::new();
        for (code, keysym) in CODES.iter().zip(self.places) {
            if let Some(keysym) = keysym {
                noms += &format!("<H{code}> = {}; ", code + 8);
                signes += &format!(
                    "key <H{code}> {{ type = \"ONE_LEVEL\", symbols[Group1] = [ {keysym:#x} ] }}; "
                );
            }
        }
        envois.push(Envoi::Carte(format!(
            "xkb_keymap {{\n\
             xkb_keycodes {{ include \"evdev+aliases(qwerty)\" {noms}}};\n\
             xkb_types {{ include \"complete\" }};\n\
             xkb_compat {{ include \"complete\" }};\n\
             xkb_symbols {{ include \"pc+us+inet(evdev)\" {signes}}};\n\
             }};\n"
        )));
        // Une nouvelle carte peut remettre les modificateurs à zéro.
        self.envoyes = None;
    }

    /// Les modificateurs des touches tenues.
    fn tenus(&self) -> u32 {
        self.tenues.iter().fold(0, |m, t| m | modificateur(t.code))
    }

    /// Redonne aux modificateurs l'état des touches tenues.
    fn remettre(&mut self, envois: &mut Vec<Envoi>) {
        self.modifier(self.tenus(), self.verrouilles, envois);
    }

    fn modifier(&mut self, tenus: u32, verrouilles: u32, envois: &mut Vec<Envoi>) {
        if self.envoyes != Some((tenus, verrouilles)) {
            self.envoyes = Some((tenus, verrouilles));
            envois.push(Envoi::Modificateurs { tenus, verrouilles });
        }
    }
}
