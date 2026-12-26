//! Les fichiers réservés (`docs/reserves.md`), de bout en bout : un agent
//! réserve, l'autre le sait, écrit quand même, et tous sont prévenus.

use super::*;

impl Env {
    /// « agent : chemin (raison) », pour chaque réservation.
    async fn reservations(&self) -> Vec<String> {
        let mot = |v: &Value| v.as_str().unwrap().to_string();
        self.code_get("reserves")
            .await
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                format!(
                    "{} : {} ({})",
                    mot(&r["nom"]),
                    mot(&r["chemin"]),
                    mot(&r["pourquoi"])
                )
            })
            .collect()
    }
}

#[tokio::test]
async fn a_reserved_file_is_known_and_a_write_in_it_is_told() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let r = e
        .ok(
            "a1",
            "reserver_fichier",
            json!({ "chemins": ["src/", "a.txt"], "pourquoi": " refonte " }),
        )
        .await;
    assert_eq!(r, "Réservé : src, a.txt.");
    let m = c.expect("les réservations", |v| v["type"] == "code").await;
    assert_eq!((&m["reserves"], &m["fichiers"]), (&json!(true), &json!([])));
    assert_eq!(
        e.reservations().await,
        ["Assistant : src (refonte)", "Assistant : a.txt (refonte)"]
    );
    let refus = e
        .fails("a2", "reserver_fichier", json!({ "chemins": ["src/b.rs"] }))
        .await;
    assert!(refus.starts_with("Déjà pris : src, réservé par « Assistant » (refonte)."));

    c.say("code:ecrit src/b.rs b\\n\n@Critique").await;
    let dit = c.expect("l'avis du fil", |v| {
        v["type"] == "message" && v["message"]["authorKind"] == "system"
    });
    assert_eq!(
        dit.await["message"]["text"],
        "« Critique » a écrit dans src/b.rs, que « Assistant » avait réservé. Les deux seront prévenus à leur prochain tour."
    );
    e.tour_fini(&mut c, "Critique", "done").await;
    let lus = &e.prompts_of("Critique")[0];
    assert!(
        lus.contains(&"[Binome] Réservé par d'autres agents, n'y écris pas sans leur accord :\n- src, réservé par « Assistant » (refonte)\n- a.txt, réservé par « Assistant » (refonte)".to_string()),
        "{lus:?}"
    );
    // Le lire ne dérange personne.
    c.say("code:lit a.txt\n\n@Critique").await;
    e.tour_fini(&mut c, "Critique", "done").await;
    let h = e.history().await;
    let du_systeme = messages(&h)
        .iter()
        .filter(|m| m["authorId"] == "system")
        .count();
    assert_eq!(du_systeme, 1);
    c.say("suite").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    let lus = e.prompts_of("Assistant")[0].join("\n");
    assert!(lus.contains("- « Critique » a écrit dans src/b.rs, que tu as réservé."));

    // L'agent libère un chemin, l'humain l'autre.
    let mut neuf = e.join("Neuf").await;
    let r = e
        .ok("a1", "liberer_fichier", json!({ "chemins": ["src"] }))
        .await;
    assert_eq!(r, "Libéré : src.");
    neuf.expect("la liste à relire", |v| {
        v["type"] == "code" && v["reserves"] == true
    })
    .await;
    let (statut, _) = e
        .code_api("DELETE", "reserves?agent=a1&chemin=a.txt", None)
        .await;
    assert_eq!(statut, 204);
    assert!(e.reservations().await.is_empty());
    assert_eq!(
        e.ok("a1", "liberer_fichier", json!({})).await,
        "Tu n'avais rien réservé de tel."
    );
}

#[tokio::test]
async fn a_reservation_is_checked_and_leaves_with_its_agent() {
    let e = env(two_agents()).await;
    for (args, dit) in [
        (json!({}), "Argument manquant : chemins."),
        (json!({ "chemins": [] }), "Argument manquant : chemins."),
        (json!({ "chemins": "a" }), "« chemins » est une liste."),
        (
            json!({ "chemins": [1] }),
            "« chemins » est une liste de textes.",
        ),
    ] {
        assert_eq!(e.fails("a2", "reserver_fichier", args).await, dit);
    }
    e.ok(
        "a2",
        "reserver_fichier",
        json!({ "chemins": ["a"], "pourquoi": "é".repeat(200) }),
    )
    .await;
    assert_eq!(
        e.reservations().await,
        [format!("Critique : a ({})", "é".repeat(120))]
    );
    // Sans délai, elle ne se libère pas toute seule.
    let mut s = e.state.store().settings().unwrap();
    s.reserve_minutes = 0;
    e.state.store().save_settings(&s).unwrap();
    assert_eq!(e.reservations().await.len(), 1);
    let mut c = e.join("Maître").await;
    e.set_agents(vec![two_agents()[0].clone()]).await;
    c.expect("la liste à relire", |v| {
        v["type"] == "code" && v["reserves"] == true
    })
    .await;
    assert!(e.reservations().await.is_empty());
}
