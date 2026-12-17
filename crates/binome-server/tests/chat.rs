//! La conversation avec les agents, de bout en bout : le vrai serveur, de
//! vrais clients WebSocket, et le faux harness `binome-faux-harness` qui se
//! fait passer pour opencode (jamais un vrai harness).

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use binome_agents::{Agents, Search};
use binome_server::AppState;
use binome_store::{Settings, Store};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

type Ws = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

const TOKEN: &str = "test-token";

/// Le binaire du faux harness, construit au besoin. Il appartient à un autre
/// crate : `cargo test --all` le construit déjà, mais pas `cargo test -p
/// binome-server` seul.
fn faux_harness() -> &'static Path {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let out = std::process::Command::new(cargo)
            .args([
                "build",
                "-p",
                "binome-agents",
                "--bin",
                "binome-faux-harness",
                "--message-format=json",
            ])
            .stderr(std::process::Stdio::inherit())
            .output()
            .expect("cargo build");
        assert!(out.status.success(), "le faux harness doit se construire");
        // Cargo indique le chemin de l'exécutable : on ne le devine pas depuis
        // celui du test, qui change avec la disposition de `target/`.
        let path = String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .find_map(|m| m["executable"].as_str().map(PathBuf::from))
            .expect("cargo donne le chemin du faux harness");
        assert!(path.exists(), "{} introuvable", path.display());
        path
    })
}

