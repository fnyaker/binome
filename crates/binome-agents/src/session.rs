//! Session de travail ACP : un processus de harness, une session, des tours
//! de parole.
//!
//! Contrairement à [`crate::acp::handshake`], qui ne fait que vérifier qu'un
//! harness répond, une [`Session`] reste ouverte : on lui envoie des prompts
//! (`session/prompt`), on reçoit en direct ce qu'il écrit ([`Event`]), on peut
//! l'interrompre ([`Session::cancel`]) et répondre à ses demandes
//! d'autorisation. Le processus s'arrête quand la session est abandonnée.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use binome_core::protocol::{
    Activity, HarnessCommand, PermissionKind, PermissionOption, PlanEntry, PlanStatus, ToolStatus,
};
use binome_langue::{tr, trn};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;

use crate::acp::{self, AcpCommand, ConfigOption, PROTOCOL_VERSION};
use crate::depense::{self, Compte, Depense, Limite};

/// Comment lancer une session.
#[derive(Debug, Clone)]
pub struct SessionConfig {
    pub command: AcpCommand,
    /// Dossier de travail du processus lancé, sur le PC.
    pub cwd: PathBuf,
    /// Dossier que le harness voit, envoyé dans `session/new` : `/projet` dans
    /// un conteneur. Absent : `cwd`.
    pub agent_cwd: Option<PathBuf>,
    /// Commande lancée sans attendre quand la session s'arrête : retirer le
    /// conteneur (Docker ne l'arrête pas quand on tue son client).
    pub cleanup: Option<AcpCommand>,
    /// Modèle choisi (valeur de l'option ACP de catégorie `model`).
    pub model: Option<String>,
    /// Effort choisi (option de catégorie `thought_level`).
    pub effort: Option<String>,
    /// Les autres options choisies : l'id de l'option et sa valeur. Ce que le
    /// harness n'annonce pas est laissé.
    pub options: BTreeMap<String, String>,
    /// Serveurs MCP à donner au harness (`mcpServers` de `session/new`), tels
    /// que l'ACP les décrit : `{ name, command, args, env }`, ou
    /// `{ type, name, url, headers }` pour ceux qui se joignent par HTTP.
    pub mcp_servers: Vec<Value>,
    /// Délai pour lancer le processus et ouvrir la session.
    pub timeout: Duration,
}

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    Spawn(std::io::Error),
    Timeout(u64),
    Exited(String),
    /// Le harness demande à l'utilisateur de se connecter.
    NeedsAuth(String),
    Rejected(String),
    /// Le conteneur n'a pas pu être préparé (image, configuration).
    Container(String),
    /// L'ordinateur où il tournait est parti.
    Machine(String),
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let dit = match self {
            SessionError::Spawn(e) => tr!("impossible de lancer le harness : {e}"),
            SessionError::Timeout(n) => trn!(
                *n,
                "le harness n'a pas répondu dans les {n} secondes",
                "le harness n'a pas répondu dans les {n} secondes"
            ),
            SessionError::Exited(detail) => tr!("le harness s'est arrêté{detail}"),
            SessionError::NeedsAuth(e) => tr!("connexion requise : {e}"),
            SessionError::Rejected(e) => tr!("le harness a refusé : {e}"),
            SessionError::Container(e) => e.clone(),
            SessionError::Machine(nom) => tr!("« {nom} » s'est éteinte"),
        };
        f.write_str(&dit)
    }
}

/// Un bloc d'un prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Text(String),
    /// Une image en base64 : seulement si [`Session::accepts_images`].
    Image {
        mime: String,
        data: String,
    },
}

impl Block {
    fn json(&self) -> Value {
        match self {
            Block::Text(t) => json!({ "type": "text", "text": t }),
            Block::Image { mime, data } => {
                json!({ "type": "image", "mimeType": mime, "data": data })
            }
        }
    }
}

/// Ce que le harness écrit pendant un tour.
#[derive(Debug)]
pub enum Event {
    /// Morceau de la réponse.
    Text(String),
    /// Morceau de réflexion.
    Thought(String),
    /// Un outil ou le plan : l'activité de même identifiant est remplacée.
    Activity(Activity),
    /// Le harness demande l'autorisation de faire quelque chose.
    Permission(PermissionRequest),
    /// Le contexte utilisé (`usage_update`).
    Usage(Usage),
    /// Le harness compacte son contexte (`compaction_update`).
    Compaction(Compaction),
}

