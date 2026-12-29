use super::*;
use crate::decoupe;
use crate::sens::tests::vers;

fn index() -> (tempfile::TempDir, Index) {
    let d = tempfile::tempdir().unwrap();
    let i = Index::ouvrir(d.path()).unwrap();
    (d, i)
}

fn source(cle: &str, genre: &str, portee: &str, texte: &str) -> Source {
    Source {
        cle: cle.into(),
        genre: genre.into(),
        portee: portee.into(),
        titre: cle.rsplit([':', '/']).next().unwrap().into(),
        donnees: "{}".into(),
        passages: decoupe::fichier(cle, texte),
    }
}

fn s(t: &[&str]) -> Vec<String> {
    t.iter().map(|t| t.to_string()).collect()
}

/// Les clés trouvées par cette question, tout permis.
fn trouver(i: &Index, question: &str) -> Vec<String> {
    let portees = s(&["tous"]);
    let d = Demande {
        question,
        portees: &portees,
        limite: 10,
        ..Default::default()
    };
    cles(i, &d)
}

fn cles(i: &Index, d: &Demande) -> Vec<String> {
    let t = i.chercher(d).unwrap();
    t.into_iter().map(|t| t.cle).collect()
}

/// Range un sens pour chaque passage : `sens(texte)`.
fn calculer(i: &Index, sens: impl Fn(&str) -> Vecteur) {
    let a_faire = i.sans_vecteur(100).unwrap();
    let faits: Vec<_> = a_faire.iter().map(|(id, t)| (*id, sens(t))).collect();
    i.poser_vecteurs(&faits).unwrap();
}

#[test]
fn words_are_found_without_case_accents_or_plural() {
    let (_d, i) = index();
    i.poser(&source(
        "f:a.md",
        "fichier",
        "tous",
        "# Mesures\nLa température monte.",
    ))
    .unwrap();
    i.poser(&source(
        "f:b.rs",
        "fichier",
        "tous",
        "fn retirerConteneur() {}",
    ))
    .unwrap();
    assert_eq!(trouver(&i, "TEMPERATURES"), ["f:a.md"]);
    assert_eq!(trouver(&i, "comment retirer un conteneur ?"), ["f:b.rs"]);
    assert_eq!(
        trouver(&i, "retirerCont"),
        ["f:b.rs"],
        "au fil de la frappe"
    );
    assert_eq!(trouver(&i, "mesure"), ["f:a.md"], "le titre du passage");
    assert_eq!(trouver(&i, "b.rs"), ["f:b.rs"], "le nom de la source");
    assert!(trouver(&i, "absent").is_empty());
    assert!(
        trouver(&i, "\" OR * NEAR(").is_empty(),
        "rien ne sort de la question"
    );
    assert!(trouver(&i, "").is_empty());
}

#[test]
fn a_name_that_says_it_all_comes_first() {
    let (_d, i) = index();
    let bavard = "batterie autonomie batterie autonomie batterie autonomie";
    i.poser(&source("f:x.md", "fichier", "tous", bavard))
        .unwrap();
    i.poser(&source(
        "f:autonomie-batterie.md",
        "fichier",
        "tous",
        "Quatre heures, et rien d'autre à en dire ici, sauf que c'est peu.",
    ))
    .unwrap();
    assert_eq!(
        trouver(&i, "autonomie de la batterie"),
        ["f:autonomie-batterie.md", "f:x.md"]
    );
}

