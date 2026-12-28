//! Un agent en panne (`docs/pannes.md`), de bout en bout : relancé, passé à
//! un modèle de secours, mis en pause.

use super::*;

fn avec(id: &str, nom: &str, reglages: Value) -> Value {
    let mut a = agent(id, nom);
    a.as_object_mut()
        .unwrap()
        .extend(reglages.as_object().unwrap().clone());
    a
}

fn secours() -> Value {
    json!({
        "model": "rapide",
        "modelFallback": [
            { "harness": "opencode", "model": "rapide" },
            { "harness": "opencode", "model": "fort" }
        ]
    })
}

impl Env {
    pub(super) async fn sur_agent(&self, agent: &str, geste: &str, corps: Value) -> u16 {
        http()
            .post(format!(
                "http://{}/api/projects/{}/agents/{agent}/{geste}",
                self.host, self.project
            ))
            .header("x-binome-token", TOKEN)
            .json(&corps)
            .send()
            .await
            .unwrap()
            .status()
            .as_u16()
    }
}

async fn reponse(c: &mut Client) -> String {
    let m = c.expect("réponse", is_message("Assistant", "done")).await;
    m["message"]["text"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn a_crashed_harness_starts_again_and_knows_what_it_had_done() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("plante:temoin").await;
    let text = system_text(&mut c).await;
    assert!(
        text.starts_with("L'agent « Assistant » a rencontré une erreur : ")
            && text.ends_with(". Binome le relance."),
        "{text}"
    );
    assert!(reponse(&mut c).await.contains("plante:temoin"));
    let essais = e.prompts_of("Assistant");
    let dernier = essais.last().unwrap();
    let repris = &dernier[dernier.len() - 2];
    assert!(
        repris.starts_with("Un premier essai de ce tour s'est interrompu"),
        "{repris}"
    );
    assert!(repris.ends_with("Déjà écrit : Je commence."), "{repris}");
    assert_eq!(e.quiet().await["agents"][0]["state"], "idle");
}

#[tokio::test]
async fn without_restarts_a_crash_is_only_reported() {
    let e = env(vec![avec(
        "a1",
        "Assistant",
        json!({ "harnessRestarts": 0 }),
    )])
    .await;
    e.flags("--crash");
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    let text = system_text(&mut c).await;
    assert!(!text.contains("relance"), "{text}");
    e.quiet_errors().await;
}

/// Un harness qui plante à chaque fois ne se relance pas sans fin.
#[tokio::test]
async fn restarts_are_counted() {
    let e = env(vec![avec(
        "a1",
        "Assistant",
        json!({ "harnessRestarts": 2 }),
    )])
    .await;
    e.flags("--crash");
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    for relance in [true, true, false] {
        let text = system_text(&mut c).await;
        assert_eq!(text.ends_with("Binome le relance."), relance, "{text}");
    }
    e.quiet_errors().await;
}

#[tokio::test]
async fn a_model_at_its_limit_hands_over_until_the_human_calls_it_back() {
    let e = env(vec![avec("a1", "Assistant", secours())]).await;
    let mut c = e.join("Maître").await;
    c.say("limite:rapide").await;
    let annonce = c.expect("secours", |v| v["type"] == "agentFallback").await;
    assert_eq!(annonce["model"], "fort (opencode)");
    let text = system_text(&mut c).await;
    assert_eq!(
        text,
        "L'agent « Assistant » a rencontré une erreur : le harness a refusé : limite d'utilisation atteinte. Il continue avec fort (opencode), et réessaie rapide (opencode) dans 1 h."
    );
    assert_eq!(reponse(&mut c).await, "Reçu : limite:rapide [modèle fort]");
    let h = e.quiet().await;
    assert_eq!(h["agents"][0]["fallback"], "fort (opencode)");

    // Il y reste, dans la même session.
    e.set_agents(vec![avec("a1", "Assistant", secours())]).await;
    c.say("encore").await;
    assert_eq!(reponse(&mut c).await, "Reçu : encore [modèle fort]");
    assert_eq!(e.alive_pids().len(), 1);

    assert_eq!(e.sur_agent("a1", "premier-modele", json!({})).await, 204);
    let retour = c.expect("retour", |v| v["type"] == "agentFallback").await;
    assert_eq!(retour["model"], Value::Null);
    c.say("et là").await;
    assert_eq!(reponse(&mut c).await, "Reçu : et là [modèle rapide]");
}

#[tokio::test]
async fn when_every_model_failed_the_agent_stops_and_starts_over_next_time() {
    let mut reglages = secours();
    reglages["modelFallback"][1]["harness"] = json!("absent");
    reglages["fallbackReturn"] = json!(0);
    let e = env(vec![avec("a1", "Assistant", reglages)]).await;
    let mut c = e.join("Maître").await;
    c.say("limite:rapide").await;
    let text = system_text(&mut c).await;
    assert!(text.ends_with("Il continue avec fort (absent)."), "{text}");
    let text = system_text(&mut c).await;
    assert!(text.contains("est introuvable sur ce PC"), "{text}");
    let h = e.quiet_errors().await;
    assert_eq!(h["agents"][0].get("fallback"), None);
    c.say("encore").await;
    assert_eq!(reponse(&mut c).await, "Reçu : encore [modèle rapide]");
}

#[tokio::test]
async fn a_paused_agent_keeps_its_messages_until_it_goes_on() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    assert_eq!(
        e.sur_agent("absent", "pause", json!({ "pause": true }))
            .await,
        400
    );
    for _ in 0..2 {
        assert_eq!(
            e.sur_agent("a1", "pause", json!({ "pause": true })).await,
            204
        );
    }
    let p = c.expect("pause", |v| v["type"] == "agentPause").await;
    assert_eq!(
        (&p["agentId"], &p["pause"]),
        (&json!("a1"), &json!("human"))
    );
    assert_eq!(
        system_text(&mut c).await,
        "« Assistant » est en pause : ce que tu lui écris l'attend."
    );
    c.say("un").await;
    assert_eq!(
        system_text(&mut c).await,
        "« Assistant » est en pause : ton message l'attend."
    );
    // Des réglages enregistrés gardent la pause ; un agent retiré perd la sienne.
    e.sur_agent("a2", "pause", json!({ "pause": true })).await;
    e.set_agents(vec![two_agents()[0].clone()]).await;
    e.set_agents(two_agents()).await;
    system_text(&mut c).await;
    // L'autre travaille.
    c.say("@Critique bonjour").await;
    c.expect("réponse", is_message("Critique", "done")).await;
    let h = e.history().await;
    assert_eq!(h["agents"][0]["pause"], "human");
    assert!(e.prompts_of("Assistant").is_empty());

    assert_eq!(
        e.sur_agent("a1", "pause", json!({ "pause": false })).await,
        204
    );
    assert_eq!(reponse(&mut c).await, "Reçu : un [modèle rapide]");
    assert_eq!(e.history().await["agents"][0].get("pause"), None);
}

