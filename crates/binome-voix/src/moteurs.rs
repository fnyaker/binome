//! Les vrais moteurs : Whisper et Silero VAD par whisper.cpp (`whisper-rs`),
//! Parakeet TDT et Supertonic par ONNX Runtime (`parakeet-rs`, et le `ort`
//! qu'elle apporte). Chacun est derrière sa
//! fonction cargo (voir `docs/voix.md`).
//!
//! Ce fichier n'a que du code d'appel aux bibliothèques : il est exercé par
//! le test lent (`cargo test -p binome-voix --release -- --ignored`), qui
//! demande les vrais modèles ; cargo-mutants l'ignore (`.cargo/mutants.toml`).

use std::path::Path;

use binome_langue::tr;

use crate::catalogue::Engine;
use crate::parole::SpeechDetector;
use crate::synthese::Synthesizer;
use crate::transcription::Transcriber;

/// Le moteur est-il utilisable ici ? Sinon, pourquoi.
pub fn availability(engine: Engine) -> Result<(), String> {
    match engine {
        Engine::Whisper | Engine::Silero => whisper::available(),
        Engine::Parakeet | Engine::Supertonic => onnx::available(),
        // Il ne sert pas à la voix : le serveur le charge lui-même.
        Engine::Granite => Ok(()),
    }
}

/// Charge un modèle de transcription.
pub fn load(engine: Engine, path: &Path) -> Result<Box<dyn Transcriber>, String> {
    match engine {
        Engine::Whisper => whisper::load(path),
        Engine::Parakeet => onnx::load(path),
        Engine::Silero => Err(tr!("Silero repère la parole, il ne transcrit pas").into()),
        Engine::Granite => Err(tr!("Granite compare des textes, il ne transcrit pas").into()),
        Engine::Supertonic => Err(tr!("Supertonic lit à voix haute, il ne transcrit pas").into()),
    }
}

/// Charge Supertonic, qui lit à voix haute.
pub fn load_synthesizer(path: &Path) -> Result<Box<dyn Synthesizer>, String> {
    onnx::load_synthesizer(path)
}

/// Charge Silero VAD.
pub fn load_detector(path: &Path) -> Result<Box<dyn SpeechDetector>, String> {
    whisper::load_vad(path)
}

/// Fils de calcul : ceux du PC, huit au plus.
#[cfg(feature = "whisper")]
fn threads() -> i32 {
    std::thread::available_parallelism().map_or(4, |n| n.get().min(8) as i32)
}

#[cfg(feature = "whisper")]
mod whisper {
    use super::*;
    use crate::audio::RATE;
    use crate::parole::Segment;
    use whisper_rs::{
        FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState,
        WhisperVadContext, WhisperVadContextParams, WhisperVadParams,
    };

    pub fn available() -> Result<(), String> {
        Ok(())
    }

    fn quiet() {
        // Sans fonction de journal, whisper.cpp se tait.
        whisper_rs::install_logging_hooks();
    }

    struct Whisper {
        state: WhisperState,
    }

    pub fn load(path: &Path) -> Result<Box<dyn Transcriber>, String> {
        quiet();
        let ctx = WhisperContext::new_with_params(path, WhisperContextParameters::default())
            .map_err(|e| {
                binome_langue::tr!("modèle Whisper illisible ({}) : {e}", path.display())
            })?;
        let state = ctx.create_state().map_err(|e| e.to_string())?;
        Ok(Box::new(Whisper { state }))
    }

    impl Transcriber for Whisper {
        fn transcribe(&mut self, audio: &[f32], language: Option<&str>) -> Result<String, String> {
            let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
            p.set_language(Some(language.unwrap_or("auto")));
            p.set_n_threads(threads());
            p.set_print_progress(false);
            p.set_print_realtime(false);
            p.set_print_special(false);
            p.set_print_timestamps(false);
            p.set_no_context(true);
            p.set_suppress_blank(true);
            self.state.full(p, audio).map_err(|e| e.to_string())?;
            let mut text = String::new();
            for segment in self.state.as_iter() {
                text.push_str(&segment.to_str_lossy().map_err(|e| e.to_string())?);
            }
            Ok(text)
        }
    }

    struct Silero {
        ctx: WhisperVadContext,
    }

    pub fn load_vad(path: &Path) -> Result<Box<dyn SpeechDetector>, String> {
        quiet();
        let mut params = WhisperVadContextParams::new();
        params.set_n_threads(threads());
        let ctx = WhisperVadContext::new(&path.to_string_lossy(), params).map_err(|e| {
            binome_langue::tr!("modèle Silero illisible ({}) : {e}", path.display())
        })?;
        Ok(Box::new(Silero { ctx }))
    }

    impl SpeechDetector for Silero {
        fn segments(&mut self, audio: &[f32]) -> Result<Vec<Segment>, String> {
            let mut params = WhisperVadParams::new();
            params.set_speech_pad(200);
            let found = self
                .ctx
                .segments_from_samples(params, audio)
                .map_err(|e| e.to_string())?;
            // Les bornes sont en centisecondes.
            let at = |cs: f32| ((cs as f64 / 100.0 * RATE as f64) as usize).min(audio.len());
            Ok(found
                .map(|s| Segment {
                    start: at(s.start),
                    end: at(s.end),
                })
                .filter(|s| !s.is_empty())
                .collect())
        }
    }
}

