//! Serveurs MCP ajoutés par l'humain (`docs/serveurs-mcp.md`) : qui les
//! reçoit, secrets, réseau filtré, harness qui ne sait pas les joindre.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use binome_store::coffre::{Trousseau, TrousseauMemoire};
use binome_store::reseau::NetworkMode;

use super::*;

const VALEUR: &str = "cle-secrete-0123";

/// Une commande qui n'existe pas : le faux harness note le serveur reçu et
/// continue sans lui.
fn commande(nom: &str, everyone: bool) -> Value {
    json!({
        "name": nom, "kind": "command", "command": "/absent/serveur-mcp",
        "args": ["--stdio"], "env": [], "everyone": everyone
    })
}

fn recus(session: &Value) -> Vec<&str> {
    session["mcpServers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect()
}

fn is_system(v: &Value) -> bool {
    v["type"] == "message" && v["message"]["authorKind"] == "system"
}

#[tokio::test]
async fn les_serveurs_vont_aux_agents_choisis_et_un_changement_relance_la_session() {
    let e = env(two_agents()).await;
    let res = e
        .put_settings(|s| {
            s["mcpServers"] = json!([commande("office", true), commande("sur-demande", false)])
        })
        .await;
    assert_eq!(res.status(), 200);
    let projet = |mcp: Value| {
        let mut a1 = agent("a1", "Assistant");
        if !mcp.is_null() {
            a1["mcp"] = mcp;
        }
        json!({
            "agents": [a1, agent("a2", "Critique")],
            "mcpServers": [commande(" cao ", true)],
        })
    };
    assert_eq!(e.put_project(projet(Value::Null)).await.status(), 200);
    assert_eq!(
        e.state.store().project(&e.project).unwrap().mcp_servers[0].name,
        "cao",
        "nettoyé à l'enregistrement"
    );
    let mut c = e.join("Maître").await;
    c.say("un").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let sessions = e.sessions();
    assert_eq!(sessions.len(), 1);
    assert_eq!(recus(&sessions[0]), ["office", "cao"]);
    assert_eq!(
        sessions[0]["mcpServers"][1],
        json!({ "name": "cao", "command": "/absent/serveur-mcp", "args": ["--stdio"], "env": [] })
    );
    let consigne = &e.prompts_of("Assistant")[0][0];
    assert!(
        consigne.contains(" L'humain t'a aussi donné ces serveurs MCP : office, cao."),
        "{consigne}"
    );

    // Rien ne change : la même session.
    c.say("deux").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(e.sessions().len(), 1);

    // L'humain choisit : une autre session, avec ce seul serveur.
    let res = e.put_project(projet(json!(["Sur-Demande"]))).await;
    assert_eq!(res.status(), 200);
    c.say("trois").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(recus(&e.sessions()[1]), ["sur-demande"]);

    // Aucun : la consigne n'en parle plus.
    assert_eq!(e.put_project(projet(json!([]))).await.status(), 200);
    c.say("quatre").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert!(recus(&e.sessions()[2]).is_empty());
    let prompts = e.prompts_of("Assistant");
    assert!(!prompts[3][0].contains("serveurs MCP"), "{}", prompts[3][0]);
}

#[tokio::test]
async fn le_serveur_de_binome_reste_le_premier() {
    let e = env_mcp(two_agents()).await;
    let res = e
        .put_project(json!({ "agents": two_agents(), "mcpServers": [commande("cao", true)] }))
        .await;
    assert_eq!(res.status(), 200);
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(recus(&e.sessions()[0]), ["binome", "cao"]);
}

#[tokio::test]
async fn un_secret_est_place_dans_la_description_et_jamais_montre() {
    let e = env(two_agents()).await;
    let coffre = Arc::new(TrousseauMemoire::default());
    e.state.set_vault(coffre.clone());
    let mut serveur = commande("cao", true);
    serveur["env"] = json!([{ "name": "CLE", "value": "${secret:CLE_CAO}" }]);
    let res = e
        .put_project(json!({ "agents": two_agents(), "mcpServers": [serveur] }))
        .await;
    assert_eq!(res.status(), 200);

    // Sans valeur, l'agent travaille sans ce serveur, et le fil le dit.
    let mut c = e.join("Maître").await;
    c.say("un").await;
    let avis = c.expect("avis", is_system).await;
    assert_eq!(
        avis["message"]["text"],
        "L'agent « Assistant » travaille sans ces serveurs MCP : cao (sans valeur pour CLE_CAO)."
    );
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert!(recus(&e.sessions()[0]).is_empty());

    // Le secret du projet, réservé à un autre agent : l'humain l'a placé dans
    // la description, il y va, sans entrer dans l'environnement de l'agent.
    e.state
        .store()
        .update_project(&e.project, |p| {
            p.secrets =
                serde_json::from_value(json!([{ "name": "CLE_CAO", "agents": ["a2"] }])).unwrap()
        })
        .unwrap();
    coffre
        .write(&format!("projet/{}/CLE_CAO", e.project), VALEUR)
        .unwrap();
    c.say("env:CLE_CAO").await;
    let frames = c.until("réponse", is_message("Assistant", "done")).await;
    assert!(!frames.iter().any(is_system), "{frames:#?}");
    let texte = frames.last().unwrap()["message"]["text"].to_string();
    assert!(
        !texte.contains("[secret"),
        "pas dans l'environnement : {texte}"
    );
    assert_eq!(
        e.sessions()[1]["mcpServers"][0]["env"],
        json!([{ "name": "CLE", "value": VALEUR }])
    );
    let reglages =
        std::fs::read_to_string(e.data.path().join(&e.project).join("project.json")).unwrap();
    assert!(reglages.contains("${secret:CLE_CAO}") && !reglages.contains(VALEUR));
}

#[tokio::test]
async fn un_serveur_http_ne_va_qu_a_un_harness_qui_sait_le_joindre() {
    let e = env(two_agents()).await;
    let web = |kind: &str| json!({ "name": format!("web-{kind}"), "kind": kind, "url": "https://mcp.invalid/mcp", "everyone": true });
    let res = e
        .put_project(json!({
            "agents": two_agents(),
            "mcpServers": [web("http"), web("sse"), commande("cao", true)]
        }))
        .await;
    assert_eq!(res.status(), 200);
    let mut c = e.join("Maître").await;
    c.say("un").await;
    let avis = c.expect("avis", is_system).await;
    assert_eq!(
        avis["message"]["text"],
        "L'agent « Assistant » travaille sans ces serveurs MCP : web-http (son harness ne sait pas joindre une adresse HTTP), web-sse (son harness ne sait pas joindre une adresse SSE)."
    );
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(recus(&e.sessions()[0]), ["cao"]);
    let consigne = &e.prompts_of("Assistant")[0][0];
    assert!(consigne.contains("serveurs MCP : cao."), "{consigne}");
}

#[tokio::test]
async fn un_conteneur_filtre_joint_ses_serveurs_et_rien_de_plus() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    e.flags("--mcp-http");
    let mut cao = commande("cao", true);
    cao["ports"] = json!([9875]);
    let http = |nom: &str, url: &str| json!({ "name": nom, "kind": "http", "url": url, "headers": [], "everyone": true });
    let res = e
        .put_project(json!({
            "agents": two_agents(),
            "mcpServers": [
                cao,
                http("local", "http://localhost:9876/mcp"),
                http("web", "https://mcp.invalid/mcp"),
            ]
        }))
        .await;
    assert_eq!(res.status(), 200);
    let mut c = e.join("Maître").await;
    c.say("reseau:mcp.invalid:443").await;
    let done = c.expect("réponse", is_message("Assistant", "done")).await;
    let texte = done["message"]["text"].as_str().unwrap();
    assert!(
        texte.starts_with("Réseau : HTTP/1.1 502"),
        "autorisé : {texte}"
    );
    assert_eq!(
        e.audit("kind=network").await[0]["outcome"],
        "autorisé (serveur MCP)"
    );
    let session = &e.sessions()[0];
    assert_eq!(recus(session), ["binome", "cao", "local", "web"]);
    let run = e.engine_calls_starting("podman run").pop().unwrap();
    for port in [9875, 9876] {
        assert!(
            run.contains(&format!("{port}=/run/binome/p{port}.sock")),
            "{run}"
        );
    }

    // Un autre domaine reste refusé ; la liste noire l'emporte.
    c.say("reseau:autre.invalid:443").await;
    let done = c.expect("refus", is_message("Assistant", "done")).await;
    assert_eq!(done["message"]["text"], "Réseau : HTTP/1.1 403 Forbidden");
    e.put_settings(|s| s["networkBlock"] = json!(["mcp.invalid"]))
        .await;
    e.state
        .store()
        .update_project(&e.project, |p| {
            p.overrides.network = Some(NetworkMode::Blocklist)
        })
        .unwrap();
    c.say("reseau:mcp.invalid:443").await;
    let done = c.expect("refus", is_message("Assistant", "done")).await;
    assert_eq!(done["message"]["text"], "Réseau : HTTP/1.1 403 Forbidden");
}

