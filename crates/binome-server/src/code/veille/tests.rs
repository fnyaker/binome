use serde_json::{Value, json};

use super::super::banc::Banc;
use super::*;

fn message(fichiers: Option<&[&str]>, git: bool) -> Value {
    json!({ "type": "code", "fichiers": fichiers, "versions": false, "git": git, "propositions": false })
}

#[test]
fn a_batch_says_which_files_changed() {
    let b = Banc::new();
    b.poser(".gitignore", "*.log\n");
    b.poser("src/a", "");
    b.poser(".git/refs/heads/main", "");
    let r = b.code.reglages().unwrap().racines;
    let lire = |c: &[&str]| {
        let lot: Vec<PathBuf> = c
            .iter()
            .map(|c| b.p(c).components().collect::<PathBuf>())
            .collect();
        let (m, regler) = lire_lot(&r, &lot);
        (m.map(|m| json!(m)), regler)
    };
    assert_eq!(
        lire(&["src/a", "x.log", "/dossiers/Docs/n", "src/parti"]),
        (
            Some(message(
                Some(&["/dossiers/Docs/n", "src/a", "src/parti"]),
                false
            )),
            false
        )
    );
    assert_eq!(lire(&["x.log", "node_modules/a"]), (None, false));
    assert_eq!(lire(&[""]), (None, false));
    assert_eq!(lire(&["src"]), (Some(message(Some(&["src"]), false)), true));
    assert!(lire(&[".gitignore"]).1);
    for g in [
        ".git/HEAD",
        ".git/index",
        ".git/refs/heads/main",
        ".git/refs/heads/v1.2",
    ] {
        assert_eq!(lire(&[g]), (Some(message(Some(&[]), true)), false), "{g}");
    }
    for g in [
        ".git/index.lock",
        ".git/refs/heads/main.lock",
        ".git/objects/aa",
        ".git/HEADS",
    ] {
        assert_eq!(lire(&[g]), (None, false), "{g}");
    }
    assert_eq!(lire(&[".git"]), (Some(message(Some(&[]), true)), true));
    let beaucoup = |n: usize| -> Option<Value> {
        let noms: Vec<String> = (0..n).map(|i| format!("f{i}")).collect();
        let noms: Vec<&str> = noms.iter().map(String::as_str).collect();
        lire(&noms).0
    };
    let juste = beaucoup(200).unwrap();
    assert_eq!(juste["fichiers"].as_array().unwrap().len(), 200);
    assert_eq!(beaucoup(201), Some(message(None, false)));
}

#[test]
fn only_what_is_shown_is_watched() {
    let b = Banc::new();
    b.poser("src/t/a", "");
    b.poser("node_modules/m/a", "");
    b.poser(".git/refs/heads/main", "");
    b.poser(".git/objects/aa/b", "");
    b.poser("/dossiers/Docs/d/a", "");
    let r = b.code.reglages().unwrap().racines;
    let racine = b.d.path().canonicalize().unwrap();
    let noms: Vec<String> = cibles(&r, 100)
        .into_iter()
        .map(|(p, recursif)| {
            assert!(!recursif);
            p.strip_prefix(&racine).unwrap().display().to_string()
        })
        .collect();
    assert_eq!(
        noms,
        [
            "docs",
            "docs/d",
            "lus",
            "travail",
            "travail/.git",
            "travail/.git/refs/heads",
            "travail/src",
            "travail/src/t"
        ]
    );
    assert_eq!(cibles(&r, 3).len(), 3);
}

/// Attend une annonce qui convient.
async fn attendre(b: &Banc, f: impl Fn(&Value) -> bool) -> bool {
    for _ in 0..300 {
        if b.annonces().iter().any(&f) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    false
}

fn cite(m: &Value, fichier: &str) -> bool {
    m["fichiers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f == fichier)
}

#[tokio::test]
async fn the_disk_is_followed_while_a_card_exists() {
    let b = Banc::new();
    b.poser("src/a", "");
    assert!(!b.code.a_une_carte());
    b.code.carte(true);
    assert!(b.code.a_une_carte());
    let veille = |b: &Banc| verrou(&b.code.veille).as_ref().map(|v| v.cibles().len());
    for _ in 0..300 {
        if veille(&b).is_some_and(|n| n > 0) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // Le dossier est déjà mesuré : ce qui change ensuite se dira.
    for _ in 0..300 {
        if b.code.avec(|h| Ok(h.racines()?.len())).unwrap() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(b.code.avec(|h| Ok(h.connu("src/a")?.is_some())).unwrap());
    b.poser("src/a", "neuf");
    assert!(attendre(&b, |m| cite(m, "src/a")).await);
    // Un dossier qui naît est suivi à son tour.
    let avant = veille(&b);
    std::fs::create_dir(b.p("neuf")).unwrap();
    assert!(attendre(&b, |m| cite(m, "neuf")).await);
    for _ in 0..300 {
        if veille(&b) != avant {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    b.poser("neuf/f", "f");
    assert!(attendre(&b, |m| cite(m, "neuf/f")).await);
    b.code.carte(false);
    for _ in 0..300 {
        if veille(&b).is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(veille(&b), None);
    // Un projet fermé ne se surveille plus.
    b.code.carte(true);
    b.code.fermer();
    b.code.regler();
    assert_eq!(veille(&b), None);
}