/// Un faux « opencode » : il note son pid, ses prompts, et lance le faux harness.
fn install_harness(bin: &Path) {
    let script = format!(
        "#!/bin/sh\nd=$(dirname \"$0\")\necho $$ >> \"$d/pids\"\nexport BINOME_FAUX_LOG=\"$d/prompts-$$.log\"\nexec {} \"$@\" $(cat \"$d/flags\" 2>/dev/null)\n",
        faux_harness().display()
    );
    let path = bin.join("opencode");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

struct Env {
    host: String,
    state: AppState,
    data: tempfile::TempDir,
    bin: tempfile::TempDir,
    project: String,
}

fn agent(id: &str, name: &str) -> Value {
    json!({ "id": id, "name": name, "harness": "opencode" })
}

fn two_agents() -> Vec<Value> {
    vec![agent("a1", "Assistant"), agent("a2", "Critique")]
}

async fn env(agents: Vec<Value>) -> Env {
    env_with(agents, |_| {}).await
}

/// `prepare` règle le dossier des projets avant le démarrage du serveur.
async fn env_with(agents: Vec<Value>, prepare: impl FnOnce(&Store)) -> Env {
    let data = tempfile::tempdir().unwrap();
    let bin = tempfile::tempdir().unwrap();
    install_harness(bin.path());
    let store = Store::open(data.path()).unwrap();
    prepare(&store);
    let search = Search {
        dirs: vec![bin.path().to_path_buf()],
        ..Default::default()
    };
    let discovery =
        Agents::with_search(store.root(), search).handshake_timeout(Duration::from_secs(10));
    let state = AppState::with_agents(store, TOKEN, discovery);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(binome_server::serve(listener, state.clone()));

    let c = reqwest::Client::new();
    let project: Value = c
        .post(format!("http://{host}/api/projects"))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "name": "Projet test" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let project = project["id"].as_str().unwrap().to_string();
    let env = Env {
        host,
        state,
        data,
        bin,
        project,
    };
    env.set_agents(agents).await;
    env.state.agents().scan_and_connect().await;
    env
}

impl Env {
    async fn set_agents(&self, agents: Vec<Value>) {
        let res = reqwest::Client::new()
            .put(format!(
                "http://{}/api/projects/{}/settings",
                self.host, self.project
            ))
            .header("x-binome-token", TOKEN)
            .json(&json!({ "agents": agents }))
            .send()
            .await
            .unwrap();
        assert!(res.status().is_success());
    }

    async fn join(&self, name: &str) -> Client {
        Client::join(&self.host, &self.project, name).await
    }

    fn flags(&self, flags: &str) {
        std::fs::write(self.bin.path().join("flags"), flags).unwrap();
    }

    /// Les prompts de l'agent `name` : ceux de toutes ses sessions, de la plus
    /// ancienne à la plus récente (chaque session a son fichier, et sa consigne
    /// dit à quel agent elle appartient).
    fn prompts_of(&self, name: &str) -> Vec<Vec<String>> {
        let marker = format!("Tu es l'agent « {name} »");
        let mut files: Vec<_> = std::fs::read_dir(self.bin.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|f| f.file_name().to_string_lossy().starts_with("prompts-"))
            .collect();
        files.sort_by_key(|f| f.metadata().and_then(|m| m.created()).ok());
        let mut mine = Vec::new();
        for file in files {
            let prompts: Vec<Vec<String>> = std::fs::read_to_string(file.path())
                .unwrap()
                .lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect();
            if prompts[0][0].starts_with(&marker) {
                mine.extend(prompts);
            }
        }
        mine
    }

    /// Processus de harness encore vivants (hors zombies).
    fn alive_pids(&self) -> Vec<u32> {
        std::fs::read_to_string(self.bin.path().join("pids"))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.trim().parse::<u32>().ok())
            .filter(|pid| {
                std::fs::read_to_string(format!("/proc/{pid}/stat"))
                    .map(|s| !s.rsplit(") ").next().unwrap_or("").starts_with('Z'))
                    .unwrap_or(false)
            })
            .collect()
    }

    async fn history(&self) -> Value {
        self.join("Observateur").await.history
    }

    /// Attend que `ok` soit vrai de l'historique du projet.
    async fn wait_history(&self, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..100 {
            let h = self.history().await;
            if ok(&h) {
                return h;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{what} : {}", self.history().await);
    }

    /// Attend que plus rien ne bouge : tous les agents au repos, plus aucun
    /// message en cours, deux fois de suite.
    async fn quiet(&self) -> Value {
        let calm = |h: &Value| {
            h["agents"]
                .as_array()
                .unwrap()
                .iter()
                .all(|a| a["state"] == "idle")
                && h["messages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|m| m["status"] != "streaming")
        };
        let mut last = Value::Null;
        for _ in 0..24 {
            let h = self.history().await;
            if calm(&h) && h == last {
                return h;
            }
            last = h;
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        panic!("la conversation ne se calme pas : {last}");
    }
}

fn messages(history: &Value) -> Vec<Value> {
    history["messages"].as_array().unwrap().clone()
}

fn texts(history: &Value, author: &str) -> Vec<String> {
    messages(history)
        .iter()
        .filter(|m| m["authorName"] == author)
        .map(|m| m["text"].as_str().unwrap().to_string())
        .collect()
}

struct Client {
    ws: Ws,
    /// Le type de chaque trame reçue à la connexion, dans l'ordre.
    opening: Vec<String>,
    history: Value,
}

impl Client {
    async fn join(host: &str, project: &str, name: &str) -> Client {
        let url = format!("ws://{host}/ws/projects/{project}?token={TOKEN}");
        let (mut ws, _) = connect_async(url).await.unwrap();
        let hello =
            json!({ "type": "hello", "actor": { "id": name, "name": name, "kind": "human" } });
        ws.send(Message::Text(hello.to_string().into()))
            .await
            .unwrap();
        let mut opening = Vec::new();
        let mut history = Value::Null;
        loop {
            match next(&mut ws).await {
                Message::Binary(_) => {
                    opening.push("binary".to_string());
                    return Client {
                        ws,
                        opening,
                        history,
                    };
                }
                Message::Text(t) => {
                    let v: Value = serde_json::from_str(&t).unwrap();
                    opening.push(v["type"].as_str().unwrap().to_string());
                    if v["type"] == "history" {
                        history = v;
                    }
                }
                other => panic!("inattendu : {other:?}"),
            }
        }
    }

    async fn send(&mut self, v: Value) {
        self.ws
            .send(Message::Text(v.to_string().into()))
            .await
            .unwrap();
    }

    async fn say(&mut self, text: &str) {
        self.send(json!({ "type": "say", "channel": "fil", "text": text }))
            .await;
    }

    /// Les trames texte jusqu'à la première qui satisfait `pred` (comprise).
    /// Le délai vaut pour l'ensemble : une conversation qui ne s'arrête pas
    /// ne doit pas faire attendre indéfiniment.
    async fn until(&mut self, what: &str, mut pred: impl FnMut(&Value) -> bool) -> Vec<Value> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(6);
        let mut seen = Vec::new();
        loop {
            let frame = tokio::time::timeout_at(deadline, self.ws.next())
                .await
                .unwrap_or_else(|_| {
                    let last: Vec<_> = seen.iter().rev().take(5).collect();
                    panic!("rien reçu en attendant : {what} ; dernières trames : {last:#?}")
                })
                .unwrap()
                .unwrap();
            let Message::Text(t) = frame else { continue };
            let v: Value = serde_json::from_str(&t).unwrap();
            let hit = pred(&v);
            seen.push(v);
            if hit {
                return seen;
            }
        }
    }

    async fn expect(&mut self, what: &str, pred: impl FnMut(&Value) -> bool) -> Value {
        self.until(what, pred).await.pop().unwrap()
    }
}

async fn next(ws: &mut Ws) -> Message {
    tokio::time::timeout(Duration::from_secs(5), ws.next())
        .await
        .expect("délai dépassé")
        .unwrap()
        .unwrap()
}

fn is_message(author: &'static str, status: &'static str) -> impl Fn(&Value) -> bool {
    move |v| {
        v["type"] == "message"
            && v["message"]["authorName"] == author
            && v["message"]["status"] == status
    }
}

fn is_state(agent: &'static str, state: &'static str) -> impl Fn(&Value) -> bool {
    move |v| v["type"] == "agentState" && v["agentId"] == agent && v["state"] == state
}

fn kinds(frames: &[Value]) -> Vec<String> {
    frames
        .iter()
        .map(|f| match f["type"].as_str().unwrap() {
            "chunk" => format!("chunk:{}", f["kind"].as_str().unwrap()),
            "activity" => format!("activity:{}", f["activity"]["status"].as_str().unwrap()),
            "agentState" => format!("state:{}", f["state"].as_str().unwrap()),
            "message" => format!(
                "message:{}:{}",
                f["message"]["authorName"].as_str().unwrap(),
                f["message"]["status"].as_str().unwrap()
            ),
            other => other.to_string(),
        })
        .collect()
}

#[tokio::test]
async fn a_message_without_mention_reaches_the_default_agent_and_is_kept() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    assert_eq!(c.opening, ["welcome", "history", "binary"]);
    assert_eq!(c.history["messages"], json!([]));
    assert_eq!(
        c.history["agents"],
        json!([
            { "agentId": "a1", "state": "idle", "detail": null },
            { "agentId": "a2", "state": "idle", "detail": null }
        ])
    );
    assert_eq!(c.history["permissions"], json!([]));

    c.say("bonjour").await;
    let frames = c.until("réponse terminée", is_state("a1", "idle")).await;
    assert_eq!(
        kinds(&frames),
        [
            "message:Maître:done",
            "state:starting",
            "message:Assistant:streaming",
            "state:thinking",
            "chunk:thought",
            "activity:pending",
            "activity:completed",
            "chunk:text",
            "chunk:text",
            "chunk:text",
            "message:Assistant:done",
            "state:idle",
        ]
    );
    let human = &frames[0]["message"];
    assert_eq!(human["text"], "bonjour");
    assert_eq!(human["authorKind"], "human");
    assert_eq!(human["authorId"], "Maître");
    assert_eq!(human["channel"], "fil");
    assert_eq!(human["thought"], "");
    assert_eq!(human["activities"], json!([]));
    assert!(time_is_rfc3339(human["at"].as_str().unwrap()));

    let start = &frames[2]["message"];
    assert_eq!(start["authorKind"], "agent");
    assert_eq!(start["authorId"], "a1");
    assert_eq!(start["text"], "");
    assert_eq!(start["channel"], "fil");
    assert_eq!(frames[2]["message"]["id"], frames[4]["messageId"]);
    assert_eq!(frames[4]["text"], "Je réfléchis.");
    assert_eq!(
        frames[5]["activity"],
        json!({ "kind": "tool", "id": "t1", "title": "Lecture du canevas", "status": "pending" })
    );
    assert_eq!(frames[6]["activity"]["status"], "completed");
    assert_eq!(frames[6]["activity"]["title"], "Lecture du canevas");
    let chunks: String = frames[7..10]
        .iter()
        .map(|f| f["text"].as_str().unwrap())
        .collect();
    assert_eq!(chunks, "Reçu : bonjour [modèle rapide]");

    let done = &frames[10]["message"];
    assert_eq!(done["id"], start["id"]);
    assert_eq!(done["text"], "Reçu : bonjour [modèle rapide]");
    assert_eq!(done["thought"], "Je réfléchis.");
    assert_eq!(done["activities"].as_array().unwrap().len(), 1);
    assert_eq!(done["activities"][0]["status"], "completed");

    // Une nouvelle connexion relit tout depuis le journal.
    let late = e.join("Autre onglet").await;
    let all = messages(&late.history);
    assert_eq!(all.len(), 2);
    assert_eq!(all[0]["text"], "bonjour");
    assert_eq!(all[1], *done);
    assert_eq!(late.history["agents"][0]["state"], "idle");

    // Les réponses des agents ne réveillent pas l'agent par défaut sans mention.
    assert_eq!(e.history().await["messages"].as_array().unwrap().len(), 2);
    // L'espace de travail des agents existe.
    assert!(
        e.data
            .path()
            .join(&e.project)
            .join("espace-agents")
            .is_dir()
    );
}

fn time_is_rfc3339(s: &str) -> bool {
    // AAAA-MM-JJThh:mm:ss…Z
    s.len() >= 20 && s.as_bytes()[4] == b'-' && s.as_bytes()[10] == b'T' && s.ends_with('Z')
}

#[tokio::test]
async fn a_mention_wakes_the_right_agent_only() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("@critique, un avis ?").await;
    c.expect("Critique répond", is_message("Critique", "done"))
        .await;
    let h = e.quiet().await;
    assert_eq!(
        texts(&h, "Critique"),
        ["Reçu : @critique, un avis ? [modèle rapide]"]
    );
    assert!(texts(&h, "Assistant").is_empty(), "l'agent par défaut dort");
    let states: Vec<_> = h["agents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["state"].clone())
        .collect();
    assert_eq!(states, ["idle", "idle"]);
}

#[tokio::test]
async fn at_tous_wakes_everyone_but_the_author() {
    let e = env(two_agents()).await;
    e.state
        .store()
        .save_settings(&Settings {
            relay_limit: 1,
            ..Default::default()
        })
        .unwrap();
    let mut c = e.join("Maître").await;
    c.say("@tous salut").await;
    let h = e.quiet().await;
    // Chacun a répondu à l'humain ; leurs réponses se mentionnent entre eux
    // (« @tous » est repris dans l'écho), jusqu'au garde-fou.
    for who in ["Assistant", "Critique"] {
        assert!(
            texts(&h, who).contains(&"Reçu : @tous salut [modèle rapide]".to_string()),
            "{who} : {h}"
        );
    }
    let system = texts(&h, "Binome");
    assert_eq!(
        system,
        ["Les agents ont échangé 1 messages sans toi : écris un message pour les relancer."]
    );
}

#[tokio::test]
async fn an_agent_relays_to_another_with_the_message_format() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    // Le message mentionne aussi Critique : il le reçoit, lui aussi.
    c.say("@Assistant relaie à @Critique").await;
    let relay = c
        .expect("Critique répond au relais", |v| {
            v["type"] == "message"
                && v["message"]["authorName"] == "Critique"
                && v["message"]["status"] == "done"
                && v["message"]["text"] == "Reçu : Je transmets à @Critique. [modèle rapide]"
        })
        .await;
    let h = e.quiet().await;
    assert_eq!(texts(&h, "Assistant"), ["Je transmets à @Critique."]);
    let last = texts(&h, "Critique").pop().unwrap();
    assert_eq!(last, relay["message"]["text"]);
    assert!(messages(&h).len() <= 4, "pas de boucle : {h}");

    // Consigne au premier prompt, puis messages présentés `[fil] auteur : texte`.
    let consigne = |name: &str| {
        format!(
            "Tu es l'agent « {name} » du projet Binome « Projet test ». Participants : l'humain Maître et les agents Assistant, Critique. Pour t'adresser à quelqu'un, écris @Nom ; sans mention, ta réponse reste dans le fil sans réveiller personne."
        )
    };
    assert_eq!(
        e.prompts_of("Assistant"),
        [vec![
            consigne("Assistant"),
            "[fil] Maître : @Assistant relaie à @Critique".to_string()
        ]]
    );
    let critique: Vec<String> = e.prompts_of("Critique").concat();
    assert_eq!(critique[0], consigne("Critique"));
    assert!(critique.contains(&"[fil] Assistant : Je transmets à @Critique.".to_string()));
    assert!(critique.contains(&"[fil] Maître : @Assistant relaie à @Critique".to_string()));
    assert_eq!(
        critique
            .iter()
            .filter(|b| b.starts_with("Tu es l'agent"))
            .count(),
        1,
        "la consigne n'est donnée qu'une fois par session"
    );
}

#[tokio::test]
async fn the_relay_limit_stops_agents_talking_to_each_other() {
    let e = env(two_agents()).await;
    e.state
        .store()
        .save_settings(&Settings {
            relay_limit: 2,
            ..Default::default()
        })
        .unwrap();
    let mut c = e.join("Maître").await;
    // Chaque écho mentionne l'autre agent : ils se répondraient sans fin.
    c.say("@Assistant @Critique ping").await;
    c.expect("garde-fou", |v| {
        v["type"] == "message" && v["message"]["authorKind"] == "system"
    })
    .await;
    let h = e.quiet().await;
    let system = texts(&h, "Binome");
    assert_eq!(
        system,
        ["Les agents ont échangé 2 messages sans toi : écris un message pour les relancer."],
        "un seul avertissement"
    );

    // Un message humain remet le compteur à zéro : ils repartent, jusqu'à la limite.
    c.say("@Assistant @Critique pong").await;
    c.until("second garde-fou", |v| {
        v["type"] == "message"
            && v["message"]["authorKind"] == "system"
            && v["message"]["id"] != system_id(&h)
    })
    .await;
    let h = e.quiet().await;
    assert_eq!(texts(&h, "Binome").len(), 2);
}

fn system_id(history: &Value) -> Value {
    messages(history)
        .into_iter()
        .find(|m| m["authorKind"] == "system")
        .unwrap()["id"]
        .clone()
}

#[tokio::test]
async fn stop_cancels_a_slow_agent_and_empties_its_queue() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("sois lent").await;
    c.expect("premier point", |v| {
        v["type"] == "chunk" && v["text"] == "."
    })
    .await;
    // Ce message attend son tour.
    c.say("suite").await;
    c.expect("suite remise", |v| {
        v["type"] == "message" && v["message"]["text"] == "suite"
    })
    .await;
    c.send(json!({ "type": "stop" })).await;
    let cancelled = c
        .expect("annulé", is_message("Assistant", "cancelled"))
        .await;
    assert!(
        cancelled["message"]["text"]
            .as_str()
            .unwrap()
            .starts_with('.')
    );
    c.expect("au repos", is_state("a1", "idle")).await;
    let h = e.quiet().await;
    assert_eq!(messages(&h).len(), 3, "« suite » n'a pas été traité : {h}");
    assert_eq!(messages(&h)[1]["status"], "cancelled");
    // Le texte ne bouge plus.
    let before = messages(&h)[1]["text"].clone();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(messages(&e.history().await)[1]["text"], before);

    // L'agent reste utilisable.
    c.say("ça va ?").await;
    c.expect("répond", is_message("Assistant", "done")).await;
}

