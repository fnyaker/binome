//! Client ACP minimal : poignée de main `initialize`.
//!
//! ACP (Agent Client Protocol) est du JSON-RPC 2.0, un message par ligne, sur
//! l'entrée et la sortie standard de l'agent. Ce module lance l'agent, envoie
//! `initialize` et lit sa réponse : nom, version, capacités et méthodes
//! d'authentification. Les sessions (`session/new`, `session/prompt`)
//! arrivent au jalon M1.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use binome_langue::{tr, trn};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

/// Version du protocole ACP parlée par Binome.
pub const PROTOCOL_VERSION: u64 = 1;

#[derive(Debug, Clone, Serialize)]
pub struct AcpCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// Variables d'environnement ajoutées au lancement.
    pub env: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Handshake {
    pub protocol_version: u64,
    pub agent_name: Option<String>,
    pub agent_version: Option<String>,
    /// Méthodes de connexion proposées par l'agent (vide : déjà connecté
    /// ou aucune authentification requise).
    pub auth_methods: Vec<String>,
    pub capabilities: Value,
    /// Options de session à choix : modèle (`model`), effort (`thought_level`)…
    pub options: Vec<ConfigOption>,
    /// La session d'essai dit-elle qu'un compte est connecté ? `None` : elle
    /// a échoué pour autre chose, ou n'a pas répondu.
    pub connected: Option<bool>,
}

impl Handshake {
    /// L'agent accepte-t-il des images dans un prompt ?
    pub fn accepts_images(&self) -> bool {
        self.capabilities["promptCapabilities"]["image"] == true
    }
}

/// Une option de session ACP à choix unique.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConfigOption {
    pub id: String,
    pub name: String,
    pub category: Option<String>,
    pub current_value: String,
    pub values: Vec<Choice>,
}

impl ConfigOption {
    pub(crate) fn propose(&self, value: &str) -> bool {
        self.values.iter().any(|v| v.value == value)
    }

    /// Cette option met-elle l'agent en mode plan ? Codex sépare ce mode de
    /// celui des autorisations.
    pub(crate) fn planifie(&self) -> bool {
        matches!(
            self.category.as_deref(),
            Some("mode" | "collaboration_mode")
        ) && self.propose(PLAN)
    }
}

/// L'id que l'on donne aux modes d'un harness d'avant les options de session.
pub(crate) const MODE: &str = "mode";
/// La valeur du mode plan, la même chez Claude Code, Codex, opencode et Qwen.
pub(crate) const PLAN: &str = "plan";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Choice {
    pub value: String,
    pub name: String,
}

#[derive(Debug, thiserror::Error)]
pub enum AcpError {
    Spawn(std::io::Error),
    Timeout(u64),
    Exited(String),
    Rejected(String),
    Io(#[from] std::io::Error),
}

/// Ce que répond `session/new` (erreur -32000) tant qu'aucun compte n'est
/// connecté.
const SANS_COMPTE: &str = "Authentication required";

impl std::fmt::Display for AcpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let dit = match self {
            AcpError::Spawn(e) => tr!("impossible de lancer l'agent : {e}"),
            AcpError::Timeout(n) => trn!(
                *n,
                "l'agent n'a pas répondu dans les {n} secondes",
                "l'agent n'a pas répondu dans les {n} secondes"
            ),
            AcpError::Exited(detail) => tr!("l'agent s'est arrêté sans répondre{detail}"),
            AcpError::Rejected(e) => tr!("l'agent a refusé : {e}"),
            AcpError::Io(e) => tr!("entrée/sortie : {e}"),
        };
        f.write_str(&dit)
    }
}

