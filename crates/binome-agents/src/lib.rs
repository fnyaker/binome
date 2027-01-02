//! Découverte et connexion des harness présents sur le PC.
//!
//! Vocabulaire : un *harness* est le programme (Claude Code, pi, Qwen Code,
//! Codex…) ; un *agent* est un participant IA d'un projet, fourni par un
//! harness. Dans ce crate, « agent » désigne encore le harness détecté
//! (`DetectedAgent`, `Agents`), comme dans le protocole ACP.
//!
//! Au lancement, Binome :
//! 1. cherche les agents connus (Claude Code, Codex, opencode, Qwen Code…)
//!    dans le `PATH` et les dossiers d'installation usuels ;
//! 2. sonde les serveurs de modèles locaux compatibles OpenAI (IA locale
//!    d'Omarchy, Ollama, LM Studio, llama.cpp) ;
//! 3. se connecte à chaque agent trouvé par une poignée de main ACP, pour
//!    vérifier qu'il répond et connaître ses capacités.

pub mod acp;
pub mod barriere;
pub mod catalog;
pub mod connexion;
pub mod container;
pub mod depense;
pub mod detect;
pub mod ecran;
pub mod hublot;
pub mod images;
pub mod installer;
pub mod local;
pub mod navigateur;
pub mod places;
pub mod session;
pub mod versions;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use binome_langue::tr;
use serde::Serialize;
use tokio::sync::RwLock;

use versions::{Choisies, exact};

pub use acp::{AcpCommand, Choice, ConfigOption, Handshake};
pub use catalog::{AgentSpec, CATALOG, ContainerRecipe, LOCAL_SERVERS, Launch, LocalServerSpec};
pub use depense::{Depense, Jetons, Limite};
pub use local::LocalServer;
pub use session::{
    Block, Compaction, CompactionStatus, Event, PermissionRequest, Session, SessionConfig,
    SessionError, StopReason, Usage,
};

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
    /// Coché dans les réglages : seul un agent actif est lancé.
    pub enabled: bool,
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
    /// Exposé en `harnesses` : ce sont les programmes qui font tourner les
    /// agents (participants IA) des projets.
    #[serde(rename = "harnesses")]
    pub agents: Vec<DetectedAgent>,
    pub local_servers: Vec<LocalServer>,
    /// Moteurs de conteneurs (Podman, Docker) trouvés dans les mêmes dossiers.
    pub container_runtimes: Vec<container::Runtime>,
    /// Les machines où un agent peut travailler (voir `docs/machines.md`).
    pub machines: Vec<places::EtatMachine>,
    pub scanning: bool,
}

/// Les variables d'un adaptateur lancé sur le PC : le chemin de la commande
/// du harness, et celles de sa recette de conteneur, pour qu'il se comporte
/// pareil aux deux endroits.
fn adapter_env(spec: &AgentSpec, path_env: Option<&str>, path: &Path) -> Vec<(String, String)> {
    let recipe = spec.container.map_or(&[][..], |c| c.env);
    path_env
        .map(|var| (var.to_string(), path.to_string_lossy().into_owned()))
        .into_iter()
        .chain(
            recipe
                .iter()
                .filter(|(name, _)| path_env != Some(*name))
                .map(|(name, value)| (name.to_string(), value.to_string())),
        )
        .collect()
}

/// Construit la commande ACP d'un agent trouvé en `path`.
pub fn acp_command(
    spec: &AgentSpec,
    path: &Path,
    dirs: &[PathBuf],
    versions: &Choisies,
) -> Result<AcpCommand, String> {
    match spec.launch {
        Launch::Native { args } => Ok(AcpCommand {
            program: path.to_path_buf(),
            args: args.iter().map(|a| a.to_string()).collect(),
            env: vec![],
        }),
        Launch::Npx { package, path_env } => match detect::find_command("npx", dirs) {
            Some(npx) => Ok(AcpCommand {
                program: npx,
                args: vec!["-y".into(), exact(package, versions)],
                env: adapter_env(spec, path_env, path),
            }),
            None => Err(tr!(
                "{} passe par l'adaptateur ACP {package}, qui demande Node.js (npx introuvable)",
                spec.name
            )),
        },
    }
}

