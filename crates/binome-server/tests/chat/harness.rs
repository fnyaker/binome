//! Installer un harness et s'y connecter depuis les réglages
//! (`docs/harness-serveur.md` § 4). npm, node et les harness installés sont
//! ceux de `web/e2e/harnais` : rien ne sort du PC, aucun compte n'est vrai.

use binome_store::acces::Appareil;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use super::securite::emergency;
use super::*;

const NOM: &str = "pc.exemple.ts.net";

async fn serveur() -> Env {
    serveur_avec(|_| {}).await
}

async fn serveur_avec(prepare: impl FnOnce(&Store)) -> Env {
    let e = env_with(vec![], prepare).await;
    for (nom, script) in [
        ("npm", include_str!("../../../../web/e2e/harnais/npm")),
        ("node", include_str!("../../../../web/e2e/harnais/node")),
        (
            "faux-compte",
            include_str!("../../../../web/e2e/harnais/faux-compte"),
        ),
    ] {
        let f = e.bin.path().join(nom);
        std::fs::write(&f, script).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::fs::create_dir(e.home.path().join(".faux-npm")).unwrap();
    e
}

fn taille(voie: &str) -> Value {
    json!({ "voie": voie, "cols": 80, "rows": 24 })
}

impl Env {
    fn dire_a_npm(&self, quoi: &str, oui: bool) {
        let f = self.home.path().join(".faux-npm").join(quoi);
        if oui {
            std::fs::write(f, "").unwrap();
        } else {
            std::fs::remove_file(f).unwrap();
        }
    }

    fn lignes_de(&self, quoi: &str) -> Vec<String> {
        let lu = std::fs::read_to_string(self.home.path().join(".faux-npm").join(quoi));
        lu.unwrap_or_default().lines().map(String::from).collect()
    }

    async fn harness(&self, methode: &str, reste: &str, corps: Value) -> (u16, String) {
        let r = http()
            .request(
                methode.parse().unwrap(),
                format!("http://{}/api/harnesses/{reste}", self.host),
            )
            .header("x-binome-token", TOKEN)
            .json(&corps)
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    async fn installer(&self, id: &str) -> (u16, String) {
        self.harness("POST", &format!("{id}/installation"), json!(null))
            .await
    }

    async fn vu(&self, id: &str) -> Value {
        let (code, texte) = self.harness("GET", "catalogue", json!(null)).await;
        assert_eq!(code, 200, "{texte}");
        let v: Value = serde_json::from_str(&texte).unwrap();
        assert_eq!(v["refus"], Value::Null);
        let tous = v["harness"].as_array().unwrap().clone();
        assert_eq!(tous.len(), binome_agents::CATALOG.len());
        tous.into_iter().find(|h| h["id"] == id).unwrap()
    }

    /// Attend que `ok` soit vrai de ce harness.
    async fn harness_quand(&self, id: &str, quoi: &str, ok: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..400 {
            let v = self.vu(id).await;
            if ok(&v) {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("{quoi} : {}", self.vu(id).await);
    }

    async fn installe(&self, id: &str) -> Value {
        assert_eq!(self.installer(id).await.0, 202);
        let calme = |v: &Value| v["installe"] == true && v["lecture"] == false;
        self.harness_quand(id, "installé", |v| calme(v) && v["version"].is_string())
            .await
    }

    /// L'état de la connexion ACP de ce harness.
    async fn acp(&self, id: &str) -> Value {
        let (_, texte) = self.harness("GET", "../harnesses", json!(null)).await;
        let v: Value = serde_json::from_str(&texte).unwrap();
        let tous = v["harnesses"].as_array().unwrap();
        let sien = tous.iter().find(|h| h["id"] == id);
        sien.map_or(Value::Null, |h| h["status"].clone())
    }

    async fn page_connexion(&self, id: &str) -> Page {
        let url = format!(
            "ws://{}/ws/harnesses/{id}/connexion?token={TOKEN}",
            self.host
        );
        Page {
            ws: connect_async(url).await.unwrap().0,
            texte: String::new(),
            terminal: json!("rien"),
        }
    }
}

/// Une page devant le terminal d'une connexion.
struct Page {
    ws: Ws,
    texte: String,
    terminal: Value,
}

impl Page {
    async fn attendre(&mut self, quoi: &str, ok: impl Fn(&Page) -> bool) {
        while !ok(self) {
            let m = tokio::time::timeout(Duration::from_secs(15), self.ws.next()).await;
            match m.unwrap_or_else(|_| panic!("{quoi} : {} {}", self.terminal, self.texte)) {
                Some(Ok(Message::Binary(b))) => self.texte += &String::from_utf8_lossy(&b),
                Some(Ok(Message::Text(t))) => {
                    let v: Value = serde_json::from_str(&t).unwrap();
                    match v["t"].as_str().unwrap() {
                        "etat" => self.terminal = v["terminal"].clone(),
                        "rejoue" => self.texte.clear(),
                        _ => {}
                    }
                }
                Some(Ok(_)) => {}
                fin => panic!("{quoi} : {fin:?}"),
            }
        }
    }

    async fn lire(&mut self, mot: &str) {
        self.attendre(mot, |p| p.texte.contains(mot)).await;
    }

    async fn taper(&mut self, texte: &str) {
        let octets = texte.as_bytes().to_vec();
        self.ws.send(Message::Binary(octets.into())).await.unwrap();
    }
}

#[tokio::test]
async fn an_installation_is_followed_and_the_harness_is_found_alone() {
    let e = serveur().await;
    e.memory_vault();
    let secret = json!({ "name": "REGISTRE", "value": "registre.exemple" });
    assert_eq!(e.secrets(reqwest::Method::PUT, secret).await.0, 200);

    let avant = e.vu("grok").await;
    let attendu = json!({
        "id": "grok", "nom": "Grok Build", "editeur": "xAI", "installe": false,
        "version": null, "aInstaller": "1.0.116", "source": "@xai-official/grok",
        "installation": null, "echec": null, "masqueePar": null, "compte": null,
        "lecture": false, "connexion": false, "note": null, "avis": null, "prudence": false,
        "abonnement": null, "voies": avant["voies"],
    });
    assert_eq!(avant, attendu);
    assert_eq!(avant["voies"][0]["nom"], "Compte xAI");
    assert_eq!(avant["voies"][0]["retour"], Value::Null);
    let goose = e.vu("goose").await;
    let retour = goose["voies"][0]["retour"].as_str().unwrap();
    assert!(retour.contains("ssh -L"), "{retour}");
    let conditions = goose["abonnement"].as_str().unwrap();
    assert!(conditions.contains("fournisseur"), "{conditions}");
    assert_eq!(avant["voies"][0]["parcours"], "codeSurLaPage");
    for id in ["gemini", "claude-code"] {
        assert_eq!(e.vu(id).await["prudence"], true);
    }
    let avis = e.vu("gemini").await["avis"].to_string();
    assert!(avis.contains("18 juin 2026"), "{avis}");
    assert_eq!(e.vu("cursor").await["source"], "https://cursor.com/install");

    e.dire_a_npm("lent", true);
    assert_eq!(e.installer("grok").await.0, 202);
    let ligne = |v: &Value| {
        v["installation"]["lignes"]
            .as_array()
            .is_some_and(|l| l.len() == 2)
    };
    let v = e.harness_quand("grok", "ses lignes", ligne).await;
    assert_eq!(
        v["installation"],
        json!({ "commencee": true, "lignes": [
            "npm http fetch GET 200 https://[secret REGISTRE]/grok",
            "npm info reify @xai-official/grok dans ~/.npm-global",
        ] })
    );
    let (code, deux) = e.installer("grok").await;
    assert_eq!(
        (code, deux.contains("déjà en cours")),
        (409, true),
        "{deux}"
    );
    // Une autre attend son tour, et s'annule sans avoir rien lancé.
    assert_eq!(e.installer("codex").await.0, 202);
    let v = e.vu("codex").await;
    assert_eq!(
        v["installation"],
        json!({ "commencee": false, "lignes": [] })
    );
    let annuler = e.harness("DELETE", "codex/installation", json!(null));
    assert_eq!(annuler.await.0, 204);
    let v = e
        .harness_quand("codex", "annulée", |v| v["installation"].is_null())
        .await;
    assert_eq!(v["echec"]["annulee"], true);
    assert_eq!(e.lignes_de("appels").len(), 1);

    e.dire_a_npm("lent", false);
    let v = e
        .harness_quand("grok", "installé", |v| v["compte"] == "nonConnecte")
        .await;
    assert_eq!((&v["installe"], &v["echec"]), (&json!(true), &json!(null)));
    e.harness_quand("grok", "détecté", |v| v["version"] == "1.0.116")
        .await;
    for _ in 0..200 {
        if e.acp("grok").await["state"] == "ready" {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("grok ne se connecte pas seul : {}", e.acp("grok").await);
}

#[tokio::test]
async fn a_failure_says_what_to_do_until_the_next_try() {
    let e = serveur().await;
    e.dire_a_npm("casse", true);
    assert_eq!(e.installer("kilo").await.0, 202);
    let v = e
        .harness_quand("kilo", "échec", |v| v["echec"].is_object())
        .await;
    let echec = &v["echec"];
    assert_eq!(echec["annulee"], false);
    assert_eq!(echec["quoi"], "Le téléchargement a échoué.");
    assert!(echec["remede"].as_str().unwrap().contains("HTTPS"));
    assert_eq!(echec["lignes"].as_array().unwrap().len(), 4);
    assert_eq!(
        (&v["installe"], &v["installation"]),
        (&json!(false), &json!(null))
    );
    // L'essai suivant repart d'une page blanche.
    e.dire_a_npm("casse", false);
    e.dire_a_npm("lent", true);
    assert_eq!(e.installer("kilo").await.0, 202);
    assert_eq!(e.vu("kilo").await["echec"], Value::Null);
    e.dire_a_npm("lent", false);
    e.harness_quand("kilo", "installé", |v| v["installe"] == true)
        .await;
    for (methode, reste) in [
        ("POST", "installation"),
        ("DELETE", "installation"),
        ("POST", "connexion"),
        ("DELETE", "connexion"),
    ] {
        let route = format!("autre/{reste}");
        let (code, _) = e.harness(methode, &route, taille("x")).await;
        assert_eq!(code, 404, "{methode} {reste}");
    }
}

/// Une commande d'état peut charger 200 Mo : regarder l'écran n'en lance pas.
#[tokio::test]
async fn looking_at_the_screen_does_not_ask_the_harness_again() {
    let e = serveur().await;
    // Un harness jamais regardé, lui, se demande.
    let kilo = e.home.path().join(".npm-global/bin/kilo");
    std::fs::create_dir_all(kilo.parent().unwrap()).unwrap();
    let faux = include_str!("../../../../web/e2e/harnais/faux-compte");
    std::fs::write(&kilo, format!("#!/bin/sh\nnom=kilo version=7.0.0\n{faux}")).unwrap();
    std::fs::set_permissions(&kilo, std::fs::Permissions::from_mode(0o755)).unwrap();
    e.harness_quand("kilo", "regardé", |v| v["compte"] == "nonConnecte")
        .await;
    std::fs::remove_file(kilo).unwrap();
    std::fs::remove_file(e.home.path().join(".faux-npm/etats")).unwrap();
    e.installe("codex").await;
    assert_eq!(e.lignes_de("etats"), ["codex"]);
    for _ in 0..5 {
        assert_eq!(e.vu("codex").await["compte"], "nonConnecte");
    }
    assert_eq!(e.lignes_de("etats").len(), 1);
    // « Relancer la détection » le demande, une fois.
    assert_eq!(e.harness("POST", "scan", json!(null)).await.0, 202);
    e.harness_quand("codex", "relu", |v| v["lecture"] == false)
        .await;
    assert_eq!(e.lignes_de("etats").len(), 2);
    // Un harness qui ne dit rien : sa session d'essai le dit.
    e.installe("copilot").await;
    e.harness_quand("copilot", "par ACP", |v| v["compte"] == "nonConnecte")
        .await;
}

#[tokio::test]
async fn one_logs_in_through_the_real_flow_in_a_terminal() {
    let e = serveur().await;
    let (code, absent) = e
        .harness("POST", "codex/connexion", taille("chatgpt"))
        .await;
    assert_eq!(
        (code, absent.contains("~/.npm-global")),
        (409, true),
        "{absent}"
    );
    e.installe("codex").await;
    let mut page = e.page_connexion("codex").await;
    page.attendre("rien d'ouvert", |p| p.terminal.is_null())
        .await;
    let (code, non) = e.harness("POST", "codex/connexion", taille("autre")).await;
    assert_eq!((code, non.contains("n'existe pas")), (409, true), "{non}");
    let ouvrir = async || {
        e.harness("POST", "codex/connexion", taille("chatgpt"))
            .await
    };
    assert_eq!(ouvrir().await.0, 204);
    page.lire("WXYZ-1234").await;
    assert!(page.texte.contains("https://auth.exemple/activate"));
    assert!(!page.texte.contains("BINOME_"), "{}", page.texte);
    assert_eq!(page.terminal["nom"], "Connexion de Codex");
    assert_eq!(e.vu("codex").await["connexion"], true);
    let (code, deux) = ouvrir().await;
    assert_eq!((code, deux.contains("déjà ouverte")), (409, true), "{deux}");
    let (code, non) = e.installer("codex").await;
    assert_eq!((code, non.contains("fermer d'abord")), (409, true), "{non}");

    // Rechargée, la page retrouve la même connexion.
    drop(page);
    let mut page = e.page_connexion("codex").await;
    page.lire("WXYZ-1234").await;
    e.dire_a_npm("accepte", true);
    // Connecté : l'état change seul, et le terminal s'oublie.
    page.attendre("oublié", |p| p.terminal.is_null()).await;
    let v = e.vu("codex").await;
    assert_eq!(
        (&v["compte"], &v["connexion"]),
        (&json!("connecte"), &json!(false))
    );

    // Déjà connecté, le terminal d'après reste à lire ; un code faux se voit.
    e.dire_a_npm("colle", true);
    assert_eq!(ouvrir().await.0, 204);
    page.lire("Paste the code here").await;
    page.taper("faux\n").await;
    page.lire("Invalid code.").await;
    page.attendre("fini", |p| p.terminal["phase"] == "fini")
        .await;
    assert_eq!(page.terminal["code"], 1);
    e.harness_quand("codex", "relu", |v| v["lecture"] == false)
        .await;
    e.page_connexion("codex").await.lire("Invalid code.").await;
    let fermer = e.harness("DELETE", "codex/connexion", json!(null));
    assert_eq!(fermer.await.0, 204);
    page.attendre("fermé", |p| p.terminal.is_null()).await;
    // Rien de ce qui s'est tapé ou affiché n'est allé sur le disque.
    let ecrit = std::process::Command::new("grep")
        .args(["-rlE", "WXYZ-1234|Invalid code"])
        .arg(e.data.path())
        .output()
        .unwrap();
    assert!(ecrit.stdout.is_empty(), "{ecrit:?}");
}

#[tokio::test]
async fn a_login_through_files_is_seen_before_the_program_ends() {
    let e = serveur().await;
    e.installe("grok").await;
    let ouvrir = e.harness("POST", "grok/connexion", taille("xai"));
    assert_eq!(ouvrir.await.0, 204);
    let mut page = e.page_connexion("grok").await;
    page.lire("WXYZ-1234").await;
    let compte = e.home.path().join(".grok/auth.json");
    std::fs::create_dir_all(compte.parent().unwrap()).unwrap();
    std::fs::write(compte, "un compte tout à fait faux").unwrap();
    let v = e
        .harness_quand("grok", "connecté", |v| v["compte"] == "connecte")
        .await;
    assert_eq!(v["connexion"], true, "le terminal reste ouvert");
}

#[tokio::test]
async fn the_emergency_stop_ends_installations_and_logins() {
    let e = serveur().await;
    e.installe("grok").await;
    let ouvrir = e.harness("POST", "grok/connexion", taille("xai"));
    assert_eq!(ouvrir.await.0, 204);
    let mut page = e.page_connexion("grok").await;
    page.lire("WXYZ-1234").await;
    e.dire_a_npm("lent", true);
    assert_eq!(e.installer("kilo").await.0, 202);
    e.harness_quand("kilo", "commencée", |v| {
        v["installation"]["lignes"][0].is_string()
    })
    .await;
    // Celui d'un projet ne les regarde pas.
    emergency(&e, json!({ "project": e.project })).await;
    assert_eq!(e.vu("grok").await["connexion"], true);
    assert!(e.vu("kilo").await["installation"].is_object());
    emergency(&e, json!({})).await;
    page.attendre("finie", |p| p.terminal["phase"] == "fini")
        .await;
    let v = e
        .harness_quand("kilo", "annulée", |v| v["installation"].is_null())
        .await;
    assert_eq!(v["echec"]["annulee"], true);
}

#[tokio::test]
async fn a_device_acts_only_if_it_is_the_owner_until_it_is_revoked() {
    let e = serveur_avec(|store| {
        let mut sien = Appareil::nouveau("1", "Téléphone", "sien", "2026-12-28T00:00:00Z");
        sien.proprietaire = true;
        let mut autre = Appareil::nouveau("2", "Tablette", "autre", "2026-12-28T00:00:00Z");
        autre.terminal = true;
        store.garder_appareils(&[sien, autre]).unwrap();
    })
    .await;
    let outil = e.bin.path().join("tailscale");
    let dit = r#"{"BackendState":"Running","Self":{"DNSName":"pc.exemple.ts.net."}}"#;
    std::fs::write(&outil, format!("#!/bin/sh\necho '{dit}'\n")).unwrap();
    std::fs::set_permissions(&outil, std::fs::Permissions::from_mode(0o755)).unwrap();
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    tokio::spawn(binome_server::serve_cards(l, e.state.clone()));
    let acces = json!({ "actif": true, "mode": "tailscale", "nom": NOM, "apercus": 0 });
    let ouvrir = async || {
        let r = http()
            .put(format!("http://{}/api/acces", e.host))
            .header("x-binome-token", TOKEN)
            .json(&acces);
        let v: Value = r.send().await.unwrap().json().await.unwrap();
        v["adresse"].is_string()
    };
    for _ in 0..100 {
        if ouvrir().await {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let port = e.host.rsplit(':').next().unwrap();
    let nom = format!("{NOM}:{port}");
    let depuis = async |jeton: &str, methode: &str, reste: &str, corps: Value| {
        let r = http()
            .request(
                methode.parse().unwrap(),
                format!("http://{}/api/harnesses/{reste}", e.host),
            )
            .header("host", &nom)
            .header("x-forwarded-for", "100.64.0.9")
            .header("x-binome-token", jeton)
            .json(&corps);
        let r = r.send().await.unwrap();
        let code = r.status().as_u16();
        let texte = r.text().await.unwrap();
        (code, serde_json::from_str(&texte).unwrap_or(json!(texte)))
    };
    let joindre = async |jeton: &str| {
        let url = format!("ws://{}/ws/harnesses/grok/connexion?token={jeton}", e.host);
        let mut r = url.into_client_request().unwrap();
        r.headers_mut().insert("host", nom.parse().unwrap());
        let origine = format!("https://{nom}").parse().unwrap();
        r.headers_mut().insert("origin", origine);
        connect_async(r).await.map(|(ws, _)| ws)
    };
    e.dire_a_npm("casse", true);
    let rien = || json!(null);
    assert_eq!(
        depuis("sien", "POST", "grok/installation", rien()).await.0,
        202
    );
    e.harness_quand("grok", "échec", |v| v["echec"].is_object())
        .await;

    // Un autre appareil, même avec le droit d'ouvrir un terminal, regarde.
    let (code, v) = depuis("autre", "GET", "catalogue", rien()).await;
    assert_eq!(code, 200);
    let refus = v["refus"].as_str().unwrap();
    assert!(refus.contains("propriétaire"), "{refus}");
    assert!(
        v["harness"]
            .as_array()
            .unwrap()
            .iter()
            .all(|h| h["echec"].is_null())
    );
    for (methode, reste) in [
        ("POST", "grok/installation"),
        ("DELETE", "grok/installation"),
        ("POST", "grok/connexion"),
        ("DELETE", "grok/connexion"),
    ] {
        let (code, dit) = depuis("autre", methode, reste, taille("xai")).await;
        assert_eq!(
            (code, dit.as_str()),
            (403, Some(refus)),
            "{methode} {reste}"
        );
    }
    assert!(joindre("autre").await.is_err());
    let (_, v) = depuis("sien", "GET", "catalogue", rien()).await;
    assert_eq!(v["refus"], Value::Null);

    // Révoqué, l'appareil perd la page ; la connexion, elle, continue.
    e.dire_a_npm("casse", false);
    e.installe("grok").await;
    let (code, _) = depuis("sien", "POST", "grok/connexion", taille("xai")).await;
    assert_eq!(code, 204);
    let mut ws = joindre("sien").await.unwrap();
    assert!(matches!(next(&mut ws).await, Message::Text(_)));
    let r = http()
        .delete(format!("http://{}/api/acces/appareils/1", e.host))
        .header("x-binome-token", TOKEN);
    assert_eq!(r.send().await.unwrap().status(), 200);
    let coupee = async {
        while let Some(Ok(m)) = ws.next().await {
            if matches!(m, Message::Close(_)) {
                return;
            }
        }
    };
    let coupee = tokio::time::timeout(Duration::from_secs(10), coupee).await;
    assert!(coupee.is_ok(), "sa page se ferme");
    assert!(joindre("sien").await.is_err());
    assert_eq!(e.vu("grok").await["connexion"], true);
}
