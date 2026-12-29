//! Les nombres écrits en lettres, pour Supertonic : il lit mal les chiffres en
//! français (« 214 » devient « deux cent kacar »), et bien les mots. Seul le
//! français passe par ici : ces mots se disent, ils ne se traduisent pas.

const PETITS: [&str; 20] = [
    // pas-un-texte : prononcé en français
    "zéro", "un", "deux", "trois", "quatre", "cinq", "six", "sept", "huit", "neuf", "dix", "onze",
    "douze", "treize", "quatorze", "quinze", "seize", "dix-sept", "dix-huit", "dix-neuf",
];
const DIZAINES: [&str; 5] = ["vingt", "trente", "quarante", "cinquante", "soixante"];
/// Au-delà, un nombre se lit chiffre par chiffre.
const CHIFFRES_MAX: usize = 9;

/// Moins de cent.
fn dizaines(n: usize) -> String {
    if let Some(petit) = PETITS.get(n) {
        return petit.to_string();
    }
    match n {
        60..=79 if n != 71 => liaison("soixante", n - 60),
        // pas-un-texte : prononcé en français
        71 => "soixante et onze".into(),
        80.. => match n - 80 {
            0 => "quatre-vingts".into(),
            reste => format!("quatre-vingt-{}", PETITS[reste]),
        },
        _ => liaison(DIZAINES[n / 10 - 2], n % 10),
    }
}

fn liaison(dizaine: &str, reste: usize) -> String {
    match reste {
        0 => dizaine.into(),
        // pas-un-texte : prononcé en français
        1 => format!("{dizaine} et un"),
        _ => format!("{dizaine}-{}", PETITS[reste]),
    }
}

/// Moins de mille.
fn centaines(n: usize) -> String {
    let debut = match n / 100 {
        0 => return dizaines(n),
        // pas-un-texte : prononcé en français
        1 => "cent".to_string(),
        // pas-un-texte : prononcé en français
        c => format!("{} cent", PETITS[c]),
    };
    match n % 100 {
        0 => debut,
        reste => format!("{debut} {}", dizaines(reste)),
    }
}

/// Un nombre de moins d'un milliard.
fn nombre(n: usize) -> String {
    let mut mots = Vec::new();
    match n / 1_000_000 {
        0 => {}
        // pas-un-texte : prononcé en français
        1 => mots.push("un million".to_string()),
        // pas-un-texte : prononcé en français
        m => mots.push(format!("{} millions", centaines(m))),
    }
    match n / 1000 % 1000 {
        0 => {}
        1 => mots.push("mille".into()),
        // pas-un-texte : prononcé en français
        m => mots.push(format!("{} mille", centaines(m))),
    }
    let reste = n % 1000;
    if reste > 0 || mots.is_empty() {
        mots.push(centaines(reste));
    }
    mots.join(" ")
}

/// Une suite de chiffres : les zéros de tête se disent (« 05 »).
fn chiffres(suite: &str) -> String {
    let utile = suite.trim_start_matches('0');
    // pas-un-texte : prononcé en français
    let mut mots = vec!["zéro".to_string(); suite.len() - utile.len()];
    if utile.len() > CHIFFRES_MAX {
        mots.extend(
            utile
                .bytes()
                .map(|c| PETITS[usize::from(c - b'0')].to_string()),
        );
    } else if let Ok(n) = utile.parse() {
        mots.push(nombre(n));
    }
    mots.join(" ")
}

/// « 1er » et « 1re », seuls ou suivis d'un signe (`mot` en a un au plus) ;
/// « 1rem » n'en est pas un.
fn ordinal(mot: &str) -> String {
    let seul = mot.trim_end_matches(|c: char| !c.is_alphanumeric());
    match seul {
        "1er" => mot.replace(seul, "premier"),
        // pas-un-texte : prononcé en français
        "1re" => mot.replace(seul, "première"),
        _ => mot.into(),
    }
}