/// Le contexte d'une session, en jetons, tel que le harness l'annonce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub used: u64,
    pub size: u64,
}

/// Où en est un compactage du harness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compaction {
    pub id: String,
    pub status: CompactionStatus,
    /// Le résumé reçu jusqu'ici (`summary`, puis `compaction_summary_chunk`).
    pub summary: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompactionStatus {
    InProgress,
    Completed,
    Failed,
    Cancelled,
    /// Valeur propre au harness (commence par `_`).
    Other(String),
}

#[derive(Debug)]
pub struct PermissionRequest {
    pub title: String,
    /// Le nom technique de l'outil, quand le harness le donne à part du titre
    /// (`mcp__binome__ecrire`) : un titre peut être une commande écrite par
    /// l'agent, pas ce nom.
    pub tool: Option<String>,
    /// La ligne de commande qu'il veut lancer, si c'en est une.
    pub command: Option<String>,
    /// La catégorie ACP de l'outil (`edit`, `execute`, `switch_mode`…).
    pub category: Option<String>,
    /// Ce que l'outil montre : la différence d'un fichier, ou le plan que
    /// l'agent propose en voulant quitter le mode plan.
    pub detail: Option<String>,
    pub options: Vec<PermissionOption>,
    /// `Some(optionId)` : option choisie ; `None` : demande annulée.
    /// Abandonner l'expéditeur annule aussi la demande.
    pub reply: oneshot::Sender<Option<String>>,
}

/// Pourquoi un tour s'est terminé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopReason {
    EndTurn,
    Cancelled,
    /// Autre raison donnée par le harness (`max_tokens`, `refusal`…).
    Other(String),
}

type Reply = Result<Value, RpcError>;

#[derive(Debug)]
struct RpcError {
    code: i64,
    message: String,
}

struct Shared {
    stdin: tokio::sync::Mutex<ChildStdin>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Reply>>>,
    /// Où vont les événements du tour en cours.
    sink: Mutex<Option<mpsc::UnboundedSender<Event>>>,
    /// Signal envoyé à chaque annulation : réveille les demandes
    /// d'autorisation en attente.
    cancel: watch::Sender<()>,
    next_id: AtomicU64,
    alive: AtomicBool,
    /// Dernières lignes écrites par le harness sur sa sortie d'erreur.
    stderr_tail: Mutex<Vec<String>>,
    stderr_task: Mutex<Option<JoinHandle<()>>>,
    /// Dernière liste de commandes annoncée (`available_commands_update`),
    /// pendant un tour ou non.
    commands: Mutex<Vec<HarnessCommand>>,
    /// Ce que la session dépense (voir [`crate::depense`]).
    compte: Mutex<Compte>,
    /// Les limites de l'abonnement, à leur dernière annonce, pendant un tour
    /// ou non.
    limites: Mutex<Option<Vec<Limite>>>,
    /// Les options de la session, à leur dernière annonce.
    options: Mutex<Vec<ConfigOption>>,
}

pub struct Session {
    shared: Arc<Shared>,
    session_id: String,
    /// Ses modes se règlent par `session/set_mode` : un harness d'avant les
    /// options de session.
    anciens_modes: bool,
    /// Le mode où il travaille hors du mode plan.
    ordinaire: Option<String>,
    /// `promptCapabilities.image` de la réponse à `initialize`.
    images: bool,
    /// Les serveurs MCP que le harness ne sait pas joindre : nom et transport.
    mcp_refused: Vec<(String, String)>,
    pid: Option<u32>,
    cleanup: Option<AcpCommand>,
    /// Garde le processus : `kill_on_drop` l'arrête avec la session.
    _child: Child,
}

