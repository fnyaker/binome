//! Sauvegardes et format des projets, par l'API et le planificateur (voir
//! `docs/sauvegardes.md`).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use binome_core::schema::ROOT_CANVAS;
use binome_core::{Actor, ops};
use binome_server::AppState;
use binome_store::sauvegardes::{Depot, Raison};
use binome_store::{Settings, Store};
use reqwest::Method;
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio::net::TcpListener;

const TOKEN: &str = "test-token";

struct Banc {
    dir: tempfile::TempDir,
    hote: String,
    state: AppState,
    depot: Depot,
}

impl Banc {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("projets")).unwrap();
        let depot = Depot::new(dir.path().join("sauvegardes"));
        store
            .save_settings(&Settings {
                backup_dir: Some(depot.dossier().to_str().unwrap().into()),
                ..Settings::default()
            })
            .unwrap();
        let state = AppState::new(store, TOKEN);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let hote = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
        tokio::spawn(binome_server::serve(listener, state.clone()));
        Self {
            dir,
            hote,
            state,
            depot,
        }
    }

    async fn api(&self, methode: Method, chemin: &str, corps: Option<Value>) -> (u16, Value) {
        let mut r = reqwest::Client::new()
            .request(methode, format!("http://{}{chemin}", self.hote))
            .header("x-binome-token", TOKEN);
        if let Some(c) = corps {
            r = r.json(&c);
        }
        let r = r.send().await.unwrap();
        let statut = r.status().as_u16();
        let texte = r.text().await.unwrap();
        (
            statut,
            serde_json::from_str(&texte).unwrap_or(Value::String(texte)),
        )
    }

    fn projets(&self) -> PathBuf {
        self.dir.path().join("projets")
    }

    fn note(&self, id: &str, texte: &str) {
        self.state
            .room(id)
            .unwrap()
            .edit(&Actor::system(), "note", |d| {
                ops::create_note(d, ROOT_CANVAS, 0.0, 0.0, texte)
            })
            .unwrap();
    }

    fn contenu(&self, id: &str) -> String {
        self.state
            .room(id)
            .unwrap()
            .read(|d| serde_json::to_string(&d.get_deep_value()).unwrap())
    }

    fn regler(&self, f: impl FnOnce(&mut Settings)) {
        let mut s = self.state.store().settings().unwrap();
        f(&mut s);
        self.state.store().save_settings(&s).unwrap();
    }

    fn dues(&self, heures: i64) {
        self.state
            .sauvegardes_dues(OffsetDateTime::now_utc() + time::Duration::hours(heures));
    }

    fn raisons(&self, id: &str) -> Vec<Raison> {
        self.depot.lister(id).iter().map(|s| s.raison).collect()
    }
}

#[tokio::test]
async fn an_open_project_is_restored_in_one_click() {
    let b = Banc::new().await;
    let id = b.state.store().create_project("Pont").unwrap().id;
    // Pas encore écrite sur le disque : la sauvegarde l'a quand même.
    b.note(&id, "Première idée");
    let (statut, faite) = b
        .api(
            Method::POST,
            &format!("/api/projects/{id}/sauvegardes"),
            None,
        )
        .await;
    assert_eq!((statut, &faite["raison"]), (201, &json!("manuelle")));
    let nom = faite["nom"].as_str().unwrap();

    b.note(&id, "Une erreur");
    let ancienne = b.state.room(&id).unwrap();
    let (statut, info) = b
        .api(
            Method::POST,
            &format!("/api/sauvegardes/{id}/{nom}/restaurer"),
            None,
        )
        .await;
    assert_eq!((statut, &info["name"]), (200, &json!("Pont")));
    assert!(ancienne.is_closed(), "les fenêtres ouvertes sont prévenues");
    let contenu = b.contenu(&id);
    assert!(contenu.contains("Première idée") && !contenu.contains("Une erreur"));

    // Se tromper de sauvegarde se rattrape : l'état d'avant est gardé.
    assert_eq!(
        b.raisons(&id),
        [Raison::AvantRestauration, Raison::Manuelle]
    );
    let avant = b.depot.lister(&id)[0].nom.clone();
    let (statut, _) = b
        .api(
            Method::POST,
            &format!("/api/sauvegardes/{id}/{avant}/restaurer"),
            None,
        )
        .await;
    assert_eq!(statut, 200);
    assert!(b.contenu(&id).contains("Une erreur"));
}

