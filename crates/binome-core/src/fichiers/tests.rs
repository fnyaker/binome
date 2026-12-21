use super::*;

fn chemin(t: &str) -> Chemin {
    Chemin::lire(t).unwrap()
}

fn motif(t: &str) -> Motif {
    Motif::lire(t).unwrap()
}

#[test]
fn a_path_is_relative_to_the_workdir_or_in_an_extra_folder() {
    let c = chemin("meca/piece.step");
    assert_eq!(c.racine, Racine::Travail);
    assert_eq!(c.relatif, "meca/piece.step");
    assert_eq!(c.texte(), "meca/piece.step");
    // Comme l'agent le voit dans son conteneur.
    let p = chemin("/projet/meca/piece.step");
    assert_eq!(p, c, "/projet/ est le dossier de travail");
    let d = chemin("/dossiers/Docs/notes/a.md");
    assert_eq!(d.racine, Racine::Dossier("Docs".into()));
    assert_eq!(d.relatif, "notes/a.md");
    assert_eq!(d.texte(), "/dossiers/Docs/notes/a.md");
    // Les détours sans effet sont retirés.
    assert_eq!(chemin(" ./meca//piece.step/ ").texte(), "meca/piece.step");
    assert_eq!(chemin("a/./b").texte(), "a/b");
}

#[test]
fn paths_that_leave_the_roots_are_refused() {
    for (t, attendu) in [
        ("", "Chemin vide."),
        ("   ", "Chemin vide."),
        (".", "Chemin vide."),
        ("/projet", "Chemin vide."),
        ("/projet/", "Chemin vide."),
        ("/dossiers/Docs", "Chemin vide."),
        (
            "../secret",
            "« .. » est refusé dans un chemin : « ../secret ».",
        ),
        (
            "a/../../b",
            "« .. » est refusé dans un chemin : « a/../../b ».",
        ),
        (
            "/dossiers/Docs/../x",
            "« .. » est refusé dans un chemin : « /dossiers/Docs/../x ».",
        ),
        (
            "/etc/passwd",
            "Chemin hors du dossier de travail et des dossiers supplémentaires : « /etc/passwd ». Écris-le relatif au dossier de travail, ou /dossiers/<nom>/….",
        ),
        (
            "/dossiers",
            "Chemin hors du dossier de travail et des dossiers supplémentaires : « /dossiers ». Écris-le relatif au dossier de travail, ou /dossiers/<nom>/….",
        ),
        (
            "/dossiers/",
            "Chemin hors du dossier de travail et des dossiers supplémentaires : « /dossiers/ ». Écris-le relatif au dossier de travail, ou /dossiers/<nom>/….",
        ),
        ("a\\b", "Écris les chemins avec des / : « a\\b »."),
        ("a\u{0}b", "Caractère de contrôle refusé dans « a\u{0}b »."),
        ("a\nb", "Caractère de contrôle refusé dans « a\nb »."),
    ] {
        assert_eq!(Chemin::lire(t).unwrap_err(), attendu, "{t:?}");
    }
    let long = "a".repeat(MAX_CHEMIN + 1);
    assert_eq!(
        Chemin::lire(&long).unwrap_err(),
        format!("Chemin trop long : {MAX_CHEMIN} caractères au plus.")
    );
    assert!(Chemin::lire(&"a".repeat(MAX_CHEMIN)).is_ok());
}