#[tokio::test]
async fn un_serveur_invalide_n_est_pas_enregistre() {
    let e = env(two_agents()).await;
    let res = e
        .put_settings(|s| s["mcpServers"] = json!([commande("binome", true)]))
        .await;
    assert_eq!(res.status(), 400);
    assert!(res.text().await.unwrap().contains("choisis un autre nom"));
    let res = e
        .put_project(json!({
            "agents": two_agents(),
            "mcpServers": [commande("a", true), commande("A", true)]
        }))
        .await;
    assert_eq!(res.status(), 400);
    assert_eq!(
        res.text().await.unwrap(),
        "deux serveurs MCP s'appellent « A »"
    );
    assert!(e.state.store().settings().unwrap().mcp_servers.is_empty());
    assert!(
        e.state
            .store()
            .project(&e.project)
            .unwrap()
            .mcp_servers
            .is_empty()
    );
}

// ---- L'essai d'un serveur, depuis les réglages ----

async fn essayer(e: &Env, serveur: Value, projet: Option<&str>) -> (u16, Value) {
    let res = http()
        .post(format!("http://{}/api/serveurs-mcp/essai", e.host))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "serveur": serveur, "projet": projet }))
        .send()
        .await
        .unwrap();
    let code = res.status().as_u16();
    let texte = res.text().await.unwrap();
    let corps = serde_json::from_str(&texte).unwrap_or(Value::String(texte));
    (code, corps)
}