#[tokio::test]
async fn the_list_names_every_project_even_deleted() {
    let b = Banc::new().await;
    let garde = b.state.store().create_project("Gardé").unwrap().id;
    let perdu = b.state.store().create_project("Perdu").unwrap().id;
    b.note(&perdu, "À retrouver");
    b.api(
        Method::POST,
        &format!("/api/projects/{perdu}/sauvegardes"),
        None,
    )
    .await;
    let (statut, _) = b
        .api(
            Method::DELETE,
            &format!("/api/projects/{perdu}"),
            Some(json!({ "confirm": "supprimer perdu" })),
        )
        .await;
    assert_eq!(statut, 204);

    let (_, liste) = b.api(Method::GET, "/api/sauvegardes", None).await;
    assert_eq!(liste["dossier"], json!(b.depot.dossier()));
    let projets = liste["projets"].as_array().unwrap();
    assert_eq!(projets.len(), 2);
    assert_eq!(
        projets[0],
        json!({ "id": garde, "nom": "Gardé", "existe": true, "sauvegardes": [], "erreur": null })
    );
    assert_eq!(
        (&projets[1]["nom"], &projets[1]["existe"]),
        (&json!("Perdu"), &json!(false))
    );
    let nom = projets[1]["sauvegardes"][0]["nom"].as_str().unwrap();

    // Un projet qui existe garde son nom actuel, pas celui de sa sauvegarde.
    b.api(
        Method::POST,
        &format!("/api/projects/{garde}/sauvegardes"),
        None,
    )
    .await;
    let copie = b.depot.lister(&garde)[0].nom.clone();
    let fiche = b
        .depot
        .dossier()
        .join(&garde)
        .join(copie)
        .join("sauvegarde.json");
    let texte = std::fs::read_to_string(&fiche).unwrap();
    std::fs::write(&fiche, texte.replace("Gardé", "Ancien nom")).unwrap();
    assert_eq!(b.depot.lister(&garde)[0].projet, "Ancien nom");
    let (_, liste) = b.api(Method::GET, "/api/sauvegardes", None).await;
    assert_eq!(liste["projets"][0]["nom"], "Gardé");

    let chemin = format!("/api/sauvegardes/{perdu}/{nom}");
    let (statut, _) = b
        .api(Method::POST, &format!("{chemin}/restaurer"), None)
        .await;
    assert_eq!(statut, 200);
    assert!(b.contenu(&perdu).contains("À retrouver"));

    assert_eq!(b.api(Method::DELETE, &chemin, None).await.0, 204);
    assert!(b.depot.lister(&perdu).is_empty());
    assert_eq!(b.api(Method::DELETE, &chemin, None).await.0, 404);
    assert_eq!(
        b.api(Method::POST, &format!("{chemin}/restaurer"), None)
            .await
            .0,
        404
    );
    assert_eq!(
        b.api(Method::POST, "/api/projects/inconnu/sauvegardes", None)
            .await
            .0,
        404
    );
}

#[tokio::test]
async fn a_damaged_project_can_still_be_restored() {
    let b = Banc::new().await;
    let id = b.state.store().create_project("Abîmé").unwrap().id;
    let (_, faite) = b
        .api(
            Method::POST,
            &format!("/api/projects/{id}/sauvegardes"),
            None,
        )
        .await;
    fs::write(b.projets().join(&id).join("projet.loro"), "abîmé").unwrap();

    // La panne se voit, et n'efface pas la bonne sauvegarde.
    b.dues(0);
    let (_, liste) = b.api(Method::GET, "/api/sauvegardes", None).await;
    let erreur = liste["projets"][0]["erreur"].as_str().unwrap();
    assert!(erreur.starts_with("la sauvegarde est abîmée"), "{erreur}");
    let (statut, message) = b
        .api(
            Method::POST,
            &format!("/api/projects/{id}/sauvegardes"),
            None,
        )
        .await;
    assert_eq!(statut, 409);
    assert!(
        message
            .as_str()
            .unwrap()
            .starts_with("la sauvegarde est abîmée")
    );

    let nom = faite["nom"].as_str().unwrap();
    let (statut, _) = b
        .api(
            Method::POST,
            &format!("/api/sauvegardes/{id}/{nom}/restaurer"),
            None,
        )
        .await;
    assert_eq!(statut, 200);
    assert!(b.contenu(&id).contains("Abîmé"));
    // Une sauvegarde réussie efface l'erreur.
    b.note(&id, "Neuf");
    b.dues(0);
    let (_, liste) = b.api(Method::GET, "/api/sauvegardes", None).await;
    assert_eq!(liste["projets"][0]["erreur"], Value::Null);
}

