//! Installer et connecter chaque harness sur un serveur Linux sans écran (voir
//! `docs/harness-serveur.md`).
//!
//! Tout se fait dans le compte du serveur, sans root : npm avec le préfixe
//! `~/.npm-global`, ou l'installeur officiel, qui dépose sa commande dans
//! `~/.local/bin` ; [`crate::detect`] cherche déjà dans les deux. Une connexion,
//! elle, est le parcours normal du harness, ouvert dans une carte Terminal :
//! Binome donne la commande et ne voit jamais ni code ni clé.
//!
//! Les textes pour l'humain sont tous dans [`textes`], à traduire plus tard.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;

use crate::Agents;
use crate::acp::AcpCommand;
use crate::catalog;
use crate::detect;
use crate::versions::{self, Choisies, Version};

/// Une installation entière, téléchargement compris.
const DELAI: Duration = Duration::from_secs(15 * 60);
/// Une commande d'état : certaines chargent 200 Mo de programme.
const DELAI_ETAT: Duration = Duration::from_secs(20);
/// Une ligne plus longue est coupée en plusieurs : la mémoire reste bornée.
const LIGNE_MAX: u64 = 64 * 1024;
/// Ce qu'on garde de la fin de la sortie pour comprendre un échec.
const FIN: usize = 40;
/// En dessous, un fichier de comptes est vide (`{}`).
const COMPTES_MIN: u64 = 16;
/// Tout processus d'une installation porte cette variable : c'est ainsi qu'on
/// retrouve même ceux qui ont changé de groupe.
const MARQUE: &str = "BINOME_INSTALLATION";
/// Ce que l'installeur reçoit de l'environnement du serveur, et rien d'autre :
/// ni secret de Binome, ni clé d'API.
const GARDEES: &[&str] = &[
    "ALL_PROXY",
    "CURL_CA_BUNDLE",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "LOGNAME",
    "NODE_EXTRA_CA_CERTS",
    "NO_PROXY",
    "SSL_CERT_DIR",
    "SSL_CERT_FILE",
    "TMPDIR",
    "USER",
];

/// Les versions des harness qui n'ont pas de paquet dans [`versions::ORIGINE`] :
/// par paquet npm, ou par identifiant pour un installeur. Un choix de l'humain
/// sous la même clé l'emporte.
const EPINGLEES: &[(&str, &str)] = &[
    ("@github/copilot", "1.0.129"),
    ("@kilocode/cli", "7.11.3"),
    ("@xai-official/grok", "1.0.116"),
    ("goose", "1.64.0"),
    ("kimi", "2.11.1"),
];

/// Ce qu'il faut savoir d'un harness du catalogue pour l'installer et s'y
/// connecter.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recette {
    /// L'identifiant de [`catalog::CATALOG`].
    pub id: &'static str,
    pub source: Source,
    /// Les façons de se connecter, la plus simple d'abord.
    pub voies: &'static [Voie],
    pub abonnement: Abonnement,
    /// Variables d'environnement officielles, en solution de rechange.
    pub variables: &'static [&'static str],
    #[serde(skip)]
    statut: Statut,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(
    tag = "sorte",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Source {
    /// `npm install --global --prefix ~/.npm-global`.
    Npm {
        paquet: &'static str,
        /// Node.js le plus ancien qui convient (majeure, mineure), adaptateur
        /// ACP compris.
        node: (u64, u64),
    },
    /// L'installeur officiel, téléchargé dans un dossier privé puis lancé.
    Installeur {
        url: &'static str,
        /// Les commandes dont il se sert.
        outils: &'static [&'static str],
        /// Un `~/` au début d'une valeur est le dossier personnel.
        #[serde(skip)]
        env: &'static [(&'static str, &'static str)],
        /// La variable qui fixe la version ; `None` : il prend la dernière.
        #[serde(skip)]
        version: Option<&'static str>,
        /// Ce qu'il écrit une fois la commande en place, si la suite peut
        /// échouer sans gravité.
        #[serde(skip)]
        preuve: Option<&'static str>,
    },
}

/// Une commande à ouvrir dans un terminal pour se connecter.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Voie {
    /// Stable dans un même harness.
    pub id: &'static str,
    pub args: &'static [&'static str],
    #[serde(skip)]
    env: &'static [(&'static str, &'static str)],
    pub parcours: Parcours,
    pub retour: Retour,
}

/// Ce que l'humain verra.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Parcours {
    /// Une adresse et un code : on tape le code sur la page.
    CodeSurLaPage,
    /// Une adresse : la page donne un code à coller dans le terminal.
    CodeAColler,
    /// Une adresse : on accepte sur la page, rien à recopier.
    Lien,
    /// Un menu : choisir un fournisseur, puis une clé d'API ou un compte.
    Menu,
}

/// Le navigateur doit-il revenir sur `localhost`, donc sur le serveur ?
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Retour {
    /// Jamais.
    Aucun,
    /// Le parcours habituel, oui ; cette commande l'évite.
    Evite,
    /// Selon le fournisseur choisi : il faut alors une clé d'API, ou renvoyer
    /// le port par SSH.
    Possible,
}

/// Peut-on employer ainsi l'abonnement que l'on paie déjà ?
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Abonnement {
    Permis,
    /// L'éditeur n'y accepte plus d'abonnement personnel.
    Refuse,
    /// Le harness parle à plusieurs fournisseurs, chacun a ses conditions.
    SelonFournisseur,
}