#[tokio::test]
async fn stop_one_agent_leaves_the_others_alone() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("@Assistant lent").await;
    c.say("@Critique lent").await;
    c.until("deux en cours", {
        let mut chunks = std::collections::HashSet::new();
        move |v| {
            if v["type"] == "chunk" {
                chunks.insert(v["messageId"].as_str().unwrap().to_string());
            }
            chunks.len() == 2
        }
    })
    .await;
    c.send(json!({ "type": "stop", "agentId": "a2" })).await;
    c.expect("Critique annulé", is_message("Critique", "cancelled"))
        .await;
    let h = e.history().await;
    let assistant = messages(&h)
        .into_iter()
        .find(|m| m["authorName"] == "Assistant")
        .unwrap();
    assert_eq!(assistant["status"], "streaming", "l'autre agent continue");
    c.send(json!({ "type": "stop", "agentId": "a1" })).await;
    c.expect("Assistant annulé", is_message("Assistant", "cancelled"))
        .await;
}

#[tokio::test]
async fn permissions_are_shared_between_tabs_and_the_first_answer_wins() {
    let e = env(two_agents()).await;
    let mut c1 = e.join("Maître").await;
    let mut c2 = e.join("Maître (2)").await;
    c1.say("une permission svp").await;
    let p1 = c1.expect("demande", |v| v["type"] == "permission").await;
    let p2 = c2
        .expect("demande vue par l'autre onglet", |v| {
            v["type"] == "permission"
        })
        .await;
    assert_eq!(p1, p2);
    assert_eq!(p1["agentId"], "a1");
    assert_eq!(p1["title"], "Écrire un fichier");
    assert_eq!(
        p1["options"],
        json!([
            { "optionId": "autoriser", "name": "Autoriser", "kind": "allow_once" },
            { "optionId": "refuser", "name": "Refuser", "kind": "reject_once" }
        ])
    );
    let request = p1["requestId"].as_str().unwrap().to_string();
    c1.expect("l'agent attend", is_state("a1", "waiting")).await;

    // Un onglet qui arrive maintenant voit la demande en attente.
    let late = e.join("Tardif").await;
    assert_eq!(late.history["permissions"], json!([p1_without_type(&p1)]));
    assert_eq!(late.history["agents"][0]["state"], "waiting");
    let streaming = messages(&late.history).pop().unwrap();
    assert_eq!(streaming["status"], "streaming");
    assert_eq!(streaming["id"], p1["messageId"]);

    // Réponses sans effet : demande inconnue, option inconnue.
    c2.send(json!({ "type": "permit", "requestId": "inconnue", "optionId": "autoriser" }))
        .await;
    c2.send(json!({ "type": "permit", "requestId": request, "optionId": "n'importe quoi" }))
        .await;
    // La première vraie réponse gagne.
    c2.send(json!({ "type": "permit", "requestId": request, "optionId": "autoriser" }))
        .await;
    let done1 = c1
        .expect("permissionDone", |v| v["type"] == "permissionDone")
        .await;
    assert_eq!(done1["requestId"], request);
    c2.expect("permissionDone aussi", |v| v["type"] == "permissionDone")
        .await;
    c1.send(json!({ "type": "permit", "requestId": request, "optionId": "refuser" }))
        .await;
    let done = c1.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(done["message"]["text"], "Autorisé");
    c1.expect("au repos", is_state("a1", "idle")).await;
    assert_eq!(e.history().await["permissions"], json!([]));
}

