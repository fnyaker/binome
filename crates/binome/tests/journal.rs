//! Le vrai programme garde son journal technique (docs/entretien.md § 3) et
//! sait de quel commit il vient (§ 2), sans rien demander à Internet.
#![cfg(unix)]

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

use serde_json::Value;

const JETON: &str = "un-jeton-d-essai";

#[tokio::test(flavor = "multi_thread")]
async fn the_engine_writes_its_log_without_its_token() {
    let data = tempfile::tempdir().unwrap();
    let mut moteur = Command::new(env!("CARGO_BIN_EXE_binome"))
        .env("BINOME_DATA", data.path())
        .env("BINOME_TROUSSEAU", "memoire")
        .env("RUST_LOG", "info")
        // Personne n'écoute là : une demande de trop échouerait ici.
        .env("BINOME_MAJ_NPM", "http://127.0.0.1:1")
        .env("BINOME_MAJ_GITHUB", "http://127.0.0.1:1")
        .env("BINOME_MAJ_PLUGINS", "http://127.0.0.1:1")
        .args(["--port", "0", "--no-open", "--no-agents", "--token", JETON])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let sortie = BufReader::new(moteur.stdout.take().unwrap());
    let pret = |l: std::io::Result<String>| l.unwrap().contains("Binome est prêt");
    assert!(sortie.lines().any(pret));
    let annonce = std::fs::read(data.path().join(".moteur.json")).unwrap();
    let port = serde_json::from_slice::<Value>(&annonce).unwrap()["port"].clone();
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let lire = async |chemin: &str| {
        let r = http
            .get(format!("http://127.0.0.1:{port}/api/{chemin}"))
            .header("x-binome-token", JETON);
        r.send().await.unwrap().json::<Value>().await.unwrap()
    };
    let journal = lire("journal-technique").await["lignes"].to_string();
    let maj = lire("mises-a-jour").await;
    moteur.kill().unwrap();
    moteur.wait().unwrap();
    assert!(
        journal.contains(" WARN ") && journal.contains("secrets en mémoire"),
        "{journal}"
    );
    assert!(
        !journal.contains(JETON) && !journal.contains("\\u001b"),
        "{journal}"
    );
    assert_eq!(maj["quand"], Value::Null, "la vérification attend");
    // Construit depuis un dépôt ou depuis une archive.
    let commit = maj["binome"]["commit"].as_str().unwrap();
    assert!(commit.is_empty() || commit.len() == 10, "{commit}");
}