/// Lance l'agent, fait la poignée de main et l'arrête.
pub async fn handshake(
    cmd: &AcpCommand,
    cwd: &Path,
    timeout: Duration,
) -> Result<Handshake, AcpError> {
    let mut command = Command::new(&cmd.program);
    command
        .args(&cmd.args)
        .envs(cmd.env.iter().cloned())
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = crate::detect::spawn(&mut command)
        .await
        .map_err(AcpError::Spawn)?;

    let mut stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let stderr = child.stderr.take().expect("stderr");

    let request = json!({
        "jsonrpc": "2.0",
        "id": 0,
        "method": "initialize",
        "params": {
            "protocolVersion": PROTOCOL_VERSION,
            "clientCapabilities": {
                "fs": { "readTextFile": false, "writeTextFile": false },
                "terminal": false
            },
            "clientInfo": { "name": "binome", "title": "Binome", "version": env!("CARGO_PKG_VERSION") }
        }
    });
    // Un agent qui s'arrête aussitôt ferme son entrée : l'erreur d'écriture
    // n'apprend rien, la lecture ci-dessous dira pourquoi il s'est arrêté.
    let _ = stdin.write_all(format!("{request}\n").as_bytes()).await;
    let _ = stdin.flush().await;

    // On garde les dernières lignes d'erreur pour expliquer un échec.
    let stderr_tail = tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        let mut tail = Vec::new();
        while let Ok(Some(l)) = lines.next_line().await {
            if tail.len() == 5 {
                tail.remove(0);
            }
            tail.push(l);
        }
        tail.join(" / ")
    });

    let started = tokio::time::Instant::now();
    let mut lines = BufReader::new(stdout).lines();
    let first = match tokio::time::timeout(timeout, response(&mut lines, 0)).await {
        Err(_) => Err(AcpError::Timeout(timeout.as_secs())),
        Ok(Err(e)) => Err(AcpError::Io(e)),
        Ok(Ok(Some(Err(message)))) => Err(AcpError::Rejected(message)),
        Ok(Ok(Some(Ok(result)))) => {
            parse(&result).ok_or_else(|| AcpError::Rejected(tr!("réponse illisible").into()))
        }
        Ok(Ok(None)) => {
            let _ = child.kill().await;
            let tail = stderr_tail.await.unwrap_or_default();
            return Err(AcpError::Exited(if tail.is_empty() {
                String::new()
            } else {
                format!(" ({tail})")
            }));
        }
    };
    let mut handshake = match first {
        Ok(h) => h,
        Err(e) => {
            let _ = child.kill().await;
            stderr_tail.abort();
            return Err(e);
        }
    };

    // Une session d'essai, pour connaître les modèles et niveaux d'effort
    // proposés. Un échec ici n'empêche pas l'agent d'être prêt.
    let session = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "session/new",
        "params": { "cwd": cwd, "mcpServers": [] }
    });
    let _ = stdin.write_all(format!("{session}\n").as_bytes()).await;
    let _ = stdin.flush().await;
    let left = timeout.saturating_sub(started.elapsed());
    match tokio::time::timeout(left, response(&mut lines, 1)).await {
        Ok(Ok(Some(Ok(result)))) => {
            handshake.options = parse_options(&result);
            handshake.connected = Some(true);
        }
        Ok(Ok(Some(Err(refus)))) if refus.contains(SANS_COMPTE) => {
            handshake.connected = Some(false);
        }
        _ => {}
    }
    let _ = child.kill().await;
    stderr_tail.abort();
    Ok(handshake)
}

/// Lit les lignes jusqu'à la réponse à la requête `id`. `None` : l'agent a
/// fermé sa sortie ; `Some(Err)` : il a répondu par une erreur.
async fn response<R: tokio::io::AsyncBufRead + Unpin>(
    lines: &mut tokio::io::Lines<R>,
    id: u64,
) -> std::io::Result<Option<Result<Value, String>>> {
    while let Some(line) = lines.next_line().await? {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if msg.get("id") != Some(&json!(id)) || msg.get("method").is_some() {
            continue; // notification ou requête de l'agent : sans objet ici
        }
        if let Some(err) = msg.get("error") {
            let text = err["message"].as_str().unwrap_or("erreur inconnue");
            return Ok(Some(Err(text.to_string())));
        }
        return Ok(Some(Ok(msg["result"].clone())));
    }
    Ok(None)
}