fn p1_without_type(p: &Value) -> Value {
    let mut p = p.clone();
    p.as_object_mut().unwrap().remove("type");
    p
}

#[tokio::test]
async fn refusing_a_permission() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    for answer in [Some("refuser"), None] {
        c.say("permission").await;
        let p = c.expect("demande", |v| v["type"] == "permission").await;
        c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": answer }))
            .await;
        let done = c.expect("réponse", is_message("Assistant", "done")).await;
        assert_eq!(done["message"]["text"], "Refusé");
    }
}

#[tokio::test]
async fn stopping_an_agent_withdraws_its_permission_request() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("permission").await;
    let p = c.expect("demande", |v| v["type"] == "permission").await;
    c.send(json!({ "type": "stop", "agentId": "a1" })).await;
    let done = c.expect("retirée", |v| v["type"] == "permissionDone").await;
    assert_eq!(done["requestId"], p["requestId"]);
    c.expect("annulé", is_message("Assistant", "cancelled"))
        .await;
    assert_eq!(e.quiet().await["permissions"], json!([]));
}

#[tokio::test]
async fn queued_messages_are_sent_together_in_one_prompt() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("permission").await;
    let p = c.expect("demande", |v| v["type"] == "permission").await;
    c.say("un").await;
    c.say("deux").await;
    c.expect("deux reçu", |v| {
        v["type"] == "message" && v["message"]["text"] == "deux"
    })
    .await;
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
        .await;
    c.until("lot traité", |v| {
        v["type"] == "message"
            && v["message"]["status"] == "done"
            && v["message"]["text"] == "Reçu : deux [modèle rapide]"
    })
    .await;
    let h = e.quiet().await;
    assert_eq!(
        texts(&h, "Assistant"),
        ["Autorisé", "Reçu : deux [modèle rapide]"]
    );
    let prompts = e.prompts_of("Assistant");
    assert_eq!(prompts.len(), 2);
    assert_eq!(prompts[0].len(), 2);
    assert!(prompts[0][0].starts_with("Tu es l'agent « Assistant »"));
    assert_eq!(prompts[0][1], "[fil] Maître : permission");
    assert_eq!(prompts[1], ["[fil] Maître : un", "[fil] Maître : deux"]);
}

