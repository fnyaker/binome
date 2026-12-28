//! La voix dans Binome, dans les deux sens (voir `docs/voix.md` et
//! `docs/lecture.md`) : détection des outils de dictée du PC, catalogue et
//! gestionnaire de modèles, préparation de l'audio, détection de la parole,
//! transcription locale et lecture à voix haute.
//!
//! [`Voice`] réunit le tout pour le serveur : l'état montré à l'interface
//! (outils, modèles, ce que fait le bouton micro) et la transcription.

pub mod audio;
pub mod catalogue;
pub mod conversation;
pub mod ecoute;
pub mod externes;
pub mod gestionnaire;
pub mod moteurs;
pub mod nombres;
pub mod outils;
pub mod parole;
pub mod supertonic;
pub mod synthese;
pub mod transcription;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use binome_langue::{dire, texte, tr};
use binome_store::{Speech, VoiceEngine};
use serde::Serialize;

use catalogue::{Engine, Usage};
use gestionnaire::{Manager, State};
use outils::{Tool, ToolSpec};
use parole::{EnergyDetector, SpeechDetector};
use synthese::{FauxSynthetiseur, KOKORO, Lecteur, LectureError, Phrase, Voix};
use transcription::{FakeTranscriber, TranscribeError, Transcriber};

/// Les réglages de la voix, effectifs pour un projet (ou l'application).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prefs {
    pub engine: VoiceEngine,
    pub model: String,
    pub language: String,
    pub auto_send: bool,
    pub shortcut: String,
    pub speech: Speech,
    /// La conversation vocale lit les réponses.
    pub reply: bool,
}

/// Un modèle tel que l'interface le montre : du catalogue, ou trouvé chez un
/// outil du PC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelEntry {
    pub id: String,
    pub name: String,
    pub engine: Engine,
    pub usage: Usage,
    pub size: u64,
    pub languages: String,
    pub license: String,
    pub why: String,
    /// L'outil qui l'a téléchargé ; `None` : le catalogue de Binome.
    pub source: Option<String>,
    pub state: State,
    pub received: u64,
    pub message: Option<String>,
    /// Le moteur qui le lit est là.
    pub usable: bool,
    /// Pourquoi il n'est pas utilisable.
    pub reason: Option<String>,
    /// Binome peut l'effacer (un modèle d'un outil ne l'est jamais).
    pub removable: bool,
    #[serde(skip)]
    pub path: Option<PathBuf>,
}

impl ModelEntry {
    /// Installé et lisible : on peut s'en servir.
    pub fn ready(&self) -> bool {
        self.state == State::Installed && self.usable
    }
}

/// Les textes du catalogue livré, `modeles.json`.
const DU_CATALOGUE: &[&str] = &[
    texte!("25 langues européennes"),
    texte!("Rapide sur processeur, avec la ponctuation ; 5,15 % d'erreurs en français (FLEURS)."),
    texte!("une centaine"),
    texte!("Le plus de langues."),
    texte!("Pour un petit PC."),
    texte!("Pour essayer : très léger, moins précis."),
    texte!("toutes"),
    texte!("Repère la parole mieux que l'énergie seule, avant la transcription."),
    texte!(
        "Trouve ce qui veut dire la même chose, même avec d'autres mots, dans toute la recherche du projet."
    ),
    texte!("31 langues, dont le français"),
    texte!(
        "Dix voix naturelles, rapide sur processeur, sans espeak. Sa licence interdit quelques usages (tromper, nuire)."
    ),
];

/// Un texte du catalogue dans la langue de Binome ; celui d'un autre catalogue
/// reste tel quel.
fn du_catalogue(ecrit: &str) -> String {
    let livre = DU_CATALOGUE.iter().find(|t| **t == ecrit);
    livre.map_or(ecrit, |t| dire(t)).to_string()
}

/// Ce que fait le bouton micro.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Action {
    /// Enregistrer, puis transcrire avec ce modèle.
    Record { model: String },
    /// Aucun modèle : proposer d'en installer un, ou l'outil du PC.
    Propose,
    /// Mettre le curseur dans le champ et laisser l'outil du PC écrire.
    Tool { tool: String },
    /// Pas de micro.
    Off,
}

