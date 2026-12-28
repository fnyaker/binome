//! Classer des fiches selon une demande (docs/methodes.md § 3) : la proximité
//! de sens, et un bonus quand la demande emploie les mots d'une fiche.

use std::collections::{HashMap, HashSet};

use crate::mots::mots;
use crate::sens::Vecteur;

/// Ce que valent au plus les mots, à côté du sens.
const BONUS: f64 = 0.1;
/// Le score de mots qui donne tout le bonus.
const PLEIN: f64 = 6.0;
/// Une expression compte autant de mots au plus.
const MAX_EXPRESSION: usize = 4;

/// Une fiche à classer.
pub struct Candidat<'a> {
    /// Les mots et bouts de phrases qui l'appellent.
    pub mots: &'a [String],
    pub vecteur: Option<&'a Vecteur>,
}

/// Le début d'un mot, sans sa terminaison : « expliquer » et « explique » se
/// retrouvent.
fn racine(mot: &str) -> String {
    let n = mot.chars().count();
    if n <= 4 {
        return mot.trim_end_matches(['s', 'x']).to_string();
    }
    mot.chars().take((n - 2).clamp(4, 6)).collect()
}

fn racines(texte: &str) -> Vec<String> {
    mots(texte).map(|m| racine(&m)).collect()
}

/// Le score de chaque fiche par les mots : une expression rare parmi les
/// fiches, ou longue, compte plus.
fn par_les_mots(question: &str, candidats: &[Candidat]) -> Vec<f64> {
    let mut index: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, c) in candidats.iter().enumerate() {
        let cles: HashSet<String> = c.mots.iter().map(|e| racines(e).join(" ")).collect();
        for cle in cles.into_iter().filter(|c| !c.is_empty()) {
            index.entry(cle).or_default().push(i);
        }
    }
    let demande = racines(question);
    let mut scores = vec![0.0; candidats.len()];
    for debut in 0..demande.len() {
        for n in 1..=MAX_EXPRESSION.min(demande.len() - debut) {
            let Some(qui) = index.get(&demande[debut..debut + n].join(" ")) else {
                continue;
            };
            let poids = (1.0 + candidats.len() as f64 / qui.len() as f64).ln() * n as f64;
            for i in qui {
                scores[*i] += poids;
            }
        }
    }
    scores
}

