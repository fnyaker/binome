//! La vraie commande `binome capture`, face à un vrai moteur : l'image d'un
//! faux outil de capture attend dans la page du projet ouvert.
#![cfg(unix)]

use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

struct Moteur(Child);

impl Drop for Moteur {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Le jeton de l'interface.
const JETON: &str = "interface";

fn binome(data: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_binome"));
    c.env("BINOME_DATA", data)
        .env("BINOME_TROUSSEAU", "memoire");
    c
}

/// Lance le moteur et attend qu'il soit prêt.
fn moteur(data: &Path) -> Moteur {
    let mut child = binome(data)
        .args(["--port", "0", "--no-open", "--no-agents", "--token", JETON])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let sortie = BufReader::new(child.stdout.take().unwrap());
    let moteur = Moteur(child);
    assert!(
        sortie
            .lines()
            .map_while(Result::ok)
            .take(100)
            .any(|l| l.contains("Binome est prêt")),
        "le moteur démarre"
    );
    moteur
}

/// Un outil de capture qui écrit `contenu` dans le fichier demandé (son
/// dernier argument) et note ses arguments.
fn outil(dossier: &Path, nom: &str, script: &str) {
    let chemin = dossier.join(nom);
    let texte = format!(
        "#!/bin/sh\necho \"{nom} $*\" >> {}/appels\n{script}\n",
        dossier.display()
    );
    std::fs::write(&chemin, texte).unwrap();
    std::fs::set_permissions(&chemin, std::fs::Permissions::from_mode(0o755)).unwrap();
}

const ECRIT: &str = "for f; do :; done\nprintf '\\211PNG\\r\\n\\032\\nimage' > \"$f\"";

/// `binome capture` avec les seuls outils de `bin`, dans une session X11.
async fn capture(data: &Path, bin: &Path, args: &[&str]) -> Output {
    let mut c = binome(data);
    c.arg("capture")
        .args(args)
        .env("PATH", bin)
        .env("HOME", bin)
        .env("XDG_SESSION_TYPE", "x11");
    tokio::task::spawn_blocking(move || c.output().unwrap())
        .await
        .unwrap()
}

fn erreur(o: &Output) -> String {
    assert!(!o.status.success(), "{o:?}");
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[tokio::test]
async fn a_capture_waits_in_the_page_of_the_open_project() {
    let data = tempfile::tempdir().unwrap();
    let bin = tempfile::tempdir().unwrap();
    outil(bin.path(), "scrot", ECRIT);

    // Sans réglage, la commande parle anglais, puis la langue des réglages.
    let o = capture(data.path(), bin.path(), &[]).await;
    assert!(erreur(&o).contains("Binome is not running"), "{o:?}");
    std::fs::write(data.path().join("reglages.json"), r#"{"language":"fr"}"#).unwrap();

    // Sans moteur : dit clairement, et aucune image n'est prise pour rien.
    let o = capture(data.path(), bin.path(), &[]).await;
    assert!(erreur(&o).contains("Binome ne tourne pas"), "{o:?}");
    assert!(!bin.path().join("appels").exists());

    let moteur = moteur(data.path());
    let annonce = data.path().join(".moteur.json");
    let mode = std::fs::metadata(&annonce).unwrap().permissions().mode();
    assert_eq!(
        mode & 0o777,
        0o600,
        "le jeton n'est lisible que par l'humain"
    );
    let a: Value = serde_json::from_slice(&std::fs::read(&annonce).unwrap()).unwrap();
    let (port, jeton) = (&a["port"], JETON);

    // Aucun projet ouvert : le moteur refuse, la commande le répète.
    let o = capture(data.path(), bin.path(), &[]).await;
    let dit = erreur(&o);
    assert!(dit.contains("Aucun projet ouvert"), "{dit}");
    // L'image déjà prise n'est pas perdue.
    let gardee = dit
        .split("L'image est gardée : ")
        .nth(1)
        .expect("où elle est");
    let gardee = gardee.trim().trim_end_matches('.');
    let octets = std::fs::read(gardee).unwrap();
    std::fs::remove_file(gardee).unwrap();
    assert_eq!(octets, b"\x89PNG\r\n\x1a\nimage");

    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let projet: Value = http
        .post(format!("http://127.0.0.1:{port}/api/projects"))
        .header("x-binome-token", jeton)
        .json(&json!({ "name": "Ma maison" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = projet["id"].as_str().unwrap();
    // Le jeton écrit sur le disque n'ouvre rien d'autre que les captures.
    let refus = http
        .get(format!("http://127.0.0.1:{port}/api/projects"))
        .header("x-binome-token", a["token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(refus.status(), 401);
    let url = format!("ws://127.0.0.1:{port}/ws/projects/{id}?token={jeton}");
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    let bonjour =
        json!({ "type": "hello", "actor": { "id": "m", "name": "Maître", "kind": "human" } });
    ws.send(Message::Text(bonjour.to_string().into()))
        .await
        .unwrap();
    // L'ouverture est finie quand le document (binaire) arrive.
    while !matches!(ws.next().await.unwrap().unwrap(), Message::Binary(_)) {}

    // Sans terminal (un raccourci du bureau), une notification dit le résultat.
    outil(bin.path(), "notify-send", "");
    let o = capture(data.path(), bin.path(), &["--projet", "ma maison"]).await;
    assert!(o.status.success(), "{o:?}");
    assert_eq!(
        String::from_utf8(o.stdout).unwrap(),
        "Capture jointe au message en cours de « Ma maison ».\n"
    );
    let appels = std::fs::read_to_string(bin.path().join("appels")).unwrap();
    assert!(
        appels
            .ends_with("notify-send Binome Capture jointe au message en cours de « Ma maison ».\n"),
        "{appels}"
    );
    let captures = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Message::Text(t) = ws.next().await.unwrap().unwrap() {
                let v: Value = serde_json::from_str(&t).unwrap();
                if v["type"] == "captures" {
                    return v["captures"].clone();
                }
            }
        }
    })
    .await
    .expect("la page reçoit la capture");
    assert_eq!(captures[0]["mime"], "image/png");
    assert_eq!(captures[0]["name"], "capture.png");

    // Une image déjà prise, puis un fichier qui n'en est pas une.
    let image = bin.path().join("Mon écran & moi.png");
    std::fs::write(&image, b"\x89PNG\r\n\x1a\nune image").unwrap();
    let o = capture(
        data.path(),
        bin.path(),
        &["--fichier", image.to_str().unwrap()],
    )
    .await;
    assert!(o.status.success(), "{o:?}");
    std::fs::write(&image, "<svg/>").unwrap();
    let o = capture(
        data.path(),
        bin.path(),
        &["--fichier", image.to_str().unwrap()],
    )
    .await;
    let dit = erreur(&o);
    assert!(dit.contains("SVG") && !dit.contains("gardée"), "{dit}");

    // Un moteur arrêté brutalement laisse son annonce : dit clairement aussi.
    drop(moteur);
    let o = capture(data.path(), bin.path(), &[]).await;
    assert!(erreur(&o).contains("Binome ne tourne pas"), "{o:?}");
}

#[tokio::test]
async fn the_announcement_goes_away_with_the_engine() {
    let data = tempfile::tempdir().unwrap();
    let mut moteur = moteur(data.path());
    let annonce = data.path().join(".moteur.json");
    let a: Value = serde_json::from_slice(&std::fs::read(&annonce).unwrap()).unwrap();
    // Il répond : il écoute donc aussi Ctrl+C.
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    http.get(format!("http://127.0.0.1:{}/", a["port"]))
        .send()
        .await
        .unwrap();
    let tue = Command::new("kill")
        .args(["-INT", &moteur.0.id().to_string()])
        .status()
        .unwrap();
    assert!(tue.success());
    assert!(moteur.0.wait().unwrap().success());
    assert!(!annonce.exists());
}
