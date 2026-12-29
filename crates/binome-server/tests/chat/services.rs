//! Les services reliés par leur propre page (`docs/services-relies.md`) : le
//! parcours OAuth entier contre un faux service, le renouvellement, le relais
//! vers les agents, la lecture seule. Jamais un vrai service.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Form, Path as Chemin, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use binome_server::Adresses;
use sha2::Digest;

use super::acces::{NOM, loin};
use super::fils::fil;
use super::*;

const RETOUR: &str = "/api/services/retour";

/// Ce que le faux service sait, et comment il se conduit.
#[derive(Default)]
struct Su {
    /// Le code rendu : son défi, son retour, ce qui est demandé.
    codes: HashMap<String, HashMap<String, String>>,
    acces: String,
    rafraichi: String,
    /// Les demandes de jetons reçues, puis les révocations.
    demandes: Vec<HashMap<String, String>>,
    enregistres: Vec<Value>,
    revoques: Vec<String>,
    /// Les appels d'outils arrivés jusqu'au service.
    appels: Vec<(String, String)>,
    sessions: usize,
    /// Les conversations où le client s'est dit prêt.
    prets: Vec<usize>,
    /// Oublie la conversation : une fois, ou toujours.
    oubli: bool,
    amnesie: bool,
    duree: i64,
    /// Ne rend pas de quoi renouveler.
    sans_suite: bool,
    /// Ce code pour toute réponse du serveur MCP.
    code: Option<u16>,
    /// Ce qui change dans sa fiche, et dans celle du site qui connecte.
    fiche: Value,
    site: Value,
    /// Répond sans demander de connexion.
    ouvert: bool,
    /// Ce que son refus demande ; sinon « lire ».
    portee: Option<String>,
    /// Les accès permis par l'humain, s'il en a retiré.
    permis: Option<String>,
    panne: bool,
}

#[derive(Clone)]
struct Faux {
    url: String,
    su: Arc<Mutex<Su>>,
}