/// Cherche les agents du catalogue dans `dirs`.
pub async fn find_agents(dirs: &[PathBuf], versions: &Choisies) -> Vec<DetectedAgent> {
    let mut out = Vec::new();
    for spec in CATALOG {
        out.extend(find_agent(spec, dirs, versions).await);
    }
    out
}

/// Cherche un agent du catalogue dans `dirs`.
async fn find_agent(
    spec: &AgentSpec,
    dirs: &[PathBuf],
    versions: &Choisies,
) -> Option<DetectedAgent> {
    let mut commands = spec.commands.iter();
    let path = commands.find_map(|c| detect::find_command(c, dirs))?;
    let version = detect::version_of(&path).await;
    let (acp, status) = match acp_command(spec, &path, dirs, versions) {
        Ok(cmd) => (Some(cmd), AgentStatus::Detected),
        Err(message) => (None, AgentStatus::Failed { message }),
    };
    Some(DetectedAgent {
        id: spec.id,
        name: spec.name,
        vendor: spec.vendor,
        path,
        version,
        acp,
        enabled: true,
        status,
    })
}

/// Où chercher les agents et les serveurs de modèles.
#[derive(Debug, Clone, Default)]
pub struct Search {
    pub dirs: Vec<PathBuf>,
    pub servers: Vec<LocalServerSpec>,
    /// Dossier personnel, pour lire les clés des serveurs locaux.
    pub home: Option<PathBuf>,
}

impl Search {
    /// La machine telle qu'elle est : `PATH`, dossiers usuels, serveurs connus.
    pub fn system() -> Self {
        Self {
            dirs: detect::search_dirs(),
            servers: LOCAL_SERVERS.to_vec(),
            home: dirs::home_dir(),
        }
    }
}

/// État partagé de la découverte, consulté par l'API du serveur.
#[derive(Clone)]
pub struct Agents {
    inner: Arc<RwLock<Discovery>>,
    workdir: Arc<PathBuf>,
    /// `None` : la machine, relue à chaque détection.
    search: Option<Arc<Search>>,
    /// Agents décochés dans les réglages.
    disabled: Arc<RwLock<std::collections::HashSet<String>>>,
    /// Les versions npm choisies par l'humain.
    versions: Arc<RwLock<Choisies>>,
    timeout: Duration,
    /// Les places des conteneurs, les mêmes pour tous les projets.
    places: Arc<places::Places>,
}

impl Default for Agents {
    fn default() -> Self {
        Self::new(".")
    }
}

impl Agents {
    /// `workdir` : dossier de travail donné aux agents lancés pour la
    /// poignée de main (le dossier des projets).
    pub fn new(workdir: impl Into<PathBuf>) -> Self {
        Self {
            inner: Arc::default(),
            workdir: Arc::new(workdir.into()),
            search: None,
            disabled: Arc::default(),
            versions: Arc::default(),
            timeout: HANDSHAKE_TIMEOUT,
            places: Arc::new(places::Places::avec_serveur(
                places::Offre::Auto,
                places::Offre::Auto,
            )),
        }
    }

    /// Où les conteneurs prennent leur place.
    pub fn places(&self) -> &Arc<places::Places> {
        &self.places
    }

    /// Délai de la poignée de main (par défaut [`HANDSHAKE_TIMEOUT`]).
    pub fn handshake_timeout(self, timeout: Duration) -> Self {
        Self { timeout, ..self }
    }

    /// Détection restreinte à `search` (tests, configuration).
    pub fn with_search(workdir: impl Into<PathBuf>, search: Search) -> Self {
        Self {
            search: Some(Arc::new(search)),
            ..Self::new(workdir)
        }
    }

    /// Remplace la liste des agents désactivés. N'arrête ni ne lance rien :
    /// `connect_all` ne contactera que les agents actifs.
    pub async fn set_disabled(&self, ids: impl IntoIterator<Item = String>) {
        let disabled: std::collections::HashSet<String> = ids.into_iter().collect();
        let mut d = self.inner.write().await;
        for a in &mut d.agents {
            a.enabled = !disabled.contains(a.id);
        }
        *self.disabled.write().await = disabled;
    }

