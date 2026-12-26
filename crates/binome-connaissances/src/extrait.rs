//! L'extrait d'un passage que montre un résultat : autour du premier mot
//! trouvé, avec la place de chaque mot.

use crate::mots::{plier, trouve};

/// Un extrait, en caractères.
const LONGUEUR: usize = 280;
/// Ce qui précède le premier mot trouvé.
const AVANT: usize = 60;

/// Un extrait et la place des mots trouvés, en unités UTF-16 (celles du
/// navigateur).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Extrait {
    pub texte: String,
    pub marques: Vec<(usize, usize)>,
}

/// Les places, en caractères, des mots trouvés.
fn places(lettres: &[char], cherches: &[String]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lettres.len() {
        let mot: String = lettres[i..]
            .iter()
            .take_while(|c| c.is_alphanumeric())
            .map(|c| plier(*c))
            .collect();
        let n = mot.chars().count();
        if n > 0 && trouve(&mot, cherches) {
            out.push((i, i + n));
        }
        i += n.max(1);
    }
    out
}

/// L'extrait d'un texte pour ces mots ; sans mot trouvé, son début.
pub fn extraire(texte: &str, cherches: &[String]) -> Extrait {
    // Les blancs se réunissent : un extrait tient sur quelques lignes.
    let net: Vec<char> = texte
        .split_whitespace()
        // La marque d'un titre Markdown n'apprend rien.
        .filter(|m| !m.trim_start_matches('#').is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .collect();
    let places = places(&net, cherches);
    let premier = places.first().map_or(0, |p| p.0);
    let mut debut = premier.saturating_sub(AVANT);
    if net.len().saturating_sub(debut) < LONGUEUR {
        debut = net.len().saturating_sub(LONGUEUR);
    }
    // Au début d'un mot.
    while debut > 0 && debut < premier && net[debut - 1] != ' ' {
        debut += 1;
    }
    let fin = net.len().min(debut + LONGUEUR);
    let mut e = Extrait::default();
    if debut > 0 {
        e.texte.push('…');
    }
    let decalage = e.texte.encode_utf16().count();
    let unites = |a: usize, b: usize| net[a..b].iter().map(|c| c.len_utf16()).sum::<usize>();
    e.marques = places
        .into_iter()
        .filter(|(a, b)| *a >= debut && *b <= fin)
        .map(|(a, b)| (decalage + unites(debut, a), decalage + unites(debut, b)))
        .collect();
    e.texte.extend(&net[debut..fin]);
    if fin < net.len() {
        e.texte.push('…');
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(t: &[&str]) -> Vec<String> {
        t.iter().map(|m| m.to_string()).collect()
    }

    /// Ce que marquent les places, comme le navigateur les lit.
    fn marques(e: &Extrait) -> Vec<String> {
        let u: Vec<u16> = e.texte.encode_utf16().collect();
        e.marques
            .iter()
            .map(|(a, b)| String::from_utf16(&u[*a..*b]).unwrap())
            .collect()
    }

    #[test]
    fn a_short_text_is_whole_and_marked() {
        let e = extraire("Le  Moteur 🚲\nchauffe : motéurs", &c(&["moteur"]));
        assert_eq!(e.texte, "Le Moteur 🚲 chauffe : motéurs");
        assert_eq!(marques(&e), ["Moteur", "motéurs"]);
        assert_eq!(extraire("", &c(&["a"])), Extrait::default());
        let e = extraire("## Un titre\n#hors #", &c(&["titre"]));
        assert_eq!(
            (e.texte.as_str(), marques(&e)),
            ("Un titre #hors", vec!["titre".into()])
        );
    }

    #[test]
    fn a_long_text_is_shown_around_the_first_word() {
        let t = format!(
            "{}cible fin {}",
            "abc 🚲 ".repeat(100),
            "suite ".repeat(100)
        );
        let e = extraire(&t, &c(&["cible"]));
        assert_eq!(marques(&e), ["cible"]);
        assert!(e.texte.starts_with("…") && e.texte.ends_with('…'));
        assert!(!e.texte.starts_with("…bc"), "{}", e.texte);
        assert!(e.texte.chars().count() <= LONGUEUR + 2);
        // Rien de trouvé (par le sens) : le début.
        let e = extraire(&t, &c(&["absent"]));
        assert!(e.texte.starts_with("abc") && e.marques.is_empty());
        // Près de la fin : tout l'espace sert.
        let e = extraire(&format!("{}cible", "abcd ".repeat(100)), &c(&["cible"]));
        assert!(e.texte.ends_with("cible") && e.texte.chars().count() > LONGUEUR - 10);
    }
}
