//! Réseau filtré des conteneurs (chantier 15b, `docs/securite.md`) : arguments
//! du conteneur selon le mode et l'héritage, proxy du moteur joint par la
//! socket que le faux moteur donne au faux harness, carte « Autoriser ce
//! domaine » et journal d'audit.

use super::*;

impl Env {
    /// `GET /api/projects/{id}/audit?{query}` : les entrées, la plus récente
    /// d'abord.
    pub(crate) async fn audit(&self, query: &str) -> Vec<Value> {
        let res = http()
            .get(format!(
                "http://{}/api/projects/{}/audit?{query}",
                self.host, self.project
            ))
            .header("x-binome-token", TOKEN)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        res.json::<Value>()
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .clone()
    }

    /// Les arguments du dernier `podman run`.
    pub(super) fn last_run(&self) -> Vec<String> {
        self.engine_calls_starting("podman run")
            .pop()
            .expect("un conteneur a été lancé")
            .split_whitespace()
            .map(String::from)
            .collect()
    }
}

fn is_network_card(v: &Value) -> bool {
    v["type"] == "permission" && v["kind"] == "network"
}

fn outcomes(entries: &[Value]) -> Vec<String> {
    entries
        .iter()
        .map(|e| e["outcome"].as_str().unwrap().to_string())
        .collect()
}

/// La valeur de l'option `-e NOM=…` d'un lancement.
pub(super) fn env_value(run: &[String], name: &str) -> Option<String> {
    run.iter()
        .find_map(|a| a.strip_prefix(&format!("{name}=")).map(String::from))
}

#[tokio::test]
async fn a_container_is_filtered_by_default_and_the_network_setting_is_inherited() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;

    let run = e.last_run();
    let at = run.iter().position(|a| a == "--network").unwrap();
    assert_eq!(
        run[at + 1],
        "none",
        "liste blanche par défaut : aucun réseau"
    );
    let sockets = run
        .iter()
        .find_map(|a| a.strip_suffix(":/run/binome"))
        .expect("le dossier des sockets est monté")
        .to_string();
    let dir = Path::new(&sockets);
    assert!(dir.join("proxy.sock").exists(), "le proxy écoute");
    let port = e.host.rsplit(':').next().unwrap();
    assert!(
        dir.join(format!("p{port}.sock")).exists(),
        "le moteur est relayé"
    );
    assert_eq!(
        env_value(&run, "HTTPS_PROXY").as_deref(),
        Some("http://127.0.0.1:3128")
    );
    assert_eq!(
        env_value(&run, "NO_PROXY").as_deref(),
        Some("localhost,127.0.0.1,::1")
    );
    let relais = env_value(&run, "BINOME_RELAIS").unwrap();
    assert!(
        relais.starts_with("3128=/run/binome/proxy.sock,")
            && relais.contains(&format!("{port}=/run/binome/p{port}.sock")),
        "{relais}"
    );
    let image = run
        .iter()
        .position(|a| a.starts_with("binome-opencode:"))
        .unwrap();
    assert_eq!(run[image + 1..], ["binome-relais", "opencode", "acp"]);
    let instruction = &e.prompts_of("Assistant")[0][0];
    assert!(
        instruction.contains(
            " Le réseau du conteneur est filtré par Binome : un domaine refusé répond 403 Forbidden, et l'humain peut l'autoriser depuis le fil ; réessaie alors."
        ),
        "{instruction}"
    );

    // Le projet passe en illimité : le réseau du PC, sans relais.
    let mut agents = two_agents();
    e.set_agents_and(agents.clone(), json!({ "network": "unlimited" }))
        .await;
    c.say("encore").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let run = e.last_run();
    let at = run.iter().position(|a| a == "--network").unwrap();
    assert_eq!(run[at + 1], "host");
    assert!(!run.iter().any(|a| a.ends_with(":/run/binome")));
    assert!(env_value(&run, "BINOME_RELAIS").is_none());
    assert!(!run.contains(&"binome-relais".to_string()));
    assert!(!dir.exists(), "la session filtrée a fermé ses sockets");

    // L'agent remplace le réglage du projet : de nouveau filtré.
    agents[0]["network"] = json!("allowlist");
    e.set_agents_and(agents, json!({ "network": "unlimited" }))
        .await;
    c.say("et encore").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let run = e.last_run();
    let at = run.iter().position(|a| a == "--network").unwrap();
    assert_eq!(run[at + 1], "none");
}

