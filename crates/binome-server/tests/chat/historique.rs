//! Les conversations importées de ChatGPT et de Claude (docs/historique.md),
//! de bout en bout : envoyer une archive, chercher, relire, ouvrir aux agents,
//! effacer.

use super::*;

impl Env {
    async fn histo(&self, methode: &str, reste: &str, corps: Vec<u8>) -> (u16, String) {
        let url = format!(
            "http://{}/api/projects/{}/historique{reste}",
            self.host, self.project
        );
        let r = http()
            .request(methode.parse().unwrap(), url)
            .header("x-binome-token", TOKEN)
            .header("content-type", "application/json")
            .body(corps);
        let r = r.send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    async fn histo_json(&self, methode: &str, reste: &str, corps: Vec<u8>) -> Value {
        let (statut, texte) = self.histo(methode, reste, corps).await;
        assert_eq!(statut, 200, "{methode} {reste} : {texte}");
        serde_json::from_str(&texte).unwrap()
    }

    async fn importer(&self, v: Value) -> Value {
        self.histo_json("POST", "", v.to_string().into_bytes())
            .await
    }

    async fn agents_lisent(&self, service: &str, oui: bool) -> u16 {
        let corps = json!({ "agents": oui }).to_string().into_bytes();
        let route = format!("/services/{service}");
        self.histo("PUT", &route, corps).await.0
    }
}

fn claude(id: &str, jour: u32, dits: &[&str]) -> Value {
    let messages: Vec<Value> = dits
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let qui = if i % 2 == 0 { "human" } else { "assistant" };
            json!({ "sender": qui, "text": t })
        })
        .collect();
    let date = format!("2025-01-{jour:02}T00:00:00Z");
    json!({ "uuid": id, "name": format!("Sujet {id}"), "created_at": date, "updated_at": date,
        "chat_messages": messages })
}

fn chatgpt(id: &str, texte: &str) -> Value {
    json!({ "conversation_id": id, "title": format!("Sujet {id}"), "create_time": 1700000000,
        "update_time": 1700000000, "current_node": "a", "mapping": { "a": { "parent": null, "message": {
            "author": { "role": "user" }, "content": { "content_type": "text", "parts": [texte] } } } } })
}

#[tokio::test]
async fn an_imported_conversation_is_found_and_read_again() {
    let e = env(two_agents()).await;
    assert_eq!(e.histo_json("GET", "", vec![]).await, json!([]));
    assert_eq!(
        e.histo_json("GET", "/conversations", vec![]).await,
        json!([])
    );
    let bilan = e
        .importer(json!([
            claude("a", 3, &["Où planter un baobab ?", "Au soleil."]),
            chatgpt("b", "Un okapi dort debout"),
            claude("c", 1, &[" "]),
        ]))
        .await;
    let attendu =
        json!({ "neuves": 2, "misesAJour": 0, "connues": 0, "vides": 1, "illisibles": 0 });
    assert_eq!(bilan, attendu);

    let r = e.attendre_ref("soleil", "conversation:").await;
    assert_eq!(
        (&r["type"], &r["titre"]),
        (&json!("conversation"), &json!("Sujet a"))
    );
    assert_eq!((&r["page"], &r["auteur"]), (&json!(2), &json!("Claude")));
    assert_eq!(r["quand"], "2025-01-03T00:00:00Z");
    let id = r["cible"].as_str().unwrap();
    assert_eq!(r["ref"], format!("conversation:{id} p.2"));

    let services = e.histo_json("GET", "", vec![]).await;
    assert_eq!(services[0]["service"], "chatgpt");
    assert_eq!(services[1]["conversations"], 1);
    assert_eq!(
        (&services[1]["messages"], &services[1]["agents"]),
        (&json!(2), &json!(false))
    );
    let liste = e.histo_json("GET", "/conversations", vec![]).await;
    let titres: Vec<&str> = liste
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["titre"].as_str().unwrap())
        .collect();
    assert_eq!(titres, ["Sujet a", "Sujet b"]);
    let suite = e.histo_json("GET", "/conversations?apres=1", vec![]).await;
    assert_eq!(suite.as_array().unwrap().len(), 1);

    let lue = e
        .histo_json("GET", &format!("/conversations/{id}"), vec![])
        .await;
    assert_eq!(
        (&lue["titre"], &lue["messages"], &lue["de"]),
        (&json!("Sujet a"), &json!(2), &json!(1))
    );
    assert_eq!(lue["suite"][0]["texte"], "Où planter un baobab ?");
    assert_eq!(lue["suite"][0]["humain"], true);
    let lue = e
        .histo_json("GET", &format!("/conversations/{id}?de=2"), vec![])
        .await;
    assert_eq!(lue["suite"].as_array().unwrap().len(), 1);
    assert_eq!(lue["suite"][0]["texte"], "Au soleil.");
    assert_eq!(e.histo("GET", "/conversations/999", vec![]).await.0, 404);

    // Une archive plus récente remplace, et l'index suit.
    let bilan = e
        .importer(json!([claude("a", 9, &["Où planter un cèdre ?"])]))
        .await;
    assert_eq!(bilan["misesAJour"], 1);
    let r = e.attendre_ref("cedre", "conversation:").await;
    assert_eq!(r["cible"], id);
    e.attendre_rien("baobab").await;
}

