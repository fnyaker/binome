//! Conduire un agent (docs/conduire.md) : le corriger en route, lui demander un
//! plan, et repartir d'un ancien message.

use super::fils::fil;
use super::*;

/// Un message qui interrompt ceux qui travaillent.
fn corriger(canal: &str, texte: &str) -> Value {
    json!({ "type": "say", "channel": canal, "text": texte, "now": true })
}

fn planifier(canal: &str, texte: &str) -> Value {
    json!({ "type": "say", "channel": canal, "text": texte, "plan": true })
}

const INTERROMPU: &str = "t'a interrompu";
const EN_PLAN: &str = "Mode plan :";

#[tokio::test]
async fn a_correction_interrupts_the_turn_and_the_agent_resumes_with_it() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("sois lent").await;
    c.expect("il commence", |v| v["type"] == "chunk").await;
    // Ce qui attendait déjà part avec la correction.
    c.say("un détail").await;
    c.send(corriger("fil", "non, autrement")).await;
    c.expect("interrompu", is_message("Assistant", "cancelled"))
        .await;
    c.expect("il reprend", |v| {
        is_message("Assistant", "done")(v)
            && v["message"]["text"] == "Reçu : non, autrement [modèle rapide]"
    })
    .await;
    let prompts = e.prompts_of("Assistant");
    assert_eq!(prompts.len(), 2, "la même session : {prompts:?}");
    assert!(prompts[1][0].contains(INTERROMPU), "{prompts:?}");
    assert_eq!(
        prompts[1][1..],
        ["[fil] Maître : un détail", "[fil] Maître : non, autrement"]
    );
    // Une fois dit, il n'est plus interrompu.
    c.say("merci").await;
    c.expect("il répond", |v| {
        is_message("Assistant", "done")(v) && v["message"]["text"] == "Reçu : merci [modèle rapide]"
    })
    .await;
    assert_eq!(e.prompts_of("Assistant")[2], ["[fil] Maître : merci"]);
}

#[tokio::test]
async fn a_correction_only_touches_those_who_receive_it() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let x = fil(&mut c, "Un", &["a1"]).await;
    c.say("@Critique sois lent").await;
    c.expect("il commence", |v| v["type"] == "chunk").await;
    // Personne ne travaille là : un message comme les autres.
    c.send(corriger(&x, "bonjour")).await;
    c.expect("il répond", is_done_in("Assistant", x)).await;
    assert!(!e.prompts_of("Assistant")[0].join("\n").contains(INTERROMPU));
    let h = e.history().await;
    let critique: Vec<_> = messages(&h)
        .into_iter()
        .filter(|m| m["authorName"] == "Critique")
        .collect();
    assert_eq!(critique[0]["status"], "streaming", "{critique:?}");
}

#[tokio::test]
async fn a_correction_answers_a_pending_question_and_the_asker_gets_the_answer() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    // L'Assistant demande à Critique, que l'humain corrige pendant sa demande.
    e.ok(
        "a1",
        "ecrire",
        json!({ "fil": "fil", "texte": "@Critique permission" }),
    )
    .await;
    c.expect("demande", |v| v["type"] == "permission").await;
    c.send(corriger("fil", "@Critique autrement")).await;
    c.expect("la demande tombe", |v| v["type"] == "permissionDone")
        .await;
    c.expect("il reprend", |v| {
        is_message("Critique", "done")(v)
            && v["message"]["text"].as_str().unwrap().contains("autrement")
    })
    .await;
    // La réponse revient à qui l'avait demandée.
    c.expect("elle lui revient", is_message("Assistant", "done"))
        .await;
}

#[tokio::test]
async fn stopping_after_a_correction_really_stops() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("sois lent").await;
    c.expect("il commence", |v| v["type"] == "chunk").await;
    c.send(corriger("fil", "sois lent encore")).await;
    c.send(json!({ "type": "stop" })).await;
    let h = e.quiet().await;
    let etats: Vec<_> = messages(&h)
        .iter()
        .filter(|m| m["authorName"] == "Assistant")
        .map(|m| m["status"].as_str().unwrap().to_string())
        .collect();
    assert!(etats.iter().all(|s| s == "cancelled"), "{etats:?}");
}

