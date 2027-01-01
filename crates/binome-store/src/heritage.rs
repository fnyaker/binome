//! Réglages à trois niveaux : l'application donne la valeur, le projet la
//! remplace ou hérite, l'agent la remplace ou hérite du projet. Les règles et
//! la liste des réglages sont dans `docs/securite.md`.

use std::collections::BTreeMap;

use binome_langue::{dire, texte, tr};
use serde::{Deserialize, Serialize};

use crate::permissions::Famille;
use crate::reseau::NetworkMode;
use crate::secours::Secours;
use crate::settings::{
    ContainerPref, GitIdentity, Knowledge, KnowledgeModel, PreviewTests, Settings, Speech,
    VoiceBusy, VoiceEngine, VoiceSensitivity, WriteMode,
};
pub use binome_core::apprentissage::{ExplainLevel, Reglages};
pub use binome_core::cartes::CardNetwork;

/// D'où vient la valeur effective d'un réglage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Application,
    Project,
    Agent,
}

/// La valeur effective d'un réglage et son niveau : celle de l'agent s'il la
/// remplace, sinon celle du projet, sinon celle de l'application. `None` :
/// le niveau hérite.
pub fn inherit<T: Clone>(application: &T, project: Option<&T>, agent: Option<&T>) -> (T, Level) {
    match (agent, project) {
        (Some(value), _) => (value.clone(), Level::Agent),
        (None, Some(value)) => (value.clone(), Level::Project),
        (None, None) => (application.clone(), Level::Application),
    }
}

/// La valeur effective seule.
fn value<T: Clone>(application: &T, project: &Option<T>, agent: Option<&Option<T>>) -> T {
    inherit(
        application,
        project.as_ref(),
        agent.and_then(Option::as_ref),
    )
    .0
}

pub use binome_core::protocol::ApprovalKind;

/// Comment une catégorie d'actions est approuvée.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ApprovalMode {
    /// Demander à chaque fois (le plus sûr).
    #[default]
    Ask,
    /// Demander la première fois ; un accord est retenu pour l'agent.
    First,
    /// Ne jamais demander.
    Auto,
}

/// Où s'ouvre une application à fenêtre (voir `docs/apercu.md` § 4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GraphicApps {
    /// Dans un écran à elle, montré par la carte Aperçu.
    #[default]
    Card,
    /// Sur le bureau de l'humain : Wayland, le son, le processeur graphique.
    Desktop,
    /// De même, et X11 : elle peut alors observer les autres fenêtres.
    DesktopX11,
}

/// Où va le navigateur que pilotent les agents (voir `docs/navigateur.md`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BrowserAccess {
    /// Pas de navigateur.
    Off,
    /// Les règles du réseau des conteneurs : un site nouveau se demande.
    #[default]
    Rules,
    /// Tout Internet, sans demander ; jamais le PC ni le réseau local.
    Open,
}

/// Ce que devient l'option d'un modèle de projet qu'un agent veut ajouter
/// (voir `docs/modeles-de-projet.md`), ou la méthode qu'il veut écrire (voir
/// `docs/methodes.md`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProjectOptions {
    /// L'humain valide.
    #[default]
    Demander,
    /// Sans demander.
    Autoriser,
    /// Jamais par un agent.
    Refuser,
}

impl ProjectOptions {
    fn approval(self) -> ApprovalMode {
        match self {
            Self::Autoriser => ApprovalMode::Auto,
            _ => ApprovalMode::Ask,
        }
    }
}

/// Où un agent travaille (voir `docs/copies.md`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Workspace {
    /// Dans le dossier du projet pour le fil principal ; un autre fil a le
    /// sien, réuni au projet à la fin de chaque tour (`docs/partage-fils.md`).
    #[default]
    Shared,
    /// Tous dans le dossier du projet, quel que soit le fil.
    Project,
    /// Dans sa propre copie : son travail revient une fois accepté.
    Copy,
}

/// Limite d'une ressource d'un conteneur : le défaut prudent, aucune limite,
/// ou une valeur (cœurs pour `cpus`, Mo pour `memory`). En JSON : `"auto"`,
/// `"none"` ou un nombre.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "LimitJson", into = "LimitJson")]
pub enum Limit {
    #[default]
    Auto,
    Unlimited,
    Fixed(u32),
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum LimitJson {
    Word(LimitWord),
    Value(u32),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum LimitWord {
    Auto,
    None,
}

impl From<LimitJson> for Limit {
    fn from(json: LimitJson) -> Self {
        match json {
            LimitJson::Word(LimitWord::Auto) => Limit::Auto,
            LimitJson::Word(LimitWord::None) => Limit::Unlimited,
            LimitJson::Value(n) => Limit::Fixed(n),
        }
    }
}

impl From<Limit> for LimitJson {
    fn from(limit: Limit) -> Self {
        match limit {
            Limit::Auto => LimitJson::Word(LimitWord::Auto),
            Limit::Unlimited => LimitJson::Word(LimitWord::None),
            Limit::Fixed(n) => LimitJson::Value(n),
        }
    }
}

/// Mémoire d'un conteneur par défaut, en Mo.
pub const DEFAULT_MEMORY_MB: u32 = 4096;
/// Mémoire minimale qu'on peut régler, en Mo.
pub const MIN_MEMORY_MB: u32 = 64;

/// L'argument `--cpus` d'une limite, avec `cores` cœurs sur le PC : la moitié
/// en automatique (au moins 1), rien sans limite.
pub fn cpus_arg(limit: Limit, cores: usize) -> Option<String> {
    match limit {
        Limit::Auto => Some((cores / 2).max(1).to_string()),
        Limit::Unlimited => None,
        Limit::Fixed(n) => Some(n.to_string()),
    }
}

/// L'argument `--memory` d'une limite : 4 Go en automatique, rien sans limite.
pub fn memory_arg(limit: Limit) -> Option<String> {
    match limit {
        Limit::Auto => Some(format!("{DEFAULT_MEMORY_MB}m")),
        Limit::Unlimited => None,
        Limit::Fixed(n) => Some(format!("{n}m")),
    }
}

/// Ce qu'un projet ou un agent remplace ; un champ absent hérite. Rangé à
/// plat dans `project.json` (le `writeMode` du projet garde sa place).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Overrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub write_mode: Option<WriteMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub containers: Option<ContainerPref>,
    /// Projet seulement : le garde-fou compte les échanges du projet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay_limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpus: Option<Limit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<Limit>,
    /// Une catégorie absente hérite.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub approvals: BTreeMap<ApprovalKind, ApprovalMode>,
    /// Familles d'outils retirées, commandes interdites ou toujours demandées :
    /// chaque liste se remplace d'un bloc (voir [`crate::permissions`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools_off: Option<Vec<Famille>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_block: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_ask: Option<Vec<String>>,
    /// Mode du réseau des conteneurs (voir [`crate::reseau`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<NetworkMode>,
    /// Listes toutes faites cochées (liste blanche), remplacées d'un bloc.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network_lists: Option<Vec<String>>,
    /// Domaines personnels joignables (liste blanche).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network_allow: Option<Vec<String>>,
    /// Domaines bloqués (liste noire).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network_block: Option<Vec<String>>,
    /// Où va le navigateur des agents (voir `docs/navigateur.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser: Option<BrowserAccess>,
    /// Où s'ouvrent les applications à fenêtre (voir `docs/apercu.md` § 4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graphic_apps: Option<GraphicApps>,
    /// Podman dans les conteneurs du projet (voir `docs/conteneurs.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nested_podman: Option<bool>,
    /// Tout ce qui tourne en conteneur part dans celui du projet (voir
    /// `docs/conteneur-de-projet.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_container: Option<bool>,
    /// Ses conteneurs tournent dans gVisor (voir `docs/barriere.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strong_barrier: Option<bool>,
    /// Ses conteneurs reçoivent `/dev/kvm` (voir `docs/conteneurs.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kvm: Option<bool>,
    /// Le dossier du projet, ou une copie à lui.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<Workspace>,
    /// Les options de projet qu'un agent ajoute.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_options: Option<ProjectOptions>,
    /// Les modèles qui prennent le relais d'un agent en panne, dans l'ordre
    /// (voir `docs/pannes.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_fallback: Option<Vec<Secours>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_return: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness_restarts: Option<u32>,
    /// Ce que ce niveau peut dépenser ; ne s'hérite pas, chaque niveau a le
    /// sien (voir `docs/couts.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<crate::conso::Budget>,
    /// % d'une limite d'abonnement où commence le mode économie (0 : jamais).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub economy_at: Option<u32>,
    /// Il finit seul au renouvellement ; sinon l'humain le dit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub economy_resume: Option<bool>,
    /// Contexte max en jetons, pour tous les modèles (voir
    /// [`crate::contexte`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_max: Option<u64>,
    /// Seuil de compactage en % du contexte max (0 : jamais).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact_at: Option<u8>,
    /// Calme attendu avant qu'une observation se déclenche, en ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observation_delay: Option<u32>,
    /// Événements du bus des cartes par seconde et par carte (voir
    /// `docs/cartes.md`, § 12).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bus_rate: Option<u32>,
    /// La façon de travailler donnée aux agents ; vide : celle de Binome
    /// (voir `docs/conversation.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_guidance: Option<String>,
    /// Voix (projet seulement, voir `docs/voix.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_engine: Option<VoiceEngine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_auto_send: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_pause: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_delay: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_condenser: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_busy: Option<VoiceBusy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_sensitivity: Option<VoiceSensitivity>,
    /// Lire à voix haute (voir `docs/lecture.md`) ; un agent a sa voix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speech: Option<Speech>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speech_voice: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speech_speed: Option<u32>,
    /// Projet seulement, comme `voice_reply`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speech_language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_reply: Option<bool>,
    /// Réseau des cartes (projet seulement, voir `docs/cartes.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_network: Option<CardNetwork>,
    /// Historique du code des cartes (projet seulement).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_history: Option<bool>,
    /// Dossier des fichiers déposés, dans le dossier de travail (projet
    /// seulement, voir `docs/cartes.md` § 14).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drop_folder: Option<String>,
    /// Sauvegarde automatique toutes les n heures (projet seulement, voir
    /// `docs/sauvegardes.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_every: Option<u32>,
    /// Sauvegarde des fichiers du projet (projet seulement).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_files: Option<bool>,
    /// Place des versions du code, en Mo (projet seulement, voir
    /// `docs/code.md` § 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_history: Option<u32>,
    /// Minutes avant qu'un fichier réservé se libère ; projet seulement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reserve_minutes: Option<u32>,
    /// Images jointes et clips (projet seulement, voir `docs/captures.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_max_mb: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_max_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip_seconds: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip_frames: Option<u32>,
    /// Flux de travail (projet seulement, voir `docs/flux.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_step_minutes: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_minutes: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_depth: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_history: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_versions: Option<u32>,
    /// Le Rust des cartes et des flux (projet seulement, voir `docs/rust.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rust_crates: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rust_cache_mb: Option<u32>,
    /// Recherche dans le projet (projet seulement, voir
    /// `docs/connaissances.md` § 6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knowledge: Option<Knowledge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knowledge_model: Option<KnowledgeModel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knowledge_exclude: Option<Vec<String>>,
    /// Citer ses sources, écrire dans la mémoire du projet : aussi par agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knowledge_citations: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_memory: Option<bool>,
    /// Les méthodes signalées aux agents, et ce qu'ils en écrivent, dans le
    /// projet et pour tous (voir `docs/methodes.md` § 5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub methods: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_methods: Option<ProjectOptions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_methods: Option<ProjectOptions>,
    /// Apprendre en travaillant (voir `docs/apprentissage.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explain_level: Option<ExplainLevel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub try_first: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence_badge: Option<bool>,
    /// Versions montrées (projet seulement, voir `docs/apercu.md` § 6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_first: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tests_guard: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defect_minutes: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_tests: Option<PreviewTests>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_pending: Option<u32>,
    /// L'auteur des commits de ce projet (voir `docs/code.md` § 4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_identity: Option<GitIdentity>,
    /// Un terminal hors conteneur, sur le PC (projet seulement, voir
    /// `docs/terminal.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_pc: Option<bool>,
    /// Les diagnostics d'un serveur de langage (projet seulement, voir
    /// `docs/code.md` § 6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_diagnostics: Option<bool>,
}

/// Les valeurs effectives pour un projet, ou pour un agent d'un projet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Effective {
    pub write_mode: WriteMode,
    pub containers: ContainerPref,
    pub relay_limit: u32,
    pub cpus: Limit,
    pub memory: Limit,
    approvals: BTreeMap<ApprovalKind, ApprovalMode>,
    pub tools_off: Vec<Famille>,
    pub command_block: Vec<String>,
    pub command_ask: Vec<String>,
    pub network: NetworkMode,
    pub network_lists: Vec<String>,
    pub network_allow: Vec<String>,
    pub network_block: Vec<String>,
    pub browser: BrowserAccess,
    pub graphic_apps: GraphicApps,
    pub nested_podman: bool,
    pub project_container: bool,
    pub strong_barrier: bool,
    pub kvm: bool,
    pub workspace: Workspace,
    pub project_options: ProjectOptions,
    pub model_fallback: Vec<Secours>,
    pub fallback_return: u32,
    pub harness_restarts: u32,
    pub economy_at: u32,
    pub economy_resume: bool,
    pub observation_delay: u32,
    pub bus_rate: u32,
    /// Jamais vide.
    pub agent_guidance: String,
    pub voice_engine: VoiceEngine,
    pub voice_model: String,
    pub voice_language: String,
    pub voice_auto_send: bool,
    pub voice_pause: u32,
    pub voice_delay: u32,
    pub voice_condenser: String,
    pub voice_busy: VoiceBusy,
    pub voice_sensitivity: VoiceSensitivity,
    pub speech: Speech,
    pub speech_voice: String,
    pub speech_speed: u32,
    pub speech_language: String,
    pub voice_reply: bool,
    pub card_network: CardNetwork,
    pub card_history: bool,
    pub drop_folder: String,
    pub backup_every: u32,
    pub backup_files: bool,
    pub code_history: u32,
    pub reserve_minutes: u32,
    pub image_max_mb: u32,
    pub image_max_count: u32,
    pub clip_seconds: u32,
    pub clip_frames: u32,
    pub flow_limit: u32,
    pub flow_step_minutes: u32,
    pub flow_minutes: u32,
    pub flow_depth: u32,
    pub flow_history: u32,
    pub flow_versions: u32,
    pub rust_crates: Vec<String>,
    pub rust_cache_mb: u32,
    pub knowledge: Knowledge,
    pub knowledge_model: KnowledgeModel,
    pub knowledge_exclude: Vec<String>,
    pub knowledge_citations: bool,
    pub agent_memory: bool,
    pub methods: bool,
    pub project_methods: ProjectOptions,
    pub shared_methods: ProjectOptions,
    /// Chaque réglage y est.
    pub apprentissage: Reglages,
    pub preview_first: bool,
    pub tests_guard: bool,
    pub defect_minutes: u32,
    pub preview_tests: PreviewTests,
    pub preview_pending: u32,
    /// `None` : la configuration globale de Git décide.
    pub git_identity: Option<GitIdentity>,
    pub terminal_pc: bool,
    pub code_diagnostics: bool,
}

