//! Agents connus de Binome et manière de les lancer en mode ACP.
//!
//! Source : le registre officiel ACP (agentclientprotocol.com) et la
//! documentation de chaque agent. Les agents qui parlent ACP nativement se
//! lancent avec leur propre option ; Claude Code et Codex passent par
//! l'adaptateur officiel publié sur npm, qui réutilise leur connexion ; pi passe
//! aussi par son adaptateur (`pi-acp`), qui lance `pi --mode rpc`.

use binome_langue::texte;
use serde::Serialize;

/// Comment démarrer l'agent en mode ACP une fois sa commande trouvée.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(tag = "via", rename_all = "camelCase")]
pub enum Launch {
    /// La commande détectée elle-même, avec ces arguments.
    Native { args: &'static [&'static str] },
    /// Un adaptateur npm lancé avec `npx -y <package>`.
    Npx {
        package: &'static str,
        /// Variable d'environnement par laquelle l'adaptateur retrouve la
        /// commande du harness (le moteur peut avoir un `PATH` réduit) :
        /// Binome y met le chemin détecté.
        #[serde(skip_serializing_if = "Option::is_none")]
        path_env: Option<&'static str>,
    },
}

/// Comment faire tourner un harness dans un conteneur (voir
/// [`crate::container`]) : ce qu'on installe dans l'image, la commande ACP à
/// lancer dedans et la configuration du PC à y copier.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContainerRecipe {
    /// Paquets npm installés dans l'image (`npm install -g`).
    pub packages: &'static [&'static str],
    /// Sinon, le programme de l'éditeur, qui n'est pas sur npm.
    #[serde(skip)]
    pub archive: Option<Archive>,
    /// Commande ACP lancée dans le conteneur.
    pub program: &'static str,
    pub args: &'static [&'static str],
    /// Variables d'environnement du conteneur.
    pub env: &'static [(&'static str, &'static str)],
    /// Chemins relatifs au dossier personnel, copiés dans le conteneur (comptes,
    /// réglages, modèles).
    pub config: &'static [&'static str],
    /// La connexion que seul le PC renouvelle (voir [`crate::connexion`]).
    #[serde(skip)]
    pub login: Option<Login>,
}

/// Une archive `.tar.gz` officielle, épinglée par sa somme : une autre version
/// demande d'autres sommes, donc une autre version de Binome.
#[derive(Debug, Clone, Copy)]
pub struct Archive {
    pub version: &'static str,
    /// Le programme dans l'archive ; il prend le nom de
    /// [`ContainerRecipe::program`].
    pub membre: &'static str,
    /// L'adresse et la somme SHA-256, par processeur.
    pub amd64: (&'static str, &'static str),
    pub arm64: (&'static str, &'static str),
}

/// Une connexion dont le jeton de renouvellement ne sert qu'une fois.
#[derive(Debug, Clone, Copy)]
pub struct Login {
    /// Le fichier JSON qui la garde, relatif au dossier personnel.
    pub file: &'static str,
    /// La clé du compte dans ce fichier : un objet avec `refreshToken` et
    /// `expiresAt` (en millisecondes).
    pub key: &'static str,
    /// Les arguments qui font renouveler au harness une connexion qui finit.
    pub renew: &'static [&'static str],
    /// Les consignes de l'humain qui le suivent sur une autre machine : jamais
    /// un fichier où un harness range une clé.
    pub suivent: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSpec {
    /// Identifiant stable, utilisé dans l'API.
    pub id: &'static str,
    pub name: &'static str,
    pub vendor: &'static str,
    /// Commandes dont la présence signale l'agent, par ordre de préférence.
    pub commands: &'static [&'static str],
    /// La commande à taper sur le PC pour se reconnecter, si on la connaît.
    #[serde(skip)]
    pub sign_in: Option<&'static str>,
    pub launch: Launch,
    /// Recette du conteneur ; `None` : ce harness ne sait pas encore tourner
    /// dans un conteneur.
    pub container: Option<ContainerRecipe>,
}

