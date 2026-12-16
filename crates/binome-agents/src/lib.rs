//! Découverte et connexion des agents présents sur le PC.
//!
//! Au lancement, Binome :
//! 1. cherche les agents connus (Claude Code, Codex, opencode, Qwen Code…)
//!    dans le `PATH` et les dossiers d'installation usuels ;
//! 2. sonde les serveurs de modèles locaux compatibles OpenAI (IA locale
//!    d'Omarchy, Ollama, LM Studio, llama.cpp) ;
//! 3. se connecte à chaque agent trouvé par une poignée de main ACP, pour
//!    vérifier qu'il répond et connaître ses capacités.

pub mod acp;
pub mod catalog;
pub mod detect;
pub mod local;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tokio::sync::RwLock;

pub use acp::{AcpCommand, Handshake};
pub use catalog::{AgentSpec, CATALOG, LOCAL_SERVERS, Launch};
pub use local::LocalServer;

/// Délai d'une poignée de main ACP. Large, car un adaptateur `npx` peut
/// devoir être téléchargé au premier lancement.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedAgent {
    pub id: &'static str,
    pub name: &'static str,
    pub vendor: &'static str,
    /// Chemin de la commande trouvée.
    pub path: PathBuf,
    pub version: Option<String>,
    /// Commande de lancement en mode ACP, si elle est possible.
    pub acp: Option<AcpCommand>,
    pub status: AgentStatus,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum AgentStatus {
    /// Trouvé sur le PC, pas encore contacté.
    Detected,
    Connecting,
    /// L'agent a répondu à la poignée de main ACP.
    Ready {
        handshake: Handshake,
    },
    /// Trouvé mais injoignable (adaptateur manquant, erreur, délai…).
    Failed {
        message: String,
    },
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Discovery {
    pub agents: Vec<DetectedAgent>,
    pub local_servers: Vec<LocalServer>,
    pub scanning: bool,
}

/// Construit la commande ACP d'un agent trouvé en `path`.
pub fn acp_command(spec: &AgentSpec, path: &Path, dirs: &[PathBuf]) -> Result<AcpCommand, String> {
    match spec.launch {
        Launch::Native { args } => Ok(AcpCommand {
            program: path.to_path_buf(),
            args: args.iter().map(|a| a.to_string()).collect(),
        }),
        Launch::Npx { package } => match detect::find_command("npx", dirs) {
            Some(npx) => Ok(AcpCommand {
                program: npx,
                args: vec!["-y".into(), package.into()],
            }),
            None => Err(format!(
                "{} passe par l'adaptateur ACP {package}, qui demande Node.js (npx introuvable)",
                spec.name
            )),
        },
    }
}

/// Cherche les agents du catalogue dans `dirs`.
pub async fn find_agents(dirs: &[PathBuf]) -> Vec<DetectedAgent> {
    let mut out = Vec::new();
    for spec in CATALOG {
        let Some(path) = spec
            .commands
            .iter()
            .find_map(|c| detect::find_command(c, dirs))
        else {
            continue;
        };
        let version = detect::version_of(&path).await;
        let (acp, status) = match acp_command(spec, &path, dirs) {
            Ok(cmd) => (Some(cmd), AgentStatus::Detected),
            Err(message) => (None, AgentStatus::Failed { message }),
        };
        out.push(DetectedAgent {
            id: spec.id,
            name: spec.name,
            vendor: spec.vendor,
            path,
            version,
            acp,
            status,
        });
    }
    out
}

/// État partagé de la découverte, consulté par l'API du serveur.
#[derive(Clone, Default)]
pub struct Agents {
    inner: Arc<RwLock<Discovery>>,
    workdir: Arc<PathBuf>,
}

impl Agents {
    /// `workdir` : dossier de travail donné aux agents lancés pour la
    /// poignée de main (le dossier des projets).
    pub fn new(workdir: impl Into<PathBuf>) -> Self {
        Self {
            inner: Arc::default(),
            workdir: Arc::new(workdir.into()),
        }
    }

    pub async fn snapshot(&self) -> Discovery {
        self.inner.read().await.clone()
    }

    /// Relance la détection puis se connecte à chaque agent trouvé.
    pub async fn scan_and_connect(&self) {
        {
            let mut d = self.inner.write().await;
            if d.scanning {
                return;
            }
            d.scanning = true;
        }
        let dirs = detect::search_dirs();
        let (agents, local_servers) =
            tokio::join!(find_agents(&dirs), local::probe_all(LOCAL_SERVERS));
        tracing::info!(
            agents = %agents.iter().map(|a| a.name).collect::<Vec<_>>().join(", "),
            modeles_locaux = local_servers.len(),
            "agents détectés"
        );
        {
            let mut d = self.inner.write().await;
            d.agents = agents;
            d.local_servers = local_servers;
        }
        self.connect_all().await;
        self.inner.write().await.scanning = false;
    }

    /// Poignée de main ACP avec tous les agents détectés, en parallèle.
    pub async fn connect_all(&self) {
        let ids: Vec<_> = self
            .inner
            .read()
            .await
            .agents
            .iter()
            .filter(|a| a.acp.is_some())
            .map(|a| a.id)
            .collect();
        futures_util::future::join_all(ids.into_iter().map(|id| self.connect(id))).await;
    }

    /// Poignée de main ACP avec un agent. Renvoie son nouvel état.
    pub async fn connect(&self, id: &str) -> Option<AgentStatus> {
        let cmd = {
            let mut d = self.inner.write().await;
            let agent = d.agents.iter_mut().find(|a| a.id == id)?;
            let cmd = agent.acp.clone()?;
            agent.status = AgentStatus::Connecting;
            cmd
        };
        let status = match acp::handshake(&cmd, &self.workdir, HANDSHAKE_TIMEOUT).await {
            Ok(handshake) => AgentStatus::Ready { handshake },
            Err(e) => AgentStatus::Failed {
                message: e.to_string(),
            },
        };
        match &status {
            AgentStatus::Ready { .. } => tracing::info!(agent = id, "agent connecté (ACP)"),
            AgentStatus::Failed { message } => {
                tracing::warn!(agent = id, "agent injoignable : {message}")
            }
            _ => {}
        }
        let mut d = self.inner.write().await;
        let agent = d.agents.iter_mut().find(|a| a.id == id)?;
        agent.status = status.clone();
        Some(status)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[tokio::test]
    async fn detects_and_connects_native_agents() {
        let dir = tempfile::tempdir().unwrap();
        // Un faux opencode qui répond à `--version` et à la poignée de main.
        let opencode = dir.path().join("opencode");
        std::fs::write(
            &opencode,
            r#"#!/bin/sh
if [ "$1" = "--version" ]; then echo "opencode 1.4.2"; exit 0; fi
if [ "$1" != "acp" ]; then exit 2; fi
read line
echo '{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1,"agentInfo":{"name":"opencode","version":"1.4.2"}}}'
sleep 30
"#,
        )
        .unwrap();
        std::fs::set_permissions(&opencode, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Un faux claude, sans npx à côté : l'adaptateur est impossible.
        let claude = dir.path().join("claude");
        std::fs::write(&claude, "#!/bin/sh\necho '2.1.0 (Claude Code)'\n").unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();

        let dirs = vec![dir.path().to_path_buf()];
        let found = find_agents(&dirs).await;
        let ids: Vec<_> = found.iter().map(|a| a.id).collect();
        assert_eq!(ids, ["claude-code", "opencode"]);
        assert_eq!(found[0].version.as_deref(), Some("2.1.0 (Claude Code)"));
        assert!(
            matches!(&found[0].status, AgentStatus::Failed { message } if message.contains("npx"))
        );
        assert_eq!(found[1].acp.as_ref().unwrap().args, ["acp"]);

        let agents = Agents::new(dir.path());
        agents.inner.write().await.agents = found;
        agents.connect_all().await;
        let snap = agents.snapshot().await;
        let AgentStatus::Ready { handshake } = &snap.agents[1].status else {
            panic!("opencode devrait être prêt : {:?}", snap.agents[1].status)
        };
        assert_eq!(handshake.agent_version.as_deref(), Some("1.4.2"));
        assert!(matches!(snap.agents[0].status, AgentStatus::Failed { .. }));
    }

    #[test]
    fn npx_adapter_command() {
        let dir = tempfile::tempdir().unwrap();
        let npx = dir.path().join("npx");
        std::fs::write(&npx, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&npx, std::fs::Permissions::from_mode(0o755)).unwrap();
        let spec = catalog::agent("codex").unwrap();
        let cmd = acp_command(
            spec,
            Path::new("/usr/bin/codex"),
            &[dir.path().to_path_buf()],
        )
        .unwrap();
        assert_eq!(cmd.program, npx);
        assert_eq!(cmd.args, ["-y", "@agentclientprotocol/codex-acp"]);
    }
}