#[tokio::test]
async fn a_refused_domain_offers_to_allow_it_and_the_next_request_passes() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let mut c = e.join("Maître").await;
    c.say("reseau:exemple.invalid:443").await;
    let card = c.expect("carte réseau", is_network_card).await;
    assert_eq!(card["title"], "Accès réseau refusé : exemple.invalid");
    assert_eq!(card["agentId"], "a1");
    assert_eq!(card["remember"], false);
    assert_eq!(
        card["options"],
        json!([
            { "optionId": "autoriser-domaine", "name": "Autoriser ce domaine", "kind": "allow_always" },
            { "optionId": "laisser-bloque", "name": "Laisser bloqué", "kind": "reject_once" }
        ])
    );
    let done = c.expect("refus", is_message("Assistant", "done")).await;
    assert_eq!(done["message"]["text"], "Réseau : HTTP/1.1 403 Forbidden");
    assert_eq!(card["messageId"], done["message"]["id"]);
    // La carte reste après le tour, et une nouvelle requête n'en ajoute pas.
    assert_eq!(e.quiet().await["permissions"].as_array().unwrap().len(), 1);
    c.say("reseau:exemple.invalid:443").await;
    let frames = c
        .until("second refus", is_message("Assistant", "done"))
        .await;
    assert!(!frames.iter().any(is_network_card), "{frames:#?}");

    c.send(json!({ "type": "permit", "requestId": card["requestId"], "optionId": "autoriser-domaine" }))
        .await;
    c.expect("carte close", |v| v["type"] == "permissionDone")
        .await;
    c.say("reseau:exemple.invalid:443").await;
    let done = c.expect("autorisé", is_message("Assistant", "done")).await;
    assert!(
        done["message"]["text"]
            .as_str()
            .unwrap()
            .starts_with("Réseau : HTTP/1.1 502"),
        "le filtre laisse passer, l'hôte est introuvable : {}",
        done["message"]["text"]
    );
    // Demander à chaque fois : rien n'est retenu au-delà de la session.
    let journal = e.state.store().journal(&e.project).unwrap();
    assert!(!journal.is_domain_granted("a1", "exemple.invalid").unwrap());

    let network = e.audit("kind=network").await;
    assert_eq!(outcomes(&network), ["autorisé par l'humain", "refusé"]);
    assert_eq!(network[1]["action"], "exemple.invalid:443");
    assert_eq!(network[1]["agentName"], "Assistant");
    assert_eq!(
        network[1]["detail"],
        "ce domaine n'est dans aucune liste cochée"
    );
    let approvals = e.audit("kind=approval").await;
    assert_eq!(outcomes(&approvals), ["accordée par Maître", "demandée"]);
    assert_eq!(
        approvals[0]["action"],
        "Accès réseau refusé : exemple.invalid"
    );
}

#[tokio::test]
async fn a_listed_domain_passes_without_a_card() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let res = e
        .put_settings(|s| s["networkAllow"] = json!(["*.Exemple.Invalid"]))
        .await;
    assert!(res.status().is_success());
    assert_eq!(
        e.state.store().settings().unwrap().network_allow,
        ["exemple.invalid"],
        "normalisé à l'enregistrement"
    );
    let mut c = e.join("Maître").await;
    c.say("reseau:api.exemple.invalid:443").await;
    let frames = c.until("réponse", is_message("Assistant", "done")).await;
    assert!(!frames.iter().any(is_network_card));
    assert!(
        frames.last().unwrap()["message"]["text"]
            .as_str()
            .unwrap()
            .starts_with("Réseau : HTTP/1.1 502")
    );
    assert_eq!(outcomes(&e.audit("kind=network").await), ["autorisé"]);
    // Le même domaine encore : noté une seule fois par session.
    c.say("reseau:api.exemple.invalid:443").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(e.audit("kind=network").await.len(), 1);
}