pub const CATALOG: &[AgentSpec] = &[
    AgentSpec {
        id: "claude-code",
        name: "Claude Code",
        vendor: "Anthropic",
        commands: &["claude"],
        sign_in: Some("claude auth login"),
        launch: Launch::Npx {
            package: "@agentclientprotocol/claude-agent-acp",
            path_env: None,
        },
        container: Some(ContainerRecipe {
            packages: &[
                "@anthropic-ai/claude-code",
                "@agentclientprotocol/claude-agent-acp",
            ],
            archive: None,
            program: "claude-agent-acp",
            args: &[],
            // Sans elle, les modèles récents ne rendent aucune réflexion :
            // l'agent semble figé tant qu'il n'écrit pas.
            env: &[("CLAUDE_CODE_THINKING_DISPLAY", "summarized")],
            config: &[".claude", ".claude.json"],
            login: Some(Login {
                file: ".claude/.credentials.json",
                key: "claudeAiOauth",
                renew: &["auth", "status"],
                suivent: &[
                    ".claude/CLAUDE.md",
                    ".claude/agents",
                    ".claude/commands",
                    ".claude/output-styles",
                    ".claude/skills",
                ],
            }),
        }),
    },
    AgentSpec {
        id: "codex",
        name: "Codex",
        vendor: "OpenAI",
        commands: &["codex"],
        sign_in: None,
        launch: Launch::Npx {
            package: "@agentclientprotocol/codex-acp",
            path_env: None,
        },
        container: Some(ContainerRecipe {
            packages: &["@openai/codex", "@agentclientprotocol/codex-acp"],
            archive: None,
            program: "codex-acp",
            args: &[],
            env: &[],
            config: &[".codex"],
            login: None,
        }),
    },
    AgentSpec {
        id: "pi",
        name: "pi",
        vendor: "Earendil",
        commands: &["pi"],
        sign_in: None,
        launch: Launch::Npx {
            package: "pi-acp",
            path_env: Some("PI_ACP_PI_COMMAND"),
        },
        container: Some(ContainerRecipe {
            packages: &["@earendil-works/pi-coding-agent", "pi-acp"],
            archive: None,
            program: "pi-acp",
            args: &[],
            env: &[("PI_ACP_PI_COMMAND", "pi")],
            config: &[".pi"],
            login: None,
        }),
    },
    AgentSpec {
        id: "opencode",
        name: "opencode",
        vendor: "SST",
        commands: &["opencode"],
        sign_in: None,
        launch: Launch::Native { args: &["acp"] },
        container: Some(ContainerRecipe {
            packages: &["opencode-ai"],
            archive: None,
            program: "opencode",
            args: &["acp"],
            env: &[],
            config: &[".config/opencode", ".local/share/opencode"],
            login: None,
        }),
    },
    AgentSpec {
        id: "qwen-code",
        name: "Qwen Code",
        vendor: "Alibaba",
        commands: &["qwen"],
        sign_in: None,
        launch: Launch::Native { args: &["--acp"] },
        container: Some(ContainerRecipe {
            packages: &["@qwen-code/qwen-code"],
            archive: None,
            program: "qwen",
            args: &["--acp"],
            env: &[],
            config: &[".qwen"],
            login: None,
        }),
    },
    AgentSpec {
        id: "antigravity",
        name: "Antigravity",
        vendor: "Google",
        commands: &["agy"],
        sign_in: Some("agy login"),
        // Un processus par session, comme le veut le registre ACP.
        launch: Launch::Native {
            args: &["acp", "--process-per-session"],
        },
        container: Some(ContainerRecipe {
            packages: &[],
            // Adresses et sommes du registre ACP, entrée `antigravity-acp`.
            archive: Some(Archive {
                version: "1.6.2",
                membre: "antigravity",
                amd64: (
                    "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.6.2-5702762789470208/linux-x64/cli_linux_x64.tar.gz",
                    "5d27b2b25f8a142815bf412d9a0bbde5e0cba4839f04616e6032f142b190736a",
                ),
                arm64: (
                    "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.6.2-5702762789470208/linux-arm/cli_linux_arm64.tar.gz",
                    "857296f25ea145a2f435690a67bb9b5ffabcf1d6d9841be3d03a3a0cd0b25a69",
                ),
            }),
            program: "agy",
            args: &["acp", "--process-per-session"],
            // Sinon il se remplace tout seul par sa dernière version.
            env: &[("AGY_CLI_DISABLE_AUTO_UPDATE", "true")],
            // Pas tout `.gemini` : il garde aussi les conversations, les
            // journaux et le compte de Gemini CLI.
            config: &[
                ".gemini/antigravity-cli/antigravity-oauth-token",
                ".gemini/antigravity-cli/antigravity-oauth-token-unified-session",
                ".gemini/antigravity-cli/settings.json",
                ".gemini/antigravity-cli/skills",
                ".gemini/config",
                ".gemini/skills",
                ".gemini/GEMINI.md",
            ],
            // Le jeton de renouvellement de Google sert plusieurs fois.
            login: None,
        }),
    },
    AgentSpec {
        id: "copilot",
        name: "GitHub Copilot",
        vendor: "GitHub",
        commands: &["copilot"],
        sign_in: None,
        launch: Launch::Native { args: &["--acp"] },
        container: None,
    },
    AgentSpec {
        id: "cursor",
        name: "Cursor",
        vendor: "Anysphere",
        commands: &["cursor-agent"],
        sign_in: None,
        launch: Launch::Native { args: &["acp"] },
        container: None,
    },
    AgentSpec {
        id: "goose",
        name: "goose",
        vendor: "Block",
        commands: &["goose"],
        sign_in: None,
        launch: Launch::Native { args: &["acp"] },
        container: None,
    },
    AgentSpec {
        id: "kimi",
        name: "Kimi Code",
        vendor: "Moonshot",
        commands: &["kimi"],
        sign_in: None,
        launch: Launch::Native { args: &["acp"] },
        container: None,
    },
    AgentSpec {
        id: "kilo",
        name: "Kilo",
        vendor: "Kilo Code",
        commands: &["kilo"],
        sign_in: None,
        launch: Launch::Native { args: &["acp"] },
        container: None,
    },
    AgentSpec {
        id: "devin",
        name: "Devin",
        vendor: "Cognition",
        commands: &["devin"],
        sign_in: None,
        launch: Launch::Native { args: &["acp"] },
        container: None,
    },
    AgentSpec {
        id: "grok",
        name: "Grok Build",
        vendor: "xAI",
        commands: &["grok"],
        sign_in: None,
        launch: Launch::Native {
            args: &["agent", "stdio"],
        },
        container: None,
    },
    // En dernier : sans clé payante ni licence d'entreprise, il ne sert plus.
    AgentSpec {
        id: "gemini",
        name: "Gemini CLI",
        vendor: "Google",
        commands: &["gemini"],
        sign_in: None,
        launch: Launch::Native { args: &["--acp"] },
        container: Some(ContainerRecipe {
            packages: &["@google/gemini-cli"],
            archive: None,
            program: "gemini",
            args: &["--acp"],
            env: &[],
            config: &[".gemini"],
            login: None,
        }),
    },
];

