use std::os::unix::fs::symlink;

use binome_store::versions::Sorte;

use super::super::banc::{Banc, dit, refus};
use super::*;

fn conflit<T: std::fmt::Debug>(r: Result<T, Echec>) -> Conflit {
    match r.unwrap_err() {
        Echec::Conflit(c) => *c,
        Echec::Refus(s, t) => panic!("{s} {t}"),
    }
}

fn base(texte: &str) -> Base {
    Base {
        texte: texte.into(),
        empreinte: empreinte(texte.as_bytes()),
    }
}

#[test]
fn saves_close_in_time_are_one_version() {
    let b = Banc::new();
    b.poser("a", "un\n");
    b.poser("b", "b\n");
    let fait = b
        .code
        .enregistrer("a", "un\ndeux\n", Some(&base("un\n")), " Zoé ")
        .unwrap();
    assert_eq!(fait.empreinte, empreinte(b"un\ndeux\n"));
    assert_eq!(fait.texte, None);
    assert_eq!(b.lire("a").unwrap(), "un\ndeux\n");
    assert_eq!(b.annonces(), [dit(&["a"])]);
    b.enregistrer("a", "un\ndeux\ntrois\n", "Zoé");
    assert_eq!(b.dites(), ["Zoé : Modifie a [modifie a +2 -0]"]);
    assert_eq!(b.versions()[0].auteur, Auteur::humain("Zoé"));
    // Un autre fichier, un autre humain, ou plus tard : une autre version.
    b.enregistrer("b", "b2\n", "Zoé");
    b.enregistrer("a", "un\n", "Ali");
    assert_eq!(b.dites()[0], "Ali : Modifie a [modifie a +0 -2]");
    assert_eq!(b.versions().len(), 3);
    let v = b.versions()[0].id;
    let vieux = |h: &Historique| {
        let t = h.traces(v)?.remove(0);
        h.rejoindre(v, "2020-01-01T00:00:00Z", Some(&t))?;
        Ok(())
    };
    b.code.avec(vieux).unwrap();
    b.enregistrer("a", "autre\n", "Ali");
    assert_eq!(b.versions().len(), 4);
    // Revenu au départ : il n'y a plus rien à montrer.
    b.enregistrer("a", "un\n", "Ali");
    assert_eq!(b.versions().len(), 3);
    // Enregistrer sans rien changer ne fait pas de version.
    b.enregistrer("a", "un\n", "Ali");
    assert_eq!(b.versions().len(), 3);
    b.enregistrer("a", "x\n", "");
    assert!(b.dites()[0].starts_with("Toi : "));
}

#[test]
fn two_minutes_separate_two_versions() {
    let ici = OffsetDateTime::from_unix_timestamp(1_000_000).unwrap();
    let avant = |s: i64| (ici - time::Duration::seconds(s)).format(&Rfc3339).unwrap();
    assert!(recent(&avant(0), ici));
    assert!(recent(&avant(119), ici));
    assert!(!recent(&avant(120), ici));
    assert!(!recent("hier", ici));
}

#[test]
fn a_file_changed_meanwhile_is_merged_or_shown() {
    let b = Banc::new();
    let depart = "1\n2\n3\n4\n5\n6\n";
    b.poser("a", "1\n2\n3\n4\n5\nsix\n");
    let fait = b
        .code
        .enregistrer("a", "un\n2\n3\n4\n5\n6\n", Some(&base(depart)), "Zoé")
        .unwrap();
    assert_eq!(fait.texte.as_deref(), Some("un\n2\n3\n4\n5\nsix\n"));
    assert_eq!(b.lire("a"), fait.texte);
    assert_eq!(fait.empreinte, empreinte(b"un\n2\n3\n4\n5\nsix\n"));
    // Au même endroit : rien n'est écrit, les deux se montrent.
    b.annonces();
    let voulu = "UN\n2\n3\n4\n5\n6\n";
    let c = conflit(b.code.enregistrer("a", voulu, Some(&base(depart)), "Zoé"));
    assert_eq!(c.disque.texte, b.lire("a"));
    assert_eq!(c.disque.dernier, Some(Auteur::humain("Zoé")));
    assert_eq!(c.fusion.conflits, 1);
    assert!(c.fusion.texte.contains("<<<<<<< sur le disque\nun\n"));
    assert!(c.fusion.texte.contains("UN\n>>>>>>> toi\n"));
    assert_eq!(b.lire("a").unwrap(), "un\n2\n3\n4\n5\nsix\n");
    assert!(b.annonces().is_empty());
}