    /// Les versions npm à installer et à lancer (voir [`versions`]). Une
    /// session en cours garde la sienne ; la prochaine prend celles-ci.
    pub async fn set_versions(&self, choisies: Choisies) {
        let dirs = self.search_dirs();
        let mut d = self.inner.write().await;
        for a in &mut d.agents {
            let spec = catalog::agent(a.id);
            let commande = spec.map(|s| acp_command(s, &a.path, &dirs, &choisies));
            if let Some(Ok(c)) = commande
                && a.acp.is_some()
            {
                a.acp = Some(c);
            }
        }
        *self.versions.write().await = choisies;
    }

    /// Les versions choisies par l'humain, en ce moment.
    pub async fn versions(&self) -> Choisies {
        self.versions.read().await.clone()
    }

    /// Le dossier personnel dont on copie la configuration des harness :
    /// celui de la recherche donnée, sinon celui de la machine.
    pub fn home(&self) -> Option<PathBuf> {
        match &self.search {
            Some(search) => search.home.clone(),
            None => dirs::home_dir(),
        }
    }

    /// Les dossiers où chercher les commandes (outils de dictée, par exemple) :
    /// ceux de la recherche donnée, sinon ceux de la machine.
    pub fn search_dirs(&self) -> Vec<PathBuf> {
        match &self.search {
            Some(search) => search.dirs.clone(),
            None => detect::search_dirs(),
        }
    }

    pub async fn snapshot(&self) -> Discovery {
        let mut vu = self.inner.read().await.clone();
        vu.machines = self.places().machines();
        vu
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
        let search = match &self.search {
            Some(s) => Search::clone(s),
            None => Search::system(),
        };
        let versions = self.versions().await;
        let (mut agents, local_servers) = tokio::join!(
            find_agents(&search.dirs, &versions),
            local::probe_all(&search.servers, search.home.as_deref())
        );
        tracing::info!(
            agents = %agents.iter().map(|a| a.name).collect::<Vec<_>>().join(", "),
            modeles_locaux = local_servers.len(),
            "agents détectés"
        );
        {
            let disabled = self.disabled.read().await;
            for a in &mut agents {
                a.enabled = !disabled.contains(a.id);
            }
        }
        {
            let mut d = self.inner.write().await;
            d.agents = agents;
            d.local_servers = local_servers;
            d.container_runtimes = container::find_runtimes(&search.dirs);
        }
        self.connect_all().await;
        self.inner.write().await.scanning = false;
    }