impl Env {
    /// Ajoute la machine « pc », allumée ou non.
    fn pc(&self, allumee: bool) {
        let machine = binome_machines::Machine {
            coeurs: binome_machines::Coeurs::milliemes(8000),
            memoire_mo: 100_000,
            gpu: false,
            allumee,
            plafonds: Default::default(),
            projets: None,
        };
        let places = self.state.agents().places();
        places.regler_machine("pc", machine).unwrap();
    }
}

#[tokio::test]
async fn an_agent_whose_machine_is_off_hands_over_until_it_comes_back() {
    let mut reglages = secours();
    reglages["machine"] = json!("seulement:pc");
    let agents = vec![avec("a1", "Assistant", reglages)];
    let e = env_container(agents, ContainerPref::Auto, &["podman"]).await;
    e.pc(false);
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    assert_eq!(
        system_text(&mut c).await,
        "L'agent « Assistant » ne travaille que sur « pc », qui est éteinte. Il continue avec fort (opencode), et reprend rapide (opencode) quand « pc » revient."
    );
    assert_eq!(reponse(&mut c).await, "Reçu : bonjour [modèle fort]");
    c.say("encore").await;
    assert_eq!(reponse(&mut c).await, "Reçu : encore [modèle fort]");

    // Elle revient : il y retourne au message suivant. Sa connexion ne peut pas
    // y aller, et rien ne part ailleurs à sa place.
    e.pc(true);
    c.say("et là").await;
    let retour = |v: &Value| v["type"] == "agentFallback" && v["model"].is_null();
    c.expect("retour", retour).await;
    assert_eq!(
        system_text(&mut c).await,
        "L'agent « Assistant » n'a pas pu démarrer : il ne peut pas travailler sur « pc » : opencode garde une connexion entière, que Binome n'envoie pas à un autre ordinateur. Il continue avec fort (opencode), et réessaie rapide (opencode) dans 1 h."
    );
    assert_eq!(reponse(&mut c).await, "Reçu : et là [modèle fort]");
}

#[tokio::test]
async fn without_another_model_an_agent_waits_for_its_machine() {
    // Le modèle de secours attend la même machine : il ne sert à rien.
    let reglages = json!({
        "harness": "claude-code",
        "modelFallback": [{ "harness": "claude-code", "model": "fort" }]
    });
    let agents = vec![avec("a1", "Assistant", reglages)];
    let e = env_container(agents, ContainerPref::Auto, &["podman"]).await;
    super::connexion::installer(&e, &json!({})).await;
    let prefs = serde_json::from_value(json!({ "machine": "seulement:pc" })).unwrap();
    let mut reglages = e.state.store().settings().unwrap();
    reglages.harnesses.insert("claude-code".into(), prefs);
    e.state.store().save_settings(&reglages).unwrap();
    e.pc(false);
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("attente", |v| {
        v["type"] == "agentState" && v["detail"] == "En attente d'une place : « pc » est éteinte"
    })
    .await;
    assert!(e.prompts_of("Assistant").is_empty());
    assert_eq!(e.history().await["agents"][0].get("fallback"), None);
    // L'humain lui rend le serveur : son message suivant y part.
    c.send(json!({ "type": "stop", "agentId": "a1" })).await;
    c.expect("au repos", is_state("a1", "idle")).await;
    e.set_agents(vec![avec(
        "a1",
        "Assistant",
        json!({ "machine": "seulement:serveur" }),
    )])
    .await;
    c.say("et là").await;
    assert!(reponse(&mut c).await.starts_with("Reçu : et là"));
}

#[tokio::test]
async fn on_the_pc_without_a_container_only_the_server_can_be_asked() {
    let agents = vec![avec(
        "a1",
        "Assistant",
        json!({ "machine": "seulement:pc" }),
    )];
    let e = env(agents).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    let text = system_text(&mut c).await;
    assert!(text.contains("ne travaille que sur « pc »"), "{text}");
    for machine in ["prefere:pc", "seulement:serveur"] {
        let agents = vec![avec("a1", "Assistant", json!({ "machine": machine }))];
        e.set_agents(agents).await;
        c.say(machine).await;
        assert!(reponse(&mut c).await.contains(machine));
    }
}
