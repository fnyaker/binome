//! L'accès depuis un autre appareil (chantier 24a, `docs/acces-distant.md`) :
//! fermé par défaut, un jeton par appareil associé, ce qu'un appareil ne peut
//! pas faire, la révocation, les cartes et les aperçus, le certificat local.
//! `tailscale` est un script.

use std::sync::atomic::{AtomicU32, Ordering};

use binome_store::acces::{AccesDistant, Mode};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use super::fichiers::json_de;
use super::recettes::{etat, sur_le_pc};
use super::*;

pub(super) const NOM: &str = "pc.exemple.ts.net";

const TAILSCALE: &str = r#"#!/bin/sh
d=$(dirname "$0")
echo "$*" >> "$d/tailscale.log"
case "$1" in
  status) echo '{"BackendState":"Running","Self":{"DNSName":"pc.exemple.ts.net."}}' ;;
  serve) [ "$2" != --bg ] || while [ -e "$d/lent" ]; do sleep 0.02; done
    [ ! -e "$d/refus" ] || { echo "HTTPS n'est pas permis" >&2; exit 1; } ;;
esac
"#;

/// Des ports qui se suivent, comme en vrai : les aperçus prennent les deux
/// d'après les cartes. Entre les ports des applications (`PORTS` dans
/// `chat/recettes.rs`) et ceux où pioche le système ; chaque test a les siens,
/// car ceux des aperçus restent libres jusqu'à l'ouverture de l'accès.
async fn cartes_et_suivants() -> TcpListener {
    static RANG: AtomicU32 = AtomicU32::new(0);
    for _ in 0..200 {
        let rang = std::process::id().wrapping_mul(97) + RANG.fetch_add(1, Ordering::Relaxed);
        let port = 30_000 + (rang % 900) as u16 * 3;
        let mut libres = Vec::new();
        for p in port..port + 3 {
            libres.extend(TcpListener::bind(("127.0.0.1", p)).await);
        }
        if libres.len() == 3 {
            return libres.swap_remove(0);
        }
    }
    panic!("aucun port libre");
}

/// Le PC vu d'un autre appareil, à travers Tailscale Serve.
pub(super) struct Loin {
    pub(super) e: Env,
    pub(super) port: u16,
    cartes: u16,
}

