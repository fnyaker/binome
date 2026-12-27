//! Les vrais moteurs : Whisper et Silero VAD par whisper.cpp (`whisper-rs`),
//! Parakeet TDT par ONNX Runtime (`parakeet-rs`). Chacun est derrière sa
//! fonction cargo (voir `docs/voix.md`).
//!
//! Ce fichier n'a que du code d'appel aux bibliothèques : il est exercé par
//! le test lent (`cargo test -p binome-voix --release -- --ignored`), qui
//! demande les vrais modèles ; cargo-mutants l'ignore (`.cargo/mutants.toml`).

use std::path::Path;

use crate::catalogue::Engine;
use crate::parole::SpeechDetector;
use crate::transcription::Transcriber;

/// Le moteur est-il utilisable ici ? Sinon, pourquoi.
pub fn availability(engine: Engine) -> Result<(), String> {
    match engine {
        Engine::Whisper | Engine::Silero => whisper::available(),
        Engine::Parakeet => parakeet::available(),
        // Il ne sert pas à la voix : le serveur le charge lui-même.
        Engine::Granite => Ok(()),
    }
}

/// Charge un modèle de transcription.
pub fn load(engine: Engine, path: &Path) -> Result<Box<dyn Transcriber>, String> {
    match engine {
        Engine::Whisper => whisper::load(path),
        Engine::Parakeet => parakeet::load(path),
        Engine::Silero => Err("Silero repère la parole, il ne transcrit pas".into()),
        Engine::Granite => Err("Granite compare des textes, il ne transcrit pas".into()),
    }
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
            .map_err(|e| format!("modèle Whisper illisible ({}) : {e}", path.display()))?;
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
        let ctx = WhisperVadContext::new(&path.to_string_lossy(), params)
            .map_err(|e| format!("modèle Silero illisible ({}) : {e}", path.display()))?;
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

    const ABSENT: &str = "Binome a été compilé sans la fonction « whisper »";

    pub fn available() -> Result<(), String> {
        Err(ABSENT.into())
    }

    pub fn load(_: &Path) -> Result<Box<dyn Transcriber>, String> {
        Err(ABSENT.into())
    }

    pub fn load_vad(_: &Path) -> Result<Box<dyn SpeechDetector>, String> {
        Err(ABSENT.into())
    }
}

#[cfg(feature = "parakeet")]
mod parakeet {
    use super::*;
    use std::sync::OnceLock;

    use parakeet_rs::{ExecutionConfig, ParakeetTDT, Transcriber as _, ort};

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

    /// ONNX Runtime, chargé une fois.
    fn runtime() -> &'static Result<std::path::PathBuf, String> {
        static RUNTIME: OnceLock<Result<std::path::PathBuf, String>> = OnceLock::new();
        RUNTIME.get_or_init(|| {
            for path in candidates() {
                match ort::util::probe(&path) {
                    Some(minor) if minor >= MIN_MINOR => return Ok(path),
                    Some(minor) => {
                        return Err(format!(
                            "ONNX Runtime 1.{minor} trouvé ({}) : il faut 1.{MIN_MINOR} ou plus",
                            path.display()
                        ));
                    }
                    None => continue,
                }
            }
            Err("ONNX Runtime introuvable : installe le paquet onnxruntime (1.24 ou plus) ou donne son chemin dans ORT_DYLIB_PATH".into())
        })
    }

    pub fn available() -> Result<(), String> {
        runtime().as_ref().map(|_| ()).map_err(Clone::clone)
    }

    struct Parakeet {
        model: ParakeetTDT,
    }

    pub fn load(path: &Path) -> Result<Box<dyn Transcriber>, String> {
        let lib = runtime().as_ref().map_err(Clone::clone)?;
        let env = ort::init_from(lib)
            .map_err(|e| e.to_string())?
            .build()
            .map_err(|e| e.to_string())?;
        let config = ExecutionConfig::new().with_environment(env);
        let model = ParakeetTDT::from_pretrained(path, Some(config))
            .map_err(|e| format!("modèle Parakeet illisible ({}) : {e}", path.display()))?;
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
}

#[cfg(not(feature = "parakeet"))]
mod parakeet {
    use super::*;

    const ABSENT: &str = "Binome a été compilé sans la fonction « parakeet »";

    pub fn available() -> Result<(), String> {
        Err(ABSENT.into())
    }

    pub fn load(_: &Path) -> Result<Box<dyn Transcriber>, String> {
        Err(ABSENT.into())
    }
}