#[test]
fn a_pattern_matches_like_a_glob() {
    let m = motif("meca/**/*.step");
    for (c, oui) in [
        ("meca/a.step", true),
        ("meca/x/a.step", true),
        ("meca/x/y/a.step", true),
        ("meca/a.stp", false),
        ("meca/a.step.bak", false),
        ("autre/meca/a.step", false),
        ("mecanique/a.step", false),
        ("/dossiers/meca/a.step", false),
    ] {
        assert_eq!(m.correspond(&chemin(c)), oui, "{c}");
    }
    let etoile = motif("*.txt");
    assert!(etoile.correspond(&chemin("a.txt")));
    assert!(
        etoile.correspond(&chemin(".cache.txt")),
        "les fichiers cachés aussi"
    );
    assert!(
        !etoile.correspond(&chemin("d/a.txt")),
        "* ne traverse pas les dossiers"
    );
    let point = motif("a?.md");
    assert!(point.correspond(&chemin("ab.md")));
    assert!(!point.correspond(&chemin("a.md")));
    assert!(!point.correspond(&chemin("a/.md")));
    assert!(
        !motif("a.md").correspond(&chemin("aXmd")),
        "le point est littéral"
    );
    let tout = motif("meca/**");
    assert!(tout.correspond(&chemin("meca/a")));
    assert!(tout.correspond(&chemin("meca/a/b")));
    assert!(!tout.correspond(&chemin("meca")));
    let choix = motif("schemas/*.{kicad_sch,svg}");
    assert!(choix.correspond(&chemin("schemas/a.svg")));
    assert!(choix.correspond(&chemin("schemas/a.kicad_sch")));
    assert!(!choix.correspond(&chemin("schemas/a.png")));
    // Une virgule hors des accolades est un caractère comme un autre.
    let virgule = motif("a,b.txt");
    assert!(virgule.correspond(&chemin("a,b.txt")));
    assert!(!virgule.correspond(&chemin("a")));
    assert!(!virgule.correspond(&chemin("b.txt")));
    let etoiles = motif("{a*,b?}.c");
    assert!(etoiles.correspond(&chemin("axyz.c")));
    assert!(etoiles.correspond(&chemin("bz.c")));
    assert!(!etoiles.correspond(&chemin("bzz.c")));
    let dossier = motif("/dossiers/Docs/**/*.md");
    assert!(dossier.correspond(&chemin("/dossiers/Docs/a.md")));
    assert!(dossier.correspond(&chemin("/dossiers/Docs/x/a.md")));
    assert!(!dossier.correspond(&chemin("/dossiers/Autre/a.md")));
    assert!(!dossier.correspond(&chemin("Docs/a.md")));
    // Les caractères spéciaux des expressions régulières sont littéraux.
    let special = motif("a+(b)|[c]^$.d");
    assert!(special.correspond(&chemin("a+(b)|[c]^$.d")));
    assert!(!special.correspond(&chemin("aa(b)|[c]^$.d")));
}

#[test]
fn a_pattern_is_checked_and_normalised() {
    assert_eq!(motif("/projet/meca/*.step").texte(), "meca/*.step");
    assert_eq!(motif(" ./a//*.md ").texte(), "a/*.md");
    for (t, attendu) in [
        ("", "Motif vide."),
        ("a/{b", "Accolade non fermée dans le motif « a/{b »."),
        (
            "a/{b,{c}}",
            "Accolades imbriquées refusées dans le motif « a/{b,{c}} ».",
        ),
        ("a}b", "Accolade fermante seule dans le motif « a}b »."),
        ("**x/a", "« ** » doit être seul entre deux / : « **x/a »."),
        ("../a/*", "« .. » est refusé dans un motif : « ../a/* »."),
    ] {
        assert_eq!(Motif::lire(t).unwrap_err(), attendu, "{t:?}");
    }
    assert!(Motif::lire("/etc/*").unwrap_err().starts_with("Motif hors"));
}

#[test]
fn a_pattern_gives_a_regular_expression_for_the_card() {
    // La carte filtre ses changements avec cette expression (RegExp sans
    // drapeau) : elle doit dire la même chose que le moteur.
    assert_eq!(
        motif("meca/**/*.step").expression(),
        r"^meca/(?:[^/]+/)*[^/]*\.step$"
    );
    assert_eq!(motif("a/**").expression(), "^a/.*$");
    assert_eq!(motif("a?.{x,y}").expression(), r"^a[^/]\.(?:x|y)$");
    assert_eq!(
        motif("/dossiers/D.x/*").expression(),
        r"^/dossiers/D\.x/[^/]*$"
    );
    assert_eq!(motif("a+()|[]^$").expression(), r"^a\+\(\)\|\[\]\^\$$");
}

