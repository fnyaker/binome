//! Réglages de l'application (`reglages.json` à la racine des projets) et
//! réglages propres à chaque projet.

use std::collections::{BTreeMap, HashSet};

use binome_langue::tr;
use binome_machines::Choix;
use serde::{Deserialize, Serialize};

use crate::coffre::SecretRef;
use crate::contexte::ModelContext;
use crate::folders::ExtraFolder;
use crate::heritage::{ApprovalKind, ApprovalMode, ExplainLevel, Limit, Overrides};
use crate::reseau::{NetworkMode, PROVIDER_LIST};

pub const DEFAULT_JOURNAL_SIZE: u32 = 5;
pub const MAX_JOURNAL_SIZE: u32 = 100;

/// Vérifie la place du journal technique.
pub fn validate_journal(s: &Settings) -> Result<(), String> {
    if s.journal_size > MAX_JOURNAL_SIZE {
        return Err(tr!(
            "Le journal technique garde au plus {MAX_JOURNAL_SIZE} Mo."
        ));
    }
    Ok(())
}

/// Au-delà, ce ne sont plus des raccourcis : une page abîmée ou un essai.
pub const MAX_SHORTCUTS: usize = 100;
pub const MAX_SHORTCUT_LENGTH: usize = 60;

/// Vérifie les raccourcis clavier ; ce que valent les touches, l'interface le
/// sait (`web/src/touches.ts`).
pub fn validate_shortcuts(s: &Settings) -> Result<(), String> {
    if s.shortcuts.len() > MAX_SHORTCUTS {
        return Err(tr!("Au plus {MAX_SHORTCUTS} raccourcis se règlent."));
    }
    let bon = |t: &str| {
        !t.trim().is_empty()
            && t.chars().count() <= MAX_SHORTCUT_LENGTH
            && !t.chars().any(char::is_control)
    };
    match s.shortcuts.iter().find(|(a, t)| !bon(a) || !bon(t)) {
        Some((a, _)) => Err(tr!(
            "Le raccourci de « {} » est vide ou trop long.",
            a.escape_debug()
        )),
        None => Ok(()),
    }
}

/// Quand chercher des mises à jour ; jamais d'installation.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum UpdateCheck {
    #[default]
    Daily,
    /// Seulement quand l'humain le demande.
    Manual,
}

/// Thème de l'interface (voir `docs/theme.md`).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    /// Suit le système : Encre en sombre, Papier en clair.
    #[default]
    System,
    /// Encre, le thème sombre. `dark` est l'ancienne valeur, encore lue.
    #[serde(alias = "dark")]
    Encre,
    /// Papier, le thème clair. `light` est l'ancienne valeur, encore lue.
    #[serde(alias = "light")]
    Papier,
}

/// Vérifie un accent choisi par l'humain : absent (le citron vert du thème),
/// ou une couleur `#rrggbb`. Rien d'autre n'est accepté, car la valeur finit
/// dans une variable CSS.
pub fn validate_accent(accent: Option<&str>) -> Result<(), String> {
    match accent {
        None => Ok(()),
        Some(a)
            if a.len() == 7
                && a.starts_with('#')
                && a[1..].chars().all(|c| c.is_ascii_hexdigit()) =>
        {
            Ok(())
        }
        Some(a) => Err(tr!("l'accent « {a} » n'est pas une couleur #rrggbb")),
    }
}

/// Comment un agent écrit dans le projet.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum WriteMode {
    /// Écriture directe, annulable.
    #[default]
    Direct,
    /// L'agent propose, l'humain accepte ou refuse.
    Suggestion,
}

/// Où tournent les agents : dans un conteneur (Podman ou Docker) ou
/// directement sur le PC.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ContainerPref {
    /// Podman s'il est installé, sinon Docker.
    #[default]
    Auto,
    Podman,
    Docker,
    /// Sur le PC, sans conteneur.
    Off,
}

/// Qui transcrit la voix de l'humain (voir `docs/voix.md`).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum VoiceEngine {
    /// Binome, avec un modèle installé sur le PC (rien ne part sur Internet).
    #[default]
    Binome,
    /// L'outil de dictée du PC (VoxType, hyprwhspr…).
    Tool,
    /// Pas de micro.
    Off,
}

/// Que faire d'une demande dictée pendant que l'agent travaille (voir
/// `docs/conversation-vocale.md`).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum VoiceBusy {
    /// Elle attend la fin du tour.
    #[default]
    Wait,
    /// Elle l'interrompt.
    Interrupt,
}

/// La recherche dans le projet (voir `docs/connaissances.md` § 6).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Knowledge {
    #[default]
    On,
    /// Pas de recherche, et l'index est effacé.
    Off,
}

/// La recherche par le sens.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum KnowledgeModel {
    /// Le modèle, s'il est installé.
    #[default]
    Auto,
    Off,
}

/// Quand partent les tests complets d'une version montrée (voir
/// `docs/apercu.md` § 6).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PreviewTests {
    /// Dès qu'elle est montrée, pendant que l'humain regarde.
    #[default]
    Now,
    /// Quand l'humain l'a trouvée bonne.
    After,
    /// Jamais.
    Off,
}

/// Quand Binome lit un message à voix haute (voir `docs/lecture.md`).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Speech {
    /// Quand l'humain appuie sur « Lire ».
    #[default]
    Button,
    /// Aussi pendant que l'agent répond à un message écrit dans cette page.
    Auto,
    /// Jamais, et sans bouton.
    Off,
}

/// Vitesse de lecture, en pour cent.
pub const DEFAULT_SPEECH_SPEED: u32 = 100;

pub fn validate_speech_speed(n: u32) -> Result<(), String> {
    if (50..=200).contains(&n) {
        return Ok(());
    }
    Err(tr!("la vitesse de lecture va de 50 à 200 %").into())
}

/// À quel point le micro ouvert retient un son pour de la voix.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum VoiceSensitivity {
    Low,
    #[default]
    Normal,
    High,
}

/// Les phrases qui commandent la conversation, au lieu d'être envoyées.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct VoiceWords {
    /// Arrête les agents.
    pub stop: Vec<String>,
    /// L'humain n'a pas fini.
    pub wait: Vec<String>,
    /// Oublie la demande en cours.
    pub cancel: Vec<String>,
}

impl Default for VoiceWords {
    fn default() -> Self {
        let liste = |m: &[&str]| m.iter().map(|m| m.to_string()).collect();
        Self {
            // pas-un-texte : des mots reconnus ; binome-voix y ajoute ceux des autres langues.
            stop: liste(&["arrête", "arrête tout", "arrête-toi", "stop"]),
            // pas-un-texte : des mots reconnus.
            wait: liste(&["attends", "je continue", "une seconde"]),
            // pas-un-texte : des mots reconnus.
            cancel: liste(&["annule", "annule ça", "oublie", "oublie ça"]),
        }
    }
}

/// Silence qui finit une demande, en ms. Reprendre la parole pendant le délai
/// qui suit la rouvre : l'humain a la somme des deux pour réfléchir.
pub const DEFAULT_VOICE_PAUSE_MS: u32 = 800;
/// Délai pour annuler une demande avant son envoi, en ms.
pub const DEFAULT_VOICE_DELAY_MS: u32 = 500;

/// La pause va de 300 ms à 10 s : plus courte, elle couperait les phrases.
pub fn validate_voice_pause(ms: u32) -> Result<(), String> {
    if (300..=10_000).contains(&ms) {
        return Ok(());
    }
    Err(tr!("la pause qui finit une demande va de 300 à 10000 ms").into())
}

pub fn validate_voice_delay(ms: u32) -> Result<(), String> {
    if ms <= 10_000 {
        return Ok(());
    }
    Err(tr!("le délai avant l'envoi va de 0 à 10000 ms").into())
}

/// Vide (pas de condenseur), ou `<serveur local>/<modèle>`.
pub fn validate_condenser(c: &str) -> Result<(), String> {
    let nomme = c
        .split_once('/')
        .is_some_and(|(s, m)| !s.is_empty() && !m.is_empty());
    if c.is_empty() || (nomme && c.len() <= 200 && !c.chars().any(char::is_control)) {
        return Ok(());
    }
    Err(tr!(
        "condenseur invalide : « {c} » (un modèle d'un serveur local de ce PC)"
    ))
}

fn validate_voice_words(w: &VoiceWords) -> Result<(), String> {
    for liste in [&w.stop, &w.wait, &w.cancel] {
        let mots = liste.iter().map(|m| m.trim().chars().count());
        if liste.len() > 20 || mots.clone().any(|n| n == 0 || n > 40) {
            return Err(tr!("vingt phrases par commande au plus, de 1 à 40 caractères").into());
        }
    }
    Ok(())
}

