//! Serveurs MCP ajoutés par l'humain (`docs/serveurs-mcp.md`) : qui les
//! reçoit, secrets, réseau filtré, harness qui ne sait pas les joindre.

use std::sync::Arc;

use binome_store::coffre::{Trousseau, TrousseauMemoire};
use binome_store::reseau::NetworkMode;

use super::*;

const VALEUR: &str = "cle-secrete-0123";

/// Une commande qui n'existe pas : le faux harness note le serveur reçu et
/// continue sans lui.
fn commande(nom: &str, everyone: bool) -> Value {
    json!({
        "name": nom, "kind": "command", "command": "/absent/serveur-mcp",
        "args": ["--stdio"], "env": [], "everyone": everyone
    })
}

fn recus(session: &Value) -> Vec<&str> {
    session["mcpServers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect()
}

fn is_system(v: &Value) -> bool {
    v["type"] == "message" && v["message"]["authorKind"] == "system"
}

#[tokio::test]
async fn les_serveurs_vont_aux_agents_choisis_et_un_changement_relance_la_session() {
    let e = env(two_agents()).await;
    let res = e
        .put_settings(|s| {
            s["mcpServers"] = json!([commande("office", true), commande("sur-demande", false)])
        })
        .await;
    assert_eq!(res.status(), 200);
    let projet = |mcp: Value| {
        let mut a1 = agent("a1", "Assistant");
        if !mcp.is_null() {
            a1["mcp"] = mcp;
        }
        json!({
            "agents": [a1, agent("a2", "Critique")],
            "mcpServers": [commande(" cao ", true)],
        })
    };
    assert_eq!(e.put_project(projet(Value::Null)).await.status(), 200);
    assert_eq!(
        e.state.store().project(&e.project).unwrap().mcp_servers[0].name,
        "cao",
        "nettoyé à l'enregistrement"
    );
    let mut c = e.join("Maître").await;
    c.say("un").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let sessions = e.sessions();
    assert_eq!(sessions.len(), 1);
    assert_eq!(recus(&sessions[0]), ["office", "cao"]);
    assert_eq!(
        sessions[0]["mcpServers"][1],
        json!({ "name": "cao", "command": "/absent/serveur-mcp", "args": ["--stdio"], "env": [] })
    );
    let consigne = &e.prompts_of("Assistant")[0][0];
    assert!(
        consigne.contains(" L'humain t'a aussi donné ces serveurs MCP : office, cao."),
        "{consigne}"
    );

    // Rien ne change : la même session.
    c.say("deux").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(e.sessions().len(), 1);

    // L'humain choisit : une autre session, avec ce seul serveur.
    let res = e.put_project(projet(json!(["Sur-Demande"]))).await;
    assert_eq!(res.status(), 200);
    c.say("trois").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(recus(&e.sessions()[1]), ["sur-demande"]);

    // Aucun : la consigne n'en parle plus.
    assert_eq!(e.put_project(projet(json!([]))).await.status(), 200);
    c.say("quatre").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert!(recus(&e.sessions()[2]).is_empty());
    let prompts = e.prompts_of("Assistant");
    assert!(!prompts[3][0].contains("serveurs MCP"), "{}", prompts[3][0]);
}

#[tokio::test]
async fn le_serveur_de_binome_reste_le_premier() {
    let e = env_mcp(two_agents()).await;
    let res = e
        .put_project(json!({ "agents": two_agents(), "mcpServers": [commande("cao", true)] }))
        .await;
    assert_eq!(res.status(), 200);
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(recus(&e.sessions()[0]), ["binome", "cao"]);
}

#[tokio::test]
async fn un_secret_est_place_dans_la_description_et_jamais_montre() {
    let e = env(two_agents()).await;
    let coffre = Arc::new(TrousseauMemoire::default());
    e.state.set_vault(coffre.clone());
    let mut serveur = commande("cao", true);
    serveur["env"] = json!([{ "name": "CLE", "value": "${secret:CLE_CAO}" }]);
    let res = e
        .put_project(json!({ "agents": two_agents(), "mcpServers": [serveur] }))
        .await;
    assert_eq!(res.status(), 200);

    // Sans valeur, l'agent travaille sans ce serveur, et le fil le dit.
    let mut c = e.join("Maître").await;
    c.say("un").await;
    let avis = c.expect("avis", is_system).await;
    assert_eq!(
        avis["message"]["text"],
        "L'agent « Assistant » travaille sans ces serveurs MCP : cao (sans valeur pour CLE_CAO)."
    );
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert!(recus(&e.sessions()[0]).is_empty());

    // Le secret du projet, réservé à un autre agent : l'humain l'a placé dans
    // la description, il y va, sans entrer dans l'environnement de l'agent.
    e.state
        .store()
        .update_project(&e.project, |p| {
            p.secrets =
                serde_json::from_value(json!([{ "name": "CLE_CAO", "agents": ["a2"] }])).unwrap()
        })
        .unwrap();
    coffre
        .write(&format!("projet/{}/CLE_CAO", e.project), VALEUR)
        .unwrap();
    c.say("env:CLE_CAO").await;
    let frames = c.until("réponse", is_message("Assistant", "done")).await;
    assert!(!frames.iter().any(is_system), "{frames:#?}");
    let texte = frames.last().unwrap()["message"]["text"].to_string();
    assert!(
        !texte.contains("[secret"),
        "pas dans l'environnement : {texte}"
    );
    assert_eq!(
        e.sessions()[1]["mcpServers"][0]["env"],
        json!([{ "name": "CLE", "value": VALEUR }])
    );
    let reglages =
        std::fs::read_to_string(e.data.path().join(&e.project).join("project.json")).unwrap();
    assert!(reglages.contains("${secret:CLE_CAO}") && !reglages.contains(VALEUR));
}

#[tokio::test]
async fn un_serveur_http_ne_va_qu_a_un_harness_qui_sait_le_joindre() {
    let e = env(two_agents()).await;
    let web = |kind: &str| json!({ "name": format!("web-{kind}"), "kind": kind, "url": "https://mcp.invalid/mcp", "everyone": true });
    let res = e
        .put_project(json!({
            "agents": two_agents(),
            "mcpServers": [web("http"), web("sse"), commande("cao", true)]
        }))
        .await;
    assert_eq!(res.status(), 200);
    let mut c = e.join("Maître").await;
    c.say("un").await;
    let avis = c.expect("avis", is_system).await;
    assert_eq!(
        avis["message"]["text"],
        "L'agent « Assistant » travaille sans ces serveurs MCP : web-http (son harness ne sait pas joindre une adresse HTTP), web-sse (son harness ne sait pas joindre une adresse SSE)."
    );
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(recus(&e.sessions()[0]), ["cao"]);
    let consigne = &e.prompts_of("Assistant")[0][0];
    assert!(consigne.contains("serveurs MCP : cao."), "{consigne}");
}

#[tokio::test]
async fn un_conteneur_filtre_joint_ses_serveurs_et_rien_de_plus() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    e.flags("--mcp-http");
    let mut cao = commande("cao", true);
    cao["ports"] = json!([9875]);
    let http = |nom: &str, url: &str| json!({ "name": nom, "kind": "http", "url": url, "headers": [], "everyone": true });
    let res = e
        .put_project(json!({
            "agents": two_agents(),
            "mcpServers": [
                cao,
                http("local", "http://localhost:9876/mcp"),
                http("web", "https://mcp.invalid/mcp"),
            ]
        }))
        .await;
    assert_eq!(res.status(), 200);
    let mut c = e.join("Maître").await;
    c.say("reseau:mcp.invalid:443").await;
    let done = c.expect("réponse", is_message("Assistant", "done")).await;
    let texte = done["message"]["text"].as_str().unwrap();
    assert!(
        texte.starts_with("Réseau : HTTP/1.1 502"),
        "autorisé : {texte}"
    );
    assert_eq!(
        e.audit("kind=network").await[0]["outcome"],
        "autorisé (serveur MCP)"
    );
    let session = &e.sessions()[0];
    assert_eq!(recus(session), ["binome", "cao", "local", "web"]);
    let run = e.engine_calls_starting("podman run").pop().unwrap();
    for port in [9875, 9876] {
        assert!(
            run.contains(&format!("{port}=/run/binome/p{port}.sock")),
            "{run}"
        );
    }

    // Un autre domaine reste refusé ; la liste noire l'emporte.
    c.say("reseau:autre.invalid:443").await;
    let done = c.expect("refus", is_message("Assistant", "done")).await;
    assert_eq!(done["message"]["text"], "Réseau : HTTP/1.1 403 Forbidden");
    e.put_settings(|s| s["networkBlock"] = json!(["mcp.invalid"]))
        .await;
    e.state
        .store()
        .update_project(&e.project, |p| {
            p.overrides.network = Some(NetworkMode::Blocklist)
        })
        .unwrap();
    c.say("reseau:mcp.invalid:443").await;
    let done = c.expect("refus", is_message("Assistant", "done")).await;
    assert_eq!(done["message"]["text"], "Réseau : HTTP/1.1 403 Forbidden");
}

#[tokio::test]
async fn un_serveur_invalide_n_est_pas_enregistre() {
    let e = env(two_agents()).await;
    let res = e
        .put_settings(|s| s["mcpServers"] = json!([commande("binome", true)]))
        .await;
    assert_eq!(res.status(), 400);
    assert!(res.text().await.unwrap().contains("choisis un autre nom"));
    let res = e
        .put_project(json!({
            "agents": two_agents(),
            "mcpServers": [commande("a", true), commande("A", true)]
        }))
        .await;
    assert_eq!(res.status(), 400);
    assert_eq!(
        res.text().await.unwrap(),
        "deux serveurs MCP s'appellent « A »"
    );
    assert!(e.state.store().settings().unwrap().mcp_servers.is_empty());
    assert!(
        e.state
            .store()
            .project(&e.project)
            .unwrap()
            .mcp_servers
            .is_empty()
    );
}
