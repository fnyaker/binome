//! La vraie commande `binome connecter`, face à un vrai moteur : ce PC
//! s'inscrit, revient sans rien redemander, et apprend qu'on l'a retiré.
#![cfg(unix)]

use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use serde_json::{Value, json};

const JETON: &str = "interface";

/// Un programme qui s'arrête avec le test, et ce qu'il écrit.
struct Lance {
    enfant: Child,
    lignes: Receiver<String>,
}

impl Drop for Lance {
    fn drop(&mut self) {
        let _ = self.enfant.kill();
        let _ = self.enfant.wait();
    }
}

impl Lance {
    fn nouveau(commande: &mut Command) -> Self {
        let mut enfant = commande
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let (dire, lignes) = channel();
        let sorties: [Box<dyn std::io::Read + Send>; 2] = [
            Box::new(enfant.stdout.take().unwrap()),
            Box::new(enfant.stderr.take().unwrap()),
        ];
        for s in sorties {
            let dire = dire.clone();
            std::thread::spawn(move || {
                for l in BufReader::new(s).lines().map_while(Result::ok) {
                    let _ = dire.send(l);
                }
            });
        }
        Self { enfant, lignes }
    }

    /// Attend une ligne qui contient `mot`.
    fn attendre(&self, mot: &str) -> String {
        let mut vues = Vec::new();
        while let Ok(l) = self.lignes.recv_timeout(Duration::from_secs(20)) {
            if l.contains(mot) {
                return l;
            }
            vues.push(l);
        }
        panic!("« {mot} » attendu, vu : {vues:#?}");
    }

    fn terminer(&mut self) -> ExitStatus {
        let pid = self.enfant.id().to_string();
        Command::new("kill").arg(pid).status().unwrap();
        self.enfant.wait().unwrap()
    }
}

struct Serveur {
    moteur: Lance,
    port: u64,
    dossier: tempfile::TempDir,
}

impl Serveur {
    /// Un moteur dont l'accès est ouvert par un faux Tailscale.
    async fn nouveau() -> Self {
        let dossier = tempfile::tempdir().unwrap();
        let outil = dossier.path().join("tailscale");
        std::fs::write(
            &outil,
            "#!/bin/sh\n[ \"$1\" != status ] || echo '{\"BackendState\":\"Running\",\"Self\":{\"DNSName\":\"pc.exemple.ts.net.\"}}'\n",
        )
        .unwrap();
        std::fs::set_permissions(&outil, std::fs::Permissions::from_mode(0o755)).unwrap();
        let chemins = format!(
            "{}:{}",
            dossier.path().display(),
            std::env::var("PATH").unwrap()
        );
        let data = dossier.path().join("projets");
        let moteur = Lance::nouveau(
            Command::new(env!("CARGO_BIN_EXE_binome"))
                .env("BINOME_DATA", &data)
                .env("BINOME_TROUSSEAU", "memoire")
                .env("PATH", chemins)
                .args(["--port", "0", "--no-open", "--no-agents", "--token", JETON]),
        );
        moteur.attendre("Binome est prêt");
        let annonce = std::fs::read(data.join(".moteur.json")).unwrap();
        let annonce: Value = serde_json::from_slice(&annonce).unwrap();
        let s = Self {
            moteur,
            port: annonce["port"].as_u64().unwrap(),
            dossier,
        };
        let voulu =
            json!({ "actif": true, "mode": "tailscale", "nom": "pc.exemple.ts.net", "apercus": 0 });
        let etat = s.api("PUT", "acces", voulu).await;
        assert_eq!(etat["erreur"], Value::Null, "{etat}");
        s
    }

    async fn api(&self, methode: &str, chemin: &str, corps: Value) -> Value {
        let r = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .request(
                methode.parse().unwrap(),
                format!("http://127.0.0.1:{}/api/{chemin}", self.port),
            )
            .header("x-binome-token", JETON)
            .json(&corps)
            .send()
            .await
            .unwrap();
        let texte = r.text().await.unwrap();
        serde_json::from_str(&texte).unwrap_or(json!(texte))
    }

