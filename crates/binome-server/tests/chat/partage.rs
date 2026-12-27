//! Exporter, importer, partager par l'API (docs/partage.md).

use std::sync::Arc;

use binome_core::cartes as c;
use binome_store::coffre::Trousseau;
use reqwest::Method;

use super::*;

const VALEUR: &str = "sk-partage-0123456789";

/// Un trousseau verrouillé.
pub(super) struct Verrouille;

impl Trousseau for Verrouille {
    fn read(&self, _: &str) -> Result<Option<String>, String> {
        Err("verrouillé".into())
    }
    fn write(&self, _: &str, _: &str) -> Result<(), String> {
        Err("verrouillé".into())
    }
    fn remove(&self, _: &str) -> Result<(), String> {
        Err("verrouillé".into())
    }
}

impl Env {
    pub(super) async fn appel_api(
        &self,
        methode: Method,
        chemin: &str,
        corps: Value,
    ) -> (u16, Value) {
        let r = http()
            .request(methode, format!("http://{}{chemin}", self.host))
            .header("x-binome-token", TOKEN)
            .json(&corps)
            .send()
            .await
            .unwrap();
        let statut = r.status().as_u16();
        let texte = r.text().await.unwrap();
        (statut, serde_json::from_str(&texte).unwrap_or(json!(texte)))
    }

    async fn sortir_projet(&self, options: &str) -> reqwest::Response {
        let url = format!(
            "http://{}/api/projects/{}/export{options}",
            self.host, self.project
        );
        let r = http().get(url).header("x-binome-token", TOKEN);
        r.send().await.unwrap()
    }

    async fn entrer_projet(&self, octets: Vec<u8>) -> (u16, Value) {
        let r = http()
            .post(format!("http://{}/api/importer", self.host))
            .header("x-binome-token", TOKEN)
            .body(octets)
            .send()
            .await
            .unwrap();
        let statut = r.status().as_u16();
        let texte = r.text().await.unwrap();
        (statut, serde_json::from_str(&texte).unwrap_or(json!(texte)))
    }

    fn carte_a_partager(&self, titre: &str) -> String {
        let code = c::Code {
            html: format!("<p>{VALEUR}</p>"),
            ..Default::default()
        };
        self.state
            .room(&self.project)
            .unwrap()
            .edit(&binome_core::Actor::system(), "carte", |d| {
                let place = (0.0, 0.0, 300.0, 200.0);
                c::creer(d, "root", place, titre, &code, &Default::default(), None)
            })
            .unwrap()
    }
}

#[tokio::test]
async fn a_project_goes_out_and_comes_back_over_http() {
    let e = env(vec![agent("a1", "Ada")]).await;
    e.memory_vault();
    e.secrets(
        Method::PUT,
        json!({ "project": e.project, "name": "CLE", "value": VALEUR }),
    )
    .await;
    // Ouvert et pas encore écrit : l'export prend l'état d'aujourd'hui.
    e.carte_a_partager("Météo");
    let r = e.sortir_projet("?fichiers=true&conversation=true").await;
    assert_eq!(r.status(), 200);
    let entete = |cle: &str| r.headers()[cle].to_str().unwrap().to_string();
    assert!(entete("content-disposition").contains(".binome\""));
    let ecarts = entete("x-binome-ecarts");
    assert!(ecarts.contains("secret"), "{ecarts}");
    let taille: usize = entete("content-length").parse().unwrap();
    let octets = r.bytes().await.unwrap().to_vec();
    assert_eq!(octets.len(), taille);

    let (statut, v) = e.entrer_projet(octets).await;
    assert_eq!(statut, 200, "{v}");
    assert_eq!((&v["cartes"], &v["elements"]), (&json!(1), &json!(1)));
    let id = v["projet"]["id"].as_str().unwrap();
    assert_ne!(id, e.project);
    // Le projet importé s'ouvre, sans le secret.
    let texte = e
        .state
        .room(id)
        .unwrap()
        .read(|d| serde_json::to_string(&d.get_deep_value()).unwrap());
    assert!(texte.contains("[secret CLE]") && !texte.contains(VALEUR));
    assert!(e.state.store().project(id).unwrap().secrets.is_empty());

    let (statut, v) = e.entrer_projet(b"bonjour".to_vec()).await;
    assert_eq!(statut, 400);
    assert!(v.as_str().unwrap().contains("abîmé"), "{v}");
    assert_eq!(e.state.store().list_projects().unwrap().len(), 2);
}