#[tokio::test]
async fn bad_network_settings_are_refused() {
    let e = env(two_agents()).await;
    let res = e.put_settings(|s| s["networkAllow"] = json!(["a b"])).await;
    assert_eq!(res.status(), 400);
    assert_eq!(
        res.text().await.unwrap(),
        "« a b » n'est pas un nom de domaine"
    );
    let res = e
        .put_project(json!({ "agents": two_agents(), "networkLists": ["nulle-part"] }))
        .await;
    assert_eq!(res.status(), 400);
    assert_eq!(
        res.text().await.unwrap(),
        "liste réseau inconnue : nulle-part"
    );
    let mut agents = two_agents();
    agents[1]["networkBlock"] = json!(["x/y"]);
    let res = e.put_project(json!({ "agents": agents })).await;
    assert_eq!(res.status(), 400);
    // Ceux du projet et des agents sont normalisés aussi.
    let mut agents = two_agents();
    agents[1]["networkBlock"] = json!(["PUB.fr."]);
    let res = e
        .put_project(json!({ "agents": agents, "networkAllow": ["A.fr"] }))
        .await;
    assert!(res.status().is_success());
    let p = e.state.store().project(&e.project).unwrap();
    assert_eq!(p.overrides.network_allow.unwrap(), ["a.fr"]);
    assert_eq!(
        p.agents[1].overrides.network_block.clone().unwrap(),
        ["pub.fr"]
    );
}

#[tokio::test]
async fn the_lists_are_served_to_the_interface() {
    let e = env(two_agents()).await;
    let res = http()
        .get(format!("http://{}/api/network-lists", e.host))
        .header("x-binome-token", TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let lists: Value = res.json().await.unwrap();
    assert_eq!(lists["provider"]["id"], "fournisseur");
    assert!(
        lists["provider"]["harnesses"]["claude-code"]
            .as_array()
            .unwrap()
            .contains(&json!("api.anthropic.com"))
    );
    assert!(
        lists["lists"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["id"] == "npm")
    );
}

#[tokio::test]
async fn in_first_mode_an_allowed_domain_is_remembered_for_the_agent() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    e.put_settings(|s| s["approvals"]["network"] = json!("first"))
        .await;
    let mut c = e.join("Maître").await;
    c.say("reseau:exemple.invalid:443").await;
    let card = c.expect("carte réseau", is_network_card).await;
    assert_eq!(card["remember"], true);
    c.expect("refus", is_message("Assistant", "done")).await;
    c.send(json!({ "type": "permit", "requestId": card["requestId"], "optionId": "autoriser-domaine" }))
        .await;
    c.expect("carte close", |v| v["type"] == "permissionDone")
        .await;
    let journal = e.state.store().journal(&e.project).unwrap();
    for _ in 0..50 {
        if journal.is_domain_granted("a1", "exemple.invalid").unwrap() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(journal.is_domain_granted("a1", "exemple.invalid").unwrap());
    assert!(
        !journal
            .is_approved("a1", binome_store::ApprovalKind::Network)
            .unwrap(),
        "le domaine est retenu, pas toute la catégorie"
    );
    // Une nouvelle session (après l'arrêt d'urgence) le laisse passer.
    c.send(json!({ "type": "emergencyStop" })).await;
    e.quiet().await;
    c.say("reseau:exemple.invalid:443").await;
    let frames = c.until("réponse", is_message("Assistant", "done")).await;
    assert!(!frames.iter().any(is_network_card));
    assert!(
        frames.last().unwrap()["message"]["text"]
            .as_str()
            .unwrap()
            .starts_with("Réseau : HTTP/1.1 502")
    );
    assert_eq!(
        outcomes(&e.audit("kind=network").await)[0],
        "autorisé par l'humain (retenu)"
    );
    // Un autre domaine est encore demandé.
    c.say("reseau:autre.invalid:443").await;
    c.expect("carte réseau", is_network_card).await;
}

#[tokio::test]
async fn automatic_approval_opens_new_domains_but_never_a_blocklist() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    e.put_settings(|s| s["approvals"]["network"] = json!("auto"))
        .await;
    let mut c = e.join("Maître").await;
    c.say("reseau:nouveau.invalid:443").await;
    let frames = c.until("réponse", is_message("Assistant", "done")).await;
    assert!(!frames.iter().any(is_network_card));
    assert!(
        frames.last().unwrap()["message"]["text"]
            .as_str()
            .unwrap()
            .starts_with("Réseau : HTTP/1.1 502")
    );
    assert_eq!(
        outcomes(&e.audit("kind=network").await),
        ["autorisé (automatique)"]
    );

    // Liste noire : le domaine listé reste refusé, et la carte est proposée.
    e.set_agents_and(
        two_agents(),
        json!({ "network": "blocklist", "networkBlock": ["bloque.invalid"] }),
    )
    .await;
    c.say("reseau:pub.bloque.invalid:443").await;
    let card = c.expect("carte réseau", is_network_card).await;
    assert_eq!(card["title"], "Accès réseau refusé : pub.bloque.invalid");
    let done = c.expect("refus", is_message("Assistant", "done")).await;
    assert_eq!(done["message"]["text"], "Réseau : HTTP/1.1 403 Forbidden");
    let refused = e.audit("kind=network&q=bloque").await;
    assert_eq!(refused[0]["detail"], "ce domaine est dans la liste noire");
    c.say("reseau:libre.invalid:443").await;
    let frames = c.until("réponse", is_message("Assistant", "done")).await;
    assert!(
        frames.last().unwrap()["message"]["text"]
            .as_str()
            .unwrap()
            .starts_with("Réseau : HTTP/1.1 502")
    );
}

