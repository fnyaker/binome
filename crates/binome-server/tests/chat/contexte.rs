//! Contexte et compactage (chantier 2, `docs/contexte.md`) : mesure lue ou
//! estimée, compactage au seuil ou à la demande (par `/compact` du harness ou
//! par session neuve), résumés de passation, commandes du fil. Toujours le
//! faux harness de `chat.rs`.

use super::*;

/// La consigne fixe du résumé de passation (son début).
const HANDOFF: &str = "Binome va compacter ton contexte. Écris ton résumé de passation";

fn with(mut agent: Value, extra: Value) -> Value {
    for (k, v) in extra.as_object().unwrap() {
        agent[k] = v.clone();
    }
    agent
}

fn is_context(agent: &'static str) -> impl Fn(&Value) -> bool {
    move |v| v["type"] == "context" && v["agentId"] == agent
}

fn system_texts(h: &Value) -> Vec<String> {
    texts(h, "Binome")
}

impl Env {
    /// `GET /api/projects/{id}/handoffs` avec ces paramètres.
    async fn handoffs(&self, query: &[(&str, &str)]) -> (u16, Value) {
        let res = http()
            .get(format!(
                "http://{}/api/projects/{}/handoffs",
                self.host, self.project
            ))
            .header("x-binome-token", TOKEN)
            .query(query)
            .send()
            .await
            .unwrap();
        let status = res.status().as_u16();
        (status, res.json().await.unwrap_or(Value::Null))
    }

    /// Attend un message système qui contient `part`.
    async fn wait_system(&self, part: &str) -> Value {
        self.wait_history(part, |h| system_texts(h).iter().any(|t| t.contains(part)))
            .await
    }
}

#[tokio::test]
async fn the_context_is_estimated_then_read_from_the_harness() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    let frames = c.until("contexte", is_context("a1")).await;
    let context = &frames.last().unwrap()["context"];
    assert_eq!(context["estimated"], true);
    assert_eq!(context["max"], Value::Null);
    assert_eq!(context["compactAt"], 80);
    // La consigne et la réponse, à 4 caractères par jeton.
    let prompts = e.prompts_of("Assistant");
    let sent: usize = prompts[0].iter().map(|b| b.chars().count()).sum();
    let reply = "Reçu : bonjour [modèle rapide]".chars().count() + "Je réfléchis.".chars().count();
    assert_eq!(context["used"], (sent + reply).div_ceil(4));
    // Le harness a annoncé ses commandes.
    assert!(
        frames
            .iter()
            .any(|f| f["type"] == "commands" && f["commands"][0]["name"] == "compact"),
        "{frames:#?}"
    );

    c.say("usage:1200/200000").await;
    let v = c.expect("contexte annoncé", is_context("a1")).await;
    assert_eq!(
        v["context"],
        json!({ "used": 1200, "max": 200000, "compactAt": 80, "estimated": false })
    );
    let h = e.quiet().await;
    let a1 = &h["agents"][0];
    assert_eq!(a1["context"]["used"], 1200);
    assert_eq!(a1["commands"][0]["name"], "compact");
    assert_eq!(
        h["agents"][1]["context"],
        Value::Null,
        "Critique n'a pas de session"
    );
}

#[tokio::test]
async fn the_setting_caps_the_announced_size_and_comes_from_the_model() {
    let e = env(two_agents()).await;
    let res = e
        .put_settings(|s| {
            s["harnesses"]["opencode"] =
                json!({ "enabled": true, "models": { "rapide": { "contextMax": 150000, "compactAt": 95 } } })
        })
        .await;
    assert!(res.status().is_success());
    let mut c = e.join("Maître").await;
    c.say("usage:1200/200000").await;
    let v = c.expect("contexte", is_context("a1")).await;
    assert_eq!(v["context"]["max"], 150000);
    assert_eq!(v["context"]["compactAt"], 95);
}

