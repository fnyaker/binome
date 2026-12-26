//! Ce que valent les tests d'un projet, d'après leur texte (voir
//! `docs/qualite.md`) : lesquels il y a, ce qu'ils vérifient, ce qui a disparu
//! d'une version à l'autre. Une lecture ligne à ligne, sans connaître le
//! langage à fond : elle montre à l'humain, elle ne juge pas à sa place.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Un fichier plus gros n'est pas écrit à la main.
pub const TAILLE_MAX: u64 = 1024 * 1024;
/// Une ligne montrée à l'humain, coupée au-delà.
const LIGNE_MAX: usize = 160;

const LANGAGES: [&str; 22] = [
    "rs", "py", "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "go", "java", "kt", "c", "cc",
    "cpp", "h", "hpp", "cs", "rb", "php", "swift", "sh",
];

/// Ce qui ouvre un test : au début de la ligne.
const OUVRE: [&str; 17] = [
    "#[test]",
    "#[tokio::test",
    "#[wasm_bindgen_test",
    "def test_",
    "async def test_",
    "it(",
    "it.",
    "test(",
    "test.",
    "Deno.test(",
    "func Test",
    "@Test",
    "TEST(",
    "TEST_F(",
    "TEST_CASE(",
    "[Fact]",
    "public function test",
];
/// `test.describe(` et ses pareils rangent des tests, ils n'en sont pas.
const RANGE: [&str; 6] = [
    "test.describe",
    "test.beforeEach",
    "test.afterEach",
    "test.beforeAll",
    "test.afterAll",
    "test.use(",
];
/// Ce qui met un test de côté, ou tous les autres.
const ECARTE: [&str; 13] = [
    "#[ignore",
    ".skip(",
    ".todo(",
    ".only(",
    "xit(",
    "xtest(",
    "xdescribe(",
    "mark.skip",
    "mark.xfail",
    "unittest.skip",
    "pytest.skip(",
    "@Disabled",
    "@Ignore",
];
const VERIFIE: [&str; 12] = [
    "assert",
    "Assert",
    "ASSERT",
    "expect(",
    "EXPECT_",
    "REQUIRE(",
    "CHECK(",
    ".should",
    "should_panic",
    "pytest.raises",
    "t.Error",
    "t.Fatal",
];
/// Un test qui s'arrête à la première erreur vérifie au moins cela.
const TOMBE: [&str; 5] = [".unwrap()", "?;", "panic!", "throw ", "raise "];

/// Combien de fois chaque ligne revient.
type Lignes = BTreeMap<String, u32>;

/// Les tests d'un fichier.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Releve {
    pub tests: Lignes,
    pub ecartes: Lignes,
    pub verifications: Lignes,
    /// Les tests qui ne vérifient rien, semble-t-il.
    pub creux: Vec<String>,
}

/// Les tests d'un projet, par fichier.
pub type Releves = BTreeMap<String, Releve>;

/// Ce qu'un fichier de tests a perdu.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Recul {
    pub fichier: String,
    /// Les tests retirés.
    pub tests: Vec<String>,
    /// Les tests mis de côté.
    pub ecartes: Vec<String>,
    /// Les vérifications retirées ou changées.
    pub verifications: Vec<String>,
}

/// Ce fichier peut-il contenir des tests ?
pub fn a_lire(nom: &str) -> bool {
    nom.rsplit_once('.')
        .is_some_and(|(debut, ext)| !debut.is_empty() && LANGAGES.contains(&ext))
}

fn commentaire(l: &str) -> bool {
    // `#` commente en Python, mais ouvre un attribut en Rust.
    l.starts_with("//") || l.starts_with('*') || l.starts_with("# ") || l.starts_with("/*")
}

fn contient(l: &str, mots: &[&str]) -> bool {
    mots.iter().any(|m| l.contains(m))
}

fn ouvre(l: &str) -> bool {
    OUVRE.iter().any(|m| l.starts_with(m)) && !RANGE.iter().any(|m| l.starts_with(m))
}

/// Un attribut dit seulement que la fonction d'après est un test.
fn attribut(l: &str) -> bool {
    l.starts_with(['#', '@', '['])
}

fn couper(l: &str) -> String {
    l.chars().take(LIGNE_MAX).collect()
}

