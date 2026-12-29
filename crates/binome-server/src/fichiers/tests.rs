use std::fs;
use std::os::unix::fs::symlink;

use super::*;

/// Un dossier de travail, un dossier « Docs » en lecture seule et un
/// dossier « Sortie » en écriture, dans un dossier temporaire ; et un
/// dossier « dehors » que rien ne partage.
struct Monde {
    _tmp: tempfile::TempDir,
    travail: PathBuf,
    docs: PathBuf,
    sortie: PathBuf,
    dehors: PathBuf,
}

fn monde() -> Monde {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let [travail, docs, sortie, dehors] =
        ["travail", "docs", "sortie", "dehors"].map(|n| base.join(n));
    for d in [&travail, &docs, &sortie, &dehors] {
        fs::create_dir_all(d).unwrap();
    }
    fs::write(dehors.join("secret.txt"), "secret").unwrap();
    Monde {
        _tmp: tmp,
        travail,
        docs,
        sortie,
        dehors,
    }
}

impl Monde {
    fn racines(&self) -> Racines {
        Racines::nouvelles(
            &self.travail,
            &[
                ("Docs".into(), self.docs.clone(), false),
                ("Sortie".into(), self.sortie.clone(), true),
            ],
        )
        .unwrap()
    }
}

fn c(t: &str) -> Chemin {
    Chemin::lire(t).unwrap()
}

fn m(t: &str) -> Motif {
    Motif::lire(t).unwrap()
}

#[test]
fn a_path_is_found_in_its_root() {
    let w = monde();
    fs::create_dir_all(w.travail.join("meca")).unwrap();
    fs::write(w.travail.join("meca/a.step"), "x").unwrap();
    fs::write(w.docs.join("b.md"), "y").unwrap();
    let r = w.racines();
    assert_eq!(
        r.lire_chemin(&c("meca/a.step")).unwrap(),
        w.travail.join("meca/a.step")
    );
    assert_eq!(
        r.lire_chemin(&c("/dossiers/Docs/b.md")).unwrap(),
        w.docs.join("b.md")
    );
    assert_eq!(
        r.lire_chemin(&c("absent.txt")).unwrap_err(),
        "Fichier introuvable : « absent.txt »."
    );
    assert_eq!(
        r.lire_chemin(&c("meca")).unwrap_err(),
        "« meca » n'est pas un fichier."
    );
    assert_eq!(
        r.lire_chemin(&c("/dossiers/Autre/x")).unwrap_err(),
        "Dossier supplémentaire inconnu, ou que cette carte ne voit pas : « Autre »."
    );
}

#[test]
fn a_link_that_leaves_the_roots_is_refused() {
    let w = monde();
    symlink(w.dehors.join("secret.txt"), w.travail.join("lien.txt")).unwrap();
    symlink(&w.dehors, w.travail.join("ailleurs")).unwrap();
    fs::write(w.travail.join("vrai.txt"), "ok").unwrap();
    symlink(w.travail.join("vrai.txt"), w.travail.join("dedans.txt")).unwrap();
    let r = w.racines();
    let refus =
        "« lien.txt » mène hors du dossier de travail et des dossiers supplémentaires : refusé.";
    assert_eq!(r.lire_chemin(&c("lien.txt")).unwrap_err(), refus);
    assert_eq!(
        r.lire_chemin(&c("ailleurs/secret.txt")).unwrap_err(),
        "« ailleurs/secret.txt » mène hors du dossier de travail et des dossiers supplémentaires : refusé."
    );
    assert_eq!(
        r.lire_chemin(&c("dedans.txt")).unwrap(),
        w.travail.join("vrai.txt"),
        "un lien qui reste dedans passe"
    );
    // Écrire par un lien qui sort, ou dans un dossier qui sort : refusé, et
    // rien n'est créé dehors.
    assert_eq!(r.chemin_ecriture(&c("lien.txt")).unwrap_err(), refus);
    assert!(r.chemin_ecriture(&c("ailleurs/neuf/x.txt")).is_err());
    assert!(!w.dehors.join("neuf").exists());
    // La liste ne montre ni le lien qui sort ni ce qu'il y a derrière.
    let liste = r.lister(&m("**"), &|_| true);
    let noms: Vec<String> = liste.iter().map(|(c, _)| c.texte()).collect();
    assert_eq!(noms, ["dedans.txt", "vrai.txt"]);
}