#[tokio::test]
async fn the_chosen_model_is_applied_and_changes_restart_the_session() {
    let mut fort = agent("a1", "Assistant");
    fort["model"] = json!("fort");
    fort["effort"] = json!("haut");
    let e = env(vec![fort.clone(), agent("a2", "Critique")]).await;
    let mut c = e.join("Maître").await;
    c.say("salut").await;
    let done = c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(done["message"]["text"], "Reçu : salut [modèle fort]");
    let before = e.alive_pids();
    assert_eq!(before.len(), 1, "une session : {before:?}");

    // Un autre modèle : la session est relancée au message suivant.
    fort["model"] = json!("rapide");
    e.set_agents(vec![fort, agent("a2", "Critique")]).await;
    for _ in 0..100 {
        if e.alive_pids().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        e.alive_pids().is_empty(),
        "l'ancienne session est arrêtée tout de suite"
    );
    c.say("encore").await;
    let done = c
        .expect("réponse", |v| {
            v["type"] == "message"
                && v["message"]["status"] == "done"
                && v["message"]["text"]
                    .as_str()
                    .unwrap()
                    .starts_with("Reçu : encore")
        })
        .await;
    assert_eq!(done["message"]["text"], "Reçu : encore [modèle rapide]");
    // La nouvelle session reçoit de nouveau la consigne.
    assert_eq!(e.prompts_of("Assistant").len(), 2);
    assert!(e.prompts_of("Assistant")[1][0].starts_with("Tu es l'agent"));
}

