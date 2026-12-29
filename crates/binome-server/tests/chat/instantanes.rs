//! Instantanés d'un agent (`docs/contexte.md`), de bout en bout.

use super::*;

impl Env {
    async fn poste(&self, reste: &str, corps: Value) -> (u16, Value) {
        let r = http()
            .post(format!(
                "http://{}/api/projects/{}/{reste}",
                self.host, self.project
            ))
            .header("x-binome-token", TOKEN)
            .json(&corps)
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }

    fn passations(&self) -> Vec<binome_store::passations::Handoff> {
        let journal = self.state.store().journal(&self.project).unwrap();
        journal.handoffs(None, 10).unwrap()
    }
}

#[tokio::test]
async fn a_snapshot_is_kept_and_the_agent_or_a_new_one_starts_from_it() {
    let mut agents = two_agents();
    agents[0]["maxInstances"] = json!(2);
    agents[0]["efforts"] = json!({ "min": "bas", "max": "haut", "strict": true });
    let e = env(agents).await;
    let mut c = e.join("Maître").await;
    // Sans session, il n'y a rien à garder.
    assert_eq!(e.poste("agents/a1/instantane", json!({})).await.0, 202);
    let dit = system_text(&mut c).await;
    assert!(
        dit.ends_with("n'a pas de session ouverte : rien à garder."),
        "{dit}"
    );
    assert!(e.passations().is_empty());

    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(e.poste("agents/a1/instantane", json!({})).await.0, 202);
    let dit = system_text(&mut c).await;
    assert!(
        dit.starts_with("Instantané de « Assistant » gardé."),
        "{dit}"
    );
    let garde = e.passations().remove(0);
    assert_eq!(
        garde.reason,
        binome_store::passations::HandoffReason::Snapshot
    );
    let demande = e.prompts_of("Assistant")[1].join("\n");
    assert!(
        demande.starts_with("L'humain garde un instantané"),
        "{demande}"
    );

    // La session continue : pas de nouvelle consigne.
    c.say("encore").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(e.alive_pids().len(), 1);

    let chemin = format!("handoffs/{}/repartir", garde.id);
    let (statut, r) = e.poste(&chemin, json!({ "nouveau": true })).await;
    assert_eq!((statut, &r["agent"]), (200, &json!("Assistant 2")));
    // Il lui ressemble, réglages compris.
    let projet = e.state.store().project(&e.project).unwrap();
    let [ancien, neuf] = ["Assistant", "Assistant 2"]
        .map(|nom| projet.agents.iter().find(|a| a.name == nom).unwrap());
    assert_eq!(neuf.max_instances, Some(2));
    assert_eq!(neuf.efforts, ancien.efforts);
    let dit = system_text(&mut c).await;
    assert!(
        dit.contains("« Assistant 2 » repart d'un instantané de « Assistant »"),
        "{dit}"
    );
    c.say("@Assistant 2 continue").await;
    c.expect("réponse", is_message("Assistant 2", "done")).await;
    let (statut, r) = e.poste(&chemin, json!({})).await;
    assert_eq!((statut, &r["agent"]), (200, &json!("Assistant")));
    c.say("reprends").await;
    e.quiet().await;
    for nom in ["Assistant", "Assistant 2"] {
        let recus = e.prompts_of(nom);
        let avec = recus
            .iter()
            .filter(|p| p.join("\n").contains(garde.text.trim()))
            .count();
        assert_eq!(avec, 1, "{nom} : {recus:#?}");
    }
    assert_eq!(e.poste("handoffs/absent/repartir", json!({})).await.0, 400);
}

#[tokio::test]
async fn a_working_agent_finishes_before_starting_again() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    e.poste("agents/a1/instantane", json!({})).await;
    system_text(&mut c).await;
    let garde = e.passations().remove(0);
    c.say("permission").await;
    c.expect("demande", |v| v["type"] == "permission").await;
    let chemin = format!("handoffs/{}/repartir", garde.id);
    assert_eq!(e.poste(&chemin, json!({})).await.0, 400);
    // Un nouvel agent, lui, n'attend personne ; il est à l'humain, même tiré
    // d'un agent de passage.
    let regle = e.state.store().update_project(&e.project, |p| {
        let a = &mut p.agents[0];
        (a.spawned_by, a.based_on) = (Some("a2".into()), Some("a2".into()));
    });
    regle.unwrap();
    assert_eq!(e.poste(&chemin, json!({ "nouveau": true })).await.0, 200);
    let p = e.state.store().project(&e.project).unwrap();
    let neuf = p.agents.last().unwrap();
    assert_eq!(neuf.name, "Assistant 2");
    assert_eq!((&neuf.spawned_by, &neuf.based_on), (&None, &None));
}

#[tokio::test]
async fn a_snapshot_stays_in_the_thread_where_the_agent_works() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.send(json!({ "type": "openChannel", "name": "Atelier", "members": ["a1"] }))
        .await;
    let fil = c.expect("fil", |v| v["type"] == "channel").await["channel"]["id"].clone();
    let fil = fil.as_str().unwrap();
    c.send(json!({ "type": "say", "channel": fil, "text": "bonjour" }))
        .await;
    c.expect("réponse", is_message("Assistant", "done")).await;

    // Le fil principal n'a pas de session ; celui-ci, si.
    let chemin = format!("agents/a1/instantane?fil={fil}");
    assert_eq!(e.poste(&chemin, json!({})).await.0, 202);
    let dit = system_text(&mut c).await;
    assert!(
        dit.starts_with("Instantané de « Assistant » gardé."),
        "{dit}"
    );
    let garde = e.passations().remove(0);

    let repartir = format!("handoffs/{}/repartir", garde.id);
    assert_eq!(e.poste(&repartir, json!({ "fil": fil })).await.0, 200);
    let avis = c
        .expect("avis", |v| {
            v["message"]["text"]
                .as_str()
                .is_some_and(|t| t.contains("repart d'un instantané"))
        })
        .await;
    assert_eq!(avis["message"]["channel"], fil);
    c.send(json!({ "type": "say", "channel": fil, "text": "reprends" }))
        .await;
    c.expect("réponse", is_done_in("Assistant", fil.into()))
        .await;
    let recus = e.prompts_of("Assistant");
    assert!(
        recus.last().unwrap().join("\n").contains(garde.text.trim()),
        "{recus:#?}"
    );

    // Il n'y travaille pas : refusé.
    for chemin in [
        format!("agents/a2/instantane?fil={fil}"),
        "agents/a1/instantane?fil=absent".into(),
    ] {
        assert_eq!(e.poste(&chemin, json!({})).await.0, 400, "{chemin}");
    }
    assert_eq!(e.poste(&repartir, json!({ "fil": "absent" })).await.0, 400);
}