#[cfg(not(feature = "whisper"))]
mod whisper {
    use super::*;

    const ABSENT: &str = binome_langue::texte!("Binome a été compilé sans la fonction « whisper »");

    pub fn available() -> Result<(), String> {
        Err(binome_langue::dire(ABSENT).into())
    }

    pub fn load(_: &Path) -> Result<Box<dyn Transcriber>, String> {
        Err(binome_langue::dire(ABSENT).into())
    }

    pub fn load_vad(_: &Path) -> Result<Box<dyn SpeechDetector>, String> {
        Err(binome_langue::dire(ABSENT).into())
    }
}

#[cfg(feature = "parakeet")]
mod onnx {
    use super::*;
    use std::sync::OnceLock;

    use parakeet_rs::{ExecutionConfig, ParakeetTDT, Transcriber as _, ort};

    use crate::supertonic::{Config, bruit, indices, preparer, style};
    use crate::synthese::Son;
    use ort::session::Session;
    use ort::value::Tensor;

    /// Version minimale d'ONNX Runtime (fonction `api-24` de `ort`).
    const MIN_MINOR: u32 = 24;

    /// Où chercher ONNX Runtime : `ORT_DYLIB_PATH`, puis les noms usuels.
    fn candidates() -> Vec<std::path::PathBuf> {
        let mut out: Vec<std::path::PathBuf> = std::env::var_os("ORT_DYLIB_PATH")
            .filter(|p| !p.is_empty())
            .map(Into::into)
            .into_iter()
            .collect();
        for p in [
            "libonnxruntime.so",
            "libonnxruntime.so.1",
            "/usr/lib/libonnxruntime.so",
            "/usr/local/lib/libonnxruntime.so",
            "/usr/lib/x86_64-linux-gnu/libonnxruntime.so",
            "libonnxruntime.dylib",
            "onnxruntime.dll",
        ] {
            out.push(p.into());
        }
        out
    }

    /// Pourquoi ONNX Runtime ne sert pas. Gardé tel quel : la langue peut
    /// changer après la recherche.
    enum Manque {
        Ancien(u32, std::path::PathBuf),
        Introuvable,
    }

    impl Manque {
        fn dire(&self) -> String {
            match self {
                Manque::Ancien(minor, path) => binome_langue::tr!(
                    "ONNX Runtime 1.{minor} trouvé ({}) : il faut 1.{MIN_MINOR} ou plus",
                    path.display()
                ),
                Manque::Introuvable => binome_langue::tr!(
                    "ONNX Runtime introuvable : installe le paquet onnxruntime (1.24 ou plus) ou donne son chemin dans ORT_DYLIB_PATH"
                )
                .into(),
            }
        }
    }