/// Comment savoir, sans rien consommer ni lire un secret, si l'on est connecté.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Statut {
    /// Une commande du harness ; sa sortie n'est jamais montrée.
    Commande(&'static [&'static str], Preuve),
    /// Un de ces fichiers de comptes existe et n'est pas vide ; il n'est pas lu.
    Fichier(&'static [&'static str]),
    /// Un fichier de réglages, sans secret, a une ligne qui commence ainsi.
    Reglage(&'static str, &'static str),
    /// Rien d'officiel : seule l'ouverture d'une session ACP le dit.
    ParAcp,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Preuve {
    /// Le code de sortie dit tout.
    Code,
    /// Connecté si la sortie contient ce texte.
    Avec(&'static str),
    /// Connecté si la sortie ne le contient pas.
    Sans(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EtatConnexion {
    Connecte,
    NonConnecte,
    /// Pas installé, muet, ou harness qui ne le dit pas.
    Inconnu,
}

impl EtatConnexion {
    pub fn de(connecte: bool) -> Self {
        match connecte {
            true => Self::Connecte,
            false => Self::NonConnecte,
        }
    }
}

const fn voie(id: &'static str, args: &'static [&'static str], parcours: Parcours) -> Voie {
    Voie {
        id,
        args,
        env: &[],
        parcours,
        retour: Retour::Evite,
    }
}

const OUTILS: &[&str] = &["bash", "curl", "tar"];

/// Une par harness du catalogue, dans le même ordre. Vérifiées et essayées le
/// 28 décembre 2026 : sources dans `docs/harness-serveur.md`.
pub const RECETTES: &[Recette] = &[
    Recette {
        id: "claude-code",
        source: Source::Npm {
            paquet: "@anthropic-ai/claude-code",
            node: (22, 0),
        },
        voies: &[
            voie("abonnement", &["auth", "login"], Parcours::CodeAColler),
            voie(
                "console",
                &["auth", "login", "--console"],
                Parcours::CodeAColler,
            ),
        ],
        abonnement: Abonnement::Permis,
        variables: &["CLAUDE_CODE_OAUTH_TOKEN", "ANTHROPIC_API_KEY"],
        statut: Statut::Commande(&["auth", "status"], Preuve::Code),
    },
    Recette {
        id: "codex",
        source: Source::Npm {
            paquet: "@openai/codex",
            node: (20, 0),
        },
        voies: &[voie(
            "chatgpt",
            &["login", "--device-auth"],
            Parcours::CodeSurLaPage,
        )],
        abonnement: Abonnement::Permis,
        variables: &["OPENAI_API_KEY"],
        statut: Statut::Commande(&["login", "status"], Preuve::Code),
    },
    Recette {
        id: "pi",
        source: Source::Npm {
            paquet: "@earendil-works/pi-coding-agent",
            node: (22, 19),
        },
        voies: &[
            voie(
                "chatgpt",
                &["auth", "login", "openai-codex", "--no-browser"],
                Parcours::CodeSurLaPage,
            ),
            voie(
                "copilot",
                &["auth", "login", "github-copilot", "--no-browser"],
                Parcours::CodeSurLaPage,
            ),
            Voie {
                retour: Retour::Possible,
                ..voie("menu", &[], Parcours::Menu)
            },
        ],
        abonnement: Abonnement::SelonFournisseur,
        variables: &["OPENAI_API_KEY", "ANTHROPIC_API_KEY", "OPENROUTER_API_KEY"],
        statut: Statut::Fichier(&[".pi/agent/auth.json"]),
    },
    Recette {
        id: "opencode",
        source: Source::Npm {
            paquet: "opencode-ai",
            node: (18, 0),
        },
        voies: &[
            voie(
                "chatgpt",
                &[
                    "auth",
                    "login",
                    "--provider",
                    "openai",
                    "--method",
                    "ChatGPT Pro/Plus (headless)",
                ],
                Parcours::CodeSurLaPage,
            ),
            Voie {
                retour: Retour::Possible,
                ..voie("menu", &["auth", "login"], Parcours::Menu)
            },
        ],
        abonnement: Abonnement::SelonFournisseur,
        variables: &["OPENAI_API_KEY", "ANTHROPIC_API_KEY", "OPENROUTER_API_KEY"],
        statut: Statut::Fichier(&[".local/share/opencode/auth.json"]),
    },
    Recette {
        id: "qwen-code",
        source: Source::Npm {
            paquet: "@qwen-code/qwen-code",
            node: (22, 0),
        },
        voies: &[Voie {
            retour: Retour::Aucun,
            ..voie("menu", &[], Parcours::Menu)
        }],
        abonnement: Abonnement::Permis,
        variables: &["OPENAI_API_KEY", "OPENAI_BASE_URL", "OPENAI_MODEL"],
        statut: Statut::ParAcp,
    },
    Recette {
        id: "antigravity",
        source: Source::Installeur {
            url: "https://antigravity.google/cli/install.sh",
            outils: OUTILS,
            env: &[],
            version: None,
            preuve: None,
        },
        voies: &[Voie {
            // Comme par SSH, il range son compte dans un fichier : un conteneur
            // ne verrait pas celui du trousseau.
            env: &[("SSH_CONNECTION", "binome")],
            ..voie("google", &["login", "--no-browser"], Parcours::CodeAColler)
        }],
        abonnement: Abonnement::Permis,
        variables: &["GEMINI_API_KEY"],
        statut: Statut::Commande(&["login", "--status"], Preuve::Code),
    },
    Recette {
        id: "copilot",
        source: Source::Npm {
            paquet: "@github/copilot",
            node: (22, 0),
        },
        voies: &[voie(
            "github",
            &["login", "--device-code"],
            Parcours::CodeSurLaPage,
        )],
        abonnement: Abonnement::Permis,
        variables: &["COPILOT_GITHUB_TOKEN"],
        statut: Statut::ParAcp,
    },
    Recette {
        id: "cursor",
        source: Source::Installeur {
            url: "https://cursor.com/install",
            outils: OUTILS,
            env: &[],
            version: None,
            preuve: None,
        },
        voies: &[Voie {
            env: &[("NO_OPEN_BROWSER", "1")],
            retour: Retour::Aucun,
            ..voie("cursor", &["login"], Parcours::Lien)
        }],
        abonnement: Abonnement::Permis,
        variables: &["CURSOR_API_KEY"],
        statut: Statut::Commande(
            &["status", "--format", "json"],
            Preuve::Avec("\"isAuthenticated\": true"),
        ),
    },
    Recette {
        id: "goose",
        source: Source::Installeur {
            url: "https://github.com/aaif-goose/goose/releases/download/stable/download_cli.sh",
            outils: &["bash", "curl", "tar", "bzip2"],
            env: &[("CONFIGURE", "false")],
            version: Some("GOOSE_VERSION"),
            preuve: None,
        },
        voies: &[Voie {
            retour: Retour::Possible,
            ..voie("menu", &["configure"], Parcours::Menu)
        }],
        abonnement: Abonnement::SelonFournisseur,
        variables: &["GOOSE_PROVIDER", "GOOSE_MODEL"],
        statut: Statut::Reglage(".config/goose/config.yaml", "active_provider:"),
    },
    Recette {
        id: "kimi",
        source: Source::Installeur {
            url: "https://code.kimi.ai/kimi-code/install.sh",
            outils: OUTILS,
            // Sinon dans ~/.kimi-code/bin, où Binome ne cherche pas.
            env: &[
                ("KIMI_INSTALL_DIR", "~/.local"),
                ("KIMI_NO_MODIFY_PATH", "1"),
            ],
            version: Some("KIMI_VERSION"),
            preuve: None,
        },
        voies: &[Voie {
            retour: Retour::Aucun,
            ..voie(
                "kimi",
                &["login", "--region", "global"],
                Parcours::CodeSurLaPage,
            )
        }],
        abonnement: Abonnement::Permis,
        variables: &[],
        statut: Statut::Commande(
            &["provider", "list"],
            Preuve::Sans("No providers configured"),
        ),
    },
    Recette {
        id: "kilo",
        source: Source::Npm {
            paquet: "@kilocode/cli",
            node: (18, 0),
        },
        voies: &[Voie {
            retour: Retour::Aucun,
            ..voie("kilo", &["account", "login"], Parcours::CodeSurLaPage)
        }],
        abonnement: Abonnement::Permis,
        variables: &[],
        statut: Statut::Commande(&["account", "status"], Preuve::Code),
    },
    Recette {
        id: "devin",
        source: Source::Installeur {
            url: "https://cli.devin.ai/install.sh",
            outils: OUTILS,
            env: &[],
            version: None,
            // Il finit par ouvrir la connexion, impossible sans terminal.
            preuve: Some("Installed devin v"),
        },
        voies: &[voie(
            "devin",
            &["auth", "login", "--force-manual-token-flow"],
            Parcours::CodeAColler,
        )],
        abonnement: Abonnement::Permis,
        variables: &["WINDSURF_API_KEY"],
        statut: Statut::Commande(&["auth", "status"], Preuve::Sans("Not logged in")),
    },
    Recette {
        id: "grok",
        source: Source::Npm {
            paquet: "@xai-official/grok",
            node: (20, 0),
        },
        voies: &[voie(
            "xai",
            &["login", "--device-auth"],
            Parcours::CodeSurLaPage,
        )],
        abonnement: Abonnement::Permis,
        variables: &["XAI_API_KEY"],
        statut: Statut::Fichier(&[".grok/auth.json"]),
    },
    Recette {
        id: "gemini",
        source: Source::Npm {
            paquet: "@google/gemini-cli",
            node: (20, 0),
        },
        voies: &[Voie {
            env: &[("NO_BROWSER", "true")],
            ..voie("google", &[], Parcours::CodeAColler)
        }],
        abonnement: Abonnement::Refuse,
        variables: &["GEMINI_API_KEY"],
        statut: Statut::Fichier(&[
            ".gemini/oauth_creds.json",
            ".gemini/gemini-credentials.json",
        ]),
    },
];

pub fn recette(id: &str) -> Option<&'static Recette> {
    RECETTES.iter().find(|r| r.id == id)
}

impl Recette {
    /// La version qui sera installée ; `None` : la dernière, l'installeur
    /// officiel n'en laisse pas choisir d'autre.
    pub fn version(&self, choisies: &Choisies) -> Option<String> {
        let cle = match self.source {
            Source::Npm { paquet, .. } => paquet,
            Source::Installeur { version, .. } => version.map(|_| self.id)?,
        };
        let epinglee = EPINGLEES.iter().find(|(c, _)| *c == cle);
        Some(match epinglee {
            None => versions::version_de(cle, choisies),
            Some((_, v)) => choisies
                .get(cle)
                .and_then(|v| Version::lire(v))
                .map_or(v.to_string(), |v| v.to_string()),
        })
    }

    /// Où arrive la commande, dans le dossier personnel.
    fn dossier(&self) -> &'static str {
        match self.source {
            Source::Npm { .. } => ".npm-global/bin",
            Source::Installeur { .. } => ".local/bin",
        }
    }

    fn commandes(&self) -> &'static [&'static str] {
        catalog::agent(self.id).map_or(&[], |a| a.commands)
    }
}

/// Une installation réussie : la commande a répondu.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Installe {
    pub chemin: PathBuf,
    pub version: String,
    /// Une autre copie, trouvée avant celle-ci : c'est elle que Binome lancera.
    pub masquee_par: Option<PathBuf>,
}

/// Pourquoi une installation n'a pas abouti ; l'explication et le remède sont
/// dans [`textes::erreur`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    tag = "code",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Erreur {
    Inconnu,
    DejaEnCours,
    Annulee,
    DelaiDepasse {
        minutes: u64,
    },
    NodeAbsent {
        demande: String,
    },
    NodeTropVieux {
        trouve: String,
        demande: String,
    },
    OutilAbsent {
        outil: String,
    },
    PlusDePlace,
    Reseau,
    /// Un dossier du compte n'est pas à lui (souvent un ancien `sudo npm`).
    Droits,
    /// L'adresse a répondu autre chose qu'un script.
    PasUnInstalleur,
    Echec {
        sortie: Option<i32>,
    },
    /// L'installeur a dit oui, mais la commande n'est pas là.
    Introuvable {
        chemin: PathBuf,
    },
    /// La commande est là, mais ne donne pas sa version.
    Muette {
        chemin: PathBuf,
    },
}

impl std::fmt::Display for Erreur {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let t = textes::erreur(self);
        write!(f, "{} {}", t.quoi, t.remede)
    }
}

impl std::error::Error for Erreur {}

/// Installe les harness d'un compte. En garder un seul par compte : c'est lui
/// qui refuse deux installations du même harness à la fois.
pub struct Installateur {
    home: PathBuf,
    /// Où chercher npm, curl et les harness.
    dirs: Vec<PathBuf>,
    env: Vec<(String, String)>,
    delai: Duration,
    en_cours: Mutex<HashSet<&'static str>>,
}

/// Une variable à laisser passer jusqu'à l'installeur.
fn a_garder(nom: &str) -> bool {
    GARDEES.contains(&nom.to_ascii_uppercase().as_str())
}

/// Rend sa place à la fin, quelle qu'elle soit.
struct Place<'a>(&'a Mutex<HashSet<&'static str>>, &'static str);

impl Drop for Place<'_> {
    fn drop(&mut self) {
        self.0.lock().unwrap().remove(self.1);
    }
}

/// Ce qu'a dit une étape.
struct Sortie {
    code: Option<i32>,
    fin: String,
}

impl Sortie {
    fn reussie(&self, preuve: Option<&str>) -> Result<(), Erreur> {
        if self.code == Some(0) || preuve.is_some_and(|p| self.fin.contains(p)) {
            return Ok(());
        }
        Err(cause(self.code, &self.fin))
    }
}

impl Installateur {
    /// Pour le compte sous lequel tourne Binome, là où `agents` cherche ses
    /// harness ; `None` : il n'a pas de dossier personnel.
    pub fn du_compte(agents: &Agents) -> Option<Self> {
        Some(Self {
            home: agents.home()?,
            dirs: agents.search_dirs(),
            env: std::env::vars_os()
                .filter_map(|(nom, v)| Some((nom.into_string().ok()?, v.into_string().ok()?)))
                .filter(|(nom, _)| a_garder(nom))
                .collect(),
            delai: DELAI,
            en_cours: Mutex::default(),
        })
    }