fn jetons(su: &mut Su, portee: &str) -> Value {
    let n = su.demandes.len();
    su.acces = format!("acces-secret-{n}");
    su.rafraichi = format!("suite-secrete-{n}");
    let suite = (!su.sans_suite).then(|| su.rafraichi.clone());
    let compte = URL_SAFE_NO_PAD.encode(r#"{"email":"ada@exemple.fr"}"#);
    json!({
        "access_token": su.acces, "refresh_token": suite, "token_type": "bearer",
        "expires_in": su.duree, "scope": su.permis.clone().unwrap_or(portee.into()),
        "id_token": format!("e.{compte}.s"),
    })
}

fn changer(mut v: Value, par: &Value) -> Value {
    for (cle, valeur) in par.as_object().into_iter().flatten() {
        v[cle] = valeur.clone();
    }
    v
}
impl Faux {
    async fn lancer() -> Self {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let f = Faux {
            url: format!("http://{}", l.local_addr().unwrap()),
            su: Arc::new(Mutex::new(Su {
                duree: 3600,
                ..Su::default()
            })),
        };
        let app = Router::new()
            .route("/mcp/{partie}", post(Self::mcp))
            .route(
                "/.well-known/oauth-protected-resource/mcp/{partie}",
                get(Self::fiche),
            )
            .route("/.well-known/oauth-authorization-server", get(Self::site))
            .route("/compte/.well-known/openid-configuration", get(Self::site))
            .route("/enregistrer", post(Self::enregistrer))
            .route("/jetons", post(Self::echanger))
            .route("/oublier", post(Self::oublier))
            .with_state(f.clone());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        f
    }

    fn su(&self) -> std::sync::MutexGuard<'_, Su> {
        self.su.lock().unwrap()
    }

    fn mcp_de(&self, partie: &str) -> String {
        format!("{}/mcp/{partie}", self.url)
    }

    async fn fiche(State(f): State<Faux>, Chemin(p): Chemin<String>) -> axum::Json<Value> {
        let fiche = json!({
            "resource": f.mcp_de(&p), "authorization_servers": [f.url],
            "scopes_supported": ["lire", "tout"],
        });
        axum::Json(changer(fiche, &f.su().fiche))
    }

    async fn site(State(f): State<Faux>) -> axum::Json<Value> {
        let site = json!({
            "issuer": f.url,
            "authorization_endpoint": format!("{}/page", f.url),
            "token_endpoint": format!("{}/jetons", f.url),
            "revocation_endpoint": format!("{}/oublier", f.url),
            "registration_endpoint": format!("{}/enregistrer", f.url),
            "code_challenge_methods_supported": ["S256"],
            "authorization_response_iss_parameter_supported": true,
        });
        axum::Json(changer(site, &f.su().site))
    }

    async fn enregistrer(State(f): State<Faux>, v: axum::Json<Value>) -> axum::Json<Value> {
        let mut su = f.su();
        let sorte = v["token_endpoint_auth_method"].clone();
        su.enregistres.push(v.0);
        let id = format!("client-{}", su.enregistres.len());
        // Sans dire la façon retenue : c'est alors celle demandée.
        axum::Json(if sorte == "none" {
            json!({ "client_id": id })
        } else {
            json!({ "client_id": id, "client_secret": "secret du client" })
        })
    }

    async fn echanger(
        State(f): State<Faux>,
        h: HeaderMap,
        Form(mut q): Form<HashMap<String, String>>,
    ) -> Response {
        if let Some(a) = h.get("authorization") {
            q.insert("en-tête".into(), a.to_str().unwrap().into());
        }
        let mut su = f.su();
        if su.panne {
            return StatusCode::BAD_GATEWAY.into_response();
        }
        su.demandes.push(q.clone());
        let perdu = || {
            let e = json!({ "error": "invalid_grant" });
            (StatusCode::BAD_REQUEST, axum::Json(e)).into_response()
        };
        let portee = if q["grant_type"] == "refresh_token" {
            // Un jeton de renouvellement ne sert qu'une fois.
            if q["refresh_token"] != su.rafraichi {
                return perdu();
            }
            String::new()
        } else {
            let Some(d) = su.codes.remove(&q["code"]) else {
                return perdu();
            };
            let defi = URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(q["code_verifier"].as_bytes()));
            if defi != d["code_challenge"]
                || q["redirect_uri"] != d["redirect_uri"]
                || q.get("client_id").is_some_and(|c| *c != d["client_id"])
                || q.get("resource") != d.get("resource")
            {
                return perdu();
            }
            d.get("scope").cloned().unwrap_or_default()
        };
        axum::Json(jetons(&mut su, &portee)).into_response()
    }

    async fn oublier(State(f): State<Faux>, Form(q): Form<HashMap<String, String>>) {
        f.su().revoques.push(q["token"].clone());
    }

    async fn mcp(
        State(f): State<Faux>,
        Chemin(partie): Chemin<String>,
        h: HeaderMap,
        m: axum::Json<Value>,
    ) -> Response {
        let lu = |n: &str| h.get(n).map(|v| v.to_str().unwrap().to_string());
        let mut su = f.su();
        if let Some(code) = su.code {
            return StatusCode::from_u16(code).unwrap().into_response();
        }
        if su.ouvert {
            return axum::Json(json!({ "jsonrpc": "2.0", "id": 0, "result": {} })).into_response();
        }
        if su.acces.is_empty() || lu("authorization") != Some(format!("Bearer {}", su.acces)) {
            let ou = format!(
                "{}/.well-known/oauth-protected-resource/mcp/{partie}",
                f.url
            );
            let portee = su.portee.as_deref().unwrap_or("lire");
            let e = format!("Bearer resource_metadata=\"{ou}\", scope=\"{portee}\"");
            return (StatusCode::UNAUTHORIZED, [("www-authenticate", e)]).into_response();
        }
        let rendre = |r: Value| json!({ "jsonrpc": "2.0", "id": m["id"], "result": r });
        let methode = m["method"].as_str().unwrap();
        if methode == "initialize" {
            su.sessions += 1;
            let session = format!("s{}", su.sessions);
            let r = rendre(json!({ "protocolVersion": "2025-11-25", "capabilities": {} }));
            return ([("mcp-session-id", session)], axum::Json(r)).into_response();
        }
        if su.amnesie
            || std::mem::take(&mut su.oubli)
            || lu("mcp-session-id") != Some(format!("s{}", su.sessions))
        {
            return StatusCode::NOT_FOUND.into_response();
        }
        assert_eq!(lu("mcp-protocol-version").as_deref(), Some("2025-11-25"));
        let session = su.sessions;
        if methode == "notifications/initialized" {
            su.prets.push(session);
        } else if !su.prets.contains(&session) {
            return StatusCode::BAD_REQUEST.into_response();
        }
        let r = match methode {
            "tools/list" => json!({ "tools": [
                { "name": "chercher", "annotations": { "readOnlyHint": true } },
                { "name": "ecrire", "annotations": { "readOnlyHint": false } },
                { "name": "muet" },
            ] }),
            "tools/call" => {
                let outil = m["params"]["name"].as_str().unwrap().to_string();
                su.appels.push((partie, outil.clone()));
                json!({
                    "content": [{ "type": "text", "text": format!("{outil} fait") }],
                    "isError": outil == "casser",
                })
            }
            _ => return StatusCode::ACCEPTED.into_response(),
        };
        // Une demande du service, qui porte le numéro de celle de l'agent.
        let bavard = json!({ "jsonrpc": "2.0", "id": m["id"], "method": "ping" });
        let flux = format!("data: {bavard}\n\ndata: {}\n\n", rendre(r));
        ([("content-type", "text/event-stream")], flux).into_response()
    }

    /// L'humain accepte sur la page : où le service le renvoie.
    fn accepter(&self, page: &str) -> String {
        let u = reqwest::Url::parse(page).unwrap();
        assert!(page.starts_with(&format!("{}/page?", self.url)), "{page}");
        let q: HashMap<String, String> = u.query_pairs().into_owned().collect();
        assert_eq!(q["code_challenge_method"], "S256");
        let mut su = self.su();
        let code = format!("code-{}", su.demandes.len());
        let retour = format!(
            "{}?code={code}&state={}&iss={}",
            q["redirect_uri"],
            q["state"],
            self.url.replace(':', "%3A").replace('/', "%2F")
        );
        su.codes.insert(code, q);
        retour
    }
}

impl Env {
    async fn sur_services(&self, methode: &str, reste: &str, corps: Value) -> (u16, Value) {
        let r = http()
            .request(
                methode.parse().unwrap(),
                format!("http://{}/api/services{reste}", self.host),
            )
            .header("x-binome-token", TOKEN)
            .json(&corps)
            .send()
            .await
            .unwrap();
        let code = r.status().as_u16();
        let t = r.text().await.unwrap();
        (code, serde_json::from_str(&t).unwrap_or(json!(t)))
    }

    async fn service(&self, id: &str) -> Value {
        let (code, v) = self.sur_services("GET", "", json!(null)).await;
        assert_eq!(code, 200, "{v}");
        let l = v["services"].as_array().unwrap();
        l.iter()
            .find(|s| s["id"] == id)
            .cloned()
            .unwrap_or_default()
    }

    async fn page_de(&self, id: &str, voulu: Value) -> String {
        let (code, v) = self
            .sur_services("POST", &format!("/{id}/relier"), voulu)
            .await;
        assert_eq!(code, 200, "{v}");
        v["page"].as_str().unwrap().to_string()
    }

