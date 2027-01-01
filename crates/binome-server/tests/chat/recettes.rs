//! Recettes et aperçu (chantier 23a, `docs/apercu.md`) : lancer, résumer,
//! arrêter, l'accord de l'humain sur le PC, le conteneur, l'application
//! relayée sur sa propre origine, sa relance quand les fichiers changent et
//! la capture. L'application est un petit serveur Node ; le navigateur de la
//! capture, un script.

use super::fichiers::{is_permission, json_de};
use super::reseau::{env_value, faux_modeles};
use super::securite::{app_approval, emergency};
use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

/// Une application : sa page dit la version de `version.txt` ; `casse` la
/// fait échouer au démarrage, `lente` ne répond pas. Elle répond aussi à une mise à niveau, et
/// `/flux` ne finit jamais.
const APPLICATION: &str = r#"
const fs = require("fs");
const version = fs.readFileSync("version.txt", "utf8").trim();
if (version === "casse") { console.error("Error: version cassée"); process.exit(3); }
const s = require("http").createServer((q, r) => {
  r.setHeader("X-Frame-Options", "DENY");
  if (q.url === "/flux") return r.write("sans fin");
  r.end(`version ${version} ${q.method} ${q.url} ${q.headers.host}`);
});
s.on("upgrade", (q, socket) => {
  socket.write("HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: echo\r\n\r\n");
  socket.pipe(socket);
});
if (version === "lente") setInterval(() => console.log("patience"), 20);
else s.listen(process.env.PORT, "127.0.0.1", () => console.log("prête"));
"#;

