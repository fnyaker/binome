//! Quitter Binome arrête ce que ses recettes ont lancé (docs/apercu.md) :
//! une application oubliée garderait son port et la mémoire du PC.
#![cfg(unix)]

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use serde_json::{Value, json};

const JETON: &str = "interface";

/// Attend que `lire` rende quelque chose, dix secondes au plus.
fn attendre<T>(quoi: &str, mut lire: impl FnMut() -> Option<T>) -> T {
    for _ in 0..200 {
        if let Some(v) = lire() {
            return v;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("{quoi}");
}

fn lancer(data: &Path) -> Child {
    let mut moteur = Command::new(env!("CARGO_BIN_EXE_binome"))
        .env("BINOME_DATA", data)
        .env("BINOME_TROUSSEAU", "memoire")
        .args(["--port", "0", "--no-open", "--no-agents", "--token", JETON])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let sortie = BufReader::new(moteur.stdout.take().unwrap());
    let pret = |l: std::io::Result<String>| l.unwrap().contains("Binome est prêt");
    assert!(sortie.lines().any(pret));
    moteur
}

fn vivant(pid: &str) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| !s.contains(") Z "))
}

#[tokio::test(flavor = "multi_thread")]
async fn quitting_stops_what_the_recipes_started() {
    if !Path::new("/proc/self/stat").exists() {
        return;
    }
    for signal in ["TERM", "INT", "HUP"] {
        let data = tempfile::tempdir().unwrap();
        let mut moteur = lancer(data.path());
        let annonce = std::fs::read(data.path().join(".moteur.json")).unwrap();
        let port = serde_json::from_slice::<Value>(&annonce).unwrap()["port"].clone();
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let appel = async |methode: reqwest::Method, chemin: &str, corps: Value| -> Value {
            let r = http
                .request(methode, format!("http://127.0.0.1:{port}/api/{chemin}"))
                .header("x-binome-token", JETON)
                .json(&corps)
                .send()
                .await
                .unwrap();
            assert!(r.status().is_success(), "{chemin} : {}", r.status());
            r.json().await.unwrap_or_default()
        };
        let mut reglages = appel(reqwest::Method::GET, "settings", Value::Null).await;
        reglages["containers"] = json!("off");
        appel(reqwest::Method::PUT, "settings", reglages).await;
        let projet = json!({ "name": "Appli" });
        let projet = appel(reqwest::Method::POST, "projects", projet).await;
        let id = projet["id"].as_str().unwrap();
        // Le programme est un petit-fils, comme derrière `npm run dev`.
        let recette = json!({ "commande": "sleep 300 & echo $! > pid; wait" });
        let route = format!("projects/{id}/recettes/montrer");
        appel(reqwest::Method::PUT, &route, recette).await;
        appel(reqwest::Method::POST, &format!("{route}/lancer"), json!({})).await;
        let temoin = data.path().join(id).join("espace-agents/pid");
        let pid = attendre("l'application démarre", || {
            let lu = std::fs::read_to_string(&temoin).ok()?;
            lu.ends_with('\n').then(|| lu.trim().to_string())
        });
        assert!(vivant(&pid));

        let tue = Command::new("kill")
            .args([&format!("-{signal}"), &moteur.id().to_string()])
            .status();
        assert!(tue.unwrap().success());
        attendre("le moteur s'arrête", || moteur.try_wait().unwrap());
        attendre(&format!("l'application s'arrête ({signal})"), || {
            (!vivant(&pid)).then_some(())
        });
    }
}