impl Session {
    /// Lance le harness, ouvre une session et applique le modèle et l'effort
    /// choisis.
    pub async fn start(config: SessionConfig) -> Result<Session, SessionError> {
        let mut command = Command::new(&config.command.program);
        command
            .args(&config.command.args)
            .envs(config.command.env.iter().cloned())
            .current_dir(&config.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = crate::detect::spawn(&mut command)
            .await
            .map_err(SessionError::Spawn)?;
        let pid = child.id();
        let stdin = child.stdin.take().expect("stdin");
        let stdout = child.stdout.take().expect("stdout");
        let stderr = child.stderr.take().expect("stderr");

        let (cancel, _) = watch::channel(());
        let shared = Arc::new(Shared {
            stdin: tokio::sync::Mutex::new(stdin),
            pending: Mutex::new(HashMap::new()),
            sink: Mutex::new(None),
            cancel,
            next_id: AtomicU64::new(0),
            alive: AtomicBool::new(true),
            stderr_tail: Mutex::new(Vec::new()),
            stderr_task: Mutex::new(None),
            commands: Mutex::new(Vec::new()),
            compte: Mutex::default(),
            limites: Mutex::default(),
            options: Mutex::default(),
        });
        let tail = Arc::clone(&shared);
        *shared.stderr_task.lock().unwrap() = Some(tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let mut tail = tail.stderr_tail.lock().unwrap();
                if tail.len() == 5 {
                    tail.remove(0);
                }
                tail.push(line);
            }
        }));
        // Le lecteur s'arrête de lui-même quand le processus ferme sa sortie.
        tokio::spawn(read_loop(Arc::clone(&shared), stdout));
        let mut session = Session {
            shared,
            session_id: String::new(),
            anciens_modes: false,
            ordinaire: None,
            images: false,
            mcp_refused: Vec::new(),
            pid,
            cleanup: config.cleanup.clone(),
            _child: child,
        };
        let secs = config.timeout.as_secs();
        match tokio::time::timeout(config.timeout, session.open(&config)).await {
            Ok(Ok(())) => Ok(session),
            Ok(Err(e)) => Err(e),
            Err(_) => Err(SessionError::Timeout(secs)),
        }
    }

    /// `initialize`, `session/new`, puis les options choisies.
    async fn open(&mut self, config: &SessionConfig) -> Result<(), SessionError> {
        let init = json!({
            "protocolVersion": PROTOCOL_VERSION,
            "clientCapabilities": {
                "fs": { "readTextFile": false, "writeTextFile": false },
                "terminal": false,
                // Binome affiche les compactages du harness (docs/contexte.md).
                "session": { "compaction": {} }
            },
            "clientInfo": { "name": "binome", "title": "Binome", "version": env!("CARGO_PKG_VERSION") }
        });
        let answer = self.call("initialize", init).await?;
        self.images = answer["agentCapabilities"]["promptCapabilities"]["image"] == true;
        // `mcpCapabilities` dit quels transports le harness connaît ; une
        // commande (sans `type`) l'est toujours.
        let known = &answer["agentCapabilities"]["mcpCapabilities"];
        let mut servers = Vec::new();
        for server in &config.mcp_servers {
            match server["type"].as_str() {
                Some(transport) if known[transport] != true => self.mcp_refused.push((
                    server["name"].as_str().unwrap_or_default().to_string(),
                    transport.to_string(),
                )),
                _ => servers.push(server),
            }
        }
        let new = self
            .call(
                "session/new",
                json!({
                    "cwd": config.agent_cwd.as_ref().unwrap_or(&config.cwd),
                    "mcpServers": servers
                }),
            )
            .await
            .map_err(|e| match e {
                CallError::Rpc(rpc) if needs_auth(&rpc) => SessionError::NeedsAuth(rpc.message),
                e => e.into(),
            })?;
        self.session_id = new["sessionId"].as_str().unwrap_or_default().to_string();
        self.anciens_modes = !new["configOptions"].is_array();
        *self.shared.options.lock().unwrap() = acp::parse_options(&new);
        // Un choix refusé laisse le harness à sa valeur par défaut.
        for (category, wanted) in [("model", &config.model), ("thought_level", &config.effort)] {
            let id = self.option(
                |o| o.category.as_deref() == Some(category),
                |o| o.id.clone(),
            );
            if let (Some(id), Some(wanted)) = (id, wanted) {
                self.regler(&id, wanted).await;
            }
        }
        for (id, wanted) in &config.options {
            let known = |o: &ConfigOption| &o.id == id && o.propose(wanted);
            if self.option(known, |_| ()).is_some() {
                self.regler(id, wanted).await;
            }
        }
        self.ordinaire = self.option(ConfigOption::planifie, |o| o.current_value.clone());
        Ok(())
    }

    /// Ce que `lire` dit de la première option qui convient.
    fn option<T>(
        &self,
        convient: impl Fn(&ConfigOption) -> bool,
        lire: impl Fn(&ConfigOption) -> T,
    ) -> Option<T> {
        let options = self.shared.options.lock().unwrap();
        options.iter().find(|o| convient(o)).map(lire)
    }

    /// Donne sa valeur à une option, sauf si elle l'a déjà ; `false` : le
    /// harness l'a refusée.
    async fn regler(&self, id: &str, value: &str) -> bool {
        if self.option(|o| o.id == id && o.current_value == value, |_| ()) == Some(()) {
            return true;
        }
        let session = &self.session_id;
        let answer = if self.anciens_modes && id == acp::MODE {
            let params = json!({ "sessionId": session, "modeId": value });
            self.call("session/set_mode", params).await
        } else {
            let params = json!({ "sessionId": session, "configId": id, "value": value });
            self.call("session/set_config_option", params).await
        };
        let Ok(answer) = answer else { return false };
        let mut options = self.shared.options.lock().unwrap();
        if answer["configOptions"].is_array() {
            *options = acp::parse_options(&answer);
        } else {
            choisir(&mut options, id, value);
        }
        true
    }

    /// Met la session en mode plan, ou la ramène au mode où elle travaille
    /// d'ordinaire. `false` : ce harness n'a pas de mode plan.
    pub async fn planifier(&self, plan: bool) -> bool {
        let Some((id, actuel)) = self.option(ConfigOption::planifie, |o| {
            (o.id.clone(), o.current_value.clone())
        }) else {
            return false;
        };
        match &self.ordinaire {
            _ if plan => self.regler(&id, acp::PLAN).await,
            Some(mode) if actuel == acp::PLAN => self.regler(&id, mode).await,
            _ => true,
        }
    }

    /// Identifiant du processus du harness.
    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    /// Le modèle de la session : la valeur de l'option `model` une fois les
    /// choix appliqués ; aucun si le harness n'en propose pas.
    pub fn model(&self) -> Option<String> {
        self.option(
            |o| o.category.as_deref() == Some("model"),
            |o| o.current_value.clone(),
        )
    }

    /// Les serveurs MCP qui n'ont pas été donnés, le harness ne connaissant
    /// pas leur transport (`http`, `sse`) : `(nom, transport)`.
    pub fn mcp_refused(&self) -> &[(String, String)] {
        &self.mcp_refused
    }

    /// Le harness accepte-t-il des images dans un prompt ?
    pub fn accepts_images(&self) -> bool {
        self.images
    }

    /// Les commandes que le harness annonce en ce moment.
    pub fn commands(&self) -> Vec<HarnessCommand> {
        self.shared.commands.lock().unwrap().clone()
    }

    /// Le harness annonce-t-il la commande `name` (sans `/`) ?
    pub fn has_command(&self, name: &str) -> bool {
        self.shared
            .commands
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.name == name)
    }

    /// Ce que la session a dépensé depuis le dernier appel.
    pub fn prendre_depense(&self) -> Depense {
        self.shared.compte.lock().unwrap().prendre()
    }

    /// Les limites de l'abonnement, si le harness les a annoncées depuis le
    /// dernier appel.
    pub fn prendre_limites(&self) -> Option<Vec<Limite>> {
        self.shared.limites.lock().unwrap().take()
    }

    /// Le processus tourne-t-il encore ?
    pub fn is_alive(&self) -> bool {
        self.shared.alive.load(Ordering::SeqCst)
    }

    /// Envoie un prompt (un bloc de texte par élément) et attend la fin du
    /// tour. Les événements arrivent dans `events` pendant ce temps ; le canal
    /// est fermé quand le tour est fini.
    pub async fn prompt(
        &self,
        blocks: &[String],
        events: mpsc::UnboundedSender<Event>,
    ) -> Result<StopReason, SessionError> {
        let blocks: Vec<Block> = blocks.iter().cloned().map(Block::Text).collect();
        self.prompt_blocks(&blocks, events).await
    }

    /// Comme [`Session::prompt`], avec des blocs de texte et d'image.
    pub async fn prompt_blocks(
        &self,
        blocks: &[Block],
        events: mpsc::UnboundedSender<Event>,
    ) -> Result<StopReason, SessionError> {
        *self.shared.sink.lock().unwrap() = Some(events);
        let prompt: Vec<Value> = blocks.iter().map(Block::json).collect();
        let result = self
            .call(
                "session/prompt",
                json!({ "sessionId": self.session_id, "prompt": prompt }),
            )
            .await;
        *self.shared.sink.lock().unwrap() = None;
        let result = result.map_err(|e| match e {
            CallError::Rpc(rpc) if rpc.code == AUTH_REQUIRED => {
                SessionError::NeedsAuth(rpc.message)
            }
            e => e.into(),
        })?;
        self.shared.compte.lock().unwrap().fin_de_tour(&result);
        Ok(match result["stopReason"].as_str().unwrap_or("end_turn") {
            "end_turn" => StopReason::EndTurn,
            "cancelled" => StopReason::Cancelled,
            other => StopReason::Other(other.to_string()),
        })
    }

    /// Interrompt le tour en cours ; les demandes d'autorisation en attente
    /// reçoivent `cancelled`.
    pub async fn cancel(&self) {
        self.shared.cancel.send_replace(());
        let _ = write_line(
            &self.shared,
            &json!({
                "jsonrpc": "2.0",
                "method": "session/cancel",
                "params": { "sessionId": self.session_id }
            }),
        )
        .await;
    }

    async fn call(&self, method: &str, params: Value) -> Result<Value, CallError> {
        let shared = &self.shared;
        let id = shared.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        shared.pending.lock().unwrap().insert(id, tx);
        if !shared.alive.load(Ordering::SeqCst) {
            shared.pending.lock().unwrap().remove(&id);
            return Err(CallError::Exited(exit_detail(shared).await));
        }
        let request = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        if write_line(shared, &request).await.is_err() {
            shared.pending.lock().unwrap().remove(&id);
            return Err(CallError::Exited(exit_detail(shared).await));
        }
        match rx.await {
            Ok(Ok(result)) => Ok(result),
            Ok(Err(rpc)) => Err(CallError::Rpc(rpc)),
            Err(_) => Err(CallError::Exited(exit_detail(shared).await)),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let Some(cleanup) = self.cleanup.take() else {
            return;
        };
        // Sans attendre : l'arrêt de la session ne dépend pas du moteur de
        // conteneurs. Un fil détaché lance la commande et la laisse finir.
        std::thread::spawn(move || run_cleanup(&cleanup));
    }
}