#[tokio::test]
async fn leaving_a_domain_blocked_stops_asking_for_the_session() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let mut c = e.join("Maître").await;
    c.say("reseau:exemple.invalid:443").await;
    let card = c.expect("carte réseau", is_network_card).await;
    c.expect("refus", is_message("Assistant", "done")).await;
    c.send(
        json!({ "type": "permit", "requestId": card["requestId"], "optionId": "laisser-bloque" }),
    )
    .await;
    c.expect("carte close", |v| v["type"] == "permissionDone")
        .await;
    c.say("reseau:exemple.invalid:443").await;
    let frames = c.until("réponse", is_message("Assistant", "done")).await;
    assert!(!frames.iter().any(is_network_card), "{frames:#?}");
    assert_eq!(
        frames.last().unwrap()["message"]["text"],
        "Réseau : HTTP/1.1 403 Forbidden"
    );
    assert_eq!(
        outcomes(&e.audit("kind=approval").await),
        ["refusée par Maître", "demandée"]
    );
}

#[tokio::test]
async fn stopping_the_agent_closes_its_network_cards() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let mut c = e.join("Maître").await;
    c.say("reseau:exemple.invalid:443").await;
    let card = c.expect("carte réseau", is_network_card).await;
    c.expect("refus", is_message("Assistant", "done")).await;
    c.send(json!({ "type": "stop" })).await;
    let done = c
        .expect("carte close", |v| v["type"] == "permissionDone")
        .await;
    assert_eq!(done["requestId"], card["requestId"]);
}

#[tokio::test]
async fn on_the_pc_nothing_is_filtered() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("reseau:exemple.invalid:443").await;
    let done = c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(done["message"]["text"], "Réseau : pas de proxy");
    let instruction = &e.prompts_of("Assistant")[0][0];
    assert!(
        !instruction.contains("Le réseau du conteneur"),
        "{instruction}"
    );
}

// --- Journal d'audit -------------------------------------------------------