#[tokio::test]
async fn automatic_backups_follow_the_interval_of_each_project() {
    let b = Banc::new().await;
    let jour = b.state.store().create_project("Chaque jour").unwrap().id;
    let jamais = b.state.store().create_project("Jamais").unwrap().id;
    b.state
        .store()
        .update_project(&jamais, |p| p.overrides.backup_every = Some(0))
        .unwrap();
    fs::create_dir_all(b.projets().join(&jour).join("espace-agents/tampon")).unwrap();
    fs::write(b.projets().join(&jour).join("espace-agents/a.txt"), "a").unwrap();
    b.regler(|s| s.backup_exclude = vec!["tampon".into()]);

    b.dues(0);
    assert_eq!(b.raisons(&jour), [Raison::Automatique]);
    assert!(b.raisons(&jamais).is_empty());
    let premiere = b
        .depot
        .dossier()
        .join(&jour)
        .join(&b.depot.lister(&jour)[0].nom);
    assert!(premiere.join("espace-agents/a.txt").exists());
    assert!(!premiere.join("espace-agents/tampon").exists());

    b.note(&jour, "un");
    b.dues(23);
    assert_eq!(b.raisons(&jour).len(), 1, "pas encore");
    b.dues(24);
    assert_eq!(b.raisons(&jour).len(), 2);
    // Rien de nouveau : pas de copie, et la prochaine attend son tour.
    b.dues(48);
    assert_eq!(b.raisons(&jour).len(), 2);
    b.note(&jour, "deux");
    b.dues(49);
    assert_eq!(b.raisons(&jour).len(), 2);
    b.dues(72);
    assert_eq!(b.raisons(&jour).len(), 3);
    // La rotation suit : un seul jour gardé, aucune semaine.
    b.regler(|s| (s.backup_days, s.backup_weeks) = (1, 0));
    b.note(&jour, "trois");
    b.dues(24 * 10);
    assert_eq!(b.raisons(&jour).len(), 1);

    // Sans les fichiers, réglé pour ce projet.
    b.state
        .store()
        .update_project(&jour, |p| p.overrides.backup_files = Some(false))
        .unwrap();
    b.dues(24 * 12);
    assert!(!b.depot.lister(&jour)[0].avec_fichiers);
}