/// Serveurs de modèles locaux compatibles OpenAI, sondés au démarrage.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalServerSpec {
    pub id: &'static str,
    pub name: &'static str,
    /// Adresse de base de l'API compatible OpenAI (se termine par `/v1`).
    pub base_url: &'static str,
    /// Fichier contenant la clé d'API, relatif au dossier personnel.
    #[serde(skip)]
    pub key_file: Option<&'static str>,
}

pub const LOCAL_SERVERS: &[LocalServerSpec] = &[
    LocalServerSpec {
        id: "omarchy",
        name: texte!("IA locale d'Omarchy"),
        base_url: "http://127.0.0.1:11435/v1",
        key_file: Some(".config/omarchy/agent-local/key"),
    },
    LocalServerSpec {
        id: "ollama",
        name: "Ollama",
        base_url: "http://127.0.0.1:11434/v1",
        key_file: None,
    },
    LocalServerSpec {
        id: "lm-studio",
        name: "LM Studio",
        base_url: "http://127.0.0.1:1234/v1",
        key_file: None,
    },
    LocalServerSpec {
        id: "llama-cpp",
        name: "llama.cpp",
        base_url: "http://127.0.0.1:8080/v1",
        key_file: None,
    },
];

pub fn agent(id: &str) -> Option<&'static AgentSpec> {
    CATALOG.iter().find(|a| a.id == id)
}