#[tokio::test]
async fn the_threshold_compacts_with_slash_compact_between_two_turns() {
    let e = env(vec![
        with(agent("a1", "Assistant"), json!({ "contextMax": 10000 })),
        agent("a2", "Critique"),
    ])
    .await;
    let mut c = e.join("Maître").await;
    c.say("usage:8500/200000").await;
    let h = e
        .wait_system("compacté (seuil de 80 % atteint) par son harness (/compact)")
        .await;
    assert!(system_texts(&h).contains(
        &"Contexte de « Assistant » compacté (seuil de 80 % atteint) par son harness (/compact). Résumé de passation enregistré.".to_string()
    ));
    // Le résumé n'est pas publié dans le fil.
    assert!(
        !texts(&h, "Assistant")
            .iter()
            .any(|t| t.contains("Décisions")),
        "{h}"
    );
    let prompts = e.prompts_of("Assistant");
    assert_eq!(prompts.len(), 3, "{prompts:?}");
    assert!(prompts[1][0].starts_with(HANDOFF), "{:?}", prompts[1]);
    assert_eq!(prompts[2], ["/compact"]);
    // Le harness annonce 1 000 jetons après son compactage.
    let h = e.quiet().await;
    assert_eq!(
        h["agents"][0]["context"],
        json!({ "used": 1000, "max": 10000, "compactAt": 80, "estimated": false })
    );
    let (status, list) = e.handoffs(&[]).await;
    assert_eq!(status, 200);
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["agentId"], "a1");
    assert_eq!(list[0]["agentName"], "Assistant");
    assert_eq!(list[0]["reason"], "threshold");
    assert_eq!(list[0]["way"], "harness");
    assert_eq!(list[0]["used"], 8500);
    assert_eq!(list[0]["max"], 10000);
    assert_eq!(
        list[0]["text"],
        "Décisions : aucune. État : usage:8500/200000. Fichiers : aucun. Suite : continuer."
    );
    // Pas de nouveau compactage tant que le seuil n'est pas atteint.
    c.say("encore").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    e.quiet().await;
    assert_eq!(e.prompts_of("Assistant").len(), 4);
}

#[tokio::test]
async fn without_slash_compact_a_new_session_resumes_the_thread_with_the_handoff() {
    let e = env(vec![
        with(agent("a1", "Assistant"), json!({ "contextMax": 1000 })),
        agent("a2", "Critique"),
    ])
    .await;
    e.flags("--sans-compact");
    let mut c = e.join("Maître").await;
    // Environ 1 000 jetons estimés : au-delà de 80 % de 1 000.
    let long = format!("écris le plan {}", "x".repeat(4000));
    c.say(&long).await;
    let h = e.wait_system("par Binome : session neuve").await;
    assert!(system_texts(&h).contains(
        &"Contexte de « Assistant » compacté (seuil de 80 % atteint) par Binome : session neuve au prochain message, avec le résumé de passation.".to_string()
    ));
    let h = e.quiet().await;
    assert_eq!(h["agents"][0]["context"], Value::Null, "plus de session");
    let first = e.alive_pids();
    assert!(
        first.is_empty(),
        "l'ancienne session est fermée : {first:?}"
    );
    let (_, list) = e.handoffs(&[("agent", "a1")]).await;
    assert_eq!(list[0]["way"], "session");
    assert_eq!(list[0]["max"], 1000);

    // Le fil reprend dans une session neuve, avec le résumé.
    c.say("et la suite ?").await;
    c.expect("réponse", |v| {
        is_message("Assistant", "done")(v)
            && v["message"]["text"] == "Reçu : et la suite ? [modèle rapide]"
    })
    .await;
    let prompts = e.prompts_of("Assistant");
    let last = prompts.last().unwrap();
    assert!(
        last[0].starts_with("Tu es l'agent « Assistant »"),
        "{last:?}"
    );
    assert!(
        last[0].contains(&format!(
            "\n\nRésumé de passation de ta session précédente :\nDécisions : aucune. État : {long}."
        )),
        "{last:?}"
    );
    assert_eq!(last[1], "[fil] Maître : et la suite ?");
    // Le résumé dépasse à lui seul le seuil, mais le premier tour qui suit un
    // compactage n'en déclenche pas d'autre.
    e.quiet().await;
    assert_eq!(e.handoffs(&[]).await.1.as_array().unwrap().len(), 1);
    // Le résumé ne sert qu'une fois.
    c.say("/vider").await;
    e.wait_system("Session de « Assistant » vidée").await;
    c.say("encore").await;
    c.expect("réponse", |v| {
        is_message("Assistant", "done")(v)
            && v["message"]["text"] == "Reçu : encore [modèle rapide]"
    })
    .await;
    let prompts = e.prompts_of("Assistant");
    assert!(!prompts.last().unwrap()[0].contains("Résumé de passation"));
}