/// Touche « maintenir pour parler ».
pub const DEFAULT_VOICE_SHORTCUT: &str = "Ctrl+Space";

/// `auto`, ou un code de langue ISO 639 (deux ou trois lettres minuscules).
pub fn validate_language(language: &str) -> Result<(), String> {
    let code =
        (2..=3).contains(&language.len()) && language.chars().all(|c| c.is_ascii_lowercase());
    if language == "auto" || code {
        Ok(())
    } else {
        Err(tr!(
            "langue inconnue : « {language} » (auto, ou un code comme fr)"
        ))
    }
}

/// `auto`, ou un identifiant de modèle (minuscules, chiffres, `-_.:`).
pub fn validate_voice_model(model: &str) -> Result<(), String> {
    let id = !model.is_empty()
        && model.len() <= 100
        && model
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_.:".contains(c));
    if id && !model.contains("..") {
        Ok(())
    } else {
        Err(tr!("modèle invalide : « {model} »"))
    }
}

/// Absent (`~/Binome/modeles`), ou un chemin absolu.
pub fn validate_models_dir(dir: Option<&str>) -> Result<(), String> {
    match dir {
        Some(d) if !std::path::Path::new(d).is_absolute() => {
            Err(tr!("le dossier des modèles doit être un chemin absolu").into())
        }
        _ => Ok(()),
    }
}

/// Vérifie les réglages de la voix de l'application.
pub fn validate_voice(s: &Settings) -> Result<(), String> {
    validate_language(&s.voice_language)?;
    validate_voice_model(&s.voice_model)?;
    validate_voice_pause(s.voice_pause)?;
    validate_voice_delay(s.voice_delay)?;
    validate_condenser(&s.voice_condenser)?;
    validate_voice_words(&s.voice_words)?;
    validate_voice_model(&s.speech_voice)?;
    validate_language(&s.speech_language)?;
    validate_speech_speed(s.speech_speed)?;
    validate_models_dir(s.models_dir.as_deref())
}

/// Préférences pour un harness du PC (Claude Code, pi, Qwen Code, Codex…) :
/// le programme qui fait tourner les agents.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct HarnessPrefs {
    pub enabled: bool,
    /// Modèle par défaut (valeur de l'option ACP de catégorie `model`).
    pub model: Option<String>,
    /// Effort par défaut (option ACP de catégorie `thought_level`).
    pub effort: Option<String>,
    /// Où travaillent ses agents (voir `docs/machines.md`) ; absent : là où il
    /// y a de la place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<Choix>,
    /// Contexte de chaque modèle, par valeur de l'option `model` (voir
    /// `docs/contexte.md`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub models: BTreeMap<String, ModelContext>,
}

impl Default for HarnessPrefs {
    fn default() -> Self {
        Self {
            enabled: true,
            model: None,
            effort: None,
            machine: None,
            models: BTreeMap::new(),
        }
    }
}

/// Nombre de messages que les agents peuvent s'échanger dans un fil sans l'humain.
pub const DEFAULT_RELAY_LIMIT: u32 = 8;