fn actions(entries: &[Value]) -> Vec<(String, String)> {
    entries
        .iter()
        .map(|e| {
            (
                e["action"].as_str().unwrap().to_string(),
                e["outcome"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

#[tokio::test]
async fn agent_actions_are_written_to_the_audit_log_and_read_back_filtered() {
    let e = env_mcp(two_agents()).await;
    let mut c = e.join("Maître").await;
    // Le faux harness lance un outil (« Lecture du canevas ») à chaque écho.
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    c.say("permission").await;
    let p = c.expect("demande", |v| v["type"] == "permission").await;
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
        .await;
    c.expect("autorisé", is_message("Assistant", "done")).await;
    e.tool("a2", "lister_agents", json!({})).await;
    let (_, error) = e.tool("a2", "lire_canal", json!({})).await;
    assert!(error);

    assert_eq!(
        actions(&e.audit("kind=command").await),
        [
            ("Lecture du canevas".to_string(), "terminé".to_string()),
            ("Lecture du canevas".to_string(), "lancé".to_string())
        ]
    );
    let approvals = e.audit("kind=approval").await;
    assert_eq!(
        actions(&approvals),
        [
            (
                "Écrire un fichier".to_string(),
                "accordée par Maître".to_string()
            ),
            ("Écrire un fichier".to_string(), "demandée".to_string())
        ]
    );
    assert_eq!(approvals[0]["detail"], "Autorisation du harness");
    let tools = e.audit("kind=tool&agent=a2").await;
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0]["action"], "lire_canal");
    assert!(
        tools[0]["outcome"]
            .as_str()
            .unwrap()
            .starts_with("erreur : "),
        "{}",
        tools[0]["outcome"]
    );
    assert_eq!(tools[0]["detail"], "{}");
    assert_eq!(
        actions(&tools[1..]),
        [("lister_agents".to_string(), "ok".to_string())]
    );
    assert_eq!(tools[1]["agentName"], "Critique");
    assert_eq!(e.audit("q=LISTER").await.len(), 1);
    assert_eq!(e.audit("agent=a1&kind=tool").await.len(), 0);
    let newest = e.audit("limit=1").await;
    assert_eq!(newest.len(), 1);
    let older = e.audit(&format!("before={}", newest[0]["seq"])).await;
    assert_eq!(older.len(), e.audit("").await.len() - 1);

    let bad = http()
        .get(format!(
            "http://{}/api/projects/{}/audit?kind=nimporte",
            e.host, e.project
        ))
        .header("x-binome-token", TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), 400);
    let missing = http()
        .get(format!("http://{}/api/projects/inconnu/audit", e.host))
        .header("x-binome-token", TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), 404);
}

#[tokio::test]
async fn an_automatic_approval_is_written_to_the_audit_log() {
    let e = env(two_agents()).await;
    e.put_settings(|s| s["approvals"]["permission"] = json!("auto"))
        .await;
    let mut c = e.join("Maître").await;
    c.say("permission").await;
    c.expect("autorisé", is_message("Assistant", "done")).await;
    assert_eq!(
        actions(&e.audit("kind=approval").await),
        [("Écrire un fichier".to_string(), "automatique".to_string())]
    );
}

/// Un faux serveur de modèles (API compatible OpenAI) : son port, et son
/// adresse.
pub(super) async fn faux_modeles() -> (u16, &'static str) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf).await;
                let body = r#"{"data":[{"id":"modele"}]}"#;
                let reply = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(reply.as_bytes()).await;
            });
        }
    });
    let url = format!("http://127.0.0.1:{port}/v1");
    (port, Box::leak(url.into_boxed_str()))
}

#[tokio::test]
async fn a_detected_local_model_is_relayed_once_into_a_filtered_container() {
    let (port, url) = faux_modeles().await;
    let spec = |id| LocalServerSpec {
        id,
        name: "Modèle local",
        base_url: url,
        key_file: None,
    };
    // Deux serveurs détectés sur le même port : un seul relais.
    let e = env_container_with_servers(two_agents(), vec![spec("local-a"), spec("local-b")]).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let relais = env_value(&e.last_run(), "BINOME_RELAIS").unwrap();
    let socket = format!("{port}=/run/binome/p{port}.sock");
    assert_eq!(relais.matches(&socket).count(), 1, "{relais}");
}

#[tokio::test]
async fn each_agent_is_filtered_by_its_own_settings() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    // Seul Critique autorise exemple.invalid.
    let mut agents = two_agents();
    agents[1]["networkAllow"] = json!(["exemple.invalid"]);
    e.set_agents(agents).await;
    let mut c = e.join("Maître").await;
    c.say("reseau:exemple.invalid:443 @Critique").await;
    let done = c.expect("Critique", is_message("Critique", "done")).await;
    assert!(
        done["message"]["text"]
            .as_str()
            .unwrap()
            .starts_with("Réseau : HTTP/1.1 502"),
        "{done}"
    );
    c.say("reseau:exemple.invalid:443").await;
    let done = c.expect("Assistant", is_message("Assistant", "done")).await;
    assert_eq!(done["message"]["text"], "Réseau : HTTP/1.1 403 Forbidden");
}

#[tokio::test]
async fn at_the_end_of_a_turn_only_that_agent_s_cards_are_withdrawn() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    // Critique attend une réponse.
    c.say("permission @Critique").await;
    let waiting = c
        .expect("demande de Critique", |v| {
            v["type"] == "permission" && v["agentId"] == "a2"
        })
        .await;
    // Assistant demande puis finit son tour : sa carte est retirée, pas
    // celle de Critique.
    c.say("permission oubliée").await;
    let forgotten = c
        .expect("demande d'Assistant", |v| {
            v["type"] == "permission" && v["agentId"] == "a1"
        })
        .await;
    c.expect("fin du tour", is_message("Assistant", "done"))
        .await;
    c.expect("carte retirée", |v| {
        v["type"] == "permissionDone" && v["requestId"] == forgotten["requestId"]
    })
    .await;
    let left: Vec<Value> = e.history().await["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["requestId"].clone())
        .collect();
    assert_eq!(left, [waiting["requestId"].clone()]);
}
