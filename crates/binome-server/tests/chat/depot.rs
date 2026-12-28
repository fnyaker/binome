//! Git par l'API de la carte « Code » et par les outils des agents (chantier 7,
//! `docs/code.md` § 4 et 5). Le détail, dont ce qui protège le PC, est dans
//! `src/depot/tests.rs`.

use super::fichiers::{is_permission, json_de};
use super::securite::app_approval;
use super::*;

impl Env {
    /// `<methode> …/code/git<reste>` : le statut et le corps.
    async fn git(&self, methode: &str, reste: &str, corps: Value) -> (u16, String) {
        let url = format!(
            "http://{}/api/projects/{}/code/git{reste}",
            self.host, self.project
        );
        let mut r = http()
            .request(methode.parse().unwrap(), url)
            .header("x-binome-token", TOKEN);
        if methode == "POST" {
            r = r.json(&corps);
        }
        let r = r.send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    async fn git_ok(&self, methode: &str, reste: &str, corps: Value) -> Value {
        let (statut, corps) = self.git(methode, reste, corps).await;
        assert_eq!(statut, 200, "{methode} {reste} : {corps}");
        json_de(&corps)
    }
}

#[tokio::test]
async fn the_code_card_drives_git() {
    let e = env(two_agents()).await;
    assert_eq!(e.git_ok("GET", "", json!({})).await["etat"], "absent");
    e.ecrire_fichier("src/a.rs", "un\n");
    let etat = e.git_ok("POST", "/depot", json!({})).await;
    assert_eq!(
        (&etat["etat"], &etat["identite"]),
        (&json!("pret"), &Value::Null)
    );
    assert_eq!(
        etat["fichiers"],
        json!([{ "chemin": "src/a.rs", "genre": "cree", "de": null }])
    );
    let deja = e.git("POST", "/depot", json!({})).await;
    assert_eq!(deja, (409, "Ce dossier a déjà un dépôt Git.".into()));

    // Sans identité, un commit la demande ; donnée, elle est gardée.
    let commit = json!({ "message": "Premier", "chemins": ["src/a.rs"] });
    let sans = e.git("POST", "/commit", commit.clone()).await;
    assert_eq!(
        sans,
        (
            409,
            "Git ne sait pas qui est l'auteur : donne ton nom et ton adresse e-mail.".into()
        )
    );
    let mut avec = commit;
    avec["identite"] = json!({ "nom": "Ada", "email": "ada@ici" });
    let etat = e.git_ok("POST", "/commit", avec).await;
    assert_eq!(
        etat["identite"],
        json!({ "nom": "Ada", "email": "ada@ici" })
    );
    assert_eq!(etat["fichiers"], json!([]));
    let c = &etat["commits"][0];
    assert_eq!(
        (&c["titre"], &c["auteur"], &c["pousse"]),
        (&json!("Premier"), &json!("Ada"), &json!(false))
    );
    // Une page de réglages restée ouverte ne l'efface pas.
    let mut reglages = serde_json::to_value(e.state.store().settings().unwrap()).unwrap();
    reglages.as_object_mut().unwrap().remove("gitIdentity");
    let r = http()
        .put(format!("http://{}/api/settings", e.host))
        .header("x-binome-token", TOKEN)
        .json(&reglages)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let gardee = e.state.store().settings().unwrap().git_identity;
    assert_eq!(gardee.unwrap().email, "ada@ici");
    // Une moitié d'auteur n'en est pas un ; vidé, il s'oublie.
    for (email, code, reste) in [("x@y", 400, Some("ada@ici")), ("", 200, None)] {
        reglages["gitIdentity"] = json!({ "name": "", "email": email });
        let r = http()
            .put(format!("http://{}/api/settings", e.host))
            .header("x-binome-token", TOKEN)
            .json(&reglages);
        assert_eq!(r.send().await.unwrap().status(), code);
        let gardee = e.state.store().settings().unwrap().git_identity;
        assert_eq!(gardee.as_ref().map(|i| i.email.as_str()), reste);
    }

    let id = c["id"].as_str().unwrap();
    assert_eq!(
        e.git_ok("GET", &format!("/commits/{id}"), json!({})).await,
        json!({
            "message": "Premier",
            "fichiers": [
                { "chemin": "src/a.rs", "genre": "cree", "plus": 1, "moins": 0, "garde": true }
            ]
        })
    );
    let du_commit = format!("/commits/{id}/fichier?chemin=src/a.rs");
    assert_eq!(
        e.git_ok("GET", &du_commit, json!({})).await,
        json!({ "avant": null, "apres": "un\n", "garde": true })
    );
    e.ecrire_fichier("src/a.rs", "deux\n");
    assert_eq!(
        e.git_ok("GET", "/fichier?chemin=src/a.rs", json!({})).await,
        json!({ "avant": "un\n", "apres": "deux\n", "garde": true })
    );
    for absent in [
        "/fichier?chemin=b",
        "/commits/abcdef",
        "/commits/abcdef/fichier?chemin=b",
    ] {
        assert_eq!(e.git("GET", absent, json!({})).await.0, 404, "{absent}");
    }

    let etat = e
        .git_ok(
            "POST",
            "/branche",
            json!({ "nom": " essai ", "creer": true }),
        )
        .await;
    assert_eq!(etat["branche"], "essai");
    let etat = e.git_ok("POST", "/branche", json!({ "nom": "main" })).await;
    assert_eq!(etat["branche"], "main");
    assert_eq!(
        e.git("POST", "/branche", json!({ "nom": "-x" })).await.0,
        409
    );

    let (statut, texte) = e.git("POST", "/pousser", json!({})).await;
    assert_eq!(statut, 409);
    assert!(texte.starts_with("Ce dépôt ne sait pas encore où pousser"));
    let (statut, texte) = e.git("POST", "/recuperer", json!({})).await;
    assert_eq!(statut, 409);
    assert!(
        texte.starts_with("Ce dépôt ne sait pas encore où"),
        "{texte}"
    );
    let ailleurs = json!({ "adresse": "ext::sh -c x" });
    let (statut, texte) = e.git("POST", "/pousser", ailleurs).await;
    assert_eq!(statut, 409);
    assert!(texte.starts_with("Binome ne pousse pas vers « ext::sh -c x »"));

    // Le dépôt nu de Binome part avec le projet, comme celui que les machines
    // se partagent.
    let depots = [".depots", ".partage"].map(|d| e.data.path().join(d).join(&e.project));
    for depot in &depots {
        std::fs::create_dir_all(depot).unwrap();
    }
    let r = http()
        .delete(format!("http://{}/api/projects/{}", e.host, e.project))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "confirm": "supprimer projet" }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 204, "{}", r.text().await.unwrap());
    assert_eq!(depots.map(|d| d.exists()), [false; 2]);
}

