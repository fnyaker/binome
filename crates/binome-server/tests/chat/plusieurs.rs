//! Plusieurs personnes sur le même projet (docs/acces-distant.md, « À
//! plusieurs ») : chacune garde son nom partout.

use super::*;

impl Env {
    fn dans(&self, methode: reqwest::Method, reste: &str) -> reqwest::RequestBuilder {
        let url = format!("http://{}/api/projects/{}{reste}", self.host, self.project);
        http().request(methode, url).header("x-binome-token", TOKEN)
    }

    async fn lire(&self, reste: &str) -> Value {
        let r = self.dans(reqwest::Method::GET, reste);
        r.send().await.unwrap().json().await.unwrap()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn each_person_signs_messages_answers_and_gestures() {
    let e = env(two_agents()).await;
    let mut lea = e.join("Léa").await;
    let mut tom = e.join("Tom").await;
    lea.say("bonjour").await;
    lea.expect("réponse", is_message("Assistant", "done")).await;
    tom.say("une permission svp").await;
    let p = lea.expect("demande", |v| v["type"] == "permission").await;
    // L'agent sait qui lui parle.
    let h = e.history().await;
    assert_eq!(texts(&h, "Léa"), ["bonjour"]);
    assert_eq!(texts(&h, "Tom"), ["une permission svp"]);

    // Léa change de nom sans se reconnecter ; Tom le voit, et l'audit aussi.
    lea.send(json!({ "type": "hello", "actor": { "id": "autre", "name": " Léa\nB. ", "kind": "human" } }))
        .await;
    let vue = tom
        .expect("nouveau nom", |v| {
            v["type"] == "presence" && v["peer"]["actor"]["name"] == "Léa B."
        })
        .await;
    assert_ne!(vue["peer"]["actor"]["id"], "autre");
    lea.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
        .await;
    tom.expect("réponse donnée", |v| v["type"] == "permissionDone")
        .await;
    let audit = e.lire("/audit?kind=approval").await;
    assert_eq!(audit[0]["outcome"], "accordée par Léa B.", "{audit}");

    // Un geste sans WebSocket porte aussi le nom de son auteur.
    let r = e
        .dans(reqwest::Method::POST, "/modeles/livre/equipe/poser")
        .header(
            "x-binome-acteur",
            r#"{"id":"h-7","name":"Zo\u00e9","kind":"human"}"#,
        )
        .json(&json!({ "canevas": "root", "x": 0, "y": 0 }))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "{}", r.text().await.unwrap());
    let journal = e.lire("/journal").await;
    let signe = |l: &Value| l["actorName"] == "Zoé" && l["actorId"] == "h-7";
    assert!(journal.as_array().unwrap().iter().any(signe), "{journal}");
}
