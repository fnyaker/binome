//! Critère de sortie du jalon M0 : deux clients éditent le même canevas en
//! direct, et le moteur peut lui-même écrire dans le projet.

// Le JSON de tous les réglages est long.
#![recursion_limit = "512"]

use std::time::Duration;

use binome_core::loro::{ExportMode, LoroDoc};
use binome_core::protocol::{Frame, ServerMsg};
use binome_core::schema::ROOT_CANVAS;
use binome_core::{Actor, ActorKind, ops};
use binome_server::AppState;
use binome_store::{ProjectInfo, Store};
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

type Ws = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

const TOKEN: &str = "test-token";

async fn start() -> (String, AppState, tempfile::TempDir) {
    start_with(|store| AppState::new(store, TOKEN)).await
}

async fn start_with(make: impl FnOnce(Store) -> AppState) -> (String, AppState, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let state = make(Store::open(dir.path()).unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(binome_server::serve(listener, state.clone()));
    (format!("127.0.0.1:{}", addr.port()), state, dir)
}

async fn create_project(host: &str, name: &str) -> ProjectInfo {
    reqwest::Client::new()
        .post(format!("http://{host}/api/projects"))
        .header("x-binome-token", TOKEN)
        .json(&serde_json::json!({ "name": name }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap()
}

/// Connecte un client, se présente et reçoit l'instantané.
async fn join(host: &str, project: &str, name: &str) -> (Ws, LoroDoc) {
    let url = format!("ws://{host}/ws/projects/{project}?token={TOKEN}");
    let (mut ws, _) = connect_async(url).await.unwrap();
    let hello = serde_json::json!({
        "type": "hello",
        "actor": { "id": name, "name": name, "kind": "agent" }
    });
    ws.send(Message::Text(hello.to_string().into()))
        .await
        .unwrap();

    let doc = LoroDoc::new();
    loop {
        match next(&mut ws).await {
            Message::Binary(b) => {
                let Frame::Snapshot(s) = Frame::decode(&b).unwrap() else {
                    panic!("instantané attendu")
                };
                doc.import(&s).unwrap();
                return (ws, doc);
            }
            Message::Text(_) => continue, // welcome
            other => panic!("inattendu : {other:?}"),
        }
    }
}

async fn next(ws: &mut Ws) -> Message {
    tokio::time::timeout(Duration::from_secs(5), ws.next())
        .await
        .expect("délai dépassé")
        .unwrap()
        .unwrap()
}

/// Attend la prochaine mise à jour binaire et l'applique.
async fn recv_update(ws: &mut Ws, doc: &LoroDoc) {
    loop {
        if let Message::Binary(b) = next(ws).await {
            let Frame::Update(u) = Frame::decode(&b).unwrap() else {
                continue;
            };
            doc.import(&u).unwrap();
            return;
        }
    }
}

async fn send_edit(ws: &mut Ws, doc: &LoroDoc, f: impl FnOnce(&LoroDoc)) {
    let before = doc.oplog_vv();
    f(doc);
    doc.commit();
    let update = doc.export(ExportMode::updates(&before)).unwrap();
    ws.send(Message::Binary(Frame::Update(update).encode().into()))
        .await
        .unwrap();
}

#[tokio::test]
async fn two_clients_edit_the_same_canvas_live() {
    let (host, state, _dir) = start().await;
    let p = create_project(&host, "Synchro").await;

    let (mut a, doc_a) = join(&host, &p.id, "A").await;
    let (mut b, doc_b) = join(&host, &p.id, "B").await;
    assert_eq!(ops::project_name(&doc_b).as_deref(), Some("Synchro"));

    // A crée une note : B la reçoit.
    let mut note = String::new();
    send_edit(&mut a, &doc_a, |d| {
        note = ops::create_note(d, ROOT_CANVAS, 10.0, 10.0, "Hypothèse 1").unwrap();
    })
    .await;
    recv_update(&mut b, &doc_b).await;
    assert_eq!(
        ops::element_text(&doc_b, &note).unwrap().to_string(),
        "Hypothèse 1"
    );

    // B la déplace : A voit le déplacement.
    send_edit(&mut b, &doc_b, |d| {
        ops::move_element(d, &note, 300.0, 120.0).unwrap()
    })
    .await;
    recv_update(&mut a, &doc_a).await;
    assert_eq!(doc_a.get_deep_value(), doc_b.get_deep_value());

    // Le moteur (futur agent) écrit : les deux clients le voient.
    let room = state.room(&p.id).unwrap();
    let agent = Actor {
        id: "agent".into(),
        name: "Claude".into(),
        kind: ActorKind::Agent,
    };
    room.edit(&agent, "note de l'agent", |d| {
        ops::create_note(d, ROOT_CANVAS, 0.0, 300.0, "Question : que prédis-tu ?")
    })
    .unwrap();
    recv_update(&mut a, &doc_a).await;
    recv_update(&mut b, &doc_b).await;
    assert_eq!(ops::elements_of(&doc_a, ROOT_CANVAS).len(), 2);
    assert_eq!(doc_a.get_deep_value(), doc_b.get_deep_value());

    // Une frappe, puis un glissement : une ligne chacun au journal, quel que
    // soit le nombre d'écritures. Un geste qui se compte garde les siennes.
    for texte in ["H", "Hy", "Hyp"] {
        send_edit(&mut a, &doc_a, |d| {
            let t = ops::element_text(d, &note).unwrap();
            t.update(texte, Default::default()).unwrap();
        })
        .await;
        recv_update(&mut b, &doc_b).await;
    }
    for (x, geste) in [
        (1.0, "déplacement"),
        (2.0, "déplacement"),
        // La page le dit dans sa langue.
        (3.0, "move"),
        (4.0, "move"),
        (5.0, "note posée"),
        (6.0, "note posée"),
    ] {
        send_edit(&mut a, &doc_a, |d| {
            ops::move_element(d, &note, x, 0.0).unwrap();
            d.set_next_commit_message(geste);
        })
        .await;
        recv_update(&mut b, &doc_b).await;
    }
    let gestes = || {
        let l = state.store().journal(&p.id).unwrap().recent(5).unwrap();
        l.into_iter().map(|e| e.summary).collect::<Vec<_>>()
    };
    assert_eq!(
        gestes(),
        ["note posée", "note posée", "move", "déplacement", "édition"]
    );

    // Le journal attribue chaque changement ; un navigateur ne peut pas se
    // faire passer pour un agent.
    let journal: Vec<serde_json::Value> = reqwest::Client::new()
        .get(format!("http://{host}/api/projects/{}/journal", p.id))
        .header("x-binome-token", TOKEN)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let who: Vec<_> = journal
        .iter()
        .map(|e| {
            (
                e["actorName"].as_str().unwrap(),
                e["actorKind"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        who,
        [
            ("A", "human"),
            ("A", "human"),
            ("A", "human"),
            ("A", "human"),
            ("A", "human"),
            ("Claude", "agent"),
            ("B", "human"),
            ("A", "human"),
            ("Binome", "system")
        ]
    );

    // L'état survit à un redémarrage.
    state.flush_all();
    let reloaded = state.store().load_doc(&p.id).unwrap();
    assert_eq!(reloaded.get_deep_value(), doc_a.get_deep_value());
}

/// Recharger la page juste après un geste ne le perd pas, même si le moteur
/// avait encore des choses à lui dire.
#[tokio::test]
async fn what_a_page_sent_before_leaving_is_kept() {
    // Assez peu pour que tout soit déjà chez le moteur quand la page s'en va.
    const GESTES: usize = 100;
    let (host, state, _dir) = start().await;
    let p = create_project(&host, "Départ").await;
    let (mut a, doc_a) = join(&host, &p.id, "A").await;
    let (mut b, _doc_b) = join(&host, &p.id, "B").await;
    for i in 0..GESTES {
        send_edit(&mut a, &doc_a, |d| {
            ops::create_note(d, ROOT_CANVAS, 0.0, 0.0, &format!("note {i}")).unwrap();
        })
        .await;
        let bouge = serde_json::json!({ "type": "presence", "state": { "x": i } });
        b.send(Message::Text(bouge.to_string().into()))
            .await
            .unwrap();
    }
    // Le moteur, sur ce même fil, ne lit rien pendant que le réseau finit de lui
    // apporter le tout.
    std::thread::sleep(Duration::from_millis(500));
    drop(a);

    let room = state.room(&p.id).unwrap();
    let notes = || {
        let v = room.read(|d| d.get_deep_value());
        let v = binome_core::loro::ToJson::to_json_value(&v);
        v["elements"].as_object().map_or(0, |e| e.len())
    };
    for _ in 0..200 {
        if notes() == GESTES {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{} gestes gardés sur {GESTES}", notes());
}

/// La page sait ce qui est arrivé, pour renvoyer le reste après une coupure.
#[tokio::test]
async fn each_update_of_a_page_is_acknowledged_to_it_alone() {
    let (host, _state, _dir) = start().await;
    let p = create_project(&host, "Reçu").await;
    let (mut a, doc_a) = join(&host, &p.id, "A").await;
    for texte in ["un", "deux"] {
        send_edit(&mut a, &doc_a, |d| {
            ops::create_note(d, ROOT_CANVAS, 0.0, 0.0, texte).unwrap();
        })
        .await;
    }
    let mut recus = 0;
    while recus < 2 {
        let m = next_json(&mut a).await;
        recus += usize::from(matches!(m, ServerMsg::Recu));
    }
    let (mut b, doc_b) = join(&host, &p.id, "B").await;
    send_edit(&mut a, &doc_a, |d| {
        ops::create_note(d, ROOT_CANVAS, 0.0, 0.0, "trois").unwrap();
    })
    .await;
    // Ce qui vient d'un autre n'est pas un accusé.
    recv_update(&mut b, &doc_b).await;
    let bouge = r#"{"type":"presence","state":{"x":1}}"#;
    a.send(Message::Text(bouge.into())).await.unwrap();
    loop {
        match next_json(&mut b).await {
            ServerMsg::Recu => panic!("B n'a rien envoyé"),
            ServerMsg::Presence { .. } => return,
            _ => {}
        }
    }
}

#[tokio::test]
async fn presence_is_relayed() {
    let (host, _state, _dir) = start().await;
    let p = create_project(&host, "Présence").await;
    let (mut a, _) = join(&host, &p.id, "A").await;
    let (mut b, _) = join(&host, &p.id, "B").await;

    // A apprend l'arrivée de B.
    let msg = loop {
        if let Message::Text(t) = next(&mut a).await {
            break serde_json::from_str::<ServerMsg>(&t).unwrap();
        }
    };
    assert!(matches!(msg, ServerMsg::Presence { ref peer } if peer.actor.name == "B"));

    b.send(Message::Text(
        r#"{"type":"presence","state":{"canvas":"root","x":1,"y":2}}"#.into(),
    ))
    .await
    .unwrap();
    let msg = loop {
        if let Message::Text(t) = next(&mut a).await {
            break serde_json::from_str::<ServerMsg>(&t).unwrap();
        }
    };
    let ServerMsg::Presence { peer } = msg else {
        panic!()
    };
    assert_eq!(peer.state["x"], 1);

    b.close(None).await.unwrap();
    let msg = loop {
        if let Message::Text(t) = next(&mut a).await {
            break serde_json::from_str::<ServerMsg>(&t).unwrap();
        }
    };
    assert!(matches!(msg, ServerMsg::Leave { ref actor_id } if actor_id == "B"));
}

#[tokio::test]
async fn token_and_origin_are_enforced() {
    let (host, _state, _dir) = start().await;
    let c = reqwest::Client::new();
    let url = format!("http://{host}/api/projects");

    assert_eq!(c.get(&url).send().await.unwrap().status(), 401);
    assert_eq!(
        c.get(format!("http://{host}/api/health"))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    let foreign = c
        .get(&url)
        .header("x-binome-token", TOKEN)
        .header("origin", "http://evil.example")
        .send()
        .await
        .unwrap();
    assert_eq!(foreign.status(), 403);
    let missing = c
        .get(format!("http://{host}/api/projects/absent/journal"))
        .header("x-binome-token", TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), 404);
}

#[tokio::test]
async fn harnesses_endpoint_reports_discovery() {
    let (host, _state, _dir) = start().await;
    let c = reqwest::Client::new();
    let url = format!("http://{host}/api/harnesses");
    assert_eq!(c.get(&url).send().await.unwrap().status(), 401);
    let body: serde_json::Value = c
        .get(&url)
        .header("x-binome-token", TOKEN)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(body["harnesses"].is_array());
    assert!(body["localServers"].is_array());
    let missing = c
        .post(format!("http://{host}/api/harnesses/absent/connect"))
        .header("x-binome-token", TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), 404);
}

async fn next_json(ws: &mut Ws) -> ServerMsg {
    loop {
        if let Message::Text(t) = next(ws).await {
            return serde_json::from_str(&t).unwrap();
        }
    }
}

#[tokio::test]
async fn newcomer_is_welcomed_with_present_peers() {
    let (host, _state, _dir) = start().await;
    let p = create_project(&host, "Accueil").await;
    let (_a, _) = join(&host, &p.id, "A").await;

    let url = format!("ws://{host}/ws/projects/{}?token={TOKEN}", p.id);
    let (mut b, _) = connect_async(url).await.unwrap();
    let hello = r#"{"type":"hello","actor":{"id":"B","name":"B","kind":"human"}}"#;
    b.send(Message::Text(hello.into())).await.unwrap();
    let ServerMsg::Welcome { peers, .. } = next_json(&mut b).await else {
        panic!("welcome attendu")
    };
    let names: Vec<_> = peers.iter().map(|p| p.actor.name.as_str()).collect();
    assert_eq!(names, ["A"]);
}

#[tokio::test]
async fn large_updates_are_accepted() {
    let (host, _state, _dir) = start().await;
    let p = create_project(&host, "Gros").await;
    let (mut a, doc_a) = join(&host, &p.id, "A").await;
    let (mut b, doc_b) = join(&host, &p.id, "B").await;
    let big = "x".repeat(2 * 1024 * 1024);
    send_edit(&mut a, &doc_a, |d| {
        ops::create_note(d, ROOT_CANVAS, 0.0, 0.0, &big).unwrap();
    })
    .await;
    recv_update(&mut b, &doc_b).await;
    assert_eq!(doc_a.get_deep_value(), doc_b.get_deep_value());
}

#[tokio::test]
async fn projects_are_listed() {
    let (host, _state, _dir) = start().await;
    let p = create_project(&host, "Listé").await;
    let list: Vec<ProjectInfo> = reqwest::Client::new()
        .get(format!("http://{host}/api/projects"))
        .header("x-binome-token", TOKEN)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(list, [p]);
}

#[tokio::test]
async fn wrong_token_is_refused() {
    let (host, _state, _dir) = start().await;
    let wrong = "x".repeat(TOKEN.len());
    let res = reqwest::Client::new()
        .get(format!("http://{host}/api/projects"))
        .header("x-binome-token", wrong)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 401);
}

#[tokio::test]
async fn interface_is_served_outside_api_and_ws() {
    let (host, _state, _dir) = start().await;
    let c = reqwest::Client::new();
    let get = |path: &str| c.get(format!("http://{host}{path}")).send();

    let index = get("/projet/quelconque").await.unwrap();
    assert_eq!(index.status(), 200);
    assert!(index.text().await.unwrap().contains("<title>Binome"));
    assert_eq!(get("/ws/autre").await.unwrap().status(), 404);
    assert_eq!(get("/api/autre").await.unwrap().status(), 404);

    // Un fichier de l'interface construite est servi tel quel, avec son type.
    let dist = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/dist/assets");
    if let Some(js) = std::fs::read_dir(&dist).ok().and_then(|d| {
        d.filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .find(|n| n.ends_with(".js"))
    }) {
        let res = get(&format!("/assets/{js}")).await.unwrap();
        assert_eq!(res.headers()["content-type"], "text/javascript");
        assert!(
            res.headers()["cache-control"]
                .to_str()
                .unwrap()
                .contains("immutable")
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn agent_scan_runs_in_background() {
    use std::os::unix::fs::PermissionsExt;
    let bin = tempfile::tempdir().unwrap();
    let opencode = bin.path().join("opencode");
    std::fs::write(
        &opencode,
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 1.0; exit 0; fi\nread line\necho '{\"jsonrpc\":\"2.0\",\"id\":0,\"result\":{\"protocolVersion\":1}}'\nread line\necho '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"sessionId\":\"s\"}}'\nsleep 30\n",
    )
    .unwrap();
    std::fs::set_permissions(&opencode, std::fs::Permissions::from_mode(0o755)).unwrap();
    let search = binome_agents::Search {
        dirs: vec![bin.path().to_path_buf()],
        ..Default::default()
    };
    let (host, _state, _dir) = start_with(|store| {
        let agents = binome_agents::Agents::with_search(store.root(), search)
            .handshake_timeout(Duration::from_secs(5));
        AppState::with_agents(store, TOKEN, agents)
    })
    .await;
    let c = reqwest::Client::new();
    let scan = c
        .post(format!("http://{host}/api/harnesses/scan"))
        .header("x-binome-token", TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(scan.status(), 202);
    for _ in 0..100 {
        let body: serde_json::Value = c
            .get(format!("http://{host}/api/harnesses"))
            .header("x-binome-token", TOKEN)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if body["harnesses"][0]["status"]["state"] == "ready" {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("opencode devrait être prêt");
}

fn api(host: &str, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
    reqwest::Client::new()
        .request(method, format!("http://{host}{path}"))
        .header("x-binome-token", TOKEN)
}

#[tokio::test]
async fn settings_are_saved_and_shape_new_projects() {
    let (host, state, _dir) = start().await;
    let get = || api(&host, reqwest::Method::GET, "/api/settings").send();
    let initial: serde_json::Value = get().await.unwrap().json().await.unwrap();
    assert_eq!(initial["writeMode"], "direct");
    assert_eq!(initial["defaultHarness"], serde_json::Value::Null);
    assert_eq!(initial["relayLimit"], 8);
    assert_eq!(initial["containers"], "auto");
    assert_eq!(initial["extraFolders"], serde_json::json!([]));
    assert_eq!(initial["approvals"], serde_json::json!({}));
    assert_eq!(initial["cpus"], "auto");
    assert_eq!(initial["memory"], "auto");
    assert_eq!(initial["emergencyShortcut"], "Ctrl+Shift+Backspace");
    // Le plus sûr par défaut : liste blanche, fournisseur du modèle coché.
    assert_eq!(initial["network"], "allowlist");
    assert_eq!(initial["browser"], "rules");
    assert_eq!(initial["graphicApps"], "card");
    assert_eq!(initial["nestedPodman"], false);
    assert_eq!(initial["projectContainer"], false);
    assert_eq!(initial["strongBarrier"], false);
    assert_eq!(initial["kvm"], false);
    assert_eq!(initial["networkLists"], serde_json::json!(["fournisseur"]));
    assert_eq!(initial["secrets"], serde_json::json!([]));
    assert_eq!(initial["voiceEngine"], "binome");
    assert_eq!(initial["voiceAutoSend"], false);
    assert_eq!(initial["voicePause"], 800);
    assert_eq!(initial["voiceCondenser"], "");
    assert_eq!(initial["modelsDir"], serde_json::Value::Null);
    assert_eq!(initial["imageMaxMb"], 5);
    assert_eq!(initial["imageMaxCount"], 8);
    assert_eq!(initial["clipSeconds"], 5);
    assert_eq!(initial["clipFrames"], 4);
    assert_eq!(initial["flowLimit"], 3);
    assert_eq!(initial["flowStepMinutes"], 10);
    assert_eq!(initial["flowMinutes"], 60);
    assert_eq!(initial["flowDepth"], 3);
    assert_eq!(initial["flowHistory"], 50);
    assert_eq!(initial["previewFirst"], true);
    assert_eq!(initial["previewTests"], "now");
    assert_eq!(initial["previewPending"], 1);
    assert_eq!(initial["testsGuard"], true);
    assert_eq!(initial["defectMinutes"], 5);
    assert_eq!(initial["flowVersions"], 30);
    assert_eq!(initial["rustCrates"], serde_json::json!([]));
    assert_eq!(initial["rustCacheMb"], 2048);
    assert_eq!(initial["modelFallback"], serde_json::json!([]));
    assert_eq!(initial["fallbackReturn"], 60);
    assert_eq!(initial["harnessRestarts"], 1);
    assert_eq!(initial["reserveMinutes"], 60);
    assert_eq!(initial["budget"], serde_json::json!({ "period": "month" }));
    assert_eq!(initial["costAlert"], 100);
    assert_eq!(initial["economyAt"], 0);
    assert_eq!(initial["economyResume"], false);
    assert_eq!(initial["roles"].as_array().unwrap().len(), 5);
    assert_eq!(initial["captureShortcut"], "Ctrl+Alt+C");
    assert_eq!(initial["updateCheck"], "daily");
    assert_eq!(initial["harnessVersions"], serde_json::json!({}));
    assert_eq!(initial["journalSize"], 5);
    assert_eq!(initial["shortcuts"], serde_json::json!({}));
    assert_eq!(initial["knowledge"], "on");
    assert_eq!(initial["knowledgeModel"], "auto");
    assert_eq!(initial["knowledgeExclude"], serde_json::json!([]));
    assert_eq!(initial["knowledgeCitations"], true);
    assert_eq!(initial["agentMemory"], true);
    assert_eq!(initial["projectOptions"], "demander");
    assert_eq!(initial["methods"], true);
    assert_eq!(initial["projectMethods"], "autoriser");
    assert_eq!(initial["sharedMethods"], "demander");
    assert_eq!(initial["explainLevel"], "off");
    assert_eq!(initial["tryFirst"], false);
    assert_eq!(initial["confidenceBadge"], false);

    let wanted = serde_json::json!({
        "theme": "encre",
        "accent": "#ff6b4a",
        "harnesses": {
            "codex": { "enabled": false, "model": null, "effort": null },
            "opencode": { "enabled": true, "model": "qwen", "effort": "high" }
        },
        "defaultHarness": "opencode",
        "writeMode": "suggestion",
        "relayLimit": 5,
        "containers": "docker",
        "extraFolders": [],
        "imageModels": [{ "id": "a", "nom": "A", "sorte": "openai", "adresse": "http://127.0.0.1:1234/v1", "modele": "m" }],
        "mcpServers": [],
        "remote": { "actif": false, "mode": "certificat", "nom": "", "apercus": 3 },
        "approvals": { "delete": "first", "permission": "auto" },
        "cpus": 2,
        "memory": "none",
        "machineCores": 6,
        "machineMemory": 8000,
        "emergencyShortcut": "Ctrl+Alt+P",
        "network": "blocklist",
        "toolsOff": ["git"], "commandBlock": ["docker *"], "commandAsk": ["sudo"],
        "networkLists": ["github"],
        "networkAllow": ["exemple.fr"],
        "networkBlock": ["pub.exemple.com"],
        "browser": "off",
        "graphicApps": "desktop",
        "nestedPodman": true,
        "projectContainer": true,
        "strongBarrier": true,
        "kvm": true,
        "observationDelay": 2500,
        "busRate": 20,
        "agentGuidance": "Sois bref, {humain}.",
        "workspace": "copy",
        "modelFallback": [{ "harness": "codex", "model": "o", "effort": "high" }],
        "fallbackReturn": 0,
        "harnessRestarts": 3,
        "budget": { "cents": 500, "tokens": 90000, "minutes": 45, "period": "week" },
        "costAlert": 0,
        "economyAt": 90,
        "economyResume": true,
        "roles": [{ "id": "poete", "name": "Poète", "prompt": "Réponds en vers.", "readOnly": true }],
        "gitIdentity": { "name": "Ada", "email": "ada@exemple.fr" },
        "terminalPc": true,
        "codeDiagnostics": true,
        "codeHistory": 500,
        "updateCheck": "manual",
        "harnessVersions": {},
        "journalSize": 7,
        "shortcuts": { "annuler": "Alt+Z" },
        "reserveMinutes": 15,
        "voiceEngine": "tool",
        "voiceModel": "whisper-small",
        "voiceLanguage": "fr",
        "voiceAutoSend": true,
        "voiceShortcut": "Alt+V",
        "voicePause": 1500,
        "voiceDelay": 0,
        "voiceCondenser": "ollama/qwen3:4b",
        "voiceBusy": "interrupt",
        "voiceSensitivity": "low",
        "speech": "auto",
        "speechVoice": "piper:fr_fr-upmc-medium",
        "speechSpeed": 130,
        "speechLanguage": "fr",
        "voiceReply": true,
        "voiceWords": { "stop": ["halte"], "wait": [], "cancel": ["non"] },
        "modelsDir": "/srv/modeles",
        "cardNetwork": "none",
        "cardHistory": false,
        "dropFolder": "medias/recus",
        "backupEvery": 6,
        "backupFiles": false,
        "backupDir": "/srv/sauvegardes",
        "backupDays": 3,
        "backupWeeks": 2,
        "backupExclude": ["build"],
        "imageMaxMb": 2,
        "imageMaxCount": 3,
        "clipSeconds": 10,
        "clipFrames": 6,
        "flowLimit": 4,
        "flowStepMinutes": 5,
        "flowMinutes": 6,
        "flowDepth": 7,
        "flowHistory": 8,
        "previewFirst": false,
        "previewTests": "after",
        "previewPending": 2,
        "testsGuard": false,
        "defectMinutes": 7,
        "flowVersions": 9,
        "rustCrates": ["glam@0.34"],
        "rustCacheMb": 512,
        "captureShortcut": "Alt+C",
        "knowledge": "off",
        "knowledgeModel": "off",
        "knowledgeExclude": ["prive/"],
        "knowledgeCitations": false,
        "agentMemory": false,
        "projectOptions": "refuser",
        "methods": false,
        "projectMethods": "demander",
        "sharedMethods": "refuser",
        "explainLevel": "detailed",
        "tryFirst": true,
        "confidenceBadge": true,
        "machineCores": 3,
        "machineMemory": "none"
    });
    let saved = api(&host, reqwest::Method::PUT, "/api/settings")
        .json(&wanted)
        .send()
        .await
        .unwrap();
    assert_eq!(saved.status(), 200);
    let again: serde_json::Value = get().await.unwrap().json().await.unwrap();
    // Une limite d'images hors bornes est refusée, rien n'est changé.
    let mut hors_bornes = wanted.clone();
    hors_bornes["imageMaxMb"] = serde_json::json!(21);
    let refus = api(&host, reqwest::Method::PUT, "/api/settings")
        .json(&hors_bornes)
        .send()
        .await
        .unwrap();
    assert_eq!(refus.status(), 400);
    // Les secrets ne se changent que par /api/secrets : la liste reste vide.
    let mut expected = wanted.clone();
    expected["secrets"] = serde_json::json!([]);
    assert_eq!(again, expected);
    assert_eq!(
        state.store().settings().unwrap().disabled_harnesses(),
        ["codex"]
    );
    assert_eq!(
        state.store().settings().unwrap().containers,
        binome_store::ContainerPref::Docker
    );

    // Un nouveau projet reçoit un agent « Assistant » du harness par défaut,
    // avec son modèle et son effort.
    let p = create_project(&host, "Avec agent").await;
    assert_eq!(p.agents.len(), 1);
    let a = &p.agents[0];
    assert_eq!(a.name, "Assistant");
    assert_eq!(a.harness, "opencode");
    assert_eq!(a.model.as_deref(), Some("qwen"));
    assert_eq!(a.effort.as_deref(), Some("high"));
    assert!(!a.id.is_empty());

    // Une ancienne valeur de thème se lit encore ; un accent invalide est refusé.
    let old = serde_json::json!({ "theme": "light" });
    let res = api(&host, reqwest::Method::PUT, "/api/settings")
        .json(&old)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let read: serde_json::Value = res.json().await.unwrap();
    assert_eq!(read["theme"], "papier");
    let bad = serde_json::json!({ "accent": "#fff;}" });
    let res = api(&host, reqwest::Method::PUT, "/api/settings")
        .json(&bad)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 400);
    assert_eq!(state.store().settings().unwrap().accent, None);
    // Un débit du bus hors de ses bornes aussi.
    let res = api(&host, reqwest::Method::PUT, "/api/settings")
        .json(&serde_json::json!({ "busRate": 0 }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 400);
    // Un motif écarté de l'index qui sort du projet aussi.
    let res = api(&host, reqwest::Method::PUT, "/api/settings")
        .json(&serde_json::json!({ "knowledgeExclude": ["../x"] }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 400);
    // Une place des versions du code hors de ses bornes aussi.
    let res = api(&host, reqwest::Method::PUT, "/api/settings")
        .json(&serde_json::json!({ "codeHistory": 100_001 }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 400);
    // Une file de versions montrées hors de ses bornes aussi.
    let res = api(&host, reqwest::Method::PUT, "/api/settings")
        .json(&serde_json::json!({ "previewPending": 11 }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 400);
    // Une consigne trop longue aussi ; celle de Binome se lit à part.
    let res = api(&host, reqwest::Method::PUT, "/api/settings")
        .json(&serde_json::json!({ "agentGuidance": "x".repeat(20_001) }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 400);
    let de_binome: serde_json::Value = api(&host, reqwest::Method::GET, "/api/consigne-agents")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        de_binome,
        serde_json::json!({ "texte": binome_store::heritage::DEFAULT_AGENT_GUIDANCE })
    );

    // Sans harness par défaut, le projet commence sans agent.
    let none = serde_json::json!({ "theme": "dark" });
    api(&host, reqwest::Method::PUT, "/api/settings")
        .json(&none)
        .send()
        .await
        .unwrap();
    assert!(create_project(&host, "Sans agent").await.agents.is_empty());
}

#[tokio::test]
async fn project_settings_can_be_changed() {
    let (host, state, _dir) = start().await;
    let p = create_project(&host, "Réglé").await;
    let body = serde_json::json!({
        "agents": [
            { "id": "a1", "name": "Rédacteur", "harness": "codex", "model": "gpt", "effort": null },
            { "id": "a2", "name": "Critique", "harness": "codex" },
            { "id": "a3", "name": "Codeur", "harness": "opencode" }
        ],
        "writeMode": "suggestion",
        "accent": "#4a9eff"
    });
    let res = api(
        &host,
        reqwest::Method::PUT,
        &format!("/api/projects/{}/settings", p.id),
    )
    .json(&body)
    .send()
    .await
    .unwrap();
    assert_eq!(res.status(), 200);
    let info: ProjectInfo = res.json().await.unwrap();
    assert_eq!(
        info.agents.len(),
        3,
        "un harness peut fournir plusieurs agents"
    );
    assert_eq!(info.agents[0].model.as_deref(), Some("gpt"));
    assert_eq!(info.agents[1].harness, "codex");
    assert_eq!(
        info.overrides.write_mode,
        Some(binome_store::WriteMode::Suggestion)
    );
    assert_eq!(info.accent.as_deref(), Some("#4a9eff"));

    // Un accent qui n'est pas une couleur #rrggbb est refusé, rien n'est enregistré.
    let bad = serde_json::json!({ "agents": [], "accent": "red" });
    let res = api(
        &host,
        reqwest::Method::PUT,
        &format!("/api/projects/{}/settings", p.id),
    )
    .json(&bad)
    .send()
    .await
    .unwrap();
    assert_eq!(res.status(), 400);
    assert!(res.text().await.unwrap().contains("accent"));
    assert_eq!(state.store().project(&p.id).unwrap().agents.len(), 3);

    // Deux agents du même nom : refusé, rien n'est enregistré.
    let twins = serde_json::json!({
        "agents": [
            { "id": "a1", "name": "Critique", "harness": "codex" },
            { "id": "a2", "name": "critique", "harness": "opencode" }
        ]
    });
    let res = api(
        &host,
        reqwest::Method::PUT,
        &format!("/api/projects/{}/settings", p.id),
    )
    .json(&twins)
    .send()
    .await
    .unwrap();
    assert_eq!(res.status(), 400);
    assert!(res.text().await.unwrap().contains("critique"));
    let kept = state.store().project(&p.id).unwrap();
    assert_eq!(kept.agents.len(), 3);
    let missing = api(&host, reqwest::Method::PUT, "/api/projects/absent/settings")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), 404);
}

#[tokio::test]
async fn deleting_a_project_needs_the_typed_phrase() {
    let (host, _state, _dir) = start().await;
    let p = create_project(&host, "Calcul quantique").await;
    let (mut ws, _) = join(&host, &p.id, "A").await;
    let delete = |confirm: &str| {
        api(
            &host,
            reqwest::Method::DELETE,
            &format!("/api/projects/{}", p.id),
        )
        .json(&serde_json::json!({ "confirm": confirm }))
        .send()
    };

    let refused = delete("supprimer quantique").await.unwrap();
    assert_eq!(refused.status(), 400);
    assert!(refused.text().await.unwrap().contains("supprimer calcul"));
    assert_eq!(
        api(&host, reqwest::Method::GET, "/api/projects")
            .send()
            .await
            .unwrap()
            .json::<Vec<ProjectInfo>>()
            .await
            .unwrap()
            .len(),
        1
    );

    assert_eq!(delete("Supprimer calcul").await.unwrap().status(), 204);
    let ServerMsg::Closed { reason } = next_json(&mut ws).await else {
        panic!("fermeture attendue")
    };
    assert!(reason.contains("supprimé"));
    // Puis le moteur ferme la connexion.
    let end = tokio::time::timeout(Duration::from_secs(5), ws.next())
        .await
        .expect("connexion fermée");
    assert!(
        matches!(end, None | Some(Ok(Message::Close(_))) | Some(Err(_))),
        "{end:?}"
    );
    let list: Vec<ProjectInfo> = api(&host, reqwest::Method::GET, "/api/projects")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(list.is_empty());
    let journal = api(
        &host,
        reqwest::Method::GET,
        &format!("/api/projects/{}/journal", p.id),
    )
    .send()
    .await
    .unwrap();
    assert_eq!(journal.status(), 404);
    assert_eq!(delete("supprimer calcul").await.unwrap().status(), 404);
}

#[cfg(unix)]
#[tokio::test]
async fn startup_applies_settings_and_empties_old_trash() {
    use std::os::unix::fs::PermissionsExt;
    let bin = tempfile::tempdir().unwrap();
    let opencode = bin.path().join("opencode");
    std::fs::write(&opencode, "#!/bin/sh\necho 1.0\n").unwrap();
    std::fs::set_permissions(&opencode, std::fs::Permissions::from_mode(0o755)).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let mut settings = binome_store::Settings::default();
    settings.harnesses.insert(
        "opencode".into(),
        binome_store::HarnessPrefs {
            enabled: false,
            model: None,
            effort: None,
            ..Default::default()
        },
    );
    store.save_settings(&settings).unwrap();
    let old = store.create_project("ancien").unwrap();
    store.trash_project(&old.id).unwrap();
    let trashed = dir.path().join(".corbeille").join(&old.id);
    std::fs::write(trashed.join("supprime-le.txt"), "2020-01-01T00:00:00Z").unwrap();

    let agents = binome_agents::Agents::with_search(
        dir.path(),
        binome_agents::Search {
            dirs: vec![bin.path().to_path_buf()],
            ..Default::default()
        },
    );
    let state = AppState::with_agents(store, TOKEN, agents.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    tokio::spawn(binome_server::serve(listener, state));
    for _ in 0..100 {
        if !trashed.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        !trashed.exists(),
        "la corbeille ancienne est vidée au démarrage"
    );
    agents.scan_and_connect().await;
    let snap = agents.snapshot().await;
    assert!(!snap.agents[0].enabled, "le harness décoché reste inactif");
}
