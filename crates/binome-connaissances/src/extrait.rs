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
    let mut debut = 0;
    // Un mot, et le signe qui le finit.
    for bloc in lettres.split_inclusive(|c| !c.is_alphanumeric()) {
        let lettres = bloc.iter().filter(|c| c.is_alphanumeric());
        let mot: String = lettres.map(|c| plier(*c)).collect();
        if trouve(&mot, cherches) {
            out.push((debut, debut + mot.chars().count()));
        }
        debut += bloc.len();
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
    // Près de la fin, l'extrait remonte pour servir toute sa longueur.
    let debut = premier
        .saturating_sub(AVANT)
        .min(net.len().saturating_sub(LONGUEUR));
    // Au début d'un mot.
    let debut = (debut..premier)
        .find(|i| *i == 0 || net[i - 1] == ' ')
        .unwrap_or(premier);
    let fin = net.len().min(debut + LONGUEUR);
    let mut e = Extrait::default();
    if debut > 0 {
        e.texte.push('…');
    }
    let decalage = e.texte.encode_utf16().count();
    let unites = |a: usize, b: usize| net[a..b].iter().map(|c| c.len_utf16()).sum::<usize>();
    e.marques = places
        .into_iter()
        // Rien n'est trouvé avant `premier`.
        .filter(|(_, b)| *b <= fin)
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
        // Au mot près, 60 caractères au plus avant ce qui est trouvé.
        let t = format!("{}cible {}", "abcdef ".repeat(20), "suite ".repeat(100));
        let e = extraire(&t, &c(&["cible"]));
        assert!(
            e.texte
                .starts_with(&format!("…{}cible", "abcdef ".repeat(8)))
        );
        // Tout près du début, rien ne se perd.
        let e = extraire(&t, &c(&["abcdef"]));
        assert!(e.texte.starts_with("abcdef abcdef"));
        let e = extraire(&format!("un deux {t}"), &c(&["deux"]));
        assert!(e.texte.starts_with("un deux"), "{}", e.texte);
        // Un mot trouvé plus loin que l'extrait ne se marque pas.
        let t = format!("cible {}cible", "suite ".repeat(100));
        assert_eq!(marques(&extraire(&t, &c(&["cible"]))), ["cible"]);
        // Un mot d'un seul tenant, plus long que l'extrait.
        let e = extraire(&format!("{}-cible", "x".repeat(400)), &c(&["cible"]));
        assert_eq!(
            (e.texte.as_str(), marques(&e)),
            ("…cible", vec!["cible".into()])
        );
        // Près de la fin : tout l'espace sert.
        let e = extraire(&format!("{}cible", "abcd ".repeat(100)), &c(&["cible"]));
        assert!(e.texte.ends_with("cible") && e.texte.chars().count() > LONGUEUR - 10);
    }
}
