//! Faux harness ACP pour les tests : il parle le protocole sur stdio comme un
//! vrai harness, sans modèle derrière. Voir `docs/conversation.md`.
//!
//! - `--version` affiche `faux-harness 1.0` ;
//! - `--needs-auth` : `session/new` répond par une erreur d'authentification ;
//! - `--crash` : le programme s'arrête dès qu'il reçoit un prompt ;
//! - la variable `BINOME_FAUX_LOG`, si elle est définie, désigne un fichier où
//!   chaque prompt reçu est ajouté : une ligne JSON, la liste des blocs de texte ;
//! - tout autre argument (par exemple `acp`) est ignoré.
//!
//! Il est multitâche : pendant qu'il écrit sa réponse, il continue de lire
//! `session/cancel` et la réponse à une demande d'autorisation.

use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

const SESSION_ID: &str = "faux-1";
/// Numéro de la demande d'autorisation envoyée au client.
const PERMISSION_REQUEST_ID: u64 = 9000;

struct Shared {
    out: Mutex<std::io::Stdout>,
    model: Mutex<String>,
    thought_level: Mutex<String>,
    cancelled: AtomicBool,
    /// Réponses du client à nos requêtes (autorisation).
    replies: Mutex<Receiver<Value>>,
    needs_auth: bool,
    crash: bool,
}

impl Shared {
    fn send(&self, msg: Value) {
        let mut out = self.out.lock().unwrap();
        let _ = writeln!(out, "{msg}");
        let _ = out.flush();
    }

    fn reply(&self, id: &Value, result: Value) {
        self.send(json!({ "jsonrpc": "2.0", "id": id, "result": result }));
    }

    fn fail(&self, id: &Value, code: i64, message: &str) {
        self.send(
            json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }),
        );
    }

    fn update(&self, update: Value) {
        self.send(json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": { "sessionId": SESSION_ID, "update": update }
        }));
    }

    fn text(&self, kind: &str, text: &str) {
        self.update(json!({
            "sessionUpdate": kind,
            "content": { "type": "text", "text": text }
        }));
    }

    fn config_options(&self) -> Value {
        json!([
            {
                "id": "model", "name": "Modèle", "category": "model", "type": "select",
                "currentValue": *self.model.lock().unwrap(),
                "options": [
                    { "value": "rapide", "name": "Rapide" },
                    { "value": "fort", "name": "Fort" }
                ]
            },
            {
                "id": "thought_level", "name": "Effort", "category": "thought_level", "type": "select",
                "currentValue": *self.thought_level.lock().unwrap(),
                "options": [
                    { "value": "bas", "name": "Bas" },
                    { "value": "haut", "name": "Haut" }
                ]
            }
        ])
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version") {
        println!("faux-harness 1.0");
        return;
    }
    let (tx, rx) = channel();
    let shared = Arc::new(Shared {
        out: Mutex::new(std::io::stdout()),
        model: Mutex::new("rapide".into()),
        thought_level: Mutex::new("bas".into()),
        cancelled: AtomicBool::new(false),
        replies: Mutex::new(rx),
        needs_auth: args.iter().any(|a| a == "--needs-auth"),
        crash: args.iter().any(|a| a == "--crash"),
    });
    read_loop(&shared, tx);
}

fn read_loop(shared: &Arc<Shared>, replies: Sender<Value>) {
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = msg.get("id").cloned();
        let Some(method) = msg["method"].as_str() else {
            // Réponse à l'une de nos requêtes.
            let _ = replies.send(msg);
            continue;
        };
        match (method, id) {
            ("initialize", Some(id)) => shared.reply(
                &id,
                json!({
                    "protocolVersion": 1,
                    "agentInfo": { "name": "faux-harness", "version": "1.0" },
                    "agentCapabilities": {},
                    "authMethods": []
                }),
            ),
            ("session/new", Some(id)) => {
                if shared.needs_auth {
                    shared.fail(&id, -32000, "authentification requise");
                } else {
                    shared.reply(
                        &id,
                        json!({ "sessionId": SESSION_ID, "configOptions": shared.config_options() }),
                    );
                }
            }
            ("session/set_config_option", Some(id)) => {
                let value = msg["params"]["value"].as_str().unwrap_or_default();
                match msg["params"]["configId"].as_str() {
                    Some("model") => *shared.model.lock().unwrap() = value.into(),
                    Some("thought_level") => *shared.thought_level.lock().unwrap() = value.into(),
                    _ => {}
                }
                shared.reply(&id, json!({ "configOptions": shared.config_options() }));
            }
            ("session/prompt", Some(id)) => {
                if shared.crash {
                    std::process::exit(3);
                }
                shared.cancelled.store(false, Ordering::SeqCst);
                let shared = Arc::clone(shared);
                thread::spawn(move || prompt(&shared, &id, &msg["params"]));
            }
            ("session/cancel", _) => shared.cancelled.store(true, Ordering::SeqCst),
            (_, Some(id)) => shared.fail(&id, -32601, "méthode inconnue"),
            _ => {}
        }
    }
}

