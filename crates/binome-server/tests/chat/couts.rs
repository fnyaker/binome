//! Ce que les agents dépensent (`docs/couts.md`), de bout en bout : compté,
//! montré, plafonné, et le mode économie d'un abonnement.

use super::*;

fn avec(reglages: Value) -> Vec<Value> {
    let mut agents = two_agents();
    agents[0]
        .as_object_mut()
        .unwrap()
        .extend(reglages.as_object().unwrap().clone());
    agents
}

fn regler(e: &Env, f: impl FnOnce(&mut binome_store::Settings)) {
    let mut s = e.state.store().settings().unwrap();
    f(&mut s);
    e.state.store().save_settings(&s).unwrap();
}

impl Env {
    async fn couts(&self, periode: &str) -> Value {
        http()
            .get(format!(
                "http://{}/api/projects/{}/couts?periode={periode}",
                self.host, self.project
            ))
            .header("x-binome-token", TOKEN)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }

    async fn reprendre(&self, agent: &str) {
        let r = http()
            .post(format!(
                "http://{}/api/projects/{}/agents/{agent}/pause",
                self.host, self.project
            ))
            .header("x-binome-token", TOKEN)
            .json(&json!({ "pause": false }))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 204);
    }
}

/// Le prochain message de Binome, espaces insécables ramenées à des espaces.
async fn dit(c: &mut Client) -> String {
    system_text(c).await.replace('\u{a0}', " ")
}

/// Attend que Critique ait répondu `n` fois en tout.
async fn critique_a_repondu(e: &Env, n: usize) {
    e.wait_history("réponses de Critique", |h| texts(h, "Critique").len() == n)
        .await;
    e.quiet().await;
}

async fn reponse(c: &mut Client, de: &'static str) -> String {
    let m = c.expect("réponse", is_message(de, "done")).await;
    m["message"]["text"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn each_turn_is_counted_as_the_harness_says_or_estimated() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("usage:10/100/0.25/2000").await;
    reponse(&mut c, "Assistant").await;
    c.expect("signal", |v| v["type"] == "costs").await;
    c.say("usage:10/100/0.5/500").await;
    reponse(&mut c, "Assistant").await;
    c.say("@Critique bonjour").await;
    reponse(&mut c, "Critique").await;
    e.quiet().await;
    let v = e.couts("day").await;
    let l = v["lignes"].as_array().unwrap();
    assert_eq!(l.len(), 2, "{v}");
    assert_eq!(l[0]["agentNom"], "Assistant");
    assert_eq!(l[0]["harness"], "opencode");
    assert_eq!(l[0]["modele"], "rapide");
    assert_eq!(
        (&l[0]["cout"], &l[0]["tours"]),
        (&json!(750_000), &json!(2))
    );
    assert_eq!(
        (&l[0]["entree"], &l[0]["estimes"]),
        (&json!(2500), &json!(0))
    );
    assert_eq!(l[1]["agentNom"], "Critique");
    assert_eq!(
        (&l[1]["sansCout"], &l[1]["estimes"]),
        (&json!(1), &json!(1))
    );
    assert!(l[1]["entree"].as_u64().unwrap() > 10);
    // Une période inconnue se refuse, un projet inconnu aussi.
    let r = http()
        .get(format!(
            "http://{}/api/projects/{}/couts?periode=siecle",
            e.host, e.project
        ))
        .header("x-binome-token", TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 400);
}

#[tokio::test]
async fn an_agent_at_its_budget_waits_until_the_human_starts_it_again() {
    let e = env(avec(json!({ "budget": { "cents": 50, "period": "day" } }))).await;
    let mut c = e.join("Maître").await;
    c.say("usage:10/100/0.25/10").await;
    reponse(&mut c, "Assistant").await;
    c.say("usage:10/100/0.3/10").await;
    reponse(&mut c, "Assistant").await;
    let p = c.expect("pause", |v| v["type"] == "agentPause").await;
    assert_eq!(p["pause"], "budget");
    assert_eq!(
        dit(&mut c).await,
        "« Assistant » a atteint son budget : 0,55 $ sur 0,50 $ en 24 heures. Il attend. « Reprendre » remet le compteur à zéro ; le budget se change dans les réglages du projet, « Comportement »."
    );
    c.say("encore").await;
    assert_eq!(
        dit(&mut c).await,
        "« Assistant » est en pause : ton message l'attend."
    );
    let v = e.couts("total").await;
    assert_eq!(v["budgets"][0]["portee"], "a1");
    assert_eq!(v["budgets"][0]["somme"]["cout"], 550_000);
    e.reprendre("a1").await;
    assert!(reponse(&mut c, "Assistant").await.contains("encore"));
    let v = e.couts("total").await;
    assert_eq!(v["budgets"][0]["somme"]["cout"], 0);
    assert_eq!(v["lignes"][0]["cout"], 550_000, "rien n'est oublié");
    assert_eq!(e.quiet().await["agents"][0]["pause"], Value::Null);
}

#[tokio::test]
async fn the_project_and_the_application_have_their_own_budget() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    e.state
        .store()
        .update_project(&e.project, |p| {
            p.overrides.budget = serde_json::from_value(json!({ "tokens": 1000 })).unwrap();
        })
        .unwrap();
    c.say("usage:10/100/0/1000").await;
    reponse(&mut c, "Assistant").await;
    let texte = dit(&mut c).await;
    assert!(
        texte.starts_with("Le projet a atteint son budget : 1 000 jetons sur 1 000 en 30 jours. « Assistant » attend."),
        "{texte}"
    );
    // L'autre agent s'arrête aussi, avant son premier tour.
    c.say("@Critique bonjour").await;
    let p = c
        .expect("pause", |v| {
            v["type"] == "agentPause" && v["agentId"] == "a2"
        })
        .await;
    assert_eq!(p["pause"], "budget");
    assert!(texts(&e.history().await, "Critique").is_empty());
    // Un budget plus grand les remet au travail.
    let mut projet = json!({ "agents": two_agents(), "budget": { "tokens": 5000 } });
    projet["archived"] = json!(false);
    let r = http()
        .put(format!(
            "http://{}/api/projects/{}/settings",
            e.host, e.project
        ))
        .header("x-binome-token", TOKEN)
        .json(&projet)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert!(reponse(&mut c, "Critique").await.contains("bonjour"));

    regler(&e, |s| {
        s.budget = serde_json::from_value(json!({ "tokens": 1001, "period": "total" })).unwrap();
    });
    c.say("bonjour").await;
    let texte = dit(&mut c).await;
    assert!(
        texte.starts_with("Binome a atteint son budget : ")
            && texte.contains("sur 1 001 depuis le début."),
        "{texte}"
    );
}