/// Lance la commande de nettoyage et attend sa fin. Réessaie brièvement sur
/// « Text file busy » (voir [`crate::detect::spawn`]).
#[mutants::skip] // la reprise sur ETXTBSY ne se reproduit pas à volonté
fn run_cleanup(cleanup: &AcpCommand) {
    for _ in 0..10 {
        let status = std::process::Command::new(&cleanup.program)
            .args(&cleanup.args)
            .envs(cleanup.env.iter().cloned())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        match status {
            Err(e) if crate::detect::is_busy(&e) => std::thread::sleep(Duration::from_millis(20)),
            _ => return,
        }
    }
}

#[derive(Debug)]
enum CallError {
    Rpc(RpcError),
    Exited(String),
}

impl From<CallError> for SessionError {
    fn from(e: CallError) -> Self {
        match e {
            CallError::Rpc(rpc) => SessionError::Rejected(rpc.message),
            CallError::Exited(detail) => SessionError::Exited(detail),
        }
    }
}

/// Le code ACP « authentification requise ».
const AUTH_REQUIRED: i64 = -32000;

fn needs_auth(e: &RpcError) -> bool {
    e.code == AUTH_REQUIRED || e.message.to_lowercase().contains("auth")
}

/// Explique pourquoi le processus s'est arrêté : « (dernières lignes d'erreur) ».
async fn exit_detail(shared: &Shared) -> String {
    let task = shared.stderr_task.lock().unwrap().take();
    if let Some(task) = task {
        let _ = tokio::time::timeout(Duration::from_millis(300), task).await;
    }
    let tail = shared.stderr_tail.lock().unwrap().join(" / ");
    if tail.is_empty() {
        String::new()
    } else {
        format!(" ({tail})")
    }
}