/// L'état de la voix (`GET /api/voix`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub settings: Prefs,
    pub tools: Vec<Tool>,
    pub models: Vec<ModelEntry>,
    /// Les voix qui peuvent lire les messages.
    pub voices: Vec<Voix>,
    pub engines: Vec<String>,
    pub models_dir: PathBuf,
    pub action: Action,
}

/// Le modèle de transcription à utiliser : celui demandé s'il est prêt, ou le
/// premier prêt (`auto`).
pub fn choose<'a>(models: &'a [ModelEntry], wanted: &str) -> Option<&'a ModelEntry> {
    models
        .iter()
        .filter(|m| m.usage == Usage::Transcription && m.ready())
        .find(|m| wanted == "auto" || m.id == wanted)
}

/// Ce que fait le bouton micro avec ces réglages.
pub fn action(prefs: &Prefs, models: &[ModelEntry], tools: &[Tool]) -> Action {
    match prefs.engine {
        VoiceEngine::Off => Action::Off,
        VoiceEngine::Binome => match choose(models, &prefs.model) {
            Some(m) => Action::Record {
                model: m.id.clone(),
            },
            None => Action::Propose,
        },
        VoiceEngine::Tool => match tools.iter().find(|t| t.working) {
            Some(t) => Action::Tool { tool: t.id.clone() },
            None => Action::Propose,
        },
    }
}

/// Ce qui empêche la voix de répondre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceError {
    /// Aucun modèle de transcription prêt.
    NoModel,
    UnknownTool(String),
    Tool(String),
    Transcribe(TranscribeError),
}

impl std::fmt::Display for VoiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VoiceError::NoModel => write!(
                f,
                "{}",
                tr!(
                    "aucun modèle de transcription installé : installe-en un, ou utilise l'outil de dictée du PC"
                )
            ),
            VoiceError::UnknownTool(id) => {
                write!(f, "{}", tr!("outil de dictée introuvable : {id}"))
            }
            VoiceError::Tool(e) => write!(f, "{e}"),
            VoiceError::Transcribe(e) => write!(f, "{e}"),
        }
    }
}

/// Ce qu'a donné une transcription (`POST /api/voix/transcrire`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transcript {
    pub text: String,
    pub heard: bool,
    pub language: String,
    pub duration: f64,
    pub elapsed_ms: u64,
    pub model: String,
}

/// Où chercher les outils : les dossiers de commandes et le dossier personnel
/// (ceux des harness, relus à chaque détection).
pub type Search = Arc<dyn Fn() -> (Vec<PathBuf>, Option<PathBuf>) + Send + Sync>;

/// Un modèle chargé, gardé tant qu'on s'en sert.
type Loaded<T> = Arc<Mutex<Option<(PathBuf, Box<T>)>>>;

/// La voix de Binome.
pub struct Voice {
    manager: Arc<Manager>,
    tool_specs: Vec<ToolSpec>,
    search: Search,
    tools: tokio::sync::Mutex<Option<Vec<Tool>>>,
    /// Faux moteur (`BINOME_FAUX_TRANSCRIPTEUR`) : tout modèle installé le
    /// charge, et la détection se fait par l'énergie.
    fake: Option<FakeTranscriber>,
    engine: Loaded<dyn Transcriber>,
    detector: Loaded<dyn SpeechDetector>,
    lecteur: Arc<Lecteur>,
}

impl Voice {
    pub fn new(manager: Arc<Manager>, tool_specs: Vec<ToolSpec>, search: Search) -> Arc<Self> {
        Self::build(manager, tool_specs, search, None)
    }

    /// Avec un faux moteur qui rend toujours `text` (tests, test navigateur).
    pub fn with_fake(
        manager: Arc<Manager>,
        tool_specs: Vec<ToolSpec>,
        search: Search,
        fake: FakeTranscriber,
    ) -> Arc<Self> {
        Self::build(manager, tool_specs, search, Some(fake))
    }