#[tokio::test]
async fn nothing_goes_out_when_secrets_cannot_be_checked() {
    let e = env(vec![agent("a1", "Ada")]).await;
    e.memory_vault();
    e.secrets(Method::PUT, json!({ "name": "CLE", "value": VALEUR }))
        .await;
    e.state.set_vault(Arc::new(Verrouille));
    let carte = e.carte_a_partager("Météo");
    let r = e.sortir_projet("").await;
    assert_eq!(r.status(), 409);
    assert!(r.text().await.unwrap().contains("trousseau"));
    let corps = json!({ "projet": e.project, "cartes": [carte] });
    let (statut, _) = e.appel_api(Method::POST, "/api/partage", corps).await;
    assert_eq!(statut, 409);
}

#[tokio::test]
async fn cards_flows_and_roles_are_shared_between_projects() {
    let e = env(vec![agent("a1", "Ada")]).await;
    e.memory_vault();
    e.secrets(Method::PUT, json!({ "name": "CLE", "value": VALEUR }))
        .await;
    let carte = e.carte_a_partager("Météo");
    let flux = binome_flux::Flux::lire(
        &json!({ "nom": "Tri", "noeuds": [{ "nom": "Départ", "sorte": "depart" }] }),
    )
    .unwrap();
    let flux = e
        .state
        .room(&e.project)
        .unwrap()
        .edit(&binome_core::Actor::system(), "flux", |d| {
            binome_flux::doc::creer(d, &flux)
        })
        .unwrap();
    let corps = json!({ "projet": e.project, "cartes": [carte], "flux": [flux],
        "roles": ["testeur"] });
    let (statut, fichier) = e.appel_api(Method::POST, "/api/partage", corps).await;
    assert_eq!(statut, 200, "{fichier}");
    assert_eq!(fichier["binome"], "partage");
    assert!(!fichier.to_string().contains(VALEUR));
    assert_eq!(fichier["modeles"].as_array().unwrap().len(), 2);

    let autre = e.state.store().create_project("Autre").unwrap().id;
    let ouvrir = |plus: Value| {
        let mut corps = json!({ "projet": autre, "fichier": fichier });
        for (k, v) in plus.as_object().unwrap() {
            corps[k] = v.clone();
        }
        e.appel_api(Method::POST, "/api/partage/importer", corps)
    };
    let (statut, v) = ouvrir(json!({})).await;
    assert_eq!(statut, 200, "{v}");
    let deja: Vec<_> = v["objets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| &o["deja"])
        .collect();
    assert_eq!(deja, [&json!(null), &json!(null), &json!("identique")]);
    let cles = json!({ "garder": ["modele:meteo", "modele:tri", "role:testeur"] });
    let (statut, v) = ouvrir(cles.clone()).await;
    assert_eq!((statut, &v["poses"]), (200, &json!(["Météo", "Tri"])));
    // Une deuxième fois, il n'y a plus rien à poser.
    assert_eq!(ouvrir(cles).await.1["poses"], json!([]));
    // La carte se pose dans l'autre projet.
    let pose = json!({ "canevas": "root" });
    let chemin = format!("/api/projects/{autre}/modeles/projet/meteo/poser");
    assert_eq!(e.appel_api(Method::POST, &chemin, pose).await.0, 200);

    // Pour tous les projets, et un rôle changé sous un autre nom.
    let mut change = fichier.clone();
    change["roles"][0]["prompt"] = json!("Autre consigne");
    let (_, v) = ouvrir(json!({ "fichier": change, "niveau": "commun",
        "garder": ["role:testeur"] }))
    .await;
    assert_eq!(v["poses"], json!(["Testeur 2"]));
    let roles = e.state.store().settings().unwrap().roles;
    assert_eq!(roles.last().unwrap().prompt, "Autre consigne");

    for (chemin, corps, attendu) in [
        ("/api/partage", json!({}), "au moins une chose"),
        (
            "/api/partage",
            json!({ "projet": "zz" }),
            "Projet introuvable",
        ),
        (
            "/api/partage",
            json!({ "projet": e.project, "cartes": ["zz"] }),
            "zz",
        ),
        (
            "/api/partage/importer",
            json!({ "fichier": {} }),
            "pas été partagé",
        ),
        (
            "/api/partage/importer",
            json!({ "fichier": fichier, "garder": ["modele:meteo"] }),
            "où garder",
        ),
    ] {
        let (statut, v) = e.appel_api(Method::POST, chemin, corps).await;
        assert!([400, 404].contains(&statut), "{v}");
        assert!(v.as_str().unwrap().contains(attendu), "{attendu} : {v}");
    }
    // Un projet archivé ne reçoit rien.
    e.state
        .store()
        .update_project(&autre, |p| p.archived = true)
        .unwrap();
    let (statut, _) = ouvrir(json!({ "garder": ["modele:meteo"] })).await;
    assert_eq!(statut, 403);
}
