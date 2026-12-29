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
        options: Default::default(),
        container: conteneur.then(|| {
            binome_agents::container::Runtime::new(
                binome_agents::container::RuntimeKind::Podman,
                "podman".into(),
            )
        }),
        place: Place {
            lecture: false,
            copie: None,
            partage: None,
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
        nested: false,
        machine: Default::default(),
        maitre: false,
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

/// Le journal d'audit voit aussi ce que la carte Code écarte : hors du projet,
/// dans la copie de travail, dans un outil qui échoue ou ne finit pas.
#[test]
fn every_cited_file_is_noted_once_for_the_audit_log() {
    let outil = |id: &str, status, categorie: Option<&str>, files: &[&str]| {
        Event::Activity(Activity::Tool {
            id: id.into(),
            title: "Outil".into(),
            status,
            category: categorie.map(String::from),
            detail: None,
            files: files.iter().map(|f| f.to_string()).collect(),
            at: 0,
        })
    };
    let note = |n: &str, t: &str, f: &'static str| (n.to_string(), t.to_string(), f);
    let mut k = cle(Path::new("/pc/travail"), false);
    let mut t = Touches::default();
    use ToolStatus::*;
    let edit = Some("edit");
    let debut = outil("1", InProgress, edit, &["a", "/etc/x"]);
    assert_eq!(t.suivre(&debut, &k), []);
    let fin = outil("1", Completed, edit, &["a", "/etc/x", "/pc/travail/a"]);
    let vu = [
        note("a", "Outil", "modifié"),
        note("/etc/x", "Outil", "modifié"),
    ];
    assert_eq!(t.suivre(&fin, &k), vu);
    assert_eq!(t.suivre(&fin, &k), [], "une seule fois");
    for (id, status, categorie, fait) in [
        ("2", Completed, Some("read"), "lu"),
        ("3", Completed, Some("delete"), "supprimé"),
        ("4", Completed, Some("move"), "déplacé"),
        ("5", Completed, None, "cité"),
        ("6", Failed, edit, "échoué"),
    ] {
        let vu = t.suivre(&outil(id, status, categorie, &["b"]), &k);
        assert_eq!(vu, [note("b", "Outil", fait)]);
    }
    assert_eq!(t.suivre(&Event::Text("a".into()), &k), []);
    k.place.copie = Some("copie".into());
    let copie = "Outil (dans sa copie de travail)";
    let vu = t.suivre(&outil("7", Completed, edit, &["c"]), &k);
    assert_eq!(vu, [note("c", copie, "modifié")]);
    t.suivre(&outil("8", InProgress, edit, &["d"]), &k);
    assert_eq!(t.finir(), [note("d", copie, "sans fin connue")]);
}
