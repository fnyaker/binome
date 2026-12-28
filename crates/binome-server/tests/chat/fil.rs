//! Remonter le fil au-delà des derniers messages (docs/conversation.md).

use super::*;
use reqwest::Method;

/// Un projet de 300 messages, « m0 » à « m299 ».
async fn long() -> Env {
    let mut projet = String::new();
    let mut e = env_with(vec![], |store| {
        projet = store.create_project("Long").unwrap().id;
        let journal = store.journal(&projet).unwrap();
        for i in 0..300 {
            journal
                .add_message(&binome_core::protocol::ChatMessage {
                    id: format!("m{i}"),
                    channel: "fil".into(),
                    author_id: "h".into(),
                    author_name: "Maître".into(),
                    author_kind: binome_core::ActorKind::Human,
                    text: format!("message {i}"),
                    thought: String::new(),
                    at: "2026-01-01T00:00:00Z".into(),
                    status: binome_core::protocol::MessageStatus::Done,
                    activities: vec![],
                    context: vec![],
                    images: vec![],
                    dictee: None,
                    thread: None,
                })
                .unwrap();
        }
    })
    .await;
    e.project = projet;
    e
}

impl Env {
    async fn page_du_fil(&self, questions: &str) -> (u16, Value) {
        let route = format!("/api/projects/{}/fil?{questions}", self.project);
        let (statut, v) = self.appel_api(Method::GET, &route, Value::Null).await;
        (statut, v)
    }
}

#[tokio::test]
async fn an_old_message_is_read_with_its_neighbours() {
    let e = long().await;
    let bouts = |v: &Value| {
        let m = v["messages"].as_array().unwrap();
        let id = |m: Option<&Value>| m.map_or(json!(null), |m| m["id"].clone());
        json!([m.len(), id(m.first()), id(m.last()), v["avant"], v["apres"]])
    };
    for (questions, attendu) in [
        ("autour=m40", json!([51, "m15", "m65", true, "m66"])),
        ("avant=m15", json!([15, "m0", "m14", false, "m15"])),
        ("apres=m65", json!([50, "m66", "m115", true, "m116"])),
        ("canal=fil", json!([50, "m250", "m299", true, null])),
        ("canal=vide", json!([0, null, null, false, null])),
    ] {
        let (statut, v) = e.page_du_fil(questions).await;
        assert_eq!((statut, bouts(&v)), (200, attendu), "{questions}");
    }
    assert_eq!(
        e.page_du_fil("autour=m40").await.1["messages"][0]["text"],
        "message 15"
    );

    assert_eq!(e.page_du_fil("autour=zut").await.0, 404);
    for faux in ["", "avant=m1&apres=m2", "autour=m1&canal=fil"] {
        let (statut, v) = e.page_du_fil(faux).await;
        assert_eq!(statut, 400, "{faux}");
        assert!(v.to_string().contains("un seul"), "{v}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_being_written_is_read_as_it_is() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("lent").await;
    c.expect("un morceau", |v| v["type"] == "chunk").await;
    let v = e.page_du_fil("canal=fil").await.1;
    let dernier = v["messages"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(dernier["status"], "streaming");
    let dit = |k: &str| dernier[k].as_str().unwrap_or_default().to_owned();
    assert!(!(dit("text") + &dit("thought")).is_empty(), "{dernier}");
}