pub(super) async fn loin() -> Loin {
    let e = sur_le_pc().await;
    let outil = e.bin.path().join("tailscale");
    std::fs::write(&outil, TAILSCALE).unwrap();
    std::fs::set_permissions(&outil, std::fs::Permissions::from_mode(0o755)).unwrap();
    let l = cartes_et_suivants().await;
    let cartes = l.local_addr().unwrap().port();
    tokio::spawn(binome_server::serve_cards(l, e.state.clone()));
    let port = e.host.rsplit(':').next().unwrap().parse().unwrap();
    let loin = Loin { e, port, cartes };
    for _ in 0..100 {
        if loin.pc("GET", "", json!(null)).await.1["tailscale"]["commandes"][0].is_string() {
            return loin;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("les ports ne sont pas prêts");
}

impl Loin {
    /// `/api/acces…`, depuis le PC.
    pub(super) async fn pc(&self, methode: &str, reste: &str, corps: Value) -> (u16, Value) {
        let r = http()
            .request(
                methode.parse().unwrap(),
                format!("http://{}/api/acces{reste}", self.e.host),
            )
            .header("x-binome-token", TOKEN)
            .json(&corps)
            .send()
            .await
            .unwrap();
        let code = r.status().as_u16();
        let texte = r.text().await.unwrap();
        (code, serde_json::from_str(&texte).unwrap_or(json!(texte)))
    }

    pub(super) async fn activer(&self) -> Value {
        let voulu = json!({ "actif": true, "mode": "tailscale", "nom": NOM, "apercus": 1 });
        let (code, etat) = self.pc("PUT", "", voulu).await;
        assert_eq!(code, 200, "{etat}");
        assert_eq!(etat["erreur"], Value::Null);
        etat
    }

    /// Une requête de l'appareil, telle que Tailscale Serve la transmet.
    pub(super) fn depuis(&self, methode: &str, port: u16, chemin: &str) -> reqwest::RequestBuilder {
        self.vers(&format!("{NOM}:{port}"), methode, port, chemin)
    }

    fn vers(&self, hote: &str, methode: &str, port: u16, chemin: &str) -> reqwest::RequestBuilder {
        http_sans_suivre()
            .request(
                methode.parse().unwrap(),
                format!("http://127.0.0.1:{port}{chemin}"),
            )
            .header("host", hote)
            .header("x-forwarded-for", "100.64.0.9")
    }

    pub(super) async fn api(
        &self,
        jeton: &str,
        methode: &str,
        chemin: &str,
        corps: Value,
    ) -> (u16, String) {
        let r = self
            .depuis(methode, self.port, chemin)
            .header("x-binome-token", jeton)
            .json(&corps)
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    /// Associe un appareil et rend son jeton.
    pub(super) async fn associer(&self, nom: &str) -> String {
        let (_, c) = self.pc("POST", "/code", json!(null)).await;
        self.echanger(&c, nom).await.expect("associé")
    }

    /// De même, avec un code du propriétaire.
    pub(super) async fn associer_le_sien(&self, nom: &str) -> String {
        let voulu = json!({ "proprietaire": true });
        let (_, c) = self.pc("POST", "/code", voulu).await;
        self.echanger(&c, nom).await.expect("associé")
    }

    /// Échange ce code ; l'appareil se dit toujours au propriétaire, en vain.
    async fn echanger(&self, c: &Value, nom: &str) -> Option<String> {
        let corps = json!({ "code": c["code"], "nom": nom, "proprietaire": true });
        let (code, r) = self.api("", "POST", "/api/associer", corps).await;
        assert!([200, 400].contains(&code), "{code} {r}");
        (code == 200).then(|| json_de(&r)["jeton"].as_str().unwrap().to_string())
    }

    /// Ce que le moteur dit de lui-même à cet appareil.
    async fn moi(&self, jeton: &str) -> Value {
        let (code, r) = self.api(jeton, "GET", "/api/moi", json!(null)).await;
        assert_eq!(code, 200, "{r}");
        json_de(&r)
    }

    /// L'id de l'appareil de ce nom.
    async fn id(&self, nom: &str) -> String {
        let (_, etat) = self.pc("GET", "", json!(null)).await;
        let l = etat["appareils"].as_array().unwrap();
        let a = l.iter().find(|a| a["nom"] == nom).expect(nom);
        a["id"].as_str().unwrap().to_string()
    }

    fn journal_tailscale(&self) -> Vec<String> {
        std::fs::read_to_string(self.e.bin.path().join("tailscale.log"))
            .unwrap_or_default()
            .lines()
            .filter(|l| l.starts_with("serve"))
            .map(String::from)
            .collect()
    }

    async fn ws(&self, jeton: &str) -> Result<Ws, tokio_tungstenite::tungstenite::Error> {
        self.ws_de("projects", jeton).await
    }

    async fn ws_de(
        &self,
        route: &str,
        jeton: &str,
    ) -> Result<Ws, tokio_tungstenite::tungstenite::Error> {
        let url = format!(
            "ws://127.0.0.1:{}/ws/{route}/{}?token={jeton}",
            self.port, self.e.project
        );
        let mut r = url.into_client_request().unwrap();
        let nom = format!("{NOM}:{}", self.port);
        r.headers_mut().insert("host", nom.parse().unwrap());
        let origine = format!("https://{nom}").parse().unwrap();
        r.headers_mut().insert("origin", origine);
        connect_async(r).await.map(|(ws, _)| ws)
    }
}

fn http_sans_suivre() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .danger_accept_invalid_certs(true)
        .no_proxy()
        .build()
        .unwrap()
}

#[tokio::test]
async fn a_device_opens_a_terminal_only_if_allowed_until_it_is_not() {
    let l = loin().await;
    l.activer().await;
    let jeton = l.associer("Téléphone").await;
    let chemin = format!("/api/projects/{}/terminal/c1", l.e.project);
    let voir = async || l.api(&jeton, "GET", &chemin, json!(null)).await;
    let (code, non) = voir().await;
    assert_eq!((code, non.contains("ouvrir de terminal")), (403, true));
    let route = format!("{}/terminal/c1", l.e.project);
    let joindre = async || {
        let url = format!(
            "ws://127.0.0.1:{}/ws/projects/{route}?token={jeton}",
            l.port
        );
        let mut r = url.into_client_request().unwrap();
        let nom = format!("{NOM}:{}", l.port);
        r.headers_mut().insert("host", nom.parse().unwrap());
        let origine = format!("https://{nom}").parse().unwrap();
        r.headers_mut().insert("origin", origine);
        connect_async(r).await.map(|(ws, _)| ws)
    };
    assert!(joindre().await.is_err());

    let (_, etat) = l.pc("GET", "", json!(null)).await;
    assert_eq!(etat["appareils"][0]["terminal"], false);
    let id = etat["appareils"][0]["id"].as_str().unwrap().to_string();
    let droit = async |oui: bool| {
        let corps = json!({ "terminal": oui });
        l.pc("PUT", &format!("/appareils/{id}"), corps).await.1
    };
    let etat = droit(true).await;
    assert_eq!(etat["appareils"][0]["terminal"], true);
    assert_eq!(etat["appareils"][0]["reglages"], false, "l'autre reste");
    assert_eq!(voir().await.0, 200);
    let mut ws = joindre().await.unwrap();
    assert!(matches!(next(&mut ws).await, Message::Text(_)));
    droit(false).await;
    assert!(se_ferme(&mut ws).await, "son terminal s'arrête");
    assert!(joindre().await.is_err());
    assert_eq!(
        l.api(&jeton, "GET", "/api/projects", json!(null)).await.0,
        200
    );
}

fn moi(sur_la_machine: bool, proprietaire: bool, reglages: bool, terminal: bool) -> Value {
    json!({ "surLaMachine": sur_la_machine, "proprietaire": proprietaire,
            "reglages": reglages, "terminal": terminal })
}

#[tokio::test]
async fn the_owner_right_comes_from_the_code_and_opens_what_the_pc_does() {
    let l = loin().await;
    l.activer().await;
    // Demandé pour soi, puis pour un autre : seul le dernier vaut, et c'est lui
    // qui dit le droit, pas l'appareil.
    let (_, sien) = l.pc("POST", "/code", json!({ "proprietaire": true })).await;
    assert_eq!(sien["proprietaire"], true);
    let (_, autre) = l.pc("POST", "/code", json!({})).await;
    assert_eq!(autre["proprietaire"], false);
    assert_eq!(l.echanger(&sien, "Volé").await, None);
    let invite = l.echanger(&autre, "Invité").await.unwrap();
    let sien = l.associer_le_sien("Téléphone").await;
    // Sans corps du tout, comme avant ; un corps incompris n'est pas un « non ».
    let vide = http()
        .post(format!("http://{}/api/acces/code", l.e.host))
        .header("x-binome-token", TOKEN);
    let vide: Value = vide.send().await.unwrap().json().await.unwrap();
    assert_eq!(vide["proprietaire"], false);
    let flou = json!({ "proprietaire": "oui" });
    assert_eq!(l.pc("POST", "/code", flou).await.0, 400);

    let r = http()
        .get(format!("http://{}/api/moi", l.e.host))
        .header("x-binome-token", TOKEN);
    let pc: Value = r.send().await.unwrap().json().await.unwrap();
    assert_eq!(pc, moi(true, true, true, true));
    assert_eq!(l.moi(&invite).await, moi(false, false, false, false));
    assert_eq!(l.moi(&sien).await, moi(false, true, true, true));

    // L'invité n'obtient ni la liste, ni un code, ni un droit.
    let fiche = format!("/api/acces/appareils/{}", l.id("Invité").await);
    let tout = json!({ "proprietaire": true, "reglages": true, "terminal": true });
    for (methode, chemin) in [
        ("GET", "/api/acces"),
        ("PUT", "/api/acces"),
        ("POST", "/api/acces/code"),
        ("PUT", fiche.as_str()),
        ("DELETE", fiche.as_str()),
    ] {
        let (code, dit) = l.api(&invite, methode, chemin, tout.clone()).await;
        assert_eq!(code, 403, "{methode} {chemin} : {dit}");
    }
    assert_eq!(l.moi(&invite).await, moi(false, false, false, false));

    // Le propriétaire voit la liste, s'y reconnaît, et associe ; ouvrir et
    // fermer l'accès restent à la machine.
    let (_, etat) = l.api(&sien, "GET", "/api/acces", json!(null)).await;
    let dits = |etat: &Value, champ: &str| -> Vec<Value> {
        let l = etat["appareils"].as_array().unwrap();
        l.iter().map(|a| a[champ].clone()).collect()
    };
    let etat = json_de(&etat);
    assert_eq!(dits(&etat, "cetAppareil"), [false, true]);
    assert_eq!(dits(&etat, "proprietaire"), [false, true]);
    let (_, etat) = l.pc("GET", "", json!(null)).await;
    assert_eq!(dits(&etat, "cetAppareil"), [false, false]);
    let ferme = json!({ "actif": false, "mode": "tailscale", "nom": NOM });
    assert_eq!(l.api(&sien, "PUT", "/api/acces", ferme).await.0, 403);
    let voulu = json!({ "proprietaire": true });
    let (code, c) = l.api(&sien, "POST", "/api/acces/code", voulu.clone()).await;
    assert_eq!(code, 200, "{c}");
    let second = l.echanger(&json_de(&c), "Tablette").await.unwrap();
    assert_eq!(l.moi(&second).await["proprietaire"], true);
    let (code, etat) = l.api(&second, "PUT", &fiche, voulu).await;
    assert_eq!(
        (code, &json_de(&etat)["appareils"][0]["proprietaire"]),
        (200, &json!(true))
    );
    assert_eq!(l.moi(&invite).await, moi(false, true, true, true));
}

/// Retirer le droit coupe l'appareil, et ce qu'il préparait : un code demandé
/// quand il l'avait encore ne le lui rend pas.
#[tokio::test]
async fn an_owner_stripped_of_the_right_keeps_nothing_of_it() {
    let l = loin().await;
    l.activer().await;
    let sien = l.associer_le_sien("Téléphone").await;
    let fiche = format!("/appareils/{}", l.id("Téléphone").await);
    let demander = async |jeton: &str| {
        let voulu = json!({ "proprietaire": true });
        let (code, c) = l.api(jeton, "POST", "/api/acces/code", voulu).await;
        (code, serde_json::from_str::<Value>(&c).unwrap_or_default())
    };
    let mut ws = l.ws(&sien).await.unwrap();
    let (_, c) = demander(&sien).await;
    let retirer = json!({ "proprietaire": false });
    let (_, etat) = l.pc("PUT", &fiche, retirer).await;
    assert_eq!(etat["appareils"][0]["proprietaire"], false);
    assert!(se_ferme(&mut ws).await, "sa connexion s'arrête");
    assert_eq!(l.echanger(&c, "Revenu").await, None);
    assert_eq!(l.moi(&sien).await, moi(false, false, false, false));
    assert_eq!(demander(&sien).await.0, 403);

    // Rendu, puis l'appareil est retiré : son code tombe aussi.
    let rendre = json!({ "proprietaire": true });
    assert_eq!(l.pc("PUT", &fiche, rendre).await.0, 200);
    let (_, c) = demander(&sien).await;
    // Le dernier propriétaire se retire lui-même.
    let chemin = format!("/api/acces{fiche}");
    assert_eq!(l.api(&sien, "DELETE", &chemin, json!(null)).await.0, 200);
    assert_eq!(l.echanger(&c, "Revenu").await, None);
    assert_eq!(l.api(&sien, "GET", "/api/moi", json!(null)).await.0, 401);
    // La machine peut toujours en associer un autre.
    let neuf = l.associer_le_sien("Neuf").await;
    assert_eq!(l.moi(&neuf).await["proprietaire"], true);
}

/// Vrai si le moteur ferme cette connexion bientôt.
async fn se_ferme(ws: &mut Ws) -> bool {
    tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(Ok(m)) = ws.next().await {
            if matches!(m, Message::Close(_)) {
                break;
            }
        }
    })
    .await
    .is_ok()
}

