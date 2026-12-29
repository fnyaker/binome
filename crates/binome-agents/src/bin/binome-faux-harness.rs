//! Faux harness ACP pour les tests : il parle le protocole sur stdio comme un
//! vrai harness, sans modèle derrière. Voir `docs/conversation.md`.
//!
//! - `--version` affiche `faux-harness 1.0` ;
//! - `--needs-auth` : `session/new` répond par une erreur d'authentification ;
//! - `--tarde` : il met une demi-seconde à démarrer ;
//! - `--crash` : le programme s'arrête dès qu'il reçoit un prompt ;
//! - `limite:<modèle>` : ce modèle a atteint sa limite, le tour échoue ;
//! - `plante:<fichier>` écrit « Je commence. » puis s'arrête, une seule fois :
//!   le fichier, créé dans son dossier de travail, dit que c'est fait ;
//! - la variable `BINOME_FAUX_LOG`, si elle est définie, désigne un fichier où
//!   chaque prompt reçu est ajouté : une ligne JSON, la liste des blocs de texte ;
//! - la variable `BINOME_FAUX_SESSION_LOG`, si elle est définie, désigne un
//!   fichier où chaque `session/new` reçu est ajouté : une ligne JSON, ses
//!   paramètres (`cwd`, `mcpServers`) ;
//! - si `session/new` donne un serveur MCP (`mcpServers`), il le lance, fait
//!   `initialize` puis `notifications/initialized`, et selon le dernier message :
//!   `outil:ecrire <canal> <texte…>`, `outil:ouvrir <Nom1,Nom2> <texte…>`,
//!   `outil:lire <canal>`, `outil:agents` ou `outil:json <nom_outil> <json…>`
//!   (n'importe quel outil, avec ces arguments JSON) appelle l'outil et répond
//!   `Outil : {résultat}` ;
//! - `reseau:<hôte>:<port>` demande un tunnel `CONNECT` au proxy de Binome, par
//!   la socket désignée par `BINOME_PROXY_SOCKET` (le faux moteur de conteneurs
//!   la donne, là où un vrai conteneur passerait par `HTTPS_PROXY`), et répond
//!   `Réseau : {ligne d'état}` ;
//! - `dis:<texte>` répond ce texte, jusqu'à la fin de la ligne ;
//! - `env:<NOM>` répond `Variable : {valeur}` (ou `Variable absente`) ;
//! - un message qui contient `oubli` demande une autorisation puis finit son
//!   tour sans attendre la réponse ;
//! - `permission:<outil>` demande l'autorisation d'utiliser cet outil, nommé à
//!   part de son titre (`permission:<outil>|<titre>` choisit le titre) ; tout
//!   autre message avec `permission` celle d'écrire un
//!   fichier ;
//! - `commande:<ligne>` demande l'autorisation de lancer cette commande, avec
//!   « Autoriser », « Toujours autoriser » et « Refuser » ;
//! - un message qui contient `raconte` écrit, réfléchit, lit le canevas avec un
//!   outil de Binome, change un fichier et conclut ; avec `lentement`, une
//!   pause sépare les étapes ;
//! - `code:<étapes>` change des fichiers de son dossier de travail et cite, comme
//!   un vrai harness, leur chemin complet (`locations`, `diff`) ; une étape par
//!   ligne : `ecrit <chemin> <texte…>` (`\\n` : saut de ligne), `ajoute <chemin>
//!   <texte…>`, `supprime <chemin>`, `lit <chemin>`, `muet <chemin> <texte…>`
//!   (écrit sans rien citer, comme une commande), `attend <fichier>` (jusqu'à ce
//!   qu'il existe, sans le citer), `echoue` (le tour finit en erreur) ;
//! - un message suivi d'un bloc « Contexte joint » est répondu avec
//!   `Contexte : {n} élément(s)` ;
//! - il annonce la commande `compact` juste après `session/new`, sauf avec
//!   `--sans-compact` ; un choix d'option inconnu est refusé ;
//! - `connexion-perdue` : le tour échoue, la connexion est refusée ;
//! - `usage:<used>/<size>` envoie `usage_update` et répond `Usage : used/size` ;
//!   `usage:<used>/<size>/<coût>/<jetons>` dépense aussi : le coût, en dollars,
//!   s'ajoute au total de la session, et les jetons sont ceux du tour ;
//! - `limite-abonnement:<%>/<secondes>` annonce une fenêtre de cinq heures
//!   utilisée à ce point, qui repart dans ce délai ;
//! - le prompt `/compact` compacte (`compaction_update` en cours, un morceau
//!   de résumé, terminé), annonce 1 000 jetons utilisés et répond
//!   « Contexte compacté. » ;
//!   avec `--sans-usage`, il ne l'annonce pas et réfléchit (« Je relis. ») ;
//! - la consigne du « résumé de passation » est répondue par un résumé qui
//!   reprend le dernier message reçu, ou par rien avec `--sans-resume` ;
//! - `compacte-seul` compacte pendant le tour, puis répond comme d'habitude ;
//! - avec `--images`, il annonce `promptCapabilities.image` et ajoute à sa
//!   réponse « Images : {type} ({longueur du base64}), … » ; sans, il refuse un
//!   prompt qui en contient. Le journal des prompts note chaque image
//!   `image:{type}:{base64}` à sa place ;
//! - avec `--mcp-http`, il annonce `mcpCapabilities.http` ;
//! - tout autre argument (par exemple `acp`) est ignoré.
//!
//! Il est multitâche : pendant qu'il écrit sa réponse, il continue de lire
//! `session/cancel` et la réponse à une demande d'autorisation.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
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
    /// `--modes` : l'option de session `mode` ; `--anciens-modes` : la liste `modes`.
    modes: bool,
    anciens_modes: bool,
    mode: Mutex<String>,
    model: Mutex<String>,
    thought_level: Mutex<String>,
    cancelled: AtomicBool,
    /// Réponses du client à nos requêtes (autorisation).
    replies: Mutex<Receiver<Value>>,
    needs_auth: bool,
    crash: bool,
    /// N'annonce pas la commande `compact`.
    no_compact: bool,
    /// `/compact` n'annonce pas le contexte qui reste.
    no_usage: bool,
    /// Le résumé de passation est vide.
    no_summary: bool,
    /// Accepte les images.
    images: bool,
    /// `--mcp-http` : il annonce savoir joindre un serveur MCP par HTTP.
    mcp_http: bool,
    /// Dernière taille de contexte annoncée.
    size: Mutex<Option<u64>>,
    /// Le coût total annoncé, en dollars.
    cout: Mutex<f64>,
    /// Les jetons du tour, pour sa réponse.
    jetons: Mutex<Option<u64>>,
    /// Dernier message reçu (hors consignes de Binome), pour le résumé.
    last: Mutex<String>,
    /// Le serveur MCP donné à `session/new`, s'il y en a un.
    mcp: Mutex<Option<McpClient>>,
}

