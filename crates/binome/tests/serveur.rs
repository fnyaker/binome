//! Binome lancé comme par systemd (docs/installation-serveur.md) : ses secrets
//! ne vont ni dans le journal du système, ni chez ce qu'il lance.
#![cfg(target_os = "linux")]

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use reqwest::Method;
use serde_json::{Value, json};

const JETON: &str = "jeton-du-serveur";
const CLE: &str = "cle-qui-mene-au-coffre";

fn attendre<T>(quoi: &str, mut lire: impl FnMut() -> Option<T>) -> T {
    for _ in 0..200 {
        if let Some(v) = lire() {
            return v;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("{quoi}");
}

struct Moteur(Child);

impl Drop for Moteur {
    fn drop(&mut self) {
        let _ = Command::new("kill").arg(self.0.id().to_string()).status();
        let _ = self.0.wait();
    }
}

/// Lance le moteur, sa sortie dans un fichier annoncé comme le journal si
/// `journal`. Rend ce qu'il a écrit une fois prêt.
fn lancer(d: &Path, journal: bool) -> (Moteur, String) {
    let sortie = d.join("sortie");
    let fichier = fs::File::create(&sortie).unwrap();
    let infos = fichier.metadata().unwrap();
    // La variable seule, héritée d'un bureau, ne désigne pas cette sortie.
    let inode = infos.ino() + u64::from(!journal);
    let cles = d.join(CLE);
    fs::create_dir_all(&cles).unwrap();
    fs::write(cles.join("coffre-cle"), "ab".repeat(32)).unwrap();
    let moteur = Command::new(env!("CARGO_BIN_EXE_binome"))
        .env("BINOME_DATA", d.join("projets"))
        .env("BINOME_TROUSSEAU", "fichier")
        .env("BINOME_COFFRE", d.join("coffre/secrets.json"))
        .env("CREDENTIALS_DIRECTORY", &cles)
        .env("BINOME_TOKEN", JETON)
        .env("JOURNAL_STREAM", format!("{}:{inode}", infos.dev()))
        .args(["--port", "0", "--no-open", "--no-agents"])
        .stdout(fichier)
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let moteur = Moteur(moteur);
    let dit = attendre("le moteur démarre", || {
        let lu = fs::read_to_string(&sortie).unwrap();
        let pret = lu.lines().find(|l| l.contains("Binome est prêt"));
        pret.map(String::from)
    });
    (moteur, dit)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_secrets_of_a_server_stay_with_the_engine() {
    let d = tempfile::tempdir().unwrap();
    let (moteur, dit) = lancer(d.path(), false);
    assert!(
        dit.contains(JETON),
        "dans un terminal, l'adresse entière : {dit}"
    );
    drop(moteur);
    let (_moteur, dit) = lancer(d.path(), true);
    assert!(
        dit.contains("http://127.0.0.1:") && !dit.contains(JETON),
        "{dit}"
    );

    let annonce = fs::read(d.path().join("projets/.moteur.json")).unwrap();
    let port = serde_json::from_slice::<Value>(&annonce).unwrap()["port"].clone();
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let appel = async |methode: Method, chemin: &str, corps: Value| -> Value {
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
    let secret = json!({ "name": "CLE_API", "value": "valeur-secrete" });
    appel(Method::PUT, "secrets", secret).await;
    let coffre = fs::read_to_string(d.path().join("coffre/secrets.json")).unwrap();
    assert!(coffre.contains("contenu") && !coffre.contains("valeur-secrete"));

    let mut reglages = appel(Method::GET, "settings", Value::Null).await;
    reglages["containers"] = json!("off");
    appel(Method::PUT, "settings", reglages).await;
    let projet = appel(Method::POST, "projects", json!({ "name": "Appli" })).await;
    let id = projet["id"].as_str().unwrap();
    let route = format!("projects/{id}/recettes/voir");
    let recette = json!({ "commande": "env > vu.tmp; mv vu.tmp vu" });
    appel(Method::PUT, &route, recette).await;
    appel(Method::POST, &format!("{route}/lancer"), json!({})).await;
    let vu = d.path().join("projets").join(id).join("espace-agents/vu");
    let vu = attendre("la recette tourne", || fs::read_to_string(&vu).ok());
    assert!(vu.contains("PATH="));
    for secret in [JETON, CLE] {
        assert!(!vu.contains(secret), "{vu}");
    }
}