#[tokio::test]
async fn closed_until_the_human_opens_it_and_a_code_pairs_one_device() {
    let l = loin().await;
    let sante = async || {
        l.depuis("GET", l.port, "/api/health")
            .send()
            .await
            .unwrap()
            .status()
    };
    assert_eq!(sante().await, 403, "fermé par défaut");
    let (_, avant) = l.pc("GET", "", json!(null)).await;
    assert_eq!(avant["adresse"], Value::Null);
    assert_eq!(avant["tailscale"]["installe"], true);
    assert_eq!(avant["tailscale"]["nom"], NOM);
    assert_eq!(l.pc("POST", "/code", json!(null)).await.0, 409);
    assert_eq!(l.journal_tailscale(), [""; 0], "rien sans l'humain");

    let ouvert = l.activer().await;
    let origine = format!("https://{NOM}:{}", l.port);
    assert_eq!(ouvert["adresse"], origine);
    let publie = |p: u16| format!("serve --bg --https={p} http://127.0.0.1:{p}");
    assert_eq!(
        l.journal_tailscale(),
        [l.port, l.cartes, l.cartes + 1].map(publie)
    );
    assert_eq!(sante().await, 200);

    // Le jeton du PC ne sert pas au loin.
    assert_eq!(
        l.api(TOKEN, "GET", "/api/projects", json!(null)).await.0,
        401
    );
    let (_, c) = l.pc("POST", "/code", json!(null)).await;
    let code = c["code"].as_str().unwrap();
    assert_eq!(c["url"], format!("{origine}/#associer={code}"));
    assert!(c["qr"].as_str().unwrap().contains("<svg"));
    assert_eq!(c["secondes"], 300);
    let faux = json!({ "code": "AAAAAAAAAA", "nom": "x" });
    assert_eq!(l.api("", "POST", "/api/associer", faux).await.0, 400);
    let bon = json!({ "code": code, "nom": "Téléphone", "personne": " Léa\n" });
    let (_, r) = l.api("", "POST", "/api/associer", bon.clone()).await;
    let jeton = json_de(&r)["jeton"].as_str().unwrap().to_string();
    assert_eq!(
        l.api("", "POST", "/api/associer", bon).await.0,
        400,
        "une fois"
    );
    assert_eq!(
        l.api(&jeton, "GET", "/api/projects", json!(null)).await.0,
        200
    );

    // Le jeton d'un appareil ne sert pas sur le PC, qui ne s'associe pas.
    let local = http()
        .get(format!("http://{}/api/projects", l.e.host))
        .header("x-binome-token", &jeton);
    assert_eq!(local.send().await.unwrap().status(), 401);
    let local = http()
        .post(format!("http://{}/api/associer", l.e.host))
        .json(&json!({ "code": "x" }));
    assert_eq!(local.send().await.unwrap().status(), 400);
    // Un relais qui se dit local reste dehors.
    let triche = http()
        .get(format!("http://{}/api/projects", l.e.host))
        .header("x-binome-token", TOKEN)
        .header("x-forwarded-for", "100.64.0.9");
    assert_eq!(triche.send().await.unwrap().status(), 403);

    let (_, etat) = l.pc("GET", "", json!(null)).await;
    assert_eq!(etat["appareils"][0]["nom"], "Téléphone");
    assert_eq!(etat["appareils"][0]["personne"], "Léa");
    assert!(etat["appareils"][0]["vuLe"].is_string());
    let disque = std::fs::read_to_string(l.e.data.path().join("appareils.json")).unwrap();
    assert!(!disque.contains(&jeton) && !etat.to_string().contains("empreinte"));
}

