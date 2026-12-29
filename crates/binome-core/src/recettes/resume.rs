//! La sortie courte d'une recette : ce qui aide, et rien d'autre. Le journal
//! complet reste à part.

use std::collections::HashSet;
use std::sync::LazyLock;

use binome_langue::tr;
use regex::Regex;

/// Un résumé fait au plus tant de lignes et de caractères.
const LIGNES: usize = 60;
const CARACTERES: usize = 6000;
/// Une erreur prend au plus tant de lignes.
const BLOC: usize = 14;
/// Sans erreur reconnue, on montre la fin.
const FIN: usize = 30;

/// Séquences d'échappement des terminaux : couleurs, titres, curseur.
static ECHAPPEMENTS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\x1b(\[[0-9;?]*[ -/]*[@-~]|\][^\x07\x1b]*(\x07|\x1b\\)|[@-Z\\^_=>])").unwrap()
});

/// Le début d'une erreur, chez les outils courants (rustc, cargo, tsc, gcc,
/// Python, npm, Vitest, Playwright, make, go).
static ERREUR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)
        ^\s*error(\[\w+\])?:        | ^\s*\w*(Error|Exception):
        | :\s(fatal\s)?error(\sTS\d+)?: | ^\s*(FAIL|FAILED|ERROR|ERR!)\b
        | ^npm\s(ERR!|error)        | \bpanicked\sat\b
        | ^\s*(✘|×|✗)\s             | ^Traceback\s
        | ^E\s{2,}                  | ^make.*\*\*\*
        | ^---\sFAIL:               | undefined\sreference
        | \.\.\.\sFAILED$           | ^\s*\d+\)\s",
    )
    .unwrap()
});

/// Les lignes qui donnent le bilan d'une réussite.
static BILAN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\btest result:|\b\d+ (tests? )?(passed|réussis?)\b|^\s*(finished|built in|✓ built)|\bbuilt in\b|\bwarnings? (emitted|generated)")
        .unwrap()
});

/// Le texte sans couleurs, avec la dernière version des lignes réécrites
/// (barres de progression).
pub fn nettoyer(brut: &str) -> String {
    let sans = ECHAPPEMENTS.replace_all(brut, "");
    let lignes: Vec<&str> = sans
        .lines()
        .map(|l| {
            l.rsplit('\r')
                .find(|p| !p.is_empty())
                .unwrap_or("")
                .trim_end()
        })
        .collect();
    lignes.join("\n")
}

/// Ce qu'il faut retenir d'une sortie déjà nettoyée.
pub fn resumer(texte: &str, reussi: bool) -> String {
    let lignes: Vec<&str> = texte.lines().filter(|l| !l.trim().is_empty()).collect();
    if reussi {
        let bilan: Vec<&str> = lignes
            .iter()
            .copied()
            .filter(|l| BILAN.is_match(l))
            .collect();
        let source = if bilan.is_empty() { &lignes } else { &bilan };
        return borner(&source[source.len().saturating_sub(5)..], 0);
    }
    let blocs = blocs(texte);
    if blocs.is_empty() {
        let debut = lignes.len().saturating_sub(FIN);
        return borner(&lignes[debut..], debut);
    }
    let gardees: Vec<&str> = blocs.concat();
    borner(&gardees, 0)
}

/// Les erreurs, chacune une fois : de sa première ligne à la ligne vide.
fn blocs(texte: &str) -> Vec<Vec<&str>> {
    let mut vus = HashSet::new();
    let mut blocs: Vec<Vec<&str>> = Vec::new();
    let mut ouvert = false;
    for ligne in texte.lines() {
        if ligne.trim().is_empty() {
            ouvert = false;
        } else if ouvert && blocs.last().is_some_and(|b| b.len() < BLOC) {
            blocs.last_mut().expect("un bloc est ouvert").push(ligne);
        } else if ERREUR.is_match(ligne) {
            ouvert = vus.insert(ligne);
            if ouvert {
                blocs.push(vec![ligne]);
            }
        }
    }
    blocs
}