impl Overrides {
    /// Allume les réglages d'apprentissage d'un modèle de projet, sans toucher à
    /// ceux que ce niveau a déjà ; rend ceux qui ont changé.
    pub fn apprendre(&mut self, voulus: &Reglages) -> Reglages {
        fn prendre<T: Copy>(ici: &mut Option<T>, voulu: Option<T>) -> Option<T> {
            if ici.is_some() {
                return None;
            }
            *ici = voulu;
            voulu
        }
        Reglages {
            explain_level: prendre(&mut self.explain_level, voulus.explain_level),
            try_first: prendre(&mut self.try_first, voulus.try_first),
            confidence_badge: prendre(&mut self.confidence_badge, voulus.confidence_badge),
        }
    }
}

impl Effective {
    /// Le mode d'approbation d'une catégorie.
    pub fn approval(&self, kind: ApprovalKind) -> ApprovalMode {
        self.approvals.get(&kind).copied().unwrap_or_default()
    }
}

impl Settings {
    /// Le mode d'approbation d'une catégorie au niveau de l'application.
    pub fn approval(&self, kind: ApprovalKind) -> ApprovalMode {
        self.approvals.get(&kind).copied().unwrap_or_default()
    }

    /// Les réglages effectifs d'un projet (`agent` absent) ou d'un de ses
    /// agents.
    pub fn effective(&self, project: &Overrides, agent: Option<&Overrides>) -> Effective {
        let project_options = value(
            &self.project_options,
            &project.project_options,
            agent.map(|a| &a.project_options),
        );
        let project_methods = value(
            &self.project_methods,
            &project.project_methods,
            agent.map(|a| &a.project_methods),
        );
        let shared_methods = value(
            &self.shared_methods,
            &project.shared_methods,
            agent.map(|a| &a.shared_methods),
        );
        let approvals = ApprovalKind::ALL
            .into_iter()
            .map(|kind| {
                let mode = inherit(
                    &self.approval(kind),
                    project.approvals.get(&kind),
                    agent.and_then(|a| a.approvals.get(&kind)),
                )
                .0;
                (kind, mode)
            })
            .chain([
                (ApprovalKind::ProjectOptions, project_options.approval()),
                (ApprovalKind::ProjectMethod, project_methods.approval()),
                (ApprovalKind::SharedMethod, shared_methods.approval()),
            ])
            .collect();
        Effective {
            write_mode: value(
                &self.write_mode,
                &project.write_mode,
                agent.map(|a| &a.write_mode),
            ),
            containers: value(
                &self.containers,
                &project.containers,
                agent.map(|a| &a.containers),
            ),
            // Le garde-fou est celui du projet : l'agent n'y a pas de mot.
            relay_limit: value(&self.relay_limit, &project.relay_limit, None),
            cpus: value(&self.cpus, &project.cpus, agent.map(|a| &a.cpus)),
            memory: value(&self.memory, &project.memory, agent.map(|a| &a.memory)),
            approvals,
            tools_off: value(
                &self.tools_off,
                &project.tools_off,
                agent.map(|a| &a.tools_off),
            ),
            command_block: value(
                &self.command_block,
                &project.command_block,
                agent.map(|a| &a.command_block),
            ),
            command_ask: value(
                &self.command_ask,
                &project.command_ask,
                agent.map(|a| &a.command_ask),
            ),
            network: value(&self.network, &project.network, agent.map(|a| &a.network)),
            network_lists: value(
                &self.network_lists,
                &project.network_lists,
                agent.map(|a| &a.network_lists),
            ),
            network_allow: value(
                &self.network_allow,
                &project.network_allow,
                agent.map(|a| &a.network_allow),
            ),
            network_block: value(
                &self.network_block,
                &project.network_block,
                agent.map(|a| &a.network_block),
            ),
            browser: value(&self.browser, &project.browser, agent.map(|a| &a.browser)),
            graphic_apps: value(
                &self.graphic_apps,
                &project.graphic_apps,
                agent.map(|a| &a.graphic_apps),
            ),
            nested_podman: value(&self.nested_podman, &project.nested_podman, None),
            project_container: value(&self.project_container, &project.project_container, None),
            strong_barrier: value(&self.strong_barrier, &project.strong_barrier, None),
            kvm: value(&self.kvm, &project.kvm, None),
            workspace: value(
                &self.workspace,
                &project.workspace,
                agent.map(|a| &a.workspace),
            ),
            project_options,
            model_fallback: value(
                &self.model_fallback,
                &project.model_fallback,
                agent.map(|a| &a.model_fallback),
            ),
            fallback_return: value(
                &self.fallback_return,
                &project.fallback_return,
                agent.map(|a| &a.fallback_return),
            ),
            harness_restarts: value(
                &self.harness_restarts,
                &project.harness_restarts,
                agent.map(|a| &a.harness_restarts),
            ),
            economy_at: value(
                &self.economy_at,
                &project.economy_at,
                agent.map(|a| &a.economy_at),
            ),
            economy_resume: value(
                &self.economy_resume,
                &project.economy_resume,
                agent.map(|a| &a.economy_resume),
            ),
            observation_delay: value(
                &self.observation_delay,
                &project.observation_delay,
                agent.map(|a| &a.observation_delay),
            ),
            // Le débit d'une carte est celui de l'agent qui l'a créée.
            bus_rate: value(
                &self.bus_rate,
                &project.bus_rate,
                agent.map(|a| &a.bus_rate),
            ),
            agent_guidance: consigne_de_travail(
                &self.agent_guidance,
                [
                    (
                        tr!("ce projet||consigne"),
                        project.agent_guidance.as_deref(),
                    ),
                    (
                        tr!("toi||consigne"),
                        agent.and_then(|a| a.agent_guidance.as_deref()),
                    ),
                ],
            ),
            // La voix est celle du projet : le champ du fil s'adresse à
            // plusieurs agents à la fois.
            voice_engine: value(&self.voice_engine, &project.voice_engine, None),
            voice_model: value(&self.voice_model, &project.voice_model, None),
            voice_language: value(&self.voice_language, &project.voice_language, None),
            voice_auto_send: value(&self.voice_auto_send, &project.voice_auto_send, None),
            voice_pause: value(&self.voice_pause, &project.voice_pause, None),
            voice_delay: value(&self.voice_delay, &project.voice_delay, None),
            voice_condenser: value(&self.voice_condenser, &project.voice_condenser, None),
            voice_busy: value(&self.voice_busy, &project.voice_busy, None),
            voice_sensitivity: value(&self.voice_sensitivity, &project.voice_sensitivity, None),
            // Une voix ou une vitesse à chacun : on reconnaît qui parle.
            speech: value(&self.speech, &project.speech, agent.map(|a| &a.speech)),
            speech_voice: value(
                &self.speech_voice,
                &project.speech_voice,
                agent.map(|a| &a.speech_voice),
            ),
            speech_speed: value(
                &self.speech_speed,
                &project.speech_speed,
                agent.map(|a| &a.speech_speed),
            ),
            speech_language: value(&self.speech_language, &project.speech_language, None),
            voice_reply: value(&self.voice_reply, &project.voice_reply, None),
            // Les cartes sont celles du projet, pas d'un agent.
            card_network: value(&self.card_network, &project.card_network, None),
            card_history: value(&self.card_history, &project.card_history, None),
            // C'est l'humain qui dépose : le dossier est celui du projet.
            drop_folder: value(&self.drop_folder, &project.drop_folder, None),
            backup_every: value(&self.backup_every, &project.backup_every, None),
            backup_files: value(&self.backup_files, &project.backup_files, None),
            // Les fichiers sont ceux du projet, que tous ses agents partagent.
            code_history: value(&self.code_history, &project.code_history, None),
            reserve_minutes: value(&self.reserve_minutes, &project.reserve_minutes, None),
            // C'est l'humain qui joint : les images sont celles du projet.
            image_max_mb: value(&self.image_max_mb, &project.image_max_mb, None),
            image_max_count: value(&self.image_max_count, &project.image_max_count, None),
            clip_seconds: value(&self.clip_seconds, &project.clip_seconds, None),
            clip_frames: value(&self.clip_frames, &project.clip_frames, None),
            // Un flux est au projet, même quand un agent le lance.
            flow_limit: value(&self.flow_limit, &project.flow_limit, None),
            flow_step_minutes: value(&self.flow_step_minutes, &project.flow_step_minutes, None),
            flow_minutes: value(&self.flow_minutes, &project.flow_minutes, None),
            flow_depth: value(&self.flow_depth, &project.flow_depth, None),
            flow_history: value(&self.flow_history, &project.flow_history, None),
            flow_versions: value(&self.flow_versions, &project.flow_versions, None),
            rust_crates: value(&self.rust_crates, &project.rust_crates, None),
            rust_cache_mb: value(&self.rust_cache_mb, &project.rust_cache_mb, None),
            // L'index est celui du projet, que tous ses agents partagent.
            knowledge: value(&self.knowledge, &project.knowledge, None),
            knowledge_model: value(&self.knowledge_model, &project.knowledge_model, None),
            knowledge_exclude: value(&self.knowledge_exclude, &project.knowledge_exclude, None),
            knowledge_citations: value(
                &self.knowledge_citations,
                &project.knowledge_citations,
                agent.map(|a| &a.knowledge_citations),
            ),
            agent_memory: value(
                &self.agent_memory,
                &project.agent_memory,
                agent.map(|a| &a.agent_memory),
            ),
            methods: value(&self.methods, &project.methods, agent.map(|a| &a.methods)),
            project_methods,
            shared_methods,
            apprentissage: Reglages {
                explain_level: Some(value(
                    &self.explain_level,
                    &project.explain_level,
                    agent.map(|a| &a.explain_level),
                )),
                try_first: Some(value(
                    &self.try_first,
                    &project.try_first,
                    agent.map(|a| &a.try_first),
                )),
                confidence_badge: Some(value(
                    &self.confidence_badge,
                    &project.confidence_badge,
                    agent.map(|a| &a.confidence_badge),
                )),
            },
            // Une version montrée est celle du projet, quel que soit l'agent.
            preview_first: value(&self.preview_first, &project.preview_first, None),
            tests_guard: value(&self.tests_guard, &project.tests_guard, None),
            defect_minutes: value(&self.defect_minutes, &project.defect_minutes, None),
            preview_tests: value(&self.preview_tests, &project.preview_tests, None),
            preview_pending: value(&self.preview_pending, &project.preview_pending, None),
            git_identity: project
                .git_identity
                .clone()
                .or_else(|| self.git_identity.clone()),
            // Seul l'humain ouvre un terminal : un agent n'y a pas de mot.
            terminal_pc: value(&self.terminal_pc, &project.terminal_pc, None),
            code_diagnostics: value(&self.code_diagnostics, &project.code_diagnostics, None),
        }
    }
}