    /// Relit un seul agent, qui vient d'être installé ou connecté, puis se
    /// connecte à lui s'il est actif. Les autres ne bougent pas.
    pub async fn refresh(&self, id: &str) {
        let Some(spec) = catalog::agent(id) else {
            return;
        };
        // Une détection déjà partie a pu le chercher trop tôt, et remplacera
        // toute la liste ; une suivante, elle, le trouvera.
        while self.inner.read().await.scanning {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let versions = self.versions().await;
        let found = find_agent(spec, &self.search_dirs(), &versions).await;
        let enabled = !self.disabled.read().await.contains(id);
        let connectable = found.as_ref().is_some_and(|a| a.acp.is_some() && enabled);
        {
            let mut d = self.inner.write().await;
            d.agents.retain(|a| a.id != id);
            d.agents
                .extend(found.map(|a| DetectedAgent { enabled, ..a }));
            let rank = |a: &DetectedAgent| CATALOG.iter().position(|s| s.id == a.id);
            d.agents.sort_by_key(rank);
        }
        if connectable {
            self.connect(id).await;
        }
    }

    /// Poignée de main ACP avec tous les agents détectés, en parallèle.
    pub async fn connect_all(&self) {
        let ids: Vec<_> = self
            .inner
            .read()
            .await
            .agents
            .iter()
            .filter(|a| a.acp.is_some() && a.enabled)
            .map(|a| a.id)
            .collect();
        futures_util::future::join_all(ids.into_iter().map(|id| self.connect(id))).await;
    }

    /// Poignée de main avec les agents actifs jamais contactés (par exemple
    /// ceux qu'on vient de cocher dans les réglages).
    pub async fn connect_idle(&self) {
        let ids: Vec<_> = self
            .inner
            .read()
            .await
            .agents
            .iter()
            .filter(|a| a.acp.is_some() && a.enabled && matches!(a.status, AgentStatus::Detected))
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
        let status = match acp::handshake(&cmd, &self.workdir, self.timeout).await {
            Ok(handshake) => AgentStatus::Ready { handshake },
            Err(e) => AgentStatus::Failed {
                message: e.to_string(),
            },
        };
        log_status(id, &status);
        let mut d = self.inner.write().await;
        let agent = d.agents.iter_mut().find(|a| a.id == id)?;
        agent.status = status.clone();
        Some(status)
    }
}

#[mutants::skip] // journalisation seulement
fn log_status(id: &str, status: &AgentStatus) {
    match status {
        AgentStatus::Ready { .. } => tracing::info!(agent = id, "agent connecté (ACP)"),
        AgentStatus::Failed { message } => {
            tracing::warn!(agent = id, "agent injoignable : {message}")
        }
        _ => {}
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
read line
echo '{"jsonrpc":"2.0","id":1,"result":{"sessionId":"s","configOptions":[{"id":"model","name":"Modèle","category":"model","type":"select","currentValue":"qwen","options":[{"value":"qwen","name":"Qwen"}]}]}}'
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
        let found = find_agents(&dirs, &Choisies::new()).await;
        let ids: Vec<_> = found.iter().map(|a| a.id).collect();
        assert_eq!(ids, ["claude-code", "opencode"]);
        assert_eq!(found[0].version.as_deref(), Some("2.1.0 (Claude Code)"));
        assert!(
            matches!(&found[0].status, AgentStatus::Failed { message } if message.contains("npx"))
        );
        assert_eq!(found[1].acp.as_ref().unwrap().args, ["acp"]);

        let agents = Agents::new(dir.path()).handshake_timeout(Duration::from_secs(5));
        agents.inner.write().await.agents = found;
        agents.connect_all().await;
        let snap = agents.snapshot().await;
        let AgentStatus::Ready { handshake } = &snap.agents[1].status else {
            panic!("opencode devrait être prêt : {:?}", snap.agents[1].status)
        };
        assert_eq!(handshake.agent_version.as_deref(), Some("1.4.2"));
        assert_eq!(handshake.options[0].current_value, "qwen");
        assert!(matches!(snap.agents[0].status, AgentStatus::Failed { .. }));
    }

    #[tokio::test]
    async fn one_agent_is_found_again_without_touching_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let poser = |nom: &str, version: &str| {
            let repond = r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}"#;
            let script = format!(
                "#!/bin/sh\n[ \"$1\" != --version ] || {{ echo {version}; exit 0; }}\necho {nom} >> \"$(dirname \"$0\")/lances\"\nread l\necho '{repond}'\n"
            );
            let f = dir.path().join(nom);
            std::fs::write(&f, script).unwrap();
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        let search = Search {
            dirs: vec![dir.path().into()],
            ..Search::default()
        };
        let agents = Agents::with_search(dir.path(), search);
        poser("grok", "1.0.0");
        agents.scan_and_connect().await;
        poser("kilo", "7.0.0");
        poser("gemini", "0.1.0");
        agents.set_disabled(["gemini".to_string()]).await;
        for id in ["kilo", "gemini", "inconnu"] {
            agents.refresh(id).await;
        }
        let vus = async || {
            let d = agents.snapshot().await.agents;
            let pret = |a: &DetectedAgent| matches!(a.status, AgentStatus::Ready { .. });
            let vus = d
                .iter()
                .map(|a| (a.id, a.version.clone().unwrap(), pret(a)));
            vus.collect::<Vec<_>>()
        };
        // Dans l'ordre du catalogue ; un agent décoché n'est pas lancé.
        let attendus = [
            ("kilo", "7.0.0", true),
            ("grok", "1.0.0", true),
            ("gemini", "0.1.0", false),
        ];
        assert_eq!(vus().await, attendus.map(|(i, v, p)| (i, v.to_string(), p)));
        let lances = std::fs::read_to_string(dir.path().join("lances")).unwrap();
        assert_eq!(lances, "grok\nkilo\n");
        let coches = agents.snapshot().await.agents;
        let coches: Vec<_> = coches.iter().map(|a| a.enabled).collect();
        assert_eq!(coches, [true, true, false]);
        // Mis à jour, puis retiré ; pendant une détection, il attend sa fin.
        poser("kilo", "7.1.0");
        agents.refresh("kilo").await;
        assert_eq!(vus().await[0].1, "7.1.0");
        std::fs::remove_file(dir.path().join("kilo")).unwrap();
        agents.inner.write().await.scanning = true;
        let relire = agents.refresh("kilo");
        tokio::pin!(relire);
        let tot = tokio::time::timeout(Duration::from_millis(200), &mut relire).await;
        assert!(tot.is_err() && vus().await.len() == 3);
        agents.inner.write().await.scanning = false;
        relire.await;
        assert_eq!(vus().await.len(), 2);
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
            &Choisies::new(),
        )
        .unwrap();
        assert_eq!(cmd.program, npx);
        assert_eq!(cmd.args, ["-y", "@agentclientprotocol/codex-acp@2.18.0"]);
        assert!(cmd.env.is_empty());
    }

    #[tokio::test]
    async fn a_chosen_version_reaches_the_agents_already_found() {
        let dir = tempfile::tempdir().unwrap();
        for nom in ["npx", "codex", "opencode"] {
            let p = dir.path().join(nom);
            std::fs::write(&p, "#!/bin/sh\nexit 1\n").unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let search = Search {
            dirs: vec![dir.path().to_path_buf()],
            home: None,
            servers: vec![],
        };
        let agents = Agents::with_search(dir.path(), search);
        agents.scan_and_connect().await;
        let paquet = "@agentclientprotocol/codex-acp";
        let choix = Choisies::from([(paquet.to_string(), "3.0.0".to_string())]);
        agents.set_versions(choix.clone()).await;
        assert_eq!(agents.versions().await, choix);
        let commandes = |d: Discovery| -> Vec<_> {
            let agents = d.agents.into_iter();
            agents.map(|a| a.acp.unwrap().args.join(" ")).collect()
        };
        let attendu = ["-y @agentclientprotocol/codex-acp@3.0.0", "acp"];
        assert_eq!(commandes(agents.snapshot().await), attendu);
        agents.scan_and_connect().await;
        assert_eq!(commandes(agents.snapshot().await), attendu, "relue aussi");
    }

    #[test]
    fn claude_shows_its_reasoning_on_the_pc_and_in_a_container() {
        let dir = tempfile::tempdir().unwrap();
        let npx = dir.path().join("npx");
        std::fs::write(&npx, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&npx, std::fs::Permissions::from_mode(0o755)).unwrap();
        let spec = catalog::agent("claude-code").unwrap();
        let cmd = acp_command(
            spec,
            Path::new("/x/claude"),
            &[dir.path().to_path_buf()],
            &Choisies::new(),
        )
        .unwrap();
        assert_eq!(
            cmd.env,
            [(
                "CLAUDE_CODE_THINKING_DISPLAY".to_string(),
                "summarized".to_string()
            )]
        );
        assert_eq!(
            spec.container.unwrap().env,
            [("CLAUDE_CODE_THINKING_DISPLAY", "summarized")]
        );
    }

    #[test]
    fn pi_adapter_receives_the_detected_path() {
        let dir = tempfile::tempdir().unwrap();
        let npx = dir.path().join("npx");
        std::fs::write(&npx, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&npx, std::fs::Permissions::from_mode(0o755)).unwrap();
        let spec = catalog::agent("pi").unwrap();
        let cmd = acp_command(
            spec,
            Path::new("/home/x/.npm-global/bin/pi"),
            &[dir.path().to_path_buf()],
            &Choisies::new(),
        )
        .unwrap();
        assert_eq!(cmd.program, npx);
        assert_eq!(cmd.args, ["-y", "pi-acp@0.0.36"]);
        assert_eq!(
            cmd.env,
            [(
                "PI_ACP_PI_COMMAND".to_string(),
                "/home/x/.npm-global/bin/pi".to_string()
            )]
        );
    }

    #[tokio::test]
    async fn pi_is_detected_through_its_adapter() {
        let dir = tempfile::tempdir().unwrap();
        let pi = dir.path().join("pi");
        std::fs::write(&pi, "#!/bin/sh\necho 0.7.1\n").unwrap();
        std::fs::set_permissions(&pi, std::fs::Permissions::from_mode(0o755)).unwrap();
        let npx = dir.path().join("npx");
        std::fs::write(&npx, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&npx, std::fs::Permissions::from_mode(0o755)).unwrap();
        let found = find_agents(&[dir.path().to_path_buf()], &Choisies::new()).await;
        let agent = found.iter().find(|a| a.id == "pi").expect("pi détecté");
        assert!(matches!(agent.status, AgentStatus::Detected));
        assert_eq!(agent.path, pi);
        let acp = agent.acp.as_ref().expect("commande ACP");
        assert_eq!(acp.program, npx);
        assert_eq!(
            acp.env,
            [(
                "PI_ACP_PI_COMMAND".to_string(),
                pi.to_string_lossy().into_owned()
            )]
        );
    }

    #[tokio::test]
    async fn scan_uses_the_given_search_and_connects() {
        let dir = tempfile::tempdir().unwrap();
        let opencode = dir.path().join("opencode");
        std::fs::write(
            &opencode,
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 1.0; exit 0; fi\nread line\necho '{\"jsonrpc\":\"2.0\",\"id\":0,\"result\":{\"protocolVersion\":1}}'\nread line\necho '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"sessionId\":\"s\"}}'\nsleep 30\n",
        )
        .unwrap();
        std::fs::set_permissions(&opencode, std::fs::Permissions::from_mode(0o755)).unwrap();
        let search = Search {
            dirs: vec![dir.path().to_path_buf()],
            servers: vec![],
            home: None,
        };
        let agents =
            Agents::with_search(dir.path(), search).handshake_timeout(Duration::from_secs(5));
        // Vérifié avant toute détection : sans cela, on sonderait la vraie machine.
        let kept = agents.search.as_ref().expect("recherche donnée");
        assert_eq!(kept.dirs, [dir.path().to_path_buf()]);

        // Une détection déjà en cours : on ne la relance pas.
        agents.inner.write().await.scanning = true;
        agents.scan_and_connect().await;
        assert!(agents.snapshot().await.agents.is_empty());
        agents.inner.write().await.scanning = false;

        agents.scan_and_connect().await;
        let snap = agents.snapshot().await;
        assert!(!snap.scanning);
        assert_eq!(snap.agents.len(), 1);
        assert!(matches!(snap.agents[0].status, AgentStatus::Ready { .. }));
        assert!(snap.local_servers.is_empty());
    }

    #[tokio::test]
    async fn the_container_engines_of_the_search_dirs_are_part_of_the_discovery() {
        let dir = tempfile::tempdir().unwrap();
        let podman = dir.path().join("podman");
        std::fs::write(&podman, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&podman, std::fs::Permissions::from_mode(0o755)).unwrap();
        let agents = Agents::with_search(
            dir.path(),
            Search {
                dirs: vec![dir.path().to_path_buf()],
                ..Default::default()
            },
        );
        assert!(agents.snapshot().await.container_runtimes.is_empty());
        agents.scan_and_connect().await;
        let snap = agents.snapshot().await;
        assert_eq!(
            snap.container_runtimes,
            [container::Runtime::new(
                container::RuntimeKind::Podman,
                podman
            )]
        );
        let json = serde_json::to_value(&snap).unwrap();
        assert_eq!(json["containerRuntimes"][0]["kind"], "podman");
        assert_eq!(
            json["containerRuntimes"][0]["path"],
            dir.path().join("podman").to_str().unwrap()
        );
    }

    #[test]
    fn the_home_folder_is_the_one_of_the_search_or_of_the_machine() {
        let given = Search {
            home: Some("/maison".into()),
            ..Default::default()
        };
        assert_eq!(
            Agents::with_search(".", given).home(),
            Some(PathBuf::from("/maison"))
        );
        // Une recherche sans dossier personnel n'en invente pas.
        assert_eq!(Agents::with_search(".", Search::default()).home(), None);
        assert_eq!(Agents::new(".").home(), dirs::home_dir());
    }

    #[test]
    fn the_command_folders_are_those_of_the_search_or_of_the_machine() {
        let given = Search {
            dirs: vec!["/outils".into()],
            ..Default::default()
        };
        assert_eq!(
            Agents::with_search(".", given).search_dirs(),
            [PathBuf::from("/outils")]
        );
        assert_eq!(Agents::new(".").search_dirs(), detect::search_dirs());
    }

    #[test]
    fn system_search_covers_path_and_known_servers() {
        let s = Search::system();
        assert!(s.dirs.contains(&PathBuf::from("/usr/bin")));
        assert_eq!(s.servers.len(), LOCAL_SERVERS.len());
        assert_eq!(s.home, dirs::home_dir());
    }

    #[tokio::test]
    async fn disabled_agents_are_found_but_not_launched() {
        let dir = tempfile::tempdir().unwrap();
        let opencode = dir.path().join("opencode");
        std::fs::write(
            &opencode,
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 1.0; exit 0; fi\nread line\necho '{\"jsonrpc\":\"2.0\",\"id\":0,\"result\":{\"protocolVersion\":1}}'\nread line\necho '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"sessionId\":\"s\"}}'\nsleep 30\n",
        )
        .unwrap();
        std::fs::set_permissions(&opencode, std::fs::Permissions::from_mode(0o755)).unwrap();
        let agents = Agents::with_search(
            dir.path(),
            Search {
                dirs: vec![dir.path().to_path_buf()],
                ..Default::default()
            },
        )
        .handshake_timeout(Duration::from_secs(5));
        agents.set_disabled(["opencode".to_string()]).await;
        agents.scan_and_connect().await;
        let snap = agents.snapshot().await;
        assert!(!snap.agents[0].enabled);
        assert!(matches!(snap.agents[0].status, AgentStatus::Detected));

        agents.set_disabled([]).await;
        assert!(agents.snapshot().await.agents[0].enabled);
        agents.connect_idle().await;
        assert!(matches!(
            agents.snapshot().await.agents[0].status,
            AgentStatus::Ready { .. }
        ));
    }

    #[tokio::test]
    async fn connect_idle_skips_disabled_and_already_contacted_agents() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("agent");
        std::fs::write(
            &exe,
            "#!/bin/sh\nread line\necho '{\"jsonrpc\":\"2.0\",\"id\":0,\"result\":{\"protocolVersion\":1}}'\nread line\necho '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"sessionId\":\"s\"}}'\nsleep 30\n",
        )
        .unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let make = |id: &'static str, enabled: bool, status: AgentStatus| DetectedAgent {
            id,
            name: id,
            vendor: "",
            path: exe.clone(),
            version: None,
            acp: Some(AcpCommand {
                program: exe.clone(),
                args: vec![],
                env: vec![],
            }),
            enabled,
            status,
        };
        let agents = Agents::new(dir.path()).handshake_timeout(Duration::from_secs(5));
        agents.inner.write().await.agents = vec![
            make("off", false, AgentStatus::Detected),
            make(
                "failed",
                true,
                AgentStatus::Failed {
                    message: "non".into(),
                },
            ),
            make("idle", true, AgentStatus::Detected),
        ];
        agents.connect_idle().await;
        let snap = agents.snapshot().await;
        assert!(matches!(snap.agents[0].status, AgentStatus::Detected));
        assert!(matches!(snap.agents[1].status, AgentStatus::Failed { .. }));
        assert!(matches!(snap.agents[2].status, AgentStatus::Ready { .. }));
    }

    #[tokio::test]
    async fn the_handshake_timeout_is_applied() {
        let dir = tempfile::tempdir().unwrap();
        let mute = dir.path().join("muet");
        std::fs::write(&mute, "#!/bin/sh\nsleep 30\n").unwrap();
        std::fs::set_permissions(&mute, std::fs::Permissions::from_mode(0o755)).unwrap();
        let agents = Agents::new(dir.path()).handshake_timeout(Duration::from_millis(200));
        agents.inner.write().await.agents = vec![DetectedAgent {
            id: "muet",
            name: "muet",
            vendor: "",
            path: mute.clone(),
            version: None,
            acp: Some(AcpCommand {
                program: mute,
                args: vec![],
                env: vec![],
            }),
            enabled: true,
            status: AgentStatus::Detected,
        }];
        let status = tokio::time::timeout(Duration::from_secs(3), agents.connect("muet"))
            .await
            .expect("le délai court doit s'appliquer");
        assert!(matches!(status, Some(AgentStatus::Failed { .. })));
    }
}