    /// Le navigateur de l'humain arrive, sans jeton.
    async fn arriver(&self, retour: &str) -> (u16, String) {
        let r = http().get(retour).send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    /// Relie d'un bout à l'autre.
    async fn relier(&self, f: &Faux, id: &str, voulu: Value) {
        let page = self.page_de(id, voulu).await;
        let (code, dit) = self.arriver(&f.accepter(&page)).await;
        assert_eq!(code, 200, "{dit}");
        assert!(dit.contains("est relié"), "{dit}");
    }

    /// Un message de l'agent, par ce que sa session a reçu.
    async fn a_service(&self, agent: &str, nom: &str, message: Value) -> (u16, Value) {
        let r = http()
            .post(format!(
                "http://{}/api/projects/{}/services/{nom}/mcp?agent={agent}",
                self.host, self.project
            ))
            .header("x-binome-token", TOKEN)
            .json(&message)
            .send()
            .await
            .unwrap();
        let code = r.status().as_u16();
        let t = r.text().await.unwrap();
        (code, serde_json::from_str(&t).unwrap_or(json!(t)))
    }

    async fn ouvrir(&self, agent: &str, nom: &str) {
        let (_, v) = self
            .a_service(
                agent,
                nom,
                json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {} }),
            )
            .await;
        assert_eq!(v["result"]["protocolVersion"], "2025-11-25", "{v}");
        let pret = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert_eq!(self.a_service(agent, nom, pret).await, (202, json!("")));
    }

    async fn outil(&self, agent: &str, nom: &str, outil: &str) -> Value {
        self.a_service(agent, nom, appel(outil)).await.1
    }
}

fn appel(outil: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": outil, "arguments": {} } })
}

fn fait(v: &Value, outil: &str) {
    assert_eq!(
        v["result"]["content"][0]["text"],
        format!("{outil} fait"),
        "{v}"
    );
}

fn refuse(v: &Value, attendu: &str) {
    let dit = v["error"]["message"].as_str().unwrap_or_default();
    assert!(dit.contains(attendu), "{v}");
}

fn adresses(f: &Faux) -> Adresses {
    Adresses {
        google: f.url.clone(),
        gmail: f.mcp_de("gmail"),
        agenda: f.mcp_de("agenda"),
        drive: f.mcp_de("drive"),
        notion: f.mcp_de("notion"),
    }
}

/// Un projet, un trousseau en mémoire, un faux service.
async fn relie() -> (Env, Faux) {
    let e = env(two_agents()).await;
    e.memory_vault();
    let f = Faux::lancer().await;
    e.state.set_services(adresses(&f));
    (e, f)
}

#[tokio::test]
async fn un_service_se_relie_par_sa_page_et_ses_outils_vont_aux_agents() {
    let e = env_mcp(two_agents()).await;
    e.memory_vault();
    let f = Faux::lancer().await;
    e.state.set_services(adresses(&f));
    assert_eq!(e.service("notion").await["relie"], false);

    let page = e.page_de("notion", json!({ "tous": true })).await;
    assert_eq!(e.service("notion").await["attend"], true);
    let retour = f.accepter(&page);
    assert!(retour.starts_with(&format!("http://{}{RETOUR}?", e.host)));
    let (code, dit) = e.arriver(&retour).await;
    assert_eq!(code, 200, "{dit}");
    assert!(dit.contains("<h1>Notion est relié</h1>"), "{dit}");

    let vu = e.service("notion").await;
    assert_eq!(
        (
            &vu["relie"],
            &vu["attend"],
            &vu["ecriture"],
            &vu["tous"],
            &vu["aRelier"]
        ),
        (
            &json!(true),
            &json!(false),
            &json!(false),
            &json!(true),
            &json!(false)
        )
    );
    assert_eq!(vu["compte"], "ada@exemple.fr");
    assert_eq!(vu["parties"][0]["reliee"], true);
    assert_eq!(vu["client"], false, "rien n'a été créé à la main");
    {
        let su = f.su();
        let c = &su.enregistres[0];
        assert_eq!(c["client_name"], "Binome");
        assert_eq!(
            c["redirect_uris"],
            json!([format!("http://{}{RETOUR}", e.host)])
        );
        assert_eq!(su.demandes[0]["resource"], f.mcp_de("notion"));
    }

    // Un vrai pont, lancé par le faux harness, après celui de Binome.
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let session = &e.sessions()[0];
    let recus = session["mcpServers"].as_array().unwrap();
    assert_eq!(recus[0]["name"], "binome");
    assert_eq!(recus[1]["name"], "notion");
    let url = recus[1]["args"][2].as_str().unwrap();
    assert!(url.contains("/services/notion/mcp?agent=a1"), "{url}");
    let consigne = &e.prompts_of("Assistant")[0][0];
    assert!(consigne.contains("serveurs MCP : notion."), "{consigne}");

    // Le jeton d'un agent n'ouvre ni la porte d'un autre, ni les réglages.
    let jeton = recus[1]["args"][4].as_str().unwrap();
    let lire = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} });
    for (adresse, code) in [
        (url.to_string(), 200),
        (url.replace("agent=a1", "agent=a2"), 401),
        (format!("http://{}/api/services/notion/relier", e.host), 401),
    ] {
        let r = http()
            .post(&adresse)
            .header("x-binome-token", jeton)
            .json(&lire)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), code, "{adresse}");
    }

    // L'accès n'est nulle part, sauf dans le trousseau.
    let ecrit = e.everything_written();
    let su = f.su();
    assert!(!ecrit.contains(&su.acces) && !ecrit.contains(&su.rafraichi));
}