/// Raccourci de l'arrêt d'urgence : aucun navigateur ne s'en sert
/// (`Shift+Échap` ouvre le gestionnaire de tâches de Chrome).
pub const DEFAULT_EMERGENCY_SHORTCUT: &str = "Ctrl+Shift+Backspace";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// La langue de Binome, un code de `binome_langue::LANGUES` ; absente : celle
    /// du premier navigateur qui l'ouvre (voir `docs/langues.md`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    pub theme: Theme,
    /// Accent de l'application (`#rrggbb`) ; aucun : le citron vert du thème.
    /// Un projet peut le remplacer.
    pub accent: Option<String>,
    /// Par identifiant de harness ; un harness absent est actif.
    pub harnesses: BTreeMap<String, HarnessPrefs>,
    /// Harness qui fournit l'agent de chaque nouveau projet.
    pub default_harness: Option<String>,
    pub write_mode: WriteMode,
    /// Garde-fou : messages d'agents remis à d'autres agents dans un même fil
    /// depuis le dernier message humain, au-delà desquels on ne remet plus rien.
    pub relay_limit: u32,
    /// Moteur de conteneurs où tournent les agents.
    pub containers: ContainerPref,
    /// Dossiers du PC partagés avec les agents de tous les projets (voir
    /// `docs/dossiers.md`).
    pub extra_folders: Vec<ExtraFolder>,
    /// Serveurs MCP proposés aux agents de tous les projets (voir
    /// `docs/serveurs-mcp.md`).
    pub mcp_servers: Vec<crate::serveurs_mcp::ServeurMcp>,
    /// Les services et serveurs qui créent et modifient des images (voir
    /// `docs/images.md` § 4).
    pub image_models: Vec<crate::modeles_image::ModeleImage>,
    /// Les rôles des agents, partagés par les projets (voir `docs/roles.md`).
    pub roles: Vec<crate::roles::Role>,
    /// L'accès depuis un autre appareil, réglé par `/api/acces` (voir
    /// `docs/acces-distant.md`).
    pub remote: crate::acces::AccesDistant,
    /// Mode d'approbation de chaque catégorie ; absente : demander à chaque
    /// fois (voir `docs/securite.md`).
    pub approvals: BTreeMap<ApprovalKind, ApprovalMode>,
    /// Familles d'outils de Binome retirées aux agents, et motifs des
    /// commandes interdites ou toujours demandées (voir [`crate::permissions`]).
    pub tools_off: Vec<crate::permissions::Famille>,
    pub command_block: Vec<String>,
    pub command_ask: Vec<String>,
    /// Processeurs d'un conteneur d'agent.
    pub cpus: Limit,
    /// Mémoire d'un conteneur d'agent.
    pub memory: Limit,
    /// Ce que cet ordinateur offre à tous les conteneurs ensemble, en cœurs et
    /// en Mo (voir `docs/machines.md`).
    pub machine_cores: Limit,
    pub machine_memory: Limit,
    /// Raccourci clavier de l'arrêt d'urgence.
    pub emergency_shortcut: String,
    /// Mode du réseau des conteneurs : liste blanche par défaut.
    pub network: NetworkMode,
    /// Listes toutes faites cochées : le fournisseur du harness d'office.
    pub network_lists: Vec<String>,
    /// Domaines personnels joignables en liste blanche.
    pub network_allow: Vec<String>,
    /// Domaines bloqués en liste noire.
    pub network_block: Vec<String>,
    /// Les secrets de l'application, reçus par tous les agents (noms
    /// seulement : les valeurs sont dans le trousseau du système).
    pub secrets: Vec<SecretRef>,
    /// Calme attendu avant qu'une observation se déclenche, en ms (voir
    /// `docs/notifier.md`).
    pub observation_delay: u32,
    /// Événements du bus des cartes par seconde et par carte.
    pub bus_rate: u32,
    /// La façon de travailler donnée aux agents ; vide : celle de Binome (voir
    /// [`crate::heritage::DEFAULT_AGENT_GUIDANCE`]).
    pub agent_guidance: String,
    /// Place des versions du code, en Mo (voir `docs/code.md` § 2).
    pub code_history: u32,
    /// Minutes sans nouvelles d'un agent avant que ses fichiers réservés se
    /// libèrent (voir `docs/reserves.md` ; 0 : jamais).
    pub reserve_minutes: u32,
    /// Qui transcrit la voix (voir `docs/voix.md`).
    pub voice_engine: VoiceEngine,
    /// `auto` : le premier modèle installé, dans l'ordre du catalogue.
    pub voice_model: String,
    /// `auto` : détectée par le modèle.
    pub voice_language: String,
    /// Le texte dicté part sans attendre l'humain.
    pub voice_auto_send: bool,
    /// Touche « maintenir pour parler ».
    pub voice_shortcut: String,
    /// Conversation vocale (voir `docs/conversation-vocale.md`) : silence qui
    /// finit une demande, puis délai pour l'annuler, en ms.
    pub voice_pause: u32,
    pub voice_delay: u32,
    /// Le petit modèle local qui condense la demande ; vide : aucun.
    pub voice_condenser: String,
    pub voice_busy: VoiceBusy,
    pub voice_sensitivity: VoiceSensitivity,
    pub voice_words: VoiceWords,
    /// Lire les messages à voix haute (voir `docs/lecture.md`).
    pub speech: Speech,
    /// `auto` : la première voix française de ce PC.
    pub speech_voice: String,
    /// En pour cent.
    pub speech_speed: u32,
    /// `auto` : reconnue par le modèle.
    pub speech_language: String,
    /// La conversation vocale lit les réponses.
    pub voice_reply: bool,
    /// Dossier des modèles ; absent : `~/Binome/modeles`.
    pub models_dir: Option<String>,
    /// Où va le navigateur des agents (voir `docs/navigateur.md`).
    pub browser: crate::heritage::BrowserAccess,
    /// Où s'ouvrent les applications à fenêtre (voir `docs/apercu.md` § 4).
    #[serde(default)]
    pub graphic_apps: crate::heritage::GraphicApps,
    /// Podman dans les conteneurs (voir `docs/conteneurs.md`).
    #[serde(default)]
    pub nested_podman: bool,
    /// Un conteneur par projet, où partent les autres (voir
    /// `docs/conteneur-de-projet.md`).
    #[serde(default)]
    pub project_container: bool,
    /// Les conteneurs tournent dans gVisor (voir `docs/barriere.md`).
    #[serde(default)]
    pub strong_barrier: bool,
    /// `/dev/kvm` donné aux conteneurs (voir `docs/conteneurs.md`).
    #[serde(default)]
    pub kvm: bool,
    /// Où travaillent les agents : dans le projet, ou chacun dans sa copie
    /// (voir `docs/copies.md`).
    #[serde(default)]
    pub workspace: crate::heritage::Workspace,
    /// Les options de projet qu'un agent veut ajouter (voir
    /// `docs/modeles-de-projet.md`).
    pub project_options: crate::heritage::ProjectOptions,
    /// Les modèles qui prennent le relais d'un agent en panne, dans l'ordre
    /// (voir `docs/pannes.md`).
    pub model_fallback: Vec<crate::secours::Secours>,
    /// Minutes avant de réessayer le premier modèle.
    pub fallback_return: u32,
    /// Relances d'un harness qui plante.
    pub harness_restarts: u32,
    /// Ce que tous les projets réunis peuvent dépenser (voir `docs/couts.md`).
    pub budget: crate::conso::Budget,
    /// Prévenir quand la dépense atteint ce montant, en centimes de dollar
    /// (0 : jamais).
    pub cost_alert: u32,
    /// % d'une limite d'abonnement où commence le mode économie (0 : jamais).
    pub economy_at: u32,
    /// Il finit seul au renouvellement ; sinon l'humain le dit.
    pub economy_resume: bool,
    /// Réseau des cartes : carte par carte par défaut (voir `docs/cartes.md`).
    pub card_network: binome_core::cartes::CardNetwork,
    /// Historique du code des cartes, activé par défaut.
    pub card_history: bool,
    /// Dossier des fichiers déposés dans le canevas ou collés dans le fil,
    /// relatif au dossier de travail (voir `docs/cartes.md` § 14).
    pub drop_folder: String,
    /// Chercher sur Internet des versions plus récentes (voir
    /// `docs/entretien.md` § 2).
    pub update_check: UpdateCheck,
    /// Les versions npm des harness choisies par l'humain, par paquet ; vide :
    /// celles d'origine. Réglé par `/api/mises-a-jour`.
    pub harness_versions: BTreeMap<String, String>,
    /// La place du journal technique du moteur, en Mo ; 0 : pas de journal
    /// (voir `docs/entretien.md` § 3).
    pub journal_size: u32,
    /// Les raccourcis clavier changés par l'humain, par action ; vide : ceux
    /// d'origine (voir `docs/reperes.md` § 1).
    pub shortcuts: BTreeMap<String, String>,
    /// Une sauvegarde automatique de chaque projet toutes les n heures (0 :
    /// jamais). Voir `docs/sauvegardes.md`.
    pub backup_every: u32,
    /// Les fichiers du projet (`espace-agents`) sont sauvegardés aussi.
    pub backup_files: bool,
    /// Dossier des sauvegardes ; absent : `~/Binome/sauvegardes`.
    pub backup_dir: Option<String>,
    /// Une sauvegarde automatique gardée par jour, pour les n derniers jours.
    pub backup_days: u32,
    /// Puis une par semaine, pour les n dernières semaines.
    pub backup_weeks: u32,
    /// Noms de fichiers et de dossiers jamais sauvegardés.
    pub backup_exclude: Vec<String>,
    /// Taille maximale d'une image jointe, en Mo (voir `docs/captures.md`).
    pub image_max_mb: u32,
    /// Images par message, au plus.
    pub image_max_count: u32,
    /// Durée d'un clip du partage d'écran, en secondes.
    pub clip_seconds: u32,
    /// Images clés gardées d'un clip, au plus.
    pub clip_frames: u32,
    /// Exécutions de flux en même temps dans un projet, au plus (voir `docs/flux.md`).
    pub flow_limit: u32,
    /// Durée d'une étape qui ne dit pas la sienne, en minutes (voir `docs/flux.md`).
    pub flow_step_minutes: u32,
    /// Durée d'une exécution, sans compter l'attente de l'humain, en minutes (voir `docs/flux.md`).
    pub flow_minutes: u32,
    /// Flux qui se lancent l'un l'autre, au plus (voir `docs/flux.md`).
    pub flow_depth: u32,
    /// Exécutions gardées par flux (voir `docs/flux.md`).
    pub flow_history: u32,
    /// Versions gardées par flux.
    pub flow_versions: u32,
    /// Les crates que prennent les modules Rust (voir `docs/rust.md`).
    pub rust_crates: Vec<String>,
    /// Ce que gardent leurs compilations, par projet, en Mio.
    pub rust_cache_mb: u32,
    /// Recherche dans le projet (voir `docs/connaissances.md` § 6).
    pub knowledge: Knowledge,
    /// Recherche par le sens.
    pub knowledge_model: KnowledgeModel,
    /// Dossiers et motifs écartés de la recherche.
    pub knowledge_exclude: Vec<String>,
    /// Les agents citent leurs sources.
    pub knowledge_citations: bool,
    /// Les agents écrivent dans la mémoire du projet.
    pub agent_memory: bool,
    /// Les agents reçoivent les méthodes (voir `docs/methodes.md` § 5).
    pub methods: bool,
    /// Ils écrivent celles d'un projet.
    pub project_methods: crate::heritage::ProjectOptions,
    /// Ils écrivent celles de tous les projets.
    pub shared_methods: crate::heritage::ProjectOptions,
    /// Le détail des explications des agents (voir `docs/apprentissage.md`).
    pub explain_level: ExplainLevel,
    /// Les agents attendent la proposition de l'humain avant de donner la leur.
    pub try_first: bool,
    /// Les réponses finissent par leur confiance et leurs sources.
    pub confidence_badge: bool,
    /// Les agents montrent une première version avant d'écrire tous les tests
    /// (voir `docs/apercu.md` § 6).
    pub preview_first: bool,
    /// Des tests retirés ou changés attendent l'accord de l'humain (voir
    /// `docs/qualite.md`).
    pub tests_guard: bool,
    /// Minutes données à éprouver les tests d'une bonne version ; 0 : jamais.
    pub defect_minutes: u32,
    /// Quand partent les tests complets d'une version montrée.
    pub preview_tests: PreviewTests,
    /// Versions montrées que l'humain n'a pas encore vues, au plus.
    pub preview_pending: u32,
    /// Raccourci qui prend une image du partage d'écran.
    pub capture_shortcut: String,
    /// L'auteur des commits ; absent : la configuration globale de Git, et il
    /// se demande si elle n'en a pas (voir `docs/code.md` § 4).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git_identity: Option<GitIdentity>,
    /// Ouvrir un terminal sur le PC, hors conteneur (voir `docs/terminal.md`).
    pub terminal_pc: bool,
    /// Les diagnostics d'un serveur de langage (voir `docs/code.md` § 6).
    pub code_diagnostics: bool,
}

/// Le nom et l'adresse d'un auteur de commits.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitIdentity {
    pub name: String,
    pub email: String,
}

impl GitIdentity {
    /// Une identité que Git accepte telle quelle, sans espace autour.
    pub fn new(name: &str, email: &str) -> Result<Self, String> {
        let (name, email) = (name.trim(), email.trim());
        let propre = |t: &str| {
            !t.is_empty()
                && t.chars().count() <= 200
                && !t.chars().any(|c| c.is_control() || "<>".contains(c))
        };
        if !propre(name) {
            return Err(tr!("Le nom de l'auteur est vide ou contient un caractère refusé.").into());
        }
        if !propre(email) || !email.contains('@') || email.contains(char::is_whitespace) {
            return Err(tr!("« {email} » n'est pas une adresse e-mail."));
        }
        Ok(Self {
            name: name.into(),
            email: email.into(),
        })
    }
}