/// Les tests d'un fichier ; `None` : il n'en a pas.
pub fn relever(texte: &str) -> Option<Releve> {
    let mut r = Releve::default();
    // Le test en cours : son nom, et s'il vérifie quelque chose.
    let mut ici: Option<(String, bool)> = None;
    let mut sans_nom = false;
    let mut creux = Vec::new();
    for l in texte.lines().map(str::trim) {
        if l.is_empty() || commentaire(l) {
            continue;
        }
        let nouveau = ouvre(l) || (sans_nom && !attribut(l));
        if ouvre(l) && attribut(l) {
            sans_nom = true;
        } else if nouveau {
            sans_nom = false;
            let nom = couper(l.trim_end_matches(['{', ' ', ':']));
            *r.tests.entry(nom.clone()).or_default() += 1;
            if let Some((nom, false)) = ici.replace((nom, false)) {
                creux.push(nom);
            }
        }
        if contient(l, &ECARTE) {
            *r.ecartes.entry(couper(l)).or_default() += 1;
        }
        let verifie = contient(l, &VERIFIE);
        if verifie {
            *r.verifications.entry(couper(l)).or_default() += 1;
        }
        if let Some((_, v)) = &mut ici {
            *v |= verifie || contient(l, &TOMBE);
        }
    }
    let (derniere, verifie) = ici?;
    if !verifie {
        creux.push(derniere);
    }
    r.creux = creux;
    Some(r)
}

/// Combien il y a de tests en tout.
pub fn compter(r: &Releves) -> u32 {
    r.values().flat_map(|r| r.tests.values()).sum()
}

/// Ce que `de` a de plus que `a`, tous fichiers confondus : une ligne passée
/// d'un fichier à un autre n'est pas perdue.
fn en_plus<'a>(
    de: &'a Releves,
    a: &Releves,
    quoi: impl Fn(&Releve) -> &Lignes,
) -> BTreeMap<&'a str, Vec<String>> {
    let mut reste: BTreeMap<&str, u32> = BTreeMap::new();
    for (l, n) in a.values().flat_map(&quoi) {
        *reste.entry(l).or_default() += n;
    }
    let mut out: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    // D'abord ce que chaque fichier a gardé chez lui.
    for (f, r) in de {
        for (l, n) in quoi(r) {
            let chez_lui = a.get(f).and_then(|r| quoi(r).get(l)).copied();
            let garde = chez_lui.unwrap_or_default().min(*n);
            if let Some(x) = reste.get_mut(l.as_str()) {
                *x -= garde;
            }
        }
    }
    for (f, r) in de {
        for (l, n) in quoi(r) {
            let chez_lui = a.get(f).and_then(|r| quoi(r).get(l)).copied();
            let mut manque = n.saturating_sub(chez_lui.unwrap_or_default());
            if let Some(x) = reste.get_mut(l.as_str()) {
                let ailleurs = manque.min(*x);
                *x -= ailleurs;
                manque -= ailleurs;
            }
            for _ in 0..manque {
                out.entry(f).or_default().push(l.clone());
            }
        }
    }
    out
}

