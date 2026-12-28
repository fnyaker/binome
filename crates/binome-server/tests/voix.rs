//! Saisie vocale de bout en bout sur le vrai serveur : état, réglages hérités,
//! outils du PC, installation d'un modèle depuis un faux serveur HTTP (suivie
//! en SSE), transcription avec le faux moteur.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use binome_agents::{Agents, Search};
use binome_server::AppState;
use binome_store::Store;
use binome_voix::transcription::FakeTranscriber;
use binome_voix::{Voice, catalogue, gestionnaire::Manager, outils};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const TOKEN: &str = "jeton-voix";

struct Env {
    base: String,
    http: reqwest::Client,
    bin: tempfile::TempDir,
    home: tempfile::TempDir,
    _data: tempfile::TempDir,
    fake: FakeTranscriber,
    voice: Arc<Voice>,
}

fn script(dir: &Path, name: &str, body: &str) {
    let p = dir.join(name);
    std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Un faux serveur de modèles : `GET /<nom>` rend le contenu ; `lent.bin`
/// attend deux secondes avant de répondre.
async fn model_server(files: Vec<(&'static str, Vec<u8>)>) -> String {
    let mut app = axum::Router::new().route(
        "/lent.bin",
        axum::routing::get(|| async {
            tokio::time::sleep(Duration::from_secs(2)).await;
            vec![1u8; 10]
        }),
    );
    for (name, data) in files {
        app = app.route(
            &format!("/{name}"),
            axum::routing::get(move || async move { data }),
        );
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

fn sha(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

async fn env() -> Env {
    let model = vec![7u8; 50_000];
    let url = model_server(vec![("ggml-essai.bin", model.clone())]).await;
    let catalog = catalogue::parse(
        &json!([{
            "id": "essai", "name": "Essai", "engine": "whisper", "usage": "transcription",
            "languages": "fr", "license": "MIT", "page": "https://x", "why": "pour le test",
            "files": [{ "name": "ggml-essai.bin", "url": format!("{url}/ggml-essai.bin"),
                        "size": model.len(), "sha256": sha(&model) }]
        }, {
            "id": "lent", "name": "Lent", "engine": "whisper", "usage": "transcription",
            "languages": "fr", "license": "MIT", "page": "https://x", "why": "pour le test",
            "files": [{ "name": "lent.bin", "url": format!("{url}/lent.bin"),
                        "size": 10, "sha256": sha(&[1u8; 10]) }]
        }, {
            "id": "lecture", "name": "Lecture", "engine": "supertonic", "usage": "lecture",
            "languages": "fr", "license": "MIT", "page": "https://x", "why": "pour le test",
            "files": [{ "name": "vocoder.onnx", "url": format!("{url}/vocoder.onnx"),
                        "size": 3, "sha256": sha(b"son") }]
        }])
        .to_string(),
    )
    .unwrap();
    let data = tempfile::tempdir().unwrap();
    let bin = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let store = Store::open(data.path()).unwrap();
    let search = Search {
        dirs: vec![bin.path().to_path_buf()],
        servers: vec![],
        home: Some(home.path().to_path_buf()),
    };
    let agents = Agents::with_search(data.path(), search);
    let fake = FakeTranscriber::new("bonjour Binome");
    let dirs = vec![bin.path().to_path_buf()];
    let h = home.path().to_path_buf();
    let voice = Voice::with_fake(
        Manager::new(catalog, home.path().join("Binome/modeles")),
        outils::builtin(),
        Arc::new(move || (dirs.clone(), Some(h.clone()))),
        fake.clone(),
    );
    let state = AppState::with_voice(store, TOKEN, agents, voice.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(binome_server::serve(listener, state));
    Env {
        base,
        http: reqwest::Client::new(),
        bin,
        home,
        _data: data,
        fake,
        voice,
    }
}

impl Env {
    fn req(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.http
            .request(method, format!("{}{path}", self.base))
            .header("x-binome-token", TOKEN)
    }

    async fn get(&self, path: &str) -> Value {
        let r = self.req(reqwest::Method::GET, path).send().await.unwrap();
        assert!(r.status().is_success(), "{path} : {}", r.status());
        r.json().await.unwrap()
    }

    async fn status(
        &self,
        path: &str,
        method: reqwest::Method,
        body: Option<Value>,
    ) -> (u16, String) {
        let mut r = self.req(method, path);
        if let Some(b) = body {
            r = r.json(&b);
        }
        let r = r.send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    async fn project(&self) -> Value {
        let r = self
            .req(reqwest::Method::POST, "/api/projects")
            .json(&json!({ "name": "Voix" }))
            .send()
            .await
            .unwrap();
        r.json().await.unwrap()
    }

    async fn transcribe(&self, query: &str, wav: Vec<u8>) -> (u16, String) {
        let r = self
            .req(
                reqwest::Method::POST,
                &format!("/api/voix/transcrire{query}"),
            )
            .header("content-type", "audio/wav")
            .body(wav)
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    fn voxtype(&self, log: &Path) {
        script(
            self.bin.path(),
            "voxtype",
            &format!(
                "[ \"$1\" = --version ] && {{ echo 'voxtype 0.7.5'; exit 0; }}\necho \"$@\" >> {}",
                log.display()
            ),
        );
        script(self.bin.path(), "systemctl", "echo active");
    }

    async fn install(&self) {
        let (code, _) = self
            .status("/api/voix/modeles/essai", reqwest::Method::POST, None)
            .await;
        assert_eq!(code, 202);
        for _ in 0..100 {
            let s = self.get("/api/voix").await;
            if s["models"][0]["state"] == "installed" {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("modèle pas installé");
    }
}

/// Un WAV 16 bits mono : `seconds` de silence puis `seconds` de son.
fn wav(rate: u32, seconds: f64) -> Vec<u8> {
    let n = (rate as f64 * seconds) as usize;
    let samples: Vec<i16> = (0..2 * n)
        .map(|i| {
            if i < n {
                0
            } else {
                (9000.0 * (i as f64 * 300.0 * 2.0 * std::f64::consts::PI / rate as f64).sin())
                    as i16
            }
        })
        .collect();
    let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    let mut out = Vec::new();
    out.extend(b"RIFF");
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

#[tokio::test]
async fn the_voice_routes_need_the_token() {
    let e = env().await;
    let r = e
        .http
        .get(format!("{}/api/voix", e.base))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 401);
    let r = e
        .http
        .post(format!("{}/api/voix/transcrire", e.base))
        .body(wav(16_000, 0.5))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 401);
}

#[tokio::test]
async fn the_status_gives_settings_models_tools_and_what_the_microphone_does() {
    let e = env().await;
    let s = e.get("/api/voix").await;
    assert_eq!(
        s["settings"],
        json!({ "engine": "binome", "model": "auto", "language": "auto",
                "autoSend": false, "shortcut": "Ctrl+Space", "speech": "button", "reply": false })
    );
    assert_eq!(s["action"], json!({ "kind": "propose" }));
    assert_eq!(s["tools"], json!([]));
    assert_eq!(s["engines"], json!(["faux"]));
    assert_eq!(
        s["modelsDir"],
        e.home.path().join("Binome/modeles").to_str().unwrap()
    );
    let m = &s["models"][0];
    assert_eq!(
        (
            &m["id"],
            &m["state"],
            &m["size"],
            &m["usable"],
            &m["removable"]
        ),
        (
            &json!("essai"),
            &json!("absent"),
            &json!(50_000),
            &json!(true),
            &json!(false)
        )
    );
    assert!(m.get("path").is_none());

    // Un outil apparaît à la détection suivante.
    e.voxtype(&e.home.path().join("appels"));
    let tools = e.get("/api/voix").await["tools"].clone();
    assert_eq!(tools, json!([]));
    let r = e
        .req(reqwest::Method::POST, "/api/voix/scan")
        .send()
        .await
        .unwrap();
    let tools: Value = r.json().await.unwrap();
    assert_eq!(tools[0]["id"], "voxtype");
    assert_eq!(tools[0]["working"], true);
    assert_eq!(tools[0]["controllable"], true);
    assert!(tools[0].get("toggle").is_none());
}

#[tokio::test]
async fn voice_settings_are_inherited_by_the_project() {
    let e = env().await;
    let p = e.project().await;
    let id = p["id"].as_str().unwrap();
    let mut settings = e.get("/api/settings").await;
    assert_eq!(settings["voiceEngine"], "binome");
    settings["voiceLanguage"] = json!("fr");
    settings["voiceShortcut"] = json!("Alt+V");
    let (code, _) = e
        .status(
            "/api/settings",
            reqwest::Method::PUT,
            Some(settings.clone()),
        )
        .await;
    assert_eq!(code, 200);
    let s = e.get(&format!("/api/voix?projet={id}")).await;
    assert_eq!(
        (&s["settings"]["language"], &s["settings"]["shortcut"]),
        (&json!("fr"), &json!("Alt+V"))
    );

    let body = json!({ "agents": p["agents"], "voiceLanguage": "en", "voiceEngine": "off", "voiceAutoSend": true });
    let (code, text) = e
        .status(
            &format!("/api/projects/{id}/settings"),
            reqwest::Method::PUT,
            Some(body),
        )
        .await;
    assert_eq!(code, 200, "{text}");
    let s = e.get(&format!("/api/voix?projet={id}")).await;
    assert_eq!(s["settings"]["language"], "en");
    assert_eq!(s["settings"]["autoSend"], true);
    assert_eq!(s["action"], json!({ "kind": "off" }));
    // L'application garde les siens.
    assert_eq!(e.get("/api/voix").await["settings"]["language"], "fr");
    let (code, _) = e
        .status("/api/voix?projet=absent", reqwest::Method::GET, None)
        .await;
    assert_eq!(code, 404);
}

#[tokio::test]
async fn wrong_voice_settings_are_refused() {
    let e = env().await;
    let p = e.project().await;
    let id = p["id"].as_str().unwrap();
    let agents = json!([{ "id": "a1", "name": "Assistant", "harness": "opencode", "model": null,
                          "effort": null, "voiceModel": "auto" }]);
    let (code, text) = e
        .status(
            &format!("/api/projects/{id}/settings"),
            reqwest::Method::PUT,
            Some(json!({ "agents": agents })),
        )
        .await;
    assert_eq!(
        (code, text.as_str()),
        (400, "le réglage voiceModel n'existe pas pour un agent")
    );
    let settings = e.get("/api/settings").await;
    for (key, value, message) in [
        ("voiceLanguage", json!("FR"), "langue inconnue"),
        ("voiceModel", json!("A B"), "modèle invalide"),
        ("modelsDir", json!("relatif"), "chemin absolu"),
    ] {
        let mut s = settings.clone();
        s[key] = value;
        let (code, text) = e
            .status("/api/settings", reqwest::Method::PUT, Some(s))
            .await;
        assert_eq!(code, 400);
        assert!(text.contains(message), "{text}");
    }
}

#[tokio::test]
async fn the_models_folder_follows_the_settings() {
    let e = env().await;
    let other = e.home.path().join("ailleurs");
    let mut settings = e.get("/api/settings").await;
    settings["modelsDir"] = json!(other.to_str().unwrap());
    let (code, _) = e
        .status(
            "/api/settings",
            reqwest::Method::PUT,
            Some(settings.clone()),
        )
        .await;
    assert_eq!(code, 200);
    assert_eq!(
        e.get("/api/voix").await["modelsDir"],
        other.to_str().unwrap()
    );
    e.install().await;
    assert!(other.join("essai/ggml-essai.bin").exists());
    settings["modelsDir"] = Value::Null;
    e.status("/api/settings", reqwest::Method::PUT, Some(settings))
        .await;
    assert_eq!(
        e.get("/api/voix").await["modelsDir"],
        e.home.path().join("Binome/modeles").to_str().unwrap()
    );
}

#[tokio::test]
async fn a_model_is_installed_with_its_progress_and_removed() {
    let e = env().await;
    let sse = e
        .req(reqwest::Method::GET, "/api/voix/modeles/progression")
        .send()
        .await
        .unwrap();
    assert_eq!(sse.headers()["content-type"], "text/event-stream");
    let mut sse = sse;
    let (code, _) = e
        .status("/api/voix/modeles/essai", reqwest::Method::POST, None)
        .await;
    assert_eq!(code, 202);
    let mut text = String::new();
    tokio::time::timeout(Duration::from_secs(10), async {
        while !text.contains("\"state\":\"installed\"") {
            text.push_str(&String::from_utf8_lossy(
                &sse.chunk().await.unwrap().unwrap(),
            ));
        }
    })
    .await
    .expect("pas d'événement « installé »");
    assert!(
        text.contains("data: {\"id\":\"essai\",\"state\":\"downloading\""),
        "{text}"
    );
    let s = e.get("/api/voix").await;
    assert_eq!(s["models"][0]["state"], "installed");
    assert_eq!(s["models"][0]["removable"], true);
    assert_eq!(s["action"], json!({ "kind": "record", "model": "essai" }));

    let (code, _) = e
        .status("/api/voix/modeles/essai", reqwest::Method::DELETE, None)
        .await;
    assert_eq!(code, 204);
    assert_eq!(e.get("/api/voix").await["models"][0]["state"], "absent");
    for method in [reqwest::Method::POST, reqwest::Method::DELETE] {
        let (code, text) = e.status("/api/voix/modeles/inconnu", method, None).await;
        assert_eq!(
            (code, text.as_str()),
            (404, "introuvable : modèle inconnu : inconnu")
        );
    }
}

#[tokio::test]
async fn a_download_in_progress_is_sent_when_the_stream_opens() {
    let e = env().await;
    // Rien en cours : le flux n'envoie rien avant le premier changement.
    let mut sse = e
        .req(reqwest::Method::GET, "/api/voix/modeles/progression")
        .send()
        .await
        .unwrap();
    let first = tokio::time::timeout(Duration::from_millis(300), sse.chunk()).await;
    assert!(first.is_err(), "{first:?}");
    // Un téléchargement en cours : le nouveau flux le donne d'abord.
    let (code, _) = e
        .status("/api/voix/modeles/lent", reqwest::Method::POST, None)
        .await;
    assert_eq!(code, 202);
    let mut sse = e
        .req(reqwest::Method::GET, "/api/voix/modeles/progression")
        .send()
        .await
        .unwrap();
    let first = tokio::time::timeout(Duration::from_millis(1000), sse.chunk())
        .await
        .expect("l'état en cours arrive tout de suite")
        .unwrap()
        .unwrap();
    let text = String::from_utf8_lossy(&first);
    assert!(
        text.starts_with("data: {\"id\":\"lent\",\"state\":\"downloading\""),
        "{text}"
    );
}

#[tokio::test]
async fn a_recording_becomes_text_without_being_sent() {
    let e = env().await;
    let (code, text) = e.transcribe("", wav(48_000, 0.6)).await;
    assert_eq!(code, 409);
    assert!(
        text.starts_with("aucun modèle de transcription installé"),
        "{text}"
    );
    e.install().await;
    let (code, text) = e.transcribe("", wav(48_000, 0.6)).await;
    assert_eq!(code, 200, "{text}");
    let t: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(t["text"], "bonjour Binome");
    assert_eq!(
        (&t["heard"], &t["model"], &t["language"]),
        (&json!(true), &json!("essai"), &json!("auto"))
    );
    assert!((t["duration"].as_f64().unwrap() - 1.2).abs() < 0.01);
    assert!(t["elapsedMs"].is_u64());

    // La langue du projet va au moteur.
    let p = e.project().await;
    let id = p["id"].as_str().unwrap();
    let body = json!({ "agents": p["agents"], "voiceLanguage": "de" });
    e.status(
        &format!("/api/projects/{id}/settings"),
        reqwest::Method::PUT,
        Some(body),
    )
    .await;
    let (code, text) = e
        .transcribe(&format!("?projet={id}"), wav(16_000, 0.6))
        .await;
    assert_eq!(code, 200);
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap()["language"],
        "de"
    );
    assert_eq!(
        e.fake.calls.lock().unwrap().last().unwrap().1.as_deref(),
        Some("de")
    );

    let (code, text) = e.transcribe("", b"pas un wav".to_vec()).await;
    assert_eq!(code, 400);
    assert!(text.starts_with("audio illisible"), "{text}");
    let (code, _) = e.transcribe("?projet=absent", wav(16_000, 0.5)).await;
    assert_eq!(code, 404);
    // Quelques mégaoctets passent (22 s à 48 kHz : 2 Mo)…
    let (code, text) = e.transcribe("", wav(48_000, 11.0)).await;
    assert_eq!(code, 200, "{text}");
    // … un enregistrement de plus de 64 Mo est refusé.
    let (code, _) = e.transcribe("", vec![0; 65 * 1024 * 1024]).await;
    assert_eq!(code, 413);
}

#[tokio::test]
async fn the_tool_of_the_pc_is_toggled() {
    let e = env().await;
    let log = e.home.path().join("appels");
    e.voxtype(&log);
    let (code, text) = e
        .status(
            "/api/voix/outils/voxtype/basculer",
            reqwest::Method::POST,
            None,
        )
        .await;
    assert_eq!(code, 204, "{text}");
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "record toggle\n");
    let (code, text) = e
        .status("/api/voix/outils/hex/basculer", reqwest::Method::POST, None)
        .await;
    assert_eq!(
        (code, text.as_str()),
        (404, "introuvable : outil de dictée introuvable : hex")
    );
    script(e.bin.path(), "hyprwhspr", "echo 1");
    e.req(reqwest::Method::POST, "/api/voix/scan")
        .send()
        .await
        .unwrap();
    let (code, text) = e
        .status(
            "/api/voix/outils/hyprwhspr/basculer",
            reqwest::Method::POST,
            None,
        )
        .await;
    assert_eq!(code, 400);
    assert!(text.contains("ne se déclenche pas depuis Binome"), "{text}");
}

#[tokio::test]
async fn the_default_voice_keeps_its_models_in_the_binome_folder() {
    let data = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let search = Search {
        home: Some(home.path().to_path_buf()),
        ..Default::default()
    };
    let state = AppState::with_agents(
        Store::open(data.path()).unwrap(),
        TOKEN,
        Agents::with_search(data.path(), search),
    );
    assert_eq!(
        state.voice().manager().dir(),
        home.path().join("Binome").join("modeles")
    );
    assert_eq!(state.voice().manager().catalog(), catalogue::builtin());
    let without_home = AppState::with_agents(
        Store::open(data.path()).unwrap(),
        TOKEN,
        Agents::with_search(data.path(), Search::default()),
    );
    assert_eq!(
        without_home.voice().manager().dir(),
        PathBuf::from(data.path()).join(".modeles")
    );
}

/// Lire à voix haute (docs/lecture.md) : la voix et la vitesse de l'agent, de
/// son projet, ou celles qu'on essaie.
#[tokio::test]
async fn une_phrase_se_lit_avec_la_voix_de_l_agent() {
    let e = env().await;
    let lire = async |corps: Value| {
        let r = e
            .req(reqwest::Method::POST, "/api/voix/lire")
            .json(&corps)
            .send()
            .await
            .unwrap();
        let (code, genre) = (r.status().as_u16(), r.headers()["content-type"].clone());
        (code, genre, r.bytes().await.unwrap())
    };
    let (code, _, texte) = lire(json!({ "texte": "Bonjour." })).await;
    assert_eq!(code, 409);
    assert!(String::from_utf8_lossy(&texte).contains("installe Supertonic"));
    assert_eq!(e.get("/api/voix").await["voices"], json!([]));

    let d = e.home.path().join("Binome/modeles/lecture");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("vocoder.onnx"), b"son").unwrap();
    let v = e.get("/api/voix").await;
    assert_eq!(v["voices"][0]["id"], "lecture:f1");
    assert_eq!(v["voices"].as_array().unwrap().len(), 10);
    assert_eq!(v["settings"]["speech"], "button");
    assert_eq!(v["settings"]["reply"], false);

    let mut s = e.get("/api/settings").await;
    s["speechVoice"] = json!("lecture:m1");
    let (code, t) = e
        .status("/api/settings", reqwest::Method::PUT, Some(s))
        .await;
    assert_eq!(code, 200, "{t}");
    let p = e.project().await;
    let id = p["id"].as_str().unwrap().to_string();
    let corps = json!({
        "agents": [
            { "id": "a", "name": "Ada", "harness": "opencode", "speechVoice": "lecture:f3", "speechSpeed": 120 },
            { "id": "b", "name": "Bob", "harness": "opencode" }
        ],
        "speechSpeed": 80, "speechLanguage": "fr", "speech": "auto", "voiceReply": true
    });
    let (code, t) = e
        .status(
            &format!("/api/projects/{id}/settings"),
            reqwest::Method::PUT,
            Some(corps),
        )
        .await;
    assert_eq!(code, 200, "{t}");
    let v = e.get(&format!("/api/voix?projet={id}")).await;
    assert_eq!(v["settings"]["speech"], "auto");
    assert_eq!(v["settings"]["reply"], true);

    let (code, genre, son) = lire(json!({ "projet": id, "agent": "a", "texte": "Un." })).await;
    assert_eq!((code, genre.to_str().unwrap()), (200, "audio/wav"));
    assert!(son.starts_with(b"RIFF"));
    for corps in [
        json!({ "projet": id, "agent": "b", "texte": "Deux." }),
        json!({ "projet": id, "agent": "parti", "texte": "Trois." }),
        json!({ "texte": "Quatre." }),
        json!({ "texte": "Cinq.", "voix": "lecture:f5", "vitesse": 200 }),
    ] {
        assert_eq!(lire(corps).await.0, 200);
    }
    let lues: Vec<(String, String, String, u32)> = e
        .voice
        .lecteur()
        .lues()
        .into_iter()
        .map(|(t, v, l, n)| (t, v, l, (n * 100.0 / 1.05).round() as u32))
        .collect();
    let lue = |t: &str, v: &str, l: &str, n| (t.to_string(), v.to_string(), l.to_string(), n);
    assert_eq!(
        lues,
        [
            lue("Un.", "f3", "fr", 120),
            lue("Deux.", "m1", "fr", 80),
            lue("Trois.", "m1", "fr", 80),
            lue("Quatre.", "m1", "auto", 100),
            lue("Cinq.", "f5", "auto", 200),
        ]
    );
    assert_eq!(lire(json!({ "texte": "" })).await.0, 400);
    assert_eq!(lire(json!({ "texte": "x", "vitesse": 0 })).await.0, 400);
    assert_eq!(
        lire(json!({ "projet": "absent", "texte": "x" })).await.0,
        404
    );
    assert_eq!(
        lire(json!({ "texte": "x", "voix": "autre:f1" })).await.0,
        409
    );
}