#[tokio::test]
async fn a_removed_agent_loses_its_process() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("@Assistant un").await;
    c.expect("Assistant", is_message("Assistant", "done")).await;
    c.say("@Critique deux").await;
    c.expect("Critique", is_message("Critique", "done")).await;
    assert_eq!(e.alive_pids().len(), 2);
    e.set_agents(vec![agent("a2", "Critique")]).await;
    for _ in 0..100 {
        if e.alive_pids().len() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(e.alive_pids().len(), 1);
    // Critique, lui, continue de répondre avec sa session.
    c.say("@Critique trois").await;
    c.expect("Critique encore", |v| {
        v["type"] == "message"
            && v["message"]["text"] == "Reçu : @Critique trois [modèle rapide]"
            && v["message"]["status"] == "done"
    })
    .await;
    assert_eq!(e.prompts_of("Critique").len(), 2);
    assert_eq!(e.alive_pids().len(), 1);
}

#[tokio::test]
async fn an_unchanged_agent_keeps_its_session_when_settings_are_saved() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("un").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    e.set_agents(two_agents()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(e.alive_pids().len(), 1);
}

async fn system_text(c: &mut Client) -> String {
    let m = c
        .expect("message système", |v| {
            v["type"] == "message" && v["message"]["authorKind"] == "system"
        })
        .await;
    assert_eq!(m["message"]["authorName"], "Binome");
    assert_eq!(m["message"]["status"], "done");
    m["message"]["text"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn a_missing_harness_is_reported_in_the_conversation() {
    let mut orphan = agent("a1", "Assistant");
    orphan["harness"] = json!("claude-code");
    let e = env(vec![orphan]).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    let text = system_text(&mut c).await;
    assert_eq!(
        text,
        "Le harness « claude-code » de l'agent « Assistant » est introuvable sur ce PC."
    );
    let h = e.history().await;
    assert_eq!(h["agents"][0]["state"], "error");
    assert_eq!(h["agents"][0]["detail"], text);
    assert_eq!(messages(&h).len(), 2);
}

#[tokio::test]
async fn a_disabled_harness_is_reported() {
    let e = env_with(two_agents(), |store| {
        let mut s = Settings::default();
        s.harnesses.insert(
            "opencode".into(),
            binome_store::HarnessPrefs {
                enabled: false,
                ..Default::default()
            },
        );
        store.save_settings(&s).unwrap();
    })
    .await;
    // `serve` a appliqué les réglages au démarrage.
    e.state
        .agents()
        .set_disabled(["opencode".to_string()])
        .await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    assert_eq!(
        system_text(&mut c).await,
        "Le harness « opencode » de l'agent « Assistant » est désactivé dans les réglages."
    );
    assert!(e.alive_pids().is_empty(), "rien n'a été lancé");
}

#[tokio::test]
async fn a_project_without_agent_says_so() {
    let e = env(vec![]).await;
    let mut c = e.join("Maître").await;
    c.say("il y a quelqu'un ?").await;
    assert_eq!(
        system_text(&mut c).await,
        "Ce projet n'a aucun agent : ajoutes-en un dans les réglages du projet."
    );
    // Mentionner quelqu'un d'inconnu ne réveille personne non plus.
    c.say("@Fantôme ?").await;
    assert_eq!(
        system_text(&mut c).await,
        "Ce projet n'a aucun agent : ajoutes-en un dans les réglages du projet."
    );
}

#[tokio::test]
async fn an_agent_that_needs_to_log_in_is_flagged() {
    let e = env(two_agents()).await;
    e.flags("--needs-auth");
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    let frames = c.until("état", is_state("a1", "needsAuth")).await;
    let state = frames.last().unwrap();
    assert_eq!(state["detail"], "authentification requise");
    assert_eq!(
        system_text(&mut c).await,
        "L'agent « Assistant » doit se connecter dans son harness : authentification requise"
    );
    let h = e.history().await;
    assert_eq!(h["agents"][0]["state"], "needsAuth");
    assert_eq!(h["agents"][0]["detail"], "authentification requise");
    assert_eq!(h["agents"][1]["state"], "idle");

    // Une fois connecté, le message suivant passe.
    e.flags("");
    c.say("on réessaie").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(e.history().await["agents"][0]["state"], "idle");
}

#[tokio::test]
async fn a_crashing_agent_is_reported_then_restarted() {
    let e = env(two_agents()).await;
    e.flags("--crash");
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    let failed = c
        .expect("message en erreur", is_message("Assistant", "error"))
        .await;
    assert_eq!(failed["message"]["text"], "");
    let text = system_text(&mut c).await;
    assert!(
        text.starts_with("L'agent « Assistant » a rencontré une erreur : "),
        "{text}"
    );
    let h = e.quiet_errors().await;
    assert_eq!(h["agents"][0]["state"], "error");
    assert!(
        h["agents"][0]["detail"]
            .as_str()
            .unwrap()
            .contains("arrêté")
    );

    e.flags("");
    c.say("ça repart ?").await;
    let done = c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(
        done["message"]["text"],
        "Reçu : ça repart ? [modèle rapide]"
    );
    assert_eq!(e.quiet().await["agents"][0]["state"], "idle");
}

impl Env {
    /// Comme `quiet`, mais l'état d'erreur de l'agent en panne est attendu.
    async fn quiet_errors(&self) -> Value {
        self.wait_history("agent en erreur", |h| {
            h["agents"][0]["state"] == "error"
                && messages(h).iter().all(|m| m["status"] != "streaming")
        })
        .await
    }
}

#[tokio::test]
async fn processes_stop_when_the_project_is_deleted() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("un").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(e.alive_pids().len(), 1);
    let res = reqwest::Client::new()
        .delete(format!("http://{}/api/projects/{}", e.host, e.project))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "confirm": "supprimer projet" }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 204);
    c.expect("fermeture", |v| v["type"] == "closed").await;
    for _ in 0..100 {
        if e.alive_pids().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("des processus tournent encore : {:?}", e.alive_pids());
}

