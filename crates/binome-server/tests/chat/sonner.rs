//! Prévenir un téléphone, Binome fermé (docs/sonner.md), de bout en bout : le
//! service des navigateurs est un faux, dans ce test.

use super::*;
use std::sync::{Arc, Mutex};

/// Un point de P-256 et un secret, tels qu'un navigateur les donne.
const P256DH: &str =
    "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
const AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";

/// Un envoi reçu : chemin, urgence, corps chiffré.
type Recu = (String, String, Vec<u8>);

#[derive(Clone, Default)]
struct Recus(Arc<Mutex<Vec<Recu>>>);

impl Recus {
    /// Le chemin et l'urgence de chaque envoi reçu.
    fn vus(&self) -> Vec<(String, String)> {
        let l = self.0.lock().unwrap();
        l.iter().map(|(c, u, _)| (c.clone(), u.clone())).collect()
    }

    /// Bien moins que les 20 secondes entre deux relectures d'office : c'est ce
    /// qui change qui fait relire.
    async fn attendre(&self, n: usize) -> Vec<(String, String)> {
        for _ in 0..240 {
            if self.vus().len() >= n {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let vus = self.vus();
        assert_eq!(vus.len(), n, "{vus:?}");
        vus
    }
}

/// Le faux service ; une adresse qui finit par « parti » n'existe plus.
async fn service(e: &Env) -> (String, Recus) {
    let recus = Recus::default();
    let garde = recus.clone();
    let recevoir = move |r: axum::extract::Request| async move {
        let chemin = r.uri().path().to_string();
        let urgence = r.headers()["urgency"].to_str().unwrap().to_string();
        let corps = axum::body::to_bytes(r.into_body(), 5000).await.unwrap();
        let mut l = garde.0.lock().unwrap();
        l.push((chemin.clone(), urgence, corps.to_vec()));
        match chemin.ends_with("parti") {
            true => axum::http::StatusCode::GONE,
            false => axum::http::StatusCode::CREATED,
        }
    };
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let debut = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, axum::Router::new().fallback(recevoir)).await });
    e.state.set_sonnerie_essai(format!("{debut}/"));
    (debut, recus)
}

fn abonnement(adresse: &str) -> Value {
    json!({ "adresse": adresse, "p256dh": P256DH, "auth": AUTH })
}

impl Env {
    async fn sonnerie(&self, methode: &str, reste: &str, corps: Value) -> (u16, Value) {
        let route = format!("/api/sonnerie{reste}");
        self.appel_api(methode.parse().unwrap(), &route, corps)
            .await
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_then_the_end_of_the_work_ring_unless_the_screen_shows_binome() {
    let e = env(two_agents()).await;
    e.memory_vault();
    let (debut, recus) = service(&e).await;
    let ici = format!("{debut}/pc");
    let mut c = e.join("Maître").await;
    // Personne n'est abonné : rien ne part.
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let (code, r) = e.sonnerie("GET", "", Value::Null).await;
    assert_eq!((code, &r["abonnements"]), (200, &json!([])));
    assert_eq!(r["cle"].as_str().unwrap().len(), 87);
    assert_eq!(e.sonnerie("PUT", "", abonnement(&ici)).await.0, 204);
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(recus.vus(), [], "ce qui est déjà fini ne sonne pas");

    c.say("permission").await;
    let p = c.expect("demande", |v| v["type"] == "permission").await;
    assert_eq!(recus.attendre(1).await, [("/pc".into(), "high".into())]);
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
        .await;
    let vus = recus.attendre(2).await;
    assert_eq!(vus[1], ("/pc".into(), "normal".into()));
    // Ni le nom de l'agent, ni celui du projet ne se lisent en route.
    for (_, _, corps) in recus.0.lock().unwrap().iter() {
        let lu = String::from_utf8_lossy(corps);
        assert!(!lu.contains("Assistant") && !lu.contains("Projet test"));
    }

    // L'écran montre Binome : il ne sonne pas.
    let regard = |vu: bool| format!("/api/notifications?regarde={vu}");
    e.appel_api(reqwest::Method::GET, &regard(true), Value::Null)
        .await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(recus.vus().len(), 2);
    e.appel_api(reqwest::Method::GET, &regard(false), Value::Null)
        .await;
    c.say("bonjour").await;
    recus.attendre(3).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_subscription_is_checked_tried_and_taken_back() {
    let e = env(two_agents()).await;
    let (debut, recus) = service(&e).await;
    let (code, r) = e
        .sonnerie("PUT", "", abonnement("https://exemple.fr/x"))
        .await;
    assert_eq!(code, 400, "{r}");
    let mut sans_cle = abonnement(&format!("{debut}/pc"));
    sans_cle["auth"] = json!("court");
    assert_eq!(e.sonnerie("PUT", "", sans_cle).await.0, 400);

    // La machine de Binome peut avoir deux navigateurs.
    let (a, b) = (format!("{debut}/a"), format!("{debut}/b-parti"));
    for adresse in [&a, &a, &b] {
        assert_eq!(e.sonnerie("PUT", "", abonnement(adresse)).await.0, 204);
    }
    let adresses = |r: Value| {
        let l = r["abonnements"].as_array().unwrap().clone();
        l.iter()
            .map(|a| a["adresse"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    let l = adresses(e.sonnerie("GET", "", Value::Null).await.1);
    assert_eq!(l, [a.clone(), b.clone()]);
    assert_eq!(
        e.sonnerie("POST", "/essai", json!({ "adresse": a }))
            .await
            .0,
        204
    );
    assert_eq!(recus.vus(), [("/a".into(), "high".into())]);
    // Le service ne le connaît plus : on le dit, et on l'oublie.
    let (code, dit) = e.sonnerie("POST", "/essai", json!({ "adresse": b })).await;
    assert_eq!(code, 409, "{dit}");
    assert_eq!(
        adresses(e.sonnerie("GET", "", Value::Null).await.1),
        [a.as_str()]
    );
    for _ in 0..2 {
        assert_eq!(
            e.sonnerie("DELETE", "", json!({ "adresse": a })).await.0,
            204
        );
    }
    assert_eq!(
        adresses(e.sonnerie("GET", "", Value::Null).await.1),
        [""; 0]
    );
    assert_eq!(
        e.sonnerie("POST", "/essai", json!({ "adresse": a }))
            .await
            .0,
        409
    );
}
