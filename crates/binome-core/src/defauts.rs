//! De petits défauts à glisser dans le code, un à la fois, pour savoir si un
//! test les attrape (voir `docs/qualite.md` § 4). Une lecture ligne à ligne,
//! comme `essais` : un défaut qui ne compile pas compte comme attrapé.

use serde::{Deserialize, Serialize};

/// Une ligne plus longue n'est pas écrite à la main.
const LIGNE_MAX: usize = 400;
/// Où un `+` ou un `-` sépare aussi des types.
const TYPES: [&str; 5] = ["fn ", "impl ", "impl<", "dyn ", "where "];
/// Ces lignes ne décident de rien, ou sont déjà des vérifications.
const HORS: [&str; 16] = [
    "//",
    "*",
    "/*",
    "# ",
    "#[",
    "#!",
    "@",
    "use ",
    "import ",
    "from ",
    "export *",
    "assert",
    "debug_assert",
    "log.",
    "console.",
    "tracing::",
];

/// Un signe et ce qui le remplace. Entouré d'espaces, il n'est ni un type
/// générique ni une flèche.
const SIGNES: [(&str, &str); 15] = [
    (" == ", " != "),
    (" != ", " == "),
    (" === ", " !== "),
    (" !== ", " === "),
    (" < ", " <= "),
    (" <= ", " < "),
    (" > ", " >= "),
    (" >= ", " > "),
    (" && ", " || "),
    (" || ", " && "),
    (" and ", " or "),
    (" or ", " and "),
    (" * ", " / "),
    (" + ", " - "),
    (" - ", " + "),
];
const MOTS: [(&str, &str); 4] = [
    ("true", "false"),
    ("false", "true"),
    ("True", "False"),
    ("False", "True"),
];

/// Un défaut : cette ligne, écrite autrement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Defaut {
    pub fichier: String,
    /// La première ligne est 1.
    pub ligne: usize,
    /// Sans les espaces autour.
    pub avant: String,
    pub apres: String,
}

/// Quels octets de la ligne sont du code, hors des textes entre guillemets et
/// du commentaire de fin.
fn code(l: &str) -> Vec<bool> {
    let mut dedans: Option<u8> = None;
    let mut echappe = false;
    let mut fini = false;
    let o = l.as_bytes();
    let mut vus = Vec::with_capacity(o.len());
    for (i, &c) in o.iter().enumerate() {
        fini |= dedans.is_none() && (o[i..].starts_with(b" //") || o[i..].starts_with(b" # "));
        vus.push(dedans.is_none() && !fini);
        if echappe {
            echappe = false;
        } else if let Some(g) = dedans {
            echappe = c == b'\\';
            if c == g {
                dedans = None;
            }
        } else if matches!(c, b'"' | b'`') || c == b'\'' && l[i + 1..].contains('\'') {
            dedans = Some(c);
        }
    }
    vus
}

fn est_mot(c: Option<&u8>) -> bool {
    c.is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
}

/// Les défauts qu'une ligne peut recevoir.
fn de_la_ligne(l: &str) -> Vec<String> {
    let nue = l.trim_start();
    if l.len() > LIGNE_MAX || HORS.iter().any(|h| nue.starts_with(h)) {
        return Vec::new();
    }
    let code = code(l);
    let o = l.as_bytes();
    let types = TYPES.iter().any(|t| l.contains(t));
    let remplacer =
        |i: usize, de: &str, vers: &str| format!("{}{vers}{}", &l[..i], &l[i + de.len()..]);
    let mut out = Vec::new();
    for (de, vers) in SIGNES {
        if types && matches!(de, " + " | " - ") {
            continue;
        }
        out.extend(
            l.match_indices(de)
                .filter(|(i, _)| code[*i])
                .map(|(i, _)| remplacer(i, de, vers)),
        );
    }
    for (de, vers) in MOTS {
        out.extend(
            l.match_indices(de)
                .filter(|(i, _)| {
                    let avant = i.checked_sub(1).and_then(|i| o.get(i));
                    code[*i] && !est_mot(avant) && !est_mot(o.get(i + de.len()))
                })
                .map(|(i, _)| remplacer(i, de, vers)),
        );
    }
    // Un nombre rendu tel quel.
    if let Some(reste) = nue.strip_prefix("return ") {
        let n = reste.trim_end_matches(';');
        if let Ok(v) = n.parse::<u32>() {
            let i = l.len() - reste.len();
            out.push(remplacer(i, n, &v.wrapping_add(1).to_string()));
        }
    }
    out
}

/// Les défauts à essayer dans ces lignes d'un fichier (la première est 1), au
/// début ceux de lignes différentes. Les tests écrits dans un fichier de Rust
/// n'en reçoivent pas.
pub fn chercher(fichier: &str, texte: &str, lignes: &[usize]) -> Vec<Vec<Defaut>> {
    let toutes: Vec<&str> = texte.lines().collect();
    let fin = toutes
        .iter()
        .position(|l| l.trim() == "#[cfg(test)]")
        .unwrap_or(toutes.len());
    let code = &toutes[..fin];
    let mut out = Vec::new();
    for &n in lignes {
        let Some(l) = n.checked_sub(1).and_then(|i| code.get(i)) else {
            continue;
        };
        let siens = de_la_ligne(l).into_iter().map(|apres| Defaut {
            fichier: fichier.into(),
            ligne: n,
            avant: l.trim().into(),
            apres: apres.trim().into(),
        });
        out.push(siens.collect());
    }
    out.retain(|d: &Vec<_>| !d.is_empty());
    out
}