    /// L'invitation, avec l'adresse que ce test peut joindre.
    async fn invitation(&self) -> String {
        let c = self.api("POST", "machines/code", json!(null)).await;
        let (_, secret) = c["invitation"].as_str().unwrap().split_once('#').unwrap();
        format!("http://127.0.0.1:{}#{secret}", self.port)
    }

    async fn machines(&self) -> Vec<Value> {
        let l = self.api("GET", "machines", json!(null)).await;
        l["machines"].as_array().unwrap().clone()
    }
}

fn connecter(maison: &Path, args: &[&str]) -> Lance {
    Lance::nouveau(
        Command::new(env!("CARGO_BIN_EXE_binome"))
            .arg("connecter")
            .args(args)
            .env("HOME", maison),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn un_pc_se_relie_revient_et_apprend_son_retrait() {
    let mut s = Serveur::nouveau().await;
    let maison = s.dossier.path().join("maison");
    let args = ["--nom", "Tour", "--coeurs", "1", "--memoire", "512"];
    let mut pc = connecter(&maison, &[&[&*s.invitation().await], &args[..]].concat());
    pc.attendre("1 cœurs et 512 Mo");
    let m = &s.machines().await[0];
    assert_eq!((&m["nom"], &m["reliee"]), (&json!("tour"), &json!(true)));
    let offert = json!({ "coeurs": 1, "memoireMo": 512 });
    assert_eq!(m["moyens"], offert);

    // Arrêté proprement, il est vu parti aussitôt.
    assert!(pc.terminer().success());
    pc.attendre("n'est plus relié");
    assert_eq!(s.machines().await[0]["reliee"], false);

    // Il revient sans invitation, avec les mêmes limites.
    let mut pc = connecter(&maison, &[]);
    pc.attendre("1 cœurs et 512 Mo");
    assert_eq!(s.machines().await[0]["moyens"], offert);

    // Une invitation déjà prise ne lui fait pas perdre son inscription.
    let prise = s.invitation().await;
    let autre = s.dossier.path().join("autre");
    connecter(&autre, &[&prise]).attendre("Relié");
    let mut refuse = connecter(&maison, &[&prise]);
    refuse.attendre("Le serveur a refusé ce PC");
    assert_eq!(refuse.enfant.wait().unwrap().code(), Some(1));
    pc.terminer();
    let mut pc = connecter(&maison, &[]);
    pc.attendre("Relié");
    // Sans --nom, le PC a donné le sien.
    let hote = rustix::system::uname().nodename().to_str().unwrap()[..1].to_lowercase();
    let nom = s.machines().await[1]["nom"].as_str().unwrap().to_owned();
    assert!(nom.starts_with(&hote), "{nom}");

    let id = m["id"].as_str().unwrap();
    s.api("DELETE", &format!("machines/{id}"), json!(null))
        .await;
    pc.attendre("a été retiré du serveur");
    assert_eq!(pc.enfant.wait().unwrap().code(), Some(1));

    // Un serveur qui s'arrête le dit, sans se faire attendre.
    let pc = connecter(&maison, &[&s.invitation().await]);
    pc.attendre("Relié");
    let debut = std::time::Instant::now();
    assert!(s.moteur.terminer().success());
    pc.attendre("Serveur non joint");
    assert!(debut.elapsed() < Duration::from_secs(10));
}

#[test]
fn une_mauvaise_commande_dit_quoi_faire() {
    let d = tempfile::tempdir().unwrap();
    for (args, dit) in [
        (&[][..], "aucun serveur"),
        (&["https://a.b"], "invitation illisible"),
        (&["--nom", "x"], "INVITATION"),
        (&["--coeurs", "0"], "--coeurs"),
    ] {
        let mut c = connecter(d.path(), args);
        c.attendre(dit);
        assert!(!c.enfant.wait().unwrap().success());
    }
}