async fn write_line(shared: &Shared, msg: &Value) -> std::io::Result<()> {
    let mut stdin = shared.stdin.lock().await;
    stdin.write_all(format!("{msg}\n").as_bytes()).await?;
    stdin.flush().await
}

/// Lit ce que dit le harness : réponses, notifications, requêtes.
async fn read_loop(shared: Arc<Shared>, stdout: tokio::process::ChildStdout) {
    let mut lines = BufReader::new(stdout).lines();
    let mut seen = Seen::default();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        match (msg.get("method").and_then(Value::as_str), msg.get("id")) {
            (Some("session/request_permission"), Some(id)) => {
                request_permission(&shared, id.clone(), &msg["params"], &seen).await;
            }
            (Some(_), Some(id)) => {
                let _ = write_line(
                    &shared,
                    &json!({
                        "jsonrpc": "2.0", "id": id,
                        "error": { "code": -32601, "message": tr!("méthode non prise en charge") }
                    }),
                )
                .await;
            }
            (Some("session/update"), None) => {
                let update = &msg["params"]["update"];
                if update["sessionUpdate"] == "usage_update" {
                    shared.compte.lock().unwrap().annonce(update);
                }
                match update["sessionUpdate"].as_str() {
                    Some("config_option_update") if update["configOptions"].is_array() => {
                        *shared.options.lock().unwrap() = acp::parse_options(update);
                    }
                    Some("current_mode_update") => {
                        if let Some(mode) = update["currentModeId"].as_str() {
                            choisir(&mut shared.options.lock().unwrap(), acp::MODE, mode);
                        }
                    }
                    _ => {}
                }
                if update["sessionUpdate"] == "available_commands_update" {
                    *shared.commands.lock().unwrap() = commands(update);
                } else if let Some(event) = translate(update, &mut seen) {
                    send(&shared, event);
                }
            }
            (Some("quota/status_update"), None) => {
                if let Some(limites) = depense::limites(&msg["params"]) {
                    *shared.limites.lock().unwrap() = Some(limites);
                }
            }
            (Some(_), None) => {}
            (None, Some(id)) => {
                let Some(id) = id.as_u64() else { continue };
                let reply = match msg.get("error") {
                    Some(e) => Err(RpcError {
                        code: e["code"].as_i64().unwrap_or(0),
                        message: e["message"]
                            .as_str()
                            .unwrap_or("erreur inconnue")
                            .to_string(),
                    }),
                    None => Ok(msg["result"].clone()),
                };
                if let Some(tx) = shared.pending.lock().unwrap().remove(&id) {
                    let _ = tx.send(reply);
                }
            }
            (None, None) => {}
        }
    }
    // Le processus a fermé sa sortie : plus aucune réponse ne viendra.
    shared.alive.store(false, Ordering::SeqCst);
    shared.pending.lock().unwrap().clear();
}