/// Un port libre, hors de ceux que le système donne à qui n'en demande aucun :
/// un autre test ne le prend pas avant que le programme essayé s'y mette.
pub(super) fn port_fixe() -> u16 {
    static SUIVANT: AtomicU32 = AtomicU32::new(0);
    loop {
        let n = std::process::id() * 7 + SUIVANT.fetch_add(1, Ordering::Relaxed);
        let port = 20_000 + (n % 10_000) as u16;
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
}

impl Env {
    pub(super) fn recettes(&self, recettes: Value) {
        self.ecrire_fichier(
            ".binome/recettes.json",
            json!({ "version": 1, "recettes": recettes }).to_string(),
        );
    }

    /// Une application prête à montrer, en version `version`.
    pub(super) fn application(&self, version: &str) {
        self.ecrire_fichier("appli.js", APPLICATION);
        self.ecrire_fichier("version.txt", version);
        self.recettes(json!({ "montrer": { "commande": "exec node appli.js", "serveur": true } }));
    }

    pub(super) async fn recettes_api(&self, methode: &str, reste: &str) -> (u16, String) {
        let url = format!(
            "http://{}/api/projects/{}/recettes{reste}",
            self.host, self.project
        );
        let r = http()
            .request(methode.parse().unwrap(), url)
            .header("x-binome-token", TOKEN)
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    pub(super) async fn tableau(&self) -> Value {
        json_de(&self.recettes_api("GET", "").await.1)
    }

    /// Attend que la première exécution du tableau convienne.
    pub(super) async fn attendre_execution(
        &self,
        quoi: &str,
        ok: impl Fn(&Value) -> bool,
    ) -> Value {
        for _ in 0..200 {
            let e = self.tableau().await["executions"][0].clone();
            if ok(&e) {
                return e;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{quoi} : {}", self.tableau().await);
    }

    /// Attend que la version « lente » ait lu ses fichiers et démarre encore.
    pub(super) async fn attendre_lente(&self) {
        self.attendre_execution("elle démarre", etat("en-cours"))
            .await;
        for _ in 0..200 {
            let journal = self.recettes_api("GET", "/montrer/journal").await.1;
            if journal.contains("patience") {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("la version lente n'a rien dit");
    }

    /// Attend que le journal d'une recette contienne `texte`.
    pub(super) async fn attendre_journal(&self, nom: &str, texte: &str) {
        let mut journal = String::new();
        for _ in 0..200 {
            journal = self.recettes_api("GET", &format!("/{nom}/journal")).await.1;
            if journal.contains(texte) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("« {texte} » n'est pas dans : {journal}");
    }

    /// Demande une page de l'aperçu de `montrer`, comme un navigateur.
    pub(super) async fn page_apercu(&self, origine: &str, chemin: &str) -> reqwest::Response {
        let adresse = self.tableau().await["adresses"]["montrer"]
            .as_str()
            .unwrap()
            .to_string();
        let hote = adresse
            .strip_prefix("http://")
            .and_then(|a| a.strip_suffix('/'))
            .unwrap();
        http()
            .get(format!("http://{origine}{chemin}"))
            .header("host", hote)
            .send()
            .await
            .unwrap()
    }
}

/// Un projet dont les agents lancent des recettes sur le PC sans demander.
pub(super) async fn sur_le_pc() -> Env {
    let e = env(two_agents()).await;
    app_approval(&e, "permission", "auto");
    e
}

pub(super) fn etat(voulu: &'static str) -> impl Fn(&Value) -> bool {
    move |e| e["etat"] == voulu
}

#[tokio::test]
async fn an_agent_runs_a_recipe_and_reads_a_short_result() {
    let e = sur_le_pc().await;
    // Sans fichier : une proposition d'après le projet, à écrire.
    let rien = e.ok("a1", "lister_recettes", json!({})).await;
    assert!(
        rien.starts_with("Pas encore de recettes, et rien"),
        "{rien}"
    );
    let sans = e
        .fails("a1", "lancer_recette", json!({ "nom": "tester" }))
        .await;
    assert!(sans.contains(".binome/recettes.json"), "{sans}");
    let c = e.join("Maître").await;
    assert!(!c.opening.contains(&"recettes".to_string()));
    e.ecrire_fichier("Cargo.toml", "[package]\nname = \"x\"\n");
    let proposition = e.ok("a1", "lister_recettes", json!({})).await;
    assert!(proposition.contains("cargo test"), "{proposition}");

    e.recettes(json!({
        "tester": { "commande": "echo bruit; echo; echo 'error: raté' >&2; echo '  à la ligne 3' >&2; exit 4", "dossier": "sous" },
        "construire": { "commande": "nice; echo 'Finished en 2 s'", "description": "Tout construire" },
        "ailleurs": { "commande": "true", "dossier": "absent" }
    }));
    std::fs::create_dir_all(e.travail().join("sous")).unwrap();
    let rate = e
        .ok("a1", "lancer_recette", json!({ "nom": "tester" }))
        .await;
    assert!(rate.starts_with("« tester » a échoué en "), "{rate}");
    assert!(rate.contains("(code 4)."), "{rate}");
    assert!(rate.ends_with("\n\nerror: raté\n  à la ligne 3"), "{rate}");
    let journal = e
        .ok("a1", "lire_journal", json!({ "recette": "tester" }))
        .await;
    assert!(journal.contains("bruit"), "{journal}");
    // Qui se connecte après coup voit l'état des recettes.
    let c = e.join("Maître").await;
    assert_eq!(c.opening.iter().filter(|t| *t == "recettes").count(), 1);
    let filtre = e
        .ok(
            "a1",
            "lire_journal",
            json!({ "recette": "tester", "filtre": "LIGNE" }),
        )
        .await;
    assert!(filtre.ends_with("\n\n  à la ligne 3"), "{filtre}");
    let rien = e
        .ok(
            "a1",
            "lire_journal",
            json!({ "recette": "tester", "filtre": "zzz" }),
        )
        .await;
    assert!(rien.ends_with("Aucune ligne."), "{rien}");

    // Une construction laisse passer le reste du PC.
    let bon = e
        .ok("a1", "lancer_recette", json!({ "nom": "construire" }))
        .await;
    assert!(bon.starts_with("« construire » a réussi en "), "{bon}");
    assert!(bon.ends_with("Finished en 2 s"), "{bon}");
    let journal = e
        .ok(
            "a1",
            "lire_journal",
            json!({ "recette": "construire", "lignes": 2 }),
        )
        .await;
    assert!(journal.ends_with("\n\n10\nFinished en 2 s"), "{journal}");
    let absent = e
        .ok("a1", "lancer_recette", json!({ "nom": "ailleurs" }))
        .await;
    assert!(absent.contains("Le dossier « absent »"), "{absent}");

    let liste = e.ok("a1", "lister_recettes", json!({})).await;
    assert!(
        liste.contains("- construire : Tout construire — « construire » a réussi"),
        "{liste}"
    );
    let inconnue = e.fails("a1", "lancer_recette", json!({ "nom": "x" })).await;
    assert!(
        inconnue.contains("ailleurs, construire, tester"),
        "{inconnue}"
    );
    let trop = json!({ "nom": "tester", "attendre": 601 });
    let trop = e.fails("a1", "lancer_recette", trop).await;
    assert_eq!(trop, "« attendre » va de 0 à 600 secondes.");
    let jamais = e
        .fails("a1", "lire_journal", json!({ "recette": "x" }))
        .await;
    assert!(jamais.contains("pas encore été lancée"), "{jamais}");
}

#[tokio::test]
async fn a_long_recipe_gives_the_hand_back_and_tells_the_end() {
    let e = sur_le_pc().await;
    e.recettes(json!({
        "tester": { "commande": "while [ ! -e fini ]; do sleep 0.05; done; echo 'error: trop tard'; exit 1" }
    }));
    let debut = e
        .ok(
            "a1",
            "lancer_recette",
            json!({ "nom": "tester", "attendre": 0 }),
        )
        .await;
    assert!(debut.contains("Tu seras prévenu de la fin"), "{debut}");
    let double = e
        .fails("a1", "lancer_recette", json!({ "nom": "tester" }))
        .await;
    assert_eq!(double, "« tester » est déjà en cours.");
    e.ecrire_fichier("fini", "");
    let h = e
        .wait_history("l'agent est prévenu", |h| {
            texts(h, "Assistant")
                .iter()
                .any(|t| t.contains("trop tard"))
                || texts(h, "Binome").iter().any(|t| t.contains("trop tard"))
        })
        .await;
    assert_eq!(texts(&h, "Binome").len(), 1, "une seule fois");
}

#[tokio::test]
async fn a_recipe_stops_with_everything_it_started() {
    let e = sur_le_pc().await;
    e.recettes(json!({
        "long": { "commande": "sleep 300 & echo $! > pid; wait" },
        "lent": { "commande": "sleep 300 & echo $! > pid; wait", "delai": 1 }
    }));
    let pid = || async {
        for _ in 0..100 {
            if let Ok(p) = std::fs::read_to_string(e.travail().join("pid"))
                && p.ends_with('\n')
            {
                std::fs::remove_file(e.travail().join("pid")).unwrap();
                return p.trim().to_string();
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("la recette n'a pas démarré");
    };
    // Le signal est parti ; le système finit le programme peu après.
    let mort = async |pid: String| {
        let stat = format!("/proc/{pid}/stat");
        for _ in 0..40 {
            if std::fs::read_to_string(&stat).map_or(true, |s| s.contains(") Z ")) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        false
    };
    let lancer = json!({ "nom": "long", "attendre": 0 });
    e.ok("a1", "lancer_recette", lancer.clone()).await;
    let p = pid().await;
    let arret = e
        .ok("a1", "arreter_recette", json!({ "nom": "long" }))
        .await;
    assert_eq!(arret, "« long » s'arrête.");
    e.attendre_execution("arrêtée", etat("arretee")).await;
    assert!(mort(p).await, "le petit-fils aussi");
    let encore = e
        .ok("a1", "arreter_recette", json!({ "nom": "long" }))
        .await;
    assert_eq!(encore, "« long » ne tournait pas.");

    // L'arrêt d'urgence arrête aussi ce que l'humain a lancé.
    assert_eq!(e.recettes_api("POST", "/long/lancer").await.0, 202);
    let p = pid().await;
    emergency(&e, json!({})).await;
    e.attendre_execution("arrêtée", etat("arretee")).await;
    assert!(mort(p).await);

    // Le délai de la recette.
    let trop = e.ok("a1", "lancer_recette", json!({ "nom": "lent" })).await;
    assert!(trop.starts_with("« lent » a dépassé son délai"), "{trop}");
    assert!(trop.contains("Arrêtée après 1 s"), "{trop}");
    assert!(mort(pid().await).await);
    assert!(
        e.quiet().await["messages"].as_array().unwrap().len() <= 1,
        "rien à dire à l'agent"
    );
}

#[tokio::test]
async fn on_the_pc_the_human_accepts_the_command() {
    let e = env(two_agents()).await;
    e.recettes(json!({
        "tester": { "commande": "echo fait > temoin" },
        "deployer": { "commande": "echo parti" }
    }));
    let mut c = e.join("Maître").await;
    for (nom, sorte, choix, attendu) in [
        (
            "tester",
            "permission",
            "refuser",
            "L'humain a refusé : Lancer « tester » : echo fait > temoin.",
        ),
        ("deployer", "push", "autoriser", "« deployer » a réussi"),
    ] {
        let args = json!({ "nom": nom });
        let appel = e.tool("a1", "lancer_recette", args);
        let reponse = async {
            let p = c.expect("demande", is_permission).await;
            assert_eq!(p["kind"], sorte);
            c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": choix }))
                .await;
        };
        let ((texte, _), ()) = tokio::join!(appel, reponse);
        assert!(texte.starts_with(attendu), "{texte}");
    }
    assert!(!e.travail().join("temoin").exists());
}

#[tokio::test]
async fn an_archived_project_runs_nothing() {
    let e = sur_le_pc().await;
    e.recettes(json!({ "tester": { "commande": "sleep 300" } }));
    e.recettes_api("POST", "/tester/lancer").await;
    e.attendre_execution("en cours", etat("en-cours")).await;
    e.put_project(json!({ "agents": two_agents(), "archived": true }))
        .await;
    e.attendre_execution("arrêtée", etat("arretee")).await;
    let (code, texte) = e.recettes_api("POST", "/tester/lancer").await;
    assert_eq!((code, texte.contains("archivé")), (409, true), "{texte}");
    let refus = e
        .fails("a1", "lancer_recette", json!({ "nom": "tester" }))
        .await;
    assert!(refus.contains("archivé"), "{refus}");
}

#[tokio::test]
async fn the_human_accepts_the_proposed_recipes() {
    let e = env(two_agents()).await;
    let vide = e.recettes_json("POST", "/proposer", json!({})).await;
    assert_eq!(vide.0, 409, "{}", vide.1);
    e.ecrire_fichier("Cargo.toml", "[package]\nname = \"x\"\n");
    let t = e.tableau().await;
    assert_eq!(t["recettes"], json!({}));
    assert!(t["proposees"]["tester"].is_object(), "{t}");
    let (code, t) = e.recettes_json("POST", "/proposer", json!({})).await;
    assert_eq!(code, 204, "{t}");
    let t = e.tableau().await;
    assert!(t["recettes"]["tester"].is_object(), "{t}");
    assert_eq!(t["proposees"], Value::Null);
    assert_eq!(
        e.recettes_json("POST", "/proposer", json!({})).await.0,
        409,
        "jamais écrasé"
    );
    // Un fichier faux se voit, il ne casse rien.
    e.ecrire_fichier(".binome/recettes.json", "{");
    let t = e.tableau().await;
    assert!(t["erreur"].as_str().unwrap().contains("illisible"), "{t}");
    assert_eq!(e.recettes_api("GET", "/tester/journal").await.0, 404);
}

#[tokio::test]
async fn the_application_is_shown_on_its_own_origin() {
    let e = sur_le_pc().await;
    let origine = e.origine_des_cartes().await;
    e.application("1");
    assert_eq!(
        e.page_apercu(&origine, "/").await.status(),
        503,
        "rien ne tourne"
    );
    let mut c = e.join("Maître").await;
    assert_eq!(e.recettes_api("POST", "/montrer/lancer").await.0, 202);
    let vu = c
        .expect("elle répond", |v| {
            v["type"] == "recettes"
                && v["executions"][0]["etat"] == "prete"
                && v["executions"][0]["montree"] == v["executions"][0]["id"]
        })
        .await;
    assert_eq!(vu["executions"][0]["commande"], "exec node appli.js");
    let page = e.page_apercu(&origine, "/a?b=1").await;
    assert!(page.headers().get("x-frame-options").is_none());
    assert!(page.headers().get("content-security-policy").is_none());
    let texte = page.text().await.unwrap();
    assert!(texte.starts_with("version 1 GET /a?b=1 apercu-"), "{texte}");
    // Un billet inventé ne mène à rien, et l'origine des cartes reste fermée.
    for (hote, attendu) in [("apercu-0123.localhost", 404), ("ailleurs.localhost", 403)] {
        let r = http()
            .get(format!("http://{origine}/"))
            .header("host", hote);
        assert_eq!(r.send().await.unwrap().status(), attendu, "{hote}");
    }
    // Le WebSocket du rechargement à chaud passe aussi.
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut s = tokio::net::TcpStream::connect(&origine).await.unwrap();
    let hote = texte.rsplit(' ').next().unwrap();
    s.write_all(
        format!("GET /ws HTTP/1.1\r\nHost: {hote}\r\nConnection: Upgrade\r\nUpgrade: echo\r\n\r\n")
            .as_bytes(),
    )
    .await
    .unwrap();
    let mut recu = Vec::new();
    let mut lu = [0u8; 1024];
    let mut envoye = false;
    while !recu.ends_with(b"coucou") {
        let n = tokio::time::timeout(Duration::from_secs(5), s.read(&mut lu))
            .await
            .expect("pas d'écho")
            .unwrap();
        assert!(n > 0, "{}", String::from_utf8_lossy(&recu));
        recu.extend_from_slice(&lu[..n]);
        if !envoye && recu.windows(4).any(|w| w == b"\r\n\r\n") {
            assert!(recu.starts_with(b"HTTP/1.1 101"));
            s.write_all(b"coucou").await.unwrap();
            envoye = true;
        }
    }
    e.recettes_api("POST", "/montrer/arreter").await;
    assert_eq!(e.page_apercu(&origine, "/").await.status(), 503);
}

#[tokio::test]
async fn a_change_shows_the_new_version_and_a_broken_one_keeps_the_old() {
    let e = sur_le_pc().await;
    let origine = e.origine_des_cartes().await;
    e.application("1");
    let lancee = e
        .ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
        .await;
    assert!(lancee.starts_with("« montrer » répond"), "{lancee}");
    let texte = |t: &str| t.split(' ').nth(1).unwrap().to_string();
    let version = || async { texte(&e.page_apercu(&origine, "/").await.text().await.unwrap()) };
    let un = e.attendre_execution("prête", etat("prete")).await;
    assert_eq!(version().await, "1");

    e.ecrire_fichier("version.txt", "casse");
    let casse = e.attendre_execution("échec", etat("echouee")).await;
    assert_eq!(
        casse["montree"], un["id"],
        "la version d'avant reste montrée"
    );
    assert_eq!(casse["code"], 3);
    assert!(casse["resume"].as_str().unwrap().contains("version cassée"));
    assert_eq!(version().await, "1");

    e.ecrire_fichier("sous/nouveau.txt", "");
    e.ecrire_fichier("version.txt", "2");
    let deux = e
        .attendre_execution("nouvelle version", |x| {
            x["etat"] == "prete" && x["id"] != un["id"]
        })
        .await;
    assert_eq!(deux["montree"], deux["id"]);
    assert_eq!(version().await, "2");

    // Réécrit à l'identique, ou dans un dossier fabriqué : rien ne bouge.
    e.ecrire_fichier("version.txt", "2");
    e.ecrire_fichier("target/x", "1");
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert_eq!(e.tableau().await["executions"][0]["id"], deux["id"]);

    // Sur le PC, une commande que personne n'a acceptée ne part pas seule.
    e.recettes(json!({ "montrer": { "commande": "echo non > intrus", "serveur": true } }));
    let liste = e.ok("a1", "lister_recettes", json!({})).await;
    assert!(
        liste.starts_with("- montrer (serveur) : echo non"),
        "{liste}"
    );
    e.ecrire_fichier("version.txt", "3");
    for _ in 0..100 {
        let journal = e.recettes_api("GET", "/montrer/journal").await.1;
        if journal.contains("La recette a changé") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let journal = e
        .recettes_api("GET", "/montrer/journal?filtre=chang")
        .await
        .1;
    assert!(
        journal.starts_with("[Binome] La recette a changé"),
        "{journal}"
    );
    assert!(!e.travail().join("intrus").exists());
    assert_eq!(version().await, "2");
}

#[tokio::test]
async fn a_server_that_never_answers_or_leaves_is_a_failure() {
    let e = sur_le_pc().await;
    let recette = |commande: &str| {
        e.recettes(json!({ "montrer": { "commande": commande, "serveur": true, "delai": 1, "recharge": "main" } }));
    };
    recette("exec sleep 300");
    let muet = e
        .ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
        .await;
    assert!(
        muet.contains("Aucune réponse de l'application en 1 s"),
        "{muet}"
    );
    recette("true");
    let parti = e
        .ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
        .await;
    assert!(parti.contains("a échoué en"), "{parti}");
}

#[tokio::test]
async fn a_fixed_port_serves_one_version_at_a_time() {
    let e = sur_le_pc().await;
    let origine = e.origine_des_cartes().await;
    e.application("1");
    let port = port_fixe();
    e.recettes(json!({ "montrer": {
        "commande": format!("PORT={port} exec node appli.js"), "serveur": true, "port": port, "recharge": "main"
    }}));
    for v in ["1", "2"] {
        e.ecrire_fichier("version.txt", v);
        let r = e
            .ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
            .await;
        assert!(r.starts_with("« montrer » répond"), "{r}");
        let page = e.page_apercu(&origine, "/").await.text().await.unwrap();
        assert!(page.starts_with(&format!("version {v} ")), "{page}");
    }
}

#[tokio::test]
async fn a_new_version_waits_for_the_fixed_port() {
    let e = sur_le_pc().await;
    // Elle ne répond jamais, et rend son port sans se presser.
    e.recettes(json!({ "montrer": {
        "commande": "echo debut >> suivi; trap 'sleep 0.3; echo fin >> suivi; exit 0' TERM; while :; do sleep 0.05; done",
        "serveur": true, "port": 4999, "recharge": "main"
    }}));
    let suivi = || std::fs::read_to_string(e.travail().join("suivi")).unwrap_or_default();
    let attendre = async |voulu: &str| {
        for _ in 0..100 {
            if suivi() == voulu {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{}", suivi());
    };
    e.recettes_api("POST", "/montrer/lancer").await;
    attendre("debut\n").await;
    // Le temps que le signal soit pris en charge.
    tokio::time::sleep(Duration::from_millis(100)).await;
    e.recettes_api("POST", "/montrer/lancer").await;
    attendre("debut\nfin\ndebut\n").await;
    e.recettes_api("POST", "/montrer/arreter").await;
}

#[tokio::test]
async fn a_recipe_that_becomes_a_server_replaces_the_running_one() {
    let e = sur_le_pc().await;
    let recette = |serveur: bool| {
        e.recettes(json!({ "montrer": { "commande": "exec sleep 300", "serveur": serveur, "recharge": "main" } }));
    };
    recette(false);
    assert_eq!(e.recettes_api("POST", "/montrer/lancer").await.0, 202);
    let (code, texte) = e.recettes_api("POST", "/montrer/lancer").await;
    assert_eq!((code, texte.contains("déjà en cours")), (409, true));
    recette(true);
    assert_eq!(e.recettes_api("POST", "/montrer/lancer").await.0, 202);
    e.recettes_api("POST", "/montrer/arreter").await;
}

/// Un serveur qui tourne garde sa place ; la recette suivante l'attend, le dit,
/// et part quand il s'arrête.
#[tokio::test]
async fn a_recipe_waits_for_room_and_gives_it_back() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    // Un serveur compte 0,25 cœur, une recette 1.
    e.offrir(1200);
    e.application("1");
    e.ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
        .await;
    e.recettes(json!({
        "montrer": { "commande": "exec node appli.js", "serveur": true },
        "tester": { "commande": "echo fait > temoin" }
    }));
    assert_eq!(e.recettes_api("POST", "/tester/lancer").await.0, 202);
    let raison =
        "En attente d'une place : « serveur » n'a plus que 0,95 cœurs libres, il en faut 1";
    e.attendre_journal("tester", raison).await;
    assert!(!e.travail().join("temoin").exists());
    e.recettes_api("POST", "/montrer/arreter").await;
    // Le fichier est là un peu avant la fin de la recette.
    for _ in 0..200 {
        let finie = e.tableau().await["executions"][1]["etat"] == "reussie";
        if finie {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(e.travail().join("temoin").exists());
    // Sa place est rendue : une autre du même poids tient encore.
    e.ok("a1", "lancer_recette", json!({ "nom": "tester" }))
        .await;
}

#[tokio::test]
async fn in_a_container_without_network_the_page_keeps_its_limits() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let origine = e.origine_des_cartes().await;
    e.ecrire_fichier("web/appli.js", APPLICATION);
    e.ecrire_fichier("web/version.txt", "1");
    e.recettes(json!({
        "montrer": { "commande": "exec node appli.js", "serveur": true, "dossier": "web", "recharge": "main" },
        "tester": { "commande": "echo fait > temoin" }
    }));
    // Dans un conteneur, l'agent ne demande rien : la recette n'a que ses droits.
    let r = e
        .ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
        .await;
    assert!(r.starts_with("« montrer » répond"), "{r}");
    let page = e.page_apercu(&origine, "/").await;
    let csp = page.headers()["content-security-policy"]
        .to_str()
        .unwrap()
        .to_string();
    assert!(csp.starts_with("default-src 'self'"), "{csp}");
    assert!(page.headers().contains_key("connection-allowlist"));
    assert!(page.text().await.unwrap().starts_with("version 1 "));
    e.ok("a1", "lancer_recette", json!({ "nom": "tester" }))
        .await;
    assert!(e.travail().join("temoin").exists());

    let moteur = std::fs::read_to_string(e.bin.path().join("moteur.log")).unwrap();
    let runs: Vec<&str> = moteur
        .lines()
        .filter(|l| l.contains("run ") && l.contains("binome-recettes:"))
        .collect();
    assert_eq!(runs.len(), 2, "{moteur}");
    assert!(runs[0].contains("--network none") && runs[0].contains("-w /projet/web"));
    assert!(runs[0].contains(&format!("/.conteneurs/caches/{}:/root", e.project)));
    assert!(
        runs[1].ends_with("binome-relais nice -n 10 sh -c echo fait > temoin"),
        "{}",
        runs[1]
    );

    // Sans filtre, la page n'a pas de limite de plus.
    e.ok("a1", "arreter_recette", json!({ "nom": "montrer" }))
        .await;
    e.put_project(json!({ "agents": two_agents(), "network": "unlimited" }))
        .await;
    e.ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
        .await;
    let page = e.page_apercu(&origine, "/").await;
    assert_eq!(page.status(), 200);
    assert!(!page.headers().contains_key("content-security-policy"));
}

/// Sans navigateur sur la machine, la photo vient du conteneur de Binome.
#[tokio::test]
async fn the_application_is_photographed_from_a_container() {
    let e = sur_le_pc().await;
    install_engine(e.bin.path(), "podman");
    std::fs::create_dir(e.bin.path().join("image-navigateur")).unwrap();
    e.poser_programme(
        "image-navigateur/chromium",
        r#"#!/bin/sh
for a in "$@"; do case "$a" in --screenshot=*) image="${a#--screenshot=}";; esac; done
echo "$*" > "$image"
echo '[1:1:1222/1.2:INFO:CONSOLE:9] "raté", source: http://apercu-x.localhost:1/a.js (9)' >&2
"#
        .as_bytes(),
    );
    let origine = e.origine_des_cartes().await;
    let origine = origine.rsplit(':').next().unwrap();
    e.application("1");
    e.ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
        .await;
    let texte = e
        .ok(
            "a1",
            "capturer_apercu",
            json!({ "taille": "telephone", "attendre": 0 }),
        )
        .await;
    assert_eq!(texte, "/ en 390×844. Console :\nraté (/a.js:9)");
    let (code, args) = e.recettes_api("POST", "/montrer/capture?taille=pc").await;
    assert_eq!(code, 200, "{args}");
    for voulu in [
        " --screenshot=/tmp/apercu.png ",
        " --proxy-server=http://127.0.0.1:3128 http://apercu-",
    ] {
        assert!(args.contains(voulu), "{voulu} : {args}");
    }
    assert!(!args.contains("resolver"), "le proxy filtre : {args}");
    let runs = e.engine_calls_starting("podman run ");
    let relais = format!(",{origine}=/run/binome/p{origine}.sock ");
    assert!(runs.iter().all(|r| r.contains(&relais)), "{runs:?}");
}

#[tokio::test]
async fn an_agent_sees_the_application() {
    let e = sur_le_pc().await;
    let sans = e.fails("a1", "capturer_apercu", json!({})).await;
    assert!(
        sans.contains("lance d'abord la recette « montrer »"),
        "{sans}"
    );
    e.application("1");
    e.ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
        .await;
    let sans = e.fails("a1", "capturer_apercu", json!({})).await;
    assert!(
        sans.contains("Aucun navigateur") && sans.contains("demander_avis"),
        "{sans}"
    );
    let (code, texte) = e.recettes_api("POST", "/montrer/capture?taille=pc").await;
    assert_eq!((code, texte.contains("Aucun navigateur")), (409, true));
    assert!(!texte.contains("demander_avis"), "{texte}");
    // Le « navigateur » écrit ses arguments dans l'image, et une erreur.
    let faux = e.bin.path().join("chromium");
    std::fs::write(
        &faux,
        r#"#!/bin/sh
for a in "$@"; do case "$a" in --screenshot=*) image="${a#--screenshot=}";; esac; done
echo "$*" > "$image"
echo '[1:1:1222/1.2:INFO:CONSOLE:9] "Uncaught Error: cassé", source: http://apercu-x.localhost:1/a.js (9)' >&2
"#,
    )
    .unwrap();
    std::fs::set_permissions(&faux, std::fs::Permissions::from_mode(0o755)).unwrap();
    let sans = e.fails("a1", "capturer_apercu", json!({})).await;
    assert!(sans.contains("origine des cartes"), "{sans}");
    e.origine_des_cartes().await;
    let r = e
        .rpc(
            "a1",
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
                "name": "capturer_apercu",
                "arguments": { "chemin": "/a?b", "taille": "telephone", "attendre": 1.5 }
            }}),
        )
        .await;
    let contenu = &r["result"]["content"];
    assert_eq!(
        contenu[0]["text"],
        "/a?b en 390×844. Console :\nUncaught Error: cassé (/a.js:9)"
    );
    assert_eq!(contenu[1]["type"], "image");
    assert_eq!(contenu[1]["mimeType"], "image/png");
    use base64::Engine as _;
    let image = base64::engine::general_purpose::STANDARD
        .decode(contenu[1]["data"].as_str().unwrap())
        .unwrap();
    let args = String::from_utf8(image).unwrap();
    assert!(args.contains("--window-size=390,844"), "{args}");
    assert!(args.contains("--virtual-time-budget=1500"), "{args}");
    assert!(
        args.contains(" http://apercu-") && args.trim_end().ends_with("/a?b"),
        "{args}"
    );
    // L'humain prend la même image pour la joindre à son avis.
    let (code, args) = e
        .recettes_api("POST", "/montrer/capture?taille=tablette")
        .await;
    assert_eq!(code, 200, "{args}");
    assert!(args.contains("--window-size=820,1180"), "{args}");
    let (code, texte) = e.recettes_api("POST", "/montrer/capture?taille=x").await;
    assert_eq!((code, texte.contains("tablette")), (409, true), "{texte}");
    // Une version qui démarre encore ne change rien ; une version en échec se dit.
    let capture = || async {
        let r = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": { "name": "capturer_apercu", "arguments": {} } });
        let r = e.rpc("a1", r).await;
        r["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string()
    };
    e.ecrire_fichier("version.txt", "lente");
    e.attendre_lente().await;
    let texte = capture().await;
    assert!(!texte.contains("Attention"), "{texte}");
    e.ecrire_fichier("version.txt", "casse");
    e.attendre_execution("échec", etat("echouee")).await;
    let texte = capture().await;
    assert!(
        texte.contains("la dernière version ne démarre pas"),
        "{texte}"
    );
    for faux in [
        json!({ "taille": "montre" }),
        json!({ "chemin": "http://x" }),
    ] {
        e.fails("a1", "capturer_apercu", faux).await;
    }
}

#[tokio::test]
async fn a_recipe_has_the_network_of_who_launches_it() {
    let (modele, url) = faux_modeles().await;
    let e = env_container_with_servers(
        two_agents(),
        vec![LocalServerSpec {
            id: "local",
            name: "Local",
            base_url: url,
            key_file: None,
        }],
    )
    .await;
    e.ecrire_fichier(
        "appel.js",
        r#"const s = require("net").connect(process.env.BINOME_PROXY_SOCKET);
s.write("CONNECT exemple.invalid:443 HTTP/1.1\r\nhost: exemple.invalid:443\r\n\r\n");
s.on("data", (d) => { console.log(String(d).split("\r\n")[0]); s.end(); });"#,
    );
    let appeler = |port: Option<u16>| {
        e.recettes(json!({
            "appeler": { "commande": "node appel.js" },
            "servir": { "commande": "node appel.js; exit 1", "serveur": true, "port": port, "recharge": "main" }
        }));
    };
    appeler(Some(modele));
    let mut agents = two_agents();
    agents[0]["network"] = json!("unlimited");
    e.put_project(json!({ "agents": agents, "networkAllow": ["exemple.invalid"] }))
        .await;

    // L'humain : les réglages du projet. La liste blanche laisse passer.
    e.recettes_api("POST", "/appeler/lancer").await;
    e.attendre_execution("finie", etat("reussie")).await;
    let journal = e.recettes_api("GET", "/appeler/journal").await.1;
    assert!(journal.contains("HTTP/1.1 502"), "{journal}");
    // Les modèles locaux se joignent ; le moteur, non.
    let relais = env_value(&e.last_run(), "BINOME_RELAIS").unwrap();
    let moteur = e.host.rsplit(':').next().unwrap();
    assert!(relais.contains(&format!("{modele}=")), "{relais}");
    assert!(!relais.contains(&format!("{moteur}=")), "{relais}");

    // Le port de l'application n'est pas relayé vers le PC.
    e.ok("a2", "lancer_recette", json!({ "nom": "servir" }))
        .await;
    let relais = env_value(&e.last_run(), "BINOME_RELAIS").unwrap();
    assert!(!relais.contains(&format!("{modele}=")), "{relais}");

    // Un agent : les siens.
    e.ok("a1", "lancer_recette", json!({ "nom": "appeler" }))
        .await;
    assert!(!e.last_run().contains(&"none".to_string()));
}

#[tokio::test]
async fn an_agent_waits_for_the_version_that_replaces_the_one_it_launched() {
    let e = sur_le_pc().await;
    e.application("lente");
    let lancer = e.ok("a1", "lancer_recette", json!({ "nom": "montrer" }));
    let corriger = async {
        e.attendre_lente().await;
        e.ecrire_fichier("version.txt", "2");
    };
    let (r, ()) = tokio::join!(lancer, corriger);
    assert!(r.starts_with("« montrer » répond"), "{r}");
    // Un arrêt voulu n'attend personne.
    e.ok("a1", "arreter_recette", json!({ "nom": "montrer" }))
        .await;
    e.ecrire_fichier("version.txt", "lente");
    let lancer = e.ok("a1", "lancer_recette", json!({ "nom": "montrer" }));
    let arreter = async {
        e.attendre_execution("elle démarre", etat("en-cours")).await;
        e.recettes_api("POST", "/montrer/arreter").await;
    };
    let (r, ()) = tokio::join!(lancer, arreter);
    assert!(!r.contains("répond"), "{r}");
}

impl Env {
    pub(super) async fn recettes_json(
        &self,
        methode: &str,
        reste: &str,
        corps: Value,
    ) -> (u16, String) {
        let url = format!(
            "http://{}/api/projects/{}/recettes{reste}",
            self.host, self.project
        );
        let r = http()
            .request(methode.parse().unwrap(), url)
            .header("x-binome-token", TOKEN)
            .json(&corps)
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }
}

#[tokio::test]
async fn the_human_can_point_at_the_application() {
    let e = env(two_agents()).await;
    let t = e.tableau().await;
    assert_eq!(t["applications"], json!([]), "rien encore");
    // L'application est dans un sous-dossier : Binome la trouve.
    e.ecrire_fichier("site/index.html", "<h1>Bonjour</h1>");
    e.ecrire_fichier("Cargo.toml", "[package]\nname = \"x\"\n");
    let t = e.tableau().await;
    assert_eq!(
        t["applications"],
        json!([{ "dossier": "site", "commande": "python3 -m http.server $PORT --bind 127.0.0.1" }])
    );
    let (code, texte) = e
        .recettes_json("POST", "/proposer", json!({ "dossier": "ailleurs" }))
        .await;
    assert_eq!(code, 409);
    assert!(texte.contains("Aucune application reconnue"), "{texte}");
    let site = json!({ "dossier": "site" });
    let r = e.recettes_json("POST", "/proposer", site.clone()).await;
    assert_eq!(r.0, 204, "{}", r.1);
    let t = e.tableau().await;
    assert_eq!(t["recettes"]["montrer"]["dossier"], "site");
    assert_eq!(t["recettes"]["montrer"]["serveur"], true);
    assert_eq!(t["recettes"]["tester"]["commande"], "cargo test");
    assert_eq!(t["applications"], json!([]), "il n'y a plus rien à choisir");
    let r = e.recettes_json("POST", "/proposer", site).await;
    assert_eq!((r.0, r.1.contains("existe déjà")), (409, true));

    // Ou l'humain donne sa commande ; le reste du fichier ne change pas.
    let commande = json!({ "commande": " node a.js ", "dossier": "/api/", "port": 3000 });
    assert_eq!(e.recettes_json("PUT", "/montrer", commande).await.0, 204);
    let t = e.tableau().await;
    assert_eq!(
        t["recettes"]["montrer"],
        json!({ "commande": "node a.js", "description": "Sert les pages du dossier.",
            "dossier": "api", "serveur": true, "port": 3000 })
    );
    assert!(t["recettes"]["tester"].is_object());
    for (corps, attendu) in [
        (json!({ "commande": " " }), "commande de 1 à"),
        (
            json!({ "commande": "x", "dossier": "../dehors" }),
            "rester dans le dossier",
        ),
    ] {
        let r = e.recettes_json("PUT", "/montrer", corps).await;
        assert_eq!((r.0, r.1.contains(attendu)), (409, true), "{}", r.1);
    }
    assert_eq!(e.tableau().await["recettes"], t["recettes"]);
    // Un fichier illisible n'est jamais remplacé.
    e.ecrire_fichier(".binome/recettes.json", "{");
    let corps = json!({ "commande": "x" });
    assert_eq!(e.recettes_json("PUT", "/montrer", corps).await.0, 409);
    assert_eq!(
        std::fs::read_to_string(e.travail().join(".binome/recettes.json")).unwrap(),
        "{"
    );
    assert_eq!(e.tableau().await["applications"], json!([]));
}

#[tokio::test]
async fn a_port_taken_by_another_program_is_not_shown() {
    let e = sur_le_pc().await;
    let autre = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = autre.local_addr().unwrap().port();
    e.recettes(json!({ "montrer": {
        "commande": "touch parti; sleep 300", "serveur": true, "port": port, "recharge": "main"
    }}));
    let r = e
        .ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
        .await;
    assert!(r.contains(&format!("Le port {port} est déjà pris")), "{r}");
    assert!(!e.travail().join("parti").exists());
}

#[tokio::test]
async fn an_agent_asks_for_an_opinion_and_the_human_answers_in_the_card() {
    let e = sur_le_pc().await;
    let sans = e.fails("a2", "demander_avis", json!({})).await;
    assert!(
        sans.contains("lance d'abord la recette « montrer »"),
        "{sans}"
    );
    e.application("1");
    let mut c = e.join("Maître").await;
    // Un avis sur ce qui n'a jamais tourné ne dit rien à personne.
    c.send(json!({ "type": "avis", "recette": "montrer", "choix": "bon" }))
        .await;
    assert_eq!(e.recettes_api("POST", "/montrer/lancer").await.0, 202);
    let x = e.attendre_execution("prête", etat("prete")).await;
    assert_eq!(x["avis"], Value::Null);
    assert_eq!(x["interlocuteur"]["nom"], "Assistant", "l'agent par défaut");

    let trop = "é".repeat(501);
    let trop = e
        .fails("a2", "demander_avis", json!({ "question": trop }))
        .await;
    assert_eq!(trop, "« question » a 500 caractères au plus.");
    let juste = json!({ "question": "é".repeat(500), "recette": "inconnue" });
    let juste = e.fails("a2", "demander_avis", juste).await;
    assert!(
        juste.starts_with("Aucune application ne répond"),
        "500 caractères passent : {juste}"
    );
    let question = json!({ "question": " Le bouton est-il assez grand ? " });
    let r = e.ok("a2", "demander_avis", question).await;
    assert!(r.starts_with("Une carte Aperçu a été posée"), "{r}");
    let x = e
        .attendre_execution("avis demandé", |x| !x["avis"].is_null())
        .await;
    assert_eq!(x["avis"], "Le bouton est-il assez grand ?");
    assert_eq!(
        x["interlocuteur"],
        json!({ "id": "a2", "nom": "Critique", "harness": "opencode" }),
        "celui qui demande"
    );
    // La carte est là : une seconde demande n'en pose pas d'autre.
    let r = e.ok("a2", "demander_avis", json!({})).await;
    assert!(r.starts_with("L'avis est demandé"), "{r}");
    let h = e.quiet().await;
    assert_eq!(
        texts(&h, "Binome"),
        [
            "Critique demande ton avis sur l'aperçu. Le bouton est-il assez grand ?",
            "Critique demande ton avis sur l'aperçu."
        ]
    );

    c.send(
        json!({ "type": "avis", "recette": "montrer", "choix": "changer", "texte": "Plus grand." }),
    )
    .await;
    e.wait_history("l'agent a l'avis", |h| {
        texts(h, "Critique")
            .iter()
            .any(|t| t.contains("Plus grand."))
    })
    .await;
    let h = e.quiet().await;
    assert_eq!(
        texts(&h, "Maître"),
        ["@Critique Mon avis sur l'aperçu : à changer.\n\nPlus grand."]
    );
    assert!(texts(&h, "Assistant").is_empty(), "lui n'a rien reçu");
    let x = e.tableau().await["executions"][0].clone();
    assert_eq!(x["avis"], Value::Null, "la demande est réglée");
    // Arrêter l'application règle aussi la demande.
    e.ok("a2", "demander_avis", json!({})).await;
    e.recettes_api("POST", "/montrer/arreter").await;
    assert_eq!(e.tableau().await["executions"][0]["avis"], Value::Null);
}
