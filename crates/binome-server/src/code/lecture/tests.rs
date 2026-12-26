use std::os::unix::fs::symlink;

use super::super::banc::{Banc, refus};
use super::*;

fn noms(l: &Liste) -> Vec<(&str, &str, bool)> {
    l.entrees
        .iter()
        .map(|e| (e.nom.as_str(), e.chemin.as_str(), e.ecriture))
        .collect()
}

#[test]
fn the_root_lists_the_shared_folders_too() {
    let b = Banc::new();
    b.poser("src/a.rs", "");
    b.poser("/dossiers/Docs/n/m.md", "");
    b.poser("/dossiers/Lus/l.md", "");
    let racine = b.code.lister("").unwrap();
    assert_eq!(
        noms(&racine),
        [
            ("src", "src", true),
            ("Docs", "/dossiers/Docs", true),
            ("Lus", "/dossiers/Lus", false)
        ]
    );
    let d = &racine.entrees[1];
    assert_eq!((d.dossier, d.taille, d.sorte), (true, 0, None));
    assert!(!racine.tronque);
    assert_eq!(
        noms(&b.code.lister("src").unwrap()),
        [("a.rs", "src/a.rs", true)]
    );
    assert_eq!(noms(&b.code.lister("/projet/").unwrap()).len(), 3);
    assert_eq!(
        noms(&b.code.lister("/dossiers/Docs").unwrap()),
        [("n", "/dossiers/Docs/n", true)]
    );
    assert_eq!(
        noms(&b.code.lister("/dossiers/Docs/n/").unwrap()),
        [("m.md", "/dossiers/Docs/n/m.md", true)]
    );
    assert_eq!(
        noms(&b.code.lister("/dossiers/Lus").unwrap()),
        [("l.md", "/dossiers/Lus/l.md", false)]
    );
    assert_eq!(refus(b.code.lister("rien")).0, 404);
    assert_eq!(refus(b.code.lister("/dossiers/Autre")).0, 403);
    assert_eq!(refus(b.code.lister(".git")).0, 403);
    b.regler(|e| e.refus = Some("archivé".into()));
    let racine = b.code.lister("").unwrap();
    assert!(racine.entrees.iter().all(|e| !e.ecriture));
}

#[test]
fn a_file_says_what_it_is() {
    let b = Banc::new();
    b.poser("a.rs", "a\n");
    b.poser("b.png", "p");
    b.poser("c.svg", "<svg/>");
    b.poser("d.bin", b"\0");
    b.poser("latin", [&[b'a'; 9000][..], &[0xe9]].concat());
    b.poser("e.txt", "a".repeat(1024 * 1024));
    b.poser("f.txt", "a".repeat(1024 * 1024 + 1));
    b.poser("g.txt", vec![b'a'; MAX_OBJET as usize + 1]);
    b.poser("/dossiers/Lus/l", "l");
    let f = b.code.fichier("a.rs").unwrap();
    assert_eq!(
        f,
        Fichier {
            chemin: "a.rs".into(),
            texte: Some("a\n".into()),
            empreinte: empreinte(b"a\n"),
            ecriture: true,
            sorte: Some(Sorte::Texte),
            dernier: None,
        }
    );
    let vu = |c: &str| {
        let f = b.code.fichier(c).unwrap();
        (f.sorte.unwrap(), f.texte.map(|t| t.len()))
    };
    assert_eq!(vu("b.png"), (Sorte::Image, Some(1)));
    assert_eq!(vu("c.svg"), (Sorte::Image, Some(6)));
    assert_eq!(vu("d.bin"), (Sorte::Binaire, None));
    assert_eq!(vu("latin"), (Sorte::Binaire, None));
    assert_eq!(vu("e.txt"), (Sorte::Texte, Some(1024 * 1024)));
    assert_eq!(vu("f.txt"), (Sorte::Gros, None));
    assert_eq!(vu("g.txt"), (Sorte::Gros, None));
    let f = b.code.fichier("f.txt").unwrap();
    assert_eq!(f.empreinte, empreinte(&vec![b'a'; 1024 * 1024 + 1]));
    let g = b.code.fichier("g.txt").unwrap();
    assert!(g.empreinte.starts_with("gros-5242881-"));
    assert!(!b.code.fichier("/dossiers/Lus/l").unwrap().ecriture);
    b.enregistrer("a.rs", "b\n", "Zoé");
    let f = b.code.fichier("/projet/a.rs").unwrap();
    assert_eq!(f.chemin, "a.rs");
    assert_eq!(f.dernier, Some(Auteur::humain("Zoé")));
    assert_eq!(refus(b.code.fichier("rien")).0, 404);
    assert_eq!(refus(b.code.fichier("a.rs/b")).0, 404);
    std::fs::create_dir(b.p("d")).unwrap();
    assert_eq!(refus(b.code.fichier("d")).0, 400);
}