#[tokio::test]
async fn a_device_changes_settings_only_if_allowed_and_revoking_cuts_it() {
    let l = loin().await;
    l.activer().await;
    let jeton = l.associer("Téléphone").await;
    let autre = l.associer("Tablette").await;
    let reglages = async |corps| l.api(&jeton, "PUT", "/api/settings", corps).await;
    let (_, lus) = l.api(&jeton, "GET", "/api/settings", json!(null)).await;
    let mut lus = json_de(&lus);
    let (code, texte) = reglages(lus.clone()).await;
    assert_eq!(
        (code, texte.contains("sur la machine")),
        (403, true),
        "{texte}"
    );
    let projet = format!("/api/projects/{}", l.e.project);
    assert_eq!(l.api(&jeton, "DELETE", &projet, json!({})).await.0, 403);
    for chemin in ["/api/acces", "/api/captures"] {
        assert!([401, 403, 405].contains(&l.api(&jeton, "GET", chemin, json!(null)).await.0));
    }
    let mcp = format!("{projet}/mcp?agent=a1");
    assert_eq!(l.api(&jeton, "POST", &mcp, json!({})).await.0, 403);
    // Travailler, lui, est permis.
    let creer = json!({ "name": "Depuis le train" });
    assert!(l.api(&jeton, "POST", "/api/projects", creer).await.0 < 300);

    let (_, etat) = l.pc("GET", "", json!(null)).await;
    let id = etat["appareils"][0]["id"].as_str().unwrap().to_string();
    let chemin = format!("/appareils/{id}");
    let (_, etat) = l.pc("PUT", &chemin, json!({ "reglages": true })).await;
    assert_eq!(etat["appareils"][0]["reglages"], true);
    assert_eq!(etat["appareils"][1]["reglages"], false);
    assert_eq!(
        l.pc("PUT", "/appareils/x", json!({ "reglages": true }))
            .await
            .0,
        404
    );
    // Même permis, il ne touche pas à l'accès distant.
    lus["remote"]["actif"] = json!(false);
    assert_eq!(reglages(lus).await.0, 200);
    let (_, relu) = l.api(&jeton, "GET", "/api/settings", json!(null)).await;
    assert_eq!(json_de(&relu)["remote"]["actif"], true);

    let mut ws = l.ws(&jeton).await.unwrap();
    let mut voix = l.ws_de("voix", &jeton).await.unwrap();
    let mut reste = l.ws(&autre).await.unwrap();
    let (_, etat) = l.pc("DELETE", &chemin, json!(null)).await;
    assert_eq!(etat["appareils"].as_array().unwrap().len(), 1);
    assert!(se_ferme(&mut ws).await, "sa connexion s'arrête");
    assert!(se_ferme(&mut voix).await, "son micro aussi");
    assert!(l.ws(&jeton).await.is_err());
    assert_eq!(
        l.api(&jeton, "GET", "/api/projects", json!(null)).await.0,
        401
    );
    let salut = json!({ "type": "hello", "actor": { "id": "t", "name": "T", "kind": "human" } });
    reste
        .send(Message::Text(salut.to_string().into()))
        .await
        .unwrap();
    assert!(matches!(
        next(&mut reste).await,
        Message::Binary(_) | Message::Text(_)
    ));

    // Moins d'aperçus : seul le port en trop est retiré.
    let retires = || {
        let mut l = l.journal_tailscale();
        l.retain(|l| l.ends_with(" off"));
        l
    };
    let voulu = |n: u8| json!({ "actif": true, "mode": "tailscale", "nom": NOM, "apercus": n });
    l.pc("PUT", "", voulu(0)).await;
    let fin = format!("serve --https={} off", l.cartes + 1);
    assert_eq!(retires(), [fin.as_str()]);
    l.pc("PUT", "", voulu(1)).await;
    assert_eq!(retires().len(), 1);
    assert!(se_ferme(&mut reste).await, "les appareils se reconnectent");
    let mut reste = l.ws(&autre).await.unwrap();

    // Fermer l'accès coupe tout le monde et ne publie plus rien.
    let ferme = json!({ "actif": false, "mode": "tailscale", "nom": NOM, "apercus": 1 });
    let (_, etat) = l.pc("PUT", "", ferme).await;
    assert_eq!(etat["adresse"], Value::Null);
    assert!(se_ferme(&mut reste).await);
    assert_eq!(
        l.api(&autre, "GET", "/api/projects", json!(null)).await.0,
        403
    );
    assert_eq!(retires().len(), 4);
    assert_eq!(l.journal_tailscale().last(), Some(&fin));
}

