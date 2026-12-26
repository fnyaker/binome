//! Un projet de chaque version passée du format s'ouvre toujours : converti,
//! avec une sauvegarde faite juste avant ; un projet plus récent que Binome
//! s'ouvre en lecture seule, sans être touché. Voir `docs/sauvegardes.md`.
//!
//! Ajouter un format : copier un projet de la version en cours dans
//! `tests/formats/v<N>/` avant de changer le code.

use std::fs;
use std::path::{Path, PathBuf};

use binome_core::{ops, projets};
use binome_store::format::FORMAT_ACTUEL;
use binome_store::sauvegardes::{Depot, Raison};
use binome_store::{Store, StoreError};

struct Banc {
    _dir: tempfile::TempDir,
    projets: PathBuf,
    store: Store,
    depot: Depot,
}

fn banc() -> Banc {
    let dir = tempfile::tempdir().unwrap();
    let projets = dir.path().join("projets");
    Banc {
        store: Store::open(&projets).unwrap(),
        depot: Depot::new(dir.path().join("sauvegardes")),
        projets,
        _dir: dir,
    }
}

fn modele(version: u32) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/formats/v{version}"))
}

/// Pose le projet modèle d'une version dans le dossier des projets.
fn poser(b: &Banc, version: u32) -> String {
    let source = modele(version);
    let index: serde_json::Value =
        serde_json::from_slice(&fs::read(source.join("project.json")).unwrap()).unwrap();
    let id = index["id"].as_str().unwrap().to_string();
    fs::create_dir_all(b.projets.join(&id)).unwrap();
    for f in fs::read_dir(source).unwrap() {
        let f = f.unwrap();
        fs::copy(f.path(), b.projets.join(&id).join(f.file_name())).unwrap();
    }
    id
}

/// Change le numéro de format (et d'autres clés) dans `project.json`.
fn retoucher(b: &Banc, id: &str, f: impl FnOnce(&mut serde_json::Value)) {
    let p = b.projets.join(id).join("project.json");
    let mut v = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
    f(&mut v);
    fs::write(p, v.to_string()).unwrap();
}

#[test]
fn every_past_format_has_its_model_and_still_opens() {
    for version in 1..FORMAT_ACTUEL {
        let b = banc();
        assert!(modele(version).is_dir(), "pas de projet modèle v{version}");
        let id = poser(&b, version);
        assert_eq!(b.store.project(&id).unwrap().format, version);

        assert!(
            b.store.convertir(&id, &b.depot).unwrap(),
            "v{version} converti"
        );
        let info = b.store.project(&id).unwrap();
        assert_eq!((info.format, info.read_only), (FORMAT_ACTUEL, false));
        assert_eq!(info.name, format!("Projet de la version {version}"));
        let doc = b.store.load_doc(&id).unwrap();
        assert_eq!(ops::project_name(&doc).unwrap(), info.name);
        let texte = serde_json::to_string(&doc.get_deep_value()).unwrap();
        assert!(texte.contains("Une note d'avant"), "{texte}");
        // D'avant les modèles de projet : il ne vient d'aucun, et peut en
        // recevoir les options.
        assert_eq!(projets::recu(&doc), None);
        let modele = &projets::livres()[0];
        projets::retenir(&doc, modele, &["code".into()]).unwrap();
        assert_eq!(projets::posees(&doc, &modele.id), ["code"]);
        let journal = b.store.journal(&id).unwrap();
        let mut messages = journal.recent_messages(10).unwrap();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].text, "Bonjour d'avant");
        // Et s'écrit.
        messages[0].id = "m2".into();
        journal.add_message(&messages[0]).unwrap();

        // La sauvegarde d'avant a l'ancien format, telle quelle.
        let faites = b.depot.lister(&id);
        assert_eq!(faites.len(), 1);
        assert_eq!(
            (faites[0].raison, faites[0].format),
            (Raison::Conversion, version)
        );

        // Une seule fois.
        assert!(!b.store.convertir(&id, &b.depot).unwrap());
        assert_eq!(b.depot.lister(&id).len(), 1);
    }
}

#[test]
fn a_new_project_has_the_current_format() {
    let b = banc();
    let p = b.store.create_project("Neuf").unwrap();
    assert_eq!(p.format, FORMAT_ACTUEL);
    assert!(!b.store.convertir(&p.id, &b.depot).unwrap());
    assert!(b.depot.lister(&p.id).is_empty(), "rien à sauvegarder");
    // Le numéro n'est pas un réglage.
    let p = b.store.update_project(&p.id, |p| p.format = 1).unwrap();
    assert_eq!(p.format, FORMAT_ACTUEL);
}

#[test]
fn without_a_backup_the_project_is_not_converted() {
    let b = banc();
    let id = poser(&b, 1);
    // Le dossier des sauvegardes est un fichier : rien ne s'y écrit.
    let bouche = b.projets.parent().unwrap().join("bouche");
    fs::write(&bouche, "").unwrap();
    let e = b.store.convertir(&id, &Depot::new(&bouche)).unwrap_err();
    assert!(matches!(e, StoreError::Io(_)), "{e}");
    assert_eq!(b.store.project(&id).unwrap().format, 1);
}

#[test]
fn a_newer_project_opens_read_only_and_is_never_written() {
    let b = banc();
    let p = b.store.create_project("Du futur").unwrap();
    b.store.journal(&p.id).unwrap();
    retoucher(&b, &p.id, |v| {
        v["format"] = (FORMAT_ACTUEL + 1).into();
        // Un champ que cette version ne comprend pas.
        v["agents"] = "autrement".into();
    });
    let lire = |f: &str| fs::read(b.projets.join(&p.id).join(f)).unwrap();
    let avant = (lire("project.json"), lire("projet.loro"));

    let info = b.store.project(&p.id).unwrap();
    assert!(
        info.read_only && info.archived,
        "ses agents restent arrêtés"
    );
    assert_eq!(
        (info.name.as_str(), info.format),
        ("Du futur", FORMAT_ACTUEL + 1)
    );
    assert_eq!(b.store.list_projects().unwrap(), [info]);
    assert!(!b.store.convertir(&p.id, &b.depot).unwrap());

    let doc = b.store.load_doc(&p.id).unwrap();
    let refus = [
        b.store.save_snapshot(&p.id, &doc).unwrap_err(),
        b.store
            .update_project(&p.id, |p| p.archived = true)
            .unwrap_err(),
    ];
    for e in refus {
        assert!(matches!(e, StoreError::ReadOnly(_)), "{e}");
        assert_eq!(
            e.to_string(),
            "« Du futur » vient d'une version plus récente de Binome : il s'ouvre en lecture seule"
        );
    }
    // Le journal se lit et s'écrit en mémoire, jamais sur le disque.
    let j = b.store.journal(&p.id).unwrap();
    let n = j.recent(10).unwrap().len();
    assert_eq!(n, 1, "la création est lue");
    j.append(&binome_core::Actor::system(), "essai", b"x")
        .unwrap();
    assert_eq!(b.store.journal(&p.id).unwrap().recent(10).unwrap().len(), n);
    assert_eq!((lire("project.json"), lire("projet.loro")), avant);

    // Il se met à la corbeille et se sauvegarde comme un autre.
    b.store.trash_project(&p.id).unwrap();
}
