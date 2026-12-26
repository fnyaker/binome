use binome_store::ExtraFolder;

use super::*;
use crate::chat::{Place, Resources};

fn cle(travail: &Path, conteneur: bool) -> SessionKey {
    let dossier = |nom: &str, chemin: &str, problem: Option<&str>| Checked {
        folder: ExtraFolder {
            path: chemin.into(),
            name: nom.into(),
            write: true,
        },
        problem: problem.map(String::from),
    };
    SessionKey {
        harness: String::new(),
        model: None,
        effort: None,
        container: conteneur.then(|| binome_agents::container::Runtime {
            kind: binome_agents::container::RuntimeKind::Podman,
            path: "podman".into(),
        }),
        place: Place {
            lecture: false,
            copie: None,
            retires: Vec::new(),
            workdir: travail.to_path_buf(),
            folders: vec![
                dossier("Docs", "/pc/docs", None),
                dossier("Dedans", "/pc/docs/dedans", None),
                dossier("Parti", "/pc/parti", Some("introuvable")),
            ],
        },
        resources: Resources::default(),
        filtered: false,
        secrets: 0,
        mcp: 0,
    }
}

#[test]
fn a_cited_file_takes_its_project_path() {
    let d = tempfile::tempdir().unwrap();
    let reel = d.path().canonicalize().unwrap().join("reel");
    std::fs::create_dir(&reel).unwrap();
    let lien = d.path().join("lien");
    std::os::unix::fs::symlink(&reel, &lien).unwrap();
    let pc = cle(&lien, false);
    let dit = |c: &SessionKey, b: &str| chemin_de_projet(c, b);
    let s = |t: &str| Some(t.to_string());
    assert_eq!(dit(&pc, "src/./a.rs"), s("src/a.rs"));
    assert_eq!(dit(&pc, &format!("{}/a", lien.display())), s("a"));
    assert_eq!(dit(&pc, &format!("{}/a", reel.display())), s("a"));
    assert_eq!(dit(&pc, "/pc/docs/n.md"), s("/dossiers/Docs/n.md"));
    assert_eq!(dit(&pc, "/pc/docs/dedans/n"), s("/dossiers/Dedans/n"));
    for dehors in [
        "/pc/parti/a",
        "/etc/passwd",
        "/projet/a",
        "../a",
        "/pc/docs",
    ] {
        assert_eq!(dit(&pc, dehors), None, "{dehors}");
    }
    let c = cle(&lien, true);
    assert_eq!(dit(&c, "/projet/a"), s("a"));
    assert_eq!(dit(&c, "/dossiers/Docs/a"), s("/dossiers/Docs/a"));
    assert_eq!(dit(&c, "/tmp/a"), None);
    let bruts = ["a", "/etc/x", "./a", "b"].map(String::from);
    assert_eq!(traduire(&pc, &bruts), ["a", "b"]);
}

#[test]
fn only_a_tool_that_writes_makes_a_file_its_own() {
    for c in ["read", "search", "think", "fetch"] {
        assert!(!peut_ecrire(Some(c)), "{c}");
    }
    for c in [Some("edit"), Some("execute"), None] {
        assert!(peut_ecrire(c), "{c:?}");
    }
}
