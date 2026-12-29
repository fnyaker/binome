//! Transcription : un audio entre, le texte sort. Le moteur réel (Whisper,
//! Parakeet) est dans [`crate::moteurs`] ; ici, ce qui ne dépend pas de lui.

use std::sync::{Arc, Mutex};

use binome_langue::tr;

use crate::audio::{self, AudioError, RATE};
use crate::parole::{self, SpeechDetector};

/// Durée maximale d'un morceau donné au moteur.
pub const MAX_CHUNK_SECONDS: usize = 30;

/// Un moteur de transcription chargé, pour de l'audio mono à 16 kHz.
pub trait Transcriber: Send {
    /// `language` : `None` pour la détecter.
    fn transcribe(&mut self, audio: &[f32], language: Option<&str>) -> Result<String, String>;
}

/// Les appels reçus par le faux moteur : nombre d'échantillons, langue.
pub type Calls = Arc<Mutex<Vec<(usize, Option<String>)>>>;

/// Un faux moteur, pour les tests : il rend toujours le même texte et note
/// ce qu'on lui donne (nombre d'échantillons, langue).
#[derive(Clone, Default)]
pub struct FakeTranscriber {
    pub text: String,
    pub calls: Calls,
    /// Ce qu'il rend d'abord, dans l'ordre ; `text` ensuite.
    suite: Arc<Mutex<std::collections::VecDeque<Result<String, String>>>>,
}

impl FakeTranscriber {
    pub fn new(text: &str) -> Self {
        Self {
            text: text.into(),
            calls: Arc::default(),
            suite: Arc::default(),
        }
    }

    pub fn ensuite(&self, text: &str) {
        self.suite.lock().unwrap().push_back(Ok(text.into()));
    }

    /// Le moteur échouera à cette place.
    pub fn echouera(&self, erreur: &str) {
        self.suite.lock().unwrap().push_back(Err(erreur.into()));
    }
}

impl Transcriber for FakeTranscriber {
    fn transcribe(&mut self, audio: &[f32], language: Option<&str>) -> Result<String, String> {
        self.calls
            .lock()
            .unwrap()
            .push((audio.len(), language.map(str::to_string)));
        let suivant = self.suite.lock().unwrap().pop_front();
        suivant.unwrap_or_else(|| Ok(self.text.clone()))
    }
}

/// Ce qui empêche de transcrire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranscribeError {
    Audio(AudioError),
    Detector(String),
    Engine(String),
}

impl std::fmt::Display for TranscribeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TranscribeError::Audio(e) => write!(f, "{e}"),
            TranscribeError::Detector(e) => write!(f, "{}", tr!("détection de la parole : {e}")),
            TranscribeError::Engine(e) => write!(f, "{}", tr!("transcription : {e}")),
        }
    }
}

/// La parole d'un enregistrement, en morceaux prêts pour le moteur.
#[derive(Debug, Clone, PartialEq)]
pub struct Speech {
    pub chunks: Vec<Vec<f32>>,
    /// Durée de l'enregistrement, en secondes.
    pub duration: f64,
}

/// La langue telle que le moteur la veut : `auto` → `None`.
pub fn language_of(setting: &str) -> Option<&str> {
    (setting != "auto").then_some(setting)
}

/// Prépare un WAV (mono, 16 kHz), garde la parole et la découpe en morceaux
/// d'au plus [`MAX_CHUNK_SECONDS`].
pub fn speech(wav: &[u8], detector: &mut dyn SpeechDetector) -> Result<Speech, TranscribeError> {
    let samples = audio::prepare(wav).map_err(TranscribeError::Audio)?;
    let segments = detector
        .segments(&samples)
        .map_err(TranscribeError::Detector)?;
    let chunks = parole::chunks(&segments, MAX_CHUNK_SECONDS * RATE as usize)
        .into_iter()
        .map(|c| samples[c.start..c.end].to_vec())
        .collect();
    Ok(Speech {
        chunks,
        duration: samples.len() as f64 / RATE as f64,
    })
}

