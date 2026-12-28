use binome_store::versions::Genre;

use super::super::banc::{Banc, dit};
use super::*;

fn t(id: u64, cites: &[&str]) -> Tour {
    Tour {
        id,
        auteur: Auteur::agent(&format!("a{id}"), &format!("A{id}")),
        titre: String::new(),
        message: None,
        cites: cites.iter().map(|c| c.to_string()).collect(),
        entree: false,
    }
}

#[test]
fn a_change_goes_to_whoever_made_it() {
    assert_eq!(part(&[], "a", None), Part::Dehors);
    assert_eq!(part(&[t(1, &[])], "a", Some(1)), Part::Tour(1));
    assert_eq!(part(&[t(1, &["a"])], "a", Some(1)), Part::Tour(1));
    let deux = [t(1, &["a", "c"]), t(2, &["b", "c"])];
    assert_eq!(part(&deux, "a", Some(1)), Part::Tour(1));
    // Celui de l'autre l'attend, sauf si l'humain écrit dedans.
    assert_eq!(part(&deux, "b", Some(1)), Part::Laisser);
    assert_eq!(part(&deux, "b", None), Part::Tour(2));
    assert_eq!(part(&deux, "c", Some(1)), Part::Plusieurs);
    assert_eq!(part(&deux, "d", Some(1)), Part::Plusieurs);
}

#[test]
fn work_done_elsewhere_enters_with_its_own_files_only() {
    let e = Tour {
        entree: true,
        ..t(9, &["a"])
    };
    let seule = [e.clone()];
    assert_eq!(part(&seule, "a", Some(9)), Part::Tour(9));
    assert_eq!(part(&seule, "b", Some(9)), Part::Dehors);
    // Le reste revient à qui travaille là, et qui le mesurera.
    let avec = [t(1, &[]), e.clone()];
    assert_eq!(part(&avec, "b", Some(9)), Part::Laisser);
    assert_eq!(part(&avec, "b", Some(1)), Part::Tour(1));
    assert_eq!(part(&avec, "b", None), Part::Tour(1));
    let trois = [t(1, &[]), t(2, &[]), e];
    assert_eq!(part(&trois, "b", Some(1)), Part::Plusieurs);
}

#[test]
fn a_version_is_named_after_the_request() {
    assert_eq!(titre("\n  Corrige le bouton  \nvite"), "Corrige le bouton");
    assert_eq!(titre(" \n"), "Changements");
    assert_eq!(titre(&"é".repeat(80)), "é".repeat(80));
    assert_eq!(titre(&"é".repeat(81)), format!("{}…", "é".repeat(80)));
}

/// Un tour complet qui fait `f` ; rend sa fin.
async fn tour(b: &Banc, agent: &str, message: &str, f: impl FnOnce(&EnTour)) {
    let mut e = b.code.commencer(agent, &agent.to_uppercase(), "Fais-le");
    e.debut(agent).await;
    e.partir(message);
    // L'horloge des fichiers avance par pas.
    tokio::time::sleep(Duration::from_millis(20)).await;
    f(&e);
    e.finir().await;
}

#[tokio::test]
async fn a_turn_becomes_a_version_and_what_came_before_is_from_outside() {
    let b = Banc::new();
    b.poser("a", "un\n");
    tour(&b, "x", "m1", |_| b.poser("a", "un\ndeux\n")).await;
    b.poser("a", "un\ndeux\ntrois\n");
    b.poser("b", "b\n");
    b.annonces();
    tour(&b, "y", "m2", |_| b.poser("c", "c\n")).await;
    assert_eq!(
        b.dites(),
        [
            "Y : Fais-le [cree c +1 -0]",
            "Hors de Binome : Hors de Binome [modifie a +1 -0, cree b +1 -0]",
            "X : Fais-le [modifie a +1 -0]",
        ]
    );
    let v = b.versions();
    assert_eq!(v[0].message.as_deref(), Some("m2"));
    assert_eq!(v[0].auteur, Auteur::agent("y", "Y"));
    assert_eq!(v[1].message, None);
    assert_eq!(b.annonces(), [dit(&["a", "b"]), dit(&["c"])]);
    assert_eq!(b.code.versions_du_message("m1").unwrap(), [v[2].id]);
    assert_eq!(b.code.versions_du_message("m2").unwrap(), [v[0].id]);
    assert!(b.code.versions_du_message("m9").unwrap().is_empty());
    // Un tour qui ne change rien ne laisse rien.
    tour(&b, "x", "m3", |_| ()).await;
    assert_eq!(b.versions().len(), 3);
    assert!(b.annonces().is_empty());
    assert!(b.code.en_cours().is_empty());
}