/// Tient dans les limites, et dit combien de lignes manquent ; `avant` :
/// celles déjà laissées de côté au début.
fn borner(lignes: &[&str], avant: usize) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut taille = 0;
    for l in lignes.iter().take(LIGNES) {
        let l: String = l.chars().take(400).collect();
        taille += l.chars().count() + 1;
        if taille > CARACTERES {
            break;
        }
        out.push(l);
    }
    let reste = lignes.len() - out.len();
    if avant > 0 {
        out.insert(0, tr!("… ({avant} lignes avant, dans le journal)"));
    }
    if reste > 0 {
        out.push(tr!("… ({reste} lignes de plus dans le journal)"));
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_limit_is_reached_exactly() {
        // Dix lignes de 400 caractères, retour à la ligne compris.
        let pleine = "a".repeat(399);
        let mut lignes = vec![pleine.as_str(); CARACTERES / 400];
        assert_eq!(CARACTERES % 400, 0);
        assert!(!borner(&lignes, 0).contains("lignes de plus"));
        lignes.push("b");
        assert!(borner(&lignes, 0).ends_with("… (1 lignes de plus dans le journal)"));
    }

    #[test]
    fn colors_titles_and_progress_bars_go_away() {
        assert_eq!(
            nettoyer(
                "\u{1b}[1;31merreur\u{1b}[0m  \n10 %\r50 %\r100 %\r\n\u{1b}]0;titre\u{7}fin\u{1b}[?25h\n\r\n"
            ),
            "erreur\n100 %\nfin\n"
        );
    }

    #[test]
    fn a_success_gives_its_result() {
        let s = "Compiling a\nCompiling b\n\ntest x ... ok\ntest result: ok. 3 passed; 0 failed\nautre\n";
        assert_eq!(resumer(s, true), "test result: ok. 3 passed; 0 failed");
        assert_eq!(resumer("a\nb\nc\nd\ne\nf\n\n", true), "b\nc\nd\ne\nf");
        assert_eq!(
            resumer("x\n      Tests  608 passed (608)\nfin", true),
            "      Tests  608 passed (608)"
        );
        assert_eq!(resumer("", true), "");
    }

    #[test]
    fn a_failure_gives_each_error_once() {
        let s = "   Compiling a\nerror[E0308]: types\n --> src/a.rs:1:2\n  |\n1 | x\n\nwarning: y\n\nerror[E0308]: types\n --> src/a.rs:1:2\n\nerror: could not compile `a`\n";
        assert_eq!(
            resumer(s, false),
            "error[E0308]: types\n --> src/a.rs:1:2\n  |\n1 | x\nerror: could not compile `a`"
        );
    }

    #[test]
    fn errors_of_common_tools_are_found() {
        for l in [
            "src/a.ts(1,2): error TS2304: Cannot find name",
            "a.c:3:1: error: expected",
            "a.c:3:1: fatal error: x.h",
            "TypeError: x is not a function",
            "ValueError: x",
            " FAIL  src/a.test.ts > b",
            "npm ERR! code 1",
            "npm error code 1",
            "thread 'a' panicked at src/a.rs:1:1:",
            "  ✘  1 [encre] › a",
            " × a",
            "Traceback (most recent call last):",
            "E       assert 1 == 2",
            "make: *** [Makefile:2: x] Error 1",
            "--- FAIL: TestX (0.00s)",
            "a.o: undefined reference to `x'",
            "test a::b ... FAILED",
            "  1) [encre] › a",
        ] {
            assert_eq!(resumer(&format!("bruit\n\n{l}\n\nbruit"), false), l, "{l}");
        }
        for l in ["0 errors", "no error here", "terror: x", "test a ... ok"] {
            assert_eq!(
                resumer(&format!("{l}\n\nz"), false),
                format!("{l}\nz"),
                "{l}"
            );
        }
    }

    #[test]
    fn without_a_known_error_the_end_is_shown() {
        let l = |a: usize, b: usize| {
            (a..b)
                .map(|i| format!("l{i}"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(resumer(&l(0, 30), false), l(0, 30));
        assert_eq!(
            resumer(&l(0, 32), false),
            format!("… (2 lignes avant, dans le journal)\n{}", l(2, 32))
        );
    }

    #[test]
    fn the_summary_stays_short() {
        // Une erreur sans fin prend 14 lignes ; soixante lignes en tout.
        let une = |i: usize| {
            format!(
                "error: e{i}\n{}\n",
                (0..20)
                    .map(|j| format!("  d{j}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        };
        let r = resumer(&une(0), false);
        assert_eq!(r.lines().count(), 14);
        assert!(r.ends_with("  d12"));
        let r = resumer(&(0..5).map(une).collect::<Vec<_>>().join("\n"), false);
        assert_eq!(r.lines().count(), 61);
        assert!(r.ends_with("… (10 lignes de plus dans le journal)"));
        // Les longues lignes sont coupées, le total borné.
        let long = (0..20)
            .map(|_| "é".repeat(500))
            .collect::<Vec<_>>()
            .join("\n");
        let r = resumer(&long, false);
        assert_eq!(r.lines().next().unwrap().chars().count(), 400);
        assert_eq!(r.lines().count(), 15);
        assert!(r.ends_with("… (6 lignes de plus dans le journal)"), "{r}");
        let juste = (0..60)
            .map(|i| format!("error: {i}"))
            .collect::<Vec<_>>()
            .join("\n\n");
        assert_eq!(resumer(&juste, false).lines().count(), 60);
    }
}