#[tokio::test]
async fn a_plan_uses_the_mode_of_the_harness_and_its_proposal_becomes_the_answer() {
    let e = env(two_agents()).await;
    e.flags("--modes");
    let mut c = e.join("Maître").await;
    c.send(planifier("fil", "quel mode")).await;
    c.expect("en plan", |v| {
        is_message("Assistant", "done")(v) && v["message"]["text"] == "Mode : plan"
    })
    .await;
    assert!(e.prompts_of("Assistant")[0].join("\n").contains(EN_PLAN));
    // Son plan ne se valide pas dans le harness : il devient sa réponse.
    c.send(planifier("fil", "genre:switch_mode")).await;
    c.expect("le plan", |v| {
        is_message("Assistant", "done")(v) && v["message"]["text"] == "1. Lire\n2. Écrire"
    })
    .await;
    // Un message ordinaire le ramène à son mode, et le lui dit une fois.
    c.say("quel mode").await;
    c.expect("ordinaire", |v| {
        is_message("Assistant", "done")(v) && v["message"]["text"] == "Mode : demande"
    })
    .await;
    c.say("bonjour").await;
    c.expect("il répond", |v| {
        is_message("Assistant", "done")(v)
            && v["message"]["text"] == "Reçu : bonjour [modèle rapide]"
    })
    .await;
    let prompts = e.prompts_of("Assistant");
    assert!(prompts[2].join("\n").contains("Le mode plan est fini"));
    assert_eq!(prompts[3], ["[fil] Maître : bonjour"]);
}

#[tokio::test]
async fn while_planning_nothing_that_changes_the_project_passes() {
    let mut agents = two_agents();
    agents[0]["approvals"] = json!({ "permission": "auto" });
    let e = env_mcp(agents).await;
    let mut c = e.join("Maître").await;
    // Le harness demande à écrire : c'est non, sans déranger l'humain.
    c.send(planifier("fil", "genre:edit")).await;
    c.expect("refusé", |v| {
        is_message("Assistant", "done")(v) && v["message"]["text"] == "Refusé"
    })
    .await;
    // Les outils de Binome qui changent le projet non plus.
    c.send(planifier(
        "fil",
        "outil:json ajouter_note {\"texte\":\"Idée\"}",
    ))
    .await;
    let fini = c.expect("fini", is_message("Assistant", "done")).await;
    let dit = fini["message"]["text"].as_str().unwrap();
    assert!(dit.contains("mode plan"), "{dit}");
    // Une commande peut lire comme écrire : l'humain répond, même si ses
    // accords sont automatiques.
    c.send(planifier("fil", "genre:execute")).await;
    let p = c.expect("demande", |v| v["type"] == "permission").await;
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
        .await;
    c.expect("autorisé", |v| {
        is_message("Assistant", "done")(v) && v["message"]["text"] == "Autorisé"
    })
    .await;
}

#[tokio::test]
async fn a_plan_that_names_an_agent_does_not_wake_it() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    // Critique reçoit aussi le message de l'humain ; le relais, non.
    c.send(planifier("fil", "@Assistant relaie à @Critique"))
        .await;
    c.expect("le plan", is_message("Assistant", "done")).await;
    let h = e.quiet().await;
    assert_eq!(texts(&h, "Critique").len(), 1, "{h}");
}

#[tokio::test]
async fn an_agent_keeps_the_options_chosen_for_it() {
    let mut agents = two_agents();
    agents[0]["options"] = json!({ "mode": "libre" });
    let e = env(agents.clone()).await;
    e.flags("--modes");
    let mut c = e.join("Maître").await;
    c.say("quel mode").await;
    let est = |mode: &'static str| {
        move |v: &Value| is_message("Assistant", "done")(v) && v["message"]["text"] == mode
    };
    c.expect("le sien", est("Mode : libre")).await;
    // Changée, l'option vaut dès le message suivant.
    agents[0]["options"] = json!({});
    e.set_agents(agents).await;
    c.say("quel mode").await;
    c.expect("celui du harness", est("Mode : demande")).await;
}

/// Repart d'un message ; le fil ouvert.
async fn repartir(c: &mut Client, message: &Value) -> Value {
    c.send(json!({ "type": "fork", "message": message })).await;
    c.expect("nouveau fil", |v| v["type"] == "channel").await["channel"].clone()
}