#[tokio::test]
async fn the_engine_makes_the_backups_by_itself() {
    let b = Banc::new().await;
    let id = b.state.store().create_project("Seul").unwrap().id;
    b.state.planifier_sauvegardes(Duration::from_millis(20));
    for _ in 0..200 {
        if !b.depot.lister(&id).is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("aucune sauvegarde");
}

#[tokio::test]
async fn an_old_project_is_converted_when_it_opens() {
    let b = Banc::new().await;
    let modele = Path::new(env!("CARGO_MANIFEST_DIR")).join("../binome-store/tests/formats/v1");
    let index: Value =
        serde_json::from_slice(&fs::read(modele.join("project.json")).unwrap()).unwrap();
    let id = index["id"].as_str().unwrap();
    fs::create_dir_all(b.projets().join(id)).unwrap();
    for f in fs::read_dir(modele).unwrap() {
        let f = f.unwrap();
        fs::copy(f.path(), b.projets().join(id).join(f.file_name())).unwrap();
    }
    assert!(b.contenu(id).contains("Une note d'avant"));
    assert_eq!(b.raisons(id), [Raison::Conversion]);
    assert_eq!(
        b.state.store().project(id).unwrap().format,
        binome_store::format::FORMAT_ACTUEL
    );
}

#[tokio::test]
async fn a_newer_project_refuses_every_change() {
    let b = Banc::new().await;
    let actuel = b.state.store().create_project("Actuel").unwrap().id;
    assert!(!b.state.room(&actuel).unwrap().lecture_seule());
    let id = b.state.store().create_project("Du futur").unwrap().id;
    let index = b.projets().join(&id).join("project.json");
    let mut v: Value = serde_json::from_slice(&fs::read(&index).unwrap()).unwrap();
    v["format"] = json!(999);
    fs::write(&index, v.to_string()).unwrap();
    let avant = fs::read(b.projets().join(&id).join("projet.loro")).unwrap();

    let (_, projets) = b.api(Method::GET, "/api/projects", None).await;
    let futur = projets.as_array().unwrap().iter().find(|p| p["id"] == *id);
    assert_eq!(futur.unwrap()["readOnly"], json!(true));
    let room = b.state.room(&id).unwrap();
    assert!(room.lecture_seule());
    assert!(b.contenu(&id).contains("Du futur"));
    let refus = room
        .edit(&Actor::system(), "note", |d| {
            ops::create_note(d, ROOT_CANVAS, 0.0, 0.0, "x")
        })
        .unwrap_err();
    assert_eq!(refus.to_string(), "projet ouvert en lecture seule");
    assert!(room.apply_remote(1, &Actor::system(), b"").is_err());
    let (statut, message) = b
        .api(
            Method::PUT,
            &format!("/api/projects/{id}/settings"),
            Some(json!({ "agents": [] })),
        )
        .await;
    assert_eq!(statut, 409);
    assert!(message.as_str().unwrap().contains("lecture seule"));
    let recette = format!("/api/projects/{id}/recettes/tester/lancer");
    let (statut, message) = b.api(Method::POST, &recette, None).await;
    assert_eq!(statut, 409);
    assert!(message.to_string().contains("lecture seule"), "{message}");
    assert_eq!(
        fs::read(b.projets().join(&id).join("projet.loro")).unwrap(),
        avant
    );
}

#[tokio::test]
async fn the_backup_folder_is_checked_and_never_shared() {
    let b = Banc::new().await;
    let (_, mut s) = b.api(Method::GET, "/api/settings", None).await;
    fs::create_dir_all(b.depot.dossier()).unwrap();
    s["extraFolders"] = json!([{ "path": b.depot.dossier(), "name": "copies", "write": true }]);
    let (statut, message) = b.api(Method::PUT, "/api/settings", Some(s.clone())).await;
    assert_eq!(statut, 400);
    assert!(
        message
            .as_str()
            .unwrap()
            .contains("dossier des sauvegardes")
    );
    s["extraFolders"] = json!([]);
    s["backupDir"] = json!(b.projets().join("x"));
    let (statut, message) = b.api(Method::PUT, "/api/settings", Some(s)).await;
    assert_eq!(
        (statut, message),
        (
            400,
            json!("les sauvegardes ne peuvent pas être dans le dossier des projets")
        )
    );
}

#[tokio::test]
async fn old_automatic_backups_go_and_the_last_one_stays() {
    let b = Banc::new().await;
    let id = b.state.store().create_project("Pont").unwrap().id;
    b.note(&id, "un");
    let chemin = format!("/api/projects/{id}/sauvegardes");
    b.api(Method::POST, &chemin, None).await;
    b.note(&id, "deux");
    b.dues(30);
    b.note(&id, "trois");
    b.dues(60);
    assert_eq!(b.raisons(&id).len(), 3);
    let ligne = async || {
        let (statut, v) = b.api(Method::GET, "/api/place", None).await;
        assert_eq!(statut, 200, "{v}");
        let postes = v["postes"].as_array().unwrap().clone();
        let p = postes.into_iter().find(|p| p["cle"] == "sauvegardes");
        p.unwrap()["lignes"][0].clone()
    };
    let l = ligne().await;
    assert_eq!(
        (&l["nom"], &l["detail"]),
        (&json!("Pont"), &json!("3 sauvegardes"))
    );
    let perte = l["perte"].as_str().unwrap();
    assert!(
        perte.starts_with("1 ancienne sauvegarde automatique.")
            && perte.contains("2 copies restent"),
        "{perte}"
    );
    let corps = json!({ "cle": format!("sauvegardes:{id}") });
    let (statut, fait) = b
        .api(Method::POST, "/api/place/nettoyer", Some(corps.clone()))
        .await;
    assert_eq!((statut, &fait["rendus"]), (200, &l["rendus"]));
    assert_eq!(b.raisons(&id), [Raison::Automatique, Raison::Manuelle]);
    assert!(ligne().await["sert"].is_string());
    let (statut, _) = b
        .api(Method::POST, "/api/place/nettoyer", Some(corps))
        .await;
    assert_eq!(statut, 409);
    // Le projet supprimé, ses copies disent de qui elles étaient.
    b.state.store().trash_project(&id).unwrap();
    assert_eq!(ligne().await["nom"], "Pont (supprimé)");
}
