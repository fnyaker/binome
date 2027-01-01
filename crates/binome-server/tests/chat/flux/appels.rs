//! L'appel depuis l'extérieur : son adresse secrète, ce qu'elle accepte, ce
//! qu'elle refuse, et ce qui n'en garde jamais la trace.

use super::*;

impl Env {
    /// L'adresse neuve du flux, sans son hôte.
    async fn adresse(&self, flux: &str) -> String {
        let (statut, r) = self
            .flux_api("POST", &format!("flux/{flux}/adresse"), Value::Null)
            .await;
        assert_eq!(statut, 200, "{r}");
        assert!(r["cree"].is_string() && r["dernier"].is_null(), "{r}");
        let adresses = r["adresses"].as_array().unwrap();
        assert_eq!(adresses.len(), 1, "l'accès distant est fermé");
        let a = adresses[0].as_str().unwrap();
        assert!(a.starts_with("http://127.0.0.1:"), "{a}");
        let (_, chemin) = a.split_once("/api/appels/").unwrap();
        assert!(chemin.rsplit('/').next().unwrap().len() == 64, "{chemin}");
        format!("/api/appels/{chemin}")
    }

    /// Appelle sans aucun jeton, comme le fait un autre logiciel.
    async fn appeler(&self, chemin: &str, corps: impl Into<String>) -> (u16, String) {
        let r = http()
            .post(format!("http://{}{chemin}", self.host))
            .body(corps.into())
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }
}

fn appele(champs: Value, valeur: &str) -> Value {
    let depart = json!({ "champs": champs, "declencheurs": [{ "genre": "appel_exterieur" }] });
    suite("Reçoit", depart, vec![resultat(valeur)])
}