#[tokio::test]
async fn a_new_thread_starts_from_an_old_message_with_what_was_said_before() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    for dit in [
        "le bras est rouge",
        "la pince est bleue",
        "le socle est vert",
    ] {
        c.say(dit).await;
        c.expect("réponse", |v| {
            is_message("Assistant", "done")(v)
                && v["message"]["text"].as_str().unwrap().contains(dit)
        })
        .await;
    }
    let avant = messages(&e.history().await);
    let reponse = avant
        .iter()
        .find(|m| m["authorName"] == "Assistant" && m["text"].as_str().unwrap().contains("pince"))
        .unwrap();
    // D'une réponse : elle y est.
    let x = repartir(&mut c, &reponse["id"]).await;
    assert_eq!(x["members"], json!(["a1"]));
    assert_eq!(x["parent"], Value::Null);
    let id = x["id"].as_str().unwrap().to_string();
    let copie = |h: &Value, id: &str| -> Vec<String> {
        in_channel(h, id).into_iter().map(|(_, dit)| dit).collect()
    };
    let h = e
        .wait_history("la copie", |h| in_channel(h, &id).len() == 5)
        .await;
    assert_eq!(
        copie(&h, &id)[..4],
        [
            "le bras est rouge",
            "Reçu : le bras est rouge [modèle rapide]",
            "la pince est bleue",
            "Reçu : la pince est bleue [modèle rapide]"
        ]
    );
    // Personne ne s'est réveillé ; l'agent y repart avec ce contexte-là.
    c.say_in(&id, "et ensuite ?").await;
    c.expect("il répond", |v| {
        is_done_in("Assistant", id.clone())(v)
            && v["message"]["text"].as_str().unwrap().contains("ensuite")
    })
    .await;
    let prompts = e.prompts_of("Assistant");
    let vu = prompts
        .iter()
        .map(|p| p.join("\n"))
        .find(|p| p.contains("et ensuite"))
        .unwrap();
    assert!(vu.contains("la pince est bleue"), "{vu}");
    assert!(!vu.contains("le socle est vert"), "{vu}");

    // D'un message de l'humain : il le réécrit, il n'y est donc pas.
    let mien = avant
        .iter()
        .find(|m| m["text"] == "la pince est bleue")
        .unwrap();
    let y = repartir(&mut c, &mien["id"]).await;
    let y = y["id"].as_str().unwrap().to_string();
    let h = e
        .wait_history("la copie", |h| in_channel(h, &y).len() == 3)
        .await;
    assert_eq!(copie(&h, &y)[1], "Reçu : le bras est rouge [modèle rapide]");
    // L'original n'a pas bougé.
    assert_eq!(in_channel(&h, "fil").len(), 6);

    // De nouveau, depuis le fil repris : l'avis de la première fois reste là-bas.
    let note = json!({ "fil": id, "texte": "écrit d'ailleurs" });
    e.ok("a1", "ecrire", note).await;
    let suite = messages(&e.quiet().await)
        .into_iter()
        .find(|m| m["channel"] == id && m["text"] == "écrit d'ailleurs")
        .unwrap();
    assert_eq!(suite["thread"], "fil");
    let z = repartir(&mut c, &suite["id"]).await;
    let z = z["id"].as_str().unwrap().to_string();
    let h = e.quiet().await;
    // Ce qu'un agent y avait écrit d'un autre fil n'en vient plus.
    let venus = messages(&h);
    let mut venus = venus.iter().filter(|m| m["channel"] == z.as_str());
    assert!(venus.all(|m| m["thread"].is_null()));
    let avis = |m: &String| m.starts_with("Repris de");
    assert_eq!(copie(&h, &z).len(), 8);
    assert_eq!(copie(&h, &z).iter().filter(|m| avis(m)).count(), 1);
}

#[tokio::test]
async fn a_thread_restarted_from_another_keeps_its_agents_and_settings() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.send(json!({
        "type": "openChannel", "name": "Un", "members": ["a1", "a2"], "settings": { "effort": "haut" }
    }))
    .await;
    let x = c.expect("fil", |v| v["type"] == "channel").await["channel"].clone();
    let id = x["id"].as_str().unwrap().to_string();
    c.say_in(&id, "bonjour").await;
    c.expect("réponse", is_done_in("Critique", id.clone()))
        .await;
    let h = e.history().await;
    let m = messages(&h)
        .into_iter()
        .find(|m| m["channel"] == id && m["authorKind"] == "human")
        .unwrap();
    let y = repartir(&mut c, &m["id"]).await;
    assert_eq!(y["members"], json!(["a1", "a2"]));
    assert_eq!(y["settings"], json!({ "effort": "haut" }));
    // Rien n'avait été dit avant : le fil est vide.
    let h = e.quiet().await;
    assert!(in_channel(&h, y["id"].as_str().unwrap()).is_empty());
    // Un message inconnu n'ouvre rien.
    c.send(json!({ "type": "fork", "message": "rien" })).await;
    let fils = e.quiet().await["channels"].as_array().unwrap().len();
    assert_eq!(fils, 2);
}