    fn build(
        manager: Arc<Manager>,
        tool_specs: Vec<ToolSpec>,
        search: Search,
        fake: Option<FakeTranscriber>,
    ) -> Arc<Self> {
        // Les tests n'ont que leurs voix, pas celles d'un serveur du PC.
        let (kokoro, faux) = match &fake {
            Some(_) => (None, Some(FauxSynthetiseur::default())),
            None => (Some(KOKORO.to_string()), None),
        };
        Arc::new(Self {
            lecteur: Arc::new(Lecteur::new(search.clone(), kokoro, faux)),
            manager,
            tool_specs,
            search,
            tools: tokio::sync::Mutex::default(),
            fake,
            engine: Arc::default(),
            detector: Arc::default(),
        })
    }

    pub fn manager(&self) -> &Arc<Manager> {
        &self.manager
    }

    /// Les outils du PC, détectés à la première demande.
    pub async fn tools(&self) -> Vec<Tool> {
        let mut tools = self.tools.lock().await;
        if let Some(t) = tools.as_ref() {
            return t.clone();
        }
        let (dirs, home) = (self.search)();
        let found = outils::detect(&self.tool_specs, &dirs, home.as_deref()).await;
        *tools = Some(found.clone());
        found
    }

    /// Ce qui lit à voix haute.
    pub fn lecteur(&self) -> &Arc<Lecteur> {
        &self.lecteur
    }

    /// Lit une phrase avec une voix de ce PC : un WAV.
    pub async fn lire(&self, p: &Phrase) -> Result<Vec<u8>, LectureError> {
        self.lecteur.lire(&self.models(), p).await
    }

    /// Relance la détection des outils.
    pub async fn rescan(&self) -> Vec<Tool> {
        self.lecteur.oublier().await;
        self.tools.lock().await.take();
        self.tools().await
    }

    /// Le moteur est-il utilisable ? Le faux moteur les remplace tous.
    fn availability(&self, engine: Engine) -> Result<(), String> {
        match self.fake {
            Some(_) => Ok(()),
            None => moteurs::availability(engine),
        }
    }

    /// Les moteurs de la dictée utilisables.
    pub fn engines(&self) -> Vec<String> {
        if self.fake.is_some() {
            return vec!["faux".into()];
        }
        [Engine::Whisper, Engine::Parakeet, Engine::Silero]
            .into_iter()
            .filter(|e| moteurs::availability(*e).is_ok())
            .map(|e| e.name().to_string())
            .collect()
    }

    /// Les modèles du catalogue, puis ceux des outils du PC.
    pub fn models(&self) -> Vec<ModelEntry> {
        let usable = |engine| match self.availability(engine) {
            Ok(()) => (true, None),
            Err(why) => (false, Some(why)),
        };
        let mut out = Vec::new();
        for spec in self.manager.catalog() {
            let p = self
                .manager
                .progress(&spec.id)
                .expect("un modèle du catalogue a un état");
            let (usable, reason) = usable(spec.engine);
            out.push(ModelEntry {
                id: spec.id.clone(),
                name: spec.name.clone(),
                engine: spec.engine,
                usage: spec.usage,
                size: spec.size(),
                languages: du_catalogue(&spec.languages),
                license: spec.license.clone(),
                why: du_catalogue(&spec.why),
                source: None,
                removable: p.state != State::Absent,
                state: p.state,
                received: p.received,
                message: p.message,
                usable,
                reason,
                path: self.manager.installed_path(&spec.id),
            });
        }
        let (_, home) = (self.search)();
        for ext in externes::find(&self.tool_specs, home.as_deref()) {
            let (usable, reason) = usable(ext.engine);
            out.push(ModelEntry {
                id: ext.id,
                name: ext.name,
                engine: ext.engine,
                usage: ext.usage,
                size: ext.size,
                languages: String::new(),
                license: String::new(),
                why: String::new(),
                source: Some(ext.source),
                state: State::Installed,
                received: ext.size,
                message: None,
                usable,
                reason,
                removable: false,
                path: Some(ext.path),
            });
        }
        out
    }