/// Retient la nouvelle valeur d'une option.
fn choisir(options: &mut [ConfigOption], id: &str, value: &str) {
    if let Some(option) = options.iter_mut().find(|o| o.id == id) {
        option.current_value = value.to_string();
    }
}

fn send(shared: &Shared, event: Event) {
    if let Some(sink) = shared.sink.lock().unwrap().as_ref() {
        let _ = sink.send(event);
    }
}

/// Ce que le lecteur retient d'une notification à l'autre.
#[derive(Default)]
struct Seen {
    /// Ce que l'on sait de chaque outil.
    tools: HashMap<String, Tool>,
    /// Le résumé de chaque compactage du harness.
    summaries: HashMap<String, String>,
}

/// Un outil, tel que ses notifications l'ont décrit jusqu'ici.
struct Tool {
    title: String,
    status: ToolStatus,
    category: Option<String>,
    detail: Option<String>,
    /// La commande de ses arguments (`rawInput`).
    command: Option<String>,
    /// Les chemins cités, tels que l'agent les écrit.
    files: Vec<String>,
}

/// Au plus autant de fichiers cités par un outil.
const MAX_FILES: usize = 100;

/// Les chemins que cite une notification d'outil : ses emplacements, puis les
/// fichiers dont elle montre la différence.
fn cited(update: &Value) -> impl Iterator<Item = &str> {
    let paths = |list: &'static str| update[list].as_array().into_iter().flatten();
    paths("locations")
        .chain(paths("content").filter(|c| c["type"] == "diff"))
        .filter_map(|c| c["path"].as_str())
        .filter(|p| !p.is_empty())
}