/// Le texte du dernier message du prompt, sans l'en-tête `[canal] auteur : `.
fn last_message(params: &Value) -> String {
    let blocks = params["prompt"].as_array().cloned().unwrap_or_default();
    let text = blocks
        .iter()
        .rev()
        .find_map(|b| b["text"].as_str())
        .unwrap_or_default();
    match text.strip_prefix('[').and_then(|t| t.split_once(" : ")) {
        Some((_, body)) => body.to_string(),
        None => text.to_string(),
    }
}

/// Note le prompt dans le fichier désigné par `BINOME_FAUX_LOG`, s'il y en a un.
fn log_prompt(params: &Value) {
    let Some(path) = std::env::var_os("BINOME_FAUX_LOG") else {
        return;
    };
    let blocks: Vec<&str> = params["prompt"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| b["text"].as_str())
        .collect();
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{}", json!(blocks));
    }
}

fn prompt(shared: &Shared, id: &Value, params: &Value) {
    log_prompt(params);
    let text = last_message(params);
    let stop = if text.contains("permission") {
        ask_permission(shared)
    } else if text.contains("lent") {
        slow(shared)
    } else if let Some(rest) = text.split("relaie à ").nth(1) {
        let target = rest.split_whitespace().next().unwrap_or("@personne");
        shared.text(
            "agent_message_chunk",
            &format!(
                "Je transmets à {}.",
                target.trim_end_matches(['.', ',', '!'])
            ),
        );
        "end_turn"
    } else {
        echo(shared, &text);
        "end_turn"
    };
    shared.reply(id, json!({ "stopReason": stop }));
}

fn echo(shared: &Shared, text: &str) {
    shared.text("agent_thought_chunk", "Je réfléchis.");
    shared.update(json!({
        "sessionUpdate": "tool_call", "toolCallId": "t1",
        "title": "Lecture du canevas", "kind": "read", "status": "pending"
    }));
    shared.update(json!({
        "sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed"
    }));
    let model = shared.model.lock().unwrap().clone();
    shared.text("agent_message_chunk", "Reçu : ");
    shared.text("agent_message_chunk", text);
    shared.text("agent_message_chunk", &format!(" [modèle {model}]"));
}

fn ask_permission(shared: &Shared) -> &'static str {
    shared.send(json!({
        "jsonrpc": "2.0",
        "id": PERMISSION_REQUEST_ID,
        "method": "session/request_permission",
        "params": {
            "sessionId": SESSION_ID,
            "toolCall": { "toolCallId": "t-perm", "title": "Écrire un fichier" },
            "options": [
                { "optionId": "autoriser", "name": "Autoriser", "kind": "allow_once" },
                { "optionId": "refuser", "name": "Refuser", "kind": "reject_once" }
            ]
        }
    }));
    let answer = shared.replies.lock().unwrap().recv().ok();
    if shared.cancelled.load(Ordering::SeqCst) {
        return "cancelled";
    }
    let allowed = answer
        .as_ref()
        .is_some_and(|a| a["result"]["outcome"]["optionId"] == "autoriser");
    shared.text(
        "agent_message_chunk",
        if allowed { "Autorisé" } else { "Refusé" },
    );
    "end_turn"
}

fn slow(shared: &Shared) -> &'static str {
    for _ in 0..200 {
        if shared.cancelled.load(Ordering::SeqCst) {
            return "cancelled";
        }
        shared.text("agent_message_chunk", ".");
        thread::sleep(Duration::from_millis(100));
    }
    "end_turn"
}