#[test]
fn a_pattern_tells_which_folder_to_watch() {
    let base = |t: &str| {
        let m = motif(t);
        (m.racine().clone(), m.base(), m.recursif())
    };
    assert_eq!(
        base("meca/**/*.step"),
        (Racine::Travail, "meca".into(), true)
    );
    assert_eq!(base("meca/*.step"), (Racine::Travail, "meca".into(), false));
    assert_eq!(base("*.step"), (Racine::Travail, String::new(), false));
    assert_eq!(base("a/b/c.txt"), (Racine::Travail, "a/b".into(), false));
    assert_eq!(base("c.txt"), (Racine::Travail, String::new(), false));
    assert_eq!(base("a/*/c.txt"), (Racine::Travail, "a".into(), true));
    assert_eq!(base("a/**"), (Racine::Travail, "a".into(), true));
    assert_eq!(base("a/{b,c}/d"), (Racine::Travail, "a".into(), true));
    assert_eq!(base("a/b?/d"), (Racine::Travail, "a".into(), true));
    assert_eq!(
        base("/dossiers/Docs/*.md"),
        (Racine::Dossier("Docs".into()), String::new(), false)
    );
}

#[test]
fn patterns_of_a_manifest() {
    let v = serde_json::json!(["a/*.md", "a/*.md", "/projet/a/*.md", "b/**"]);
    let liste = lire_motifs("fichiers", &v).unwrap();
    let textes: Vec<&str> = liste.iter().map(Motif::texte).collect();
    assert_eq!(textes, ["a/*.md", "b/**"], "doublons retirés, ordre gardé");
    assert_eq!(
        lire_motifs("fichiers", &serde_json::json!("a")).unwrap_err(),
        "manifeste.fichiers doit être une liste de motifs."
    );
    assert_eq!(
        lire_motifs("fichiersEcrits", &serde_json::json!([3])).unwrap_err(),
        "manifeste.fichiersEcrits doit être une liste de motifs."
    );
    assert_eq!(
        lire_motifs("fichiers", &serde_json::json!(["../x"])).unwrap_err(),
        "manifeste.fichiers : « .. » est refusé dans un motif : « ../x »."
    );
    let trop: Vec<String> = (0..=MAX_MOTIFS).map(|i| format!("m{i}")).collect();
    assert_eq!(
        lire_motifs("fichiers", &serde_json::json!(trop)).unwrap_err(),
        format!("manifeste.fichiers : {MAX_MOTIFS} motifs au plus.")
    );
    let assez: Vec<String> = (0..MAX_MOTIFS).map(|i| format!("m{i}")).collect();
    assert_eq!(
        lire_motifs("fichiers", &serde_json::json!(assez))
            .unwrap()
            .len(),
        MAX_MOTIFS
    );
    let long = "a".repeat(MAX_CHEMIN + 1);
    assert_eq!(
        Motif::lire(&long).unwrap_err(),
        format!("Motif trop long : {MAX_CHEMIN} caractères au plus.")
    );
    assert_eq!(motif("a"), motif("/projet/a"), "égaux par leur texte");
    assert_ne!(motif("a"), motif("b"));
}

#[test]
fn a_dropped_file_name_is_cleaned() {
    assert_eq!(nettoyer_nom("photo.png"), "photo.png");
    assert_eq!(nettoyer_nom("C:\\Users\\moi\\photo.png"), "photo.png");
    assert_eq!(nettoyer_nom("/tmp/x/photo.png"), "photo.png");
    assert_eq!(nettoyer_nom("..photo.png"), "photo.png");
    assert_eq!(nettoyer_nom("  a\u{7}b.txt  "), "ab.txt");
    assert_eq!(nettoyer_nom("a*b?{c}.txt"), "a_b__c_.txt");
    assert_eq!(nettoyer_nom(""), "fichier");
    assert_eq!(nettoyer_nom(".."), "fichier");
    assert_eq!(nettoyer_nom("dossier/"), "fichier");
    let long = format!("{}.png", "a".repeat(300));
    let n = nettoyer_nom(&long);
    assert_eq!(n, format!("{}.png", "a".repeat(MAX_NOM - 4)));
    assert_eq!(n.chars().count(), MAX_NOM);
    let sans = "b".repeat(300);
    assert_eq!(nettoyer_nom(&sans), "b".repeat(MAX_NOM));
    let ext_longue = format!("a.{}", "x".repeat(300));
    assert_eq!(nettoyer_nom(&ext_longue).chars().count(), MAX_NOM);
    // Une extension de moins de 16 caractères est gardée ; de 16, non.
    let tige = "a".repeat(300);
    let n = nettoyer_nom(&format!("{tige}.{}", "e".repeat(15)));
    assert!(n.ends_with(&format!(".{}", "e".repeat(15))), "{n}");
    assert_eq!(
        nettoyer_nom(&format!("{tige}.{}", "e".repeat(16))),
        "a".repeat(MAX_NOM)
    );
    // Les noms longs en caractères de plusieurs octets restent sous la limite
    // des systèmes de fichiers (255 octets), place pour « (999) » comprise.
    let large = nettoyer_nom(&format!("{}.png", "日".repeat(200)));
    assert!(large.ends_with(".png"), "{large}");
    assert!(large.len() <= MAX_OCTETS, "{}", large.len());
    assert!(
        large.len() > MAX_OCTETS - 3,
        "on coupe au plus près : {}",
        large.len()
    );
    let sans_ext = nettoyer_nom(&"日".repeat(200));
    assert!(sans_ext.len() <= MAX_OCTETS && sans_ext.len() > MAX_OCTETS - 3);
    assert!(MAX_OCTETS + " (999)".len() <= 255);
}