/// Ce que montre un outil : ses textes et ses changements de fichiers, dans
/// l'ordre. Rien à montrer : `None`.
fn tool_detail(content: &Value) -> Option<String> {
    let parts: Vec<String> = content
        .as_array()?
        .iter()
        .filter_map(|part| match part["type"].as_str()? {
            "content" => part["content"]["text"]
                .as_str()
                .map(|t| unfenced(t.trim()).to_string()),
            "diff" => Some(diff(
                part["path"].as_str().unwrap_or_default(),
                part["oldText"].as_str().unwrap_or_default(),
                part["newText"].as_str().unwrap_or_default(),
            )),
            _ => None,
        })
        .filter(|t| !t.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n"))
}

/// Un texte qui n'est qu'un bloc de code Markdown, sans ses clôtures.
fn unfenced(text: &str) -> &str {
    text.strip_prefix("```")
        .and_then(|t| t.strip_suffix("```"))
        .and_then(|t| t.split_once('\n'))
        .map_or(text, |(_, body)| body.trim_end())
}

/// Le chemin, puis les lignes retirées (`- `) et ajoutées (`+ `), sans celles
/// du début et de la fin qui n'ont pas changé.
fn diff(path: &str, old: &str, new: &str) -> String {
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let (old, new) = (&old[start..], &new[start..]);
    let end = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let mut lines = vec![path.to_string()];
    lines.extend(old[..old.len() - end].iter().map(|l| format!("- {l}")));
    lines.extend(new[..new.len() - end].iter().map(|l| format!("+ {l}")));
    lines.join("\n")
}

/// Les commandes d'un `available_commands_update` ; une commande sans nom
/// est ignorée.
fn commands(update: &Value) -> Vec<HarnessCommand> {
    update["availableCommands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            Some(HarnessCommand {
                name: c["name"].as_str()?.to_string(),
                description: c["description"].as_str().unwrap_or_default().to_string(),
                hint: c["input"]["hint"].as_str().map(String::from),
            })
        })
        .collect()
}

/// Le texte des blocs `text` d'une liste de blocs de contenu.
fn blocks_text(blocks: &[Value]) -> String {
    blocks.iter().filter_map(|b| b["text"].as_str()).collect()
}

/// `compaction_update` → événement ; `summary` remplace le résumé retenu
/// (`null` l'efface, absent le garde).
fn compaction(update: &Value, summaries: &mut HashMap<String, String>) -> Option<Event> {
    let id = update["compactionId"].as_str()?.to_string();
    match update.get("summary") {
        Some(Value::Array(blocks)) => {
            summaries.insert(id.clone(), blocks_text(blocks));
        }
        Some(Value::Null) => {
            summaries.remove(&id);
        }
        _ => {}
    }
    let status = match update["status"].as_str()? {
        "in_progress" => CompactionStatus::InProgress,
        "completed" => CompactionStatus::Completed,
        "failed" => CompactionStatus::Failed,
        "cancelled" => CompactionStatus::Cancelled,
        other => CompactionStatus::Other(other.to_string()),
    };
    Some(Event::Compaction(Compaction {
        summary: summaries.get(&id).filter(|s| !s.is_empty()).cloned(),
        error: update["error"].as_str().map(String::from),
        id,
        status,
    }))
}

/// `session/update` → événement, ou rien pour ce qui ne nous intéresse pas.
fn translate(update: &Value, seen: &mut Seen) -> Option<Event> {
    let text = || update["content"]["text"].as_str().map(String::from);
    let tools = &mut seen.tools;
    match update["sessionUpdate"].as_str()? {
        "usage_update" => Some(Event::Usage(Usage {
            used: update["used"].as_u64()?,
            size: update["size"].as_u64()?,
        })),
        "compaction_update" => compaction(update, &mut seen.summaries),
        "compaction_summary_chunk" => {
            let id = update["compactionId"].as_str()?;
            let text = text()?;
            seen.summaries
                .entry(id.to_string())
                .or_default()
                .push_str(&text);
            None
        }
        "agent_message_chunk" => text().map(Event::Text),
        "agent_thought_chunk" => text().map(Event::Thought),
        "tool_call" | "tool_call_update" => {
            let id = update["toolCallId"].as_str()?.to_string();
            let entry = tools.entry(id.clone()).or_insert_with(|| Tool {
                title: "Outil".into(),
                status: ToolStatus::Pending,
                category: None,
                detail: None,
                command: None,
                files: Vec::new(),
            });
            if let Some(title) = update["title"].as_str() {
                entry.title = title.to_string();
            }
            if let Some(status) = update["status"].as_str().and_then(tool_status) {
                entry.status = status;
            }
            if let Some(category) = update["kind"].as_str() {
                entry.category = Some(category.to_string());
            }
            if let Some(command) = raw_command(&update["rawInput"]) {
                entry.command = Some(command);
            }
            if let Some(detail) = tool_detail(&update["content"]) {
                entry.detail = Some(detail);
            }
            for path in cited(update) {
                if entry.files.len() < MAX_FILES && !entry.files.iter().any(|f| f == path) {
                    entry.files.push(path.to_string());
                }
            }
            Some(Event::Activity(Activity::Tool {
                id,
                title: entry.title.clone(),
                status: entry.status,
                category: entry.category.clone(),
                detail: entry.detail.clone(),
                at: 0,
                files: entry.files.clone(),
            }))
        }
        "plan" => Some(Event::Activity(Activity::plan(
            update["entries"]
                .as_array()?
                .iter()
                .map(|e| PlanEntry {
                    content: e["content"].as_str().unwrap_or_default().to_string(),
                    status: match e["status"].as_str() {
                        Some("in_progress") => PlanStatus::InProgress,
                        Some("completed") => PlanStatus::Completed,
                        _ => PlanStatus::Pending,
                    },
                })
                .collect(),
        ))),
        _ => None,
    }
}

