//! La bibliothèque des modèles de flux : garder un flux dans le projet ou pour
//! tous, le reprendre ailleurs, l'oublier.

use super::*;

impl Env {
    /// Les modèles de flux gardés : niveau, id, version.
    async fn gardes(&self) -> Vec<(String, String, u64)> {
        let (statut, l) = self.flux_api("GET", "flux/modeles", Value::Null).await;
        assert_eq!(statut, 200, "{l}");
        let l = l.as_array().unwrap();
        let livres = l.iter().filter(|m| m["niveau"] == "livre").count();
        assert_eq!(livres, 17);
        assert!(l[l.len() - livres..].iter().all(|m| m["niveau"] == "livre"));
        l.iter()
            .filter(|m| m["niveau"] != "livre")
            .map(|m| {
                assert!(m["flux"]["noeuds"][0]["id"].is_string());
                let t = |c: &str| m[c].as_str().unwrap().to_string();
                (t("niveau"), t("id"), m["version"].as_u64().unwrap())
            })
            .collect()
    }

    async fn garder(&self, flux: &str, niveau: &str) -> (u16, Value) {
        let corps = json!({ "flux": flux, "niveau": niveau });
        self.flux_api("POST", "flux/modeles", corps).await
    }
}

fn lit(nom: &str) -> Value {
    suite(
        nom,
        json!({ "declencheurs": [{ "genre": "commande" }] }),
        vec![
            etape("Lire", "lire", json!({ "element": "e1" })),
            resultat("ok"),
        ],
    )
}

#[tokio::test]
async fn a_flow_is_kept_for_the_project_or_for_all() {
    let e = env(two_agents()).await;
    assert!(e.gardes().await.is_empty());
    let f = e.flux(lit("À garder"));
    let garde = |v: u64| (200, json!({ "id": "a-garder", "version": v }));
    assert_eq!(e.garder(&f, "projet").await, garde(1));
    assert_eq!(e.garder(&f, "projet").await, garde(2));
    assert_eq!(e.garder(&f, "commun").await, garde(1));
    let ligne = |n: &str, v| (n.to_string(), "a-garder".to_string(), v);
    assert_eq!(
        e.gardes().await,
        [ligne("projet", 2), ligne("commun", 1)],
        "le projet d'abord"
    );
    // Pour tous les projets, il oublie ce qui n'existe que dans celui-ci.
    let (_, l) = e.flux_api("GET", "flux/modeles", Value::Null).await;
    let params = |i: usize| l[i]["flux"]["noeuds"][1]["params"].clone();
    assert_eq!(params(0), json!({ "element": "e1" }));
    assert_eq!(params(1), json!({}));

    // Un autre projet ne voit que le commun.
    let autre = e.state.store().create_project("Autre").unwrap().id;
    let url = format!("http://{}/api/projects/{autre}/flux/modeles", e.host);
    let r = http().get(url).header("x-binome-token", TOKEN).send();
    let l: Value = r.await.unwrap().json().await.unwrap();
    assert_eq!(l[0]["niveau"], "commun");
    assert_eq!(l[1]["niveau"], "livre");

    // Ce ne sont pas des cartes à poser.
    let (_, cartes) = e.flux_api("GET", "modeles", Value::Null).await;
    let l = cartes.as_array().unwrap();
    assert!(l.iter().all(|m| m["id"] != "a-garder"));
    let pose = json!({ "canevas": "root" });
    let r = e.flux_api("POST", "modeles/projet/a-garder/poser", pose);
    assert_eq!(r.await.0, 404);

    let oublier = |niveau: &str| format!("modeles/{niveau}/a-garder");
    for (niveau, statut) in [("projet", 204), ("projet", 404), ("commun", 204)] {
        let r = e.flux_api("DELETE", &oublier(niveau), Value::Null).await;
        assert_eq!(r.0, statut, "{niveau}");
    }
    assert!(e.gardes().await.is_empty());
}

#[tokio::test]
async fn a_flow_is_not_kept_over_a_card_nor_before_being_read() {
    let e = env(two_agents()).await;
    let erreur = |r: (u16, Value)| {
        assert_eq!(r.0, 400);
        r.1.as_str().unwrap().to_string()
    };
    let carte = binome_core::modeles::Modele::lire(
        &json!({ "id": "tri", "nom": "Tri", "version": 1, "html": "<p>" }),
    )
    .unwrap();
    e.state.store().enregistrer_modele(&carte).unwrap();
    let f = e.flux(lit("Tri"));
    assert_eq!(
        erreur(e.garder(&f, "commun").await),
        "« Tri » est déjà le nom d'un modèle de carte : choisis-en un autre."
    );
    // L'inverse aussi : une carte n'écrase pas un flux.
    assert_eq!(e.garder(&f, "projet").await.0, 200);
    let r = e
        .ok(
            "a1",
            "creer_carte",
            json!({ "titre": "Bouton", "html": "<p>", "x": 0, "y": 0 }),
        )
        .await;
    let id = r.split_whitespace().nth(1).unwrap().to_string();
    let corps = json!({ "carte": id, "nom": "tri", "niveau": "projet" });
    let r = e.flux_api("POST", "modeles", corps).await;
    assert_eq!(
        erreur(r),
        "« Tri » est déjà le nom d'un modèle de flux : choisis-en un autre."
    );
    assert!(erreur(e.garder("absent", "projet").await).contains("absent"));
    assert_eq!(
        erreur(e.garder(&f, "livre").await),
        "Les modèles livrés ne changent pas."
    );
    let louche = e.flux(lit("Louche"));
    e.salle()
        .edit(&humain(), "test", |d| {
            doc::signer(d, &louche, Some(("a1", "Assistant")), true)
        })
        .unwrap();
    assert_eq!(
        erreur(e.garder(&louche, "projet").await),
        "Relis et valide ce flux avant d'en faire un modèle."
    );
}

#[tokio::test]
async fn an_agent_reads_the_models_of_the_library() {
    let e = env(two_agents()).await;
    let mut v = lit("Avis croisés");
    v["description"] = json!("Le mien.");
    let f = e.flux(v);
    e.garder(&f, "projet").await;
    let l = e.ok("a1", "lister_flux", json!({})).await;
    assert!(l.contains("modele:avis-croises (Le mien.)"), "{l}");
    assert!(l.contains("modele:juges-avant-de-finir (Quand"), "{l}");
    // Celui du projet passe avant celui de Binome.
    let lu = e
        .ok("a1", "lire_flux", json!({ "nom": "modele:avis-croises" }))
        .await;
    assert!(lu.contains("Le mien."), "{lu}");
    let lu = e
        .fails("a1", "lire_flux", json!({ "nom": "modele:absent" }))
        .await;
    assert!(lu.contains("Pas de modèle « absent »"), "{lu}");
}