#[tokio::test]
async fn the_first_notable_cost_is_told_once() {
    let e = env(two_agents()).await;
    // Zéro : jamais.
    regler(&e, |s| s.cost_alert = 0);
    let mut c = e.join("Maître").await;
    c.say("usage:10/100/0.19/10").await;
    reponse(&mut c, "Assistant").await;
    assert!(texts(&e.quiet().await, "Binome").is_empty());
    regler(&e, |s| s.cost_alert = 20);
    c.say("usage:10/100/0.01/10").await;
    reponse(&mut c, "Assistant").await;
    let texte = dit(&mut c).await;
    assert!(
        texte.starts_with("Tes agents ont dépensé 0,20 $ en tout."),
        "{texte}"
    );
    c.say("usage:10/100/0.5/10").await;
    reponse(&mut c, "Assistant").await;
    assert_eq!(texts(&e.quiet().await, "Binome").len(), 1);
}

#[tokio::test]
async fn near_its_limit_a_subscription_is_kept_for_the_human() {
    let e = env(two_agents()).await;
    regler(&e, |s| {
        s.economy_at = 80;
        s.relay_limit = 1;
    });
    let mut c = e.join("Maître").await;
    c.say("limite-abonnement:79/600").await;
    reponse(&mut c, "Assistant").await;
    c.say("limite-abonnement:80/600").await;
    reponse(&mut c, "Assistant").await;
    let v = e.couts("day").await;
    let l = &v["limites"][0];
    assert_eq!(
        (&l["harness"], &l["limites"][0]["utilise"]),
        (&json!("opencode"), &json!(80.0))
    );

    // L'humain passe, ce qu'un agent demande attend.
    c.say("@Critique bonjour").await;
    assert!(reponse(&mut c, "Critique").await.contains("bonjour"));
    c.say("@Assistant relaie à @Critique").await;
    reponse(&mut c, "Assistant").await;
    let p = c
        .expect("pause", |v| {
            v["type"] == "agentPause" && v["agentId"] == "a2"
        })
        .await;
    assert_eq!(p["pause"], "economy");
    let texte = dit(&mut c).await;
    assert!(
        texte.starts_with("Mode économie : l'abonnement qu'utilise « Critique » est à 80 %.")
            && texte.contains("dans 10 min"),
        "{texte}"
    );
    // Il a répondu à l'humain, qui le citait aussi, pas à Assistant.
    critique_a_repondu(&e, 2).await;
    // Malgré tout, si l'humain le veut.
    e.reprendre("a2").await;
    critique_a_repondu(&e, 3).await;
    assert_eq!(e.quiet().await["agents"][1]["pause"], Value::Null);
}

#[tokio::test]
async fn at_the_renewal_binome_asks_or_goes_on_as_told() {
    for seul in [false, true] {
        let e = env(two_agents()).await;
        regler(&e, |s| {
            s.economy_at = 50;
            s.economy_resume = seul;
            s.relay_limit = 1;
        });
        let mut c = e.join("Maître").await;
        c.say("limite-abonnement:90/2").await;
        reponse(&mut c, "Assistant").await;
        c.say("@Assistant relaie à @Critique").await;
        reponse(&mut c, "Assistant").await;
        dit(&mut c).await;
        let texte = dit(&mut c).await;
        if seul {
            assert_eq!(
                texte,
                "L'abonnement (opencode) est renouvelé : « Critique » reprend."
            );
        } else {
            assert_eq!(
                texte,
                "L'abonnement (opencode) est renouvelé. « Critique » a du travail en attente : « Reprendre » le relance."
            );
            critique_a_repondu(&e, 1).await;
            e.reprendre("a2").await;
        }
        critique_a_repondu(&e, 2).await;
    }
}

#[tokio::test]
async fn the_human_kills_a_subagent_and_only_that() {
    let mut agents = two_agents();
    agents[1]["spawnedBy"] = json!("a1");
    let e = env(agents).await;
    let mut c = e.join("Maître").await;
    let tuer = |agent: &'static str| {
        http()
            .delete(format!(
                "http://{}/api/projects/{}/agents/{agent}?par=Ma%C3%AEtre",
                e.host, e.project
            ))
            .header("x-binome-token", TOKEN)
            .send()
    };
    assert_eq!(tuer("a1").await.unwrap().status(), 400);
    assert_eq!(tuer("absent").await.unwrap().status(), 400);
    assert_eq!(tuer("a2").await.unwrap().status(), 204);
    assert_eq!(
        dit(&mut c).await,
        "Maître a tué le sous-agent « Critique »."
    );
    assert_eq!(e.state.store().project(&e.project).unwrap().agents.len(), 1);
}