    /// ONNX Runtime, chargé une fois.
    fn runtime() -> &'static Result<std::path::PathBuf, Manque> {
        static RUNTIME: OnceLock<Result<std::path::PathBuf, Manque>> = OnceLock::new();
        RUNTIME.get_or_init(|| {
            for path in candidates() {
                match ort::util::probe(&path) {
                    Some(minor) if minor >= MIN_MINOR => return Ok(path),
                    Some(minor) => return Err(Manque::Ancien(minor, path)),
                    None => continue,
                }
            }
            Err(Manque::Introuvable)
        })
    }

    pub fn available() -> Result<(), String> {
        runtime().as_ref().map(|_| ()).map_err(Manque::dire)
    }

    struct Parakeet {
        model: ParakeetTDT,
    }

    fn environment() -> Result<ort::environment::Environment, String> {
        let lib = runtime().as_ref().map_err(Manque::dire)?;
        ort::init_from(lib)
            .map_err(|e| e.to_string())?
            .build()
            .map_err(|e| e.to_string())
    }

    pub fn load(path: &Path) -> Result<Box<dyn Transcriber>, String> {
        let env = environment()?;
        let config = ExecutionConfig::new().with_environment(env);
        let model = ParakeetTDT::from_pretrained(path, Some(config)).map_err(|e| {
            binome_langue::tr!("modèle Parakeet illisible ({}) : {e}", path.display())
        })?;
        Ok(Box::new(Parakeet { model }))
    }

    impl Transcriber for Parakeet {
        fn transcribe(&mut self, audio: &[f32], _language: Option<&str>) -> Result<String, String> {
            // Parakeet reconnaît la langue seul.
            self.model
                .transcribe_samples(audio.to_vec(), crate::audio::RATE, 1, None)
                .map(|r| r.text)
                .map_err(|e| e.to_string())
        }
    }

    /// Supertonic : durée, texte, débruitage en quelques pas, puis son. Le
    /// déroulé est celui du code d'exemple de Supertone (MIT).
    struct Supertonic {
        dossier: std::path::PathBuf,
        config: Config,
        table: Vec<i64>,
        duree: Session,
        texte: Session,
        pas: Session,
        son: Session,
    }

    /// Pas de débruitage : la valeur du projet, bon compromis sur processeur.
    const PAS: usize = 8;

    pub fn load_synthesizer(path: &Path) -> Result<Box<dyn Synthesizer>, String> {
        let env = environment()?;
        // La lecture laisse la moitié du PC au reste.
        let fils = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4));
        let ouvrir = |nom: &str| -> Result<Session, String> {
            Session::builder(&env)
                .map_err(|e| e.to_string())?
                .with_intra_threads(fils)
                .map_err(|e| e.to_string())?
                .commit_from_file(path.join(nom))
                .map_err(|e| binome_langue::tr!("modèle Supertonic illisible ({nom}) : {e}"))
        };
        Ok(Box::new(Supertonic {
            config: crate::supertonic::lire_json(&path.join("tts.json"))?,
            table: crate::supertonic::lire_json(&path.join("unicode_indexer.json"))?,
            duree: ouvrir("duration_predictor.onnx")?,
            texte: ouvrir("text_encoder.onnx")?,
            pas: ouvrir("vector_estimator.onnx")?,
            son: ouvrir("vocoder.onnx")?,
            dossier: path.to_path_buf(),
        }))
    }

    type Valeur = Tensor<f32>;

    fn tenseur(forme: Vec<usize>, valeurs: Vec<f32>) -> Result<Valeur, String> {
        Tensor::from_array((forme, valeurs)).map_err(|e| e.to_string())
    }

    /// Lance une étape et rend sa seule sortie.
    fn etape(
        session: &mut Session,
        entrees: Vec<(
            std::borrow::Cow<'_, str>,
            ort::session::SessionInputValue<'_>,
        )>,
    ) -> Result<(Vec<usize>, Vec<f32>), String> {
        let sorties = session.run(entrees).map_err(|e| e.to_string())?;
        let (forme, valeurs) = sorties[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| e.to_string())?;
        Ok((
            forme.iter().map(|n| *n as usize).collect(),
            valeurs.to_vec(),
        ))
    }

    impl Synthesizer for Supertonic {
        fn synthesize(
            &mut self,
            texte: &str,
            voix: &str,
            langue: &str,
            vitesse: f32,
        ) -> Result<Son, String> {
            let ids = indices(&preparer(texte, langue), &self.table);
            let n = ids.len();
            let (style_texte, style_duree) = style(&self.dossier, voix)?;
            let style_texte = tenseur(style_texte.0, style_texte.1)?;
            let style_duree = tenseur(style_duree.0, style_duree.1)?;
            let ids = Tensor::from_array((vec![1, n], ids)).map_err(|e| e.to_string())?;
            let masque = tenseur(vec![1, 1, n], vec![1.0; n])?;
            let (_, duree) = etape(
                &mut self.duree,
                ort::inputs!["text_ids" => &ids, "style_dp" => &style_duree, "text_mask" => &masque],
            )?;
            let longueur = self.config.longueur(duree[0] / vitesse);
            let (forme, sens) = etape(
                &mut self.texte,
                ort::inputs!["text_ids" => &ids, "style_ttl" => &style_texte, "text_mask" => &masque],
            )?;
            let sens = tenseur(forme, sens)?;
            let [canaux, trames] = self.config.latent(longueur);
            let masque_son = tenseur(vec![1, 1, trames], vec![1.0; trames])?;
            let total = tenseur(vec![1], vec![PAS as f32])?;
            let mut x = bruit(canaux * trames);
            for pas in 0..PAS {
                let entree = tenseur(vec![1, canaux, trames], x)?;
                let pas = tenseur(vec![1], vec![pas as f32])?;
                x = etape(
                    &mut self.pas,
                    ort::inputs![
                        "noisy_latent" => &entree, "text_emb" => &sens, "style_ttl" => &style_texte,
                        "latent_mask" => &masque_son, "text_mask" => &masque,
                        "current_step" => &pas, "total_step" => &total
                    ],
                )?
                .1;
            }
            let latent = tenseur(vec![1, canaux, trames], x)?;
            let (_, mut son) = etape(&mut self.son, ort::inputs!["latent" => &latent])?;
            son.truncate(longueur);
            Ok(Son::nouveau(self.config.frequence(), &son))
        }
    }
}

#[cfg(not(feature = "parakeet"))]
mod onnx {
    use super::*;

    const ABSENT: &str =
        binome_langue::texte!("Binome a été compilé sans la fonction « parakeet »");

    pub fn available() -> Result<(), String> {
        Err(binome_langue::dire(ABSENT).into())
    }

    pub fn load(_: &Path) -> Result<Box<dyn Transcriber>, String> {
        Err(binome_langue::dire(ABSENT).into())
    }

    pub fn load_synthesizer(_: &Path) -> Result<Box<dyn Synthesizer>, String> {
        Err(binome_langue::dire(ABSENT).into())
    }
}