#[test]
fn a_name_without_collision() {
    let noms: Vec<String> = candidats("photo.png").take(3).collect();
    assert_eq!(noms, ["photo.png", "photo (2).png", "photo (3).png"]);
    let noms: Vec<String> = candidats("LISEZMOI").take(2).collect();
    assert_eq!(noms, ["LISEZMOI", "LISEZMOI (2)"]);
    let noms: Vec<String> = candidats("a.tar.gz").skip(1).take(1).collect();
    assert_eq!(noms, ["a.tar (2).gz"]);
    // Un nom qui commence par un point n'a pas d'extension.
    let noms: Vec<String> = candidats(".config").take(2).collect();
    assert_eq!(noms, [".config", ".config (2)"]);
    assert_eq!(candidats("x").count(), MAX_CANDIDATS);
    assert_eq!(
        candidats("x").last().unwrap(),
        format!("x ({MAX_CANDIDATS})")
    );
}

#[test]
fn text_is_utf8_without_nul() {
    assert!(est_texte(b"bonjour\n"));
    assert!(est_texte("é".as_bytes()));
    assert!(est_texte(b""));
    assert!(!est_texte(b"a\0b"));
    assert!(!est_texte(&[0xff, 0xfe]));
    // Un début coupé au milieu d'un caractère reste du texte.
    assert!(est_texte(&"aé".as_bytes()[..2]));
    // Le NUL n'est cherché que dans le début.
    let mut long = vec![b'a'; DEBUT_TEXTE];
    long.push(0);
    assert!(est_texte(&long));
    long[DEBUT_TEXTE - 1] = 0;
    assert!(!est_texte(&long));
}

#[test]
fn images_are_known_by_their_extension() {
    for n in [
        "a.png", "a.JPG", "a.jpeg", "a.gif", "a.webp", "a.svg", "a.avif", "a.bmp",
    ] {
        assert!(est_image(n), "{n}");
    }
    for n in ["a.txt", "png", "a.png.txt", "a"] {
        assert!(!est_image(n), "{n}");
    }
}

#[test]
fn a_size_in_words() {
    assert_eq!(taille_lisible(0), "0 o");
    assert_eq!(taille_lisible(1023), "1023 o");
    assert_eq!(taille_lisible(1024), "1,0 Kio");
    assert_eq!(taille_lisible(1536), "1,5 Kio");
    assert_eq!(taille_lisible(1024 * 1024), "1,0 Mio");
    assert_eq!(taille_lisible(5 * 1024 * 1024 * 1024), "5,0 Gio");
}

#[test]
fn the_drop_folder_is_a_plain_relative_path() {
    for ok in ["deposes", "medias/deposes", "Fichiers déposés"] {
        assert_eq!(verifier_dossier_depot(ok), Ok(()), "{ok}");
    }
    for ko in [
        "", " ", "/abs", "a/../b", "..", ".cache", "a/.git", "a\\b", "a//b",
    ] {
        assert!(verifier_dossier_depot(ko).is_err(), "{ko:?}");
    }
    assert_eq!(
        verifier_dossier_depot("/abs").unwrap_err(),
        "le dossier des fichiers déposés doit être un chemin relatif au dossier de travail, sans « .. » ni dossier caché (« /abs »)"
    );
    assert!(verifier_dossier_depot(&"a".repeat(201)).is_err());
    assert!(verifier_dossier_depot(&"a".repeat(200)).is_ok());
}