#[test]
fn creating_never_replaces_and_a_deleted_file_is_said() {
    let b = Banc::new();
    b.code
        .enregistrer("src/neuf/a", "a\n", None, "Zoé")
        .unwrap();
    assert_eq!(b.dites(), ["Zoé : Crée a [cree src/neuf/a +1 -0]"]);
    let c = conflit(b.code.enregistrer("src/neuf/a", "b\n", None, "Zoé"));
    assert_eq!(c.disque.texte.as_deref(), Some("a\n"));
    b.poser("bin", b"\0");
    let c = conflit(b.code.enregistrer("bin", "b\n", None, "Zoé"));
    assert_eq!((c.disque.texte, c.fusion.conflits), (None, 1));
    assert_eq!(c.fusion.texte, "b\n");
    let c = conflit(
        b.code
            .enregistrer("parti", "b\n", Some(&base("a\n")), "Zoé"),
    );
    assert_eq!((c.disque.empreinte.as_str(), c.disque.sorte), ("", None));
    assert_eq!((c.fusion.texte.as_str(), c.fusion.conflits), ("b\n", 1));
    assert_eq!(b.lire("parti"), None);
    // Du texte enregistré par-dessus un binaire que l'on a vu.
    let vu = Base {
        texte: String::new(),
        empreinte: empreinte(b"\0"),
    };
    b.code.enregistrer("bin", "b\n", Some(&vu), "Zoé").unwrap();
    assert_eq!(b.lire("bin").unwrap(), "b\n");
}

#[test]
fn what_an_agent_had_just_written_stays_its_own() {
    let b = Banc::new();
    b.poser("a", "un\n");
    b.mesurer();
    b.poser("a", "deux\n");
    b.enregistrer("a", "trois\n", "Zoé");
    assert_eq!(
        b.dites(),
        [
            "Zoé : Modifie a [modifie a +1 -1]",
            "Hors de Binome : Hors de Binome [modifie a +1 -1]"
        ]
    );
    // La mesure suivante ne redit pas ce que l'humain a écrit.
    b.mesurer();
    assert_eq!(b.versions().len(), 2);
}

#[test]
fn a_file_too_long_or_out_of_place_is_refused() {
    let b = Banc::new();
    let long = "a".repeat(1024 * 1024);
    b.code.enregistrer("long", &long, None, "Z").unwrap();
    let e = refus(b.code.enregistrer("long2", &format!("{long}a"), None, "Z"));
    assert_eq!(e.0, 413);
    assert_eq!(b.lire("long2"), None);
    let e = refus(b.code.enregistrer("/dossiers/Lus/a", "a", None, "Z"));
    assert_eq!(e.0, 403);
    assert!(e.1.contains("lecture seule"));
    b.code
        .enregistrer("/dossiers/Docs/a", "a", None, "Z")
        .unwrap();
    assert_eq!(b.lire("/dossiers/Docs/a").unwrap(), "a");
    assert_eq!(refus(b.code.enregistrer("../a", "a", None, "Z")).0, 400);
    for git in [".git/hooks/pre-commit", "sous/.GIT/config"] {
        assert_eq!(refus(b.code.enregistrer(git, "a", None, "Z")).0, 403);
    }
    b.poser("d/f", "");
    assert_eq!(refus(b.code.enregistrer("d", "a", None, "Z")).0, 400);
}

#[test]
fn an_archived_project_does_not_change() {
    let b = Banc::new();
    b.poser("a", "a\n");
    b.enregistrer("a", "b\n", "Z");
    let v = b.versions()[0].id;
    b.regler(|e| e.refus = Some("Projet archivé.".into()));
    let attendu = (403, "Projet archivé.".to_string());
    assert_eq!(refus(b.code.enregistrer("n", "a", None, "Z")), attendu);
    assert_eq!(refus(b.code.supprimer("a", "Z")), attendu);
    assert_eq!(refus(b.code.renommer("a", "c", "Z")), attendu);
    assert_eq!(refus(b.code.annuler(v, None, "Z")), attendu);
    assert_eq!(b.lire("a").unwrap(), "b\n");
    assert!(!b.code.fichier("a").unwrap().ecriture);
}