#[test]
fn nothing_forbidden_comes_out() {
    let (_d, i) = index();
    i.poser(&source("m:1", "message", "canal:a", "le secret du canal"))
        .unwrap();
    i.poser(&source(
        "f:docs/s.md",
        "fichier",
        "tous",
        "le secret du fichier",
    ))
    .unwrap();
    calculer(&i, |_| vers(0, 1, 0.0));
    let v = vers(0, 1, 0.0);
    let voir = |portees: &[&str], genres: &[&str], debut| {
        let (portees, genres) = (s(portees), s(genres));
        let d = Demande {
            question: "secret",
            genres: &genres,
            portees: &portees,
            debut,
            vecteur: Some(&v),
            limite: 10,
        };
        cles(&i, &d)
    };
    assert_eq!(voir(&["tous"], &[], None), ["f:docs/s.md"]);
    assert_eq!(voir(&["tous", "canal:a"], &[], None).len(), 2);
    assert_eq!(voir(&["tous", "canal:a"], &["message"], None), ["m:1"]);
    assert_eq!(
        voir(&["tous", "canal:a"], &[], Some("f:docs/")),
        ["f:docs/s.md"]
    );
    assert!(voir(&["tous", "canal:a"], &[], Some("f:%")).is_empty());
    assert!(voir(&[], &[], None).is_empty(), "sans portée, rien");
    assert_eq!(i.source("m:1", &s(&["tous"])).unwrap(), None);
    let lue = i.source("m:1", &s(&["canal:a"])).unwrap().unwrap();
    assert_eq!(
        lue,
        source("m:1", "message", "canal:a", "le secret du canal")
    );
}

#[test]
fn a_source_is_replaced_and_keeps_the_sense_of_what_did_not_change() {
    let (_d, i) = index();
    let t = "# Un\nun texte\n# Deux\nautre texte";
    assert!(i.poser(&source("f:a.md", "fichier", "tous", t)).unwrap());
    assert!(
        !i.poser(&source("f:a.md", "fichier", "tous", t)).unwrap(),
        "pareille"
    );
    assert_eq!(
        i.compte().unwrap(),
        Compte {
            passages: 2,
            sans_vecteur: 2
        }
    );
    calculer(&i, |_| vers(0, 1, 0.0));
    let t = "# Un\nun texte\n# Deux\nnouveau contenu\n# Trois\nfin";
    assert!(i.poser(&source("f:a.md", "fichier", "tous", t)).unwrap());
    assert_eq!(
        i.compte().unwrap(),
        Compte {
            passages: 3,
            sans_vecteur: 2
        }
    );
    assert!(
        trouver(&i, "autre").is_empty(),
        "l'ancien texte ne se trouve plus"
    );
    assert_eq!(trouver(&i, "nouveau"), ["f:a.md"]);
    // Une portée changée compte, même au texte pareil.
    assert!(i.poser(&source("f:a.md", "fichier", "autre", t)).unwrap());
    assert!(trouver(&i, "nouveau").is_empty());
    assert!(i.retirer("f:a.md").unwrap() && !i.retirer("f:a.md").unwrap());
    assert_eq!(i.compte().unwrap(), Compte::default());
}

#[test]
fn sense_finds_what_words_do_not() {
    let (_d, i) = index();
    for (cle, t) in [
        ("f:a.md", "le moteur chauffe"),
        ("f:b.md", "on garde SQLite"),
        ("f:c.md", "loin"),
    ] {
        i.poser(&source(cle, "fichier", "tous", t)).unwrap();
    }
    let a_lire = i.sans_vecteur(1).unwrap();
    assert_eq!(a_lire[0].1, "c.md\n\nloin", "le dernier rangé d'abord");
    calculer(&i, |t| match t {
        t if t.contains("moteur") => vers(0, 1, 0.1),
        t if t.contains("SQLite") => vers(0, 1, 0.2),
        _ => vers(5, 6, 0.0),
    });
    let (v, portees) = (vers(0, 1, 0.0), s(&["tous"]));
    let d = Demande {
        question: "sqlite",
        portees: &portees,
        vecteur: Some(&v),
        limite: 10,
        ..Default::default()
    };
    let t = i.chercher(&d).unwrap();
    let vus: Vec<_> = t
        .iter()
        .map(|t| (&t.cle[..], t.par_les_mots, t.par_le_sens))
        .collect();
    // Trouvé deux fois : devant. Le plus loin ne sort pas.
    assert_eq!(vus, [("f:b.md", true, true), ("f:a.md", false, true)]);
    assert_eq!(
        cles(
            &i,
            &Demande {
                limite: 1,
                ..d.clone()
            }
        ),
        ["f:b.md"]
    );
    i.oublier_vecteurs().unwrap();
    assert_eq!(cles(&i, &d), ["f:b.md"]);
    assert_eq!(i.compte().unwrap().sans_vecteur, 3);
}