/// La façon de travailler donnée à un agent : celle de l'application, ou de
/// Binome si elle est vide, puis ce que le projet et l'agent y ajoutent. Un
/// texte qui reprend déjà ce qui le précède le remplace : avant que les niveaux
/// s'ajoutent, on partait d'une copie.
fn consigne_de_travail(application: &str, ajouts: [(&str, Option<&str>); 2]) -> String {
    let mut out = if application.trim().is_empty() {
        default_agent_guidance().to_string()
    } else {
        application.to_string()
    };
    for (qui, ajout) in ajouts {
        let ajout = ajout.unwrap_or_default().trim();
        if ajout.contains(out.trim()) {
            out = ajout.to_string();
        } else if !ajout.is_empty() {
            let avant = tr!("Pour {qui} (cela passe avant ce qui précède) :");
            out = format!("{}\n\n{avant}\n\n{ajout}", out.trim_end());
        }
    }
    out
}

/// Vérifie des réglages remplacés : limites dans leurs bornes ; pour un
/// agent, pas de réglage propre au projet.
pub fn validate_overrides(o: &Overrides, agent: bool) -> Result<(), String> {
    let project_only = [
        ("relayLimit", o.relay_limit.is_some()),
        ("voiceEngine", o.voice_engine.is_some()),
        ("voiceModel", o.voice_model.is_some()),
        ("voiceLanguage", o.voice_language.is_some()),
        ("voiceAutoSend", o.voice_auto_send.is_some()),
        ("voicePause", o.voice_pause.is_some()),
        ("voiceDelay", o.voice_delay.is_some()),
        ("voiceCondenser", o.voice_condenser.is_some()),
        ("voiceBusy", o.voice_busy.is_some()),
        ("voiceSensitivity", o.voice_sensitivity.is_some()),
        ("speechLanguage", o.speech_language.is_some()),
        ("voiceReply", o.voice_reply.is_some()),
        ("cardNetwork", o.card_network.is_some()),
        ("cardHistory", o.card_history.is_some()),
        ("dropFolder", o.drop_folder.is_some()),
        ("backupEvery", o.backup_every.is_some()),
        ("backupFiles", o.backup_files.is_some()),
        ("codeHistory", o.code_history.is_some()),
        ("reserveMinutes", o.reserve_minutes.is_some()),
        ("imageMaxMb", o.image_max_mb.is_some()),
        ("imageMaxCount", o.image_max_count.is_some()),
        ("clipSeconds", o.clip_seconds.is_some()),
        ("clipFrames", o.clip_frames.is_some()),
        ("flowLimit", o.flow_limit.is_some()),
        ("flowStepMinutes", o.flow_step_minutes.is_some()),
        ("flowMinutes", o.flow_minutes.is_some()),
        ("flowDepth", o.flow_depth.is_some()),
        ("flowHistory", o.flow_history.is_some()),
        ("flowVersions", o.flow_versions.is_some()),
        ("rustCrates", o.rust_crates.is_some()),
        ("rustCacheMb", o.rust_cache_mb.is_some()),
        ("knowledge", o.knowledge.is_some()),
        ("knowledgeModel", o.knowledge_model.is_some()),
        ("knowledgeExclude", o.knowledge_exclude.is_some()),
        ("previewFirst", o.preview_first.is_some()),
        ("previewTests", o.preview_tests.is_some()),
        ("previewPending", o.preview_pending.is_some()),
        ("testsGuard", o.tests_guard.is_some()),
        ("defectMinutes", o.defect_minutes.is_some()),
        ("nestedPodman", o.nested_podman.is_some()),
        ("projectContainer", o.project_container.is_some()),
        ("strongBarrier", o.strong_barrier.is_some()),
        ("kvm", o.kvm.is_some()),
        ("gitIdentity", o.git_identity.is_some()),
        ("terminalPc", o.terminal_pc.is_some()),
        ("codeDiagnostics", o.code_diagnostics.is_some()),
    ];
    if let Some((name, _)) = project_only.iter().find(|(_, set)| agent && *set) {
        return Err(tr!("le réglage {name} n'existe pas pour un agent"));
    }
    if let Some(l) = &o.voice_language {
        crate::settings::validate_language(l)?;
    }
    if let Some(m) = &o.voice_model {
        crate::settings::validate_voice_model(m)?;
    }
    if let Some(ms) = o.voice_pause {
        crate::settings::validate_voice_pause(ms)?;
    }
    if let Some(ms) = o.voice_delay {
        crate::settings::validate_voice_delay(ms)?;
    }
    if let Some(c) = &o.voice_condenser {
        crate::settings::validate_condenser(c)?;
    }
    if let Some(v) = &o.speech_voice {
        crate::settings::validate_voice_model(v)?;
    }
    if let Some(n) = o.speech_speed {
        crate::settings::validate_speech_speed(n)?;
    }
    if let Some(l) = &o.speech_language {
        crate::settings::validate_language(l)?;
    }
    crate::contexte::validate(o.context_max, o.compact_at)?;
    crate::secours::validate_remplaces(o)?;
    crate::conso::validate_remplaces(o)?;
    if let Some(ms) = o.observation_delay {
        validate_observation_delay(ms)?;
    }
    if let Some(n) = o.bus_rate {
        validate_bus_rate(n)?;
    }
    if let Some(texte) = &o.agent_guidance {
        validate_agent_guidance(texte)?;
    }
    if let Some(motifs) = &o.knowledge_exclude {
        validate_knowledge_exclude(motifs)?;
    }
    if let Some(crates) = &o.rust_crates {
        binome_core::rust::verifier_crates(crates)?;
    }
    if let Some(h) = o.backup_every {
        crate::settings::validate_backup_every(h)?;
    }
    for (borne, n) in [
        (CODE_HISTORY, o.code_history),
        (RESERVE_MINUTES, o.reserve_minutes),
        (IMAGE_MAX_MB, o.image_max_mb),
        (IMAGE_MAX_COUNT, o.image_max_count),
        (CLIP_SECONDS, o.clip_seconds),
        (CLIP_FRAMES, o.clip_frames),
        (FLOW_LIMIT, o.flow_limit),
        (FLOW_STEP_MINUTES, o.flow_step_minutes),
        (FLOW_MINUTES, o.flow_minutes),
        (FLOW_DEPTH, o.flow_depth),
        (FLOW_HISTORY, o.flow_history),
        (PREVIEW_PENDING, o.preview_pending),
        (DEFECT_MINUTES, o.defect_minutes),
        (FLOW_VERSIONS, o.flow_versions),
        (RUST_CACHE_MB, o.rust_cache_mb),
    ] {
        borne.verifier(n.unwrap_or(borne.defaut))?;
    }
    if let Some(i) = &o.git_identity {
        GitIdentity::new(&i.name, &i.email)?;
    }
    if let Some(d) = &o.drop_folder {
        binome_core::fichiers::verifier_dossier_depot(d)?;
    }
    validate_limits(o.cpus.unwrap_or_default(), o.memory.unwrap_or_default())
}

/// Délai des observations par défaut : une seconde de calme.
pub const DEFAULT_OBSERVATION_DELAY_MS: u32 = 1000;
/// Bornes du délai des observations, en ms.
pub const MIN_OBSERVATION_DELAY_MS: u32 = 100;
pub const MAX_OBSERVATION_DELAY_MS: u32 = 3_600_000;

/// Vérifie un délai d'observation (en ms).
pub fn validate_observation_delay(ms: u32) -> Result<(), String> {
    if (MIN_OBSERVATION_DELAY_MS..=MAX_OBSERVATION_DELAY_MS).contains(&ms) {
        return Ok(());
    }
    Err(tr!(
        "le délai des observations va de {MIN_OBSERVATION_DELAY_MS} ms à {MAX_OBSERVATION_DELAY_MS} ms (une heure)"
    ))
}

/// Débit du bus des cartes par défaut : 50 événements par seconde et par carte.
pub const DEFAULT_BUS_RATE: u32 = 50;
/// Au plus 1000 événements par seconde et par carte.
pub const MAX_BUS_RATE: u32 = 1000;

/// Vérifie un débit du bus (événements par seconde).
pub fn validate_bus_rate(n: u32) -> Result<(), String> {
    if (1..=MAX_BUS_RATE).contains(&n) {
        return Ok(());
    }
    Err(tr!(
        "le débit du bus des cartes va de 1 à {MAX_BUS_RATE} événements par seconde"
    ))
}

/// La façon de travailler donnée d'office aux agents ; `{humain}` y devient le
/// nom de l'humain.
pub const DEFAULT_AGENT_GUIDANCE: &str = include_str!("consigne.md");
const GUIDANCE_EN: &str = include_str!("consigne.en.md");

/// La même, dans la langue de Binome.
pub fn default_agent_guidance() -> &'static str {
    binome_langue::donnees::document(DEFAULT_AGENT_GUIDANCE, &[("en", GUIDANCE_EN)])
}

/// Longueur maximale d'une consigne, en caractères : elle part au début de
/// chaque session.
pub const MAX_AGENT_GUIDANCE: usize = 20_000;

/// Vérifie une consigne des agents.
pub fn validate_agent_guidance(texte: &str) -> Result<(), String> {
    if texte.chars().count() <= MAX_AGENT_GUIDANCE {
        return Ok(());
    }
    Err(tr!(
        "la consigne des agents fait {MAX_AGENT_GUIDANCE} caractères au plus"
    ))
}

/// Vérifie les motifs écartés de la recherche (ceux de `docs/cartes.md` § 14).
pub fn validate_knowledge_exclude(motifs: &[String]) -> Result<(), String> {
    use binome_core::fichiers::{MAX_MOTIFS, Motif};
    if motifs.len() > MAX_MOTIFS {
        return Err(tr!("la recherche écarte {MAX_MOTIFS} motifs au plus"));
    }
    motifs.iter().try_for_each(|m| Motif::lire(m).map(|_| ()))
}

/// Un réglage entier : son défaut et ses bornes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Borne {
    pub(crate) quoi: &'static str,
    pub defaut: u32,
    pub min: u32,
    pub max: u32,
}

/// La place des versions du code (voir `docs/code.md` § 2) ; 0 : ne rien garder.
pub const CODE_HISTORY: Borne = Borne {
    quoi: texte!("la place des versions du code (en Mo)"),
    defaut: 300,
    min: 0,
    max: 100_000,
};

/// Au bout de quoi un fichier réservé se libère seul (voir
/// `docs/reserves.md`) ; 0 : jamais.
pub const RESERVE_MINUTES: Borne = Borne {
    quoi: texte!("la durée d'une réservation sans nouvelles de l'agent (en minutes)"),
    defaut: 60,
    min: 0,
    max: 10_080,
};