#[test]
fn links_never_lead_outside() {
    let b = Banc::new();
    let dehors = b.d.path().join("dehors");
    std::fs::write(dehors.join("secret"), "secret\n").unwrap();
    symlink(&dehors, b.p("sortie")).unwrap();
    symlink(dehors.join("secret"), b.p("lien")).unwrap();
    symlink(dehors.join("rien"), b.p("mort")).unwrap();
    for c in ["sortie/secret", "sortie/neuf", "lien", "mort"] {
        assert_eq!(refus(b.code.fichier(c)).0, 403, "{c}");
        assert_eq!(refus(b.code.enregistrer(c, "x", None, "Z")).0, 403, "{c}");
    }
    assert_eq!(refus(b.code.supprimer("sortie/secret", "Z")).0, 403);
    assert_eq!(refus(b.code.renommer("sortie/secret", "a", "Z")).0, 403);
    b.poser("a", "a\n");
    assert_eq!(refus(b.code.renommer("a", "sortie/a", "Z")).0, 403);
    // Supprimer un lien n'efface que lui.
    b.code.supprimer("lien", "Z").unwrap();
    assert!(b.p("lien").symlink_metadata().is_err());
    assert_eq!(
        std::fs::read_to_string(dehors.join("secret")).unwrap(),
        "secret\n"
    );
    // Un lien qui reste dedans mène au vrai fichier, versionné sous son nom.
    b.poser("vrai/f", "un\n");
    symlink("vrai", b.p("alias")).unwrap();
    b.enregistrer("alias/f", "deux\n", "Z");
    assert_eq!(b.lire("vrai/f").unwrap(), "deux\n");
    assert_eq!(b.versions()[0].fichiers[0].chemin, "vrai/f");
}

#[test]
fn a_version_undone_after_its_folder_became_a_link_stays_inside() {
    let b = Banc::new();
    b.poser("src/f", "un\n");
    b.enregistrer("src/f", "deux\n", "Z");
    let v = b.versions()[0].id;
    let dehors = b.d.path().join("dehors");
    std::fs::write(dehors.join("f"), "deux\n").unwrap();
    std::fs::remove_dir_all(b.p("src")).unwrap();
    symlink(&dehors, b.p("src")).unwrap();
    let a = b.code.annuler(v, None, "Z").unwrap();
    assert!(a.faits.is_empty());
    assert!(a.refuses[0].raison.contains("mène hors du projet"));
    assert_eq!(std::fs::read_to_string(dehors.join("f")).unwrap(), "deux\n");
}

#[test]
fn deleting_and_renaming_files() {
    let b = Banc::new();
    b.poser("a", "a\n");
    b.poser("b", "b\n");
    b.code.supprimer("a", "Z").unwrap();
    assert_eq!(b.lire("a"), None);
    assert_eq!(b.dites(), ["Z : Supprime a [supprime a +0 -1]"]);
    assert_eq!(refus(b.code.supprimer("a", "Z")).0, 404);
    b.annonces();
    b.code.renommer("b", "sous/c", "Z").unwrap();
    assert_eq!((b.lire("b"), b.lire("sous/c")), (None, Some("b\n".into())));
    assert_eq!(
        b.dites()[0],
        "Z : Renomme b en c [supprime b +0 -1, cree sous/c +1 -0]"
    );
    assert_eq!(b.annonces(), [dit(&["b", "sous/c", "b", "sous/c"])]);
    b.poser("d", "d\n");
    let e = refus(b.code.renommer("d", "sous/c", "Z"));
    assert_eq!(e, (409, "« sous/c » existe déjà.".into()));
    assert_eq!(b.lire("sous/c").unwrap(), "b\n");
    assert_eq!(refus(b.code.renommer("rien", "x", "Z")).0, 404);
    let e = refus(b.code.renommer("d", "/dossiers/Docs/d", "Z"));
    assert_eq!(e.0, 400);
    assert_eq!(refus(b.code.renommer("d", ".git/d", "Z")).0, 403);
    b.mesurer();
    assert!(b.dites()[0].contains("[cree d +1 -0]"));
}