#[test]
fn one_source_does_not_fill_the_answer() {
    let (_d, i) = index();
    let t: String = (0..6).map(|n| format!("# T{n}\nmoteur {n}\n")).collect();
    i.poser(&source("f:a.md", "fichier", "tous", &t)).unwrap();
    i.poser(&source(
        "f:b.md",
        "fichier",
        "tous",
        "un moteur dans une longue phrase qui parle surtout d'autre chose",
    ))
    .unwrap();
    let vus = trouver(&i, "moteur");
    assert_eq!(vus.iter().filter(|c| *c == "f:a.md").count(), PAR_SOURCE);
    assert!(vus.contains(&"f:b.md".to_string()));
}

#[test]
fn the_index_survives_and_a_damaged_one_is_made_again() {
    let (d, i) = index();
    i.poser(&source("f:a.md", "fichier", "tous", "moteur"))
        .unwrap();
    drop(i);
    let i = Index::ouvrir(d.path()).unwrap();
    assert_eq!(trouver(&i, "moteur"), ["f:a.md"]);
    let connues = i.sources("fichier").unwrap();
    assert_eq!(connues.get("f:a.md").map(String::as_str), Some("{}"));
    assert!(i.sources("message").unwrap().is_empty());
    i.conn
        .pragma_update(None, "user_version", FORMAT + 1)
        .unwrap();
    drop(i);
    let i = Index::ouvrir(d.path()).unwrap();
    assert_eq!(i.compte().unwrap(), Compte::default(), "un autre format");
    drop(i);
    for suite in ["-wal", "-shm"] {
        let _ = fs::remove_file(d.path().join(format!("{BASE}{suite}")));
    }
    fs::write(d.path().join(BASE), "ceci n'est pas une base ".repeat(100)).unwrap();
    let i = Index::ouvrir(d.path()).unwrap();
    assert!(
        i.poser(&source("f:a.md", "fichier", "tous", "moteur"))
            .unwrap()
    );
    // Ce qui n'est pas une base abîmée se dit.
    let fichier = d.path().join("fichier");
    fs::write(&fichier, "").unwrap();
    assert!(matches!(Index::ouvrir(&fichier), Err(Erreur::Disque(_))));
}

#[test]
fn a_rank_counts_less_and_less() {
    assert_eq!(note(0), 1.0 / 61.0);
    assert_eq!(note(1), 1.0 / 62.0);
    assert_eq!(note(39), 0.01);
}

#[test]
fn a_whole_source_is_read_again() {
    let (_d, i) = index();
    let s = source("f:a.md", "fichier", "tous", "# Mesures\nla vis\n");
    i.poser(&s).unwrap();
    assert_eq!(
        i.source("f:a.md", &["tous".into()])
            .unwrap()
            .unwrap()
            .passages,
        s.passages
    );
}

#[test]
fn an_index_that_cannot_be_removed_says_why() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join(BASE)).unwrap();
    assert!(matches!(Index::ouvrir(d.path()), Err(Erreur::Disque(_))));
}

#[test]
fn an_error_says_what_failed() {
    let base = Erreur::from(rusqlite::Error::InvalidQuery);
    assert!(base.to_string().starts_with("index illisible : "));
    let disque = Erreur::from(std::io::Error::other("plein"));
    assert_eq!(disque.to_string(), "index : plein");
}