#[test]
fn writing_needs_a_writable_root_and_creates_the_folders() {
    let w = monde();
    let r = w.racines();
    let p = r.chemin_ecriture(&c("sortie/neuf/a.json")).unwrap();
    assert_eq!(p, w.travail.join("sortie/neuf/a.json"));
    assert!(w.travail.join("sortie/neuf").is_dir());
    assert_eq!(
        r.chemin_ecriture(&c("/dossiers/Sortie/b.txt")).unwrap(),
        w.sortie.join("b.txt")
    );
    assert_eq!(
        r.chemin_ecriture(&c("/dossiers/Docs/b.txt")).unwrap_err(),
        "Le dossier « Docs » est en lecture seule : on n'y écrit pas."
    );
    assert_eq!(r.verifier_ecriture(&c("x/y.txt")), Ok(()));
    assert_eq!(r.verifier_ecriture(&c("/dossiers/Sortie/y.txt")), Ok(()));
    assert_eq!(
        r.verifier_ecriture(&c("/dossiers/Docs/y.txt")).unwrap_err(),
        "Le dossier « Docs » est en lecture seule : on n'y écrit pas."
    );
    assert!(r.verifier_ecriture(&c("/dossiers/Autre/y.txt")).is_err());
    assert!(!w.travail.join("x").exists(), "vérifier ne crée rien");
    fs::create_dir_all(w.travail.join("d")).unwrap();
    assert_eq!(
        r.chemin_ecriture(&c("d")).unwrap_err(),
        "« d » est un dossier."
    );
    fs::write(w.travail.join("f"), "").unwrap();
    assert!(
        r.chemin_ecriture(&c("f/x")).is_err(),
        "un fichier n'est pas un dossier"
    );
}

#[test]
fn listing_follows_the_pattern_and_what_is_allowed() {
    let w = monde();
    for f in [
        "meca/a.step",
        "meca/x/b.step",
        "meca/c.stl",
        "autre/d.step",
        "e.step",
    ] {
        let p = w.travail.join(f);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "12345").unwrap();
    }
    fs::write(w.docs.join("n.md"), "abc").unwrap();
    let r = w.racines();
    let textes = |liste: Vec<(Chemin, u64)>| -> Vec<String> {
        liste.into_iter().map(|(c, _)| c.texte()).collect()
    };
    assert_eq!(
        textes(r.lister(&m("meca/**/*.step"), &|_| true)),
        ["meca/a.step", "meca/x/b.step"]
    );
    assert_eq!(
        textes(r.lister(&m("meca/*.step"), &|_| true)),
        ["meca/a.step"]
    );
    assert_eq!(textes(r.lister(&m("*.step"), &|_| true)), ["e.step"]);
    assert_eq!(
        textes(r.lister(&m("**/*.step"), &|c| c.relatif.starts_with("meca"))),
        ["meca/a.step", "meca/x/b.step"],
        "seulement ce que le manifeste permet"
    );
    assert_eq!(
        r.lister(&m("/dossiers/Docs/*"), &|_| true),
        [(c("/dossiers/Docs/n.md"), 3)],
        "avec la taille"
    );
    assert!(r.lister(&m("rien/**"), &|_| true).is_empty());
    assert!(r.lister(&m("/dossiers/Autre/*"), &|_| true).is_empty());
}

#[test]
fn a_listing_has_a_limit() {
    let w = monde();
    for i in 0..5 {
        fs::write(w.travail.join(format!("f{i}.txt")), "").unwrap();
    }
    let r = w.racines();
    let liste = r.lister_au_plus(&m("*.txt"), &|_| true, 3);
    assert_eq!(liste.len(), 3);
    assert_eq!(liste[0].0.texte(), "f0.txt", "dans l'ordre des noms");
}

#[test]
fn a_changed_file_is_named_back_in_its_roots() {
    let w = monde();
    let r = w.racines();
    assert_eq!(
        r.chemins_de(&w.travail.join("meca/a.step")),
        [c("meca/a.step")]
    );
    assert_eq!(
        r.chemins_de(&w.docs.join("x/n.md")),
        [c("/dossiers/Docs/x/n.md")]
    );
    assert!(r.chemins_de(&w.dehors.join("secret.txt")).is_empty());
    assert!(r.chemins_de(&w.travail).is_empty(), "la racine elle-même");
}

#[test]
fn a_root_that_is_gone_is_left_out() {
    let w = monde();
    let r = Racines::nouvelles(
        &w.travail,
        &[("Parti".into(), w.travail.join("parti"), false)],
    )
    .unwrap();
    assert!(r.lire_chemin(&c("/dossiers/Parti/x")).is_err());
}

#[test]
fn a_working_folder_that_is_gone_never_comes_back_empty() {
    let w = monde();
    let parti = w.travail.join("parti");
    let Err(e) = Racines::nouvelles(&parti, &[]) else {
        panic!("un dossier absent est refusé");
    };
    assert!(e.starts_with("Dossier de travail inutilisable : "), "{e}");
    assert!(
        !parti.exists(),
        "lire ne recrée pas ce que l'humain a supprimé"
    );
}

#[test]
fn where_to_watch_a_pattern() {
    let w = monde();
    fs::create_dir_all(w.travail.join("meca")).unwrap();
    let r = w.racines();
    assert_eq!(
        r.a_surveiller(&m("meca/**/*.step")),
        Some((w.travail.join("meca"), true))
    );
    assert_eq!(
        r.a_surveiller(&m("meca/*.step")),
        Some((w.travail.join("meca"), false))
    );
    // Un dossier qui n'existe pas encore : on surveille le plus proche qui
    // existe, sans descendre, pour le voir naître.
    assert_eq!(
        r.a_surveiller(&m("meca/pas/encore/*.step")),
        Some((w.travail.join("meca"), false))
    );
    assert_eq!(
        r.a_surveiller(&m("/dossiers/Docs/*.md")),
        Some((w.docs.clone(), false))
    );
    assert_eq!(r.a_surveiller(&m("/dossiers/Autre/*.md")), None);
}