/// Les fiches de la plus proche à la plus lointaine, par leur place dans
/// `candidats`. Une fiche sans sens connu, sans aucun mot commun, n'y est pas.
pub fn classer(question: &str, sens: Option<&Vecteur>, candidats: &[Candidat]) -> Vec<usize> {
    let mots = par_les_mots(question, candidats);
    let mut notes: Vec<(usize, f64)> = candidats
        .iter()
        .zip(mots)
        .enumerate()
        .filter_map(|(i, (c, mots))| {
            let proche = sens.zip(c.vecteur).map(|(a, b)| f64::from(a.cosinus(b)));
            (proche.is_some() || mots > 0.0)
                .then(|| (i, proche.unwrap_or(0.0) + BONUS * (mots / PLEIN).min(1.0)))
        })
        .collect();
    notes.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    notes.into_iter().map(|(i, _)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sens::tests::vers;

    fn listes(l: &[&str]) -> Vec<Vec<String>> {
        let une = |t: &&str| t.split(',').map(|m| m.trim().to_string()).collect();
        l.iter().map(une).collect()
    }

    fn sans_sens(question: &str, l: &[&str]) -> Vec<usize> {
        let l = listes(l);
        let c: Vec<Candidat> = l
            .iter()
            .map(|mots| Candidat {
                mots,
                vecteur: None,
            })
            .collect();
        classer(question, None, &c)
    }

    #[test]
    fn words_find_the_sheet_whatever_their_ending() {
        let l = ["expliquer, c'est quoi", "bug, ça plante", "test"];
        assert_eq!(sans_sens("Explique-moi ce théorème", &l), [0]);
        assert_eq!(sans_sens("C’EST QUOI une dérivée ?", &l), [0]);
        assert_eq!(sans_sens("tout plantait, ça plante encore", &l), [1]);
        assert_eq!(sans_sens("écris des tests", &l), [2]);
        assert_eq!(sans_sens("bonjour", &l), [] as [usize; 0]);
        assert_eq!(sans_sens("", &l), [] as [usize; 0]);
        assert_eq!(sans_sens("x", &[]), [] as [usize; 0]);
    }

    #[test]
    fn a_rare_or_long_expression_weighs_more() {
        // « page » est à trois fiches, « lent » à une seule.
        let l = ["page", "page", "page, lent"];
        assert_eq!(sans_sens("page", &l), [0, 1, 2]);
        assert_eq!(sans_sens("page lent", &l), [2, 0, 1]);
        let l = ["bouton, menu", "mise en page"];
        assert_eq!(sans_sens("menu, puis mise en page", &l), [1, 0]);
        // Une expression au-delà de quatre mots ne se retrouve pas.
        assert_eq!(sans_sens("a b c d e", &["a b c d e"]), [] as [usize; 0]);
        assert_eq!(sans_sens("a b c d e", &["b c d e"]), [0]);
        // Un mot écrit deux fois dans une fiche n'y compte qu'une.
        assert_eq!(sans_sens("menu", &["menu, menus", "menu"]), [0, 1]);
    }

    #[test]
    fn the_score_counts_words_and_rarity() {
        let l = listes(&["page", "page", "page, mise en page"]);
        let c = |mots| Candidat {
            mots,
            vecteur: None,
        };
        let c: Vec<Candidat> = l.iter().map(|m| c(m)).collect();
        let s = par_les_mots("mise en page", &c);
        // « page » chez les trois : ln 2 ; l'expression chez une : 3 × ln 4.
        let (commun, rare) = (2f64.ln(), 3.0 * 4f64.ln());
        for (vu, voulu) in s.iter().zip([commun, commun, commun + rare]) {
            assert!((vu - voulu).abs() < 1e-9, "{s:?}");
        }
    }

    #[test]
    fn short_words_only_lose_their_plural() {
        assert_eq!(racine("cours"), "cour");
        assert_eq!(racine("jeux"), "jeu");
        assert_eq!(racine("test"), "test");
        assert_eq!(racine("expliquer"), "expliq");
        assert_eq!(racine("explique"), "expliq");
        assert_eq!(racine("tests"), "test");
    }

    #[test]
    fn sense_leads_and_words_break_close_calls() {
        let l = listes(&["", "bouton", ""]);
        let (q, loin) = (vers(0, 1, 0.0), vers(1, 0, 0.0));
        let (pres, presque) = (vers(0, 1, 0.05), vers(0, 1, 0.1));
        let classe = |question: &str, v: [Option<&Vecteur>; 3]| {
            let c: Vec<Candidat> = l
                .iter()
                .zip(v)
                .map(|(mots, vecteur)| Candidat { mots, vecteur })
                .collect();
            classer(question, Some(&q), &c)
        };
        let v = [Some(&pres), Some(&presque), Some(&loin)];
        assert_eq!(classe("rien", v), [0, 1, 2]);
        assert_eq!(classe("un bouton", v), [1, 0, 2]);
        // Les mots ne rattrapent pas une fiche qui parle d'autre chose.
        let v = [Some(&pres), Some(&loin), Some(&loin)];
        assert_eq!(
            classe("bouton bouton bouton bouton bouton bouton", v),
            [0, 1, 2]
        );
        let v = [Some(&loin), Some(&loin), Some(&q)];
        assert_eq!(
            classe("bouton bouton bouton bouton bouton bouton", v),
            [2, 1, 0]
        );
        // Une fiche dont le sens n'est pas encore calculé attend ses mots.
        assert_eq!(classe("un bouton", [None, None, Some(&presque)]), [2, 1]);
    }
}