#[test]
fn a_file_opens_during_a_long_measure() {
    let b = Banc::new();
    b.enregistrer("a", "a\n", "Z");
    assert!(b.code.fichier("a").unwrap().dernier.is_some());
    let garde = b.code.historique.lock().unwrap();
    assert!(b.code.occupe());
    let f = b.code.fichier("a").unwrap();
    assert_eq!((f.texte.as_deref(), f.dernier), (Some("a\n"), None));
    drop(garde);
    assert!(!b.code.occupe());
}

#[test]
fn an_image_is_served_with_its_type() {
    let b = Banc::new();
    b.poser("b.PNG", "p");
    b.poser("c.svg", "<svg/>");
    b.poser("a.html", "<script>");
    b.poser("g.png", vec![0; MAX_OBJET as usize + 1]);
    assert_eq!(b.code.image("b.PNG").unwrap(), ("image/png", b"p".to_vec()));
    assert_eq!(b.code.image("c.svg").unwrap().0, "image/svg+xml");
    assert_eq!(refus(b.code.image("a.html")).0, 400);
    assert_eq!(refus(b.code.image("g.png")).0, 413);
    assert_eq!(refus(b.code.image("rien.png")).0, 404);
}

#[test]
fn a_path_resolves_inside_its_root() {
    let d = tempfile::tempdir().unwrap();
    let racine = d.path().canonicalize().unwrap();
    std::fs::create_dir_all(racine.join("a/b")).unwrap();
    symlink("a/b", racine.join("l")).unwrap();
    symlink("..", racine.join("a/haut")).unwrap();
    let r = |c: &str| resoudre(&racine, c);
    assert_eq!(r("").as_deref(), Some(""));
    assert_eq!(r("l/x/y").as_deref(), Some("a/b/x/y"));
    assert_eq!(r("a/haut/neuf").as_deref(), Some("neuf"));
    symlink("../..", racine.join("a/dehors")).unwrap();
    assert_eq!(r("a/dehors"), None);
    assert_eq!(r("a/dehors/x"), None);
}

#[test]
fn a_search_finds_names_and_lines() {
    let b = Banc::new();
    b.poser("src/Bouton.tsx", "rien\n  un BOUTON  \n");
    b.poser("/dossiers/Lus/x", "bouton\r\n");
    b.poser("node_modules/bouton", "bouton");
    b.poser("bin", b"\0bouton");
    let ligne = |chemin: &str, ligne, texte: &str| Ligne {
        chemin: chemin.into(),
        ligne,
        texte: texte.into(),
    };
    let t = b.code.chercher("bouton", false).unwrap();
    assert_eq!(t.noms, ["src/Bouton.tsx"]);
    assert_eq!(
        t.lignes,
        [
            ligne("src/Bouton.tsx", 2, "  un BOUTON"),
            ligne("/dossiers/Lus/x", 1, "bouton")
        ]
    );
    assert!(!t.tronque);
    let t = b.code.chercher("BOUTON", true).unwrap();
    assert_eq!((t.noms.len(), t.lignes.len()), (0, 1));
    let t = b.code.chercher(" ", false).unwrap();
    assert_eq!((t.noms.len(), t.lignes.len()), (0, 0));
}