/// Transcrit chaque morceau et joint les textes.
pub fn transcribe_chunks(
    chunks: &[Vec<f32>],
    engine: &mut dyn Transcriber,
    language: &str,
) -> Result<String, TranscribeError> {
    let mut parts = Vec::new();
    for chunk in chunks {
        let text = engine
            .transcribe(chunk, language_of(language))
            .map_err(TranscribeError::Engine)?;
        let text = text.trim();
        if !text.is_empty() {
            parts.push(text.to_string());
        }
    }
    Ok(parts.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::tests::{sine, wav};
    use crate::parole::{EnergyDetector, Segment};

    fn speech_wav(parts: &[(f64, f32)]) -> Vec<u8> {
        let samples: Vec<f32> = parts
            .iter()
            .flat_map(|&(s, a)| sine(300.0, 16_000, s, a))
            .collect();
        // À 16 kHz : voir `a_recording_is_transcribed_with_the_chosen_model`.
        wav(16_000, 1, 16, false, &samples)
    }

    /// Un détecteur qui rend des segments fixés.
    struct Fixed(Vec<Segment>);
    impl SpeechDetector for Fixed {
        fn segments(&mut self, _: &[f32]) -> Result<Vec<Segment>, String> {
            Ok(self.0.clone())
        }
    }

    /// Rend un texte par morceau : « un », « », « deux »…
    struct Counting(usize);
    impl Transcriber for Counting {
        fn transcribe(&mut self, _: &[f32], _: Option<&str>) -> Result<String, String> {
            self.0 += 1;
            Ok(["", " un ", "", "deux", "  ", "trois"][self.0].to_string())
        }
    }

    #[test]
    fn the_language_auto_is_left_to_the_model() {
        assert_eq!(language_of("auto"), None);
        assert_eq!(language_of("fr"), Some("fr"));
    }

    #[test]
    fn speech_is_kept_and_silence_dropped() {
        let w = speech_wav(&[(0.5, 0.0), (1.0, 0.3), (0.5, 0.0)]);
        let s = speech(&w, &mut EnergyDetector).unwrap();
        assert!((s.duration - 2.0).abs() < 1e-9);
        assert_eq!(s.chunks.len(), 1);
        // La parole et ses marges seulement, à 16 kHz : 1,4 s environ.
        assert!(
            (21_000..24_000).contains(&s.chunks[0].len()),
            "{}",
            s.chunks[0].len()
        );
        assert!(s.chunks[0].iter().any(|v| v.abs() > 0.2));

        let s = speech(&speech_wav(&[(1.0, 0.0)]), &mut EnergyDetector).unwrap();
        assert!(s.chunks.is_empty());
        assert!((s.duration - 1.0).abs() < 1e-9);
    }

    #[test]
    fn speech_is_cut_into_chunks_of_thirty_seconds_at_most() {
        let long: Vec<f32> = (0..1_500_000).map(|i| i as f32 / 2e6).collect();
        let w = wav(16_000, 1, 32, true, &long);
        let seg = |a, b| Segment { start: a, end: b };
        let mut d = Fixed(vec![seg(0, 10), seg(16_000, 16_010), seg(500_000, 500_010)]);
        let s = speech(&w, &mut d).unwrap();
        assert_eq!(s.chunks.len(), 2);
        assert_eq!(s.chunks[0], long[..16_010]);
        assert_eq!(s.chunks[1], long[500_000..500_010]);
        assert_eq!(MAX_CHUNK_SECONDS * RATE as usize, 480_000);
        let mut d = Fixed(vec![seg(0, 480_000), seg(480_000, 480_001)]);
        assert_eq!(speech(&w, &mut d).unwrap().chunks.len(), 2);
        let mut d = Fixed(vec![seg(0, 479_999), seg(479_999, 480_000)]);
        assert_eq!(speech(&w, &mut d).unwrap().chunks.len(), 1);
    }

    #[test]
    fn chunks_are_transcribed_and_joined_without_empty_pieces() {
        let chunks = vec![vec![0.0; 5]; 5];
        assert_eq!(
            transcribe_chunks(&chunks, &mut Counting(0), "auto").unwrap(),
            "un deux trois"
        );
        let fake = FakeTranscriber::new("bonjour");
        let mut engine = fake.clone();
        assert_eq!(
            transcribe_chunks(&chunks[..2], &mut engine, "fr").unwrap(),
            "bonjour bonjour"
        );
        assert_eq!(
            *fake.calls.lock().unwrap(),
            [(5, Some("fr".to_string())), (5, Some("fr".to_string()))]
        );
        transcribe_chunks(&chunks[..1], &mut engine, "auto").unwrap();
        assert_eq!(fake.calls.lock().unwrap()[2], (5, None));
        assert_eq!(transcribe_chunks(&[], &mut engine, "auto").unwrap(), "");
        fake.ensuite("salut");
        assert_eq!(
            transcribe_chunks(&chunks[..2], &mut engine, "fr").unwrap(),
            "salut bonjour"
        );
        fake.echouera("plantage");
        assert_eq!(
            transcribe_chunks(&chunks[..1], &mut engine, "fr"),
            Err(TranscribeError::Engine("plantage".into()))
        );
    }

    #[test]
    fn errors_say_where_they_come_from() {
        assert!(matches!(
            speech(b"x", &mut EnergyDetector),
            Err(TranscribeError::Audio(_))
        ));
        struct Failing;
        impl SpeechDetector for Failing {
            fn segments(&mut self, _: &[f32]) -> Result<Vec<Segment>, String> {
                Err("modèle cassé".into())
            }
        }
        let w = speech_wav(&[(1.0, 0.3)]);
        let e = speech(&w, &mut Failing).unwrap_err();
        assert_eq!(e.to_string(), "détection de la parole : modèle cassé");
        struct Broken;
        impl Transcriber for Broken {
            fn transcribe(&mut self, _: &[f32], _: Option<&str>) -> Result<String, String> {
                Err("plantage".into())
            }
        }
        let e = transcribe_chunks(&[vec![0.0]], &mut Broken, "auto").unwrap_err();
        assert_eq!(e, TranscribeError::Engine("plantage".into()));
        assert_eq!(e.to_string(), "transcription : plantage");
        assert_eq!(
            TranscribeError::Audio(AudioError::TooLong).to_string(),
            AudioError::TooLong.to_string()
        );
    }
}
