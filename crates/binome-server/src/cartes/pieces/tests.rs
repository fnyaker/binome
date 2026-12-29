use std::io::Read;
use std::os::unix::fs::symlink;
use std::time::SystemTime;

use binome_core::{ActorKind, ops};
use futures_util::stream;

use super::*;
use crate::AppState;

struct Banc {
    _d: tempfile::TempDir,
    s: AppState,
    projet: String,
}

fn banc() -> Banc {
    let d = tempfile::tempdir().unwrap();
    let s = AppState::new(Store::open(d.path()).unwrap(), "jeton");
    let projet = s.store().create_project("P").unwrap().id;
    Banc { _d: d, s, projet }
}

/// Un rangement étroit, à part de tout projet.
fn etroit(document: u64, projet: u64) -> (tempfile::TempDir, Rangement) {
    let d = tempfile::tempdir().unwrap();
    let r = Rangement {
        projet: d.path().to_path_buf(),
        bornes: Bornes { document, projet },
    };
    (d, r)
}

type Morceau = Result<Vec<u8>, String>;

fn morceaux(liste: &[&str]) -> impl Stream<Item = Morceau> + Unpin {
    let l: Vec<Morceau> = liste.iter().map(|m| Ok(m.as_bytes().to_vec())).collect();
    stream::iter(l)
}

fn contenu(r: &Rangement, document: &str) -> String {
    let mut t = String::new();
    let (mut f, taille) = r.ouvrir(document).ok().unwrap();
    f.read_to_string(&mut t).unwrap();
    assert_eq!(taille, t.len() as u64);
    t
}

fn noms(r: &Rangement) -> Vec<String> {
    let mut n: Vec<String> = r.lister().unwrap().1.into_iter().map(|g| g.nom).collect();
    n.sort();
    n
}

/// Donne à un document cet âge, en secondes.
fn vieillir(r: &Rangement, nom: &str, age: u64) {
    let chemin = r.projet.join(DOSSIER).join(nom);
    let f = File::options().write(true).open(chemin).unwrap();
    f.set_modified(SystemTime::now() - Duration::from_secs(age))
        .unwrap();
}

const HEURE: Duration = Duration::from_secs(3600);
/// sha-256 de « bonjour ».
const BONJOUR: &str = "2cb4b1431b84ec15d35ed83bb927e27e8967d75f4bcd9cc4b25c8d879ae23e18";

#[test]
fn the_limits_fit_in_an_export() {
    assert_eq!(BORNES.document, 536_870_912);
    assert_eq!(BORNES.projet, 2_147_483_648);
    assert_eq!(DELAI.as_secs(), 86_400);
    assert_eq!(
        (DELAI_A_LA_MAIN.as_secs(), DELAI_PLEIN.as_secs()),
        (3600, 600)
    );
    assert!(
        SILENCE < DELAI_PLEIN,
        "un dépôt qui avance n'est pas effacé"
    );
}

#[test]
fn a_type_is_the_one_told_or_the_one_of_the_name() {
    for (dite, nom, attendu) in [
        ("text/csv", "a.png", "text/csv"),
        (" Image/SVG+xml ; charset=utf-8", "a", "image/svg+xml"),
        ("", "a.png", "image/png"),
        ("", "a", "application/octet-stream"),
        ("texte", "a.pdf", "application/pdf"),
        ("a/b/c", "a.pdf", "application/pdf"),
        ("/csv", "a.pdf", "application/pdf"),
        ("text/", "a.pdf", "application/pdf"),
        ("te xt/csv", "a.pdf", "application/pdf"),
        ("text/c\r\nx: y", "a.pdf", "application/pdf"),
    ] {
        assert_eq!(sorte_de(dite, nom), attendu, "{dite:?} {nom}");
    }
    let long = format!("text/{}", "a".repeat(95));
    assert_eq!(sorte_de(&long, "a.pdf"), long);
    assert_eq!(sorte_de(&format!("{long}a"), "a.pdf"), "application/pdf");
}

