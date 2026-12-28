//! Le résumé d'un projet et le centre de notifications
//! (docs/notifications.md), de bout en bout.

use super::*;
use reqwest::Method;

fn textes(l: &Value) -> Vec<&str> {
    let l = l.as_array().unwrap().iter();
    l.map(|l| l["texte"].as_str().unwrap()).collect()
}

impl Env {
    async fn resume(&self, questions: &str) -> Value {
        let route = format!("/api/projects/{}/resume{questions}", self.project);
        let (statut, r) = self.appel_api(Method::GET, &route, Value::Null).await;
        assert_eq!(statut, 200, "{r}");
        r
    }

    async fn notifications(&self) -> Value {
        let (statut, r) = self
            .appel_api(Method::GET, "/api/notifications", Value::Null)
            .await;
        assert_eq!(statut, 200, "{r}");
        r
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_summary_tells_what_happened_what_waits_and_what_failed() {
    let e = env(two_agents()).await;
    e.memory_vault();
    let avant = "2020-01-01T00:00:00%2B02:00";
    let r = e.resume("").await;
    for quoi in ["attentes", "echecs", "changements"] {
        assert_eq!(r[quoi], json!([]), "{r}");
    }
    assert!(r.get("depuis").is_none());

    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    c.say("permission").await;
    let p = c.expect("demande", |v| v["type"] == "permission").await;
    let r = e.resume(&format!("?depuis={avant}")).await;
    assert_eq!(r["depuis"], "2019-12-31T22:00:00Z");
    assert_eq!(
        textes(&r["attentes"]),
        ["Assistant attend ton autorisation."]
    );
    assert_eq!(r["attentes"][0]["ou"]["t"], "message");
    assert_eq!(textes(&r["changements"]), ["Assistant a répondu."]);
    assert_eq!(r["stats"]["reponses"], 1);
    assert_eq!(r["stats"]["messages"], 2);
    assert_eq!(r["stats"]["agents"][0]["agentNom"], "Assistant");
    // Le titre de la demande cite une commande : il reste dans le fil.
    let titre = p["title"].as_str().unwrap();
    assert!(!r.to_string().contains(titre), "{r}");

    let n = e.notifications().await;
    assert_eq!(n[0]["id"], e.project.as_str());
    assert_eq!(
        textes(&n[0]["attentes"]),
        ["Assistant attend ton autorisation."]
    );
    assert_eq!(n[0]["attentes"][0]["cle"], r["attentes"][0]["cle"]);

    // Rien de neuf depuis demain ; l'attente, elle, dure.
    let r = e.resume("?depuis=2999-01-01T00:00:00Z").await;
    assert_eq!(r["changements"], json!([]));
    assert_eq!(r["attentes"].as_array().unwrap().len(), 1);
    assert_eq!(r["stats"]["agents"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_crash_is_told_and_an_unreadable_date_refused() {
    let e = env(vec![agent("a1", "Ada")]).await;
    e.memory_vault();
    e.flags("--crash");
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    // Relancé une fois, il plante encore.
    e.quiet_errors().await;
    let r = e.resume("").await;
    assert_eq!(
        textes(&r["echecs"]),
        ["Ada s'est arrêté 2 fois sur une erreur."]
    );
    assert_eq!(
        textes(&e.notifications().await[0]["echecs"]),
        textes(&r["echecs"])
    );
    let route = format!("/api/projects/{}/resume?depuis=hier", e.project);
    let (statut, texte) = e.appel_api(Method::GET, &route, Value::Null).await;
    assert_eq!((statut, texte), (400, json!("Cette date ne se lit pas.")));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paused_agent_waits_for_the_human() {
    let mut agents = two_agents();
    agents[0]["budget"] = json!({ "cents": 50, "period": "day" });
    let e = env(agents).await;
    let mut c = e.join("Maître").await;
    c.say("usage:10/100/0.6/10").await;
    c.expect("pause", |v| v["type"] == "agentPause").await;
    let r = e.resume("").await;
    assert_eq!(
        textes(&r["attentes"]),
        ["Assistant est en pause : son budget est atteint."]
    );
}