/// Un serveur MCP en processus fils, parlé en JSON-RPC ligne par ligne.
struct McpClient {
    _child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl McpClient {
    /// Lance `server` (`{ command, args, env }`) et fait la poignée de main.
    fn start(server: &Value) -> Option<McpClient> {
        let mut command = Command::new(server["command"].as_str()?);
        command
            .args(
                server["args"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for var in server["env"].as_array().into_iter().flatten() {
            if let (Some(name), Some(value)) = (var["name"].as_str(), var["value"].as_str()) {
                command.env(name, value);
            }
        }
        let mut child = command.spawn().ok()?;
        let stdin = child.stdin.take()?;
        let stdout = BufReader::new(child.stdout.take()?);
        let mut client = McpClient {
            _child: child,
            stdin,
            stdout,
            next_id: 1,
        };
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "faux-harness", "version": "1.0" }
            }),
        )?;
        client.notify("notifications/initialized");
        Some(client)
    }

    fn write(&mut self, msg: &Value) -> Option<()> {
        writeln!(self.stdin, "{msg}").ok()?;
        self.stdin.flush().ok()
    }

    fn notify(&mut self, method: &str) {
        let _ = self.write(&json!({ "jsonrpc": "2.0", "method": method }));
    }

    /// Envoie une requête et attend sa réponse (`result`).
    fn request(&mut self, method: &str, params: Value) -> Option<Value> {
        let id = self.next_id;
        self.next_id += 1;
        self.write(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        loop {
            let mut line = String::new();
            if self.stdout.read_line(&mut line).ok()? == 0 {
                return None;
            }
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if msg["id"] == id {
                return msg.get("result").cloned();
            }
        }
    }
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

    /// Ses modes : une option de session, ou l'ancienne liste `modes`.
    fn liste_modes(&self, cle: &str) -> Value {
        json!([
            { cle: "demande", "name": "Demande avant d'écrire" },
            { cle: "libre", "name": "Écrit sans demander" },
            { cle: "plan", "name": "Plan" }
        ])
    }

    fn session(&self) -> Value {
        if self.anciens_modes {
            return json!({
                "sessionId": SESSION_ID,
                "modes": { "currentModeId": *self.mode.lock().unwrap(), "availableModes": self.liste_modes("id") }
            });
        }
        json!({ "sessionId": SESSION_ID, "configOptions": self.config_options() })
    }

    fn config_options(&self) -> Value {
        let mut options = self.options_de_base();
        if self.modes
            && let Some(liste) = options.as_array_mut()
        {
            liste.push(json!({
                "id": "mode", "name": "Mode", "category": "mode", "type": "select",
                "currentValue": *self.mode.lock().unwrap(),
                "options": self.liste_modes("value")
            }));
        }
        options
    }

    fn options_de_base(&self) -> Value {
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
    if args.iter().any(|a| a == "--tarde") {
        thread::sleep(Duration::from_millis(500));
    }
    let (tx, rx) = channel();
    let shared = Arc::new(Shared {
        out: Mutex::new(std::io::stdout()),
        model: Mutex::new("rapide".into()),
        modes: args.iter().any(|a| a == "--modes"),
        anciens_modes: args.iter().any(|a| a == "--anciens-modes"),
        mode: Mutex::new("demande".into()),
        thought_level: Mutex::new("bas".into()),
        cancelled: AtomicBool::new(false),
        replies: Mutex::new(rx),
        needs_auth: args.iter().any(|a| a == "--needs-auth"),
        crash: args.iter().any(|a| a == "--crash"),
        no_compact: args.iter().any(|a| a == "--sans-compact"),
        no_usage: args.iter().any(|a| a == "--sans-usage"),
        no_summary: args.iter().any(|a| a == "--sans-resume"),
        images: args.iter().any(|a| a == "--images"),
        mcp_http: args.iter().any(|a| a == "--mcp-http"),
        size: Mutex::new(None),
        cout: Mutex::new(0.0),
        jetons: Mutex::new(None),
        last: Mutex::new(String::new()),
        mcp: Mutex::new(None),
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
                    "agentCapabilities": {
                        "promptCapabilities": { "image": shared.images },
                        "mcpCapabilities": { "http": shared.mcp_http, "sse": false }
                    },
                    "authMethods": []
                }),
            ),
            ("session/new", Some(id)) => {
                if shared.needs_auth {
                    shared.fail(&id, -32000, "authentification requise");
                } else {
                    log_session(&msg["params"]);
                    let server = msg["params"]["mcpServers"].get(0);
                    *shared.mcp.lock().unwrap() = server.and_then(McpClient::start);
                    shared.reply(&id, shared.session());
                    if !shared.no_compact {
                        shared.update(json!({
                            "sessionUpdate": "available_commands_update",
                            "availableCommands": [
                                { "name": "compact", "description": "Compacte le contexte", "input": null }
                            ]
                        }));
                    }
                }
            }
            ("session/set_config_option", Some(id)) => {
                let value = msg["params"]["value"].as_str().unwrap_or_default();
                let known = |values: &[&str]| values.contains(&value);
                match msg["params"]["configId"].as_str() {
                    Some("model") if known(&["rapide", "fort"]) => {
                        *shared.model.lock().unwrap() = value.into()
                    }
                    Some("thought_level") if known(&["bas", "haut"]) => {
                        *shared.thought_level.lock().unwrap() = value.into()
                    }
                    Some("mode") if shared.modes && known(&["demande", "libre", "plan"]) => {
                        *shared.mode.lock().unwrap() = value.into()
                    }
                    _ => {
                        shared.fail(&id, -32602, "valeur inconnue");
                        continue;
                    }
                }
                shared.reply(&id, json!({ "configOptions": shared.config_options() }));
            }
            ("session/set_mode", Some(id)) if shared.anciens_modes => {
                let mode = msg["params"]["modeId"].as_str().unwrap_or_default();
                *shared.mode.lock().unwrap() = mode.into();
                shared.reply(&id, json!({}));
            }
            ("session/prompt", Some(id)) => {
                if shared.crash {
                    std::process::exit(3);
                }
                if last_block(&msg["params"]).strip_prefix("limite:")
                    == Some(shared.model.lock().unwrap().as_str())
                {
                    shared.fail(&id, -32603, "limite d'utilisation atteinte");
                    continue;
                }
                if let Some(fait) = last_block(&msg["params"]).strip_prefix("plante:")
                    && std::fs::File::create_new(fait).is_ok()
                {
                    shared.update(json!({
                        "sessionUpdate": "agent_message_chunk",
                        "content": { "type": "text", "text": "Je commence." }
                    }));
                    std::process::exit(3);
                }
                if !shared.images && !images(&msg["params"]).is_empty() {
                    shared.fail(&id, -32602, "ce harness n'accepte pas d'image");
                    continue;
                }
                if last_block(&msg["params"]) == "connexion-perdue" {
                    shared.fail(&id, -32000, "jeton refusé");
                    continue;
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

/// Le dernier bloc du prompt, sans l'en-tête `[canal] auteur : `.
fn last_block(params: &Value) -> String {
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

const CONTEXT_MARK: &str = "\n\nContexte joint :";

/// Le message, sans le bloc « Contexte joint » qui peut le suivre, et le
/// nombre d'éléments de ce bloc (`None` s'il n'y en a pas).
fn split_context(body: &str) -> (String, Option<usize>) {
    match body.split_once(CONTEXT_MARK) {
        Some((text, context)) => {
            let items = context
                .lines()
                .filter(|l| {
                    ["- note « ", "- canvas « ", "- document « ", "- code « "]
                        .iter()
                        .any(|p| l.starts_with(p))
                })
                .count();
            (text.to_string(), Some(items))
        }
        None => (body.to_string(), None),
    }
}

/// `outil:…` → l'outil MCP à appeler et ses arguments.
fn tool_request(text: &str) -> Option<(String, Value)> {
    let rest = text.strip_prefix("outil:")?;
    let (command, args) = rest.split_once(' ').unwrap_or((rest, ""));
    match command {
        "ecrire" => {
            let (canal, texte) = args.split_once(' ')?;
            Some(("ecrire".into(), json!({ "fil": canal, "texte": texte })))
        }
        "ouvrir" => {
            let (noms, texte) = args.split_once(' ')?;
            let agents: Vec<&str> = noms.split(',').collect();
            Some((
                "ouvrir_fil".into(),
                json!({ "agents": agents, "mission": texte }),
            ))
        }
        "lire" if !args.trim().is_empty() => {
            Some(("lire_fil".into(), json!({ "fil": args.trim() })))
        }
        "agents" => Some(("lister_agents".into(), json!({}))),
        "json" => {
            let (tool, json) = args.split_once(' ')?;
            // Le premier objet JSON compte : une mention peut suivre (`… @Nom`).
            let arguments = serde_json::Deserializer::from_str(json)
                .into_iter::<Value>()
                .next()?
                .ok()?;
            Some((tool.to_string(), arguments))
        }
        _ => None,
    }
}

/// Note les paramètres de `session/new` dans le fichier désigné par
/// `BINOME_FAUX_SESSION_LOG`, s'il y en a un.
fn log_session(params: &Value) {
    let Some(path) = std::env::var_os("BINOME_FAUX_SESSION_LOG") else {
        return;
    };
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{params}");
    }
}

/// Les images du prompt : leur type et leurs octets en base64.
fn images(params: &Value) -> Vec<(&str, &str)> {
    params["prompt"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["type"] == "image")
        .filter_map(|b| Some((b["mimeType"].as_str()?, b["data"].as_str()?)))
        .collect()
}

/// Note le prompt dans le fichier désigné par `BINOME_FAUX_LOG`, s'il y en a un.
fn log_prompt(params: &Value) {
    let Some(path) = std::env::var_os("BINOME_FAUX_LOG") else {
        return;
    };
    let blocks: Vec<String> = params["prompt"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| match b["type"].as_str()? {
            "image" => Some(format!(
                "image:{}:{}",
                b["mimeType"].as_str()?,
                b["data"].as_str()?
            )),
            _ => b["text"].as_str().map(String::from),
        })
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
    let (text, context) = split_context(&last_block(params));
    let handoff = text.contains("résumé de passation");
    if !handoff && text != "/compact" {
        *shared.last.lock().unwrap() = text.clone();
    }
    let stop = if handoff {
        let last = shared.last.lock().unwrap().clone();
        if !shared.no_summary {
            shared.text(
                "agent_message_chunk",
                &format!("Décisions : aucune. État : {last}. Fichiers : aucun. Suite : continuer."),
            );
        }
        "end_turn"
    } else if text == "/compact" {
        compact(shared);
        if shared.no_usage {
            shared.text("agent_thought_chunk", "Je relis.");
        } else {
            let size = shared.size.lock().unwrap().unwrap_or(200_000);
            shared.update(json!({ "sessionUpdate": "usage_update", "used": 1000, "size": size }));
        }
        shared.text("agent_message_chunk", "Contexte compacté.");
        "end_turn"
    } else if let Some((used, size)) = text.strip_prefix("usage:").and_then(usage) {
        *shared.size.lock().unwrap() = Some(size);
        let mut annonce = json!({ "sessionUpdate": "usage_update", "used": used, "size": size });
        let mut depense = first_word(&text).split('/').skip(2);
        if let Some(cout) = depense.next().and_then(|c| c.parse::<f64>().ok()) {
            let mut total = shared.cout.lock().unwrap();
            *total += cout;
            annonce["cost"] = json!({ "amount": *total, "currency": "USD" });
        }
        *shared.jetons.lock().unwrap() = depense.next().and_then(|j| j.parse().ok());
        shared.update(annonce);
        shared.text("agent_message_chunk", &format!("Usage : {used}/{size}"));
        "end_turn"
    } else if let Some((pourcent, secondes)) =
        text.strip_prefix("limite-abonnement:").and_then(usage)
    {
        let repart = time::OffsetDateTime::now_utc() + time::Duration::seconds(secondes as i64);
        let repart = repart
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_default();
        shared.send(json!({
            "jsonrpc": "2.0", "method": "quota/status_update",
            "params": { "pools": [{ "poolId": "plan", "label": "Plan usage", "meters": [{
                "meterId": "five_hour", "label": "5-hour limit", "window": "PT5H",
                "usedPercent": pourcent, "resetsAt": repart
            }] }] }
        }));
        shared.text("agent_message_chunk", &format!("Abonnement : {pourcent} %"));
        "end_turn"
    } else if let Some(steps) = text.strip_prefix("code:") {
        match change_files(shared, steps) {
            Some(stop) => stop,
            None => return shared.fail(id, -32603, "panne simulée"),
        }
    } else if let Some((tool, arguments)) = tool_request(&text) {
        call_tool(shared, &tool, arguments);
        "end_turn"
    } else if let Some(target) = text.strip_prefix("reseau:") {
        shared.text(
            "agent_message_chunk",
            &format!("Réseau : {}", tunnel(first_word(target))),
        );
        "end_turn"
    } else if let Some(dit) = text.strip_prefix("dis:") {
        let ligne = dit.lines().next().unwrap_or_default();
        shared.text("agent_message_chunk", ligne);
        "end_turn"
    } else if let Some(name) = text.strip_prefix("env:") {
        let answer = match std::env::var(first_word(name)) {
            Ok(value) => format!("Variable : {value}"),
            Err(_) => "Variable absente".to_string(),
        };
        shared.text("agent_message_chunk", &answer);
        "end_turn"
    } else if text.contains("quel mode") {
        let mode = shared.mode.lock().unwrap().clone();
        shared.text("agent_message_chunk", &format!("Mode : {mode}"));
        "end_turn"
    } else if let Some(genre) = text.strip_prefix("genre:") {
        ask_kind(shared, first_word(genre))
    } else if let Some(mode) = text.strip_prefix("change-mode:") {
        *shared.mode.lock().unwrap() = first_word(mode).into();
        shared.update(if shared.anciens_modes {
            json!({ "sessionUpdate": "current_mode_update", "currentModeId": first_word(mode) })
        } else {
            json!({ "sessionUpdate": "config_option_update", "configOptions": shared.config_options() })
        });
        shared.text("agent_message_chunk", "Mode changé");
        "end_turn"
    } else if text.contains("oubli") {
        forget_permission(shared)
    } else if text.contains("raconte") {
        tell(shared, text.contains("lentement"))
    } else if let Some(ligne) = text.strip_prefix("commande:") {
        ask_command(shared, ligne.lines().next().unwrap_or_default())
    } else if let Some((_, tool)) = text.split_once("permission:") {
        ask_permission(shared, Some(first_word(tool)))
    } else if text.contains("permission") {
        ask_permission(shared, None)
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
        if text.contains("compacte-seul") {
            compact(shared);
        }
        echo(shared, &text);
        if let Some(n) = context {
            shared.text(
                "agent_message_chunk",
                &format!(" Contexte : {n} élément(s)"),
            );
        }
        let recues: Vec<String> = images(params)
            .iter()
            .map(|(mime, data)| format!("{mime} ({})", data.len()))
            .collect();
        if !recues.is_empty() {
            shared.text(
                "agent_message_chunk",
                &format!(" Images : {}", recues.join(", ")),
            );
        }
        "end_turn"
    };
    let mut fin = json!({ "stopReason": stop });
    if let Some(total) = shared.jetons.lock().unwrap().take() {
        fin["usage"] = json!({ "totalTokens": total, "inputTokens": total, "outputTokens": 0 });
    }
    shared.reply(id, fin);
}

/// Les étapes de `code:` ; `None` : le tour finit en erreur.
fn change_files(shared: &Shared, steps: &str) -> Option<&'static str> {
    let here = std::env::current_dir().unwrap_or_default();
    // Dans un conteneur, un agent cite `/projet/…`.
    let shown = |path: &str| match std::env::var_os("BINOME_FAUX_RACINE") {
        Some(root) => std::path::Path::new(&root).join(path),
        None => here.join(path),
    };
    for (n, step) in steps.lines().map(str::trim).enumerate() {
        let (verb, rest) = step.split_once(' ').unwrap_or((step, ""));
        let (path, text) = rest.split_once(' ').unwrap_or((rest, ""));
        let text = text.replace("\\n", "\n");
        let file = here.join(path);
        if verb == "attend" {
            while !file.exists() {
                if shared.cancelled.load(Ordering::SeqCst) {
                    return Some("cancelled");
                }
                thread::sleep(Duration::from_millis(20));
            }
            continue;
        }
        if verb == "echoue" {
            return None;
        }
        let old = std::fs::read_to_string(&file).ok();
        let new = match verb {
            "ajoute" => old.clone().unwrap_or_default() + &text,
            _ => text,
        };
        match verb {
            "ecrit" | "ajoute" | "muet" => {
                if let Some(parent) = file.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(&file, &new);
            }
            "supprime" => {
                let _ = std::fs::remove_file(&file);
            }
            _ => {}
        }
        if verb == "muet" {
            continue;
        }
        let mut call = json!({
            "sessionUpdate": "tool_call", "toolCallId": format!("c{n}"), "title": step,
            "status": "completed", "locations": [{ "path": shown(path) }]
        });
        call["kind"] = json!(match verb {
            "lit" => "read",
            "supprime" => "delete",
            _ => "edit",
        });
        if call["kind"] == "edit" {
            call["content"] =
                json!([{ "type": "diff", "path": shown(path), "oldText": old, "newText": new }]);
        }
        shared.update(call);
    }
    shared.text("agent_message_chunk", "Fichiers changés.");
    Some("end_turn")
}

/// `<used>/<size>` (le reste, ou une mention, peut suivre).
fn usage(text: &str) -> Option<(u64, u64)> {
    let mut nombres = first_word(text).split('/');
    Some((nombres.next()?.parse().ok()?, nombres.next()?.parse().ok()?))
}

/// Un compactage du harness : en cours, un morceau de résumé, terminé.
fn compact(shared: &Shared) {
    shared.update(json!({
        "sessionUpdate": "compaction_update", "compactionId": "k1", "status": "in_progress"
    }));
    shared.update(json!({
        "sessionUpdate": "compaction_summary_chunk", "compactionId": "k1",
        "content": { "type": "text", "text": "Résumé du harness." }
    }));
    shared.update(json!({
        "sessionUpdate": "compaction_update", "compactionId": "k1", "status": "completed"
    }));
}

/// Le premier mot (une mention peut suivre : `env:NOM @Critique`).
fn first_word(text: &str) -> &str {
    text.split_whitespace().next().unwrap_or_default()
}

/// Demande au proxy de Binome un tunnel vers `target` (`hôte:port`) et rend
/// la ligne d'état de sa réponse.
fn tunnel(target: &str) -> String {
    use std::io::Read;
    let Some(path) = std::env::var_os("BINOME_PROXY_SOCKET") else {
        return "pas de proxy".into();
    };
    let mut stream = match std::os::unix::net::UnixStream::connect(path) {
        Ok(s) => s,
        Err(e) => return format!("proxy injoignable ({e})"),
    };
    let _ = write!(
        stream,
        "CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n\r\n"
    );
    let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
    let mut answer = Vec::new();
    let mut byte = [0u8; 1];
    while !answer.ends_with(b"\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
        answer.push(byte[0]);
    }
    String::from_utf8_lossy(&answer).trim().to_string()
}

/// Appelle un outil du serveur MCP et répond `Outil : {résultat}`.
fn call_tool(shared: &Shared, tool: &str, arguments: Value) {
    let result = match shared.mcp.lock().unwrap().as_mut() {
        None => "aucun serveur MCP".to_string(),
        Some(mcp) => mcp
            .request(
                "tools/call",
                json!({ "name": tool, "arguments": arguments }),
            )
            .and_then(|r| r["content"][0]["text"].as_str().map(String::from))
            .unwrap_or_else(|| "pas de réponse du serveur MCP".to_string()),
    };
    shared.text("agent_message_chunk", &format!("Outil : {result}"));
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

/// Demande une autorisation puis finit son tour sans attendre la réponse
/// (un harness qui abandonne).
fn forget_permission(shared: &Shared) -> &'static str {
    request_permission(shared, None);
    shared.text("agent_message_chunk", "Demandé puis oublié");
    "end_turn"
}

/// Un tour en plusieurs étapes, comme en font les vrais agents.
fn tell(shared: &Shared, slowly: bool) -> &'static str {
    let pause = Duration::from_millis(if slowly { 2500 } else { 0 });
    shared.text("agent_message_chunk", "Je regarde le canevas.");
    shared.text("agent_thought_chunk", "Il y a sans doute déjà un plan.");
    let read = json!({
        "sessionUpdate": "tool_call", "toolCallId": "r1", "kind": "other",
        "title": "mcp__binome__lire_canevas", "status": "in_progress"
    });
    shared.update(read.clone());
    // Les vrais harness répètent une notification sans rien y changer.
    shared.update(read);
    thread::sleep(pause);
    shared.update(json!({
        "sessionUpdate": "tool_call_update", "toolCallId": "r1", "status": "completed",
        "content": [{ "type": "content", "content": { "type": "text", "text": "Canevas vide" } }]
    }));
    shared.text("agent_message_chunk", "Il est vide.");
    shared.text("agent_message_chunk", " J'écris le plan.");
    shared.update(json!({
        "sessionUpdate": "tool_call", "toolCallId": "e1", "kind": "edit",
        "title": "Edit plan.md", "status": "in_progress",
        "content": [{ "type": "diff", "path": "plan.md", "oldText": "# Plan\nvide", "newText": "# Plan\n1. Lire\n2. Écrire" }]
    }));
    thread::sleep(pause);
    shared.update(json!({
        "sessionUpdate": "tool_call_update", "toolCallId": "e1", "status": "completed"
    }));
    shared.text("agent_message_chunk", "Le plan est prêt.");
    "end_turn"
}

/// Demande à lancer une commande, comme Claude Code : l'outil d'abord, puis
/// une demande qui ne redit que son titre.
fn ask_command(shared: &Shared, ligne: &str) -> &'static str {
    shared.update(json!({
        "sessionUpdate": "tool_call", "toolCallId": "t-commande", "title": "Terminal",
        "kind": "execute", "status": "pending", "rawInput": { "command": ligne }
    }));
    shared.send(json!({
        "jsonrpc": "2.0",
        "id": PERMISSION_REQUEST_ID,
        "method": "session/request_permission",
        "params": {
            "sessionId": SESSION_ID,
            "toolCall": { "toolCallId": "t-commande", "title": "Terminal", "name": "Bash" },
            "options": [
                { "optionId": "toujours", "name": "Toujours autoriser", "kind": "allow_always" },
                { "optionId": "autoriser", "name": "Autoriser", "kind": "allow_once" },
                { "optionId": "refuser", "name": "Refuser", "kind": "reject_once" }
            ]
        }
    }));
    wait_answer(shared)
}