/// Images jointes et clips (voir `docs/captures.md`).
pub const IMAGE_MAX_MB: Borne = Borne {
    quoi: texte!("la taille d'une image jointe (en Mo)"),
    defaut: 5,
    min: 1,
    max: 20,
};
pub const IMAGE_MAX_COUNT: Borne = Borne {
    quoi: texte!("le nombre d'images par message"),
    defaut: 8,
    min: 1,
    max: 20,
};
pub const CLIP_SECONDS: Borne = Borne {
    quoi: texte!("la durée d'un clip (en secondes)"),
    defaut: 5,
    min: 1,
    max: 30,
};
pub const CLIP_FRAMES: Borne = Borne {
    quoi: texte!("le nombre d'images d'un clip"),
    defaut: 4,
    min: 2,
    max: 20,
};

/// Flux de travail (voir `docs/flux.md`).
pub const FLOW_LIMIT: Borne = Borne {
    quoi: texte!("le nombre de flux en même temps"),
    defaut: 3,
    min: 1,
    max: 20,
};
pub const FLOW_STEP_MINUTES: Borne = Borne {
    quoi: texte!("la durée d'une étape de flux (en minutes)"),
    defaut: 10,
    min: 1,
    max: 1440,
};
pub const FLOW_MINUTES: Borne = Borne {
    quoi: texte!("la durée d'un flux (en minutes)"),
    defaut: 60,
    min: 1,
    max: 1440,
};
pub const FLOW_DEPTH: Borne = Borne {
    quoi: texte!("le nombre de flux lancés l'un par l'autre"),
    defaut: 3,
    min: 1,
    max: 10,
};
pub const FLOW_HISTORY: Borne = Borne {
    quoi: texte!("le nombre d'exécutions gardées par flux"),
    defaut: 50,
    min: 1,
    max: 1000,
};
pub const FLOW_VERSIONS: Borne = Borne {
    quoi: texte!("le nombre de versions gardées par flux"),
    defaut: 30,
    min: 1,
    max: 500,
};
/// Ce que gardent les compilations Rust d'un projet (voir `docs/rust.md`).
pub const RUST_CACHE_MB: Borne = Borne {
    quoi: texte!("la place des compilations Rust, en Mio"),
    defaut: 2048,
    min: 256,
    max: 51_200,
};

/// Temps donné aux petits défauts glissés dans une bonne version (voir
/// `docs/qualite.md` § 4) ; 0 : jamais sans que l'humain le demande.
pub const DEFECT_MINUTES: Borne = Borne {
    quoi: texte!("le nombre de minutes données à éprouver les tests"),
    defaut: 5,
    min: 0,
    max: 120,
};

/// Versions montrées en attente d'un avis (voir `docs/apercu.md` § 6).
pub const PREVIEW_PENDING: Borne = Borne {
    quoi: texte!("le nombre de versions montrées en attente d'un avis"),
    defaut: 1,
    min: 1,
    max: 10,
};

/// Vérifie les réglages des flux de l'application.
pub fn validate_flows(s: &Settings) -> Result<(), String> {
    FLOW_LIMIT.verifier(s.flow_limit)?;
    FLOW_STEP_MINUTES.verifier(s.flow_step_minutes)?;
    FLOW_MINUTES.verifier(s.flow_minutes)?;
    FLOW_DEPTH.verifier(s.flow_depth)?;
    FLOW_HISTORY.verifier(s.flow_history)?;
    FLOW_VERSIONS.verifier(s.flow_versions)
}

/// Le Rust des cartes et des flux, réglé dans l'application.
pub fn validate_rust(s: &Settings) -> Result<(), String> {
    RUST_CACHE_MB.verifier(s.rust_cache_mb)?;
    binome_core::rust::verifier_crates(&s.rust_crates)
}

impl Borne {
    pub fn verifier(&self, n: u32) -> Result<(), String> {
        if (self.min..=self.max).contains(&n) {
            return Ok(());
        }
        Err(tr!("{} va de {} à {}", dire(self.quoi), self.min, self.max))
    }
}

/// Vérifie les réglages des images et des clips de l'application.
pub fn validate_images(s: &Settings) -> Result<(), String> {
    IMAGE_MAX_MB.verifier(s.image_max_mb)?;
    IMAGE_MAX_COUNT.verifier(s.image_max_count)?;
    CLIP_SECONDS.verifier(s.clip_seconds)?;
    CLIP_FRAMES.verifier(s.clip_frames)
}

/// Vérifie les limites de l'application.
pub fn validate_limits(cpus: Limit, memory: Limit) -> Result<(), String> {
    if matches!(cpus, Limit::Fixed(0)) {
        return Err(tr!("il faut au moins 1 processeur").into());
    }
    if matches!(memory, Limit::Fixed(n) if n < MIN_MEMORY_MB) {
        return Err(tr!("il faut au moins {MIN_MEMORY_MB} Mo de mémoire"));
    }
    Ok(())
}

/// Mémoire minimale que l'ordinateur offre aux conteneurs, en Mo : de quoi
/// lancer un agent.
pub const MIN_MACHINE_MB: u32 = 1024;