#[tokio::test]
async fn slash_compacter_compacts_on_demand() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("/compacter").await;
    let h = e.wait_system("n'a pas de session ouverte").await;
    assert!(
        system_texts(&h)
            .contains(&"« Assistant » n'a pas de session ouverte : rien à compacter.".to_string())
    );
    // La commande reste dans le fil, sans réponse de l'agent.
    assert_eq!(texts(&h, "Maître"), ["/compacter"]);
    assert!(texts(&h, "Assistant").is_empty());

    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    c.say("@Assistant /compacter").await;
    e.wait_system("compacté à ta demande par son harness").await;
    let (_, list) = e.handoffs(&[]).await;
    assert_eq!(list[0]["reason"], "command");
    assert_eq!(list[0]["way"], "harness");
    let h = e.quiet().await;
    assert_eq!(
        texts(&h, "Assistant").len(),
        1,
        "seul « bonjour » a une réponse"
    );
    assert!(e.prompts_of("Critique").is_empty());
}

#[tokio::test]
async fn a_silent_harness_leaves_an_estimate_after_its_compaction() {
    let e = env(two_agents()).await;
    e.flags("--sans-usage");
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    c.say("/compacter").await;
    e.wait_system("compacté à ta demande par son harness").await;
    let h = e.quiet().await;
    // Le résumé, puis l'échange de `/compact` : la demande, la réflexion, la
    // réponse. À 4 caractères par jeton.
    let chars: usize = [
        "Décisions : aucune. État : bonjour. Fichiers : aucun. Suite : continuer.",
        "/compact",
        "Je relis.",
        "Contexte compacté.",
    ]
    .iter()
    .map(|t| t.chars().count())
    .sum();
    let context = &h["agents"][0]["context"];
    assert_eq!(context["estimated"], true);
    assert_eq!(context["used"], chars.div_ceil(4));
}

#[tokio::test]
async fn an_empty_handoff_cancels_the_compaction() {
    let e = env(two_agents()).await;
    e.flags("--sans-resume");
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    c.say("/compacter").await;
    e.wait_system("Compactage de « Assistant » annulé : le résumé de passation n'a pas abouti.")
        .await;
    e.quiet().await;
    assert!(e.handoffs(&[]).await.1.as_array().unwrap().is_empty());
    assert_eq!(e.alive_pids().len(), 1, "la session reste");
}

#[tokio::test]
async fn an_archived_project_does_not_compact() {
    let e = env(two_agents()).await;
    let res = e
        .put_project(json!({ "agents": two_agents(), "archived": true }))
        .await;
    assert_eq!(res.status(), 200);
    let mut c = e.join("Maître").await;
    c.say("/compacter").await;
    let h = e.wait_system("Ce projet est archivé").await;
    assert_eq!(system_texts(&h).len(), 1);
}

#[tokio::test]
async fn slash_vider_starts_again_from_the_instruction() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("/vider").await;
    e.wait_system("« Assistant » n'a pas de session ouverte : rien à vider.")
        .await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let before = e.alive_pids();
    assert_eq!(before.len(), 1);
    c.say("/vider").await;
    c.expect("contexte vidé", |v| {
        is_context("a1")(v) && v["context"].is_null()
    })
    .await;
    e.wait_system(
        "Session de « Assistant » vidée : la prochaine repart de la consigne, sans résumé.",
    )
    .await;
    assert!(e.handoffs(&[]).await.1.as_array().unwrap().is_empty());
    c.say("encore").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let prompts = e.prompts_of("Assistant");
    assert_eq!(prompts.len(), 2);
    assert!(prompts[1][0].starts_with("Tu es l'agent « Assistant »"));
    assert!(!e.alive_pids().contains(&before[0]));
}