/// Un serveur MCP en shell : deux pages d'outils, une ligne de bavardage, et
/// une demande au client qui porte le même numéro que la réponse attendue.
const SERVEUR: &str = r#"
echo "bavardage"
while read -r ligne; do case "$ligne" in
  *'"notifications/initialized"'*) pret=1 ;;
  *'"initialize"'*) echo '{"jsonrpc":"2.0","id":0,"method":"ping"}'
    echo '{"jsonrpc":"2.0","id":0,"result":{}}' ;;
  *'"cursor":"b"'*) echo '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"exporter"}]}}' ;;
  *'"tools/list"'*) [ "$pret" ] || exit 1; printf '{"jsonrpc":"2.0","id":1,"result":{"nextCursor":"b","tools":[{"name":"%s","description":"Pose un cube.\\nLongue suite."}]}}\n' "$NOM" ;;
esac; done"#;

fn en_shell(script: &str) -> Value {
    json!({
        "name": "cao", "kind": "command", "command": "sh", "args": ["-c", script],
        "env": [{ "name": "NOM", "value": "${secret:NOM}" }], "everyone": false
    })
}

#[tokio::test]
async fn un_essai_rend_les_outils_d_une_commande_ou_la_raison_de_l_echec() {
    let e = env(two_agents()).await;
    e.state.set_vault(Arc::new(TrousseauMemoire::default()));

    let (code, dit) = essayer(&e, en_shell(SERVEUR), None).await;
    assert_eq!(code, 409);
    assert!(
        dit.as_str().unwrap().contains("Pas de valeur pour NOM"),
        "{dit}"
    );

    // Le secret du projet ne sert qu'à lui.
    http()
        .put(format!("http://{}/api/secrets", e.host))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "project": e.project, "name": "NOM", "value": VALEUR }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert_eq!(essayer(&e, en_shell(SERVEUR), None).await.0, 409);
    let (code, dit) = essayer(&e, en_shell(SERVEUR), Some(&e.project)).await;
    assert_eq!(
        (code, &dit["outils"]),
        (
            200,
            &json!([
                { "nom": VALEUR, "description": "Pose un cube." },
                { "nom": "exporter", "description": "" }
            ])
        )
    );
    // Rien n'est enregistré.
    assert!(e.state.store().settings().unwrap().mcp_servers.is_empty());

    for (script, attendu) in [
        (
            "echo \"licence $NOM refusée\" >&2",
            "Le serveur s'est arrêté : licence [secret NOM] refusée",
        ),
        ("exit 3", "Le serveur s'est arrêté sans rien dire."),
        (
            r#"read l; echo '{"id":0,"error":{"message":"trop vieux"}}'; sleep 9"#,
            "Le serveur refuse : trop vieux",
        ),
    ] {
        let (code, dit) = essayer(&e, en_shell(script), Some(&e.project)).await;
        assert_eq!((code, dit.as_str().unwrap()), (409, attendu));
    }
    let (code, dit) = essayer(&e, commande("absent", false), None).await;
    assert_eq!(code, 409);
    assert!(
        dit.as_str()
            .unwrap()
            .contains("n'est pas installé sur ce PC"),
        "{dit}"
    );
    let (code, dit) = essayer(&e, commande("binome", false), None).await;
    assert_eq!(code, 400);
    assert!(dit.as_str().unwrap().contains("choisis un autre nom"));
}