/// Raccourci qui prend une image du partage d'écran.
pub const DEFAULT_CAPTURE_SHORTCUT: &str = "Ctrl+Alt+C";

/// Le dossier des fichiers déposés par défaut.
pub const DEFAULT_DROP_FOLDER: &str = "deposes";

/// Une sauvegarde automatique par jour par défaut.
pub const DEFAULT_BACKUP_EVERY: u32 = 24;
/// Au plus une fois par an.
pub const MAX_BACKUP_EVERY: u32 = 8760;
/// Gardées par défaut : 7 jours, puis 4 semaines.
pub const DEFAULT_BACKUP_DAYS: u32 = 7;
pub const DEFAULT_BACKUP_WEEKS: u32 = 4;
/// Au plus dix ans de sauvegardes.
pub const MAX_BACKUP_DAYS: u32 = 3650;
pub const MAX_BACKUP_WEEKS: u32 = 520;

/// Vérifie l'intervalle des sauvegardes automatiques (en heures).
pub fn validate_backup_every(hours: u32) -> Result<(), String> {
    if hours <= MAX_BACKUP_EVERY {
        return Ok(());
    }
    Err(tr!(
        "une sauvegarde automatique se fait au plus toutes les {MAX_BACKUP_EVERY} heures (un an), ou jamais (0)"
    ))
}

/// Vérifie les réglages des sauvegardes. Leur dossier ne peut pas être dans
/// celui des projets : une sauvegarde contiendrait les précédentes, et un
/// disque ou un dossier perdu emporterait tout.
pub fn validate_backups(s: &Settings, projects: &std::path::Path) -> Result<(), String> {
    validate_backup_every(s.backup_every)?;
    if !(1..=MAX_BACKUP_DAYS).contains(&s.backup_days) || s.backup_weeks > MAX_BACKUP_WEEKS {
        return Err(tr!(
            "les sauvegardes se gardent de 1 à {MAX_BACKUP_DAYS} jours, puis jusqu'à {MAX_BACKUP_WEEKS} semaines"
        ));
    }
    if let Some(nom) = s
        .backup_exclude
        .iter()
        .find(|n| n.trim().is_empty() || n.contains('/') || n.as_str() == "espace-agents")
    {
        return Err(tr!(
            "« {nom} » n'est pas un nom de fichier ou de dossier à exclure des sauvegardes"
        ));
    }
    match &s.backup_dir {
        Some(d) if !std::path::Path::new(d).is_absolute() || d.contains("..") => {
            Err(tr!("le dossier des sauvegardes doit être un chemin absolu").into())
        }
        Some(d) if crate::folders::is_inside(std::path::Path::new(d), projects) => {
            Err(tr!("les sauvegardes ne peuvent pas être dans le dossier des projets").into())
        }
        _ => Ok(()),
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: None,
            theme: Theme::default(),
            update_check: UpdateCheck::default(),
            harness_versions: BTreeMap::new(),
            journal_size: DEFAULT_JOURNAL_SIZE,
            shortcuts: BTreeMap::new(),
            accent: None,
            harnesses: BTreeMap::new(),
            default_harness: None,
            write_mode: WriteMode::default(),
            relay_limit: DEFAULT_RELAY_LIMIT,
            containers: ContainerPref::default(),
            extra_folders: Vec::new(),
            mcp_servers: Vec::new(),
            image_models: Vec::new(),
            roles: crate::roles::livres(),
            remote: Default::default(),
            approvals: BTreeMap::new(),
            tools_off: Vec::new(),
            command_block: Vec::new(),
            command_ask: crate::permissions::demandees_d_office(),
            cpus: Limit::Auto,
            memory: Limit::Auto,
            machine_cores: Limit::Auto,
            machine_memory: Limit::Auto,
            emergency_shortcut: DEFAULT_EMERGENCY_SHORTCUT.into(),
            network: NetworkMode::Allowlist,
            network_lists: vec![PROVIDER_LIST.into()],
            network_allow: Vec::new(),
            network_block: Vec::new(),
            secrets: Vec::new(),
            observation_delay: crate::heritage::DEFAULT_OBSERVATION_DELAY_MS,
            bus_rate: crate::heritage::DEFAULT_BUS_RATE,
            agent_guidance: String::new(),
            code_history: crate::heritage::CODE_HISTORY.defaut,
            reserve_minutes: crate::heritage::RESERVE_MINUTES.defaut,
            voice_engine: VoiceEngine::default(),
            voice_model: "auto".into(),
            voice_language: "auto".into(),
            voice_auto_send: false,
            voice_shortcut: DEFAULT_VOICE_SHORTCUT.into(),
            voice_pause: DEFAULT_VOICE_PAUSE_MS,
            voice_delay: DEFAULT_VOICE_DELAY_MS,
            voice_condenser: String::new(),
            voice_busy: VoiceBusy::default(),
            voice_sensitivity: VoiceSensitivity::default(),
            voice_words: VoiceWords::default(),
            speech: Speech::default(),
            speech_voice: "auto".into(),
            speech_speed: DEFAULT_SPEECH_SPEED,
            speech_language: "auto".into(),
            voice_reply: false,
            models_dir: None,
            browser: Default::default(),
            graphic_apps: Default::default(),
            nested_podman: false,
            project_container: false,
            strong_barrier: false,
            kvm: false,
            workspace: Default::default(),
            project_options: Default::default(),
            model_fallback: Vec::new(),
            fallback_return: crate::secours::FALLBACK_RETURN.defaut,
            harness_restarts: crate::secours::HARNESS_RESTARTS.defaut,
            budget: Default::default(),
            cost_alert: crate::conso::COST_ALERT.defaut,
            economy_at: crate::conso::ECONOMY_AT.defaut,
            economy_resume: false,
            card_network: binome_core::cartes::CardNetwork::Ask,
            card_history: true,
            drop_folder: DEFAULT_DROP_FOLDER.into(),
            backup_every: DEFAULT_BACKUP_EVERY,
            backup_files: true,
            backup_dir: None,
            backup_days: DEFAULT_BACKUP_DAYS,
            backup_weeks: DEFAULT_BACKUP_WEEKS,
            backup_exclude: crate::sauvegardes::EXCLUS.map(String::from).to_vec(),
            image_max_mb: crate::heritage::IMAGE_MAX_MB.defaut,
            image_max_count: crate::heritage::IMAGE_MAX_COUNT.defaut,
            clip_seconds: crate::heritage::CLIP_SECONDS.defaut,
            clip_frames: crate::heritage::CLIP_FRAMES.defaut,
            flow_limit: crate::heritage::FLOW_LIMIT.defaut,
            flow_step_minutes: crate::heritage::FLOW_STEP_MINUTES.defaut,
            flow_minutes: crate::heritage::FLOW_MINUTES.defaut,
            flow_depth: crate::heritage::FLOW_DEPTH.defaut,
            flow_history: crate::heritage::FLOW_HISTORY.defaut,
            flow_versions: crate::heritage::FLOW_VERSIONS.defaut,
            rust_crates: Vec::new(),
            rust_cache_mb: crate::heritage::RUST_CACHE_MB.defaut,
            knowledge: Knowledge::On,
            knowledge_model: KnowledgeModel::Auto,
            knowledge_exclude: Vec::new(),
            knowledge_citations: true,
            agent_memory: true,
            methods: true,
            project_methods: crate::heritage::ProjectOptions::Autoriser,
            shared_methods: crate::heritage::ProjectOptions::Demander,
            explain_level: ExplainLevel::Off,
            try_first: false,
            confidence_badge: false,
            preview_first: true,
            tests_guard: true,
            defect_minutes: crate::heritage::DEFECT_MINUTES.defaut,
            preview_tests: PreviewTests::Now,
            preview_pending: crate::heritage::PREVIEW_PENDING.defaut,
            capture_shortcut: DEFAULT_CAPTURE_SHORTCUT.into(),
            git_identity: None,
            terminal_pc: false,
            code_diagnostics: false,
        }
    }
}

impl Settings {
    /// Où travaille un agent : là où il le demande, sinon où son harness le
    /// demande.
    pub fn machine_de(&self, agent: &ProjectAgent) -> Choix {
        let sienne = agent.machine.clone();
        sienne.unwrap_or_else(|| self.machine_du_harness(&agent.harness))
    }

    pub fn machine_du_harness(&self, harness: &str) -> Choix {
        let prefs = self.harnesses.get(harness);
        prefs.and_then(|p| p.machine.clone()).unwrap_or_default()
    }