/// Le texte, ses nombres et quelques signes en lettres.
pub fn en_lettres(texte: &str) -> String {
    let texte: String = texte
        .split_inclusive(|c: char| !c.is_alphanumeric())
        .map(ordinal)
        .collect();
    let c: Vec<char> = texte.chars().collect();
    let est = |i: usize| c.get(i).is_some_and(char::is_ascii_digit);
    let mut dit = String::new();
    let mut suite = String::new();
    // Les chiffres depuis la dernière espace.
    let mut groupe = 0;
    for (i, &ici) in c.iter().enumerate() {
        if ici.is_ascii_digit() {
            suite.push(ici);
            groupe += 1;
            if est(i + 1) {
                continue;
            }
            // « 12 000 » : l'espace des milliers ne coupe pas le nombre.
            let milliers = std::mem::take(&mut groupe) <= 3;
            let espace = matches!(c.get(i + 1), Some(' ' | '\u{a0}' | '\u{202f}'));
            if milliers && espace && (2..=4).all(|d| est(i + d)) && !est(i + 5) {
                continue;
            }
            if dit.ends_with(char::is_alphanumeric) {
                dit.push(' ');
            }
            dit.push_str(&chiffres(&std::mem::take(&mut suite)));
            if c.get(i + 1).is_some_and(|s| s.is_alphabetic()) {
                dit.push(' ');
            }
            continue;
        }
        if !suite.is_empty() {
            continue;
        }
        let entre = est(i + 1) && i.checked_sub(1).is_some_and(est);
        let mot = match ici {
            ',' if entre => " virgule ",
            '.' if entre => " point ",
            ':' | '-' | '/' if entre => " ",
            '-' if est(i + 1) && !dit.ends_with(char::is_alphanumeric) => "moins ",
            // pas-un-texte : prononcé en français
            '%' => " pour cent",
            '€' => " euros",
            // pas-un-texte : prononcé en français
            '=' => " égale ",
            '+' => " plus ",
            '&' => " et ",
            _ => {
                dit.push(ici);
                continue;
            }
        };
        dit.push_str(mot);
    }
    dit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_forme_du_francais() {
        for (n, mots) in [
            (0, "zéro"),
            (1, "un"),
            (16, "seize"),
            (19, "dix-neuf"),
            (20, "vingt"),
            (21, "vingt et un"),
            (22, "vingt-deux"),
            (35, "trente-cinq"),
            (41, "quarante et un"),
            (59, "cinquante-neuf"),
            (60, "soixante"),
            (61, "soixante et un"),
            (70, "soixante-dix"),
            (71, "soixante et onze"),
            (72, "soixante-douze"),
            (79, "soixante-dix-neuf"),
            (80, "quatre-vingts"),
            (81, "quatre-vingt-un"),
            (91, "quatre-vingt-onze"),
            (98, "quatre-vingt-dix-huit"),
            (100, "cent"),
            (101, "cent un"),
            (200, "deux cent"),
            (214, "deux cent quatorze"),
            (999, "neuf cent quatre-vingt-dix-neuf"),
            (1000, "mille"),
            (1001, "mille un"),
            (2026, "deux mille vingt-six"),
            (80_000, "quatre-vingts mille"),
            (1_000_000, "un million"),
            (3_001_200, "trois millions mille deux cent"),
            (200_000_000, "deux cent millions"),
        ] {
            assert_eq!(nombre(n), mots, "{n}");
        }
    }

    #[test]
    fn les_nombres_d_un_texte() {
        for (ecrit, dit) in [
            (
                "Les 214 tests passent en 3,5 secondes, soit 98 % de réussite.",
                "Les deux cent quatorze tests passent en trois virgule cinq secondes, soit \
                 quatre-vingt-dix-huit  pour cent de réussite.",
            ),
            ("La version 1.24.", "La version un point vingt-quatre."),
            ("0,05", "zéro virgule zéro cinq"),
            ("007", "zéro zéro sept"),
            ("00", "zéro zéro"),
            ("12 000 lignes", "douze mille lignes"),
            (
                "1\u{202f}234\u{a0}567",
                "un million deux cent trente-quatre mille cinq cent soixante-sept",
            ),
            // Pas des milliers.
            ("12 30", "douze trente"),
            ("12 3000", "douze trois mille"),
            (
                "1234 567",
                "mille deux cent trente-quatre cinq cent soixante-sept",
            ),
            (
                "le 12/03/2026 à 10:30",
                "le douze zéro trois deux mille vingt-six à dix trente",
            ),
            ("de 3-4 à -5", "de trois quatre à moins cinq"),
            ("-1", "moins un"),
            ("v2 et 5Go", "v deux et cinq Go"),
            ("F-1", "F-un"),
            (
                "999999999",
                "neuf cent quatre-vingt-dix-neuf millions neuf cent quatre-vingt-dix-neuf mille neuf cent quatre-vingt-dix-neuf",
            ),
            (
                "1234567890",
                "un deux trois quatre cinq six sept huit neuf zéro",
            ),
            ("le 1er et la 1re", "le premier et la première"),
            ("La 1re, le 1er.", "La première, le premier."),
            ("marge de 1rem", "marge de un rem"),
            (
                "3 € + 2 = 5 & fin",
                "trois  euros  plus  deux  égale  cinq  et  fin",
            ),
            (
                "Fini, vraiment. a-b c/d 1, 2.",
                "Fini, vraiment. a-b c/d un, deux.",
            ),
            ("", ""),
        ] {
            assert_eq!(en_lettres(ecrit), dit);
        }
    }
}