    /// Installe un harness, ou le remplace par la version voulue. Chaque ligne
    /// écrite part dans `lignes`. `arret` à vrai, ou lâché, arrête tout ce qui a
    /// été lancé avant de rendre la main ; abandonner le futur aussi.
    pub async fn installer(
        &self,
        id: &str,
        choisies: &Choisies,
        lignes: UnboundedSender<String>,
        mut arret: watch::Receiver<bool>,
    ) -> Result<Installe, Erreur> {
        let r = recette(id).ok_or(Erreur::Inconnu)?;
        if !self.en_cours.lock().unwrap().insert(r.id) {
            return Err(Erreur::DejaEnCours);
        }
        let _place = Place(&self.en_cours, r.id);
        tokio::select! {
            biased;
            _ = arret.wait_for(|a| *a) => Err(Erreur::Annulee),
            fini = tokio::time::timeout(self.delai, self.derouler(r, choisies, &lignes)) => {
                let minutes = self.delai.as_secs() / 60;
                fini.unwrap_or(Err(Erreur::DelaiDepasse { minutes }))
            }
        }
    }

    async fn derouler(
        &self,
        r: &Recette,
        choisies: &Choisies,
        lignes: &UnboundedSender<String>,
    ) -> Result<Installe, Erreur> {
        // Privé (0700) ; un installeur écrit parfois là où il est lancé.
        let mut prive = tempfile::Builder::new();
        #[cfg(unix)]
        prive.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700));
        let prive = prive.tempdir().map_err(|e| cause(None, &e.to_string()))?;
        let dossier = prive.path();
        match r.source {
            Source::Npm { paquet, node } => {
                let npm = self.npm(node).await?;
                let version = r.version(choisies).unwrap_or_default();
                let args = [
                    "install".into(),
                    "--global".into(),
                    "--prefix".into(),
                    self.home.join(".npm-global").display().to_string(),
                    "--no-audit".into(),
                    "--no-fund".into(),
                    // npm 12 ne lance plus les scripts d'un paquet : sans elle,
                    // Claude Code s'installe sans son programme.
                    format!("--allow-scripts={paquet}"),
                    format!("{paquet}@{version}"),
                ];
                let commande = AcpCommand {
                    program: npm,
                    args: args.into(),
                    env: vec![],
                };
                self.lancer(&commande, dossier, lignes)
                    .await?
                    .reussie(None)?;
            }
            Source::Installeur {
                url,
                outils,
                env,
                version,
                preuve,
            } => {
                for outil in outils {
                    self.outil(outil)?;
                }
                let script = dossier.join("installeur.sh");
                let telecharger = AcpCommand {
                    program: self.outil("curl")?,
                    args: [
                        "--disable",
                        "--fail",
                        "--silent",
                        "--show-error",
                        "--location",
                        "--proto",
                        "=https",
                        "--proto-redir",
                        "=https",
                        "--max-filesize",
                        "1048576",
                        "--output",
                        &script.display().to_string(),
                        url,
                    ]
                    .map(String::from)
                    .into(),
                    env: vec![],
                };
                self.lancer(&telecharger, dossier, lignes)
                    .await?
                    .reussie(None)?;
                if !std::fs::read(&script).is_ok_and(|s| s.starts_with(b"#!")) {
                    return Err(Erreur::PasUnInstalleur);
                }
                let mut env = self.valeurs(env);
                env.extend(version.map(String::from).zip(r.version(choisies)));
                let commande = AcpCommand {
                    program: self.outil("bash")?,
                    args: vec![script.display().to_string()],
                    env,
                };
                self.lancer(&commande, dossier, lignes)
                    .await?
                    .reussie(preuve)?;
            }
        }
        self.verifier(r).await
    }

    fn outil(&self, nom: &str) -> Result<PathBuf, Erreur> {
        detect::find_command(nom, &self.dirs).ok_or(Erreur::OutilAbsent { outil: nom.into() })
    }

    /// npm, si le Node.js qui le fera tourner est assez récent.
    async fn npm(&self, (majeure, mineure): (u64, u64)) -> Result<PathBuf, Erreur> {
        let demande = format!("{majeure}.{mineure}");
        let absent = || Erreur::NodeAbsent {
            demande: demande.clone(),
        };
        let npm = self.outil("npm").map_err(|_| absent())?;
        let node = self.outil("node").map_err(|_| absent())?;
        let dite = detect::version_of(&node).await.unwrap_or_default();
        let trouvee = Version::trouver(&dite).ok_or_else(absent)?;
        let minimum = Version::lire(&format!("{demande}.0"));
        if minimum.is_some_and(|m| m.plus_recente_que(&trouvee)) {
            return Err(Erreur::NodeTropVieux {
                trouve: trouvee.to_string(),
                demande,
            });
        }
        Ok(npm)
    }

    /// Les variables d'une recette, `~/` remplacé.
    fn valeurs(&self, env: &[(&str, &str)]) -> Vec<(String, String)> {
        env.iter()
            .map(|(nom, valeur)| {
                let valeur = match valeur.strip_prefix("~/") {
                    Some(rel) => self.home.join(rel).display().to_string(),
                    None => valeur.to_string(),
                };
                (nom.to_string(), valeur)
            })
            .collect()
    }

    /// Lance une étape et suit sa sortie. À la fin, ou si le futur est
    /// abandonné, plus rien de ce qu'elle a lancé ne tourne.
    async fn lancer(
        &self,
        commande: &AcpCommand,
        dossier: &Path,
        lignes: &UnboundedSender<String>,
    ) -> Result<Sortie, Erreur> {
        let illisible = |e: std::io::Error| cause(None, &e.to_string());
        let mut c = Command::new(&commande.program);
        c.args(&commande.args)
            .current_dir(dossier)
            .env_clear()
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .env("HOME", &self.home)
            // ~/.local/bin en est : aucun installeur ne touche donc à ~/.bashrc,
            // sauf celui d'Antigravity, qui l'ajoute au PATH quoi qu'il arrive.
            .env("PATH", std::env::join_paths(&self.dirs).unwrap_or_default())
            .env("LC_ALL", "C.UTF-8")
            .env(MARQUE, dossier)
            .envs(commande.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        c.process_group(0);
        let mut enfant = detect::spawn(&mut c).await.map_err(illisible)?;
        let lances = Lances {
            marque: dossier.display().to_string(),
            groupe: enfant.id(),
        };
        let fin = Arc::new(Mutex::new(VecDeque::new()));
        let dit = suivre(enfant.stdout.take(), lignes.clone(), fin.clone());
        let crie = suivre(enfant.stderr.take(), lignes.clone(), fin.clone());
        let attendre = async {
            let etat = enfant.wait().await;
            // Un oublié garderait la sortie ouverte.
            drop(lances);
            etat
        };
        let (etat, (), ()) = tokio::join!(attendre, dit, crie);
        let fin = Vec::from(std::mem::take(&mut *fin.lock().unwrap())).join("\n");
        Ok(Sortie {
            code: etat.map_err(illisible)?.code(),
            fin,
        })
    }

    /// La commande est-elle là, et répond-elle ?
    async fn verifier(&self, r: &Recette) -> Result<Installe, Erreur> {
        let ici = [self.home.join(r.dossier())];
        let chemin = trouver(r, &ici).ok_or_else(|| self.introuvable(r))?;
        // `GitHub Copilot CLI 1.0.129.`
        let version = detect::version_of(&chemin)
            .await
            .and_then(|v| Version::trouver(v.trim_end_matches('.')));
        let Some(version) = version else {
            return Err(Erreur::Muette { chemin });
        };
        Ok(Installe {
            masquee_par: trouver(r, &self.dirs).filter(|c| *c != chemin),
            version: version.to_string(),
            chemin,
        })
    }

    fn introuvable(&self, r: &Recette) -> Erreur {
        let nom = r.commandes().first().copied().unwrap_or_default();
        Erreur::Introuvable {
            chemin: self.home.join(r.dossier()).join(nom),
        }
    }

    /// La commande de ce harness, s'il est installé. Ne lance rien.
    pub fn commande(&self, id: &str) -> Option<PathBuf> {
        trouver(recette(id)?, &self.dirs)
    }

    /// La commande à ouvrir dans un terminal pour se connecter par cette voie.
    pub fn connexion(&self, id: &str, voie: &str) -> Result<AcpCommand, Erreur> {
        let r = recette(id).ok_or(Erreur::Inconnu)?;
        let v = r.voies.iter().find(|v| v.id == voie);
        let v = v.ok_or(Erreur::Inconnu)?;
        Ok(AcpCommand {
            program: trouver(r, &self.dirs).ok_or_else(|| self.introuvable(r))?,
            args: v.args.iter().map(|a| a.to_string()).collect(),
            env: self.valeurs(v.env),
        })
    }

    /// Ce harness est-il connecté ? Ne consomme rien, et ne rend ni ne note
    /// jamais ce que la commande a dit.
    pub async fn etat(&self, id: &str) -> EtatConnexion {
        if let Some(e) = self.etat_sans_lancer(id) {
            return e;
        }
        let commande = recette(id).zip(self.commande(id));
        let connecte = match commande.map(|(r, programme)| (r.statut, programme)) {
            Some((Statut::Commande(args, preuve), p)) => self.demander(&p, args, preuve).await,
            _ => None,
        };
        connecte.map_or(EtatConnexion::Inconnu, EtatConnexion::de)
    }

    /// Le même, d'après les seuls fichiers du harness ; `None` : il faudrait
    /// lancer sa commande, ou il n'est pas installé.
    pub fn etat_sans_lancer(&self, id: &str) -> Option<EtatConnexion> {
        self.commande(id)?;
        let connecte = match recette(id)?.statut {
            Statut::Commande(..) | Statut::ParAcp => return None,
            Statut::Fichier(fichiers) => fichiers.iter().any(|f| {
                let vu = std::fs::metadata(self.home.join(f));
                vu.is_ok_and(|m| m.is_file() && m.len() >= COMPTES_MIN)
            }),
            Statut::Reglage(fichier, debut) => {
                let texte = std::fs::read_to_string(self.home.join(fichier)).unwrap_or_default();
                let mut valeurs = texte.lines().filter_map(|l| l.strip_prefix(debut));
                valeurs.any(|v| !v.trim().is_empty())
            }
        };
        Some(EtatConnexion::de(connecte))
    }

    async fn demander(&self, programme: &Path, args: &[&str], preuve: Preuve) -> Option<bool> {
        let mut c = Command::new(programme);
        c.args(args)
            .current_dir(&self.home)
            .env("HOME", &self.home)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let enfant = detect::spawn(&mut c).await.ok()?;
        let vu = tokio::time::timeout(DELAI_ETAT, enfant.wait_with_output()).await;
        let vu = vu.ok()?.ok()?;
        let dit = |texte: &str| {
            [&vu.stdout, &vu.stderr]
                .iter()
                .any(|s| String::from_utf8_lossy(s).contains(texte))
        };
        match (preuve, vu.status.code()?) {
            (Preuve::Code, code) => Some(code == 0),
            (Preuve::Avec(texte), 0) => Some(dit(texte)),
            (Preuve::Sans(texte), 0) => Some(!dit(texte)),
            _ => None,
        }
    }
}

