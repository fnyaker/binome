//! Le diagnostic du PC (docs/diagnostic.md), avec un faux harness.

use super::*;
use reqwest::Method;

#[tokio::test(flavor = "multi_thread")]
async fn the_diagnostic_covers_every_subject() {
    let env = env(vec![agent("a1", "Ada")]).await;
    env.memory_vault();
    let (statut, d) = env
        .appel_api(Method::GET, "/api/diagnostic", Value::Null)
        .await;
    assert_eq!(statut, 200);
    let points = d["points"].as_array().unwrap();
    let mut groupes: Vec<&str> = points
        .iter()
        .map(|p| p["groupe"].as_str().unwrap())
        .collect();
    groupes.dedup();
    assert_eq!(
        groupes,
        [
            "Conteneurs",
            "Harness",
            "Modèles",
            "Processeur graphique",
            "Voix",
            "Outils",
            "Système"
        ]
    );
    for p in points {
        // Un point qui ne marche pas dit toujours pourquoi et quoi faire.
        if p["etat"] != "bon" {
            assert!(!p["cause"].as_str().unwrap().is_empty(), "{p}");
            assert!(!p["faire"].as_str().unwrap().is_empty(), "{p}");
        }
    }
    let de = |nom: &str| points.iter().find(|p| p["nom"] == nom).unwrap();
    assert_eq!(de("Trousseau des secrets")["etat"], "bon");
    assert!(!d["systeme"].as_str().unwrap().is_empty());
}

#[tokio::test]
async fn the_error_of_a_harness_is_read_without_its_secrets() {
    let env = env(two_agents()).await;
    env.memory_vault();
    let secret = json!({ "project": null, "name": "JETON", "value": "valeur-tres-secrete" });
    assert_eq!(env.secrets(Method::PUT, secret).await.0, 200);
    std::fs::write(
        env.bin.path().join("opencode"),
        "#!/bin/sh\n[ \"$1\" = --version ] && echo 1.0 && exit 0\necho 'jeton valeur-tres-secrete refusé' >&2\nexit 1\n",
    )
    .unwrap();
    env.state.agents().scan_and_connect().await;
    let (_, d) = env
        .appel_api(Method::GET, "/api/diagnostic", Value::Null)
        .await;
    let points = d["points"].as_array().unwrap();
    let p = points.iter().find(|p| p["groupe"] == "Harness").unwrap();
    assert_eq!(p["etat"], "probleme", "{p}");
    let cause = p["cause"].as_str().unwrap();
    assert!(
        cause.contains("jeton ") && cause.contains(" refusé") && !cause.contains("secrete"),
        "{cause}"
    );
}
