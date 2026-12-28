//! Comparer deux textes et fusionner à trois, ligne à ligne.

use std::time::Duration;

use binome_langue::tr;
use serde::Serialize;
use similar::{DiffTag, TextDiff, TextMerge};

/// Un texte conçu pour être lent à comparer s'arrête là : le compte des
/// lignes est alors moins fin, jamais faux.
const DELAI: Duration = Duration::from_millis(500);
/// Autour d'un changement, dans une différence écrite.
const CONTEXTE: usize = 3;

/// Combien de lignes ajoutées et retirées.
pub(crate) fn compter(avant: &str, apres: &str) -> (u32, u32) {
    let a: Vec<&str> = avant.split_inclusive('\n').collect();
    let b: Vec<&str> = apres.split_inclusive('\n').collect();
    TextDiff::configure()
        .timeout(DELAI)
        .diff_slices(&a, &b)
        .ops()
        .iter()
        .filter(|op| op.tag() != DiffTag::Equal)
        .fold((0, 0), |(plus, moins), op| {
            (
                plus + op.new_range().len() as u32,
                moins + op.old_range().len() as u32,
            )
        })
}

/// Une fusion : le texte, et combien de conflits il montre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Fusion {
    pub(crate) texte: String,
    pub(crate) conflits: usize,
}

/// Réunit ce qui a changé de `base` à `disque` et de `base` à `voulu`. Un
/// conflit garde les deux, entre des marques.
pub(crate) fn fusionner(base: &str, disque: &str, voulu: &str, qui: &str) -> Fusion {
    fusionner_entre(base, (disque, tr!("sur le disque")), (voulu, qui))
}

/// Comme [`fusionner`], en nommant les deux côtés.
pub(crate) fn fusionner_entre(base: &str, ici: (&str, &str), la: (&str, &str)) -> Fusion {
    let mut m = TextMerge::from_lines(base, ici.0, la.0);
    m.labels("avant", ici.1, la.1);
    Fusion {
        conflits: m.conflict_count(),
        texte: m.to_string(),
    }
}

/// Combien de conflits ce texte montre encore.
pub(crate) fn marques(texte: &str) -> usize {
    let debuts = texte.lines().filter(|l| l.starts_with("<<<<<<< ")).count();
    let fins = texte.lines().filter(|l| l.starts_with(">>>>>>> ")).count();
    debuts.min(fins)
}

/// La différence écrite, comme `diff -u` sans son en-tête, `max` caractères
/// au plus.
pub(crate) fn difference(avant: &str, apres: &str, max: usize) -> String {
    let d = TextDiff::configure()
        .timeout(DELAI)
        .diff_lines(avant, apres);
    let tout = d
        .unified_diff()
        .context_radius(CONTEXTE)
        .missing_newline_hint(false)
        .to_string();
    match tout.char_indices().nth(max) {
        Some((fin, _)) => format!("{}\n…", &tout[..fin]),
        None => tout,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_counted() {
        assert_eq!(compter("", ""), (0, 0));
        assert_eq!(compter("a\nb\n", "a\nb\n"), (0, 0));
        assert_eq!(compter("", "a\nb"), (2, 0));
        assert_eq!(compter("a\nb\nc\n", ""), (0, 3));
        assert_eq!(compter("a\nb\nc\n", "a\nX\nY\nc\n"), (2, 1));
        assert_eq!(compter("a", "a\n"), (1, 1));
    }

    #[test]
    fn separate_changes_are_merged() {
        let f = fusionner(
            "1\n2\n3\n4\n5\n",
            "un\n2\n3\n4\n5\n",
            "1\n2\n3\n4\ncinq\n",
            "toi",
        );
        assert_eq!(f.texte, "un\n2\n3\n4\ncinq\n");
        assert_eq!(f.conflits, 0);
        // Le même changement des deux côtés n'est pas un conflit.
        assert_eq!(fusionner("a\n", "b\n", "b\n", "toi").conflits, 0);
    }

    #[test]
    fn a_conflict_shows_both_sides() {
        let f = fusionner("a\nb\nc\n", "a\nX\nc\n", "a\nY\nc\n", "ta version");
        assert_eq!(f.conflits, 1);
        assert_eq!(
            f.texte,
            "a\n<<<<<<< sur le disque\nX\n=======\nY\n>>>>>>> ta version\nc\n"
        );
        assert_eq!(fusionner("", "X", "Y", "t").conflits, 1, "deux créations");
        assert_eq!(marques(&f.texte), 1);
        assert_eq!(
            marques("<<<<<<< a\n<<<<<<< b\n>>>>>>> c\n x >>>>>>> d\n"),
            1
        );
        assert_eq!(marques(">>>>>>> c\n"), 0);
    }

    #[test]
    fn a_written_difference_is_short() {
        let avant = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
        let d = difference(avant, &avant.replace("5\n", "cinq\n"), 1000);
        assert_eq!(d, "@@ -2,7 +2,7 @@\n 2\n 3\n 4\n-5\n+cinq\n 6\n 7\n 8\n");
        assert_eq!(difference("", "ééé", 100).lines().last(), Some("+ééé"));
        assert_eq!(difference(avant, "", 4), "@@ -\n…");
        let juste = difference("", "é", 1000);
        assert_eq!(difference("", "é", juste.chars().count()), juste);
    }
}