#[test]
fn file_contents_are_text_binary_or_too_big() {
    let w = monde();
    let r = w.racines();
    fs::write(w.travail.join("t.txt"), "bonjour é").unwrap();
    fs::write(w.travail.join("b.bin"), [0u8, 1, 2]).unwrap();
    fs::write(w.travail.join("g.txt"), "x".repeat(20)).unwrap();
    fs::write(w.travail.join("g.bin"), [0u8; 20]).unwrap();
    let lire = |n: &str| lire_contenu(&r.lire_chemin(&c(n)).unwrap(), 10).unwrap();
    assert_eq!(lire("t.txt"), Contenu::Texte("bonjour é".into()));
    assert_eq!(lire("b.bin"), Contenu::Binaire(vec![0, 1, 2]));
    assert_eq!(
        lire("g.txt"),
        Contenu::Gros {
            taille: 20,
            texte: true
        }
    );
    assert_eq!(
        lire("g.bin"),
        Contenu::Gros {
            taille: 20,
            texte: false
        }
    );
    // Juste au seuil : encore dans le message.
    fs::write(w.travail.join("s.txt"), "x".repeat(10)).unwrap();
    assert_eq!(lire("s.txt"), Contenu::Texte("x".repeat(10)));
}

#[tokio::test]
async fn a_dropped_file_is_copied_without_collision() {
    let w = monde();
    let r = w.racines();
    let source = w.dehors.join("photo.png");
    fs::write(&source, "image").unwrap();
    let morceaux = || {
        futures_util::stream::iter(vec![
            Ok::<_, std::io::Error>(axum::body::Bytes::from_static(b"ima")),
            Ok(axum::body::Bytes::from_static(b"ge")),
        ])
    };
    let a = deposer(&r, "deposes", "photo.png", morceaux(), 100)
        .await
        .unwrap();
    assert_eq!(a, c("deposes/photo.png"));
    let b = deposer(&r, "deposes", "photo.png", morceaux(), 100)
        .await
        .unwrap();
    assert_eq!(b, c("deposes/photo (2).png"));
    assert_eq!(
        fs::read(w.travail.join("deposes/photo (2).png")).unwrap(),
        b"image"
    );
    assert_eq!(fs::read(&source).unwrap(), b"image", "l'original reste");
    // Tout juste la taille permise : copié.
    let juste = deposer(&r, "deposes", "juste.bin", morceaux(), 5)
        .await
        .unwrap();
    assert_eq!(juste, c("deposes/juste.bin"));
    // Trop gros : refusé, et rien ne reste.
    let e = deposer(&r, "deposes", "gros.bin", morceaux(), 4)
        .await
        .unwrap_err();
    assert_eq!(e, Depot::TropGros(4));
    assert!(!w.travail.join("deposes/gros.bin").exists());
    // Une erreur en route : rien ne reste non plus.
    let casse = futures_util::stream::iter(vec![
        Ok(axum::body::Bytes::from_static(b"a")),
        Err(std::io::Error::other("coupé")),
    ]);
    let e = deposer(&r, "deposes", "casse.bin", casse, 100)
        .await
        .unwrap_err();
    assert!(matches!(e, Depot::Erreur(_)), "{e:?}");
    assert!(!w.travail.join("deposes/casse.bin").exists());
    // Un sous-dossier qui sort par un lien : refusé.
    symlink(&w.dehors, w.travail.join("fuite")).unwrap();
    let e = deposer(&r, "fuite", "x.png", morceaux(), 100)
        .await
        .unwrap_err();
    assert!(matches!(e, Depot::Erreur(_)), "{e:?}");
    assert!(!w.dehors.join("x.png").exists());
}

#[test]
fn drop_errors_are_told_in_french() {
    assert_eq!(
        Depot::TropGros(1024).texte(),
        "Fichier trop gros : 1,0 Kio au plus."
    );
    assert_eq!(Depot::Erreur("x".into()).texte(), "x");
}

#[tokio::test]
async fn a_free_name_is_taken_and_other_errors_stop_at_once() {
    let w = monde();
    let dossier = w.travail.join("d");
    fs::create_dir(&dossier).unwrap();
    fs::write(dossier.join("a.txt"), "pris").unwrap();
    let (nom, _) = ouvrir_libre(&dossier, "a.txt").await.unwrap();
    assert_eq!(nom, "a (2).txt");
    // Un dossier qui manque n'est pas un nom pris : on ne passe pas en revue
    // les 999 noms, on le dit.
    let e = ouvrir_libre(&w.travail.join("absent"), "a.txt")
        .await
        .unwrap_err();
    assert!(e.starts_with("Copie impossible : "), "{e}");
}