/// Au plus `max` défauts, répartis : un par ligne d'abord, et des lignes
/// éloignées les unes des autres.
pub fn choisir(par_ligne: Vec<Vec<Defaut>>, max: usize) -> Vec<Defaut> {
    let profondeur = par_ligne.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = Vec::new();
    for rang in 0..profondeur {
        let rangee: Vec<&Defaut> = par_ligne.iter().filter_map(|l| l.get(rang)).collect();
        let place = (max - out.len()).min(rangee.len());
        out.extend((0..place).map(|k| rangee[k * rangee.len() / place].clone()));
    }
    out
}

impl Defaut {
    /// Le texte avec ce défaut ; `None` : la ligne n'est plus celle-là.
    pub fn glisser(&self, texte: &str) -> Option<String> {
        let mut i = 0;
        for (n, l) in texte.split_inclusive('\n').enumerate() {
            if n + 1 == self.ligne {
                let debut = i + l.len() - l.trim_start().len();
                return (l.trim() == self.avant).then(|| {
                    let fin = debut + self.avant.len();
                    format!("{}{}{}", &texte[..debut], self.apres, &texte[fin..])
                });
            }
            i += l.len();
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn de(l: &str) -> Vec<String> {
        de_la_ligne(l)
    }

    #[test]
    fn each_sign_is_turned_into_its_neighbour() {
        for (de_, vers) in SIGNES {
            assert!(
                de(&format!("x = a{de_}b")).contains(&format!("x = a{vers}b")),
                "{de_}"
            );
        }
        for (de_, vers) in MOTS {
            assert_eq!(de(&format!("f({de_})")), [format!("f({vers})")]);
            assert_eq!(de(de_), [vers]);
        }
        assert_eq!(de("a == b && c"), ["a != b && c", "a == b || c"]);
        assert_eq!(de("a + b + c"), ["a - b + c", "a + b - c"]);
        assert_eq!(de("    return 12;"), ["    return 13;"]);
        assert_eq!(de("return 0"), ["return 1"]);
        assert_eq!(de("return n"), [""; 0]);
    }

    #[test]
    fn texts_comments_types_and_checks_are_left_alone() {
        let rien = [
            r#"dire("a == b")"#,
            r#"dire("un \" puis true")"#,
            "dire(`a && b`)",
            "dire('a or b')",
            "x() // a == b",
            "x() # a == b",
            "// a == b",
            "# vrai and faux",
            "assert a == b",
            "use a::true;",
            "Vec<u8>",
            "|x| -> bool",
            "construe(untrue, true_x, x_true, trued)",
            "fn f<T: A + B>()",
            "let x: impl A + B",
        ];
        for l in rien {
            assert_eq!(de(l), [""; 0], "{l}");
        }
        assert_eq!(de(&format!("{} == b", "a".repeat(LIGNE_MAX - 5))).len(), 1);
        assert_eq!(de(&format!("{} == b", "a".repeat(LIGNE_MAX - 4))).len(), 0);
        // Le code autour d'un texte en reçoit ; une durée de vie n'en ouvre pas.
        assert_eq!(de(r#"a == "x == y""#), [r#"a != "x == y""#]);
        assert_eq!(de("f::<'a>(x == y)"), ["f::<'a>(x != y)"]);
        assert_eq!(
            de("fn f() -> bool { a == b + c }"),
            ["fn f() -> bool { a != b + c }"]
        );
        assert_eq!(de(r#""x" == b"#), [r#""x" != b"#]);
        assert_eq!(de("é == 'à'"), ["é != 'à'"]);
    }

    #[test]
    fn only_the_given_lines_of_the_code_are_changed() {
        let texte = "a == b\nrien\n  c == d && e\n#[cfg(test)]\nf == g\n";
        let l = chercher("x.rs", texte, &[0, 1, 2, 3, 5, 9]);
        let vus: Vec<Vec<(usize, &str)>> = l
            .iter()
            .map(|d| d.iter().map(|d| (d.ligne, d.apres.as_str())).collect())
            .collect();
        assert_eq!(
            vus,
            [
                vec![(1, "a != b")],
                vec![(3, "c != d && e"), (3, "c == d || e")]
            ]
        );
        assert_eq!(
            (l[1][0].fichier.as_str(), l[1][0].avant.as_str()),
            ("x.rs", "c == d && e")
        );
        assert_eq!(
            l[1][1].glisser(texte).unwrap(),
            "a == b\nrien\n  c == d || e\n#[cfg(test)]\nf == g\n"
        );
        assert_eq!(l[1][1].glisser("a\nb\nautre\n"), None);
        assert_eq!(l[1][1].glisser("a"), None);
    }

    #[test]
    fn a_few_are_spread_over_the_lines() {
        let d = |ligne: usize, apres: &str| Defaut {
            fichier: "f".into(),
            ligne,
            avant: String::new(),
            apres: apres.into(),
        };
        let l: Vec<Vec<Defaut>> = (1..=4).map(|n| vec![d(n, "a"), d(n, "b")]).collect();
        let vus = |max| -> Vec<(usize, String)> {
            choisir(l.clone(), max)
                .into_iter()
                .map(|d| (d.ligne, d.apres))
                .collect()
        };
        let a = |n: usize| (n, "a".to_string());
        assert_eq!(vus(0), []);
        assert_eq!(vus(2), [a(1), a(3)]);
        assert_eq!(vus(5), [a(1), a(2), a(3), a(4), (1, "b".into())]);
        assert_eq!(vus(99).len(), 8);
        assert_eq!(choisir(Vec::new(), 3), []);
    }
}