#[tokio::test]
async fn unfinished_messages_of_a_previous_run_become_errors() {
    let mut project = String::new();
    let e = env_with(vec![], |store| {
        let info = store.create_project("Ancien").unwrap();
        project = info.id.clone();
        let journal = store.journal(&info.id).unwrap();
        journal
            .add_message(&binome_core::protocol::ChatMessage {
                id: "m1".into(),
                channel: "fil".into(),
                author_id: "a1".into(),
                author_name: "Assistant".into(),
                author_kind: binome_core::ActorKind::Agent,
                text: "à moitié".into(),
                thought: String::new(),
                at: "2026-01-01T00:00:00Z".into(),
                status: binome_core::protocol::MessageStatus::Streaming,
                activities: vec![],
            })
            .unwrap();
    })
    .await;
    let c = Client::join(&e.host, &project, "Maître").await;
    let all = messages(&c.history);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["text"], "à moitié");
    assert_eq!(all[0]["status"], "error");
}

#[tokio::test]
async fn nothing_is_said_on_other_channels_or_with_empty_text() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.send(json!({ "type": "say", "channel": "prive", "text": "chut" }))
        .await;
    c.say("   ").await;
    c.say("").await;
    c.say("vrai message").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let h = e.quiet().await;
    assert_eq!(texts(&h, "Maître"), ["vrai message"]);
}

#[tokio::test]
async fn only_the_last_200_messages_are_sent() {
    let mut project = String::new();
    let e = env_with(vec![], |store| {
        let info = store.create_project("Long").unwrap();
        project = info.id.clone();
        let journal = store.journal(&info.id).unwrap();
        for i in 0..205 {
            journal
                .add_message(&binome_core::protocol::ChatMessage {
                    id: format!("m{i}"),
                    channel: "fil".into(),
                    author_id: "h".into(),
                    author_name: "Maître".into(),
                    author_kind: binome_core::ActorKind::Human,
                    text: format!("{i}"),
                    thought: String::new(),
                    at: "2026-01-01T00:00:00Z".into(),
                    status: binome_core::protocol::MessageStatus::Done,
                    activities: vec![],
                })
                .unwrap();
        }
    })
    .await;
    let c = Client::join(&e.host, &project, "Maître").await;
    let all = messages(&c.history);
    assert_eq!(all.len(), 200);
    assert_eq!(all[0]["text"], "5");
    assert_eq!(all[199]["text"], "204");
}