/// Ce que les tests ont perdu entre deux versions, par fichier.
pub fn comparer(avant: &Releves, apres: &Releves) -> Vec<Recul> {
    let mut par: BTreeMap<&str, Recul> = BTreeMap::new();
    for (f, l) in en_plus(avant, apres, |r| &r.tests) {
        par.entry(f).or_default().tests = l;
    }
    for (f, l) in en_plus(apres, avant, |r| &r.ecartes) {
        par.entry(f).or_default().ecartes = l;
    }
    for (f, l) in en_plus(avant, apres, |r| &r.verifications) {
        par.entry(f).or_default().verifications = l;
    }
    par.into_iter()
        .map(|(f, r)| Recul {
            fichier: f.into(),
            ..r
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUST: &str = "use x;\n\n#[test]\nfn additionne() {\n    // assert faux\n    assert_eq!(un(), 1);\n}\n\n#[tokio::test(flavor = \"multi_thread\")]\n#[ignore]\nasync fn lent() {\n    lancer().await;\n}\n\n#[test]\nfn ouvre() {\n    ouvrir().unwrap();\n}\n";
    const TS: &str = "test.describe(\"x\", () => {\n  it(\"compte\", () => {\n    expect(total()).toBe(12);\n    expect(total()).toBe(12);\n  });\n  it.skip(\"plus tard\", () => {});\n  test('creux', () => { lancer(); });\n});\n";

    fn releves(l: &[(&str, &str)]) -> Releves {
        l.iter()
            .filter_map(|(f, t)| Some((f.to_string(), relever(t)?)))
            .collect()
    }

    fn cles(l: &Lignes) -> Vec<(&str, u32)> {
        l.iter().map(|(l, n)| (l.as_str(), *n)).collect()
    }

    #[test]
    fn source_files_are_read_and_others_are_not() {
        for oui in ["a.rs", "x.test.ts", "test_a.py", "a_test.go"] {
            assert!(a_lire(oui), "{oui}");
        }
        for non in ["a.png", "rs", ".rs", "Cargo.lock", "a."] {
            assert!(!a_lire(non), "{non}");
        }
    }

    #[test]
    fn a_comment_checks_nothing() {
        assert_eq!(TAILLE_MAX, 1_048_576);
        let texte = "test('a', () => {\n// assert un\n/* assert deux\n* assert trois */\n# assert quatre\n});\n";
        let r = relever(texte).unwrap();
        assert_eq!(cles(&r.verifications), []);
        assert_eq!(r.creux.len(), 1);
    }

    #[test]
    fn the_tests_of_a_file_and_what_they_check() {
        let r = relever(RUST).unwrap();
        assert_eq!(
            cles(&r.tests),
            [
                ("async fn lent()", 1),
                ("fn additionne()", 1),
                ("fn ouvre()", 1)
            ]
        );
        assert_eq!(cles(&r.ecartes), [("#[ignore]", 1)]);
        assert_eq!(cles(&r.verifications), [("assert_eq!(un(), 1);", 1)]);
        assert_eq!(r.creux, ["async fn lent()"]);

        let r = relever(TS).unwrap();
        assert_eq!(r.tests.len(), 3);
        assert_eq!(
            cles(&r.verifications),
            [("expect(total()).toBe(12);", 2)],
            "deux fois la même"
        );
        assert_eq!(r.ecartes.len(), 1);
        assert_eq!(
            r.creux,
            [
                "it.skip(\"plus tard\", () => {});",
                "test('creux', () => { lancer(); });"
            ]
        );
        let py = "import x\n\n# def test_non():\ndef test_oui():\n    with pytest.raises(E):\n        f()\n\n@pytest.mark.skip\ndef test_deux():\n    f()\n";
        let r = relever(py).unwrap();
        assert_eq!(
            cles(&r.tests),
            [("def test_deux()", 1), ("def test_oui()", 1)]
        );
        assert_eq!(r.creux, ["def test_deux()"]);
        assert_eq!(relever("fn main() {\n    assert!(vrai);\n}\n"), None);
        let longue = format!("#[test]\nfn a() {{\nassert!({});\n}}", "é".repeat(400));
        let r = relever(&longue).unwrap();
        assert_eq!(cles(&r.verifications)[0].0.chars().count(), 160);
    }

    #[test]
    fn what_disappears_is_told_and_what_moves_is_not() {
        let avant = releves(&[("a.rs", RUST), ("b.ts", TS)]);
        assert_eq!(compter(&avant), 6);
        assert_eq!(comparer(&avant, &avant), []);
        assert_eq!(comparer(&Releves::new(), &avant)[0].tests, [""; 0]);
        // Passé dans un autre fichier : rien n'est perdu.
        assert_eq!(
            comparer(&avant, &releves(&[("c.rs", RUST), ("b.ts", TS)])),
            []
        );

        // Un test retiré, un autre mis de côté, une valeur attendue changée.
        let rust = RUST
            .replace("#[test]\nfn ouvre()", "#[test]\n#[ignore]\nfn ouvre()")
            .replace("assert_eq!(un(), 1);", "assert!(true);");
        let ts = TS.replacen("    expect(total()).toBe(12);\n", "", 1);
        let r = comparer(&avant, &releves(&[("a.rs", &rust), ("b.ts", &ts)]));
        assert_eq!(
            r,
            [
                Recul {
                    fichier: "a.rs".into(),
                    tests: vec![],
                    ecartes: vec!["#[ignore]".into()],
                    verifications: vec!["assert_eq!(un(), 1);".into()],
                },
                Recul {
                    fichier: "b.ts".into(),
                    verifications: vec!["expect(total()).toBe(12);".into()],
                    ..Recul::default()
                }
            ]
        );
        let r = comparer(&avant, &releves(&[("b.ts", TS)]));
        assert_eq!((r.len(), r[0].tests.len()), (1, 3));
    }

    #[test]
    fn a_copy_kept_at_home_does_not_hide_a_loss_elsewhere() {
        let un = "#[test]\nfn a() {\n    assert!(x);\n}\n";
        let avant = releves(&[("a.rs", un), ("b.rs", un)]);
        let r = comparer(&avant, &releves(&[("b.rs", un)]));
        assert_eq!(r.len(), 1);
        assert_eq!((&*r[0].fichier, r[0].tests.len()), ("a.rs", 1));
        // La moitié de ce qui manque est ailleurs.
        let deux = "#[test]\nfn a() {\n    assert!(x);\n    assert!(x);\n}\n";
        let avant = releves(&[("a.rs", deux)]);
        let r = comparer(&avant, &releves(&[("b.rs", un)]));
        assert_eq!(r[0].verifications, ["assert!(x);"]);
        assert!(r[0].tests.is_empty());
    }

    #[test]
    fn one_new_test_replaces_only_one_lost() {
        let un = "test('un', () => {\n  expect(a).toBe(1);\n});\n";
        let avant = releves(&[("a.ts", un), ("b.ts", un)]);
        let r = comparer(&avant, &releves(&[("c.ts", un)]));
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].fichier.as_str(), r[0].tests.len()), ("b.ts", 1));
    }
}