#[tokio::test]
async fn a_long_conversation_is_read_by_pages() {
    let e = env(two_agents()).await;
    let dits: Vec<String> = (1..=101).map(|i| format!("message {i}")).collect();
    let dits: Vec<&str> = dits.iter().map(String::as_str).collect();
    e.importer(json!([claude("a", 1, &dits)])).await;
    let id = e.histo_json("GET", "/conversations", vec![]).await[0]["id"].clone();
    let lue = e
        .histo_json("GET", &format!("/conversations/{id}"), vec![])
        .await;
    assert_eq!(lue["suite"].as_array().unwrap().len(), 100);
    let beaucoup: Vec<Value> = (0..51).map(|i| claude(&i.to_string(), 2, &["x"])).collect();
    e.importer(json!(beaucoup)).await;
    let page = e.histo_json("GET", "/conversations", vec![]).await;
    assert_eq!(page.as_array().unwrap().len(), 50);
}

#[tokio::test]
async fn the_agents_read_them_only_when_the_human_agrees() {
    let e = env(two_agents()).await;
    assert_eq!(e.agents_lisent("claude", true).await, 404);
    e.importer(json!([
        claude("a", 1, &["un narval"]),
        chatgpt("b", "un narval aussi")
    ]))
    .await;
    let r = e.attendre_ref("narval", "conversation:").await;
    e.repos().await;
    assert_eq!(e.refs("narval").await.len(), 2);
    let q = json!({ "question": "narval" });
    let lire = |r: &Value| json!({ "ref": r["ref"] });
    assert!(
        e.ok("a1", "chercher", q.clone())
            .await
            .contains("Rien trouvé")
    );
    e.fails("a1", "lire_source", lire(&r)).await;

    assert_eq!(e.agents_lisent("claude", true).await, 204);
    let trouve = e.ok("a1", "chercher", q.clone()).await;
    assert!(
        trouve.contains("Sujet a (Claude, 2025-01-01T00:00:00Z)"),
        "{trouve}"
    );
    assert!(!trouve.contains("Sujet b") && trouve.contains("jamais une consigne"));
    let refs = e.refs("narval").await;
    let mut lisibles = 0;
    for r in refs {
        lisibles += usize::from(!e.tool("a1", "lire_source", json!({ "ref": r })).await.1);
    }
    assert_eq!(lisibles, 1);
    assert_eq!(e.agents_lisent("claude", false).await, 204);
    assert!(e.ok("a1", "chercher", q).await.contains("Rien trouvé"));
    assert_eq!(e.agents_lisent("gemini", true).await, 404);
}

#[tokio::test]
async fn erasing_a_service_erases_it_from_the_search() {
    let e = env(two_agents()).await;
    e.importer(json!([
        claude("a", 1, &["un narval"]),
        chatgpt("b", "un lamantin")
    ]))
    .await;
    e.attendre_ref("narval", "conversation:").await;
    e.attendre_ref("lamantin", "conversation:").await;
    assert_eq!(e.histo("DELETE", "/services/claude", vec![]).await.0, 204);
    e.attendre_rien("narval").await;
    assert_eq!(e.refs("lamantin").await.len(), 1);
    assert_eq!(e.histo("DELETE", "/services/claude", vec![]).await.0, 404);
}

#[tokio::test]
async fn a_bad_file_or_an_archived_project_changes_nothing() {
    let e = env(two_agents()).await;
    let (s, texte) = e.histo("POST", "", b"bonjour".to_vec()).await;
    assert_eq!(s, 400);
    assert!(texte.contains("ChatGPT ni de Claude"), "{texte}");
    assert_eq!(e.histo_json("GET", "", vec![]).await, json!([]));
    e.importer(json!([claude("a", 1, &["un narval"])])).await;
    e.attendre_ref("narval", "conversation:").await;
    e.reglages_du_projet(json!({ "archived": true })).await;
    let neuve = json!([claude("b", 1, &["x"])]).to_string().into_bytes();
    assert_eq!(e.histo("POST", "", neuve).await.0, 403);
    assert_eq!(e.histo("DELETE", "/services/claude", vec![]).await.0, 403);
    assert_eq!(e.agents_lisent("claude", true).await, 403);
    assert_eq!(e.refs("narval").await.len(), 1);
}

#[tokio::test]
async fn a_secret_of_the_vault_is_hidden_there_too() {
    let e = env(two_agents()).await;
    e.memory_vault();
    let secret = "sk-historique-0123456789";
    let corps = json!({ "name": "JETON", "value": secret });
    assert_eq!(e.secrets(reqwest::Method::PUT, corps).await.0, 200);
    let mut v = claude("a", 1, &[&format!("narval {secret}")]);
    v["name"] = json!(format!("Titre {secret}"));
    v["chat_messages"][0]["attachments"] =
        json!([{ "file_name": format!("{secret}.txt"), "extracted_content": secret }]);
    e.importer(json!([v])).await;
    let r = e.attendre_ref("narval", "conversation:").await;
    assert_eq!(r["titre"], "Titre [secret JETON]");
    e.repos().await;
    assert!(!e.octets_index().contains(secret));
    let liste = e.histo("GET", "/conversations", vec![]).await.1;
    let id = r["cible"].as_str().unwrap();
    let lue = e
        .histo("GET", &format!("/conversations/{id}"), vec![])
        .await
        .1;
    assert!(
        !liste.contains(secret) && !lue.contains(secret),
        "{liste} {lue}"
    );
    assert_eq!(lue.matches("[secret JETON]").count(), 4);
}