#[tokio::test]
async fn a_secret_address_starts_its_flow_and_nothing_keeps_the_secret() {
    let e = env(two_agents()).await;
    let f = e.flux(appele(
        json!([{ "nom": "n", "type": "nombre" }]),
        "{{ entree.n }} {{ entree.corps.x }} {{ entree.declencheur }}",
    ));
    // Éteint par défaut.
    let route = format!("flux/{f}/adresse");
    assert_eq!(
        e.flux_api("GET", &route, Value::Null).await,
        (200, Value::Null)
    );
    let (projet, faux) = (&e.project, "a".repeat(64));
    let inconnue = (404, "Adresse inconnue.".to_string());
    let essai = format!("/api/appels/{projet}/{f}/{faux}");
    assert_eq!(e.appeler(&essai, "{}").await, inconnue);

    let adresse = e.adresse(&f).await;
    let (statut, r) = e
        .appeler(&adresse, r#"{"n": "4", "x": "oui", "declencheur": "main"}"#)
        .await;
    assert_eq!(statut, 202, "{r}");
    let r: Value = serde_json::from_str(&r).unwrap();
    let r = e.fini(r["execution"].as_str().unwrap()).await;
    assert_eq!(r["sortie"], "4 oui appel_exterieur");
    assert_eq!(r["origine"], json!({ "genre": "appel_exterieur" }));
    // Rejouée par l'humain, elle garde ce qui l'avait lancée.
    let chemin = format!("flux/executions/{}/relancer", r["id"].as_str().unwrap());
    let (statut, x) = e.flux_api("POST", &chemin, json!({})).await;
    assert_eq!(statut, 200, "{x}");
    let r2 = e.fini(x["execution"].as_str().unwrap()).await;
    assert_eq!(r2["origine"], json!({ "genre": "main" }));
    assert_eq!(r2["sortie"], r["sortie"]);
    let vue = e.flux_api("GET", &route, Value::Null).await.1;
    assert!(vue["dernier"].is_string(), "{vue}");
    assert!(
        vue.get("adresses").is_none(),
        "montrée une seule fois : {vue}"
    );

    // Un appel d'une autre minute se note à son tour.
    let ancien = "2026-01-02T03:04:05Z";
    let vieillir = |l: &mut std::collections::BTreeMap<String, binome_store::appels::Adresse>| {
        l.get_mut(&f).unwrap().dernier = Some(ancien.into());
    };
    e.state.store().changer_appels(projet, vieillir).unwrap();
    assert_eq!(e.appeler(&adresse, r#"{"n": 1}"#).await.0, 202);
    let vue = e.flux_api("GET", &route, Value::Null).await.1;
    assert!(vue["dernier"].as_str().unwrap() > ancien, "{vue}");

    // Un autre secret, un autre flux, un autre projet : la même réponse.
    assert_eq!(e.appeler(&essai, "{}").await, inconnue);
    let secret = adresse.rsplit('/').next().unwrap().to_string();
    for chemin in [
        format!("/api/appels/{projet}/autre/{secret}"),
        format!("/api/appels/autre/{f}/{secret}"),
        format!("/api/appels/..%2F{projet}/{f}/{secret}"),
    ] {
        assert_eq!(e.appeler(&chemin, "{}").await, inconnue, "{chemin}");
    }
    // Le secret n'est nulle part sur le disque, ni dans le fil.
    e.salle().flush(e.state.store()).unwrap();
    let mut vus = 0;
    for f in walkdir::WalkDir::new(e.data.path()).into_iter().flatten() {
        if f.file_type().is_file() {
            let octets = std::fs::read(f.path()).unwrap();
            let trouve = octets.windows(64).any(|o| o == secret.as_bytes());
            assert!(!trouve, "{}", f.path().display());
            vus += 1;
        }
    }
    assert!(vus > 3);
    assert!(!e.quiet().await.to_string().contains(&secret));

    // Une nouvelle remplace l'ancienne ; retirée, elle ne vaut plus rien.
    let neuve = e.adresse(&f).await;
    assert_eq!(e.appeler(&adresse, "{}").await, inconnue);
    assert_eq!(e.appeler(&neuve, r#"{"n": 1}"#).await.0, 202);
    assert_eq!(e.flux_api("DELETE", &route, Value::Null).await.0, 204);
    assert_eq!(e.appeler(&neuve, r#"{"n": 1}"#).await, inconnue);
    assert_eq!(e.flux_api("GET", &route, Value::Null).await.1, Value::Null);
}

#[tokio::test]
async fn an_address_says_why_nothing_starts() {
    let e = env(two_agents()).await;
    let flux = appele(json!([{ "nom": "n", "type": "nombre" }]), "ok");
    let f = e.flux(flux.clone());
    let a = e.adresse(&f).await;
    let dit = async |corps: String, statut: u16, texte: &str| {
        let (s, t) = e.appeler(&a, corps).await;
        assert!(s == statut && t.contains(texte), "{s} {t}");
    };
    dit("{".into(), 400, "pas du JSON").await;
    dit("".into(), 400, "« n » manque").await;
    dit("[1]".into(), 400, "« n » manque").await;
    dit(format!("\"{}\"", "a".repeat(262_143)), 413, "256 Kio").await;
    dit(format!("\"{}\"", "a".repeat(262_142)), 400, "« n »").await;
    assert_eq!(
        e.flux_api("POST", "flux/inconnu/adresse", Value::Null)
            .await
            .0,
        409
    );

    // Hors service, puis à valider, puis après un arrêt d'urgence.
    let bon = r#"{"n": 1}"#.to_string();
    let salle = e.salle();
    let service = |actif: bool| {
        salle
            .edit(&humain(), "service", |d| {
                use binome_core::loro::{Container, ValueOrContainer};
                let Some(ValueOrContainer::Container(Container::Map(m))) =
                    d.get_map("flux").get(&f)
                else {
                    panic!("flux")
                };
                m.insert("actif", actif)
                    .map_err(binome_core::CoreError::from)
            })
            .unwrap();
    };
    let signer = |a_valider: bool| {
        salle
            .edit(&humain(), "signé", |d| {
                doc::signer(d, &f, Some(("a1", "Assistant")), a_valider)
            })
            .unwrap();
    };
    service(false);
    dit(bon.clone(), 409, "hors service").await;
    // Réessayer plus tard n'y changerait rien : la réponse ne le propose pas.
    let r = http()
        .post(format!("http://{}{a}", e.host))
        .body(bon.clone())
        .send()
        .await
        .unwrap();
    assert!(r.headers().get("retry-after").is_none());
    service(true);
    signer(true);
    dit(bon.clone(), 409, "validé").await;
    signer(false);
    e.state.emergency_stop(Some(&e.project)).await;
    dit(bon.clone(), 409, "pour l'instant").await;

    // Le flux supprimé, l'adresse ne mène plus à rien.
    salle
        .edit(&humain(), "supprimé", |d| doc::supprimer(d, &f))
        .unwrap();
    dit(bon, 404, "inconnue").await;
    // À la prochaine ouverture du projet, elle est oubliée.
    let store = Store::open(e.data.path()).unwrap();
    assert_eq!(store.appels(&e.project).unwrap().len(), 1);
    store
        .save_snapshot(&e.project, &salle.read(|d| d.fork()))
        .unwrap();
    AppState::new(store.clone(), TOKEN)
        .room(&e.project)
        .unwrap();
    assert!(store.appels(&e.project).unwrap().is_empty());
}

#[tokio::test]
async fn an_address_called_too_often_waits() {
    let e = env(two_agents()).await;
    let f = e.flux(appele(json!([]), "ok"));
    let a = e.adresse(&f).await;
    for _ in 0..20 {
        assert_eq!(e.appeler(&a, "").await.0, 202);
    }
    let r = http()
        .post(format!("http://{}{a}", e.host))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 429);
    assert_eq!(r.headers()["retry-after"], "60");
    assert_eq!(e.appeler(&a, "").await.0, 429);
    let h = e.quiet().await;
    let dits = texts(&h, "Binome");
    assert_eq!(dits.len(), 1, "dit une fois : {dits:?}");
    assert!(dits[0].contains("20 fois en une minute"), "{dits:?}");

    // Le projet supprimé, il ne reste rien de ses adresses.
    let store = e.state.store();
    assert_eq!(store.appels(&e.project).unwrap().len(), 1);
    let nom = store.project(&e.project).unwrap().name;
    let confirm = binome_store::settings::delete_phrase(&nom);
    let r = http()
        .delete(format!("http://{}/api/projects/{}", e.host, e.project))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "confirm": confirm }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 204);
    assert!(store.appels(&e.project).unwrap().is_empty());
    assert_eq!(e.appeler(&a, "").await.0, 404);
}
