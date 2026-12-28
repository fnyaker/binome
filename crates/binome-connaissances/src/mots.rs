//! Les mots d'un texte et d'une question : sans casse ni accents, les
//! identifiants coupés, les mots vides oubliés.

use unicode_normalization::UnicodeNormalization;

/// Au plus autant de mots dans une question.
const MAX_MOTS: usize = 24;

/// Ce qu'une question contient sans rien dire de ce qu'elle cherche.
const VIDES: [&str; 88] = [
    "a", "ai", "alors", "an", "and", "are", "as", "at", "au", "aux", "avec", "be", "by", "c", "ce",
    "ces", "cette", "comment", "d", "dans", "de", "des", "do", "does", "du", "elle", "en", "est",
    "et", "etre", "faire", "fait", "for", "from", "how", "i", "il", "ils", "in", "is", "it", "j",
    "je", "l", "la", "le", "les", "leur", "ma", "mes", "mon", "n", "ne", "notre", "nous", "of",
    "on", "or", "ou", "par", "pas", "pour", "pourquoi", "qu", "que", "quel", "quelle", "quelles",
    "quels", "qui", "quoi", "s", "sa", "se", "ses", "son", "sont", "sur", "t", "the", "to", "un",
    "une", "what", "where", "with", "y", "you",
];

/// Un caractère sans casse ni accent.
pub fn plier(c: char) -> char {
    let c = std::iter::once(c).nfd().next().unwrap_or(c);
    c.to_lowercase().next().unwrap_or(c)
}

/// Les mots d'un texte, pliés.
pub(crate) fn mots(texte: &str) -> impl Iterator<Item = String> + '_ {
    texte
        .nfc()
        .collect::<String>()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|m| !m.is_empty())
        .map(|m| m.chars().map(plier).collect())
        .collect::<Vec<String>>()
        .into_iter()
}

/// Les morceaux des identifiants d'un texte : `retirerConteneur` donne
/// « retirer conteneur ». Ce que `mots` coupe déjà (`_`, `-`) n'y est pas.
pub fn morceaux(texte: &str) -> String {
    let mut out = String::new();
    for m in texte.split(|c: char| !c.is_alphanumeric()) {
        let lettres: Vec<char> = m.chars().collect();
        // `aB`, `ABc` (avant le B), et entre lettre et chiffre.
        let bord = |i: usize| {
            let (a, b) = (lettres[i - 1], lettres[i]);
            let apres = lettres.get(i + 1).is_some_and(|c| c.is_lowercase());
            (a.is_lowercase() && b.is_uppercase())
                || (a.is_uppercase() && b.is_uppercase() && apres)
                || a.is_numeric() != b.is_numeric()
        };
        if !(1..lettres.len()).any(bord) {
            continue;
        }
        for (i, c) in lettres.iter().enumerate() {
            if i > 0 && bord(i) {
                out.push(' ');
            }
            out.push(*c);
        }
        out.push(' ');
    }
    out.truncate(out.trim_end().len());
    out
}

/// Les débuts de mots qu'une question cherche. Un pluriel cherche aussi le
/// singulier ; une question toute en mots vides les garde.
pub fn cherches(question: &str) -> Vec<String> {
    let tous: Vec<String> = mots(question).chain(mots(&morceaux(question))).collect();
    let mut utiles: Vec<&String> = tous.iter().filter(|m| !VIDES.contains(&&m[..])).collect();
    if utiles.is_empty() {
        utiles = tous.iter().collect();
    }
    let mut out: Vec<String> = Vec::new();
    for m in utiles {
        let long = m.chars().count() > 3;
        let singulier = m.strip_suffix(['s', 'x']).filter(|_| long);
        let m = singulier.unwrap_or(m).to_string();
        if !out.contains(&m) {
            out.push(m);
        }
    }
    out.truncate(MAX_MOTS);
    out
}

/// La requête FTS5 de ces mots : l'un ou l'autre ; un mot court se cherche
/// entier.
pub(crate) fn requete(cherches: &[String]) -> String {
    let un = |m: &String| {
        let etoile = if entier(m) { "" } else { "*" };
        format!("\"{m}\"{etoile}")
    };
    cherches.iter().map(un).collect::<Vec<_>>().join(" OR ")
}

/// Un mot trop court pour n'en chercher que le début.
fn entier(m: &str) -> bool {
    m.chars().count() < 3
}

/// Ce mot plié est-il un de ceux qu'on cherche ?
pub(crate) fn trouve(mot: &str, cherches: &[String]) -> bool {
    cherches
        .iter()
        .any(|c| mot == c || (!entier(c) && mot.starts_with(&c[..])))
}

/// Un texte contient-il tous ces mots ?
pub(crate) fn tous_dans(texte: &str, cherches: &[String]) -> bool {
    let ici: Vec<String> = mots(texte).chain(mots(&morceaux(texte))).collect();
    !cherches.is_empty()
        && cherches
            .iter()
            .all(|c| ici.iter().any(|m| trouve(m, std::slice::from_ref(c))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_cut() {
        assert_eq!(morceaux("retirerConteneur(nom)"), "retirer Conteneur");
        assert_eq!(
            morceaux("lireHTTPServeur etat2 v1b"),
            "lire HTTP Serveur etat 2 v 1 b"
        );
        assert_eq!(morceaux("un mot_simple ABC Abc"), "");
    }

    #[test]
    fn a_question_keeps_what_it_looks_for() {
        assert_eq!(
            cherches("Où est la limite de TEMPÉRATURE des moteurs ?"),
            ["limite", "temperature", "moteur"]
        );
        assert_eq!(cherches("où est-il"), ["ou", "est", "il"], "rien d'autre");
        assert_eq!(
            cherches("bus gaz"),
            ["bus", "gaz"],
            "trois lettres : entier"
        );
        assert_eq!(cherches("lireFichier"), ["lirefichier", "lire", "fichier"]);
        assert_eq!(cherches("moteur moteurs"), ["moteur"]);
        assert!(cherches(" ?! ").is_empty());
        let long: Vec<String> = (0..50).map(|i| format!("mot{i}z")).collect();
        assert_eq!(cherches(&long.join(" ")).len(), MAX_MOTS);
        assert!(VIDES.is_sorted());
    }

    #[test]
    fn accents_written_either_way_are_the_same() {
        assert_eq!(cherches("e\u{301}te\u{301}"), cherches("été"));
        assert_eq!(plier('É'), 'e');
        assert_eq!(plier('ß'), 'ß');
    }

    #[test]
    fn a_short_word_is_whole() {
        let c = |t: &[&str]| t.iter().map(|m| m.to_string()).collect::<Vec<_>>();
        assert_eq!(requete(&c(&["pc", "mot"])), "\"pc\" OR \"mot\"*");
        assert!(trouve("moteur", &c(&["mot"])) && trouve("pc", &c(&["pc"])));
        assert!(!trouve("pcb", &c(&["pc"])) && !trouve("remote", &c(&["mot"])));
        assert!(tous_dans(
            "Le retirerConteneur.rs",
            &c(&["retirer", "conteneur"])
        ));
        assert!(!tous_dans("retirer", &c(&["retirer", "conteneur"])));
        assert!(!tous_dans("retirer", &[]));
    }
}