/// Options de session à choix (modèle, effort…), groupes aplatis.
pub(crate) fn parse_options(result: &Value) -> Vec<ConfigOption> {
    if let Some(list) = result["configOptions"].as_array() {
        return list
            .iter()
            .filter(|o| o["type"] == "select")
            .filter_map(|o| {
                Some(ConfigOption {
                    id: o["id"].as_str()?.to_string(),
                    name: o["name"].as_str().unwrap_or_default().to_string(),
                    category: o["category"].as_str().map(String::from),
                    current_value: o["currentValue"].as_str().unwrap_or_default().to_string(),
                    values: choices(&o["options"]),
                })
            })
            .collect();
    }
    // Ancienne forme : `models` et `modes` (avant les options de session).
    let ancienne = |id: &str, name: &str, liste: &Value, actuel: &Value, cle: &str| {
        let values = liste.as_array()?.iter().filter_map(|m| {
            let value = m[cle].as_str()?.to_string();
            let name = m["name"].as_str().unwrap_or(&value).to_string();
            Some(Choice { value, name })
        });
        Some(ConfigOption {
            id: id.into(),
            name: name.into(),
            category: Some(id.into()),
            current_value: actuel.as_str().unwrap_or_default().to_string(),
            values: values.collect(),
        })
    };
    let (models, modes) = (&result["models"], &result["modes"]);
    [
        ancienne(
            "model",
            tr!("Modèle"),
            &models["availableModels"],
            &models["currentModelId"],
            "modelId",
        ),
        ancienne(
            MODE,
            "Mode",
            &modes["availableModes"],
            &modes["currentModeId"],
            "id",
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn choices(options: &Value) -> Vec<Choice> {
    let mut out = Vec::new();
    for o in options.as_array().into_iter().flatten() {
        if let Some(group) = o.get("options") {
            out.extend(choices(group));
        } else if let Some(value) = o["value"].as_str() {
            out.push(Choice {
                value: value.to_string(),
                name: o["name"].as_str().unwrap_or(value).to_string(),
            });
        }
    }
    out
}

fn parse(result: &Value) -> Option<Handshake> {
    let info = result.get("agentInfo");
    Some(Handshake {
        protocol_version: result.get("protocolVersion")?.as_u64()?,
        agent_name: info
            .and_then(|i| i.get("title").or_else(|| i.get("name")))
            .and_then(Value::as_str)
            .map(String::from),
        agent_version: info.and_then(|i| i["version"].as_str()).map(String::from),
        auth_methods: result["authMethods"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|m| m["name"].as_str().or_else(|| m["id"].as_str()))
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default(),
        capabilities: result
            .get("agentCapabilities")
            .cloned()
            .unwrap_or(Value::Null),
        options: Vec::new(),
        connected: None,
    })
}

#[cfg(all(test, unix))]
pub(crate) mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Un faux agent ACP en shell : lit une requête et renvoie une réponse.
    pub fn fake_agent(dir: &Path, name: &str, response: &str) -> PathBuf {
        fake_agent_with_session(
            dir,
            name,
            response,
            r#"{"jsonrpc":"2.0","id":1,"result":{"sessionId":"s1"}}"#,
        )
    }

    /// Faux agent qui répond aussi à `session/new` avec `session`.
    pub fn fake_agent_with_session(
        dir: &Path,
        name: &str,
        response: &str,
        session: &str,
    ) -> PathBuf {
        let path = dir.join(name);
        let script = format!(
            "#!/bin/sh\nread line\necho '{{\"jsonrpc\":\"2.0\",\"method\":\"bruit\"}}'\necho 'pas du json'\necho '{response}'\nread line\necho '{session}'\nsleep 30\n"
        );
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn an_option_only_proposes_its_values() {
        let modes = json!({ "configOptions": [{
            "id": "mode", "type": "select", "currentValue": "libre",
            "options": [{ "value": "libre", "name": "Libre" }]
        }] });
        let options = parse_options(&modes);
        assert!(options[0].propose("libre"));
        assert!(!options[0].propose("plan"));
    }

    #[test]
    fn only_a_mode_that_proposes_a_plan_plans() {
        let planifie = |category: &str, value: &str| {
            parse_options(&json!({ "configOptions": [{
                "id": "x", "type": "select", "category": category, "currentValue": "",
                "options": [{ "value": value, "name": "" }]
            }] }))[0]
                .planifie()
        };
        assert!(planifie("mode", "plan"));
        assert!(planifie("collaboration_mode", "plan"));
        assert!(!planifie("mode", "libre"));
        assert!(!planifie("model", "plan"));
    }

    #[tokio::test]
    async fn handshake_reads_agent_info() {
        let dir = tempfile::tempdir().unwrap();
        let exe = fake_agent(
            dir.path(),
            "agent",
            r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1,"agentInfo":{"name":"fake","title":"Faux agent","version":"0.9"},"authMethods":[{"id":"login","name":"Connexion"}],"agentCapabilities":{"loadSession":true}}}"#,
        );
        let cmd = AcpCommand {
            program: exe,
            args: vec![],
            env: vec![],
        };
        let h = handshake(&cmd, dir.path(), Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(h.protocol_version, 1);
        assert_eq!(h.agent_name.as_deref(), Some("Faux agent"));
        assert_eq!(h.agent_version.as_deref(), Some("0.9"));
        assert_eq!(h.auth_methods, ["Connexion"]);
        assert_eq!(h.capabilities["loadSession"], true);
    }

    #[test]
    fn a_handshake_says_whether_images_are_accepted() {
        let lu = |capacites: Value| {
            parse(&json!({ "protocolVersion": 1, "agentCapabilities": capacites }))
                .unwrap()
                .accepts_images()
        };
        assert!(lu(json!({ "promptCapabilities": { "image": true } })));
        assert!(!lu(json!({ "promptCapabilities": { "image": false } })));
        assert!(!lu(json!({ "promptCapabilities": {} })));
        assert!(!lu(Value::Null));
    }

    #[tokio::test]
    async fn handshake_passes_the_environment() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("agent");
        std::fs::write(
            &exe,
            "#!/bin/sh\nread line\necho \"{\\\"jsonrpc\\\":\\\"2.0\\\",\\\"id\\\":0,\\\"result\\\":{\\\"protocolVersion\\\":1,\\\"agentInfo\\\":{\\\"name\\\":\\\"$BINOME_TEST_VAR\\\"}}}\"\nread line\necho '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"sessionId\":\"s1\"}}'\nsleep 30\n",
        )
        .unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cmd = AcpCommand {
            program: exe,
            args: vec![],
            env: vec![("BINOME_TEST_VAR".into(), "valeur-transmise".into())],
        };
        let h = handshake(&cmd, dir.path(), Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(h.agent_name.as_deref(), Some("valeur-transmise"));
    }

    #[tokio::test]
    async fn handshake_reports_errors() {
        let dir = tempfile::tempdir().unwrap();
        let refused = fake_agent(
            dir.path(),
            "refuse",
            r#"{"jsonrpc":"2.0","id":0,"error":{"code":-32600,"message":"version non prise en charge"}}"#,
        );
        let cmd = AcpCommand {
            program: refused,
            args: vec![],
            env: vec![],
        };
        let err = handshake(&cmd, dir.path(), Duration::from_secs(5))
            .await
            .unwrap_err();
        assert!(matches!(err, AcpError::Rejected(m) if m.contains("version")));

        let silent = dir.path().join("muet");
        std::fs::write(&silent, "#!/bin/sh\necho 'boom' >&2\nexit 3\n").unwrap();
        std::fs::set_permissions(&silent, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cmd = AcpCommand {
            program: silent,
            args: vec![],
            env: vec![],
        };
        let err = handshake(&cmd, dir.path(), Duration::from_secs(5))
            .await
            .unwrap_err();
        assert!(
            matches!(err, AcpError::Exited(ref m) if m.contains("boom")),
            "{err}"
        );

        let missing = AcpCommand {
            program: dir.path().join("absent"),
            args: vec![],
            env: vec![],
        };
        assert!(matches!(
            handshake(&missing, dir.path(), Duration::from_secs(5)).await,
            Err(AcpError::Spawn(_))
        ));
    }

    #[tokio::test]
    async fn handshake_times_out() {
        let dir = tempfile::tempdir().unwrap();
        let slow = dir.path().join("lent");
        std::fs::write(&slow, "#!/bin/sh\nsleep 30\n").unwrap();
        std::fs::set_permissions(&slow, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cmd = AcpCommand {
            program: slow,
            args: vec![],
            env: vec![],
        };
        let err = handshake(&cmd, dir.path(), Duration::from_millis(300))
            .await
            .unwrap_err();
        assert!(matches!(err, AcpError::Timeout(_)), "{err:?}");
    }

    #[tokio::test]
    async fn handshake_ignores_requests_and_other_responses() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bavard");
        let script = concat!(
            "#!/bin/sh\nread line\n",
            "echo '{\"jsonrpc\":\"2.0\",\"id\":0,\"method\":\"session/request_permission\",\"params\":{}}'\n",
            "echo '{\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"protocolVersion\":9}}'\n",
            "echo '{\"jsonrpc\":\"2.0\",\"id\":0,\"result\":{\"protocolVersion\":1,\"agentInfo\":{\"name\":\"bon\"}}}'\n",
            "read line\necho '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"sessionId\":\"s\"}}'\n",
            "sleep 30\n"
        );
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cmd = AcpCommand {
            program: path,
            args: vec![],
            env: vec![],
        };
        let h = handshake(&cmd, dir.path(), Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(h.protocol_version, 1);
        assert_eq!(h.agent_name.as_deref(), Some("bon"));
    }

    #[tokio::test]
    async fn a_trial_session_tells_whether_an_account_is_connected() {
        for (session, attendu) in [
            (
                r#"{"jsonrpc":"2.0","id":1,"result":{"sessionId":"s"}}"#,
                Some(true),
            ),
            (
                r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"Authentication required: x"}}"#,
                Some(false),
            ),
            (
                r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32603,"message":"autre panne"}}"#,
                None,
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let cmd = AcpCommand {
                program: fake_agent_with_session(dir.path(), "agent", INIT, session),
                args: vec![],
                env: vec![],
            };
            let h = handshake(&cmd, dir.path(), Duration::from_secs(5)).await;
            assert_eq!(h.unwrap().connected, attendu, "{session}");
        }
    }

    const INIT: &str = r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}"#;

    async fn options_of(session: &str) -> Vec<ConfigOption> {
        let dir = tempfile::tempdir().unwrap();
        let exe = fake_agent_with_session(dir.path(), "agent", INIT, session);
        let cmd = AcpCommand {
            program: exe,
            args: vec![],
            env: vec![],
        };
        handshake(&cmd, dir.path(), Duration::from_secs(5))
            .await
            .unwrap()
            .options
    }

    #[tokio::test]
    async fn handshake_reads_session_config_options() {
        let options = options_of(
            r#"{"jsonrpc":"2.0","id":1,"result":{"sessionId":"s","configOptions":[{"id":"model","name":"Modèle","category":"model","type":"select","currentValue":"sonnet","options":[{"group":"Anthropic","name":"Anthropic","options":[{"value":"sonnet","name":"Sonnet"},{"value":"opus","name":"Opus","description":"Plus capable"}]},{"group":"Local","name":"Local","options":[{"value":"qwen","name":"Qwen local"}]}]},{"id":"effort","name":"Effort","category":"thought_level","type":"select","currentValue":"medium","options":[{"value":"low","name":"Bas"},{"value":"medium","name":"Moyen"},{"value":"high","name":"Élevé"}]},{"id":"fast","name":"Rapide","type":"boolean","currentValue":false}]}}"#,
        )
        .await;
        assert_eq!(options.len(), 2, "les options non « select » sont ignorées");
        let model = &options[0];
        assert_eq!(model.id, "model");
        assert_eq!(model.category.as_deref(), Some("model"));
        assert_eq!(model.current_value, "sonnet");
        let values: Vec<_> = model
            .values
            .iter()
            .map(|v| (v.value.as_str(), v.name.as_str()))
            .collect();
        assert_eq!(
            values,
            [
                ("sonnet", "Sonnet"),
                ("opus", "Opus"),
                ("qwen", "Qwen local")
            ]
        );
        assert_eq!(options[1].category.as_deref(), Some("thought_level"));
        assert_eq!(options[1].values.len(), 3);
    }

    #[tokio::test]
    async fn handshake_reads_legacy_models() {
        let options = options_of(
            r#"{"jsonrpc":"2.0","id":1,"result":{"sessionId":"s","models":{"currentModelId":"b","availableModels":[{"modelId":"a","name":"A"},{"modelId":"b","name":"B"}]}}}"#,
        )
        .await;
        assert_eq!(options.len(), 1);
        assert_eq!(options[0].id, "model");
        assert_eq!(options[0].category.as_deref(), Some("model"));
        assert_eq!(options[0].current_value, "b");
        assert_eq!(options[0].values.len(), 2);
    }

    #[tokio::test]
    async fn session_errors_leave_no_options() {
        let options = options_of(
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"connexion requise"}}"#,
        )
        .await;
        assert!(options.is_empty());
    }

    #[tokio::test]
    async fn silent_session_leaves_no_options_within_the_timeout() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("muet");
        std::fs::write(
            &path,
            format!("#!/bin/sh\nread line\necho '{INIT}'\nsleep 30\n"),
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cmd = AcpCommand {
            program: path,
            args: vec![],
            env: vec![],
        };
        let start = std::time::Instant::now();
        let h = handshake(&cmd, dir.path(), Duration::from_millis(600))
            .await
            .unwrap();
        assert!(h.options.is_empty());
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn une_erreur_se_lit() {
        let absent = || std::io::Error::other("absent");
        for (erreur, dit) in [
            (
                AcpError::Spawn(absent()),
                "impossible de lancer l'agent : absent",
            ),
            (
                AcpError::Timeout(1),
                "l'agent n'a pas répondu dans les 1 secondes",
            ),
            (AcpError::Rejected("non".into()), "l'agent a refusé : non"),
            (AcpError::from(absent()), "entrée/sortie : absent"),
        ] {
            assert_eq!(erreur.to_string(), dit);
        }
    }
}