#[tokio::test]
async fn a_document_is_kept_under_its_fingerprint() {
    let (_d, r) = etroit(10, 100);
    assert_eq!((r.poids(), noms(&r)), (0, vec![]), "sans dossier");
    let depose = r
        .recevoir(Some(7), &mut morceaux(&["bon", "", "jour"]))
        .await;
    assert_eq!(depose.ok().unwrap(), (BONJOUR.to_string(), 7));
    assert_eq!(contenu(&r, BONJOUR), "bonjour");
    // Le même contenu n'est gardé qu'une fois, et sa date redevient neuve.
    vieillir(&r, BONJOUR, 9999);
    let encore = r.recevoir(None, &mut morceaux(&["bonjour"])).await;
    assert_eq!(encore.ok().unwrap().0, BONJOUR);
    assert_eq!((r.poids(), noms(&r)), (7, vec![BONJOUR.to_string()]));
    assert_eq!(r.nettoyer(HEURE, || Some(HashSet::new())), 0);
    // Un document vide en est un.
    let vide = r.recevoir(Some(0), &mut morceaux(&[])).await;
    assert_eq!(contenu(&r, &vide.ok().unwrap().0), "");
}

#[tokio::test]
async fn a_failed_deposit_leaves_nothing() {
    let (_d, r) = etroit(7, 100);
    let refus = |e: Result<(String, u64), Refus>| {
        let Err(Refus(statut, texte)) = e else {
            panic!("accepté");
        };
        assert_eq!(noms(&r), Vec::<String>::new(), "{texte}");
        (statut.as_u16(), texte)
    };
    // Sept octets tiennent, pas huit, même sans l'avoir dit.
    let e = r.recevoir(None, &mut morceaux(&["bonjour", "!"])).await;
    assert_eq!(refus(e), (413, "Document trop gros : 7 o au plus.".into()));
    let e = r.recevoir(Some(4), &mut morceaux(&["bon"])).await;
    let court = "Dépôt interrompu : il manque des octets.";
    assert_eq!(refus(e), (400, court.into()));
    let mut coupe = stream::iter([Ok("bon".into()), Err("parti".to_string())]);
    let e = r.recevoir::<_, String, _>(None, &mut coupe).await;
    assert_eq!(refus(e), (400, "Dépôt interrompu : parti.".into()));
    assert!(
        r.recevoir(Some(7), &mut morceaux(&["bonjour"]))
            .await
            .is_ok()
    );
}

#[tokio::test(start_paused = true)]
async fn a_deposit_that_stops_is_given_up() {
    let (_d, r) = etroit(10, 100);
    let mut muet = stream::pending::<Morceau>();
    let Err(Refus(_, texte)) = r.recevoir(None, &mut muet).await else {
        panic!("accepté");
    };
    assert_eq!(texte, "Dépôt interrompu : plus rien n'arrive.");
    assert!(noms(&r).is_empty());
}

#[test]
fn a_folder_that_cannot_be_read_is_not_an_empty_one() {
    let (_d, r) = etroit(10, 10);
    assert!(r.tient(1, &[]).unwrap());
    std::fs::write(r.projet.join(DOSSIER), "un fichier à sa place").unwrap();
    assert!(r.tient(1, &[]).is_err());
}