    /// Harness décochés.
    pub fn disabled_harnesses(&self) -> Vec<String> {
        self.harnesses
            .iter()
            .filter(|(_, p)| !p.enabled)
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Préférences d'un harness (valeurs par défaut s'il n'en a pas).
    pub fn harness(&self, id: &str) -> HarnessPrefs {
        self.harnesses.get(id).cloned().unwrap_or_default()
    }
}

/// Nom de l'agent qu'un nouveau projet reçoit.
pub const DEFAULT_AGENT_NAME: &str = "Assistant";

/// Un agent : un participant IA du projet. Il tourne dans un harness, avec
/// un modèle et un effort ; un même harness peut fournir plusieurs agents.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectAgent {
    pub id: String,
    pub name: String,
    pub harness: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    /// Les autres options de son harness qu'il change (mode, vitesse…) : l'id
    /// de l'option et sa valeur.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, String>,
    /// La machine où il travaille ; absent : celle de son harness.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<Choix>,
    /// L'id de son rôle (voir [`crate::roles`]) ; absent ou retiré : aucun.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Dans combien de fils il travaille à la fois ; absent : voir
    /// [`ProjectAgent::instances`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_instances: Option<u32>,
    /// Les efforts qu'on peut lui demander dans un fil ; absent : tous.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub efforts: Option<EffortRange>,
    /// Ce pour quoi il est là le temps d'un travail (l'étape d'un flux, un
    /// tournoi) ; absent : il est du projet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spawned_by: Option<String>,
    /// L'agent dont un agent de passage est la copie.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based_on: Option<String>,
    /// Les dossiers supplémentaires que voit l'agent : absent, tous ; sinon
    /// leurs noms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folders: Option<Vec<String>>,
    /// Les serveurs MCP ajoutés que reçoit l'agent : absent, ceux donnés
    /// d'office ; sinon leurs noms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<Vec<String>>,
    /// Les réglages que l'agent remplace (voir `docs/securite.md`).
    #[serde(flatten)]
    pub overrides: Overrides,
}

/// Dans combien de fils un agent travaille à la fois, sans réglage.
pub const DEFAULT_INSTANCES: u32 = 4;
/// Pareil, pour un modèle que sert le PC : il ne va pas plus vite à plusieurs.
pub const DEFAULT_LOCAL_INSTANCES: u32 = 1;

impl ProjectAgent {
    /// Il n'est là que le temps d'un travail.
    pub fn de_passage(&self) -> bool {
        self.spawned_by.is_some()
    }

    /// Dans combien de fils il travaille à la fois ; `local` : le PC sert son
    /// modèle.
    pub fn instances(&self, local: bool) -> u32 {
        let defaut = if local {
            DEFAULT_LOCAL_INSTANCES
        } else {
            DEFAULT_INSTANCES
        };
        self.max_instances.unwrap_or(defaut).max(1)
    }

    /// L'agent par défaut d'un nouveau projet, avec les préférences du harness.
    pub fn new(harness: &str, prefs: HarnessPrefs) -> Self {
        Self {
            id: binome_core::new_id(),
            name: DEFAULT_AGENT_NAME.into(),
            harness: harness.into(),
            model: prefs.model,
            effort: prefs.effort,
            // Laissée au harness : elle suit ce réglage quand il change.
            machine: None,
            role: None,
            max_instances: None,
            efforts: None,
            options: Default::default(),
            spawned_by: None,
            based_on: None,
            folders: None,
            mcp: None,
            overrides: Overrides::default(),
        }
    }
}

/// Les niveaux d'effort des harness, du plus petit au plus grand.
const EFFORTS: &[&str] = &[
    "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
];

/// Une plage d'effort ; une borne absente ne borne pas.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct EffortRange {
    pub min: Option<String>,
    pub max: Option<String>,
    /// Hors de la plage, c'est refusé ; sinon, seulement déconseillé.
    pub strict: bool,
}

impl EffortRange {
    /// Cet effort est-il dans la plage ? `annonces` : les efforts du harness,
    /// du plus petit au plus grand, pour des noms à lui. `None` : on ne sait
    /// pas les ranger.
    pub fn contains(&self, effort: &str, annonces: &[&str]) -> Option<bool> {
        self.dedans(effort, EFFORTS)
            .or_else(|| self.dedans(effort, annonces))
    }

    fn dedans(&self, effort: &str, ordre: &[&str]) -> Option<bool> {
        let rang = |e: &str| ordre.iter().position(|x| *x == e);
        let voulu = rang(effort)?;
        let borne = |b: &Option<String>| match b {
            Some(b) => rang(b).map(Some),
            None => Some(None),
        };
        let (min, max) = (borne(&self.min)?, borne(&self.max)?);
        Some(min.is_none_or(|m| voulu >= m) && max.is_none_or(|m| voulu <= m))
    }
}

/// Vérifie la liste des agents d'un projet : identifiants et noms uniques
/// (les agents se parleront par leur nom), harness renseigné.
pub fn validate_agents(agents: &[ProjectAgent]) -> Result<(), String> {
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for a in agents {
        let name = a.name.trim().to_lowercase();
        if name.is_empty() {
            return Err(tr!("un agent doit avoir un nom").into());
        }
        if a.id.is_empty() {
            return Err(tr!("un agent doit avoir un identifiant").into());
        }
        if a.harness.is_empty() {
            return Err(tr!("l'agent « {} » doit avoir un harness", a.name));
        }
        if a.max_instances == Some(0) {
            return Err(tr!(
                "l'agent « {} » doit pouvoir travailler dans un fil",
                a.name
            ));
        }
        if !ids.insert(a.id.as_str()) {
            return Err(tr!("deux agents ont le même identifiant").into());
        }
        if !names.insert(name.clone()) {
            return Err(tr!("deux agents s'appellent « {name} »"));
        }
    }
    Ok(())
}

/// Phrase à taper pour confirmer la suppression d'un projet :
/// « supprimer » suivi du premier mot de son nom, en minuscules.
pub fn delete_phrase(name: &str) -> String {
    let word = name
        .split(|c: char| !c.is_alphanumeric())
        .find(|w| !w.is_empty())
        .unwrap_or("projet")
        .to_lowercase();
    format!("supprimer {word}")
}