#[tokio::test]
async fn an_agent_learns_what_the_human_changed_since_its_last_turn() {
    let b = Banc::new();
    b.poser("a", "un\n");
    tour(&b, "x", "m1", |_| b.poser("a", "deux\n")).await;
    b.enregistrer("a", "trois\n", "Zoé");
    b.poser("b", "b\n");
    let mut e = b.code.commencer("x", "X", "");
    let note = |chemin: &str, genre, dehors| Note {
        chemin: chemin.into(),
        genre,
        dehors,
    };
    assert_eq!(
        e.debut("x").await,
        [
            note("a", Genre::Modifie, false),
            note("b", Genre::Cree, true)
        ]
    );
    e.partir("m2");
    e.finir().await;
    let mut e = b.code.commencer("x", "X", "");
    assert_eq!(e.debut("x").await, []);
}

#[tokio::test]
async fn two_agents_at_once_each_keep_what_they_cited() {
    let b = Banc::new();
    b.poser("z", "z\n");
    let mut x = b.code.commencer("x", "X", "Vers x");
    x.debut("x").await;
    x.partir("mx");
    let mut y = b.code.commencer("y", "Y", "Vers y");
    assert!(y.debut.is_none(), "le tour d'un autre est en cours");
    y.debut("y").await;
    y.partir("my");
    x.citer(["x1".to_string(), "x2".to_string()]);
    y.citer(["y1".to_string()]);
    for f in ["x1", "x2", "y1", "z"] {
        b.poser(f, "neuf\n");
    }
    x.finir().await;
    assert_eq!(
        b.dites(),
        [
            "Plusieurs agents : Pendant plusieurs tours [modifie z +1 -1]",
            "X : Vers x [cree x1 +1 -0, cree x2 +1 -0]",
        ]
    );
    b.poser("w", "w\n");
    y.finir().await;
    assert_eq!(b.dites()[0], "Y : Vers y [cree w +1 -0, cree y1 +1 -0]");
}

#[tokio::test]
async fn what_changes_once_the_agent_has_started_is_never_from_outside() {
    let b = Banc::new();
    b.poser("a", "un\n");
    b.mesurer();
    let mut e = b.code.commencer("x", "X", "Vite");
    // L'historique est pris : la mesure du début est en retard.
    let garde = verrou(&b.code.historique);
    e.debut = None;
    e.partir("m");
    std::thread::sleep(Duration::from_millis(20));
    b.poser("a", "deux\n");
    drop(garde);
    b.mesurer();
    assert_eq!(b.dites(), Vec::<String>::new());
    e.finir().await;
    assert_eq!(b.dites(), ["X : Vite [modifie a +1 -1]"]);
}

#[tokio::test]
async fn a_dropped_turn_is_measured_unless_it_never_started() {
    let b = Banc::new();
    b.mesurer();
    let mut e = b.code.commencer("x", "X", "Arrêté");
    e.debut("x").await;
    e.partir("m");
    b.poser("a", "a\n");
    drop(e);
    for _ in 0..200 {
        if !b.versions().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(b.dites(), ["X : Arrêté [cree a +1 -0]"]);
    let mut e = b.code.commencer("x", "X", "Raté");
    e.debut("x").await;
    b.poser("b", "b\n");
    drop(e);
    assert!(b.code.en_cours().is_empty());
    b.mesurer();
    assert!(b.dites()[0].starts_with("Hors de Binome"));
}

#[tokio::test]
async fn a_closed_project_is_left_alone() {
    let b = Banc::new();
    b.mesurer();
    let mut e = b.code.commencer("x", "X", "");
    e.debut("x").await;
    e.partir("m");
    b.code.fermer();
    std::fs::remove_dir_all(b.d.path().join("versions")).unwrap();
    e.finir().await;
    assert!(b.code.en_cours().is_empty());
    assert!(!b.d.path().join("versions").exists());
    assert!(b.code.fichier("a").unwrap_err().texte().contains("fermé"));
}

#[tokio::test]
async fn unusable_folders_do_not_stop_a_turn() {
    let b = Banc::new();
    let mut e = b.code.commencer("x", "X", "");
    b.regler(|e| e.travail = "/proc/rien".into());
    e.debut("x").await;
    e.partir("m");
    e.finir().await;
    assert!(b.code.en_cours().is_empty());
}

#[tokio::test]
async fn the_oldest_versions_leave_when_there_is_no_more_room() {
    let b = Banc::new();
    b.mesurer();
    let bruit = |n: u64| -> Vec<u8> {
        let mut x = n * 2 + 1;
        (0..4000)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x as u8
            })
            .collect()
    };
    b.regler(|e| e.limite = 9000);
    for i in 0..4 {
        tour(&b, "x", "m", |_| b.poser("a", bruit(i))).await;
    }
    assert!(b.versions().len() < 4);
    assert!(b.code.avec(|h| Ok(h.place()?)).unwrap() <= 9000);
    b.regler(|e| e.limite = 0);
    tour(&b, "x", "m", |_| b.poser("a", "x")).await;
    assert!(b.versions().is_empty());
}