fn trouver(r: &Recette, dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut noms = r.commandes().iter();
    noms.find_map(|c| detect::find_command(c, dirs))
}

/// Passe chaque ligne d'une sortie, et en garde la fin.
async fn suivre(
    flux: Option<impl AsyncRead + Unpin>,
    lignes: UnboundedSender<String>,
    fin: Arc<Mutex<VecDeque<String>>>,
) {
    let Some(flux) = flux else { return };
    let mut lecteur = BufReader::new(flux);
    loop {
        let mut brute = Vec::new();
        let lu = (&mut lecteur)
            .take(LIGNE_MAX)
            .read_until(b'\n', &mut brute)
            .await;
        if !lu.is_ok_and(|n| n > 0) {
            return;
        }
        let ligne = propre(&brute);
        if ligne.is_empty() {
            continue;
        }
        let mut fin = fin.lock().unwrap();
        fin.push_back(ligne.clone());
        if fin.len() > FIN {
            fin.pop_front();
        }
        // Plus personne n'écoute : l'installation continue.
        let _ = lignes.send(ligne);
    }
}

/// La ligne telle qu'un terminal la montrerait : sans couleurs, et une barre de
/// progression dans son dernier état.
fn propre(brute: &[u8]) -> String {
    let texte = String::from_utf8_lossy(brute);
    let visible = texte.trim_end().rsplit('\r').next().unwrap_or_default();
    let mut net = String::new();
    let mut signes = visible.chars();
    while let Some(c) = signes.next() {
        match c {
            '\x1b' if signes.next() == Some('[') => {
                signes.find(|c| ('@'..='~').contains(c));
            }
            '\t' => net.push(' '),
            c if !c.is_control() => net.push(c),
            _ => {}
        }
    }
    net.trim_end().into()
}

/// Ce qui a raté, d'après les derniers mots de l'installeur.
fn cause(sortie: Option<i32>, texte: &str) -> Erreur {
    let dit = |mots: &[&str]| mots.iter().any(|m| texte.contains(m));
    if dit(&["ENOSPC", "No space left", "EDQUOT", "quota exceeded"]) {
        Erreur::PlusDePlace
    } else if dit(&[
        "ENOTFOUND",
        "EAI_AGAIN",
        "ECONNREFUSED",
        "ECONNRESET",
        "ETIMEDOUT",
        "curl: (",
        "Download failed",
        "Failed to download",
    ]) {
        Erreur::Reseau
    } else if dit(&["EACCES", "Permission denied"]) {
        Erreur::Droits
    } else {
        Erreur::Echec { sortie }
    }
}

/// Tout ce qu'une étape a lancé ; lâché, il l'arrête.
struct Lances {
    marque: String,
    groupe: Option<u32>,
}

impl Drop for Lances {
    fn drop(&mut self) {
        // Un processus peut en lancer un autre pendant qu'on les compte.
        for _ in 0..50 {
            let siens = self.vivants();
            if siens.is_empty() {
                return;
            }
            // Le `kill` du shell : cette crate n'a pas d'appels système.
            let _ = std::process::Command::new("/bin/sh")
                .args(["-c", "kill -s KILL -- \"$@\"", "sh"])
                .args(siens)
                .stderr(Stdio::null())
                .status();
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Lances {
    /// Les processus de son groupe, et ceux qui portent sa marque. Rangés, sans
    /// comparaison : une faute d'un signe (`!=`) arrêterait tout le serveur.
    fn vivants(&self) -> Vec<String> {
        let mut par_groupe: HashMap<u32, Vec<String>> = HashMap::new();
        let mut par_marque: HashMap<String, Vec<String>> = HashMap::new();
        for p in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
            let Ok(pid) = p.file_name().into_string() else {
                continue;
            };
            let stat = std::fs::read_to_string(p.path().join("stat")).unwrap_or_default();
            if let Some(groupe) = groupe_de(&stat) {
                par_groupe.entry(groupe).or_default().push(pid.clone());
            }
            let env = std::fs::read(p.path().join("environ")).unwrap_or_default();
            if let Some(marque) = marque_de(&env) {
                par_marque.entry(marque).or_default().push(pid);
            }
        }
        let siens = self.groupe.and_then(|g| par_groupe.remove(&g));
        let marques = par_marque.remove(&self.marque);
        siens.into_iter().chain(marques).flatten().collect()
    }
}

/// Le groupe d'un processus encore en vie, d'après son `/proc/<pid>/stat`. Son
/// nom, entre parenthèses, peut contenir n'importe quoi.
fn groupe_de(stat: &str) -> Option<u32> {
    let (_, suite) = stat.rsplit_once(')')?;
    match *suite.split_whitespace().collect::<Vec<_>>() {
        // Fini : il attend seulement que son parent le lise.
        ["Z", ..] => None,
        [_, _, groupe, ..] => groupe.parse().ok(),
        _ => None,
    }
}

/// La marque que porte un `/proc/<pid>/environ`.
fn marque_de(env: &[u8]) -> Option<String> {
    let env = String::from_utf8_lossy(env);
    let mut valeurs = env.split('\0').filter_map(|v| v.strip_prefix(MARQUE));
    Some(valeurs.next()?.strip_prefix('=')?.into())
}

/// Tout ce que l'humain lit. À traduire : une langue de plus est une autre
/// version de ces fonctions, les clés étant les variantes et les identifiants.
pub mod textes {
    use super::{Abonnement, Erreur, Parcours, Retour};

    pub struct Texte {
        pub quoi: String,
        pub remede: String,
    }

    pub fn erreur(e: &Erreur) -> Texte {
        let (quoi, remede): (String, String) = match e {
            Erreur::Inconnu => (
                binome_langue::tr!("Ce harness, ou cette façon de se connecter, n'existe pas.").into(),
                binome_langue::tr!("Le choisir dans la liste.").into(),
            ),
            Erreur::DejaEnCours => (
                binome_langue::tr!("Ce harness est déjà en cours d'installation.").into(),
                binome_langue::tr!("Attendre la fin, ou l'annuler.").into(),
            ),
            Erreur::Annulee => (
                binome_langue::tr!("Installation annulée : tout ce qu'elle avait lancé est arrêté.").into(),
                binome_langue::tr!("Relancer l'installation quand tu veux.").into(),
            ),
            Erreur::DelaiDepasse { minutes } => (
                binome_langue::tr!("L'installation n'a pas fini en {minutes} minutes."),
                binome_langue::tr!("Vérifier la connexion du serveur, puis relancer.").into(),
            ),
            Erreur::NodeAbsent { demande } => (
                binome_langue::tr!("Node.js et npm sont introuvables sur le serveur.").into(),
                binome_langue::tr!("Installer Node.js {demande} ou plus récent (nodejs.org), puis relancer."),
            ),
            Erreur::NodeTropVieux { trouve, demande } => (
                binome_langue::tr!("Node.js {trouve} est trop vieux pour ce harness."),
                binome_langue::tr!("Installer Node.js {demande} ou plus récent (nodejs.org), puis relancer."),
            ),
            Erreur::OutilAbsent { outil } => (
                binome_langue::tr!("La commande « {outil} » manque sur le serveur."),
                binome_langue::tr!("Installer le paquet « {outil} » du système, puis relancer."),
            ),
            Erreur::PlusDePlace => (
                binome_langue::tr!("Il n'y a plus de place sur le disque du serveur.").into(),
                binome_langue::tr!("Libérer au moins 1 Go (Réglages, Entretien), puis relancer.").into(),
            ),
            Erreur::Reseau => (
                binome_langue::tr!("Le téléchargement a échoué.").into(),
                binome_langue::tr!("Vérifier que le serveur sort en HTTPS (pare-feu, HTTPS_PROXY si un proxy est \
                 obligatoire), puis relancer.")
                    .into(),
            ),
            Erreur::Droits => (
                binome_langue::tr!("Un dossier du compte du serveur ne lui appartient pas.").into(),
                binome_langue::tr!("Rendre ~/.npm, ~/.npm-global et ~/.local à ce compte (souvent créés par un \
                 ancien « sudo npm »), sans installer en root, puis relancer.")
                    .into(),
            ),
            Erreur::PasUnInstalleur => (
                binome_langue::tr!("L'adresse de l'installeur a répondu autre chose qu'un script ; rien n'a été \
                 lancé.")
                    .into(),
                binome_langue::tr!("Réessayer plus tard ; si cela dure, l'éditeur a changé d'adresse : mettre \
                 Binome à jour.")
                    .into(),
            ),
            Erreur::Echec { sortie } => (
                match sortie {
                    Some(code) => binome_langue::tr!("L'installeur a échoué (code {code})."),
                    None => binome_langue::tr!("L'installeur a été arrêté par un signal.").into(),
                },
                binome_langue::tr!("Lire les dernières lignes de sa sortie, puis relancer.").into(),
            ),
            Erreur::Introuvable { chemin } => (
                binome_langue::tr!(
                    "La commande n'est pas là où elle devrait : {}.",
                    chemin.display()
                ),
                binome_langue::tr!("Lancer l'installation ; si elle vient de finir, lire sa sortie.").into(),
            ),
            Erreur::Muette { chemin } => (
                binome_langue::tr!(
                    "{} est installé, mais ne donne pas sa version.",
                    chemin.display()
                ),
                binome_langue::tr!("La lancer dans un terminal avec --version ; vérifier que node est dans le PATH \
                 du service de Binome.")
                    .into(),
            ),
        };
        Texte { quoi, remede }
    }

    pub fn parcours(p: Parcours) -> &'static str {
        match p {
            Parcours::CodeSurLaPage => {
                binome_langue::tr!(
                    "Le terminal montre une adresse et un code. Ouvrir l'adresse sur ton téléphone, \
                 se connecter, puis y taper le code. Le terminal continue seul."
                )
            }
            Parcours::CodeAColler => {
                binome_langue::tr!(
                    "Le terminal montre une adresse. L'ouvrir sur ton téléphone, se connecter, puis \
                 copier le code que donne la page et le coller dans le terminal."
                )
            }
            Parcours::Lien => {
                binome_langue::tr!(
                    "Le terminal montre une adresse. L'ouvrir sur ton téléphone, se connecter et \
                 accepter. Rien à recopier."
                )
            }
            Parcours::Menu => {
                binome_langue::tr!(
                    "Le terminal montre un menu. Choisir le fournisseur, puis suivre ce qu'il demande : \
                 un compte à ouvrir sur ton téléphone, ou une clé d'API à coller."
                )
            }
        }
    }

    pub fn retour(r: Retour) -> &'static str {
        match r {
            Retour::Aucun => binome_langue::tr!(
                "Rien ne revient vers le serveur : n'importe quel appareil convient."
            ),
            Retour::Evite => {
                binome_langue::tr!(
                    "La connexion habituelle revient sur localhost ; cette commande l'évite : \
                 n'importe quel appareil convient."
                )
            }
            Retour::Possible => {
                binome_langue::tr!(
                    "Certains fournisseurs reviennent sur localhost : choisir alors une clé d'API, ou \
                 ouvrir d'abord « ssh -L port:localhost:port serveur » depuis le PC."
                )
            }
        }
    }

