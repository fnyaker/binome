//! Critère de sortie du jalon M0 : deux clients éditent le même canevas en
//! direct, et le moteur peut lui-même écrire dans le projet.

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
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::new(Store::open(dir.path()).unwrap(), TOKEN);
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
async fn agents_endpoint_reports_discovery() {
    let (host, _state, _dir) = start().await;
    let c = reqwest::Client::new();
    let url = format!("http://{host}/api/agents");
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
    assert!(body["agents"].is_array());
    assert!(body["localServers"].is_array());
    let missing = c
        .post(format!("http://{host}/api/agents/absent/connect"))
        .header("x-binome-token", TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), 404);
}