/// Demande l'accord pour un outil de cette catégorie ; `switch_mode` propose
/// son plan, comme Claude Code et Codex, et s'arrête s'il est refusé.
fn ask_kind(shared: &Shared, kind: &str) -> &'static str {
    let plan = kind == "switch_mode";
    let call = if plan {
        json!({
            "toolCallId": "t-plan", "title": "Approve Plan", "kind": kind,
            "content": [{ "type": "content", "content": { "type": "text", "text": "1. Lire\n2. Écrire" } }]
        })
    } else {
        json!({ "toolCallId": "t-genre", "title": format!("Outil {kind}"), "kind": kind })
    };
    shared.send(json!({
        "jsonrpc": "2.0",
        "id": PERMISSION_REQUEST_ID,
        "method": "session/request_permission",
        "params": {
            "sessionId": SESSION_ID,
            "toolCall": call,
            "options": [
                { "optionId": "autoriser", "name": "Yes", "kind": "allow_once" },
                { "optionId": "refuser", "name": "No", "kind": "reject_once" }
            ]
        }
    }));
    if !plan {
        return wait_answer(shared);
    }
    let answer = shared.replies.lock().unwrap().recv().ok();
    match answer {
        Some(a) if a["result"]["outcome"]["optionId"] == "autoriser" => {
            shared.text("agent_message_chunk", "Plan réalisé");
            "end_turn"
        }
        _ => "cancelled",
    }
}

fn ask_permission(shared: &Shared, tool: Option<&str>) -> &'static str {
    request_permission(shared, tool);
    wait_answer(shared)
}

fn wait_answer(shared: &Shared) -> &'static str {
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

/// `outil|titre`, ou l'outil seul, qui sert alors de titre.
fn request_permission(shared: &Shared, tool: Option<&str>) {
    let (tool, titre) = match tool.map(|t| t.split_once('|').unwrap_or((t, t))) {
        Some((outil, titre)) => (Some(outil), titre),
        None => (None, "Écrire un fichier"),
    };
    let mut call = json!({ "toolCallId": "t-perm", "title": titre });
    if let Some(tool) = tool {
        call["name"] = json!(tool);
    }
    shared.send(json!({
        "jsonrpc": "2.0",
        "id": PERMISSION_REQUEST_ID,
        "method": "session/request_permission",
        "params": {
            "sessionId": SESSION_ID,
            "toolCall": call,
            "options": [
                { "optionId": "autoriser", "name": "Autoriser", "kind": "allow_once" },
                { "optionId": "refuser", "name": "Refuser", "kind": "reject_once" }
            ]
        }
    }));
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