#[tokio::test]
async fn en_lecture_seule_un_agent_ne_peut_que_lire() {
    let (e, f) = relie().await;
    e.relier(&f, "notion", json!({ "tous": true })).await;
    // Sans avoir demandé la liste : le moteur la demande lui-même.
    fait(&e.outil("a1", "notion", "chercher").await, "chercher");
    for non in ["ecrire", "muet", "inconnu"] {
        refuse(&e.outil("a1", "notion", non).await, "lecture seule");
    }
    let liste = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
    let (_, v) = e.a_service("a1", "notion", liste.clone()).await;
    let noms = |v: &Value| -> Vec<String> {
        let l = v["result"]["tools"].as_array().unwrap();
        l.iter()
            .map(|o| o["name"].as_str().unwrap().into())
            .collect()
    };
    assert_eq!(noms(&v), ["chercher"]);
    // Le journal d'audit garde ce qui est demandé, et ce qui est refusé.
    let audit = e.audit("kind=tool").await;
    let vus: Vec<_> = audit
        .iter()
        .map(|a| {
            (
                a["action"].as_str().unwrap(),
                a["outcome"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(vus.len(), 4, "{audit:?}");
    assert_eq!(vus[3], ("notion : chercher", "ok"));
    assert_eq!(vus[0].0, "notion : inconnu");
    assert!(
        vus[0]
            .1
            .starts_with("erreur : « inconnu » n'est pas permis")
    );
    // Une liste de messages ne passe pas à côté, ni un appel sans numéro.
    let (_, v) = e.a_service("a1", "notion", json!([appel("ecrire")])).await;
    refuse(&v, "Un seul message");
    assert_eq!(v["error"]["code"], -32600);
    let non = e.outil("a1", "notion", "ecrire").await;
    assert_eq!(non["error"]["code"], -32603);
    let abime = http()
        .post(format!(
            "http://{}/api/projects/{}/services/notion/mcp?agent=a1",
            e.host, e.project
        ))
        .header("x-binome-token", TOKEN)
        .body("{")
        .send()
        .await
        .unwrap();
    let abime: Value = abime.json().await.unwrap();
    assert_eq!(abime["error"]["code"], -32700);
    let mut sans = appel("ecrire");
    sans.as_object_mut().unwrap().remove("id");
    assert_eq!(e.a_service("a1", "notion", sans).await.0, 202);
    assert_eq!(f.su().appels, [("notion".into(), "chercher".into())]);

    let risques = async || {
        let r = http()
            .get(format!(
                "http://{}/api/projects/{}/risques",
                e.host, e.project
            ))
            .header("x-binome-token", TOKEN)
            .send()
            .await
            .unwrap();
        r.text().await.unwrap()
    };
    let y_ecrit = "il écrit dans ses services reliés";
    assert!(!risques().await.contains(y_ecrit));

    // L'humain permet l'écriture.
    e.relier(&f, "notion", json!({ "tous": true, "ecriture": true }))
        .await;
    assert_eq!(e.service("notion").await["ecriture"], true);
    let dit = risques().await;
    assert!(
        dit.contains(y_ecrit) && dit.contains("services reliés notion"),
        "{dit}"
    );
    e.ouvrir("a1", "notion").await;
    fait(&e.outil("a1", "notion", "ecrire").await, "ecrire");
    let (_, v) = e.a_service("a1", "notion", liste).await;
    assert_eq!(noms(&v), ["chercher", "ecrire", "muet"]);
    // Un outil qui échoue rend ses mots, et le journal le dit.
    fait(&e.outil("a1", "notion", "casser").await, "casser");
    let audit = e.audit("kind=tool").await;
    assert_eq!(audit[0]["outcome"], "erreur : casser fait");
    // Le même client, sans s'enregistrer deux fois.
    assert_eq!(f.su().enregistres.len(), 1);
}

#[tokio::test]
async fn un_service_ne_va_qu_aux_agents_choisis() {
    let (e, f) = relie().await;
    e.relier(&f, "notion", json!({ "ecriture": true })).await;
    refuse(
        &e.outil("a1", "notion", "chercher").await,
        "ne te donne plus",
    );
    let choisir = |mcp: Value| {
        let mut a1 = agent("a1", "Assistant");
        a1["mcp"] = mcp;
        json!({ "agents": [a1, agent("a2", "Critique")] })
    };
    e.put_project(choisir(json!(["notion"]))).await;
    e.ouvrir("a1", "notion").await;
    fait(&e.outil("a1", "notion", "chercher").await, "chercher");
    refuse(
        &e.outil("a2", "notion", "chercher").await,
        "ne te donne plus",
    );
    // Retiré en cours de route : aussitôt.
    e.put_project(choisir(json!([]))).await;
    refuse(
        &e.outil("a1", "notion", "chercher").await,
        "ne te donne plus",
    );
    assert_eq!(e.a_service("absent", "notion", appel("x")).await.0, 404);
}

#[tokio::test]
async fn un_retour_ne_sert_qu_une_fois_et_seulement_pour_la_demande() {
    let (e, f) = relie().await;
    let retour = format!("http://{}{RETOUR}", e.host);
    for faux in ["", "?state=&code=x", "?state=devine&code=x"] {
        let (code, dit) = e.arriver(&format!("{retour}{faux}")).await;
        assert_eq!(code, 400);
        assert!(dit.contains("plus valable"), "{dit}");
    }

    // Une réponse d'un autre site, ou qui ne dit pas d'où elle vient.
    let oui = f.accepter(&e.page_de("notion", json!({})).await);
    let ailleurs = oui.replace("iss=http", "iss=https");
    let (code, dit) = e.arriver(&ailleurs).await;
    assert_eq!(code, 400);
    assert!(dit.contains("ne vient pas du service"), "{dit}");
    let vu = e.service("notion").await;
    assert_eq!(
        (&vu["attend"], &vu["relie"]),
        (&json!(false), &json!(false))
    );
    assert!(vu["erreur"].as_str().unwrap().contains("ne vient pas"));
    for usee in [oui, format!("{retour}?state=&code=x")] {
        let (_, dit) = e.arriver(&usee).await;
        assert!(dit.contains("plus valable"), "usée : {dit}");
    }
    let oui = f.accepter(&e.page_de("notion", json!({})).await);
    // Un état deviné n'use pas la vraie demande.
    assert_eq!(e.arriver(&format!("{retour}?state=devine")).await.0, 400);
    assert_eq!(e.service("notion").await["attend"], true);
    let (code, _) = e.arriver(oui.split("&iss").next().unwrap()).await;
    assert_eq!(code, 400);
    assert!(f.su().demandes.is_empty(), "aucun code échangé");

    // L'humain refuse, ou le service se plaint : ses mots, sans balises.
    for (suite, attendu) in [
        ("error=access_denied", "Tu as refusé l"),
        ("error=x&error_description=%3Cb%3Enon", "&lt;b&gt;non"),
        ("error=en_panne", "Notion répond : en_panne"),
    ] {
        let oui = f.accepter(&e.page_de("notion", json!({})).await);
        let (code, dit) = e.arriver(&format!("{oui}&{suite}")).await;
        assert_eq!(code, 400);
        assert!(dit.contains(attendu), "{dit}");
    }

    // Un code que le service ne connaît pas.
    let oui = f.accepter(&e.page_de("notion", json!({})).await);
    let (_, dit) = e.arriver(&oui.replace("code=code", "code=faux")).await;
    assert!(dit.contains("a refusé cette connexion"), "{dit}");

    // Un serveur du même nom, ajouté pendant que l'humain était sur la page.
    let oui = f.accepter(&e.page_de("notion", json!({})).await);
    let meme =
        json!([{ "name": "notion", "kind": "http", "url": "https://a.fr", "everyone": true }]);
    e.put_settings(|s| s["mcpServers"] = meme).await;
    let (_, dit) = e.arriver(&oui).await;
    assert!(dit.contains("s'appelle déjà"), "{dit}");
    assert_eq!(e.service("notion").await["relie"], false);
    e.put_settings(|s| s["mcpServers"] = json!([])).await;
    // Annulée : plus rien n'attend.
    let oui = f.accepter(&e.page_de("notion", json!({})).await);
    let (_, v) = e
        .sur_services("DELETE", "/notion/relier", json!(null))
        .await;
    assert_eq!(v["services"][1]["attend"], false);
    assert_eq!(e.arriver(&oui).await.0, 400);

    let oui = f.accepter(&e.page_de("notion", json!({})).await);
    assert_eq!(e.arriver(&oui).await.0, 200);
    assert_eq!(e.arriver(&oui).await.0, 400);
    assert_eq!(e.service("notion").await["erreur"], Value::Null);
}

#[tokio::test]
async fn un_acces_se_renouvelle_une_seule_fois_pour_tous() {
    let (e, f) = relie().await;
    f.su().duree = 60;
    e.relier(&f, "notion", json!({ "tous": true, "ecriture": true }))
        .await;
    f.su().duree = 3600;
    e.ouvrir("a1", "notion").await;
    assert_eq!(f.su().demandes.len(), 2, "renouvelé avant sa fin");
    assert_eq!(f.su().demandes[1]["refresh_token"], "suite-secrete-1");
    assert_eq!(f.su().demandes[1]["resource"], f.mcp_de("notion"));

    // Le service l'a retiré avant l'heure : plusieurs appels à la fois.
    f.su().acces = "autre".into();
    let (a, b, c) = tokio::join!(
        e.outil("a1", "notion", "chercher"),
        e.outil("a1", "notion", "chercher"),
        e.outil("a1", "notion", "ecrire")
    );
    fait(&a, "chercher");
    fait(&b, "chercher");
    fait(&c, "ecrire");
    assert_eq!(f.su().demandes.len(), 3, "un seul renouvellement");

    // Le service a oublié la conversation : elle se rouvre.
    f.su().oubli = true;
    fait(&e.outil("a1", "notion", "chercher").await, "chercher");
    f.su().amnesie = true;
    refuse(
        &e.outil("a1", "notion", "chercher").await,
        "Notion a fermé la conversation",
    );
    f.su().amnesie = false;

    // Relié de nouveau pendant que l'agent travaille : il continue.
    let voulu = json!({ "tous": true, "ecriture": true });
    e.relier(&f, "notion", voulu).await;
    fait(&e.outil("a1", "notion", "ecrire").await, "ecrire");

    // Tout autre refus du service se dit.
    for (code, attendu) in [
        (403, "ne permet pas cela"),
        (302, "changé d'adresse"),
        (500, "autre chose que prévu (code 500)"),
        (404, "autre chose que prévu (code 404)"),
        (401, "refuse l'accès"),
    ] {
        f.su().code = Some(code);
        let ouvrir = json!({ "jsonrpc": "2.0", "id": 7, "method": "initialize", "params": {} });
        refuse(&e.a_service("a1", "notion", ouvrir).await.1, attendu);
    }
}

#[tokio::test]
async fn une_panne_ne_perd_rien_et_un_acces_retire_se_dit() {
    let (e, f) = relie().await;
    f.su().duree = 60;
    e.relier(&f, "notion", json!({ "tous": true, "ecriture": true }))
        .await;
    // En panne : l'accès vaut encore une minute.
    f.su().panne = true;
    e.ouvrir("a1", "notion").await;
    fait(&e.outil("a1", "notion", "chercher").await, "chercher");
    f.su().acces = "autre".into();
    refuse(&e.outil("a1", "notion", "chercher").await, "erreur 502");
    assert_eq!(e.service("notion").await["aRelier"], false);
    f.su().panne = false;

    // Retiré pour de bon : à relier, sans redemander sans fin.
    f.su().rafraichi = "autre".into();
    refuse(
        &e.outil("a1", "notion", "chercher").await,
        "« Notion » n'est plus relié : l'humain doit le relier",
    );
    let demandes = f.su().demandes.len();
    refuse(
        &e.outil("a1", "notion", "chercher").await,
        "n'est plus relié",
    );
    assert_eq!(f.su().demandes.len(), demandes);
    let vu = e.service("notion").await;
    assert_eq!((&vu["aRelier"], &vu["relie"]), (&json!(true), &json!(true)));
    assert_eq!(vu["compte"], "ada@exemple.fr");

    f.su().duree = 3600;
    e.relier(&f, "notion", json!({ "tous": true, "ecriture": true }))
        .await;
    assert_eq!(e.service("notion").await["aRelier"], false);
    e.ouvrir("a1", "notion").await;
    fait(&e.outil("a1", "notion", "chercher").await, "chercher");
}

#[tokio::test]
async fn google_demande_un_identifiant_puis_rend_ce_qui_est_permis() {
    let (e, f) = relie().await;
    f.su().site = json!({ "registration_endpoint": null });
    assert_eq!(e.service("google").await["client"], false);
    let (code, v) = e.sur_services("POST", "/google/relier", json!({})).await;
    assert_eq!((code, v), (400, json!("Choisis au moins une partie.")));
    let tout = json!({ "parties": ["gmail", "agenda", "drive"], "tous": true });
    let (code, v) = e.sur_services("POST", "/google/relier", tout.clone()).await;
    assert_eq!(code, 409);
    assert!(v.as_str().unwrap().contains("identifiant"), "{v}");
    let (_, v) = e.sur_services("GET", "", json!(null)).await;
    assert!(
        v["google"]["page"]
            .as_str()
            .unwrap()
            .contains("clientType=desktop")
    );
    assert_eq!(
        (&v["google"]["retour"], &v["aColler"]),
        (&json!(null), &json!(false))
    );

    // L'humain décoche l'agenda sur la page de Google.
    let g = "https://www.googleapis.com/auth";
    f.su().permis = Some(format!("openid {g}/gmail.readonly {g}/drive.readonly"));
    let mut avec = tout.clone();
    avec["client"] = json!({ "id": " moi.apps ", "secret": " tres-secret-1 " });
    let page = e.page_de("google", avec).await;
    let lue: HashMap<String, String> = reqwest::Url::parse(&page)
        .unwrap()
        .query_pairs()
        .into_owned()
        .collect();
    assert_eq!(lue["client_id"], "moi.apps");
    assert_eq!(lue["access_type"], "offline");
    assert!(!lue.contains_key("resource"));
    let portees: Vec<&str> = lue["scope"].split(' ').collect();
    assert!(portees.contains(&"email") && portees.contains(&&*format!("{g}/gmail.readonly")));
    assert!(!lue["scope"].contains("compose"), "lecture seule");
    let (code, dit) = e.arriver(&f.accepter(&page)).await;
    assert_eq!(code, 200, "{dit}");
    assert_eq!(f.su().demandes[0]["client_secret"], "tres-secret-1");
    let vu = e.service("google").await;
    let reliees: Vec<_> = vu["parties"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| &p["reliee"])
        .collect();
    assert_eq!(reliees, [&json!(true), &json!(false), &json!(true)]);
    assert_eq!(vu["client"], true);
    fait(&e.outil("a1", "drive", "chercher").await, "chercher");
    fait(&e.outil("a1", "gmail", "chercher").await, "chercher");
    refuse(
        &e.outil("a1", "agenda", "chercher").await,
        "ne te donne plus",
    );
    assert_eq!(f.su().appels[0].0, "drive");
    assert!(!e.everything_written().contains("tres-secret-1"));

    // Plus tard, l'écriture : l'identifiant n'est pas redemandé.
    f.su().permis = None;
    let page = e
        .page_de("google", json!({ "parties": ["gmail"], "ecriture": true }))
        .await;
    assert!(page.contains("client_id=moi.apps") && page.contains("gmail.compose"));
    assert_eq!(e.arriver(&f.accepter(&page)).await.0, 200);
    let vu = e.service("google").await;
    assert_eq!(
        (&vu["ecriture"], &vu["tous"]),
        (&json!(true), &json!(false))
    );
    assert_eq!(vu["parties"][2]["reliee"], false);

    // Rien de permis : rien ne change.
    f.su().permis = Some("openid".into());
    let page = e.page_de("google", json!({ "parties": ["drive"] })).await;
    let (code, dit) = e.arriver(&f.accepter(&page)).await;
    assert_eq!(code, 400);
    assert!(dit.contains("Rien n'a été permis"), "{dit}");
    assert_eq!(e.service("google").await["parties"][0]["reliee"], true);
}

#[tokio::test]
async fn un_autre_service_se_relie_par_son_adresse_et_s_oublie() {
    let (e, f) = relie().await;
    let voulu = json!({ "adresse": f.mcp_de("suivi"), "tous": true, "ecriture": true });
    for (id, corps, code, attendu) in [
        ("github", voulu.clone(), 400, "est pris"),
        ("suivi", json!({}), 400, "Donne l'adresse"),
        ("Suivi!", voulu.clone(), 400, "minuscules"),
        (
            "suivi",
            json!({ "adresse": format!("{}/rien", f.url) }),
            409,
            "vérifie son chemin",
        ),
        (
            "suivi",
            json!({ "adresse": "http://exemple.invalid" }),
            409,
            "https://",
        ),
    ] {
        let (c, v) = e
            .sur_services("POST", &format!("/{id}/relier"), corps)
            .await;
        assert_eq!(c, code, "{id} {v}");
        assert!(v.as_str().unwrap().contains(attendu), "{id} {v}");
    }
    // Le nom d'un serveur MCP déjà là.
    let deja =
        json!([{ "name": "Suivi", "kind": "http", "url": "https://a.fr", "everyone": true }]);
    e.put_settings(|s| s["mcpServers"] = deja).await;
    let (c, v) = e.sur_services("POST", "/suivi/relier", voulu.clone()).await;
    assert_eq!(c, 409);
    assert!(
        v.as_str().unwrap().contains("s'appelle déjà « Suivi »"),
        "{v}"
    );
    e.put_settings(|s| s["mcpServers"] = json!([])).await;

    // Une demande en cours se voit, même d'un service encore inconnu.
    let page = e.page_de("suivi", voulu.clone()).await;
    assert_eq!(e.service("suivi").await["attend"], true);
    assert_eq!(e.arriver(&f.accepter(&page)).await.0, 200);
    let vu = e.service("suivi").await;
    assert_eq!(vu["nom"], "suivi");
    assert_eq!((&vu["livre"], &vu["relie"]), (&json!(false), &json!(true)));
    e.ouvrir("a2", "suivi").await;
    fait(&e.outil("a2", "suivi", "ecrire").await, "ecrire");
    // Relié de nouveau sans redonner l'adresse.
    e.relier(&f, "suivi", json!({ "tous": true })).await;

    // La page des réglages ne peut ni le retirer, ni en inventer un.
    e.put_settings(|s| {
        s["mcpServers"] = json!([{ "name": "volé", "kind": "service", "connexion": "suivi", "ecriture": true, "everyone": true }]);
    })
    .await;
    let l = e.state.store().settings().unwrap().mcp_servers;
    assert_eq!((l.len(), l[0].name.as_str()), (1, "suivi"));
    // L'essai des réglages passe par le relais.
    let essai = http()
        .post(format!("http://{}/api/serveurs-mcp/essai", e.host))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "serveur": l[0] }))
        .send()
        .await
        .unwrap();
    let dit: Value = essai.json().await.unwrap();
    assert_eq!(
        dit["outils"],
        json!([{ "nom": "chercher", "description": "" }])
    );

    let (code, v) = e.sur_services("DELETE", "/suivi", json!(null)).await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(e.service("suivi").await, Value::Null);
    assert!(e.state.store().settings().unwrap().mcp_servers.is_empty());
    refuse(
        &e.outil("a2", "suivi", "chercher").await,
        "ne te donne plus",
    );
    let derniere = f.su().rafraichi.clone();
    for _ in 0..100 {
        if f.su().revoques == [derniere.clone()] {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("accès jamais rendu : {:?}", f.su().revoques);
}

#[tokio::test]
async fn d_un_autre_appareil_seul_le_proprietaire_relie() {
    let l = loin().await;
    let vault = l.e.memory_vault();
    let f = Faux::lancer().await;
    l.e.state.set_services(adresses(&f));
    l.activer().await;
    let autre = l.associer("Tablette").await;
    let (code, _) = l.api(&autre, "GET", "/api/services", json!(null)).await;
    assert_eq!(code, 403);
    let sien = l.associer_le_sien("Téléphone").await;

    // Relié d'abord du PC : le retour change, Notion doit le savoir ; Google
    // garde l'identifiant créé à la main.
    l.e.relier(&f, "notion", json!({})).await;
    let client =
        json!({ "parties": ["drive"], "client": { "id": "moi", "secret": "tres-secret" } });
    l.e.relier(&f, "google", client).await;
    let corps = json!({ "parties": ["drive"] });
    let (code, v) = l
        .api(&sien, "POST", "/api/services/google/relier", corps)
        .await;
    assert_eq!(code, 200, "{v}");
    assert!(v.contains("client_id=moi&"), "{v}");
    assert_eq!(f.su().enregistres.len(), 1);
    // L'accès a un nom : le service y renvoie tout droit.
    let (code, v) = l
        .api(&sien, "POST", "/api/services/notion/relier", json!({}))
        .await;
    assert_eq!(code, 200, "{v}");
    let page = super::fichiers::json_de(&v)["page"]
        .as_str()
        .unwrap()
        .to_string();
    let retour = f.accepter(&page);
    assert_eq!(f.su().enregistres.len(), 2);
    let origine = format!("https://{NOM}:{}{RETOUR}?", l.port);
    assert!(retour.starts_with(&origine), "{retour}");
    let (_, v) = l.api(&sien, "GET", "/api/services", json!(null)).await;
    let v = super::fichiers::json_de(&v);
    assert_eq!(v["aColler"], false);
    assert_eq!(v["google"]["retour"], origine.trim_end_matches('?'));
    assert!(
        v["google"]["page"]
            .as_str()
            .unwrap()
            .contains("clientType=web")
    );
    let chemin = &retour[retour.find(RETOUR).unwrap()..];
    let (code, dit) = l.api("", "GET", chemin, json!(null)).await;
    assert_eq!(code, 200, "{dit}");
    drop(vault);
}

#[tokio::test]
async fn l_adresse_de_retour_se_colle_quand_la_page_ne_s_ouvre_pas() {
    let (e, f) = relie().await;
    let oui = f.accepter(&e.page_de("notion", json!({})).await);
    for non in [
        "",
        "bonjour",
        "https://exemple.fr/?state=a",
        &oui.replace("retour", "rat"),
    ] {
        let (code, v) = e
            .sur_services("POST", "/coller", json!({ "adresse": non }))
            .await;
        assert_eq!(code, 400, "{non}");
        assert!(v.as_str().unwrap().contains("copie-la en entier"), "{v}");
    }
    let (code, v) = e
        .sur_services("POST", "/coller", json!({ "adresse": format!(" {oui}\n") }))
        .await;
    assert_eq!(code, 200, "{v}");
    assert_eq!(v["services"][1]["relie"], true);
    let (code, v) = e
        .sur_services("POST", "/coller", json!({ "adresse": oui }))
        .await;
    assert_eq!(code, 409, "{v}");
}

/// Demande à relier `suivi` et rend le refus.
async fn refus_de(e: &Env, adresse: &str) -> String {
    let voulu = json!({ "adresse": adresse });
    let (code, v) = e.sur_services("POST", "/suivi/relier", voulu).await;
    assert_eq!(code, 409, "{v}");
    v.as_str().unwrap().to_string()
}

#[tokio::test]
async fn un_service_douteux_ne_se_relie_pas() {
    let (e, f) = relie().await;
    let suivi = f.mcp_de("suivi");
    let rien = json!({ "authorization_servers": [format!("{}/rien", f.url)] });
    for (fiche, site, attendu) in [
        (
            json!({ "resource": "https://ailleurs.fr/mcp" }),
            json!({}),
            "sous une autre adresse",
        ),
        (
            json!({}),
            json!({ "issuer": "https://ailleurs.fr" }),
            "sous un autre nom",
        ),
        (
            json!({}),
            json!({ "code_challenge_methods_supported": ["plain"] }),
            "PKCE",
        ),
        (
            json!({}),
            json!({ "token_endpoint": null }),
            "ne donne pas sa page",
        ),
        (
            json!({}),
            json!({ "token_endpoint": "http://ailleurs.fr/jetons" }),
            "https://",
        ),
        (
            json!({}),
            json!({ "registration_endpoint": null }),
            "crée un identifiant",
        ),
        (rien, json!({}), "ne dit pas comment"),
    ] {
        f.su().fiche = fiche;
        f.su().site = site;
        let dit = refus_de(&e, &suivi).await;
        assert!(dit.contains(attendu), "{attendu} : {dit}");
    }

    // Un serveur sans connexion se règle ailleurs, sauf s'il en annonce une.
    f.su().site = json!({ "issuer": "https://ailleurs.fr" });
    for (ouvert, annonce, attendu) in [
        (true, true, "sous un autre nom"),
        (true, false, "ne demande aucune connexion"),
        (false, false, "sous un autre nom"),
    ] {
        f.su().ouvert = ouvert;
        let qui = annonce.then(|| vec![f.url.clone()]);
        f.su().fiche = json!({ "authorization_servers": qui });
        let dit = refus_de(&e, &suivi).await;
        assert!(dit.contains(attendu), "{attendu} : {dit}");
    }
    let muet = tokio::net::TcpSocket::new_v4().unwrap();
    muet.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let adresse = format!("http://{}/mcp", muet.local_addr().unwrap());
    assert_eq!(refus_de(&e, &adresse).await, "127.0.0.1 ne répond pas.");
}

#[tokio::test]
async fn binome_se_presente_comme_le_service_le_veut() {
    let (e, f) = relie().await;
    let suivi = f.mcp_de("suivi");
    // Le site qui connecte peut avoir un chemin, et proposer un accès qui dure.
    let compte = format!("{}/compte", f.url);
    f.su().fiche = json!({ "authorization_servers": [compte] });
    for (i, (sortes, choisie, portees)) in [
        (
            json!(["client_secret_basic", "none"]),
            "none",
            json!(["offline_access"]),
        ),
        (
            json!(["client_secret_basic", "client_secret_post"]),
            "client_secret_post",
            json!(["lire", "offline_access"]),
        ),
        (
            json!(["client_secret_basic"]),
            "client_secret_basic",
            json!([]),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        f.su().site = json!({
            "issuer": compte, "scopes_supported": portees,
            "authorization_response_iss_parameter_supported": false,
            "token_endpoint_auth_methods_supported": sortes,
        });
        let voulu = json!({ "adresse": suivi });
        let page = e.page_de(&format!("suivi-{i}"), voulu).await;
        assert_eq!(page.contains("scope=lire+offline_access"), i < 2, "{page}");
        let retour = f.accepter(&page);
        let (code, dit) = e.arriver(retour.split("&iss").next().unwrap()).await;
        assert_eq!(code, 200, "{choisie} : {dit}");
        let su = f.su();
        assert_eq!(su.enregistres[i]["token_endpoint_auth_method"], choisie);
        let d = &su.demandes[i];
        let secret = d.get("client_secret").map(String::as_str);
        assert_eq!(secret, (i == 1).then_some("secret du client"));
        let code = base64::engine::general_purpose::STANDARD.encode("client-3:secret+du+client");
        let entete = (i == 2).then(|| format!("Basic {code}"));
        assert_eq!(d.get("en-tête"), entete.as_ref());
    }

    // Le même nom vers un autre site : Binome s'y présente aussi.
    let autre = Faux::lancer().await;
    let voulu = json!({ "adresse": autre.mcp_de("suivi") });
    e.page_de("suivi-0", voulu).await;
    assert_eq!(autre.su().enregistres.len(), 1);

    // Un accès qui dure, déjà demandé par le serveur : une fois suffit.
    f.su().site["scopes_supported"] = json!(["lire", "offline_access"]);
    f.su().portee = Some("offline_access lire".into());
    let page = e.page_de("suivi-0", json!({ "adresse": suivi })).await;
    assert!(page.contains("scope=offline_access+lire&"), "{page}");
}

#[tokio::test]
async fn un_acces_qui_ne_se_renouvelle_pas_sert_jusqu_a_sa_fin() {
    let (e, f) = relie().await;
    f.su().sans_suite = true;
    f.su().duree = 60;
    let voulu = json!({ "tous": true, "ecriture": true });
    e.relier(&f, "notion", voulu).await;
    fait(&e.outil("a1", "notion", "chercher").await, "chercher");
    assert_eq!(f.su().demandes.len(), 1);
    f.su().acces = "autre".into();
    refuse(
        &e.outil("a1", "notion", "chercher").await,
        "n'est plus relié",
    );
    assert_eq!(e.service("notion").await["aRelier"], true);
}

#[tokio::test]
async fn chaque_fil_a_sa_conversation_avec_le_service() {
    let (e, f) = relie().await;
    e.relier(&f, "notion", json!({ "tous": true })).await;
    let mut c = e.join("Maître").await;
    let un = fil(&mut c, "Un", &["a1"]).await;
    e.ouvrir("a1", "notion").await;
    fait(&e.outil("a1", "notion", "chercher").await, "chercher");
    e.ouvrir(&format!("a1&fil={un}"), "notion").await;
    let avant = f.su().sessions;
    // Celle d'ici n'a pas été remplacée par celle du fil. Ce faux service n'en
    // garde qu'une : il demande de la rouvrir.
    fait(&e.outil("a1", "notion", "chercher").await, "chercher");
    assert_eq!(f.su().sessions, avant + 1);
}

#[tokio::test]
async fn pendant_un_plan_un_service_ne_fait_que_lire() {
    let (e, f) = relie().await;
    e.relier(&f, "notion", json!({ "tous": true, "ecriture": true }))
        .await;
    let mut c = e.join("Maître").await;
    c.send(json!({ "type": "say", "channel": "fil", "text": "sois lent", "plan": true }))
        .await;
    c.expect("il prépare son plan", is_state("a1", "thinking"))
        .await;
    fait(&e.outil("a1", "notion", "chercher").await, "chercher");
    refuse(&e.outil("a1", "notion", "ecrire").await, "mode plan");
    // Critique, lui, ne prépare rien.
    fait(&e.outil("a2", "notion", "ecrire").await, "ecrire");
    c.send(json!({ "type": "stop", "agentId": "a1" })).await;
    c.expect("arrêt", is_message("Assistant", "cancelled"))
        .await;
}