#[tokio::test]
async fn a_project_has_a_bounded_place() {
    let (_d, r) = etroit(10, 10);
    r.recevoir(None, &mut morceaux(&["bonjour"]))
        .await
        .ok()
        .unwrap();
    assert!(r.tient(3, &[]).unwrap() && !r.tient(4, &[]).unwrap());
    assert!(r.tient(10, &[BONJOUR]).unwrap() && !r.tient(11, &[BONJOUR]).unwrap());
    let Err(Refus(statut, texte)) = r.recevoir(None, &mut morceaux(&["abcd"])).await else {
        panic!("accepté");
    };
    assert_eq!(statut, 507);
    assert!(texte.contains("pour 10 o. Retire"), "{texte}");
    assert_eq!(noms(&r), [BONJOUR]);
    // Déjà là, il ne prend rien de plus ; trois octets tiennent.
    assert!(r.recevoir(None, &mut morceaux(&["bonjour"])).await.is_ok());
    assert!(r.recevoir(None, &mut morceaux(&["abc"])).await.is_ok());
}

#[tokio::test]
async fn only_a_plain_file_named_by_a_fingerprint_is_read() {
    let (d, r) = etroit(10, 100);
    std::fs::write(d.path().join("secret"), "secret").unwrap();
    std::fs::create_dir(d.path().join(DOSSIER)).unwrap();
    std::fs::write(d.path().join(DOSSIER).join("autre"), "x").unwrap();
    symlink("../secret", d.path().join(DOSSIER).join(BONJOUR)).unwrap();
    for faux in ["../secret", "autre", "", BONJOUR, &"a".repeat(64)] {
        let Err(Refus(statut, _)) = r.ouvrir(faux) else {
            panic!("{faux} s'ouvre");
        };
        assert_eq!(statut, 404, "{faux}");
    }
    assert_eq!(noms(&r), ["autre"], "un lien ne compte pas");
}

#[tokio::test]
async fn what_nothing_cites_goes_after_a_while() {
    let (_d, r) = etroit(10, 100);
    let mut ids = Vec::new();
    for t in ["cite", "lache!", "neuf"] {
        ids.push(r.recevoir(None, &mut morceaux(&[t])).await.ok().unwrap().0);
    }
    let depot = r.commencer().unwrap();
    let en_cours = depot.temporaire.clone();
    // Tout est neuf : qui cite quoi ne se demande même pas.
    assert_eq!(r.nettoyer(HEURE, || panic!("demandé pour rien")), 0);
    for nom in [&ids[0], &ids[1], &en_cours] {
        vieillir(&r, nom, 3700);
    }
    let citees = || Some(HashSet::from([ids[0].clone()]));
    assert_eq!(r.a_rendre(HEURE, citees), 6);
    assert_eq!(noms(&r).len(), 4, "regarder n'efface rien");
    // On ne sait pas ce qui sert : tout reste.
    assert_eq!(
        (r.a_rendre(HEURE, || None), r.nettoyer(HEURE, || None)),
        (0, 0)
    );
    assert_eq!(r.nettoyer(HEURE, citees), 6);
    let mut restent = vec![ids[0].clone(), ids[2].clone()];
    restent.sort();
    assert_eq!(noms(&r), restent);
}

#[tokio::test]
async fn a_document_deposited_again_meanwhile_stays() {
    let (_d, r) = etroit(10, 100);
    r.recevoir(None, &mut morceaux(&["bonjour"]))
        .await
        .ok()
        .unwrap();
    vieillir(&r, BONJOUR, 9999);
    let rendus = r.nettoyer(HEURE, || {
        vieillir(&r, BONJOUR, 0);
        Some(HashSet::new())
    });
    assert_eq!((rendus, noms(&r)), (0, vec![BONJOUR.to_string()]));
}

fn humain() -> binome_core::Actor {
    binome_core::Actor {
        id: "h".into(),
        name: "Léa".into(),
        kind: ActorKind::Human,
    }
}

