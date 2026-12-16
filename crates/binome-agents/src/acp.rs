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
}

#[derive(Debug, thiserror::Error)]
pub enum AcpError {
    #[error("impossible de lancer l'agent : {0}")]
    Spawn(std::io::Error),
    #[error("l'agent n'a pas répondu dans les {0} secondes")]
    Timeout(u64),
    #[error("l'agent s'est arrêté sans répondre{0}")]
    Exited(String),
    #[error("l'agent a refusé : {0}")]
    Rejected(String),
    #[error("entrée/sortie : {0}")]
    Io(#[from] std::io::Error),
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

    let read = async {
        let mut lines = BufReader::new(stdout).lines();
        while let Some(line) = lines.next_line().await? {
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if msg.get("id") != Some(&json!(0)) || msg.get("method").is_some() {
                continue; // notification ou requête de l'agent : sans objet ici
            }
            if let Some(err) = msg.get("error") {
                let text = err["message"]
                    .as_str()
                    .unwrap_or("erreur inconnue")
                    .to_string();
                return Err(AcpError::Rejected(text));
            }
            return Ok(parse(&msg["result"]));
        }
        Ok::<_, AcpError>(None)
    };

    let result = match tokio::time::timeout(timeout, read).await {
        Err(_) => Err(AcpError::Timeout(timeout.as_secs())),
        Ok(Ok(Some(h))) => Ok(h),
        Ok(Ok(None)) => {
            let _ = child.kill().await;
            let tail = stderr_tail.await.unwrap_or_default();
            return Err(AcpError::Exited(if tail.is_empty() {
                String::new()
            } else {
                format!(" ({tail})")
            }));
        }
        Ok(Err(e)) => Err(e),
    };
    let _ = child.kill().await;
    stderr_tail.abort();
    result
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
    })
}

#[cfg(all(test, unix))]
pub(crate) mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Un faux agent ACP en shell : lit une requête et renvoie une réponse.
    pub fn fake_agent(dir: &Path, name: &str, response: &str) -> PathBuf {
        let path = dir.join(name);
        let script = format!(
            "#!/bin/sh\nread line\necho '{{\"jsonrpc\":\"2.0\",\"method\":\"bruit\"}}'\necho 'pas du json'\necho '{response}'\nsleep 30\n"
        );
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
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
            "sleep 30\n"
        );
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cmd = AcpCommand {
            program: path,
            args: vec![],
        };
        let h = handshake(&cmd, dir.path(), Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(h.protocol_version, 1);
        assert_eq!(h.agent_name.as_deref(), Some("bon"));
    }
}
