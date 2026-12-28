//! Un agent dans plusieurs fils (docs/fils.md) : chacun a sa session, sa file et
//! ses demandes, et ils avancent en même temps.

use super::*;

/// Un fil où travaillent ces agents ; son id.
async fn fil(c: &mut Client, nom: &str, agents: &[&str]) -> String {
    let fil = c.open_channel(Some(nom), agents).await;
    fil["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn one_agent_works_in_several_threads_at_once() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let (x, y) = (
        fil(&mut c, "Un", &["a2"]).await,
        fil(&mut c, "Deux", &["a2"]).await,
    );
    c.say_in(&x, "sois lent").await;
    c.expect("il commence", |v| v["type"] == "chunk").await;
    // Occupé dans « Un », il répond ailleurs sans attendre.
    c.say_in(&y, "un mot").await;
    c.say("@Critique un autre").await;
    let mut finis = std::collections::HashSet::new();
    c.until("les deux autres répondent", |v| {
        let m = &v["message"];
        if v["type"] == "message" && m["authorName"] == "Critique" && m["status"] == "done" {
            finis.insert(m["channel"].as_str().unwrap().to_string());
        }
        finis.len() == 2
    })
    .await;
    assert_eq!(finis, [y.clone(), "fil".to_string()].into(), "« Un » dure");
    // Chaque état dit son fil ; celui du principal n'en nomme pas.
    let h = e.history().await;
    let etats: std::collections::HashMap<_, _> = h["agents"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["agentId"] == "a2")
        .map(|a| (a["thread"].as_str(), a["state"].as_str().unwrap()))
        .collect();
    assert_eq!(etats[&Some(x.as_str())], "thinking", "{etats:?}");
    assert_eq!(etats[&Some(y.as_str())], "idle", "{etats:?}");
    assert_eq!(etats[&None], "idle", "{etats:?}");

    // S'arrêter dans un fil n'arrête que lui.
    let arret = |fil: &str| json!({ "type": "stop", "agentId": "a2", "thread": fil });
    c.send(arret(&y)).await;
    c.say_in(&y, "encore là").await;
    c.until("il répond encore", is_done_in("Critique", y.clone()))
        .await;
    assert_eq!(texts(&e.history().await, "Critique").len(), 4);
    c.send(arret(&x)).await;
    let m = c
        .expect("arrêté", is_message("Critique", "cancelled"))
        .await;
    assert_eq!(m["message"]["channel"], x);
}

#[tokio::test]
async fn a_request_names_the_thread_it_comes_from() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let x = fil(&mut c, "Un", &["a2"]).await;
    c.say_in(&x, "permission").await;
    let p = c.expect("demande", |v| v["type"] == "permission").await;
    assert_eq!((&p["agentId"], &p["thread"]), (&json!("a2"), &json!(x)));
    // Elle n'arrête pas l'agent ailleurs.
    c.say("@Critique bonjour").await;
    c.expect("il répond", is_done_in("Critique", "fil".into()))
        .await;
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
        .await;
    c.expect("il finit", is_done_in("Critique", x)).await;
}

#[tokio::test]
async fn an_answer_returns_to_the_thread_that_asked() {
    let e = env_mcp(two_agents()).await;
    let mut c = e.join("Maître").await;
    let x = fil(&mut c, "Un", &["a1"]).await;
    // Depuis « Un », l'agent confie un travail à un autre.
    c.say_in(&x, "outil:ouvrir Critique dis:fait").await;
    let ouvert = c.expect("fil ouvert", |v| v["type"] == "channel").await["channel"].clone();
    assert_eq!(ouvert["parent"], x);
    let id = ouvert["id"].as_str().unwrap().to_string();
    c.expect("Critique répond", is_done_in("Critique", id.clone()))
        .await;
    // La réponse le réveille là où il l'a demandée, pas dans le fil principal.
    let m = c
        .expect("il la reçoit", is_done_in("Assistant", id.clone()))
        .await;
    assert_eq!(m["message"]["thread"], x);
    let h = e.quiet().await;
    let ailleurs = h["agents"].as_array().unwrap();
    assert!(
        !ailleurs
            .iter()
            .any(|a| a["agentId"] == "a1" && a["thread"].is_null() && !a["context"].is_null()),
        "aucune session dans le fil principal : {ailleurs:?}"
    );
}

#[tokio::test]
async fn an_agent_does_not_wake_itself_elsewhere_by_accident() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let x = fil(&mut c, "Un", &["a1", "a2"]).await;
    let ecrire = |texte: &str| json!({ "canal": x, "texte": texte });
    e.ok("a1", "ecrire", ecrire("dis:pour Critique")).await;
    c.expect("Critique répond", is_done_in("Critique", x.clone()))
        .await;
    let h = e.quiet().await;
    let a_dit = |h: &Value, texte: &str| {
        in_channel(h, &x)
            .iter()
            .filter(|(qui, dit)| qui == "Assistant" && dit == texte)
            .count()
    };
    assert_eq!(a_dit(&h, "pour Critique"), 0, "{h}");
    // S'il se nomme, il se parle.
    e.ok("a1", "ecrire", ecrire("dis:moi @Assistant")).await;
    c.expect("il répond", is_done_in("Assistant", x.clone()))
        .await;
}

#[tokio::test]
async fn an_unknown_thread_has_no_tools() {
    let e = env(two_agents()).await;
    let res = http()
        .post(e.mcp_url("a1&fil=absent"))
        .header("x-binome-token", TOKEN)
        .body(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 404);
}