    pub fn abonnement(a: Abonnement) -> &'static str {
        match a {
            Abonnement::Permis => binome_langue::tr!("Un abonnement à ce service s'emploie ainsi."),
            Abonnement::Refuse => {
                binome_langue::tr!(
                    "Aucun abonnement personnel n'y marche : une clé d'API payante, ou la licence \
                 d'une entreprise."
                )
            }
            Abonnement::SelonFournisseur => {
                binome_langue::tr!(
                    "Selon le fournisseur choisi : lire ses conditions avant d'employer un abonnement."
                )
            }
        }
    }

    /// Le nom d'une façon de se connecter, dans un choix.
    pub fn voie(id: &str, voie: &str) -> &'static str {
        match (id, voie) {
            ("claude-code", "abonnement") => binome_langue::tr!("Abonnement Claude"),
            ("claude-code", "console") => {
                binome_langue::tr!("Console Anthropic, facturée à l'usage")
            }
            (_, "chatgpt") => binome_langue::tr!("Compte ChatGPT"),
            (_, "copilot" | "github") => binome_langue::tr!("Compte GitHub"),
            ("gemini", _) => binome_langue::tr!("Clé d'API payante ou licence d'entreprise"),
            (_, "google") => binome_langue::tr!("Compte Google"),
            ("qwen-code", _) => binome_langue::tr!("Compte Qwen ou clé d'API"),
            ("goose", _) => binome_langue::tr!("Clé d'API d'un fournisseur"),
            (_, "menu") => binome_langue::tr!("Autre fournisseur, à choisir dans un menu"),
            ("cursor", _) => binome_langue::tr!("Compte Cursor"),
            ("kimi", _) => binome_langue::tr!("Compte Kimi"),
            ("kilo", _) => binome_langue::tr!("Compte Kilo"),
            ("devin", _) => binome_langue::tr!("Compte Devin"),
            ("grok", _) => binome_langue::tr!("Compte xAI"),
            _ => binome_langue::tr!("Compte"),
        }
    }

    /// Ce qu'il faut savoir avant même d'installer ce harness.
    pub fn avis(id: &str) -> Option<&'static str> {
        (id == "gemini").then_some(binome_langue::tr!(
            "Ne marche plus avec un compte Google personnel depuis le 18 juin 2026 : prends \
             Antigravity, ou une clé d'API payante."
        ))
    }

    /// Ce qu'il faut savoir en plus pour ce harness.
    pub fn note(id: &str) -> Option<&'static str> {
        Some(match id {
            "claude-code" => {
                binome_langue::tr!(
                    "Pour toi seul : connecte-toi toi-même, avec ton propre compte. Si d'autres personnes \
                 emploient ce Binome, il leur faut une clé d'API, pas ton abonnement."
                )
            }
            "codex" => {
                binome_langue::tr!(
                    "Autoriser d'abord la connexion par code dans les réglages de sécurité de ChatGPT \
                 (ou par l'administrateur de l'espace de travail)."
                )
            }
            "qwen-code" => {
                binome_langue::tr!(
                    "Choisir « Qwen Account with Subscription », ou un autre fournisseur et sa clé. \
                 Quitter ensuite avec /quit."
                )
            }
            "antigravity" => {
                binome_langue::tr!(
                    "Si agy range déjà ton compte dans le trousseau du PC, un agent en conteneur ne le \
                 voit pas : connecte-toi une fois ici."
                )
            }
            "gemini" => {
                binome_langue::tr!(
                    "Choisir « Use Gemini API Key » ; « Sign in with Google » ne sert plus qu'à une \
                 licence d'entreprise. Quitter ensuite avec /quit."
                )
            }
            "pi" => {
                binome_langue::tr!(
                    "Pour Copilot, laisser vide le domaine GitHub Enterprise (Entrée). Dans le menu, \
                 taper /login."
                )
            }
            "copilot" => {
                binome_langue::tr!(
                    "Sans trousseau de bureau, il demande s'il peut garder le jeton en clair dans \
                 ~/.copilot : sans un oui, la connexion n'est pas gardée."
                )
            }
            "goose" => {
                binome_langue::tr!(
                    "Choisir « Manual Configuration » (« Configure Providers » les fois suivantes), puis \
                 le fournisseur et sa clé : les autres \
                 choix reviennent sur localhost."
                )
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
#[cfg(target_os = "linux")]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    /// Un compte jetable, et un dossier de fausses commandes.
    struct Compte {
        home: tempfile::TempDir,
        bin: tempfile::TempDir,
        i: Installateur,
    }

    impl Compte {
        /// Node 22.19, un faux npm et un faux curl qui échouent.
        fn new() -> Self {
            let home = tempfile::tempdir().unwrap();
            let bin = tempfile::tempdir().unwrap();
            let mut dirs = vec![bin.path().to_path_buf()];
            dirs.extend(detect::search_dirs_in(None, Some(home.path().into())));
            dirs.push("/bin".into());
            let i = Installateur {
                home: home.path().into(),
                dirs,
                env: vec![("HTTPS_PROXY".into(), "http://proxy:1".into())],
                delai: Duration::from_secs(20),
                en_cours: Mutex::default(),
            };
            let c = Self { home, bin, i };
            c.commande("node", "echo v22.19.0");
            c.commande("npm", "exit 9");
            c.commande("curl", "exit 9");
            c
        }

        fn commande(&self, nom: &str, script: &str) {
            executable(&self.bin.path().join(nom), script);
        }

        /// Un faux curl qui « télécharge » ce script.
        fn installeur(&self, script: &str) {
            let source = self.bin.path().join("source");
            std::fs::write(&source, script).unwrap();
            self.commande(
                "curl",
                &format!(
                    "echo \"$*\" > \"{}/appel-curl\"\n\
                     while [ \"$1\" != --output ]; do shift; done\ncp \"{}\" \"$2\"",
                    self.bin.path().display(),
                    source.display()
                ),
            );
        }

        fn lu(&self, rel: &str) -> String {
            std::fs::read_to_string(self.home.path().join(rel)).unwrap()
        }

        fn pose(&self, rel: &str, texte: &str) {
            let f = self.home.path().join(rel);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, texte).unwrap();
        }

        async fn installer(&self, id: &str) -> (Result<Installe, Erreur>, Vec<String>) {
            let (tx, rx) = unbounded_channel();
            let (_garde, arret) = watch::channel(false);
            let r = self.i.installer(id, &Choisies::new(), tx, arret).await;
            (r, lignes(rx))
        }

        async fn erreur(&self, id: &str) -> Erreur {
            self.installer(id).await.0.unwrap_err()
        }
    }

    fn lignes(mut rx: UnboundedReceiver<String>) -> Vec<String> {
        std::iter::from_fn(|| rx.try_recv().ok()).collect()
    }

    async fn premiere(rx: &mut UnboundedReceiver<String>) -> String {
        let ligne = tokio::time::timeout(Duration::from_secs(10), rx.recv()).await;
        ligne.expect("rien n'est suivi").unwrap()
    }

    fn executable(chemin: &Path, script: &str) {
        std::fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        std::fs::write(chemin, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(chemin, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Un script qui dépose une commande donnant cette version.
    fn deposer(rel: &str, version: &str) -> String {
        format!(
            "mkdir -p \"$HOME/$(dirname {rel})\"\n\
             printf '#!/bin/sh\\necho \"{version}\"\\n' > \"$HOME/{rel}\"\n\
             chmod +x \"$HOME/{rel}\""
        )
    }

    fn vivant(pid: &str) -> bool {
        std::fs::read_to_string(format!("/proc/{}/stat", pid.trim()))
            .is_ok_and(|s| !s.contains(") Z "))
    }

    #[test]
    fn every_harness_of_the_catalogue_has_its_recipe() {
        let ids: Vec<_> = catalog::CATALOG.iter().map(|a| a.id).collect();
        assert_eq!(RECETTES.iter().map(|r| r.id).collect::<Vec<_>>(), ids);
        let dirs = detect::search_dirs_in(None, Some("/h".into()));
        for r in RECETTES {
            assert_eq!(recette(r.id).unwrap().id, r.id);
            assert!(!r.commandes().is_empty(), "{}", r.id);
            assert!(dirs.contains(&Path::new("/h").join(r.dossier())));
            let voies: HashSet<_> = r.voies.iter().map(|v| v.id).collect();
            assert!(!voies.is_empty() && voies.len() == r.voies.len());
            if let Source::Installeur { url, outils, .. } = r.source {
                assert!(url.starts_with("https://"), "{url}");
                assert!(outils.contains(&"bash") && outils.contains(&"curl"));
            }
        }
        assert!(recette("inconnu").is_none());
    }

    /// Les commandes essayées pour de vrai (`docs/harness-serveur.md` § 2).
    #[test]
    fn every_way_to_connect_is_the_one_that_was_tried() {
        use Retour::*;
        let mut vues = vec![];
        for r in RECETTES {
            for v in r.voies {
                let env: String = v.env.iter().map(|(n, x)| format!("{n}={x} ")).collect();
                let args = v.args.join(" ");
                vues.push((r.id, v.id, format!("{env}{args}"), v.retour));
            }
        }
        let methode = "auth login --provider openai --method ChatGPT Pro/Plus (headless)";
        let attendues = [
            ("claude-code", "abonnement", "auth login", Evite),
            ("claude-code", "console", "auth login --console", Evite),
            ("codex", "chatgpt", "login --device-auth", Evite),
            (
                "pi",
                "chatgpt",
                "auth login openai-codex --no-browser",
                Evite,
            ),
            (
                "pi",
                "copilot",
                "auth login github-copilot --no-browser",
                Evite,
            ),
            ("pi", "menu", "", Possible),
            ("opencode", "chatgpt", methode, Evite),
            ("opencode", "menu", "auth login", Possible),
            ("qwen-code", "menu", "", Aucun),
            (
                "antigravity",
                "google",
                "SSH_CONNECTION=binome login --no-browser",
                Evite,
            ),
            ("copilot", "github", "login --device-code", Evite),
            ("cursor", "cursor", "NO_OPEN_BROWSER=1 login", Aucun),
            ("goose", "menu", "configure", Possible),
            ("kimi", "kimi", "login --region global", Aucun),
            ("kilo", "kilo", "account login", Aucun),
            (
                "devin",
                "devin",
                "auth login --force-manual-token-flow",
                Evite,
            ),
            ("grok", "xai", "login --device-auth", Evite),
            ("gemini", "google", "NO_BROWSER=true ", Evite),
        ];
        assert_eq!(vues, attendues.map(|(h, v, c, r)| (h, v, c.to_string(), r)));
    }

    #[test]
    fn versions_are_pinned_wherever_the_installer_allows_it() {
        let aucune = Choisies::new();
        let v = |id: &str, c: &Choisies| recette(id).unwrap().version(c);
        assert_eq!(
            v("codex", &aucune).as_deref(),
            versions::origine("@openai/codex")
        );
        assert_eq!(v("pi", &aucune).unwrap(), "1.12.0");
        assert_eq!(v("goose", &aucune).unwrap(), "1.64.0");
        assert_eq!(v("cursor", &aucune), None);
        assert_eq!(v("devin", &aucune), None);
        assert_eq!(v("antigravity", &aucune), None);
        let choix = |v: &str| {
            ["@openai/codex", "@github/copilot", "kimi"]
                .map(|p| (p.to_string(), v.to_string()))
                .into()
        };
        for id in ["codex", "copilot", "kimi"] {
            assert_eq!(v(id, &choix("9.8.7")).unwrap(), "9.8.7");
            assert_eq!(v(id, &choix("latest; rm")), v(id, &aucune));
        }
        for (cle, version) in EPINGLEES {
            assert_eq!(versions::origine(cle), None, "{cle} : épinglé deux fois");
            assert!(Version::lire(version).is_some_and(|v| v.finale()));
        }
        for r in RECETTES {
            assert_ne!(r.version(&aucune).as_deref(), Some("latest"), "{}", r.id);
        }
    }

    #[test]
    fn recipes_are_told_to_the_screen_in_camel_case() {
        let vu = serde_json::to_value(recette("goose").unwrap()).unwrap();
        assert_eq!(
            vu,
            serde_json::json!({
                "id": "goose",
                "source": {
                    "sorte": "installeur",
                    "url": "https://github.com/aaif-goose/goose/releases/download/stable/download_cli.sh",
                    "outils": ["bash", "curl", "tar", "bzip2"],
                },
                "voies": [{
                    "id": "menu", "args": ["configure"], "parcours": "menu", "retour": "possible",
                }],
                "abonnement": "selonFournisseur",
                "variables": ["GOOSE_PROVIDER", "GOOSE_MODEL"],
            })
        );
        let e = Erreur::NodeTropVieux {
            trouve: "18.0.0".into(),
            demande: "22.19".into(),
        };
        assert_eq!(
            serde_json::to_value(e).unwrap(),
            serde_json::json!({ "code": "nodeTropVieux", "trouve": "18.0.0", "demande": "22.19" })
        );
    }

    #[tokio::test]
    async fn npm_installs_the_pinned_version_in_the_account() {
        let c = Compte::new();
        let depot = deposer(".npm-global/bin/claude", "2.1.358 (Claude Code)");
        c.commande(
            "npm",
            &format!(
                "echo \"$*\"; env > \"$HOME/env\"; pwd > \"$HOME/ici\"; echo gêne >&2\n{depot}"
            ),
        );
        let (r, vues) = c.installer("claude-code").await;
        assert_eq!(
            r.unwrap(),
            Installe {
                chemin: c.home.path().join(".npm-global/bin/claude"),
                version: "2.1.358".into(),
                masquee_par: None,
            }
        );
        let prefixe = c.home.path().join(".npm-global");
        let version = versions::exact("@anthropic-ai/claude-code", &Choisies::new());
        let attendu = format!(
            "install --global --prefix {} --no-audit --no-fund \
             --allow-scripts=@anthropic-ai/claude-code {version}",
            prefixe.display()
        );
        assert!(vues.contains(&attendu), "{vues:?}");
        assert!(vues.contains(&"gêne".to_string()));
        let env = c.lu("env");
        assert!(env.contains("HTTPS_PROXY=http://proxy:1\n"));
        assert!(env.contains(&format!("HOME={}\n", c.home.path().display())));
        assert!(env.contains(&format!("PATH={}:", c.bin.path().display())));
        assert!(!env.contains("CARGO"), "rien d'autre du serveur : {env}");
        assert!(!Path::new(c.lu("ici").trim()).exists(), "dossier retiré");
    }

    #[tokio::test]
    async fn an_official_installer_is_downloaded_then_run() {
        let c = Compte::new();
        c.installeur(&format!(
            "#!/bin/sh\necho \"$KIMI_VERSION $KIMI_INSTALL_DIR $KIMI_NO_MODIFY_PATH\"\n\
             stat -c %a \"$(dirname \"$0\")\"\n{}",
            deposer(".local/bin/kimi", "2.11.1")
        ));
        let (r, vues) = c.installer("kimi").await;
        assert_eq!(r.unwrap().version, "2.11.1");
        let local = c.home.path().join(".local");
        assert_eq!(
            vues,
            [format!("2.11.1 {} 1", local.display()), "700".into()]
        );
        let appel = std::fs::read_to_string(c.bin.path().join("appel-curl")).unwrap();
        assert!(appel.starts_with(
            "--disable --fail --silent --show-error --location --proto =https --proto-redir =https"
        ));
        assert!(
            appel
                .trim_end()
                .ends_with(" https://code.kimi.ai/kimi-code/install.sh")
        );
    }

    #[tokio::test]
    async fn a_page_instead_of_a_script_is_not_run() {
        let c = Compte::new();
        c.installeur("<html>touch \"$HOME/lance\"");
        assert_eq!(c.erreur("cursor").await, Erreur::PasUnInstalleur);
        c.commande("curl", "true");
        assert_eq!(c.erreur("cursor").await, Erreur::PasUnInstalleur);
        c.commande(
            "curl",
            "echo 'curl: (6) Could not resolve host: x' >&2; exit 6",
        );
        assert_eq!(c.erreur("cursor").await, Erreur::Reseau);
    }

    #[tokio::test]
    async fn an_installer_may_fail_once_the_command_is_in_place() {
        let c = Compte::new();
        let depot = deposer(".local/bin/devin", "devin 3000.18.13 (ff41)");
        let dit = "printf '\\033[0;32mok\\033[0m Installed devin v3000.18.13\\n'";
        c.installeur(&format!("#!/bin/sh\n{depot}\n{dit}\nexit 1"));
        assert_eq!(c.installer("devin").await.0.unwrap().version, "3000.18.13");
        // Une vieille copie qui répond ne cache pas un échec.
        c.installeur("#!/bin/sh\nexit 1");
        assert_eq!(c.erreur("devin").await, Erreur::Echec { sortie: Some(1) });
    }

    #[tokio::test]
    async fn the_command_must_really_answer() {
        let c = Compte::new();
        c.commande("npm", "true");
        let chemin = c.home.path().join(".npm-global/bin/codex");
        let introuvable = Erreur::Introuvable {
            chemin: chemin.clone(),
        };
        assert_eq!(c.erreur("codex").await, introuvable);
        c.commande(
            "npm",
            &deposer(
                ".npm-global/bin/codex",
                "env: node: No such file or directory",
            ),
        );
        assert_eq!(c.erreur("codex").await, Erreur::Muette { chemin });
        c.commande(
            "npm",
            &deposer(".npm-global/bin/copilot", "GitHub Copilot CLI 1.0.129."),
        );
        assert_eq!(c.installer("copilot").await.0.unwrap().version, "1.0.129");
    }

    #[tokio::test]
    async fn an_older_copy_found_first_is_told() {
        let c = Compte::new();
        c.commande("codex", "echo 0.1.0");
        c.commande(
            "npm",
            &deposer(".npm-global/bin/codex", "codex-cli 0.180.0"),
        );
        let r = c.installer("codex").await.0.unwrap();
        assert_eq!(r.version, "0.180.0");
        assert_eq!(r.masquee_par, Some(c.bin.path().join("codex")));
    }

    #[tokio::test]
    async fn node_is_checked_before_anything_runs() {
        let mut c = Compte::new();
        let trop_vieux = |trouve: &str| Erreur::NodeTropVieux {
            trouve: trouve.into(),
            demande: "22.19".into(),
        };
        c.commande("npm", &deposer(".npm-global/bin/pi", "1.12.0"));
        for vieux in ["22.18.9", "21.99.0"] {
            c.commande("node", &format!("echo v{vieux}"));
            assert_eq!(c.erreur("pi").await, trop_vieux(vieux));
        }
        for bon in ["22.19.0", "24.0.0"] {
            c.commande("node", &format!("echo v{bon}"));
            assert_eq!(c.installer("pi").await.0.unwrap().version, "1.12.0");
        }
        let absent = Erreur::NodeAbsent {
            demande: "22.19".into(),
        };
        c.commande("node", "echo rien");
        assert_eq!(c.erreur("pi").await, absent);
        c.i.dirs = vec![c.bin.path().into()];
        for nom in ["node", "npm"] {
            c.commande("node", "echo v22.19.0");
            std::fs::remove_file(c.bin.path().join(nom)).unwrap();
            assert_eq!(c.erreur("pi").await, absent, "sans {nom}");
        }
    }

    #[tokio::test]
    async fn a_missing_tool_is_named() {
        let mut c = Compte::new();
        c.i.dirs = vec![c.bin.path().into()];
        for outil in ["bash", "tar"] {
            c.commande(outil, "true");
        }
        let outil = "bzip2".to_string();
        assert_eq!(c.erreur("goose").await, Erreur::OutilAbsent { outil });
    }

    #[test]
    fn a_failure_is_told_by_what_the_installer_wrote() {
        for (texte, attendu) in [
            ("npm error code ENOSPC", Erreur::PlusDePlace),
            ("tar: write: No space left on device", Erreur::PlusDePlace),
            ("EDQUOT", Erreur::PlusDePlace),
            ("Disk quota exceeded", Erreur::PlusDePlace),
            ("npm error code ENOTFOUND", Erreur::Reseau),
            ("npm error code EAI_AGAIN", Erreur::Reseau),
            ("npm error ECONNREFUSED", Erreur::Reseau),
            ("read ECONNRESET", Erreur::Reseau),
            ("npm error code ETIMEDOUT", Erreur::Reseau),
            ("curl: (35) TLS connect error", Erreur::Reseau),
            ("Error: Download failed.", Erreur::Reseau),
            ("Error: Failed to download https://x", Erreur::Reseau),
            ("npm error code EACCES", Erreur::Droits),
            ("mkdir: Permission denied", Erreur::Droits),
            ("EACCES\nENOSPC\nETIMEDOUT", Erreur::PlusDePlace),
            ("autre chose", Erreur::Echec { sortie: Some(3) }),
        ] {
            assert_eq!(cause(Some(3), texte), attendu, "{texte}");
        }
    }

    #[tokio::test]
    async fn output_is_followed_live_and_cleaned() {
        let c = Compte::new();
        c.commande("npm", "echo un; echo; tail -f /dev/null");
        let (tx, mut rx) = unbounded_channel();
        let (couper, arret) = watch::channel(false);
        let choisies = Choisies::new();
        let suivre = async {
            let ligne = premiere(&mut rx).await;
            couper.send(true).unwrap();
            ligne
        };
        let (r, ligne) = tokio::join!(c.i.installer("codex", &choisies, tx, arret), suivre);
        assert_eq!((r, ligne.as_str()), (Err(Erreur::Annulee), "un"));

        assert_eq!(
            propre(b"\x1b[1;32m\xe2\x9c\x93\x1b[0m fini\x1b7 \r\n"),
            "✓ fini"
        );
        assert_eq!(propre(b"10%\r50%\r100%\r"), "100%");
        assert_eq!(propre(b"a\tb\x07c"), "a bc");
        assert_eq!(propre(b"\x1b[12"), "");
    }

    #[tokio::test]
    async fn an_endless_line_is_cut() {
        let c = Compte::new();
        c.commande("npm", "head -c 70000 /dev/zero | tr '\\0' x; exit 4");
        let (r, vues) = c.installer("codex").await;
        assert_eq!(r.unwrap_err(), Erreur::Echec { sortie: Some(4) });
        let tailles: Vec<_> = vues.iter().map(String::len).collect();
        assert_eq!(tailles, [LIGNE_MAX as usize, 70000 - LIGNE_MAX as usize]);
    }

    #[tokio::test]
    async fn only_the_end_of_the_output_explains_a_failure() {
        let c = Compte::new();
        let bruit = |n: usize| format!("echo ENOSPC; seq 1 {n}; exit 1");
        c.commande("npm", &bruit(FIN));
        assert_eq!(c.erreur("codex").await, Erreur::Echec { sortie: Some(1) });
        c.commande("npm", &bruit(FIN - 1));
        assert_eq!(c.erreur("codex").await, Erreur::PlusDePlace);
    }

    /// Trois façons d'échapper à un simple arrêt : un fils, un autre groupe,
    /// un environnement effacé.
    const FUYARDS: &str = "DORT='tail -f /dev/null'; trap '' TERM HUP INT\n\
        $DORT & echo $! > \"$HOME/a\"\n\
        setsid $DORT & echo $! > \"$HOME/b\"\n\
        env -i $DORT & echo $! > \"$HOME/c\"\n\
        sleep 0.3; echo pret";

    fn fuyards(c: &Compte) -> Vec<bool> {
        ["a", "b", "c"].iter().map(|f| vivant(&c.lu(f))).collect()
    }

    #[test]
    fn a_process_is_known_by_its_group_or_its_mark() {
        assert_eq!(groupe_de("12 (a) b) (c) S 1 11 10 34816"), Some(11));
        assert_eq!(groupe_de("12 (sh) Z 1 11 10 34816"), None);
        assert_eq!(groupe_de("12 (sh) S 1"), None);
        assert_eq!(groupe_de(""), None);
        let marque = |e: &str| marque_de(e.as_bytes());
        assert_eq!(marque("A=1\0BINOME_INSTALLATION=/t/x\0B=").unwrap(), "/t/x");
        assert_eq!(marque("A=1\0AUTRE_BINOME_INSTALLATION=/t/x\0"), None);
        assert_eq!(marque(""), None);
    }

    #[tokio::test]
    async fn cancelling_stops_every_process() {
        let c = Compte::new();
        c.commande("npm", &format!("{FUYARDS}\n$DORT"));
        let (tx, mut rx) = unbounded_channel();
        let (couper, arret) = watch::channel(false);
        let choisies = Choisies::new();
        let debut = Instant::now();
        let annuler = async {
            premiere(&mut rx).await;
            assert_eq!(fuyards(&c), [true; 3]);
            couper.send(true).unwrap();
        };
        let (r, ()) = tokio::join!(c.i.installer("codex", &choisies, tx, arret), annuler);
        assert_eq!(r, Err(Erreur::Annulee));
        assert_eq!(fuyards(&c), [false; 3]);
        assert!(debut.elapsed() < Duration::from_secs(10));
    }

    #[tokio::test]
    async fn too_long_an_installation_is_stopped() {
        let mut c = Compte::new();
        c.i.delai = Duration::from_secs(1);
        c.commande("npm", &format!("{FUYARDS}\n$DORT"));
        assert_eq!(c.erreur("codex").await, Erreur::DelaiDepasse { minutes: 0 });
        assert_eq!(fuyards(&c), [false; 3]);
        assert_eq!(DELAI.as_secs(), 900);
    }

    #[tokio::test]
    async fn nothing_is_left_running_after_a_success() {
        let c = Compte::new();
        let depot = deposer(".npm-global/bin/codex", "0.180.0");
        c.commande("npm", &format!("{depot}\n{FUYARDS}"));
        let debut = Instant::now();
        assert_eq!(c.installer("codex").await.0.unwrap().version, "0.180.0");
        assert_eq!(fuyards(&c), [false; 3]);
        assert!(debut.elapsed() < Duration::from_secs(10));
    }

    #[tokio::test]
    async fn one_installation_at_a_time_for_each_harness() {
        let c = Compte::new();
        c.commande("npm", "echo pret; tail -f /dev/null");
        let choisies = Choisies::new();
        let (tx, mut rx) = unbounded_channel();
        let (couper, arret) = watch::channel(false);
        let pendant = async {
            premiere(&mut rx).await;
            assert_eq!(c.erreur("codex").await, Erreur::DejaEnCours);
            // Un autre harness, lui, s'installe.
            c.installeur(&format!(
                "#!/bin/sh\n{}",
                deposer(".local/bin/cursor-agent", "2026.12.23-045d656")
            ));
            let autre = c.installer("cursor").await.0.unwrap();
            assert_eq!(autre.version, "2026.12.23-045d656");
            couper.send(true).unwrap();
        };
        let (r, ()) = tokio::join!(c.i.installer("codex", &choisies, tx, arret), pendant);
        assert_eq!(r, Err(Erreur::Annulee));
        c.commande("npm", "exit 5");
        assert_eq!(c.erreur("codex").await, Erreur::Echec { sortie: Some(5) });
        assert_eq!(c.erreur("inconnu").await, Erreur::Inconnu);
    }

    #[test]
    fn only_what_an_installer_needs_is_passed_on() {
        for (nom, passe) in [
            ("HTTPS_PROXY", true),
            ("https_proxy", true),
            ("SSL_CERT_FILE", true),
            ("ANTHROPIC_API_KEY", false),
            ("BINOME_TOKEN", false),
            ("PATH", false),
        ] {
            assert_eq!(a_garder(nom), passe, "{nom}");
        }
        let i = Installateur::du_compte(&Agents::default()).unwrap();
        assert_eq!(Some(i.home), dirs::home_dir());
        assert_eq!(i.dirs, detect::search_dirs());
        // Là où cherchent les agents, dans un test comme en vrai.
        let search = crate::Search {
            dirs: vec!["/ici".into()],
            home: Some("/moi".into()),
            servers: vec![],
        };
        let ailleurs = Installateur::du_compte(&Agents::with_search(".", search)).unwrap();
        assert_eq!(ailleurs.home, Path::new("/moi"));
        assert_eq!(ailleurs.dirs, [Path::new("/ici")]);
        let sans = Agents::with_search(".", crate::Search::default());
        assert!(Installateur::du_compte(&sans).is_none());
        assert_eq!(i.delai, DELAI);
        assert!(i.env.iter().all(|(nom, _)| a_garder(nom)));
        let user = std::env::vars().any(|(nom, _)| a_garder(&nom));
        assert_eq!(!i.env.is_empty(), user);
    }

    #[test]
    fn a_terminal_gets_the_exact_login_command() {
        let c = Compte::new();
        c.commande("gemini", "true");
        let vue = c.i.connexion("gemini", "google").unwrap();
        assert_eq!(vue.program, c.bin.path().join("gemini"));
        assert!(vue.args.is_empty());
        assert_eq!(vue.env, [("NO_BROWSER".to_string(), "true".to_string())]);
        c.commande("codex", "true");
        let vue = c.i.connexion("codex", "chatgpt").unwrap();
        assert_eq!(vue.args, ["login", "--device-auth"]);
        assert_eq!(
            c.i.connexion("codex", "autre").unwrap_err(),
            Erreur::Inconnu
        );
        assert_eq!(
            c.i.connexion("autre", "chatgpt").unwrap_err(),
            Erreur::Inconnu
        );
        let chemin = c.home.path().join(".npm-global/bin/pi");
        assert_eq!(
            c.i.connexion("pi", "menu").unwrap_err(),
            Erreur::Introuvable { chemin }
        );
    }

    #[tokio::test]
    async fn a_status_command_tells_who_is_connected() {
        use EtatConnexion::*;
        let c = Compte::new();
        for (id, commande, script, attendu) in [
            (
                "claude-code",
                "claude",
                "test \"$*\" = 'auth status'",
                Connecte,
            ),
            ("claude-code", "claude", "exit 1", NonConnecte),
            ("codex", "codex", "test \"$*\" = 'login status'", Connecte),
            (
                "cursor",
                "cursor-agent",
                "echo '\"isAuthenticated\": true'",
                Connecte,
            ),
            (
                "cursor",
                "cursor-agent",
                "echo '\"isAuthenticated\": false'",
                NonConnecte,
            ),
            // Une commande qui échoue ne prouve rien.
            (
                "cursor",
                "cursor-agent",
                "echo '\"isAuthenticated\": true'; exit 1",
                Inconnu,
            ),
            ("devin", "devin", "echo 'Logged in as x'", Connecte),
            ("devin", "devin", "echo 'Not logged in.'", NonConnecte),
            ("devin", "devin", "echo 'Not logged in.' >&2", NonConnecte),
            ("devin", "devin", "exit 2", Inconnu),
            (
                "kimi",
                "kimi",
                "test \"$HOME\" = \"$(cat \"$(dirname \"$0\")/home\")\"",
                Connecte,
            ),
        ] {
            std::fs::write(
                c.bin.path().join("home"),
                c.home.path().display().to_string(),
            )
            .unwrap();
            c.commande(commande, script);
            assert_eq!(c.i.etat(id).await, attendu, "{id} : {script}");
        }
        assert_eq!(c.i.etat("kilo").await, Inconnu, "pas installé");
        assert_eq!(c.i.etat("autre").await, Inconnu);
        c.commande("kilo", "kill -9 $$");
        assert_eq!(c.i.etat("kilo").await, Inconnu, "tué");
    }

    #[tokio::test]
    async fn an_account_file_is_looked_at_but_never_read() {
        use EtatConnexion::*;
        let c = Compte::new();
        assert_eq!(c.i.etat("grok").await, Inconnu, "pas installé");
        for nom in ["grok", "gemini", "goose", "copilot"] {
            c.commande(nom, "true");
        }
        assert_eq!(c.i.etat("grok").await, NonConnecte);
        c.pose(".grok/auth.json", &"x".repeat(15));
        assert_eq!(c.i.etat("grok").await, NonConnecte);
        c.pose(".grok/auth.json", &"x".repeat(16));
        let f = c.home.path().join(".grok/auth.json");
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o000)).unwrap();
        assert_eq!(c.i.etat("grok").await, Connecte);
        assert_eq!(c.i.etat_sans_lancer("grok"), Some(Connecte));
        assert_eq!(c.i.etat_sans_lancer("copilot"), None);
        assert_eq!(c.i.etat_sans_lancer("devin"), None, "pas installé");
        // Un dossier n'est pas un compte.
        std::fs::create_dir_all(c.home.path().join(".gemini/oauth_creds.json")).unwrap();
        assert_eq!(c.i.etat("gemini").await, NonConnecte);
        c.pose(".gemini/gemini-credentials.json", &"x".repeat(16));
        assert_eq!(c.i.etat("gemini").await, Connecte);
        assert_eq!(c.i.etat("copilot").await, Inconnu);

        assert_eq!(c.i.etat("goose").await, NonConnecte);
        c.pose(
            ".config/goose/config.yaml",
            "# active_provider: x\nactive_provider:\n",
        );
        assert_eq!(c.i.etat("goose").await, NonConnecte);
        c.pose(
            ".config/goose/config.yaml",
            "a: 1\nactive_provider: openai\n",
        );
        assert_eq!(c.i.etat("goose").await, Connecte);
    }

    #[tokio::test]
    async fn antigravity_says_itself_whether_it_is_connected() {
        let c = Compte::new();
        let agy = |code: u8| format!("[ \"$*\" = 'login --status' ] && exit {code}; exit 9");
        c.commande("agy", &agy(1));
        assert_eq!(c.i.etat("antigravity").await, EtatConnexion::NonConnecte);
        c.commande("agy", &agy(0));
        assert_eq!(c.i.etat("antigravity").await, EtatConnexion::Connecte);
        // Son fichier peut être périmé : seule sa commande compte.
        assert_eq!(c.i.etat_sans_lancer("antigravity"), None);
    }

    /// Un compte Google personnel ne marche plus avec Gemini CLI : il ne passe
    /// ni devant Antigravity, ni devant un autre.
    #[test]
    fn gemini_is_no_longer_an_ordinary_choice() {
        assert_eq!(RECETTES.last().unwrap().id, "gemini");
        assert_eq!(
            recette("antigravity").unwrap().abonnement,
            Abonnement::Permis
        );
        assert_eq!(recette("gemini").unwrap().abonnement, Abonnement::Refuse);
    }

    #[test]
    fn every_error_says_what_to_do() {
        let chemin = PathBuf::from("/h/.local/bin/x");
        for (e, mot) in [
            (Erreur::Inconnu, "liste"),
            (Erreur::DejaEnCours, "Attendre"),
            (Erreur::Annulee, "Relancer"),
            (Erreur::DelaiDepasse { minutes: 15 }, "15 minutes"),
            (
                Erreur::NodeAbsent {
                    demande: "22.19".into(),
                },
                "Node.js 22.19",
            ),
            (
                Erreur::NodeTropVieux {
                    trouve: "18.1.0".into(),
                    demande: "22.19".into(),
                },
                "18.1.0",
            ),
            (
                Erreur::OutilAbsent {
                    outil: "bzip2".into(),
                },
                "bzip2",
            ),
            (Erreur::PlusDePlace, "place"),
            (Erreur::Reseau, "proxy"),
            (Erreur::Droits, "root"),
            (Erreur::PasUnInstalleur, "script"),
            (Erreur::Echec { sortie: Some(7) }, "code 7"),
            (Erreur::Echec { sortie: None }, "signal"),
            (
                Erreur::Introuvable {
                    chemin: chemin.clone(),
                },
                "/h/.local/bin/x",
            ),
            (Erreur::Muette { chemin }, "PATH"),
        ] {
            let t = textes::erreur(&e);
            assert!(!t.quoi.is_empty() && !t.remede.is_empty());
            assert_eq!(e.to_string(), format!("{} {}", t.quoi, t.remede));
            assert!(e.to_string().contains(mot), "{e}");
        }
    }

    #[test]
    fn every_way_to_connect_is_explained() {
        for (p, mot) in [
            (Parcours::CodeSurLaPage, "taper le code"),
            (Parcours::CodeAColler, "coller"),
            (Parcours::Lien, "accepter"),
            (Parcours::Menu, "fournisseur"),
        ] {
            assert!(textes::parcours(p).contains(mot));
        }
        for (r, mot) in [
            (Retour::Aucun, "Rien"),
            (Retour::Evite, "évite"),
            (Retour::Possible, "ssh -L"),
        ] {
            assert!(textes::retour(r).contains(mot));
        }
        for (a, mot) in [
            (Abonnement::Permis, "abonnement"),
            (Abonnement::Refuse, "clé d'API payante"),
            (Abonnement::SelonFournisseur, "fournisseur"),
        ] {
            assert!(textes::abonnement(a).contains(mot));
        }
        for (id, mot) in [
            ("claude-code", "Pour toi seul"),
            ("codex", "réglages de sécurité de ChatGPT"),
            ("qwen-code", "Qwen Account"),
            ("antigravity", "trousseau"),
            ("gemini", "Use Gemini API Key"),
            ("copilot", "en clair"),
            ("pi", "/login"),
            ("goose", "Manual Configuration"),
        ] {
            assert!(textes::note(id).unwrap().contains(mot), "{id}");
        }
        assert_eq!(textes::note("grok"), None);
        // Ce qu'il faut lire avant d'installer, et encore avant de se connecter.
        let avis = textes::avis("gemini").unwrap();
        for mot in ["18 juin 2026", "Antigravity", "clé d'API payante"] {
            assert!(avis.contains(mot), "{avis}");
        }
        assert_eq!(textes::avis("antigravity"), None);
        let mut noms = HashSet::new();
        for r in RECETTES {
            let siens: HashSet<_> = r.voies.iter().map(|v| textes::voie(r.id, v.id)).collect();
            assert_eq!(siens.len(), r.voies.len(), "{} : à distinguer", r.id);
            assert!(!siens.contains("Compte"), "{} : sans nom", r.id);
            noms.extend(siens);
        }
        assert_eq!(noms.len(), 14);
        assert_eq!(textes::voie("autre", "x"), "Compte");
    }
}