/// La saisie confirme-t-elle la suppression ? Casse et espaces ignorés.
pub fn confirms_delete(name: &str, typed: &str) -> bool {
    let typed = typed.split_whitespace().collect::<Vec<_>>().join(" ");
    typed.to_lowercase() == delete_phrase(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_git_identity_is_one_git_accepts() {
        let ok = GitIdentity::new(" Ada L. ", " ada@exemple.fr ").unwrap();
        assert_eq!((&*ok.name, &*ok.email), ("Ada L.", "ada@exemple.fr"));
        assert!(GitIdentity::new(&"n".repeat(200), "a@b").is_ok());
        for nom in ["", "  ", "a<b", "a\nb", &"n".repeat(201)] {
            assert!(GitIdentity::new(nom, "a@b").unwrap_err().contains("nom"));
        }
        for adresse in ["", "ada", "a b@c", "a@b>", "a@\u{1}"] {
            let e = GitIdentity::new("Ada", adresse).unwrap_err();
            assert!(e.contains("e-mail"), "{adresse}");
        }
        // Absente par défaut, et gardée une fois donnée.
        let mut s = Settings::default();
        assert!(!serde_json::to_string(&s).unwrap().contains("gitIdentity"));
        s.git_identity = Some(ok);
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["gitIdentity"]["email"], "ada@exemple.fr");
        assert_eq!(serde_json::from_value::<Settings>(json).unwrap(), s);
    }

    #[test]
    fn missing_fields_take_defaults() {
        let s: Settings =
            serde_json::from_str(r#"{"harnesses":{"codex":{"enabled":false}}}"#).unwrap();
        assert_eq!(s.theme, Theme::System);
        assert_eq!(s.write_mode, WriteMode::Direct);
        assert_eq!(s.disabled_harnesses(), ["codex"]);
        assert!(s.harness("opencode").enabled);
        assert!(!s.harness("codex").enabled);
        let json = serde_json::to_value(Settings::default()).unwrap();
        assert_eq!(json["theme"], "system");
        assert_eq!(json["writeMode"], "direct");
        assert_eq!(json["defaultHarness"], serde_json::Value::Null);
        assert_eq!(json["relayLimit"], 8);
        assert_eq!(s.relay_limit, DEFAULT_RELAY_LIMIT);
        let custom: Settings = serde_json::from_str(r#"{"relayLimit":3}"#).unwrap();
        assert_eq!(custom.relay_limit, 3);
    }

    #[test]
    fn security_settings_have_safe_defaults_and_old_files_still_load() {
        let old: Settings = serde_json::from_str(r#"{"relayLimit":3}"#).unwrap();
        assert!(old.approvals.is_empty(), "absent : demander à chaque fois");
        assert_eq!((old.cpus, old.memory), (Limit::Auto, Limit::Auto));
        assert_eq!(old.emergency_shortcut, "Ctrl+Shift+Backspace");
        assert_eq!(old.emergency_shortcut, DEFAULT_EMERGENCY_SHORTCUT);
        let json = serde_json::to_value(Settings::default()).unwrap();
        assert_eq!(json["approvals"], serde_json::json!({}));
        assert_eq!(json["cpus"], "auto");
        assert_eq!(json["memory"], "auto");
        assert_eq!(json["emergencyShortcut"], "Ctrl+Shift+Backspace");
        let s: Settings =
            serde_json::from_str(r#"{"approvals":{"delete":"auto"},"cpus":2,"memory":"none"}"#)
                .unwrap();
        assert_eq!(s.approvals[&ApprovalKind::Delete], ApprovalMode::Auto);
        assert_eq!((s.cpus, s.memory), (Limit::Fixed(2), Limit::Unlimited));
    }

    #[test]
    fn the_network_is_an_allowlist_with_the_provider_checked_by_default() {
        let old: Settings = serde_json::from_str(r#"{"relayLimit":3}"#).unwrap();
        assert_eq!(old.network, NetworkMode::Allowlist);
        assert_eq!(old.network_lists, ["fournisseur"]);
        assert!(old.network_allow.is_empty() && old.network_block.is_empty());
        assert!(old.secrets.is_empty());
        let json = serde_json::to_value(Settings::default()).unwrap();
        assert_eq!(json["network"], "allowlist");
        assert_eq!(json["networkLists"], serde_json::json!(["fournisseur"]));
        assert_eq!(json["networkAllow"], serde_json::json!([]));
        assert_eq!(json["networkBlock"], serde_json::json!([]));
        assert_eq!(json["secrets"], serde_json::json!([]));
    }

    #[test]
    fn card_settings_are_the_safest_by_default() {
        let old: Settings = serde_json::from_str(r#"{"relayLimit":3}"#).unwrap();
        assert_eq!(old.card_network, binome_core::cartes::CardNetwork::Ask);
        assert!(old.card_history);
        let json = serde_json::to_value(Settings::default()).unwrap();
        assert_eq!(json["cardNetwork"], "ask");
        assert_eq!(json["cardHistory"], true);
        assert_eq!(old.bus_rate, 50, "50 événements par seconde et par carte");
        assert_eq!(old.drop_folder, "deposes");
        assert_eq!(json["dropFolder"], "deposes");
    }

    #[test]
    fn projects_are_backed_up_every_day_on_the_pc_by_default() {
        let old: Settings = serde_json::from_str(r#"{"relayLimit":3}"#).unwrap();
        assert_eq!((old.backup_every, old.backup_files), (24, true));
        assert_eq!((old.backup_days, old.backup_weeks), (7, 4));
        assert_eq!(old.backup_dir, None);
        assert_eq!(old.backup_exclude, crate::sauvegardes::EXCLUS);
        assert_eq!(validate_backups(&old, "/p".as_ref()), Ok(()));
    }

    #[test]
    fn backup_settings_are_checked() {
        let dir = tempfile::tempdir().unwrap();
        let projets = dir.path().join("projets");
        std::fs::create_dir_all(&projets).unwrap();
        let lien = dir.path().join("lien");
        std::os::unix::fs::symlink(&projets, &lien).unwrap();
        let bon = Settings::default();
        let essai = |f: &dyn Fn(&mut Settings)| {
            let mut s = bon.clone();
            f(&mut s);
            validate_backups(&s, &projets)
        };
        let chemin = |p: &std::path::Path| Some(p.to_str().unwrap().to_string());
        assert_eq!(essai(&|s| s.backup_every = 0), Ok(()));
        assert_eq!(essai(&|s| s.backup_every = 8760), Ok(()));
        assert!(essai(&|s| s.backup_every = 8761).is_err());
        assert_eq!(
            essai(&|s| (s.backup_days, s.backup_weeks) = (3650, 520)),
            Ok(())
        );
        assert_eq!(essai(&|s| (s.backup_days, s.backup_weeks) = (1, 0)), Ok(()));
        assert!(essai(&|s| s.backup_days = 0).is_err());
        assert!(essai(&|s| s.backup_days = 3651).is_err());
        assert!(essai(&|s| s.backup_weeks = 521).is_err());
        for nom in ["", " ", "a/b", "espace-agents"] {
            assert!(essai(&|s| s.backup_exclude = vec!["ok".into(), nom.into()]).is_err());
        }
        assert_eq!(
            essai(&|s| s.backup_dir = chemin(&dir.path().join("ailleurs"))),
            Ok(())
        );
        assert!(essai(&|s| s.backup_dir = Some("relatif".into())).is_err());
        assert!(essai(&|s| s.backup_dir = Some("/a/../b".into())).is_err());
        for dedans in [projets.clone(), projets.join("pas/encore"), lien.join("x")] {
            assert_eq!(
                essai(&|s| s.backup_dir = chemin(&dedans)).unwrap_err(),
                "les sauvegardes ne peuvent pas être dans le dossier des projets"
            );
        }
    }

    #[test]
    fn voice_settings_stay_on_the_pc_and_send_nothing_by_default() {
        let old: Settings = serde_json::from_str(r#"{"relayLimit":3}"#).unwrap();
        assert_eq!(old.voice_engine, VoiceEngine::Binome);
        assert_eq!(old.voice_model, "auto");
        assert_eq!(old.voice_language, "auto");
        assert!(!old.voice_auto_send);
        assert_eq!(old.voice_shortcut, "Ctrl+Space");
        assert_eq!(old.voice_shortcut, DEFAULT_VOICE_SHORTCUT);
        assert_eq!(old.models_dir, None);
        let json = serde_json::to_value(Settings::default()).unwrap();
        assert_eq!(json["voiceEngine"], "binome");
        assert_eq!(json["voiceModel"], "auto");
        assert_eq!(json["voiceLanguage"], "auto");
        assert_eq!(json["voiceAutoSend"], false);
        assert_eq!(json["voiceShortcut"], "Ctrl+Space");
        assert_eq!(json["modelsDir"], serde_json::Value::Null);
        for (text, engine) in [
            ("binome", VoiceEngine::Binome),
            ("tool", VoiceEngine::Tool),
            ("off", VoiceEngine::Off),
        ] {
            let s: Settings =
                serde_json::from_value(serde_json::json!({ "voiceEngine": text })).unwrap();
            assert_eq!(s.voice_engine, engine);
        }
    }

    #[test]
    fn voice_values_are_checked() {
        for ok in ["auto", "fr", "en", "yue"] {
            assert_eq!(validate_language(ok), Ok(()), "{ok}");
        }
        for bad in ["", "f", "FR", "fran", "f1", "fr-FR"] {
            assert_eq!(
                validate_language(bad).unwrap_err(),
                format!("langue inconnue : « {bad} » (auto, ou un code comme fr)")
            );
        }
        for ok in ["auto", "whisper-small", "voxtype:ggml-base.en"] {
            assert_eq!(validate_voice_model(ok), Ok(()), "{ok}");
        }
        let long = "a".repeat(101);
        assert_eq!(validate_voice_model(&long[..100]), Ok(()));
        for bad in ["", "Whisper", "a b", "../x", "a..b", long.as_str()] {
            assert_eq!(
                validate_voice_model(bad).unwrap_err(),
                format!("modèle invalide : « {bad} »")
            );
        }
        assert_eq!(validate_models_dir(None), Ok(()));
        assert_eq!(validate_models_dir(Some("/home/m/modeles")), Ok(()));
        assert_eq!(
            validate_models_dir(Some("modeles")).unwrap_err(),
            "le dossier des modèles doit être un chemin absolu"
        );
        let s = Settings {
            voice_language: "FR".into(),
            ..Default::default()
        };
        assert!(validate_voice(&s).unwrap_err().contains("langue"));
        let s = Settings {
            voice_model: "A".into(),
            ..Default::default()
        };
        assert!(validate_voice(&s).unwrap_err().contains("modèle"));
        let s = Settings {
            models_dir: Some("x".into()),
            ..Default::default()
        };
        assert!(validate_voice(&s).unwrap_err().contains("absolu"));
        assert_eq!(validate_voice(&Settings::default()), Ok(()));
    }

    #[test]
    fn the_themes_are_encre_and_papier_and_old_values_are_still_read() {
        assert_eq!(Settings::default().theme, Theme::System);
        for (text, theme) in [
            ("system", Theme::System),
            ("encre", Theme::Encre),
            ("papier", Theme::Papier),
        ] {
            let s: Settings = serde_json::from_str(&format!(r#"{{"theme":"{text}"}}"#)).unwrap();
            assert_eq!(s.theme, theme);
            assert_eq!(serde_json::to_value(s).unwrap()["theme"], text);
        }
        // Valeurs enregistrées avant Encre et Papier.
        for (old, theme, now) in [
            ("dark", Theme::Encre, "encre"),
            ("light", Theme::Papier, "papier"),
        ] {
            let s: Settings = serde_json::from_str(&format!(r#"{{"theme":"{old}"}}"#)).unwrap();
            assert_eq!(s.theme, theme);
            assert_eq!(serde_json::to_value(s).unwrap()["theme"], now);
        }
    }

    #[test]
    fn no_accent_by_default_and_only_six_digit_hex_colours_are_accepted() {
        assert_eq!(Settings::default().accent, None);
        let none: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(none.accent, None);
        assert_eq!(
            serde_json::to_value(Settings::default()).unwrap()["accent"],
            serde_json::Value::Null
        );
        assert_eq!(validate_accent(None), Ok(()));
        for ok in ["#d2ff3c", "#00AAff", "#000000"] {
            assert_eq!(validate_accent(Some(ok)), Ok(()), "{ok}");
        }
        for bad in [
            "",
            "d2ff3c",
            "#d2ff3",
            "#d2ff3c0",
            "#g2ff3c",
            "red",
            "#fff",
            "#d2ff3c;}",
            "rgb(0 0 0)",
            "#ébcdef",
        ] {
            let err = validate_accent(Some(bad)).unwrap_err();
            assert!(err.contains("accent"), "{bad} : {err}");
        }
    }

    #[test]
    fn agents_run_in_containers_automatically_by_default() {
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(s.containers, ContainerPref::Auto);
        assert_eq!(
            serde_json::to_value(Settings::default()).unwrap()["containers"],
            "auto"
        );
        for (text, pref) in [
            ("auto", ContainerPref::Auto),
            ("podman", ContainerPref::Podman),
            ("docker", ContainerPref::Docker),
            ("off", ContainerPref::Off),
        ] {
            let s: Settings =
                serde_json::from_str(&format!(r#"{{"containers":"{text}"}}"#)).unwrap();
            assert_eq!(s.containers, pref);
            assert_eq!(serde_json::to_value(s).unwrap()["containers"], text);
        }
    }

    fn agent(id: &str, name: &str, harness: &str) -> ProjectAgent {
        ProjectAgent {
            id: id.into(),
            name: name.into(),
            harness: harness.into(),
            model: None,
            effort: None,
            machine: None,
            role: None,
            max_instances: None,
            efforts: None,
            options: Default::default(),
            spawned_by: None,
            based_on: None,
            folders: None,
            mcp: None,

            overrides: Overrides::default(),
        }
    }

    #[test]
    fn no_extra_folder_by_default_and_they_are_read_back() {
        assert!(Settings::default().extra_folders.is_empty());
        let json = serde_json::to_value(Settings::default()).unwrap();
        assert_eq!(json["extraFolders"], serde_json::json!([]));
        let s: Settings = serde_json::from_str(
            r#"{"extraFolders":[{"path":"/a","name":"A","write":true},{"path":"/b","name":"B"}]}"#,
        )
        .unwrap();
        assert_eq!(s.extra_folders.len(), 2);
        assert!(s.extra_folders[0].write);
        assert!(!s.extra_folders[1].write, "lecture seule par défaut");
    }

    #[test]
    fn an_agent_sees_every_folder_unless_it_has_a_selection() {
        let plain = serde_json::to_value(agent("a1", "A", "x")).unwrap();
        assert!(plain.get("folders").is_none(), "absent : tous les dossiers");
        let mut picky = agent("a1", "A", "x");
        picky.folders = Some(vec!["Docs".into()]);
        let json = serde_json::to_value(&picky).unwrap();
        assert_eq!(json["folders"], serde_json::json!(["Docs"]));
        assert_eq!(serde_json::from_value::<ProjectAgent>(json).unwrap(), picky);
        assert_eq!(
            ProjectAgent::new("x", HarnessPrefs::default()).folders,
            None
        );
    }

    #[test]
    fn what_an_agent_does_not_change_is_absent_from_the_json() {
        let plain = serde_json::to_value(agent("a1", "Rédacteur", "x")).unwrap();
        assert_eq!(
            plain,
            serde_json::json!({
                "id": "a1", "name": "Rédacteur", "harness": "x", "model": null, "effort": null
            })
        );
        let mut full = agent("a2", "Copie", "x");
        full.max_instances = Some(2);
        full.efforts = Some(plage(Some("low"), None, true));
        full.spawned_by = Some("flux:1".into());
        full.based_on = Some("a3".into());
        let json = serde_json::to_value(&full).unwrap();
        assert_eq!(json["maxInstances"], 2);
        assert_eq!(
            json["efforts"],
            serde_json::json!({ "min": "low", "max": null, "strict": true })
        );
        assert_eq!(json["spawnedBy"], "flux:1");
        assert_eq!(json["basedOn"], "a3");
        // Et on les relit, avec leurs valeurs par défaut quand ils manquent.
        assert_eq!(serde_json::from_value::<ProjectAgent>(json).unwrap(), full);
        // D'un projet d'avant les fils : le réglage qui n'existe plus s'oublie.
        let old: ProjectAgent =
            serde_json::from_str(r#"{"id":"a","name":"n","harness":"h","duplicable":true}"#)
                .unwrap();
        assert_eq!(old, agent("a", "n", "h"));
    }

    #[test]
    fn an_agent_of_a_step_is_not_of_the_project() {
        let mut a = agent("a1", "Copie", "x");
        assert!(!a.de_passage());
        a.spawned_by = Some("flux:1".into());
        assert!(a.de_passage());
    }

    #[test]
    fn an_agent_works_in_several_threads_and_a_local_model_in_one() {
        let mut a = agent("a1", "Copie", "x");
        assert_eq!((a.instances(false), a.instances(true)), (4, 1));
        a.max_instances = Some(3);
        assert_eq!((a.instances(false), a.instances(true)), (3, 3));
        assert_eq!(validate_agents(std::slice::from_ref(&a)), Ok(()));
        a.max_instances = Some(0);
        assert_eq!(a.instances(false), 1);
        assert_eq!(
            validate_agents(&[a]).unwrap_err(),
            "l'agent « Copie » doit pouvoir travailler dans un fil"
        );
    }

    fn plage(min: Option<&str>, max: Option<&str>, strict: bool) -> EffortRange {
        EffortRange {
            min: min.map(String::from),
            max: max.map(String::from),
            strict,
        }
    }

    #[test]
    fn an_effort_range_holds_its_bounds() {
        let r = plage(Some("low"), Some("high"), false);
        let dedans = |r: &EffortRange| {
            ["minimal", "low", "medium", "high", "xhigh"].map(|e| r.contains(e, &[]).unwrap())
        };
        assert_eq!(dedans(&r), [false, true, true, true, false]);
        assert_eq!(
            dedans(&plage(None, Some("low"), true)),
            [true, true, false, false, false]
        );
        assert_eq!(
            dedans(&plage(Some("xhigh"), None, true)),
            [false, false, false, false, true]
        );
        assert_eq!(dedans(&EffortRange::default()), [true; 5]);
        // Un nom inconnu ne se range pas.
        assert_eq!(r.contains("turbo", &[]), None);
        assert_eq!(plage(Some("turbo"), None, true).contains("low", &[]), None);
        assert_eq!(plage(None, Some("turbo"), true).contains("low", &[]), None);
        // Sauf dans l'ordre où son harness le range.
        let eco = plage(None, Some("eco"), true);
        let annonces = ["eco", "turbo"];
        assert_eq!(eco.contains("eco", &annonces), Some(true));
        assert_eq!(eco.contains("turbo", &annonces), Some(false));
    }

    #[test]
    fn a_harness_can_provide_several_agents() {
        let agents = [
            agent("a1", "Rédacteur", "opencode"),
            agent("a2", "Critique", "opencode"),
            agent("a3", "Codeur", "codex"),
        ];
        assert_eq!(validate_agents(&agents), Ok(()));
        assert_eq!(validate_agents(&[]), Ok(()));
    }

    #[test]
    fn agents_need_a_unique_id_and_name() {
        let err = |list: &[ProjectAgent]| validate_agents(list).unwrap_err();
        assert_eq!(
            err(&[agent("a1", "  ", "opencode")]),
            "un agent doit avoir un nom"
        );
        assert_eq!(
            err(&[agent("", "Rédacteur", "opencode")]),
            "un agent doit avoir un identifiant"
        );
        assert_eq!(
            err(&[agent("a1", "Rédacteur", "")]),
            "l'agent « Rédacteur » doit avoir un harness"
        );
        assert_eq!(
            err(&[agent("a1", "Rédacteur", "x"), agent("a1", "Critique", "x")]),
            "deux agents ont le même identifiant"
        );
        assert_eq!(
            err(&[
                agent("a1", "Rédacteur", "x"),
                agent("a2", " rédacteur ", "y")
            ]),
            "deux agents s'appellent « rédacteur »"
        );
    }

    #[test]
    fn the_default_agent_is_named_assistant() {
        let a = ProjectAgent::new("opencode", HarnessPrefs::default());
        assert_eq!(a.name, DEFAULT_AGENT_NAME);
        assert_eq!(a.harness, "opencode");
        let b = ProjectAgent::new(
            "opencode",
            HarnessPrefs {
                enabled: true,
                model: Some("m".into()),
                effort: Some("high".into()),
                ..Default::default()
            },
        );
        assert_ne!(a.id, b.id, "chaque agent a son identifiant");
        assert!(!a.id.is_empty());
        assert_eq!(b.model.as_deref(), Some("m"));
        assert_eq!(b.effort.as_deref(), Some("high"));
        assert_eq!((a.spawned_by, a.based_on), (None, None));
    }

    #[test]
    fn an_agent_works_where_it_asks_or_where_its_harness_does() {
        let mut s = Settings::default();
        let mut a = agent("a1", "Rédacteur", "pi");
        assert_eq!(s.machine_de(&a), Choix::Auto);
        let json = r#"{"machine":"seulement:pc"}"#;
        s.harnesses
            .insert("pi".into(), serde_json::from_str(json).unwrap());
        assert_eq!(s.machine_de(&a), Choix::Seulement("pc".into()));
        assert_eq!(s.machine_du_harness("codex"), Choix::Auto);
        // Un nouvel agent suit son harness, sans copier son réglage.
        let neuf = ProjectAgent::new("pi", s.harnesses["pi"].clone());
        assert_eq!(neuf.machine, None);
        a.machine = Some(Choix::Auto);
        assert_eq!(s.machine_de(&a), Choix::Auto);

        let ecrit = serde_json::to_value(&a).unwrap();
        assert_eq!(ecrit["machine"], "auto");
        assert!(
            serde_json::to_value(&neuf)
                .unwrap()
                .get("machine")
                .is_none()
        );
        let faux = r#"{"machine":"seulement:Mon PC"}"#;
        assert!(serde_json::from_str::<HarnessPrefs>(faux).is_err());
    }

    #[test]
    fn delete_phrase_uses_the_first_word() {
        assert_eq!(delete_phrase("Calcul quantique"), "supprimer calcul");
        assert_eq!(delete_phrase("  Été 2026 !"), "supprimer été");
        assert_eq!(delete_phrase("!!!"), "supprimer projet");
        assert!(confirms_delete("Calcul quantique", "  Supprimer   CALCUL "));
        assert!(!confirms_delete("Calcul quantique", "supprimer"));
        assert!(!confirms_delete("Calcul quantique", "supprimer quantique"));
    }

    #[test]
    fn la_conversation_vocale_a_ses_defauts_et_ses_bornes() {
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!((s.voice_pause, s.voice_delay), (800, 500));
        assert_eq!(s.voice_condenser, "");
        assert_eq!(s.voice_busy, VoiceBusy::Wait);
        assert_eq!(s.voice_sensitivity, VoiceSensitivity::Normal);
        assert!(s.voice_words.stop.contains(&"arrête".to_string()));
        for (ms, ok) in [(299, false), (300, true), (10_000, true), (10_001, false)] {
            assert_eq!(validate_voice_pause(ms).is_ok(), ok, "{ms}");
        }
        assert!(validate_voice_delay(0).is_ok() && validate_voice_delay(10_000).is_ok());
        assert!(validate_voice_delay(10_001).is_err());
        let long = format!("ollama/{}", "a".repeat(193));
        for ok in ["", "ollama/qwen3:4b", "omarchy/org/modele", &long] {
            assert!(validate_condenser(ok).is_ok(), "{ok}");
        }
        let trop = format!("{long}a");
        for bad in ["qwen", "/qwen", "ollama/", "ollama/a\nb", &trop] {
            assert!(validate_condenser(bad).is_err(), "{bad}");
        }
        let avec = |f: &dyn Fn(&mut Settings)| {
            let mut s = Settings::default();
            f(&mut s);
            validate_voice(&s)
        };
        assert!(avec(&|s| s.voice_pause = 0).unwrap_err().contains("pause"));
        assert!(
            avec(&|s| s.voice_delay = 20_000)
                .unwrap_err()
                .contains("délai")
        );
        assert!(
            avec(&|s| s.voice_condenser = "x".into())
                .unwrap_err()
                .contains("condenseur")
        );
        assert!(avec(&|s| s.voice_words.stop = vec!["a".repeat(40); 20]).is_ok());
        assert!(avec(&|s| s.voice_words.stop = vec!["a".into(); 21]).is_err());
        assert!(avec(&|s| s.voice_words.wait = vec!["a".repeat(41)]).is_err());
        assert!(avec(&|s| s.voice_words.cancel = vec![" ".into()]).is_err());
    }

    #[test]
    fn rien_n_est_lu_a_voix_haute_sans_le_demander() {
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(s.speech, Speech::Button);
        assert_eq!((s.speech_voice.as_str(), s.speech_speed), ("auto", 100));
        assert_eq!(s.speech_language, "auto");
        assert!(!s.voice_reply);
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["speech"], "button");
        assert_eq!(json["voiceReply"], false);
        for (n, ok) in [(49, false), (50, true), (200, true), (201, false)] {
            assert_eq!(validate_speech_speed(n).is_ok(), ok, "{n}");
        }
        let avec = |f: &dyn Fn(&mut Settings)| {
            let mut s = Settings::default();
            f(&mut s);
            validate_voice(&s)
        };
        assert!(avec(&|s| s.speech_voice = "supertonic-3:f1".into()).is_ok());
        assert!(avec(&|s| s.speech_voice = "Voix".into()).is_err());
        assert!(avec(&|s| s.speech_language = "FR".into()).is_err());
        assert!(
            avec(&|s| s.speech_speed = 10)
                .unwrap_err()
                .contains("vitesse")
        );
    }

    #[test]
    fn the_technical_log_is_small_and_bounded() {
        let mut s = Settings::default();
        assert_eq!(s.journal_size, 5);
        for (n, bon) in [(0, true), (100, true), (101, false)] {
            s.journal_size = n;
            assert_eq!(validate_journal(&s).is_ok(), bon, "{n}");
        }
    }

    #[test]
    fn shortcuts_are_few_and_short() {
        let avec = |l: &[(&str, &str)]| {
            validate_shortcuts(&Settings {
                shortcuts: l
                    .iter()
                    .map(|(a, t)| (a.to_string(), t.to_string()))
                    .collect(),
                ..Settings::default()
            })
        };
        assert!(Settings::default().shortcuts.is_empty());
        let long = "é".repeat(60);
        for bons in [&[][..], &[("annuler", "Alt+Z")], &[("x", &long)]] {
            assert_eq!(avec(bons), Ok(()));
        }
        let trop = "é".repeat(61);
        for t in ["", "  ", "Ctrl+\n", &trop] {
            assert_eq!(
                avec(&[("annuler", t)]),
                Err("Le raccourci de « annuler » est vide ou trop long.".into()),
                "{t:?}"
            );
        }
        assert!(avec(&[("", "Alt+Z")]).is_err());
        let noms: Vec<String> = (0..101).map(|i| format!("a{i}")).collect();
        let tous: Vec<(&str, &str)> = noms.iter().map(|n| (n.as_str(), "Alt+Z")).collect();
        assert_eq!(avec(&tous[..100]), Ok(()));
        assert_eq!(
            avec(&tous),
            Err("Au plus 100 raccourcis se règlent.".into())
        );
    }
}