#[tokio::test]
async fn an_open_project_cleans_what_it_no_longer_cites() {
    let b = banc();
    let room = b.s.room(&b.projet).unwrap();
    let mut refs = Vec::new();
    for t in ["note", "bus", "passé", "rien"] {
        let r = room
            .deposer_piece(("d/a.csv", ""), None, &mut morceaux(&[t]))
            .await;
        refs.push(r.ok().unwrap());
    }
    assert_eq!(
        (refs[0].nom.as_str(), refs[0].sorte.as_str()),
        ("a.csv", "text/csv")
    );
    assert_eq!(refs[0].taille, 4);
    let ids: Vec<&str> = refs.iter().map(|r| r.document.as_str()).collect();
    let texte = format!("voir {}", ids[0]);
    room.edit(&humain(), "note", |d| {
        ops::create_note(d, "root", 0.0, 0.0, &texte)
    })
    .unwrap();
    // Le bus : la dernière valeur, et une question, qui n'en devient pas une.
    for (id, appel) in [(ids[1], false), (ids[2], true)] {
        let e = serde_json::json!({ "sujet": "s", "donnees": { "document": id },
            "de": { "id": "c", "nom": "C" }, "portee": "projet", "horodatage": 1, "appel": appel });
        let e = serde_json::from_value(e).unwrap();
        room.bus.lock().unwrap().ranger(e);
    }
    let r = room.rangement();
    for id in &ids {
        vieillir(&r, id, 90_000);
    }
    assert_eq!(room.nettoyer_pieces(DELAI), 4);
    let restent = noms(&r);
    assert_eq!(restent.len(), 3);
    assert!(!restent.contains(&ids[3].to_string()));

    // Fermé, il ne cite plus que ce qui est écrit ; il se nettoie en s'ouvrant.
    room.flush(b.s.store()).unwrap();
    drop(room);
    let citees = citees_sur_le_disque(b.s.store(), &b.projet).unwrap();
    assert!(citees.contains(ids[0]) && !citees.contains(ids[2]));
    assert_eq!(citees_sur_le_disque(b.s.store(), "rien"), None);
    let neuf = AppState::new(b.s.store().clone(), "jeton");
    neuf.room(&b.projet).unwrap();
    assert_eq!(noms(&r), [ids[0]]);
}

#[tokio::test]
async fn an_archived_project_takes_nothing_and_a_huge_document_is_refused_at_once() {
    let b = banc();
    let room = b.s.room(&b.projet).unwrap();
    let mut muet = stream::pending::<Morceau>();
    let trop = room.deposer_piece(("a", ""), Some(BORNES.document + 1), &mut muet);
    assert_eq!(trop.await.err().unwrap().0, 413);
    // La borne elle-même est permise : c'est le contenu qui manque.
    let mut court = morceaux(&["a"]);
    let juste = room.deposer_piece(("a", ""), Some(BORNES.document), &mut court);
    assert_eq!(juste.await.err().unwrap().0, 400);
    b.s.store()
        .update_project(&b.projet, |p| p.archived = true)
        .unwrap();
    let e = room
        .deposer_piece(("a", ""), None, &mut morceaux(&["a"]))
        .await;
    assert_eq!(e.err().unwrap().0, 403);
    assert!(noms(&room.rangement()).is_empty());
}

#[tokio::test]
async fn a_full_project_makes_room_first() {
    let b = banc();
    let room = b.s.room(&b.projet).unwrap();
    let r = room.rangement();
    room.deposer_piece(("a", ""), None, &mut morceaux(&["bonjour"]))
        .await
        .ok()
        .unwrap();
    // Un fichier creux : il ne prend rien, et compte pour sa taille.
    let gros = "a".repeat(64);
    let f = File::create(r.projet.join(DOSSIER).join(&gros)).unwrap();
    f.set_len(BORNES.projet - 7).unwrap();
    let un = room
        .deposer_piece(("a", ""), Some(1), &mut morceaux(&["a"]))
        .await;
    assert_eq!(un.err().unwrap().0, 507, "trop neuf pour partir");
    vieillir(&r, &gros, 700);
    let un = room
        .deposer_piece(("a", ""), Some(1), &mut morceaux(&["a"]))
        .await;
    assert!(un.is_ok());
    assert_eq!(r.poids(), 8);
}