/// Les redirections servies.
static TOURS: AtomicUsize = AtomicUsize::new(0);

/// Un serveur MCP HTTP : `/mcp` répond en JSON puis en SSE et veut sa session
/// et sa clé ; `/sse` et `/ecrire` parlent l'ancien protocole ; `/ailleurs`
/// renvoie vers un autre hôte. `/detour` mène à `/mcp`, `/fuite` à un autre
/// serveur, et `/boucle` à elle-même.
async fn serveur_http() -> u16 {
    use axum::Router;
    use axum::extract::State;
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::{IntoResponse, Redirect};
    use axum::routing::{get, post};
    type Fil = tokio::sync::broadcast::Sender<String>;

    fn resultat(m: &Value) -> Option<Value> {
        // Le protocole : pas d'outils avant « prêt ».
        static PRET: AtomicBool = AtomicBool::new(false);
        let methode = m["method"].as_str()?;
        if methode != "tools/list" {
            PRET.store(methode == "notifications/initialized", Ordering::SeqCst);
        }
        let r = match methode {
            "initialize" => json!({}),
            "tools/list" if !PRET.load(Ordering::SeqCst) => json!({}),
            "tools/list" => json!({ "tools": [{ "name": "poser", "description": "Pose." }] }),
            _ => return None,
        };
        Some(json!({ "jsonrpc": "2.0", "id": m["id"], "result": r }))
    }
    async fn mcp(h: HeaderMap, corps: axum::Json<Value>) -> axum::response::Response {
        if h.get("authorization").is_none_or(|v| v != "Bearer cle") {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        let premier = corps["method"] == "initialize";
        if !premier && h.get("mcp-session-id").is_none_or(|v| v != "s1") {
            return StatusCode::BAD_REQUEST.into_response();
        }
        match resultat(&corps) {
            Some(r) if premier => ([("mcp-session-id", "s1")], axum::Json(r)).into_response(),
            Some(r) => (
                [("content-type", "text/event-stream")],
                format!(": ping\n\nevent: message\r\ndata: {r}\r\n\r\n"),
            )
                .into_response(),
            None => StatusCode::ACCEPTED.into_response(),
        }
    }
    fn flux(fil: &Fil, ou: &str) -> axum::response::Response {
        let debut = format!("event: endpoint\ndata: {ou}\n\n");
        let rx = fil.subscribe();
        let suite = futures_util::stream::unfold(rx, |mut rx| async move {
            let m = rx.recv().await.ok()?;
            Some((format!("event: message\ndata: {m}\n\n"), rx))
        });
        let tout = futures_util::stream::iter([debut]).chain(suite);
        let corps = axum::body::Body::from_stream(tout.map(Ok::<_, std::io::Error>));
        ([("content-type", "text/event-stream")], corps).into_response()
    }
    let fil: Fil = tokio::sync::broadcast::channel(8).0;
    let app = Router::new()
        .route("/mcp", post(mcp))
        .route("/detour", post(|| async { Redirect::temporary("/mcp") }))
        .route(
            "/fuite",
            post(|| async {
                TOURS.fetch_add(1, Ordering::SeqCst);
                Redirect::temporary("http://localhost:9/mcp")
            }),
        )
        .route(
            "/boucle",
            post(|| async {
                TOURS.fetch_add(1, Ordering::SeqCst);
                Redirect::temporary("/boucle")
            }),
        )
        .route("/page", post(|| async { "<h1>bonjour</h1>" }))
        .route(
            "/panne",
            post(|| async { StatusCode::INTERNAL_SERVER_ERROR }),
        )
        .route(
            "/sse",
            get(|State(f): State<Fil>| async move { flux(&f, "/ecrire?s=1") }),
        )
        .route(
            "/ailleurs",
            get(|State(f): State<Fil>| async move { flux(&f, "http://exemple.fr/ecrire") }),
        )
        .route(
            "/ecrire",
            post(|State(f): State<Fil>, m: axum::Json<Value>| async move {
                if let Some(r) = resultat(&m) {
                    let _ = f.send(r.to_string());
                }
                StatusCode::ACCEPTED
            }),
        )
        .with_state(fil);
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    port
}

#[tokio::test]
async fn un_essai_joint_une_adresse_dans_les_deux_protocoles() {
    let e = env(two_agents()).await;
    let port = serveur_http().await;
    let adresse = |kind: &str, chemin: &str, cle: &str| {
        json!({
            "name": "web", "kind": kind, "url": format!("http://127.0.0.1:{port}{chemin}"),
            "headers": [{ "name": "Authorization", "value": format!("Bearer {cle}") }], "everyone": false
        })
    };
    let outils = json!([{ "nom": "poser", "description": "Pose." }]);
    for (kind, chemin) in [("http", "/mcp"), ("http", "/detour"), ("sse", "/sse")] {
        let (code, dit) = essayer(&e, adresse(kind, chemin, "cle"), None).await;
        assert_eq!((code, &dit["outils"]), (200, &outils), "{kind} {dit}");
    }
    for (kind, chemin, cle, attendu) in [
        ("http", "/mcp", "fausse", "vérifie la clé"),
        ("http", "/rien", "cle", "vérifie son chemin"),
        ("http", "/page", "cle", "pas en MCP"),
        ("http", "/panne", "cle", "erreur 500"),
        ("http", "/fuite", "cle", "renvoie vers une autre adresse"),
        ("http", "/boucle", "cle", "renvoie vers une autre adresse"),
        ("sse", "/ailleurs", "cle", "Binome n'y va pas"),
    ] {
        let (code, dit) = essayer(&e, adresse(kind, chemin, cle), None).await;
        assert_eq!(code, 409);
        assert!(dit.as_str().unwrap().contains(attendu), "{chemin} : {dit}");
    }
    // `/fuite` une fois, `/boucle` cinq fois au plus.
    assert_eq!(TOURS.load(Ordering::SeqCst), 6);
    // Un port pris sans personne qui écoute : libéré, un autre test pourrait
    // l'ouvrir entre-temps et répondre à notre place.
    let muet = tokio::net::TcpSocket::new_v4().unwrap();
    muet.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let mut personne = adresse("http", "/mcp", "cle");
    personne["url"] = json!(format!("http://{}/mcp", muet.local_addr().unwrap()));
    let (_, dit) = essayer(&e, personne, None).await;
    assert!(
        dit.as_str().unwrap().contains("Le logiciel est-il lancé ?"),
        "{dit}"
    );
}