    pub async fn status(&self, prefs: Prefs) -> Status {
        let tools = self.tools().await;
        let models = self.models();
        Status {
            action: action(&prefs, &models, &tools),
            settings: prefs,
            voices: self.lecteur.voix(&models).await,
            tools,
            models,
            engines: self.engines(),
            models_dir: self.manager.dir(),
        }
    }

    /// Déclenche l'enregistrement d'un outil du PC.
    pub async fn toggle(&self, id: &str) -> Result<(), VoiceError> {
        let tools = self.tools().await;
        let tool = tools
            .iter()
            .find(|t| t.id == id)
            .ok_or_else(|| VoiceError::UnknownTool(id.into()))?;
        outils::toggle(tool).await.map_err(VoiceError::Tool)
    }

    /// Transcrit un WAV avec le modèle des réglages.
    pub async fn transcribe(
        self: &Arc<Self>,
        wav: Vec<u8>,
        prefs: &Prefs,
    ) -> Result<Transcript, VoiceError> {
        let models = self.models();
        let model = choose(&models, &prefs.model)
            .cloned()
            .ok_or(VoiceError::NoModel)?;
        let silero = vad_path(&models, self.fake.is_some());
        let language = prefs.language.clone();
        let me = self.clone();
        tokio::task::spawn_blocking(move || me.transcribe_now(&wav, &model, silero, language))
            .await
            .expect("la transcription ne panique pas")
    }

    fn transcribe_now(
        &self,
        wav: &[u8],
        model: &ModelEntry,
        silero: Option<PathBuf>,
        language: String,
    ) -> Result<Transcript, VoiceError> {
        let started = std::time::Instant::now();
        let fail = |e: String| VoiceError::Transcribe(TranscribeError::Engine(e));
        let speech = {
            let mut slot = self.detector.lock().unwrap();
            let detector = silero.and_then(|path| {
                cached(&mut slot, &path, || moteurs::load_detector(&path))
                    .inspect_err(|e| tracing::warn!("Silero VAD : {e} ; détection par l'énergie"))
                    .ok()
            });
            match detector {
                Some(d) => transcription::speech(wav, d),
                None => transcription::speech(wav, &mut EnergyDetector),
            }
            .map_err(VoiceError::Transcribe)?
        };
        let text = if speech.chunks.is_empty() {
            String::new()
        } else {
            let path = model.path.clone().expect("un modèle prêt a un chemin");
            let mut slot = self.engine.lock().unwrap();
            let engine = cached(&mut slot, &path, || match &self.fake {
                Some(f) => Ok(Box::new(f.clone())),
                None => moteurs::load(model.engine, &path),
            })
            .map_err(fail)?;
            transcription::transcribe_chunks(&speech.chunks, engine, &language)
                .map_err(VoiceError::Transcribe)?
        };
        Ok(Transcript {
            heard: !speech.chunks.is_empty(),
            text,
            language,
            duration: speech.duration,
            elapsed_ms: started.elapsed().as_millis() as u64,
            model: model.id.clone(),
        })
    }
}

/// Le contenu d'un emplacement de modèle chargé, rechargé si le chemin change.
/// Silero VAD s'il est prêt (et pas de faux moteur) ; sinon `None` : la
/// détection par l'énergie.
fn vad_path(models: &[ModelEntry], fake: bool) -> Option<PathBuf> {
    if fake {
        return None;
    }
    models
        .iter()
        .find(|m| m.usage == Usage::Vad && m.ready())
        .and_then(|m| m.path.clone())
}

fn cached<'a, T: ?Sized>(
    slot: &'a mut Option<(PathBuf, Box<T>)>,
    path: &Path,
    load: impl FnOnce() -> Result<Box<T>, String>,
) -> Result<&'a mut T, String> {
    if slot.as_ref().is_none_or(|(p, _)| p != path) {
        *slot = None;
        *slot = Some((path.to_path_buf(), load()?));
    }
    Ok(slot.as_mut().expect("rempli juste avant").1.as_mut())
}

#[cfg(test)]
#[cfg(unix)]
mod tests;