#[test]
fn deleting_and_renaming_a_folder() {
    let b = Banc::new();
    b.poser("s/a", "a\n");
    b.poser("s/t/b", "b\n");
    b.poser("s/gros", vec![0; MAX_OBJET as usize + 1]);
    b.code.renommer("s", "n/r", "Z").unwrap();
    assert_eq!(b.lire("n/r/t/b").unwrap(), "b\n");
    assert_eq!(
        b.dites(),
        [
            "Z : Renomme s en r [cree n/r/a +1 -0, cree n/r/gros +0 -0, cree n/r/t/b +1 -0, supprime s/a +0 -1, supprime s/gros +0 -0, supprime s/t/b +0 -1]"
        ]
    );
    let e = refus(b.code.renommer("n", "n/dedans", "Z"));
    assert_eq!(e, (400, "Un dossier ne va pas dans lui-même.".into()));
    b.code.renommer("n/r", "n/rr", "Z").unwrap();
    b.poser(".gitignore", "*.log\n");
    b.poser("n/rr/t/x.log", "x");
    let e = refus(b.code.supprimer("n/rr", "Z"));
    assert_eq!(e.0, 400);
    assert_eq!(b.lire("n/rr/a").unwrap(), "a\n", "rien n'est parti");
    std::fs::remove_file(b.p("n/rr/t/x.log")).unwrap();
    b.annonces();
    b.code.supprimer("n/rr", "Z").unwrap();
    assert!(!b.p("n/rr").exists() && b.p("n").exists());
    assert_eq!(
        b.annonces(),
        [dit(&["n/rr/a", "n/rr/gros", "n/rr/t/b", "n/rr"])]
    );
    let faits = b.versions();
    assert_eq!(faits[0].fichiers.len(), 3);
    // Le contenu du plus gros n'est pas gardé : les autres reviennent.
    let a = b.code.annuler(faits[0].id, None, "Z").unwrap();
    assert_eq!(a.faits, ["n/rr/a", "n/rr/t/b"]);
    assert_eq!(a.refuses[0].raison, "son contenu n'est pas gardé");
    // Un dossier écarté ne se supprime pas d'ici.
    b.poser("node_modules/m", "");
    assert_eq!(refus(b.code.supprimer("node_modules", "Z")).0, 400);
}

#[test]
fn an_ignored_file_is_written_without_versions() {
    let b = Banc::new();
    b.poser(".gitignore", ".env\n");
    b.poser(".env", "A=1\n");
    b.enregistrer(".env", "A=2\n", "Z");
    assert_eq!(b.lire(".env").unwrap(), "A=2\n");
    assert!(b.versions().is_empty());
    assert_eq!(b.annonces(), [dit(&[".env"])]);
    let garde = b.code.avec(|h| Ok(h.garde(&empreinte(b"A=2\n"))?));
    assert!(!garde.unwrap());
    // Sans place pour les versions, l'humain écrit quand même.
    b.regler(|e| e.limite = 0);
    b.poser("b", "un\n");
    b.code.nouveautes("x");
    b.enregistrer("b", "deux\n", "Z");
    let notes = b.code.nouveautes("x");
    assert_eq!(notes.len(), 1);
    assert_eq!((notes[0].genre, notes[0].dehors), (Genre::Modifie, false));
    b.code.enregistrer("a", "a\n", None, "Z").unwrap();
    assert_eq!(b.lire("a").unwrap(), "a\n");
    assert!(b.versions().is_empty());
}

#[test]
fn undoing_puts_each_file_back_and_can_be_undone() {
    let b = Banc::new();
    b.poser("m", "un\n");
    b.poser("s", "s\n");
    b.poser("bin", b"\0un");
    b.mesurer();
    b.poser("m", "deux\n");
    b.poser("c", "c\n");
    b.poser("bin", b"\0deux");
    std::fs::remove_file(b.p("s")).unwrap();
    b.mesurer();
    let v = b.versions()[0].id;
    let a = b.code.annuler(v, None, "Zoé").unwrap();
    assert_eq!(a.faits, ["bin", "c", "m", "s"]);
    assert_eq!(a.refuses, []);
    assert_eq!(b.lire("m").unwrap(), "un\n");
    assert_eq!(b.lire("s").unwrap(), "s\n");
    assert_eq!(b.lire("c"), None);
    assert_eq!(std::fs::read(b.p("bin")).unwrap(), b"\0un");
    assert_eq!(
        b.dites()[0],
        "Zoé : Annule « Hors de Binome » [modifie bin +0 -0, supprime c +0 -1, modifie m +1 -1, cree s +1 -0]"
    );
    assert_eq!(b.versions()[0].auteur.sorte, Sorte::Humain);
    // Déjà fait : rien ne change.
    let encore = b.code.annuler(v, None, "Zoé").unwrap();
    assert_eq!(encore, a);
    assert_eq!(b.versions().len(), 2);
    let retour = b.versions()[0].id;
    b.code.annuler(retour, None, "Zoé").unwrap();
    assert_eq!(b.lire("m").unwrap(), "deux\n");
    assert_eq!((b.lire("c"), b.lire("s")), (Some("c\n".into()), None));
}

#[test]
fn undoing_one_file_only() {
    let b = Banc::new();
    b.poser("a", "un\n");
    b.poser("b", "un\n");
    b.mesurer();
    b.poser("a", "deux\n");
    b.poser("b", "deux\n");
    b.mesurer();
    let v = b.versions()[0].id;
    let voulus = ["b".to_string(), "z".to_string()];
    let a = b.code.annuler(v, Some(&voulus), "Z").unwrap();
    assert_eq!(a.faits, ["b"]);
    assert_eq!(a.refuses[0].chemin, "z");
    assert_eq!(a.refuses[0].raison, "cette version ne l'a pas changé");
    assert_eq!(a.refuses.len(), 1);
    assert_eq!(b.lire("a").unwrap(), "deux\n");
    assert_eq!(b.lire("b").unwrap(), "un\n");
    assert_eq!(refus(b.code.annuler(999, None, "Z")).0, 404);
}