#[tokio::test]
async fn agents_commit_and_push_through_the_human() {
    let e = env(two_agents()).await;
    std::fs::write(
        e.home.path().join(".gitconfig"),
        "[user]\nname = Ada\nemail = ada@ici\n",
    )
    .unwrap();
    e.git_ok("POST", "/depot", json!({})).await;
    e.ecrire_fichier("a.txt", "un");
    let mut c = e.join("Maître").await;
    let (rendu, ()) = tokio::join!(
        e.tool(
            "a1",
            "commiter",
            json!({ "message": "Premier", "fichiers": ["a.txt"] })
        ),
        async {
            let p = c.expect("commit à valider", is_permission).await;
            assert_eq!(
                (&p["kind"], &p["agentId"]),
                (&json!("commit"), &json!("a1"))
            );
            assert_eq!(p["detail"], "Premier\n\na.txt (créé)");
            c.send(
                json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }),
            )
            .await;
        }
    );
    assert!(!rendu.1 && rendu.0.starts_with("Commit "), "{}", rendu.0);
    // Réglable comme les autres : ici, sans demander.
    app_approval(&e, "commit", "auto");
    e.ecrire_fichier("a.txt", "deux");
    e.ok("a2", "commiter", json!({ "message": "Deux" })).await;
    let etat = e.git_ok("GET", "", json!({})).await;
    assert_eq!(etat["commits"][0]["titre"], "Deux");
    assert_eq!(
        (&etat["avance"], &etat["fichiers"]),
        (&json!(2), &json!([]))
    );
    assert!(
        e.fails("a1", "pousser", json!({}))
            .await
            .starts_with("Ce dépôt ne sait pas encore où pousser")
    );
    assert!(
        e.fails("a1", "recuperer", json!({}))
            .await
            .starts_with("Ce dépôt ne sait pas encore où")
    );
}