/// Vérifie ce que l'ordinateur offre à tous les conteneurs ensemble.
pub fn validate_machine(s: &Settings) -> Result<(), String> {
    if s.machine_cores == Limit::Fixed(0) {
        return Err(tr!("il faut offrir au moins 1 cœur aux conteneurs").into());
    }
    if matches!(s.machine_memory, Limit::Fixed(n) if n < MIN_MACHINE_MB) {
        return Err(tr!(
            "il faut offrir au moins {MIN_MACHINE_MB} Mo aux conteneurs"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_machine_offers_enough_for_one_agent() {
        let avec = |machine_cores, machine_memory| Settings {
            machine_cores,
            machine_memory,
            ..Settings::default()
        };
        for (c, m) in [
            (Limit::Auto, Limit::Auto),
            (Limit::Unlimited, Limit::Unlimited),
            (Limit::Fixed(1), Limit::Fixed(1024)),
        ] {
            assert_eq!(validate_machine(&avec(c, m)), Ok(()));
        }
        let e = validate_machine(&avec(Limit::Fixed(0), Limit::Auto)).unwrap_err();
        assert!(e.contains("1 cœur"));
        let e = validate_machine(&avec(Limit::Auto, Limit::Fixed(1023))).unwrap_err();
        assert!(e.contains("1024 Mo"));
    }

    use super::*;

    #[test]
    fn the_lowest_level_that_replaces_a_setting_wins() {
        assert_eq!(inherit(&1, None, None), (1, Level::Application));
        assert_eq!(inherit(&1, Some(&2), None), (2, Level::Project));
        assert_eq!(inherit(&1, Some(&2), Some(&3)), (3, Level::Agent));
        assert_eq!(inherit(&1, None, Some(&3)), (3, Level::Agent));
        // Revenir à l'héritage : retirer la valeur du niveau.
        assert_eq!(inherit(&"app", None, None).0, "app");
    }

    fn approvals(pairs: &[(ApprovalKind, ApprovalMode)]) -> BTreeMap<ApprovalKind, ApprovalMode> {
        pairs.iter().copied().collect()
    }

    #[test]
    fn every_setting_follows_the_three_levels() {
        let app = Settings {
            relay_limit: 5,
            containers: ContainerPref::Podman,
            cpus: Limit::Fixed(2),
            approvals: approvals(&[(ApprovalKind::Delete, ApprovalMode::First)]),
            network_block: vec!["pub.fr".into()],
            ..Default::default()
        };
        // Rien de remplacé : l'application.
        let e = app.effective(&Overrides::default(), None);
        assert_eq!(e.write_mode, WriteMode::Direct);
        assert_eq!(e.containers, ContainerPref::Podman);
        assert_eq!(e.relay_limit, 5);
        assert_eq!((e.cpus, e.memory), (Limit::Fixed(2), Limit::Auto));
        assert_eq!(e.approval(ApprovalKind::Delete), ApprovalMode::First);
        assert_eq!(e.approval(ApprovalKind::Push), ApprovalMode::Ask);
        assert_eq!(e.network, NetworkMode::Allowlist);
        assert_eq!(e.network_lists, ["fournisseur"]);
        assert_eq!(
            app.effective(&Overrides::default(), Some(&Overrides::default())),
            e
        );

        let project = Overrides {
            write_mode: Some(WriteMode::Suggestion),
            containers: Some(ContainerPref::Off),
            relay_limit: Some(2),
            cpus: Some(Limit::Unlimited),
            memory: Some(Limit::Fixed(512)),
            approvals: approvals(&[(ApprovalKind::Push, ApprovalMode::Auto)]),
            network: Some(NetworkMode::Blocklist),
            network_lists: Some(vec!["npm".into()]),
            network_allow: Some(vec!["a.fr".into()]),
            network_block: None,
            ..Default::default()
        };
        let e = app.effective(&project, None);
        assert_eq!(e.write_mode, WriteMode::Suggestion);
        assert_eq!(e.containers, ContainerPref::Off);
        assert_eq!(e.relay_limit, 2);
        assert_eq!((e.cpus, e.memory), (Limit::Unlimited, Limit::Fixed(512)));
        // Les catégories s'héritent une par une.
        assert_eq!(e.approval(ApprovalKind::Push), ApprovalMode::Auto);
        assert_eq!(e.approval(ApprovalKind::Delete), ApprovalMode::First);
        assert_eq!(e.network, NetworkMode::Blocklist);
        assert_eq!(e.network_lists, ["npm"]);
        assert_eq!(e.network_allow, ["a.fr"]);
        assert_eq!(e.network_block, ["pub.fr"], "hérité de l'application");

        let agent = Overrides {
            write_mode: Some(WriteMode::Direct),
            containers: Some(ContainerPref::Docker),
            relay_limit: None,
            cpus: Some(Limit::Fixed(1)),
            memory: Some(Limit::Auto),
            approvals: approvals(&[(ApprovalKind::Delete, ApprovalMode::Ask)]),
            network: Some(NetworkMode::Unlimited),
            network_lists: None,
            network_allow: Some(vec![]),
            network_block: Some(vec!["b.fr".into()]),
            ..Default::default()
        };
        let e = app.effective(&project, Some(&agent));
        assert_eq!(e.write_mode, WriteMode::Direct);
        assert_eq!(e.containers, ContainerPref::Docker);
        assert_eq!(e.relay_limit, 2);
        assert_eq!((e.cpus, e.memory), (Limit::Fixed(1), Limit::Auto));
        assert_eq!(e.approval(ApprovalKind::Delete), ApprovalMode::Ask);
        assert_eq!(e.approval(ApprovalKind::Push), ApprovalMode::Auto);
        assert_eq!(e.approval(ApprovalKind::Flow), ApprovalMode::Ask);
        assert_eq!(e.network, NetworkMode::Unlimited);
        assert_eq!(e.network_lists, ["npm"], "hérité du projet");
        assert!(e.network_allow.is_empty());
        assert_eq!(e.network_block, ["b.fr"]);
    }

    #[test]
    fn the_observation_delay_is_one_second_and_follows_the_three_levels() {
        assert_eq!(DEFAULT_OBSERVATION_DELAY_MS, 1000);
        let app = Settings::default();
        assert_eq!(app.observation_delay, 1000);
        assert_eq!(
            serde_json::to_value(&app).unwrap()["observationDelay"],
            1000
        );
        let none = Overrides::default();
        assert_eq!(app.effective(&none, None).observation_delay, 1000);
        let project = Overrides {
            observation_delay: Some(300),
            ..Default::default()
        };
        let agent = Overrides {
            observation_delay: Some(5000),
            ..Default::default()
        };
        assert_eq!(app.effective(&project, None).observation_delay, 300);
        assert_eq!(
            app.effective(&project, Some(&agent)).observation_delay,
            5000
        );
        assert_eq!(app.effective(&none, Some(&agent)).observation_delay, 5000);
        assert_eq!(app.effective(&project, Some(&none)).observation_delay, 300);
        assert_eq!(
            serde_json::to_value(&project).unwrap(),
            serde_json::json!({ "observationDelay": 300 })
        );
        // Entre 100 ms et une heure, à chaque niveau.
        let with = |ms| Overrides {
            observation_delay: Some(ms),
            ..Default::default()
        };
        for (ms, ok) in [
            (99, false),
            (100, true),
            (3_600_000, true),
            (3_600_001, false),
        ] {
            assert_eq!(validate_overrides(&with(ms), true).is_ok(), ok, "{ms}");
            assert_eq!(validate_overrides(&with(ms), false).is_ok(), ok, "{ms}");
            assert_eq!(validate_observation_delay(ms).is_ok(), ok, "{ms}");
        }
        assert_eq!(
            validate_observation_delay(99).unwrap_err(),
            "le délai des observations va de 100 ms à 3600000 ms (une heure)"
        );
    }

    #[test]
    fn agents_write_the_projects_methods_and_ask_for_everyones() {
        use ProjectOptions::*;
        let app = Settings::default();
        let modes = |p: &Overrides, a: Option<&Overrides>| {
            let e = app.effective(p, a);
            (
                (e.project_methods, e.approval(ApprovalKind::ProjectMethod)),
                (e.shared_methods, e.approval(ApprovalKind::SharedMethod)),
            )
        };
        let none = Overrides::default();
        assert_eq!(
            modes(&none, None),
            (
                (Autoriser, ApprovalMode::Auto),
                (Demander, ApprovalMode::Ask)
            )
        );
        let projet = Overrides {
            project_methods: Some(Demander),
            shared_methods: Some(Autoriser),
            methods: Some(false),
            ..Overrides::default()
        };
        let inverse = (
            (Demander, ApprovalMode::Ask),
            (Autoriser, ApprovalMode::Auto),
        );
        assert_eq!(modes(&projet, None), inverse);
        assert_eq!(modes(&projet, Some(&none)), inverse);
        assert!(!app.effective(&projet, None).methods);
        let agent = Overrides {
            project_methods: Some(Refuser),
            shared_methods: Some(Refuser),
            methods: Some(true),
            ..Overrides::default()
        };
        assert_eq!(validate_overrides(&agent, true), Ok(()));
        let e = app.effective(&projet, Some(&agent));
        assert_eq!((e.project_methods, e.shared_methods), (Refuser, Refuser));
        assert!(e.methods);
        assert_eq!(
            serde_json::to_value(&agent).unwrap(),
            serde_json::json!({
                "methods": true, "projectMethods": "refuser", "sharedMethods": "refuser"
            })
        );
    }

    #[test]
    fn the_guidance_is_binomes_unless_a_level_writes_its_own() {
        let app = Settings::default();
        assert_eq!(serde_json::to_value(&app).unwrap()["agentGuidance"], "");
        let none = Overrides::default();
        let de = |app: &Settings, p: &Overrides, a: Option<&Overrides>| {
            app.effective(p, a).agent_guidance
        };
        let fautes = binome_langue::donnees::fautes_document(
            DEFAULT_AGENT_GUIDANCE,
            GUIDANCE_EN,
            "crates/binome-store/src/consigne.en.md",
        );
        assert!(fautes.is_empty(), "{}", fautes.join("\n"));
        assert_eq!(de(&app, &none, None), DEFAULT_AGENT_GUIDANCE);
        // Ce qu'elle doit dire : le vrai canevas, pas de banc, les échanges standard.
        for mot in [
            "{humain}",
            "vrai canevas",
            "banc d'essai",
            "essayer_carte",
            "guide_echanges",
        ] {
            assert!(DEFAULT_AGENT_GUIDANCE.contains(mot), "{mot}");
        }
        let app = Settings {
            agent_guidance: "Sois bref.".into(),
            ..Settings::default()
        };
        let niveau = |t: &str| Overrides {
            agent_guidance: Some(t.into()),
            ..Overrides::default()
        };
        assert_eq!(de(&app, &none, None), "Sois bref.");
        let projet = niveau("Projet.");
        let avec_projet =
            "Sois bref.\n\nPour ce projet (cela passe avant ce qui précède) :\n\nProjet.";
        assert_eq!(de(&app, &projet, None), avec_projet);
        assert_eq!(de(&app, &projet, Some(&none)), avec_projet);
        assert_eq!(
            de(&app, &projet, Some(&niveau(" Agent.\n"))),
            format!("{avec_projet}\n\nPour toi (cela passe avant ce qui précède) :\n\nAgent.")
        );
        // Vide à un niveau : il n'ajoute rien.
        assert_eq!(de(&app, &niveau(" "), None), "Sois bref.");
        // Une copie complétée, d'avant que les niveaux s'ajoutent, reste seule.
        assert_eq!(
            de(&app, &niveau("Sois bref. En vers."), None),
            "Sois bref. En vers."
        );
        assert_eq!(
            serde_json::to_value(niveau("x")).unwrap(),
            serde_json::json!({ "agentGuidance": "x" })
        );
        let juste = "é".repeat(MAX_AGENT_GUIDANCE);
        assert_eq!(validate_overrides(&niveau(&juste), true), Ok(()));
        let trop = juste + "é";
        assert_eq!(
            validate_overrides(&niveau(&trop), false).unwrap_err(),
            "la consigne des agents fait 20000 caractères au plus"
        );
    }

    #[test]
    fn knowledge_is_the_projects_and_its_use_the_agents() {
        let app = Settings::default();
        let e = app.effective(&Overrides::default(), None);
        assert_eq!(
            (e.knowledge, e.knowledge_model),
            (Knowledge::On, KnowledgeModel::Auto)
        );
        assert!(e.knowledge_exclude.is_empty());
        assert!(e.knowledge_citations && e.agent_memory);
        assert!(e.methods);
        let projet: Overrides = serde_json::from_value(serde_json::json!({
            "knowledge": "off", "knowledgeModel": "off", "knowledgeExclude": ["brouillons"],
            "knowledgeCitations": false, "agentMemory": false,
        }))
        .unwrap();
        assert_eq!(validate_overrides(&projet, false), Ok(()));
        let e = app.effective(&projet, None);
        assert_eq!(
            (e.knowledge, e.knowledge_model),
            (Knowledge::Off, KnowledgeModel::Off)
        );
        assert_eq!(e.knowledge_exclude, ["brouillons"]);
        assert!(!e.knowledge_citations && !e.agent_memory);
        let agent = Overrides {
            knowledge_citations: Some(true),
            agent_memory: Some(true),
            ..Default::default()
        };
        assert_eq!(validate_overrides(&agent, true), Ok(()));
        let e = app.effective(&projet, Some(&agent));
        assert!(e.knowledge_citations && e.agent_memory);
        for (nom, o) in [
            (
                "knowledge",
                Overrides {
                    knowledge: Some(Knowledge::On),
                    ..Default::default()
                },
            ),
            (
                "knowledgeModel",
                Overrides {
                    knowledge_model: Some(KnowledgeModel::Auto),
                    ..Default::default()
                },
            ),
            (
                "knowledgeExclude",
                Overrides {
                    knowledge_exclude: Some(Vec::new()),
                    ..Default::default()
                },
            ),
        ] {
            assert_eq!(
                validate_overrides(&o, true),
                Err(format!("le réglage {nom} n'existe pas pour un agent"))
            );
        }
    }

    #[test]
    fn excluded_patterns_are_checked() {
        let n = |n: usize| vec!["a".to_string(); n];
        assert_eq!(validate_knowledge_exclude(&n(50)), Ok(()));
        assert!(validate_knowledge_exclude(&n(51)).is_err());
        let mauvais = Overrides {
            knowledge_exclude: Some(vec!["a{b".into()]),
            ..Default::default()
        };
        assert!(validate_overrides(&mauvais, false).is_err());
    }

    #[test]
    fn the_place_of_the_code_versions_is_the_projects() {
        let app = Settings::default();
        assert_eq!(app.reserve_minutes, 60);
        assert_eq!(app.code_history, 300);
        let ancien: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(ancien.code_history, 300);
        let rien = Overrides::default();
        assert_eq!(app.effective(&rien, None).code_history, 300);
        let projet = Overrides {
            code_history: Some(0),
            ..Default::default()
        };
        let court = Overrides {
            reserve_minutes: Some(5),
            ..Default::default()
        };
        assert_eq!(app.effective(&court, None).reserve_minutes, 5);
        assert_eq!(
            validate_overrides(&court, true).unwrap_err(),
            "le réglage reserveMinutes n'existe pas pour un agent"
        );
        assert_eq!(app.effective(&projet, None).code_history, 0);
        assert_eq!(
            serde_json::to_value(&projet).unwrap(),
            serde_json::json!({ "codeHistory": 0 })
        );
        assert_eq!(validate_overrides(&projet, false), Ok(()));
        assert_eq!(
            validate_overrides(&projet, true).unwrap_err(),
            "le réglage codeHistory n'existe pas pour un agent"
        );
        let trop = Overrides {
            code_history: Some(100_001),
            ..Default::default()
        };
        assert_eq!(
            validate_overrides(&trop, false).unwrap_err(),
            "la place des versions du code (en Mo) va de 0 à 100000"
        );
    }

    #[test]
    fn the_bus_rate_is_fifty_events_a_second_and_follows_the_three_levels() {
        assert_eq!(DEFAULT_BUS_RATE, 50);
        let app = Settings::default();
        assert_eq!(app.bus_rate, 50);
        assert_eq!(serde_json::to_value(&app).unwrap()["busRate"], 50);
        let none = Overrides::default();
        assert_eq!(app.effective(&none, None).bus_rate, 50);
        let project = Overrides {
            bus_rate: Some(10),
            ..Default::default()
        };
        let agent = Overrides {
            bus_rate: Some(200),
            ..Default::default()
        };
        assert_eq!(app.effective(&project, None).bus_rate, 10);
        assert_eq!(app.effective(&project, Some(&agent)).bus_rate, 200);
        assert_eq!(app.effective(&none, Some(&agent)).bus_rate, 200);
        assert_eq!(
            serde_json::to_value(&project).unwrap(),
            serde_json::json!({ "busRate": 10 })
        );
        // De 1 à 1000 par seconde, à chaque niveau.
        let with = |n| Overrides {
            bus_rate: Some(n),
            ..Default::default()
        };
        for (n, ok) in [(0, false), (1, true), (1000, true), (1001, false)] {
            assert_eq!(validate_overrides(&with(n), true).is_ok(), ok, "{n}");
            assert_eq!(validate_overrides(&with(n), false).is_ok(), ok, "{n}");
            assert_eq!(validate_bus_rate(n).is_ok(), ok, "{n}");
        }
        assert_eq!(
            validate_bus_rate(0).unwrap_err(),
            "le débit du bus des cartes va de 1 à 1000 événements par seconde"
        );
    }

    #[test]
    fn an_agent_works_in_the_project_unless_a_level_gives_it_a_copy() {
        let app = Settings::default();
        let rien = Overrides::default();
        assert_eq!(app.effective(&rien, None).workspace, Workspace::Shared);
        let copie = Overrides {
            workspace: Some(Workspace::Copy),
            ..Default::default()
        };
        assert_eq!(app.effective(&copie, None).workspace, Workspace::Copy);
        let e = app.effective(&copie, Some(&rien));
        assert_eq!(e.workspace, Workspace::Copy, "l'agent hérite");
        let ici = Overrides {
            workspace: Some(Workspace::Shared),
            ..Default::default()
        };
        let e = app.effective(&copie, Some(&ici));
        assert_eq!(e.workspace, Workspace::Shared);
        assert_eq!(
            serde_json::to_value(&copie).unwrap(),
            serde_json::json!({ "workspace": "copy" })
        );
        assert!(validate_overrides(&copie, true).is_ok());
    }

    #[test]
    fn learning_is_off_until_a_level_turns_it_on() {
        let lire = |v: serde_json::Value| serde_json::from_value::<Overrides>(v).unwrap();
        let ancien: Settings = serde_json::from_str("{}").unwrap();
        let rien = Overrides::default();
        assert_eq!(ancien.effective(&rien, None).apprentissage.consigne(), "");
        let app = Settings {
            explain_level: ExplainLevel::Short,
            try_first: true,
            ..Default::default()
        };
        let e = |projet: &Overrides, agent| app.effective(projet, agent).apprentissage;
        let r = |n, essaie, confiance| Reglages {
            explain_level: Some(n),
            try_first: Some(essaie),
            confidence_badge: Some(confiance),
        };
        assert_eq!(e(&rien, None), r(ExplainLevel::Short, true, false));
        let projet = lire(serde_json::json!({
            "explainLevel": "beginner", "tryFirst": false, "confidenceBadge": true
        }));
        assert_eq!(e(&projet, None), r(ExplainLevel::Beginner, false, true));
        let agent = lire(serde_json::json!({
            "explainLevel": "off", "tryFirst": true, "confidenceBadge": false
        }));
        assert_eq!(validate_overrides(&agent, true), Ok(()));
        assert_eq!(e(&projet, Some(&agent)), r(ExplainLevel::Off, true, false));
        assert_eq!(
            e(&projet, Some(&rien)),
            r(ExplainLevel::Beginner, false, true)
        );
    }

    #[test]
    fn a_project_model_never_changes_what_is_already_chosen() {
        let voulus = Reglages {
            explain_level: Some(ExplainLevel::Beginner),
            try_first: Some(true),
            confidence_badge: None,
        };
        let mut o = Overrides {
            explain_level: Some(ExplainLevel::Off),
            ..Default::default()
        };
        let change = o.apprendre(&voulus);
        assert_eq!(
            change,
            Reglages {
                try_first: Some(true),
                ..Default::default()
            }
        );
        assert_eq!(
            (o.explain_level, o.try_first, o.confidence_badge),
            (Some(ExplainLevel::Off), Some(true), None)
        );
        assert!(o.apprendre(&voulus).est_vide());
    }

    #[test]
    fn project_options_are_asked_unless_a_level_says_otherwise() {
        use ProjectOptions::*;
        let niveau = |p| Overrides {
            project_options: p,
            // Ce réglage ne passe pas par les autres approbations.
            approvals: approvals(&[(ApprovalKind::ProjectOptions, ApprovalMode::First)]),
            ..Default::default()
        };
        let ancien: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(ancien.project_options, Demander);
        let app = Settings {
            project_options: Refuser,
            ..Default::default()
        };
        for (s, projet, agent, attendu, mode) in [
            (&ancien, None, None, Demander, ApprovalMode::Ask),
            (&app, None, None, Refuser, ApprovalMode::Ask),
            (&app, Some(Autoriser), None, Autoriser, ApprovalMode::Auto),
            (
                &app,
                Some(Autoriser),
                Some(Demander),
                Demander,
                ApprovalMode::Ask,
            ),
            (&app, None, Some(Autoriser), Autoriser, ApprovalMode::Auto),
        ] {
            let e = s.effective(&niveau(projet), Some(&niveau(agent)));
            assert_eq!(e.project_options, attendu);
            assert_eq!(e.approval(ApprovalKind::ProjectOptions), mode);
        }
        assert_eq!(
            serde_json::to_value(Overrides {
                project_options: Some(Autoriser),
                ..Default::default()
            })
            .unwrap(),
            serde_json::json!({ "projectOptions": "autoriser" })
        );
        assert_eq!(validate_overrides(&niveau(Some(Refuser)), true), Ok(()));
        assert_eq!(
            serde_json::to_value(Settings::default()).unwrap()["projectOptions"],
            "demander"
        );
    }

    #[test]
    fn a_project_gets_its_own_container_only_when_asked() {
        let app = Settings::default();
        let projet = |v: Option<bool>| Overrides {
            project_container: v,
            ..Default::default()
        };
        let choisi = |app: &Settings, v| app.effective(&projet(v), None).project_container;
        assert!(!choisi(&app, None));
        assert!(choisi(&app, Some(true)));
        let partout = Settings {
            project_container: true,
            ..Settings::default()
        };
        assert!(choisi(&partout, None));
        assert!(!choisi(&partout, Some(false)));
        assert_eq!(validate_overrides(&projet(Some(true)), false), Ok(()));
        let refus = validate_overrides(&projet(Some(true)), true).unwrap_err();
        assert!(refus.contains("projectContainer"), "{refus}");
        assert_eq!(
            serde_json::to_value(projet(Some(true))).unwrap(),
            serde_json::json!({ "projectContainer": true })
        );
    }

    #[test]
    fn a_project_gets_a_stronger_barrier_only_when_asked() {
        let projet = |v: Option<bool>| Overrides {
            strong_barrier: v,
            ..Default::default()
        };
        let choisi = |app: &Settings, v| app.effective(&projet(v), None).strong_barrier;
        assert!(!choisi(&Settings::default(), None));
        assert!(choisi(&Settings::default(), Some(true)));
        let partout = Settings {
            strong_barrier: true,
            ..Settings::default()
        };
        assert!(choisi(&partout, None) && !choisi(&partout, Some(false)));
        assert_eq!(validate_overrides(&projet(Some(true)), false), Ok(()));
        let refus = validate_overrides(&projet(Some(false)), true).unwrap_err();
        assert!(refus.contains("strongBarrier"), "{refus}");
    }

    #[test]
    fn a_project_gets_fast_virtual_machines_only_when_asked() {
        let projet = |kvm: Option<bool>| Overrides {
            kvm,
            ..Default::default()
        };
        let choisi = |app: &Settings, v| app.effective(&projet(v), None).kvm;
        assert!(!choisi(&Settings::default(), None));
        assert!(choisi(&Settings::default(), Some(true)));
        let partout = Settings {
            kvm: true,
            ..Settings::default()
        };
        assert!(choisi(&partout, None) && !choisi(&partout, Some(false)));
        assert_eq!(validate_overrides(&projet(Some(true)), false), Ok(()));
        // Un agent seul ne le reçoit pas : c'est au projet.
        let refus = validate_overrides(&projet(Some(true)), true).unwrap_err();
        assert!(refus.contains("kvm"), "{refus}");
    }

    #[test]
    fn a_window_stays_in_its_card_unless_the_human_opens_the_desktop() {
        let app = Settings::default();
        let e = app.effective(&Overrides::default(), None);
        assert_eq!(
            (e.graphic_apps, e.nested_podman),
            (GraphicApps::Card, false)
        );
        let projet: Overrides = serde_json::from_value(
            serde_json::json!({ "graphicApps": "desktop", "nestedPodman": true }),
        )
        .unwrap();
        let agent = Overrides {
            graphic_apps: Some(GraphicApps::DesktopX11),
            ..Default::default()
        };
        let e = app.effective(&projet, Some(&agent));
        assert_eq!(
            (e.graphic_apps, e.nested_podman),
            (GraphicApps::DesktopX11, true)
        );
        assert_eq!(
            app.effective(&projet, None).graphic_apps,
            GraphicApps::Desktop
        );
        assert_eq!(validate_overrides(&agent, true), Ok(()));
        assert_eq!(validate_overrides(&projet, false), Ok(()));
        assert!(
            validate_overrides(&projet, true)
                .unwrap_err()
                .contains("nestedPodman")
        );
        assert_eq!(
            serde_json::to_value(&agent).unwrap(),
            serde_json::json!({ "graphicApps": "desktopX11" })
        );
    }

    #[test]
    fn the_browser_follows_the_network_rules_unless_a_level_says_otherwise() {
        let app = Settings::default();
        let e = app.effective(&Overrides::default(), None);
        assert_eq!(e.browser, BrowserAccess::Rules, "le plus sûr qui serve");
        let avec = |browser| Overrides {
            browser: Some(browser),
            ..Default::default()
        };
        let (projet, agent) = (avec(BrowserAccess::Open), avec(BrowserAccess::Off));
        assert_eq!(app.effective(&projet, None).browser, BrowserAccess::Open);
        assert_eq!(
            app.effective(&projet, Some(&agent)).browser,
            BrowserAccess::Off
        );
        assert_eq!(validate_overrides(&agent, true), Ok(()));
        assert_eq!(
            serde_json::to_value(&projet).unwrap(),
            serde_json::json!({ "browser": "open" })
        );
    }

    #[test]
    fn card_settings_come_from_the_application_or_the_project() {
        use binome_core::cartes::CardNetwork;
        let app = Settings::default();
        let e = app.effective(&Overrides::default(), None);
        assert_eq!(e.card_network, CardNetwork::Ask, "le plus sûr");
        assert!(e.card_history, "l'historique est activé");
        let app = Settings {
            card_network: CardNetwork::None,
            card_history: false,
            ..Default::default()
        };
        let e = app.effective(&Overrides::default(), None);
        assert_eq!((e.card_network, e.card_history), (CardNetwork::None, false));
        let project = Overrides {
            card_network: Some(CardNetwork::All),
            card_history: Some(true),
            ..Default::default()
        };
        let e = app.effective(&project, None);
        assert_eq!((e.card_network, e.card_history), (CardNetwork::All, true));
        // L'agent n'y a pas de mot.
        let agent = Overrides {
            card_network: Some(CardNetwork::None),
            card_history: Some(false),
            ..Default::default()
        };
        assert_eq!(app.effective(&project, Some(&agent)), e);
        assert_eq!(
            serde_json::to_value(&project).unwrap(),
            serde_json::json!({ "cardNetwork": "all", "cardHistory": true })
        );
        for (o, name) in [
            (
                Overrides {
                    card_network: Some(CardNetwork::Ask),
                    ..Default::default()
                },
                "cardNetwork",
            ),
            (
                Overrides {
                    card_history: Some(false),
                    ..Default::default()
                },
                "cardHistory",
            ),
        ] {
            assert_eq!(validate_overrides(&o, false), Ok(()));
            assert_eq!(
                validate_overrides(&o, true).unwrap_err(),
                format!("le réglage {name} n'existe pas pour un agent")
            );
        }
    }

    #[test]
    fn backups_are_set_by_the_application_or_the_project() {
        let app = Settings::default();
        let project = Overrides {
            backup_every: Some(6),
            backup_files: Some(false),
            ..Default::default()
        };
        let e = app.effective(&project, None);
        assert_eq!((e.backup_every, e.backup_files), (6, false));
        let e = app.effective(&Overrides::default(), Some(&project));
        assert_eq!((e.backup_every, e.backup_files), (24, true), "pas l'agent");
        assert_eq!(
            serde_json::to_value(&project).unwrap(),
            serde_json::json!({ "backupEvery": 6, "backupFiles": false })
        );
        assert_eq!(validate_overrides(&project, false), Ok(()));
        for (json, nom) in [
            (r#"{"backupEvery":1}"#, "backupEvery"),
            (r#"{"backupFiles":true}"#, "backupFiles"),
        ] {
            let o: Overrides = serde_json::from_str(json).unwrap();
            assert_eq!(
                validate_overrides(&o, true).unwrap_err(),
                format!("le réglage {nom} n'existe pas pour un agent")
            );
        }
        let trop: Overrides = serde_json::from_str(r#"{"backupEvery":8761}"#).unwrap();
        assert!(validate_overrides(&trop, false).is_err());
    }

    #[test]
    fn who_signs_and_what_reaches_the_pc_are_set_by_the_application_or_the_project() {
        let mut app = Settings::default();
        let none = Overrides::default();
        let e = app.effective(&none, None);
        assert_eq!(e.git_identity, None);
        assert!(!e.terminal_pc && !e.code_diagnostics);
        let qui = |n: &str| GitIdentity::new(n, "a@b").unwrap();
        app.git_identity = Some(qui("Appli"));
        app.terminal_pc = true;
        app.code_diagnostics = true;
        let e = app.effective(&none, None);
        assert_eq!(e.git_identity, Some(qui("Appli")));
        assert!(e.terminal_pc && e.code_diagnostics);
        let project = Overrides {
            git_identity: Some(qui("Projet")),
            terminal_pc: Some(false),
            code_diagnostics: Some(false),
            ..Default::default()
        };
        validate_overrides(&project, false).unwrap();
        let e = app.effective(&project, None);
        assert_eq!(e.git_identity, Some(qui("Projet")));
        assert!(!e.terminal_pc && !e.code_diagnostics);
        assert_eq!(
            serde_json::to_value(&project).unwrap(),
            serde_json::json!({
                "gitIdentity": { "name": "Projet", "email": "a@b" },
                "terminalPc": false, "codeDiagnostics": false
            })
        );
        for (json, nom) in [
            (
                r#"{"gitIdentity":{"name":"A","email":"a@b"}}"#,
                "gitIdentity",
            ),
            (r#"{"terminalPc":true}"#, "terminalPc"),
            (r#"{"codeDiagnostics":true}"#, "codeDiagnostics"),
        ] {
            let o: Overrides = serde_json::from_str(json).unwrap();
            assert_eq!(
                validate_overrides(&o, true).unwrap_err(),
                format!("le réglage {nom} n'existe pas pour un agent")
            );
        }
        let faux: Overrides =
            serde_json::from_str(r#"{"gitIdentity":{"name":"A","email":"x"}}"#).unwrap();
        assert!(
            validate_overrides(&faux, false)
                .unwrap_err()
                .contains("e-mail")
        );
    }

    #[test]
    fn the_drop_folder_comes_from_the_application_or_the_project() {
        let app = Settings::default();
        let none = Overrides::default();
        assert_eq!(app.effective(&none, None).drop_folder, "deposes");
        let project = Overrides {
            drop_folder: Some("medias".into()),
            ..Default::default()
        };
        assert_eq!(app.effective(&project, None).drop_folder, "medias");
        // L'humain dépose : l'agent n'y a pas de mot.
        let agent = Overrides {
            drop_folder: Some("ailleurs".into()),
            ..Default::default()
        };
        assert_eq!(app.effective(&project, Some(&agent)).drop_folder, "medias");
        assert_eq!(
            serde_json::to_value(&project).unwrap(),
            serde_json::json!({ "dropFolder": "medias" })
        );
        assert_eq!(validate_overrides(&project, false), Ok(()));
        assert_eq!(
            validate_overrides(&agent, true).unwrap_err(),
            "le réglage dropFolder n'existe pas pour un agent"
        );
        let mauvais = Overrides {
            drop_folder: Some("../x".into()),
            ..Default::default()
        };
        assert!(
            validate_overrides(&mauvais, false)
                .unwrap_err()
                .starts_with("le dossier des fichiers déposés")
        );
    }

    #[test]
    fn voice_settings_come_from_the_application_or_the_project() {
        let app = Settings {
            voice_engine: VoiceEngine::Tool,
            voice_model: "whisper-small".into(),
            voice_language: "fr".into(),
            voice_auto_send: true,
            ..Default::default()
        };
        let e = app.effective(&Overrides::default(), None);
        assert_eq!(e.voice_engine, VoiceEngine::Tool);
        assert_eq!(e.voice_model, "whisper-small");
        assert_eq!(e.voice_language, "fr");
        assert!(e.voice_auto_send);
        let project = Overrides {
            voice_engine: Some(VoiceEngine::Off),
            voice_model: Some("auto".into()),
            voice_language: Some("en".into()),
            voice_auto_send: Some(false),
            ..Default::default()
        };
        let e = app.effective(&project, None);
        assert_eq!(e.voice_engine, VoiceEngine::Off);
        assert_eq!(e.voice_model, "auto");
        assert_eq!(e.voice_language, "en");
        assert!(!e.voice_auto_send);
        // L'agent n'y a pas de mot.
        let agent = Overrides {
            voice_engine: Some(VoiceEngine::Binome),
            voice_model: Some("x".into()),
            voice_language: Some("de".into()),
            voice_auto_send: Some(true),
            ..Default::default()
        };
        assert_eq!(app.effective(&project, Some(&agent)), e);
        assert_eq!(
            serde_json::to_value(&project).unwrap(),
            serde_json::json!({
                "voiceEngine": "off", "voiceModel": "auto",
                "voiceLanguage": "en", "voiceAutoSend": false
            })
        );
    }

    #[test]
    fn la_lecture_se_regle_jusqu_a_l_agent() {
        let s = Settings::default();
        let o = |v: serde_json::Value| serde_json::from_value::<Overrides>(v).unwrap();
        let projet = o(serde_json::json!({
            "speech": "auto", "speechVoice": "st:m1", "speechSpeed": 120,
            "speechLanguage": "fr", "voiceReply": true,
        }));
        assert_eq!(validate_overrides(&projet, false), Ok(()));
        let e = s.effective(&projet, None);
        assert_eq!((e.speech, e.speech_speed), (Speech::Auto, 120));
        assert_eq!(
            (e.speech_voice.as_str(), e.speech_language.as_str()),
            ("st:m1", "fr")
        );
        assert!(e.voice_reply);
        let agent = o(serde_json::json!({
            "speech": "off", "speechVoice": "st:f2", "speechSpeed": 80,
        }));
        assert_eq!(validate_overrides(&agent, true), Ok(()));
        let e = s.effective(&projet, Some(&agent));
        assert_eq!((e.speech, e.speech_speed), (Speech::Off, 80));
        assert_eq!(
            (e.speech_voice.as_str(), e.speech_language.as_str()),
            ("st:f2", "fr")
        );
        for (cle, valeur) in [
            ("speechLanguage", serde_json::json!("fr")),
            ("voiceReply", serde_json::json!(true)),
        ] {
            let a = o(serde_json::json!({ cle: valeur }));
            assert_eq!(
                validate_overrides(&a, true),
                Err(format!("le réglage {cle} n'existe pas pour un agent"))
            );
            // L'agent n'y a pas de mot.
            assert_eq!(s.effective(&projet, Some(&a)), s.effective(&projet, None));
        }
        for faux in [
            serde_json::json!({ "speechVoice": "É" }),
            serde_json::json!({ "speechSpeed": 0 }),
            serde_json::json!({ "speechLanguage": "français" }),
        ] {
            assert!(
                validate_overrides(&o(faux.clone()), false).is_err(),
                "{faux}"
            );
        }
    }

    #[test]
    fn la_conversation_vocale_se_regle_par_projet() {
        let s = Settings::default();
        let o: Overrides = serde_json::from_value(serde_json::json!({
            "voicePause": 2000, "voiceDelay": 0, "voiceCondenser": "ollama/petit",
            "voiceBusy": "interrupt", "voiceSensitivity": "low",
        }))
        .unwrap();
        assert_eq!(validate_overrides(&o, false), Ok(()));
        let e = s.effective(&o, None);
        assert_eq!((e.voice_pause, e.voice_delay), (2000, 0));
        assert_eq!(e.voice_condenser, "ollama/petit");
        assert_eq!(e.voice_busy, VoiceBusy::Interrupt);
        assert_eq!(e.voice_sensitivity, VoiceSensitivity::Low);
        let e = s.effective(&Overrides::default(), Some(&o));
        assert_eq!((e.voice_pause, e.voice_busy), (800, VoiceBusy::Wait));
        for (cle, valeur, faux) in [
            ("voicePause", serde_json::json!(1000), serde_json::json!(1)),
            (
                "voiceDelay",
                serde_json::json!(0),
                serde_json::json!(10_001),
            ),
            (
                "voiceCondenser",
                serde_json::json!(""),
                serde_json::json!("x"),
            ),
        ] {
            let lire = |v: &serde_json::Value| {
                serde_json::from_value::<Overrides>(serde_json::json!({ cle: v })).unwrap()
            };
            assert_eq!(validate_overrides(&lire(&valeur), false), Ok(()));
            assert!(
                validate_overrides(&lire(&valeur), true)
                    .unwrap_err()
                    .contains(cle)
            );
            assert!(validate_overrides(&lire(&faux), false).is_err(), "{cle}");
        }
        for (cle, valeur) in [("voiceBusy", "wait"), ("voiceSensitivity", "high")] {
            let o: Overrides = serde_json::from_value(serde_json::json!({ cle: valeur })).unwrap();
            assert!(validate_overrides(&o, true).unwrap_err().contains(cle));
        }
    }

    #[test]
    fn voice_settings_do_not_exist_for_an_agent_and_are_checked() {
        let cases = [
            (
                Overrides {
                    voice_engine: Some(VoiceEngine::Off),
                    ..Default::default()
                },
                "voiceEngine",
            ),
            (
                Overrides {
                    voice_model: Some("auto".into()),
                    ..Default::default()
                },
                "voiceModel",
            ),
            (
                Overrides {
                    voice_language: Some("fr".into()),
                    ..Default::default()
                },
                "voiceLanguage",
            ),
            (
                Overrides {
                    voice_auto_send: Some(true),
                    ..Default::default()
                },
                "voiceAutoSend",
            ),
        ];
        for (o, name) in cases {
            assert_eq!(validate_overrides(&o, false), Ok(()));
            assert_eq!(
                validate_overrides(&o, true).unwrap_err(),
                format!("le réglage {name} n'existe pas pour un agent")
            );
        }
        let bad_language = Overrides {
            voice_language: Some("FR".into()),
            ..Default::default()
        };
        assert!(
            validate_overrides(&bad_language, false)
                .unwrap_err()
                .contains("langue")
        );
        let bad_model = Overrides {
            voice_model: Some("A".into()),
            ..Default::default()
        };
        assert!(
            validate_overrides(&bad_model, false)
                .unwrap_err()
                .contains("modèle")
        );
    }

    #[test]
    fn every_approval_asks_by_default() {
        let s = Settings::default();
        for kind in ApprovalKind::ALL {
            assert_eq!(s.approval(kind), ApprovalMode::Ask, "{kind:?}");
        }
        let s = Settings {
            approvals: approvals(&[(ApprovalKind::Network, ApprovalMode::Auto)]),
            ..Default::default()
        };
        assert_eq!(s.approval(ApprovalKind::Network), ApprovalMode::Auto);
        assert_eq!(s.approval(ApprovalKind::Permission), ApprovalMode::Ask);
    }

    #[test]
    fn overrides_are_written_flat_and_absent_when_inherited() {
        assert_eq!(
            serde_json::to_value(Overrides::default()).unwrap(),
            serde_json::json!({})
        );
        let o = Overrides {
            write_mode: Some(WriteMode::Suggestion),
            cpus: Some(Limit::Fixed(3)),
            memory: Some(Limit::Unlimited),
            approvals: approvals(&[(ApprovalKind::Delete, ApprovalMode::First)]),
            ..Default::default()
        };
        let json = serde_json::to_value(&o).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "writeMode": "suggestion", "cpus": 3, "memory": "none",
                "approvals": { "delete": "first" }
            })
        );
        assert_eq!(serde_json::from_value::<Overrides>(json).unwrap(), o);
    }

    #[test]
    fn limits_read_auto_none_or_a_number() {
        for (text, limit) in [
            ("\"auto\"", Limit::Auto),
            ("\"none\"", Limit::Unlimited),
            ("12", Limit::Fixed(12)),
        ] {
            assert_eq!(serde_json::from_str::<Limit>(text).unwrap(), limit);
            assert_eq!(serde_json::to_string(&limit).unwrap(), text);
        }
        assert!(serde_json::from_str::<Limit>("\"beaucoup\"").is_err());
        assert!(serde_json::from_str::<Limit>("-1").is_err());
    }

    #[test]
    fn approval_names_are_the_ones_of_the_documentation() {
        let names: Vec<String> = ApprovalKind::ALL
            .iter()
            .map(|k| {
                serde_json::to_value(k)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect();
        assert_eq!(
            names,
            [
                "permission",
                "delete",
                "commit",
                "push",
                "pull",
                "network",
                "flow",
                "card",
                "merge",
                "backend",
                "image"
            ]
        );
        for (mode, text) in [
            (ApprovalMode::Ask, "ask"),
            (ApprovalMode::First, "first"),
            (ApprovalMode::Auto, "auto"),
        ] {
            assert_eq!(serde_json::to_value(mode).unwrap(), text);
        }
    }

    #[test]
    fn the_cpu_limit_is_half_the_cores_by_default() {
        assert_eq!(cpus_arg(Limit::Auto, 8).as_deref(), Some("4"));
        assert_eq!(cpus_arg(Limit::Auto, 7).as_deref(), Some("3"));
        assert_eq!(cpus_arg(Limit::Auto, 1).as_deref(), Some("1"));
        assert_eq!(cpus_arg(Limit::Auto, 0).as_deref(), Some("1"));
        assert_eq!(cpus_arg(Limit::Fixed(6), 8).as_deref(), Some("6"));
        assert_eq!(cpus_arg(Limit::Unlimited, 8), None);
    }

    #[test]
    fn the_memory_limit_is_four_gigabytes_by_default() {
        assert_eq!(memory_arg(Limit::Auto).as_deref(), Some("4096m"));
        assert_eq!(memory_arg(Limit::Fixed(512)).as_deref(), Some("512m"));
        assert_eq!(memory_arg(Limit::Unlimited), None);
    }

    #[test]
    fn limits_are_checked() {
        assert_eq!(validate_limits(Limit::Auto, Limit::Auto), Ok(()));
        assert_eq!(validate_limits(Limit::Fixed(1), Limit::Fixed(64)), Ok(()));
        assert_eq!(validate_limits(Limit::Unlimited, Limit::Unlimited), Ok(()));
        assert_eq!(
            validate_limits(Limit::Fixed(0), Limit::Auto).unwrap_err(),
            "il faut au moins 1 processeur"
        );
        assert_eq!(
            validate_limits(Limit::Auto, Limit::Fixed(63)).unwrap_err(),
            "il faut au moins 64 Mo de mémoire"
        );
    }

    #[test]
    fn an_agent_cannot_replace_a_project_setting() {
        let relay = Overrides {
            relay_limit: Some(3),
            ..Default::default()
        };
        assert_eq!(validate_overrides(&relay, false), Ok(()));
        assert_eq!(
            validate_overrides(&relay, true).unwrap_err(),
            "le réglage relayLimit n'existe pas pour un agent"
        );
        let cpus = Overrides {
            cpus: Some(Limit::Fixed(0)),
            ..Default::default()
        };
        assert!(validate_overrides(&cpus, false).is_err());
        let memory = Overrides {
            memory: Some(Limit::Fixed(10)),
            ..Default::default()
        };
        assert!(validate_overrides(&memory, true).is_err());
        assert_eq!(validate_overrides(&Overrides::default(), true), Ok(()));
    }

    #[test]
    fn the_context_settings_are_flat_and_checked_at_both_levels() {
        let o = Overrides {
            context_max: Some(32_000),
            compact_at: Some(90),
            ..Default::default()
        };
        let json = serde_json::to_value(&o).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "contextMax": 32000, "compactAt": 90 })
        );
        assert_eq!(serde_json::from_value::<Overrides>(json).unwrap(), o);
        assert_eq!(validate_overrides(&o, false), Ok(()));
        assert_eq!(validate_overrides(&o, true), Ok(()));
        for agent in [false, true] {
            let bad_max = Overrides {
                context_max: Some(12),
                ..Default::default()
            };
            assert!(validate_overrides(&bad_max, agent).is_err());
            let bad_pct = Overrides {
                compact_at: Some(101),
                ..Default::default()
            };
            assert!(validate_overrides(&bad_pct, agent).is_err());
        }
    }

    #[test]
    fn image_limits_come_from_the_application_or_the_project_and_are_bounded() {
        let app = Settings::default();
        assert_eq!(validate_images(&app), Ok(()));
        let e = app.effective(&Overrides::default(), None);
        assert_eq!(
            (
                e.image_max_mb,
                e.image_max_count,
                e.clip_seconds,
                e.clip_frames
            ),
            (5, 8, 5, 4)
        );
        assert_eq!(app.capture_shortcut, "Ctrl+Alt+C");
        let tous = Overrides {
            image_max_mb: Some(2),
            image_max_count: Some(3),
            clip_seconds: Some(9),
            clip_frames: Some(6),
            ..Default::default()
        };
        assert_eq!(validate_overrides(&tous, false), Ok(()));
        let e = app.effective(&tous, None);
        assert_eq!(
            (
                e.image_max_mb,
                e.image_max_count,
                e.clip_seconds,
                e.clip_frames
            ),
            (2, 3, 9, 6)
        );
        // Ces réglages n'existent pas pour un agent, qui n'y change rien.
        assert_eq!(
            app.effective(&Overrides::default(), Some(&tous))
                .image_max_mb,
            5
        );

        type Cas = (
            &'static str,
            fn(&mut Overrides, u32),
            fn(&mut Settings, u32),
            u32,
            u32,
        );
        let cas: [Cas; 4] = [
            (
                "imageMaxMb",
                |o, n| o.image_max_mb = Some(n),
                |s, n| s.image_max_mb = n,
                1,
                20,
            ),
            (
                "imageMaxCount",
                |o, n| o.image_max_count = Some(n),
                |s, n| s.image_max_count = n,
                1,
                20,
            ),
            (
                "clipSeconds",
                |o, n| o.clip_seconds = Some(n),
                |s, n| s.clip_seconds = n,
                1,
                30,
            ),
            (
                "clipFrames",
                |o, n| o.clip_frames = Some(n),
                |s, n| s.clip_frames = n,
                2,
                20,
            ),
        ];
        for (nom, projet, application, min, max) in cas {
            for (n, bon) in [(min, true), (max, true), (min - 1, false), (max + 1, false)] {
                let mut o = Overrides::default();
                projet(&mut o, n);
                let mut s = Settings::default();
                application(&mut s, n);
                assert_eq!(validate_overrides(&o, false).is_ok(), bon, "{nom} {n}");
                assert_eq!(validate_images(&s).is_ok(), bon, "{nom} {n}");
            }
            let mut o = Overrides::default();
            projet(&mut o, min);
            let e = validate_overrides(&o, true).unwrap_err();
            assert!(e.contains(nom), "{e}");
        }
        assert_eq!(
            CLIP_FRAMES.verifier(1).unwrap_err(),
            "le nombre d'images d'un clip va de 2 à 20"
        );
    }

    #[test]
    fn a_shown_version_follows_the_application_then_the_project() {
        let app = Settings::default();
        let vus = |e: Effective| {
            (
                e.preview_first,
                e.preview_tests,
                e.preview_pending,
                e.tests_guard,
                e.defect_minutes,
            )
        };
        let rien = Overrides::default();
        assert_eq!(
            vus(app.effective(&rien, None)),
            (true, PreviewTests::Now, 1, true, 5)
        );
        let projet = Overrides {
            preview_first: Some(false),
            tests_guard: Some(false),
            defect_minutes: Some(0),
            preview_tests: Some(PreviewTests::After),
            preview_pending: Some(10),
            ..Default::default()
        };
        assert_eq!(
            vus(app.effective(&projet, None)),
            (false, PreviewTests::After, 10, false, 0)
        );
        assert_eq!(
            serde_json::to_value(&projet).unwrap(),
            serde_json::json!({ "previewFirst": false, "previewTests": "after", "previewPending": 10, "testsGuard": false, "defectMinutes": 0 })
        );
        assert_eq!(validate_overrides(&projet, false), Ok(()));
        for (json, nom) in [
            (r#"{"previewFirst":true}"#, "previewFirst"),
            (r#"{"previewTests":"off"}"#, "previewTests"),
            (r#"{"previewPending":2}"#, "previewPending"),
            (r#"{"testsGuard":true}"#, "testsGuard"),
            (r#"{"defectMinutes":1}"#, "defectMinutes"),
        ] {
            let o: Overrides = serde_json::from_str(json).unwrap();
            assert_eq!(
                validate_overrides(&o, true).unwrap_err(),
                format!("le réglage {nom} n'existe pas pour un agent")
            );
        }
        for n in [0, 11] {
            let o = Overrides {
                preview_pending: Some(n),
                ..Default::default()
            };
            assert_eq!(
                validate_overrides(&o, false).unwrap_err(),
                "le nombre de versions montrées en attente d'un avis va de 1 à 10"
            );
        }
    }

    #[test]
    fn rust_crates_are_allowed_by_the_application_or_the_project() {
        let mut app = Settings::default();
        assert_eq!(validate_rust(&app), Ok(()));
        let vus = |e: Effective| (e.rust_crates, e.rust_cache_mb);
        let rien = Overrides::default();
        assert_eq!(vus(app.effective(&rien, None)), (vec![], 2048));
        app.rust_crates = vec!["glam@0.34".into()];
        app.rust_cache_mb = 256;
        assert_eq!(validate_rust(&app), Ok(()));
        let projet: Overrides =
            serde_json::from_str(r#"{"rustCrates":["regex@1"],"rustCacheMb":51200}"#).unwrap();
        assert_eq!(validate_overrides(&projet, false), Ok(()));
        assert_eq!(
            vus(app.effective(&projet, None)),
            (vec!["regex@1".into()], 51_200)
        );
        // Un projet peut n'en permettre aucune.
        let aucune: Overrides = serde_json::from_str(r#"{"rustCrates":[]}"#).unwrap();
        assert_eq!(vus(app.effective(&aucune, None)), (vec![], 256));
        for faux in [
            r#"{"rustCrates":["regex"]}"#,
            r#"{"rustCacheMb":255}"#,
            r#"{"rustCacheMb":51201}"#,
        ] {
            let o: Overrides = serde_json::from_str(faux).unwrap();
            assert!(validate_overrides(&o, false).is_err(), "{faux}");
        }
        for (o, nom) in [(&aucune, "rustCrates"), (&projet, "rustC")] {
            let e = validate_overrides(o, true).unwrap_err();
            assert!(e.contains(nom), "{e}");
        }
        let cache = Overrides {
            rust_cache_mb: Some(256),
            ..Default::default()
        };
        assert!(
            validate_overrides(&cache, true)
                .unwrap_err()
                .contains("rustCacheMb")
        );
        app.rust_cache_mb = 1;
        assert!(validate_rust(&app).is_err());
        app.rust_cache_mb = 256;
        app.rust_crates = vec!["regex".into()];
        assert!(validate_rust(&app).is_err());
    }

    #[test]
    fn flow_limits_come_from_the_application_or_the_project_and_are_bounded() {
        let app = Settings::default();
        assert_eq!(validate_flows(&app), Ok(()));
        let vus = |e: Effective| {
            [
                e.flow_limit,
                e.flow_step_minutes,
                e.flow_minutes,
                e.flow_depth,
                e.flow_history,
                e.flow_versions,
            ]
        };
        assert_eq!(
            vus(app.effective(&Overrides::default(), None)),
            [3, 10, 60, 3, 50, 30]
        );
        type Cas = (
            &'static str,
            fn(&mut Overrides, u32),
            fn(&mut Settings, u32),
            u32,
            u32,
        );
        let cas: [Cas; 6] = [
            (
                "flowLimit",
                |o, n| o.flow_limit = Some(n),
                |s, n| s.flow_limit = n,
                1,
                20,
            ),
            (
                "flowStepMinutes",
                |o, n| o.flow_step_minutes = Some(n),
                |s, n| s.flow_step_minutes = n,
                1,
                1440,
            ),
            (
                "flowMinutes",
                |o, n| o.flow_minutes = Some(n),
                |s, n| s.flow_minutes = n,
                1,
                1440,
            ),
            (
                "flowDepth",
                |o, n| o.flow_depth = Some(n),
                |s, n| s.flow_depth = n,
                1,
                10,
            ),
            (
                "flowHistory",
                |o, n| o.flow_history = Some(n),
                |s, n| s.flow_history = n,
                1,
                1000,
            ),
            (
                "flowVersions",
                |o, n| o.flow_versions = Some(n),
                |s, n| s.flow_versions = n,
                1,
                500,
            ),
        ];
        let mut tous = Overrides::default();
        for (rang, (nom, projet, application, min, max)) in (4..).zip(cas) {
            for (n, bon) in [(min, true), (max, true), (min - 1, false), (max + 1, false)] {
                let mut o = Overrides::default();
                projet(&mut o, n);
                let mut s = Settings::default();
                application(&mut s, n);
                assert_eq!(validate_overrides(&o, false).is_ok(), bon, "{nom} {n}");
                assert_eq!(validate_flows(&s).is_ok(), bon, "{nom} {n}");
            }
            projet(&mut tous, rang);
            let mut o = Overrides::default();
            projet(&mut o, min);
            let e = validate_overrides(&o, true).unwrap_err();
            assert!(e.contains(nom), "{e}");
        }
        assert_eq!(vus(app.effective(&tous, None)), [4, 5, 6, 7, 8, 9]);
        // Un agent n'y change rien.
        assert_eq!(
            vus(app.effective(&Overrides::default(), Some(&tous))),
            [3, 10, 60, 3, 50, 30]
        );
    }
}