#[tokio::test]
async fn slash_contexte_reports_each_targeted_agent() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("@Critique /contexte").await;
    e.wait_system("« Critique » n'a pas de session ouverte : son contexte est vide.")
        .await;
    c.say("usage:1200/200000 @tous").await;
    e.wait_history("deux réponses", |h| {
        texts(h, "Assistant").len() == 1 && texts(h, "Critique").len() == 1
    })
    .await;
    e.quiet().await;
    c.say("/contexte @tous").await;
    let want = |name: &str| {
        format!(
            "Contexte de « {name} » : 1 200 / 200 000 jetons (0 %, annoncé par le harness). Compactage automatique à 80 % (160 000 jetons). Commandes du harness : /compact."
        )
    };
    let h = e
        .wait_history("deux rapports", |h| {
            system_texts(h).contains(&want("Critique"))
                && system_texts(h).contains(&want("Assistant"))
        })
        .await;
    assert_eq!(
        texts(&h, "Assistant").len(),
        1,
        "pas de réponse à la commande"
    );
}

#[tokio::test]
async fn slash_arreter_stops_the_turn() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("lent").await;
    c.expect("ça écrit", |v| v["type"] == "chunk").await;
    c.say("/arreter").await;
    let v = c
        .expect("arrêté", is_message("Assistant", "cancelled"))
        .await;
    assert!(v["message"]["text"].as_str().unwrap().starts_with('.'));
    let h = e.quiet().await;
    assert_eq!(texts(&h, "Maître"), ["lent", "/arreter"]);
}

#[tokio::test]
async fn a_harness_command_is_sent_as_is_and_others_are_messages() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    // Avant la session, la commande n'est pas connue : c'est un message.
    c.say("/inconnue").await;
    let done = c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(done["message"]["text"], "Reçu : /inconnue [modèle rapide]");
    c.say("/compact @Assistant").await;
    let done = c.expect("compacté", is_message("Assistant", "done")).await;
    assert_eq!(done["message"]["text"], "Contexte compacté.");
    let prompts = e.prompts_of("Assistant");
    assert_eq!(prompts[1], ["/compact"]);
    // Ce que le harness compacte seul est affiché et gardé.
    e.wait_system("Le harness de « Assistant » a compacté son contexte.")
        .await;
    let (_, list) = e.handoffs(&[]).await;
    assert_eq!(list[0]["reason"], "harness");
    assert_eq!(list[0]["text"], "Résumé du harness.");
    // Le résumé du harness a pu perdre la consigne : elle est redonnée.
    c.say("la suite").await;
    c.expect("réponse", |v| {
        is_message("Assistant", "done")(v)
            && v["message"]["text"] == "Reçu : la suite [modèle rapide]"
    })
    .await;
    let last = e.prompts_of("Assistant").pop().unwrap();
    assert!(
        last[0].starts_with("Tu es l'agent « Assistant »"),
        "{last:?}"
    );
}

