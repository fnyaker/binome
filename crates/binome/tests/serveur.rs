//! Binome lancé comme par systemd (docs/installation-serveur.md) : ses secrets
//! ne vont ni dans le journal du système, ni chez ce qu'il lance.
#![cfg(target_os = "linux")]

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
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
        .env("LC_ALL", "fr_FR.UTF-8")
        .env("HOME", d)
        .env("PATH", format!("{}:/usr/bin:/bin", d.join("bin").display()))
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

/// Le port du moteur lancé, d'après son annonce.
fn port(d: &Path) -> u16 {
    let annonce = fs::read(d.join("projets/.moteur.json")).unwrap();
    let port = &serde_json::from_slice::<Value>(&annonce).unwrap()["port"];
    port.as_u64().unwrap().try_into().unwrap()
}

/// Un `tailscale` connecté si le fichier `connecte` est à côté de lui.
const TAILSCALE: &str = r#"#!/bin/sh
d=$(dirname "$0")
case "$1" in
  status) [ -e "$d/connecte" ] && echo '{"BackendState":"Running","Self":{"DNSName":"srv.exemple.ts.net."}}' ;;
  serve) [ ! -e "$d/refus" ] || { echo "Access denied" >&2; exit 1; } ;;
esac
"#;

/// `binome associer` : s'il a réussi, et tout ce qu'il a dit.
fn associer(port: u16, jeton: &str, options: &[&str]) -> (bool, String) {
    let r = Command::new(env!("CARGO_BIN_EXE_binome"))
        .env("BINOME_TOKEN", jeton)
        .env("BINOME_PORT", port.to_string())
        .env("LC_ALL", "fr_FR.UTF-8")
        .env("HTTP_PROXY", "http://127.0.0.1:1")
        .arg("associer")
        .args(options)
        .output()
        .unwrap();
    let dit = [r.stdout, r.stderr].concat();
    (r.status.success(), String::from_utf8(dit).unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_owner_pairs_a_device_from_the_server_and_only_https_leaves_it() {
    let d = tempfile::tempdir().unwrap();
    let bin = d.path().join("bin");
    fs::create_dir(&bin).unwrap();
    fs::write(bin.join("tailscale"), TAILSCALE).unwrap();
    fs::set_permissions(bin.join("tailscale"), fs::Permissions::from_mode(0o755)).unwrap();
    let (_moteur, _) = lancer(d.path(), true);
    let port = port(d.path());
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let acces = async |methode: Method, corps: Value| -> Value {
        let r = http
            .request(methode, format!("http://127.0.0.1:{port}/api/acces"))
            .header("x-binome-token", JETON)
            .json(&corps);
        r.send().await.unwrap().json().await.unwrap()
    };
    // Les ports des aperçus suivent celui des cartes, pris au hasard ici.
    acces(Method::PUT, json!({ "actif": false, "apercus": 0 })).await;

    let (bon, dit) = associer(port, "faux", &[]);
    assert!(!bon && dit.contains("jeton"), "{dit}");
    let (bon, dit) = associer(port, "", &[]);
    assert!(!bon && dit.contains("binome serveur --associer"), "{dit}");
    let (bon, dit) = associer(1, JETON, &[]);
    assert!(!bon && dit.contains("ne répond pas"), "{dit}");

    // Tailscale refuse : son message, et comment le permettre.
    fs::write(bin.join("connecte"), "").unwrap();
    fs::write(bin.join("refus"), "").unwrap();
    let (bon, dit) = associer(port, JETON, &["--mode", "tailscale"]);
    assert!(!bon && dit.contains("Access denied"), "{dit}");
    assert!(dit.contains("--operator="), "{dit}");
    fs::remove_file(bin.join("refus")).unwrap();

    let (bon, dit) = associer(port, JETON, &["--mode", "tailscale"]);
    assert!(bon, "{dit}");
    let origine = format!("https://srv.exemple.ts.net:{port}");
    assert!(dit.contains(&origine) && dit.contains('█'), "{dit}");
    assert!(!dit.contains(JETON) && !dit.contains(".crt"), "{dit}");
    assert_eq!(
        acces(Method::GET, Value::Null).await["reglages"]["apercus"],
        0
    );
    // Le code affiché vaut le droit du propriétaire.
    let code = dit
        .lines()
        .map(str::trim)
        .find(|l| l.len() == 11 && l.chars().nth(5) == Some(' ') && l.to_uppercase() == *l);
    let r = http
        .post(format!("http://127.0.0.1:{port}/api/associer"))
        .header("host", format!("srv.exemple.ts.net:{port}"))
        .header("x-forwarded-for", "100.64.0.9")
        .json(&json!({ "code": code.expect("un code"), "nom": "Téléphone" }));
    assert_eq!(r.send().await.unwrap().status(), 200);
    let etat = acces(Method::GET, Value::Null).await;
    assert_eq!(etat["appareils"][0]["proprietaire"], true);

    // Déjà ouvert : un autre code, sans rien rouvrir. Un choix qui ne marche pas
    // dit pourquoi, sans parler de Tailscale quand il n'y est pour rien.
    let (bon, dit) = associer(port, JETON, &[]);
    assert!(bon && dit.contains(&origine), "{dit}");
    assert!(!dit.contains("Ouverture"), "{dit}");
    let (bon, dit) = associer(port, JETON, &["--nom", "8.8.8.8"]);
    assert!(!bon && dit.contains("réseau privé"), "{dit}");
    assert!(!dit.contains("--operator="), "{dit}");

    // Rien n'écoute ailleurs que sur la machine elle-même : Tailscale relie.
    let ailleurs = std::net::TcpStream::connect(("127.0.0.2", port));
    assert!(ailleurs.is_err(), "le moteur n'écoute que sur 127.0.0.1");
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

    let port = port(d.path());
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