/// Fermer pendant qu'un autre réglage attend Tailscale : l'accès se coupe
/// aussitôt, et le réglage lent, fini après, ne le rouvre pas.
#[tokio::test]
async fn a_slow_opening_never_undoes_a_later_closing() {
    let l = loin().await;
    l.activer().await;
    let jeton = l.associer("Téléphone").await;
    let mut ws = l.ws(&jeton).await.unwrap();
    let lent = l.e.bin.path().join("lent");
    std::fs::write(&lent, "").unwrap();
    let avant = l.journal_tailscale().len();
    let regler = |actif: bool| {
        l.pc(
            "PUT",
            "",
            json!({ "actif": actif, "mode": "tailscale", "nom": NOM, "apercus": 1 }),
        )
    };
    let suite = async {
        let appele = async {
            while l.journal_tailscale().len() == avant {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let appele = tokio::time::timeout(Duration::from_secs(10), appele).await;
        appele.expect("Tailscale est appelé à chaque ouverture");
        let sante = async || {
            let r = l.depuis("GET", l.port, "/api/health").send().await;
            r.unwrap().status()
        };
        assert_eq!(sante().await, 200, "le réglage lent n'a rien fermé");
        let deblocage = async {
            assert!(se_ferme(&mut ws).await, "sans attendre Tailscale");
            assert_eq!(sante().await, 403);
            // Sans verrou, la fermeture irait jusqu'au bout pendant ce temps.
            tokio::time::sleep(Duration::from_millis(300)).await;
            std::fs::remove_file(&lent).unwrap();
        };
        tokio::join!(regler(false), deblocage).0
    };
    let (ouverture, fermeture) = tokio::join!(regler(true), suite);
    assert_eq!((ouverture.0, fermeture.0), (200, 200));
    let (_, etat) = l.pc("GET", "", json!(null)).await;
    assert_eq!(etat["adresse"], Value::Null);
    assert_eq!(etat["reglages"]["actif"], false);
    assert!(l.journal_tailscale().last().unwrap().ends_with(" off"));
}

/// Régler un accès ouvert le rouvre sur les mêmes ports.
#[tokio::test]
async fn an_open_access_can_be_changed_and_keeps_its_ports() {
    let l = loin().await;
    l.activer().await;
    let etat = l.activer().await;
    assert!(etat["adresse"].is_string(), "{etat}");
}

#[tokio::test]
async fn an_opening_that_fails_leaves_no_port_open() {
    let l = loin().await;
    let pris = TcpListener::bind(("127.0.0.1", l.cartes + 2))
        .await
        .unwrap();
    let voulu = json!({ "actif": true, "mode": "tailscale", "nom": NOM, "apercus": 2 });
    let (_, etat) = l.pc("PUT", "", voulu).await;
    assert_eq!(etat["adresse"], Value::Null);
    assert!(etat["erreur"].is_string(), "{etat}");
    // Un programme lancé par un autre test retient le port jusqu'à ce qu'il
    // démarre pour de bon : on insiste, comme le moteur (`acces::attacher`).
    let mut premier = TcpListener::bind(("127.0.0.1", l.cartes + 1)).await;
    for _ in 0..50 {
        if premier.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        premier = TcpListener::bind(("127.0.0.1", l.cartes + 1)).await;
    }
    assert!(premier.is_ok(), "{premier:?}");
    drop((pris, premier));
    l.activer().await;
}

#[tokio::test]
async fn a_tailscale_refusal_reaches_the_human_and_nothing_opens() {
    let l = loin().await;
    std::fs::write(l.e.bin.path().join("refus"), "").unwrap();
    let voulu = json!({ "actif": true, "mode": "tailscale", "nom": NOM });
    let (code, texte) = l.pc("PUT", "", voulu.clone()).await;
    assert_eq!(code, 409);
    assert!(
        texte.to_string().contains("HTTPS n'est pas permis"),
        "{texte}"
    );
    let (_, etat) = l.pc("GET", "", json!(null)).await;
    assert_eq!(etat["reglages"]["actif"], false);
    std::fs::remove_file(l.e.bin.path().join("tailscale")).unwrap();
    let (code, texte) = l.pc("PUT", "", voulu).await;
    assert_eq!(
        (code, texte.to_string().contains("pas installé")),
        (409, true)
    );
    let (code, _) = l.pc("PUT", "", json!({ "actif": true, "nom": "" })).await;
    assert_eq!(code, 400);
}

#[tokio::test]
async fn cards_and_previews_reach_the_device_on_their_own_ports() {
    let l = loin().await;
    l.activer().await;
    let jeton = l.associer("Téléphone").await;
    let page = l.depuis("GET", l.port, "/").send().await.unwrap();
    let politique = page.headers()["content-security-policy"].to_str().unwrap();
    for port in [l.cartes, l.cartes + 1] {
        assert!(
            politique.contains(&format!(" https://{NOM}:{port}")),
            "{politique}"
        );
    }
    let cartes = l.depuis("GET", l.cartes, "/pont.js").send().await.unwrap();
    assert_eq!(cartes.status(), 200);
    let ailleurs = l.vers("mal.exemple", "GET", l.cartes, "/pont.js");
    assert_eq!(ailleurs.send().await.unwrap().status(), 403);

    l.e.application("1");
    let recettes = format!("/api/projects/{}/recettes", l.e.project);
    let adresses =
        async || json_de(&l.api(&jeton, "GET", &recettes, json!(null)).await.1)["adresses"].clone();
    assert_eq!(
        adresses().await,
        json!({}),
        "aucun port tant qu'elle ne sert pas"
    );
    let lancer = format!("{recettes}/montrer/lancer");
    assert_eq!(l.api(&jeton, "POST", &lancer, json!(null)).await.0, 202);
    l.e.attendre_execution("prête", etat("prete")).await;
    let adresse = adresses().await["montrer"].as_str().unwrap().to_string();
    let port = l.cartes + 1;
    let chemin = adresse
        .strip_prefix(&format!("https://{NOM}:{port}"))
        .unwrap();

    // Le port seul ne montre rien ; l'adresse donne un cookie qui ouvre.
    let nu = l.depuis("GET", port, "/a").send().await.unwrap();
    assert_eq!(nu.status(), 403);
    let entree = l.depuis("GET", port, chemin).send().await.unwrap();
    assert_eq!(entree.status(), 303);
    assert_eq!(entree.headers()["location"], "/");
    let cookie = entree.headers()["set-cookie"].to_str().unwrap();
    assert!(
        cookie.ends_with("; Path=/; Secure; HttpOnly; SameSite=Strict"),
        "{cookie}"
    );
    let cookie = cookie.split(';').next().unwrap().to_string();
    assert_eq!(entree.headers()["clear-site-data"], "\"storage\"");
    let encore = l.depuis("GET", port, chemin).header("cookie", &cookie);
    let encore = encore.send().await.unwrap();
    assert!(!encore.headers().contains_key("clear-site-data"));
    let vue = l.depuis("GET", port, "/a").header("cookie", &cookie);
    let texte = vue.send().await.unwrap().text().await.unwrap();
    assert_eq!(texte, format!("version 1 GET /a localhost:{port}"));
    let faux = l
        .vers(&format!("localhost:{port}"), "GET", port, "/a")
        .header("cookie", &cookie);
    assert_eq!(faux.send().await.unwrap().status(), 403);
}

/// Ce qu'un navigateur garde de Binome : les adresses qu'il a reçues, et le
/// cookie de l'aperçu.
struct Connu {
    page: String,
    fichier: String,
    entree: String,
    cookie: String,
}

/// Large : la suite entière tourne à côté, sur des machines parfois lentes.
const PATIENCE: Duration = Duration::from_secs(20);

/// Une connexion mise à niveau à travers l'aperçu, qui répond en écho.
struct Relais(tokio::net::TcpStream);

impl Relais {
    async fn ouvrir(port: u16, entetes: &str) -> Self {
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        let demande =
            format!("GET /ws HTTP/1.1\r\n{entetes}Connection: Upgrade\r\nUpgrade: echo\r\n\r\n");
        s.write_all(demande.as_bytes()).await.unwrap();
        let mut recu = Vec::new();
        while !recu.ends_with(b"\r\n\r\n") {
            recu.push(s.read_u8().await.unwrap());
        }
        assert!(recu.starts_with(b"HTTP/1.1 101"));
        let mut r = Self(s);
        assert!(r.repond().await);
        r
    }

    async fn repond(&mut self) -> bool {
        let mut lu = [0; 6];
        let echo = async {
            self.0.write_all(b"coucou").await?;
            self.0.read_exact(&mut lu).await
        };
        let echo = tokio::time::timeout(PATIENCE, echo).await;
        echo.is_ok_and(|r| r.is_ok())
    }

    /// Vrai si le moteur coupe ce relais bientôt, sans rien envoyer.
    async fn se_coupe(&mut self) -> bool {
        let fin = tokio::time::timeout(PATIENCE, self.0.read_u8()).await;
        fin.is_ok_and(|r| r.is_err())
    }
}

/// Vrai si cette réponse sans fin s'arrête bientôt sur une erreur : une
/// réponse coupée ne passe pas pour complète.
async fn s_interrompt(mut r: reqwest::Response) -> bool {
    tokio::time::timeout(PATIENCE, async {
        loop {
            match r.chunk().await {
                Ok(Some(_)) => {}
                fin => return fin.is_err(),
            }
        }
    })
    .await
    .unwrap_or(false)
}

impl Loin {
    /// Ce que l'appareil apprend en ouvrant la carte et l'aperçu.
    async fn connaitre(&self, jeton: &str, carte: &str) -> Connu {
        let base = format!("/api/projects/{}", self.e.project);
        let lire = async |chemin: String| {
            let (code, r) = self.api(jeton, "GET", &chemin, json!(null)).await;
            assert_eq!(code, 200, "{r}");
            json_de(&r)
        };
        let page = lire(format!("{base}/cartes/{carte}/adresse")).await["adresse"].clone();
        let page = page.as_str().unwrap();
        let fichiers = format!("{base}/cartes/{carte}/fichiers");
        let fichier = lire(format!("{fichiers}/url?chemin=gros.bin")).await["url"].clone();
        let gros = lire(format!("{fichiers}/lire?chemin=gros.bin")).await;
        assert_eq!(gros["url"], fichier, "le même jeton");
        let entree = lire(format!("{base}/recettes")).await["adresses"]["montrer"].clone();
        let apercu = format!("https://{NOM}:{}", self.cartes + 1);
        let entree = entree.as_str().unwrap().strip_prefix(&apercu).unwrap();
        let r = self.depuis("GET", self.cartes + 1, entree).send().await;
        let r = r.unwrap();
        assert_eq!(r.status(), 303);
        let cookie = r.headers()["set-cookie"].to_str().unwrap();
        Connu {
            page: page
                .strip_prefix(&format!("https://{NOM}:{}", self.cartes))
                .unwrap()
                .to_string(),
            fichier: fichier.as_str().unwrap().to_string(),
            entree: entree.to_string(),
            cookie: cookie.split(';').next().unwrap().to_string(),
        }
    }

    /// Ce que répondent la page, le fichier, l'entrée de l'aperçu et l'aperçu.
    async fn reponses(&self, c: &Connu) -> [u16; 4] {
        let apercu = self.cartes + 1;
        let statut = async |r: reqwest::RequestBuilder| r.send().await.unwrap().status().as_u16();
        [
            statut(self.depuis("GET", self.cartes, &c.page)).await,
            statut(self.depuis("GET", self.cartes, &c.fichier)).await,
            statut(self.depuis("GET", apercu, &c.entree)).await,
            statut(self.depuis("GET", apercu, "/a").header("cookie", &c.cookie)).await,
        ]
    }

    async fn relais(&self, c: &Connu) -> Relais {
        let port = self.cartes + 1;
        let entetes = format!(
            "Host: {NOM}:{port}\r\nX-Forwarded-For: 100.64.0.9\r\nCookie: {}\r\n",
            c.cookie
        );
        Relais::ouvrir(port, &entetes).await
    }
}

/// Révoquer un appareil, ou fermer l'accès, éteint tout ce qu'il connaissait :
/// ses cartes, leurs fichiers, ses aperçus et les connexions qu'ils tiennent.
/// Les autres appareils et la page du PC continuent.
#[tokio::test]
async fn revoking_or_closing_ends_what_a_device_knew_and_nothing_else() {
    let l = loin().await;
    l.activer().await;
    // Assez gros pour ne pas tenir dans les tampons du réseau.
    let gros = std::fs::File::create(l.e.travail().join("gros.bin")).unwrap();
    gros.set_len(256 << 20).unwrap();
    let carte =
        l.e.carte_fichiers("Lecteur", json!({ "fichiers": ["*.bin"] }));
    let carte = carte.await;
    l.e.application("1");
    let base = format!("/api/projects/{}", l.e.project);
    let pc = async |methode: &str, chemin: String| {
        let r = http()
            .request(
                methode.parse().unwrap(),
                format!("http://{}{chemin}", l.e.host),
            )
            .header("x-binome-token", TOKEN);
        let texte = r.send().await.unwrap().text().await.unwrap();
        serde_json::from_str::<Value>(&texte).unwrap_or_default()
    };
    pc("POST", format!("{base}/recettes/montrer/lancer")).await;
    l.e.attendre_execution("prête", etat("prete")).await;
    let tel = l.associer("Téléphone").await;
    let tablette = l.associer("Tablette").await;
    let (a, b) = (
        l.connaitre(&tel, &carte).await,
        l.connaitre(&tablette, &carte).await,
    );
    let encore = l.connaitre(&tel, &carte).await;
    assert_eq!(encore.page, a.page, "la même page tant qu'il est associé");

    // La page du PC : ses adresses à elle, et un aperçu ouvert.
    let page = pc("GET", format!("{base}/cartes/{carte}/adresse")).await["adresse"].clone();
    let page = page.as_str().unwrap().rsplit("/c/").next().unwrap();
    let page = format!("/c/{page}");
    let fichier = format!("{base}/cartes/{carte}/fichiers/url?chemin=gros.bin");
    let fichier = pc("GET", fichier).await["url"].clone();
    let fichier = fichier.as_str().unwrap();
    let apercu = pc("GET", format!("{base}/recettes")).await["adresses"]["montrer"].clone();
    let apercu = apercu.as_str().unwrap().to_string();
    let apercu = apercu.trim_start_matches("http://").trim_end_matches('/');
    let mut relais_pc = Relais::ouvrir(l.cartes, &format!("Host: {apercu}\r\n")).await;
    let local = async |chemin: &str| {
        let r = http().get(format!("http://127.0.0.1:{}{chemin}", l.cartes));
        r.send().await.unwrap().status().as_u16()
    };
    let le_pc_continue = async || (local(&page).await, local(fichier).await) == (200, 200);
    assert!(le_pc_continue().await);
    // Un billet ne sert qu'à celui qui l'a reçu.
    for chemin in [&a.page, &a.fichier] {
        assert_eq!(local(chemin).await, 404, "{chemin}");
    }
    for chemin in [&page, fichier] {
        let loin = l.depuis("GET", l.cartes, chemin).send().await.unwrap();
        assert_eq!(loin.status(), 404, "{chemin}");
    }

    let ouvert = [200, 200, 303, 200];
    assert_eq!(l.reponses(&a).await, ouvert);
    assert_eq!(l.reponses(&b).await, ouvert);
    let (mut relais_a, mut relais_b) = (l.relais(&a).await, l.relais(&b).await);
    let flux = l.depuis("GET", l.cartes + 1, "/flux");
    let flux = flux.header("cookie", &a.cookie).send().await.unwrap();
    let telechargement = l.depuis("GET", l.cartes, &a.fichier);
    let telechargement = telechargement.send().await.unwrap();

    let (_, etat) = l.pc("GET", "", json!(null)).await;
    let id = etat["appareils"][0]["id"].as_str().unwrap();
    l.pc("DELETE", &format!("/appareils/{id}"), json!(null))
        .await;
    assert_eq!(l.reponses(&a).await, [404, 404, 403, 403]);
    assert!(relais_a.se_coupe().await);
    assert!(s_interrompt(flux).await);
    assert!(s_interrompt(telechargement).await);
    assert_eq!(l.reponses(&b).await, ouvert, "l'autre appareil continue");
    assert!(relais_b.repond().await);
    assert!(le_pc_continue().await, "les adresses du PC");
    assert!(relais_pc.repond().await, "l'aperçu ouvert sur le PC");

    // Le port de l'aperçu se ferme : seule l'origine des cartes répond encore.
    let ferme = json!({ "actif": false, "mode": "tailscale", "nom": NOM, "apercus": 1 });
    assert_eq!(l.pc("PUT", "", ferme).await.0, 200);
    for chemin in [&b.page, &b.fichier] {
        let r = l.depuis("GET", l.cartes, chemin).send().await.unwrap();
        assert_eq!(r.status(), 403);
    }
    let entree = l.depuis("GET", l.cartes + 1, &b.entree).send().await;
    assert!(entree.is_err());
    assert!(relais_b.se_coupe().await);
    assert!(le_pc_continue().await, "les adresses du PC");
    assert!(relais_pc.repond().await, "l'aperçu ouvert sur le PC");

    // Rouvert, l'appareil encore associé retrouve ses cartes ; l'autre, rien.
    l.activer().await;
    assert_eq!(l.reponses(&b).await[..2], [200, 200]);
    assert_eq!(l.reponses(&a).await, [404, 404, 403, 403]);
}

/// Un port ne montre que son aperçu du moment : le billet d'un autre, même
/// bon, n'y ouvre rien.
#[tokio::test]
async fn a_ticket_opens_only_the_preview_its_port_shows() {
    let l = loin().await;
    l.activer().await;
    l.e.application("1");
    let serveur = json!({ "commande": "exec node appli.js", "serveur": true });
    l.e.recettes(json!({ "autre": serveur, "montrer": serveur }));
    let jeton = l.associer("Téléphone").await;
    let recettes = format!("/api/projects/{}/recettes", l.e.project);
    for nom in ["autre", "montrer"] {
        let lancer = format!("{recettes}/{nom}/lancer");
        assert_eq!(l.api(&jeton, "POST", &lancer, json!(null)).await.0, 202);
    }
    // Un seul port : le dernier demandé le garde.
    let r = l.api(&jeton, "GET", &recettes, json!(null)).await.1;
    let adresses = json_de(&r)["adresses"].clone();
    let entrer = async |nom: &str| {
        let adresse = adresses[nom].as_str().unwrap();
        let chemin = &adresse[adresse.find("/.binome").unwrap()..];
        let r = l.depuis("GET", l.cartes + 1, chemin).send().await.unwrap();
        r.status().as_u16()
    };
    assert_eq!(entrer("montrer").await, 303);
    assert_eq!(entrer("autre").await, 403);
}

/// Un moteur qui démarre avec un accès déjà permis, comme après une coupure de
/// courant. `pris` : ce qui tient déjà l'adresse de l'accès.
async fn redemarrer(
    mode: Mode,
    nom: &str,
    pris: Option<&mut Option<TcpListener>>,
) -> (tempfile::TempDir, u16) {
    let data = tempfile::tempdir().unwrap();
    let store = Store::open(data.path()).unwrap();
    let s = Settings {
        remote: AccesDistant {
            actif: true,
            mode,
            nom: nom.into(),
            apercus: 0,
        },
        ..Default::default()
    };
    store.save_settings(&s).unwrap();
    let state = AppState::new(store, TOKEN);
    let cartes = TcpListener::bind("127.0.0.1:0").await.unwrap();
    tokio::spawn(binome_server::serve_cards(cartes, state.clone()));
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    if let Some(pris) = pris {
        *pris = Some(TcpListener::bind((nom, port)).await.unwrap());
    }
    tokio::spawn(async move {
        // Les cartes d'abord, comme le fait `binome`.
        tokio::time::sleep(Duration::from_millis(50)).await;
        binome_server::serve(l, state).await
    });
    (data, port)
}

/// L'état de l'accès d'un moteur lancé par [`redemarrer`], quand il convient.
async fn acces_jusqu_a(port: u16, bon: impl Fn(&Value) -> bool) -> Value {
    let mut etat = Value::Null;
    for _ in 0..200 {
        let r = http()
            .get(format!("http://127.0.0.1:{port}/api/acces"))
            .header("x-binome-token", TOKEN);
        if let Ok(r) = r.send().await {
            etat = r.json().await.unwrap();
            if bon(&etat) {
                return etat;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{etat}");
}

/// Après un redémarrage de la machine, Tailscale peut n'être pas prêt : il
/// garde lui-même ce qu'il publie, et le moteur n'a pas à l'attendre.
#[tokio::test]
async fn after_a_restart_the_access_opens_before_tailscale_is_ready() {
    let (_data, port) = redemarrer(Mode::Tailscale, NOM, None).await;
    let etat = acces_jusqu_a(port, |e| e["adresse"].is_string()).await;
    assert_eq!(etat["adresse"], format!("https://{NOM}:{port}"));
    let ailleurs = tokio::net::TcpStream::connect(("127.0.0.2", port)).await;
    assert!(ailleurs.is_err(), "seul Tailscale relie l'extérieur");
}

/// L'adresse de la machine n'est pas encore là, ou son port est tenu : l'accès
/// s'ouvre de lui-même dès que c'est possible, sauf si on l'a fermé.
#[tokio::test]
async fn an_access_that_cannot_open_at_startup_opens_later_by_itself() {
    let mut pris = None;
    let (_data, port) = redemarrer(Mode::Certificat, "127.0.0.3", Some(&mut pris)).await;
    let etat = acces_jusqu_a(port, |e| e["erreur"].is_string()).await;
    assert_eq!(etat["adresse"], Value::Null);
    // Une nouvelle tentative ratée ne cache pas l'erreur.
    for _ in 0..30 {
        acces_jusqu_a(port, |_| true).await["erreur"]
            .as_str()
            .expect("l'erreur reste dite");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    drop(pris);
    let etat = acces_jusqu_a(port, |e| e["adresse"].is_string()).await;
    assert_eq!(etat["erreur"], Value::Null);

    let mut pris = None;
    let (_data, port) = redemarrer(Mode::Certificat, "127.0.0.3", Some(&mut pris)).await;
    acces_jusqu_a(port, |e| e["erreur"].is_string()).await;
    let r = http()
        .put(format!("http://127.0.0.1:{port}/api/acces"))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "actif": false }));
    assert_eq!(r.send().await.unwrap().status(), 200);
    drop(pris);
    tokio::time::sleep(Duration::from_secs(4)).await;
    let etat = acces_jusqu_a(port, |_| true).await;
    assert_eq!(
        (&etat["adresse"], &etat["erreur"]),
        (&Value::Null, &Value::Null)
    );
}

#[tokio::test]
async fn the_local_certificate_serves_https_only_after_a_restart_too() {
    // Une autre adresse de ce PC, pour ne pas dépendre de son réseau.
    let (_data, port) = redemarrer(Mode::Certificat, "127.0.0.2", None).await;
    let lire = |schema: &str, chemin: &str| {
        http_sans_suivre()
            .get(format!("{schema}://127.0.0.2:{port}{chemin}"))
            .send()
    };
    let mut sante = lire("https", "/api/health").await;
    for _ in 0..100 {
        if sante.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        sante = lire("https", "/api/health").await;
    }
    assert_eq!(sante.unwrap().status(), 200);
    assert!(lire("http", "/api/health").await.is_err());
    assert_eq!(lire("https", "/api/projects").await.unwrap().status(), 401);
    let crt = lire("https", "/certificat-binome.crt").await.unwrap();
    assert_eq!(crt.headers()["content-type"], "application/x-x509-ca-cert");
    assert!(crt.bytes().await.unwrap().starts_with(&[0x30, 0x82]));
    // Se dire local en passant par le réseau ne marche pas.
    let triche = http_sans_suivre()
        .get(format!("https://127.0.0.2:{port}/api/projects"))
        .header("host", format!("127.0.0.1:{port}"))
        .header("x-binome-token", TOKEN);
    assert_eq!(triche.send().await.unwrap().status(), 403);
}

#[tokio::test]
async fn a_paired_device_keeps_its_own_subscription_until_it_is_removed() {
    let l = loin().await;
    l.activer().await;
    let jeton = l.associer("Téléphone").await;
    let autre = l.associer("Tablette").await;
    let abonnement = |n: u8| {
        json!({
            "adresse": format!("https://web.push.apple.com/{n}"),
            "p256dh": "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
            "auth": "BTBZMqHH6r4Tts7J_aSIgg",
        })
    };
    let siens = async |jeton: &str| {
        let (code, r) = l.api(jeton, "GET", "/api/sonnerie", Value::Null).await;
        assert_eq!(code, 200, "{r}");
        let l = json_de(&r)["abonnements"].as_array().unwrap().clone();
        l.iter()
            .map(|a| a["adresse"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    // Sans droit sur les réglages : c'est son propre téléphone. Un seul
    // abonnement par appareil, le dernier.
    for (j, n) in [(&jeton, 1), (&jeton, 2), (&autre, 3)] {
        assert_eq!(l.api(j, "PUT", "/api/sonnerie", abonnement(n)).await.0, 204);
    }
    assert_eq!(siens(&jeton).await, ["https://web.push.apple.com/2"]);
    assert_eq!(siens(&autre).await, ["https://web.push.apple.com/3"]);
    // Il ne touche pas à celui d'un autre.
    let sien = json!({ "adresse": "https://web.push.apple.com/3" });
    assert_eq!(
        l.api(&jeton, "DELETE", "/api/sonnerie", sien.clone())
            .await
            .0,
        204
    );
    assert_eq!(
        l.api(&jeton, "POST", "/api/sonnerie/essai", sien).await.0,
        409
    );
    assert_eq!(siens(&autre).await.len(), 1);
    // Retiré, il est oublié ; l'autre reste.
    let (_, etat) = l.pc("GET", "", json!(null)).await;
    let id = etat["appareils"][0]["id"].as_str().unwrap();
    assert_eq!(
        l.pc("DELETE", &format!("/appareils/{id}"), json!(null))
            .await
            .0,
        200
    );
    let garde = std::fs::read_to_string(l.e.data.path().join(".sonnerie.json")).unwrap();
    assert!(
        !garde.contains("apple.com/2") && garde.contains("apple.com/3"),
        "{garde}"
    );
}