/// Un harness en shell : il écrit « @Critique viens vite », puis attend.
/// `end` dit comment il termine le tour.
fn install_talkative(bin: &Path, command: &str, end: &str) {
    let script = format!(
        r#"#!/bin/sh
if [ "$1" = "--version" ]; then echo 1.0; exit 0; fi
read l; echo '{{"jsonrpc":"2.0","id":0,"result":{{"protocolVersion":1}}}}'
read l; echo '{{"jsonrpc":"2.0","id":1,"result":{{"sessionId":"s"}}}}'
read l; id=$(echo "$l" | sed 's/.*"id":\([0-9]*\).*/\1/')
echo '{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s","update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"@Critique viens vite"}}}}}}}}'
{end}
sleep 30
"#
    );
    let path = bin.join(command);
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[tokio::test]
async fn only_finished_messages_wake_the_agents_they_mention() {
    let data = tempfile::tempdir().unwrap();
    let bin = tempfile::tempdir().unwrap();
    install_harness(bin.path());
    // Interrompu après avoir parlé.
    install_talkative(
        bin.path(),
        "qwen",
        r#"read l; echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":{\"stopReason\":\"cancelled\"}}""#,
    );
    // En erreur après avoir parlé.
    install_talkative(
        bin.path(),
        "gemini",
        r#"echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":{\"code\":-32603,\"message\":\"panne\"}}""#,
    );
    let store = Store::open(data.path()).unwrap();
    let discovery = Agents::with_search(
        store.root(),
        Search {
            dirs: vec![bin.path().to_path_buf()],
            ..Default::default()
        },
    )
    .handshake_timeout(Duration::from_secs(10));
    let state = AppState::with_agents(store, TOKEN, discovery);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(binome_server::serve(listener, state.clone()));
    let project: Value = reqwest::Client::new()
        .post(format!("http://{host}/api/projects"))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "name": "Bavards" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let project = project["id"].as_str().unwrap().to_string();
    let agents = json!([
        { "id": "a1", "name": "Bavard", "harness": "qwen-code" },
        { "id": "a2", "name": "Fautif", "harness": "gemini" },
        { "id": "a3", "name": "Critique", "harness": "opencode" }
    ]);
    let res = reqwest::Client::new()
        .put(format!("http://{host}/api/projects/{project}/settings"))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "agents": agents }))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    state.agents().scan_and_connect().await;

    let mut c = Client::join(&host, &project, "Maître").await;
    c.say("@Bavard parle").await;
    c.expect("il parle", |v| v["type"] == "chunk").await;
    c.send(json!({ "type": "stop", "agentId": "a1" })).await;
    let cancelled = c
        .expect("interrompu", is_message("Bavard", "cancelled"))
        .await;
    assert_eq!(cancelled["message"]["text"], "@Critique viens vite");

    c.say("@Fautif parle").await;
    let failed = c.expect("en erreur", is_message("Fautif", "error")).await;
    assert_eq!(failed["message"]["text"], "@Critique viens vite");

    // Ni l'un ni l'autre n'a réveillé Critique.
    tokio::time::sleep(Duration::from_millis(600)).await;
    let h = Client::join(&host, &project, "Maître").await.history;
    assert!(texts(&h, "Critique").is_empty(), "{h}");
}

#[tokio::test]
async fn a_session_that_died_while_idle_is_restarted() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("un").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let pids = e.alive_pids();
    assert_eq!(pids.len(), 1);
    std::process::Command::new("kill")
        .arg(pids[0].to_string())
        .status()
        .unwrap();
    for _ in 0..100 {
        if e.alive_pids().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    c.say("deux").await;
    let done = c
        .expect("réponse", |v| {
            v["type"] == "message" && v["message"]["text"] == "Reçu : deux [modèle rapide]"
        })
        .await;
    assert_eq!(done["message"]["status"], "done");
    assert_eq!(e.prompts_of("Assistant").len(), 2);
}

#[tokio::test]
async fn a_change_made_during_a_turn_applies_to_the_next_one() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("permission").await;
    let p = c.expect("demande", |v| v["type"] == "permission").await;
    let mut fort = agent("a1", "Assistant");
    fort["model"] = json!("fort");
    e.set_agents(vec![fort, agent("a2", "Critique")]).await;
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
        .await;
    c.expect("fini", is_message("Assistant", "done")).await;
    c.say("et maintenant").await;
    let done = c
        .expect("réponse", |v| {
            v["type"] == "message"
                && v["message"]["status"] == "done"
                && v["message"]["text"]
                    .as_str()
                    .unwrap()
                    .starts_with("Reçu : et")
        })
        .await;
    assert_eq!(
        done["message"]["text"],
        "Reçu : et maintenant [modèle fort]"
    );
}