#[tokio::test]
async fn a_command_written_by_an_agent_is_only_a_message() {
    // Seul l'humain commande un harness : un agent qui écrit « /compact »
    // à un autre lui envoie un message ordinaire.
    let e = env_mcp(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("@Critique bonjour").await;
    c.expect("Critique a sa session", is_message("Critique", "done"))
        .await;
    limit_relays(&e, 1);
    // Dans un canal privé, seul Assistant lit la demande et écrit à Critique.
    let channel = c.open_channel(Some("Atelier"), &["a1"]).await;
    let id = channel["id"].as_str().unwrap();
    c.say_in(id, "outil:ecrire fil @Critique /compact").await;
    c.expect("Critique répond", is_done_in("Critique", "fil".to_string()))
        .await;
    let h = e.quiet().await;
    let fil = in_channel(&h, "fil");
    let last = fil.iter().rfind(|(a, _)| a != "Binome").unwrap();
    assert_eq!(last.0, "Critique");
    assert_ne!(last.1, "Contexte compacté.", "{fil:#?}");
    assert!(last.1.contains("/compact"), "{fil:#?}");
    assert!(e.prompts_of("Critique").iter().all(|p| p != &["/compact"]));
}

#[tokio::test]
async fn a_harness_compacting_on_its_own_is_shown_in_the_thread() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("compacte-seul").await;
    let frames = c.until("réponse", is_message("Assistant", "done")).await;
    let activities: Vec<&Value> = frames
        .iter()
        .filter(|f| f["type"] == "activity" && f["activity"]["id"] == "compaction-k1")
        .collect();
    assert_eq!(activities.len(), 2, "{frames:#?}");
    assert_eq!(
        activities[0]["activity"]["title"],
        "Compactage du contexte par le harness"
    );
    assert_eq!(activities[0]["activity"]["status"], "in_progress");
    assert_eq!(activities[1]["activity"]["status"], "completed");
    let h = e
        .wait_system("Le harness de « Assistant » a compacté son contexte.")
        .await;
    let done = messages(&h)
        .into_iter()
        .find(|m| m["authorName"] == "Assistant")
        .unwrap();
    assert!(
        done["text"]
            .as_str()
            .unwrap()
            .starts_with("Reçu : compacte-seul")
    );
    let (_, list) = e.handoffs(&[("agent", "a1"), ("limit", "5")]).await;
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["way"], "harness");
    assert_eq!(list[0]["reason"], "harness");
    assert!(
        e.handoffs(&[("agent", "a2")])
            .await
            .1
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn a_session_that_ends_empties_the_gauge() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("usage:1200/200000").await;
    c.expect("contexte", is_context("a1")).await;
    // L'arrêt d'urgence ferme la session : la jauge et les commandes se vident.
    c.send(json!({ "type": "emergencyStop" })).await;
    let v = c
        .expect("commandes vidées", |v| {
            v["type"] == "commands" && v["agentId"] == "a1"
        })
        .await;
    assert_eq!(v["commands"], json!([]));
    let v = c.expect("jauge vidée", is_context("a1")).await;
    assert_eq!(v["context"], Value::Null);
    let h = e.quiet().await;
    assert_eq!(h["agents"][0]["context"], Value::Null);
    assert_eq!(h["agents"][0]["commands"], json!([]));

    // Un agent qui change de modèle repart d'une session neuve.
    c.say("usage:1500/200000").await;
    let v = c.expect("contexte", is_context("a1")).await;
    assert_eq!(v["context"]["used"], 1500);
    let a1 = with(agent("a1", "Assistant"), json!({ "model": "fort" }));
    assert_eq!(
        e.put_project(json!({ "agents": [a1, agent("a2", "Critique")] }))
            .await
            .status(),
        200
    );
    let v = c.expect("jauge vidée", is_context("a1")).await;
    assert_eq!(v["context"], Value::Null);
    let h = e.quiet().await;
    assert_eq!(h["agents"][0]["context"], Value::Null);
    assert_eq!(h["agents"][0]["commands"], json!([]));
}

#[tokio::test]
async fn context_settings_are_checked() {
    let e = env(two_agents()).await;
    let res = e
        .put_settings(|s| {
            s["harnesses"]["opencode"] = json!({ "models": { "rapide": { "compactAt": 5 } } })
        })
        .await;
    assert_eq!(res.status(), 400);
    let res = e
        .put_project(
            json!({ "agents": [with(agent("a1", "Assistant"), json!({ "contextMax": 10 }))] }),
        )
        .await;
    assert_eq!(res.status(), 400);
    let res = e
        .put_project(json!({ "agents": two_agents(), "compactAt": 101 }))
        .await;
    assert_eq!(res.status(), 400);
    let res = e
        .put_project(json!({ "agents": two_agents(), "compactAt": 0, "contextMax": 64000 }))
        .await;
    assert!(res.status().is_success());
}

#[tokio::test]
async fn the_handoffs_of_an_unknown_project_are_not_found() {
    let e = env(two_agents()).await;
    let res = http()
        .get(format!("http://{}/api/projects/inconnu/handoffs", e.host))
        .header("x-binome-token", TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 404);
    let res = http()
        .get(format!(
            "http://{}/api/projects/{}/handoffs",
            e.host, e.project
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 401, "jeton exigé");
}