fn tool_status(s: &str) -> Option<ToolStatus> {
    Some(match s {
        "pending" => ToolStatus::Pending,
        "in_progress" => ToolStatus::InProgress,
        "completed" => ToolStatus::Completed,
        "failed" => ToolStatus::Failed,
        _ => return None,
    })
}

/// La commande dans les arguments d'un outil : un texte, ou la liste de ses
/// mots.
fn raw_command(input: &Value) -> Option<String> {
    let command = input.get("command").or_else(|| input.get("cmd"))?;
    match command {
        Value::String(line) => Some(line.clone()),
        Value::Array(words) => {
            let words: Vec<&str> = words.iter().filter_map(Value::as_str).collect();
            (!words.is_empty()).then(|| words.join(" "))
        }
        _ => None,
    }
}

/// La commande d'une demande d'autorisation : celle de ses arguments, sinon
/// celle qu'annonçait l'outil, sinon le titre d'un outil qui en lance.
fn asked_command(call: &Value, known: Option<&Tool>) -> Option<String> {
    let kind = call["kind"]
        .as_str()
        .or_else(|| known?.category.as_deref())
        .unwrap_or("execute");
    raw_command(&call["rawInput"])
        .or_else(|| known?.command.clone())
        .or_else(|| {
            let title = call["title"].as_str().or(known.map(|t| t.title.as_str()));
            title.filter(|_| kind == "execute").map(String::from)
        })
}

/// Transmet une demande d'autorisation à l'événement du tour, puis répond au
/// harness quand l'humain a choisi (ou que le tour est annulé).
async fn request_permission(shared: &Arc<Shared>, id: Value, params: &Value, seen: &Seen) {
    let options: Vec<PermissionOption> = params["options"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|o| {
            Some(PermissionOption {
                option_id: o["optionId"].as_str()?.to_string(),
                name: o["name"].as_str().unwrap_or_default().to_string(),
                kind: serde_json::from_value::<PermissionKind>(o["kind"].clone()).ok()?,
            })
        })
        .collect();
    let call = &params["toolCall"];
    let known = call["toolCallId"].as_str().and_then(|t| seen.tools.get(t));
    let command = asked_command(call, known);
    let category = call["kind"]
        .as_str()
        .map(String::from)
        .or_else(|| known?.category.clone());
    let detail = tool_detail(&call["content"])
        .or_else(|| known?.detail.clone())
        .or_else(|| call["rawInput"]["plan"].as_str().map(String::from));
    let title = call["title"]
        .as_str()
        .or(known.map(|t| t.title.as_str()))
        .unwrap_or(tr!("Autorisation demandée"))
        .to_string();
    let tool = call["name"]
        .as_str()
        .or_else(|| call["_meta"]["claudeCode"]["toolName"].as_str())
        .map(String::from);
    let (reply, answer) = oneshot::channel();
    let mut cancelled = shared.cancel.subscribe();
    let has_sink = shared.sink.lock().unwrap().is_some();
    if has_sink {
        send(
            shared,
            Event::Permission(PermissionRequest {
                title,
                tool,
                command,
                category,
                detail,
                options,
                reply,
            }),
        );
    }
    let shared = Arc::clone(shared);
    tokio::spawn(async move {
        let choice = if has_sink {
            tokio::select! {
                answer = answer => answer.ok().flatten(),
                _ = cancelled.changed() => None,
            }
        } else {
            None
        };
        let outcome = match choice {
            Some(option_id) => json!({ "outcome": "selected", "optionId": option_id }),
            None => json!({ "outcome": "cancelled" }),
        };
        let _ = write_line(
            &shared,
            &json!({ "jsonrpc": "2.0", "id": id, "result": { "outcome": outcome } }),
        )
        .await;
    });
}