#[test]
fn undoing_respects_what_came_after() {
    let b = Banc::new();
    let long = |a: &str, z: &str| format!("{a}\n2\n3\n4\n5\n6\n{z}\n");
    for f in ["fusion", "conflit", "parti", "bin", "refait", "revenu"] {
        b.poser(f, long("1", "7"));
    }
    b.mesurer();
    for f in ["fusion", "conflit", "parti"] {
        b.poser(f, long("un", "7"));
    }
    b.poser("bin", b"\0");
    b.poser("cree", "x\n");
    std::fs::remove_file(b.p("refait")).unwrap();
    std::fs::remove_file(b.p("revenu")).unwrap();
    b.mesurer();
    let v = b.versions()[0].id;
    b.poser("fusion", long("un", "sept"));
    b.poser("conflit", long("UN", "7"));
    std::fs::remove_file(b.p("parti")).unwrap();
    b.poser("bin", b"\0\0");
    b.poser("cree", "y\n");
    b.poser("refait", "autre\n");
    b.poser("revenu", long("1", "7"));
    let a = b.code.annuler(v, None, "Z").unwrap();
    assert_eq!(a.faits, ["fusion", "revenu"]);
    assert_eq!(b.lire("fusion").unwrap(), long("1", "sept"));
    let raisons: Vec<(&str, &str)> = a
        .refuses
        .iter()
        .map(|r| (r.chemin.as_str(), r.raison.as_str()))
        .collect();
    assert_eq!(
        raisons,
        [
            ("bin", "il a changé depuis, et ce n'est pas du texte"),
            ("conflit", "il a changé depuis, au même endroit"),
            ("cree", "il a changé depuis sa création"),
            ("parti", "il a été supprimé depuis"),
            ("refait", "il a été recréé depuis"),
        ]
    );
    assert_eq!(b.lire("conflit").unwrap(), long("UN", "7"));
    assert_eq!(b.lire("cree").unwrap(), "y\n");
}

#[test]
fn undoing_an_unreadable_place_is_said() {
    let b = Banc::new();
    b.poser("a", "un\n");
    b.poser("/dossiers/Docs/n", "un\n");
    b.mesurer();
    b.poser("a", "deux\n");
    b.poser("/dossiers/Docs/n", "deux\n");
    b.mesurer();
    let v = b.versions()[0].id;
    // Un autre dossier de travail, où le même nom est un autre fichier.
    let ailleurs = b.d.path().join("ailleurs");
    std::fs::create_dir(&ailleurs).unwrap();
    std::fs::write(ailleurs.join("a"), "deux\n").unwrap();
    b.regler(|e| e.travail = ailleurs.clone());
    let a = b.code.annuler(v, None, "Z").unwrap();
    assert_eq!(a.faits, ["/dossiers/Docs/n"]);
    assert_eq!(
        a.refuses[0].raison,
        "cette version vient d'un autre dossier de travail"
    );
    assert_eq!(
        std::fs::read_to_string(ailleurs.join("a")).unwrap(),
        "deux\n"
    );
    // Remplacé par un dossier.
    b.regler(|e| e.travail = b.d.path().join("travail"));
    std::fs::remove_file(b.p("a")).unwrap();
    std::fs::create_dir(b.p("a")).unwrap();
    let a = b.code.annuler(v, Some(&["a".into()]), "Z").unwrap();
    assert_eq!(a.refuses[0].raison, "ce n'est plus un fichier");
}

#[test]
fn a_save_does_not_join_a_turn_or_a_return() {
    let b = Banc::new();
    b.poser("a", "1\n");
    b.enregistrer("a", "2\n", "Z");
    let v = b.versions()[0].id;
    b.code.annuler(v, None, "Z").unwrap();
    b.enregistrer("a", "3\n", "Z");
    assert_eq!(b.versions().len(), 3);
    // Ni une version faite dans un autre dossier de travail.
    let ailleurs = b.d.path().join("ailleurs");
    std::fs::create_dir(&ailleurs).unwrap();
    std::fs::write(ailleurs.join("a"), "3\n").unwrap();
    b.regler(|e| e.travail = ailleurs);
    b.enregistrer("a", "4\n", "Z");
    assert_eq!(b.versions().len(), 4);
}