#[test]
fn a_search_stops_in_time() {
    let b = Banc::new();
    b.poser("a", "x\n".repeat(MAX_TROUVES));
    let r = b.code.reglages().unwrap().racines;
    let loin = Instant::now() + DELAI;
    let t = chercher(&r, "x", false, loin).unwrap();
    assert_eq!((t.lignes.len(), t.tronque), (MAX_TROUVES, false));
    b.poser("b", "x\n");
    b.poser("c", "x\n");
    let t = chercher(&r, "x", false, loin).unwrap();
    assert_eq!((t.lignes.len(), t.tronque), (MAX_TROUVES, true));
    let t = chercher(&r, "x", false, Instant::now()).unwrap();
    assert_eq!((t.lignes.len(), t.tronque), (0, true));
    for i in 0..MAX_TROUVES {
        b.poser(&format!("nom{i}"), "");
    }
    let t = chercher(&r, "nom", false, loin).unwrap();
    assert_eq!((t.noms.len(), t.tronque), (MAX_TROUVES, false));
    b.poser("nom-de-trop", "");
    let t = chercher(&r, "nom", false, loin).unwrap();
    assert_eq!((t.noms.len(), t.tronque), (MAX_TROUVES, true));
    // Trop gros pour s'ouvrir : seul son nom compte.
    b.poser("gros", format!("zz{}", "a".repeat(1024 * 1024 - 2)));
    assert_eq!(chercher(&r, "zz", false, loin).unwrap().lignes.len(), 1);
    b.poser("gros", format!("zz{}", "a".repeat(1024 * 1024 - 1)));
    assert_eq!(chercher(&r, "zz", false, loin).unwrap().lignes.len(), 0);
}

#[test]
fn a_long_line_shows_the_part_that_matters() {
    assert_eq!(autour(&"é".repeat(300), "é", true), "é".repeat(300));
    let longue = format!("{}Clé{}", "é".repeat(400), "b".repeat(400));
    let vu = autour(&longue, "clé", false);
    assert_eq!(vu, format!("{}Clé{}", "é".repeat(100), "b".repeat(197)));
    assert_eq!(autour(&longue, "Clé", true), vu);
}

#[test]
fn a_version_shows_both_sides_of_a_file() {
    let b = Banc::new();
    b.poser("a", "un\n");
    b.poser("bin", b"\0");
    b.poser("parti", "p\n");
    b.poser("devenu", "texte\n");
    b.poser("redevenu", b"\0");
    b.mesurer();
    b.poser("a", "deux\n");
    b.poser("bin", b"\0\0");
    b.poser("devenu", b"\0");
    b.poser("redevenu", "texte\n");
    b.poser("neuf", "n\n");
    std::fs::remove_file(b.p("parti")).unwrap();
    b.mesurer();
    let v = b.versions()[0].id;
    let paire = |c: &str| {
        let p = b.code.paire(v, c).unwrap();
        (p.avant, p.apres, p.garde)
    };
    let s = |t: &str| Some(t.to_string());
    assert_eq!(paire("/projet/a"), (s("un\n"), s("deux\n"), true));
    assert_eq!(paire("neuf"), (None, s("n\n"), true));
    assert_eq!(paire("parti"), (s("p\n"), None, true));
    assert_eq!(paire("bin"), (None, None, false));
    assert_eq!(paire("devenu"), (s("texte\n"), None, false));
    assert_eq!(paire("redevenu"), (None, s("texte\n"), false));
    assert_eq!(refus(b.code.paire(v, "z")).0, 404);
    assert_eq!(refus(b.code.paire(v + 1, "a")).0, 404);
    b.enregistrer("a", "trois\n", "Z");
    let v2 = b.versions()[0].id;
    let ids = |c: Option<&str>, avant| -> Vec<i64> {
        let v = b.code.versions(c, avant, 10).unwrap();
        v.iter().map(|v| v.id).collect()
    };
    assert_eq!(ids(Some("a"), None), [v2, v]);
    assert_eq!(ids(Some("/projet/neuf"), None), [v]);
    assert_eq!(ids(Some(""), Some(v2)), [v]);
    assert_eq!(b.code.versions(None, None, 1).unwrap().len(), 1);
    assert_eq!(refus(b.code.versions(Some(".."), None, 1)).0, 400);
}
