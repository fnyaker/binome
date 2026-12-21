//! Vraies transcriptions, avec les vrais modèles : tests lents, ignorés par
//! défaut (la CI ne télécharge aucun modèle). À lancer avec
//! `cargo test -p binome-voix --release --test lent -- --ignored`.
//!
//! Les modèles sont téléchargés par le gestionnaire, une fois, dans
//! `BINOME_MODELES_TEST` (défaut : `target/modeles-test`).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use binome_voix::catalogue::{self, Engine};
use binome_voix::gestionnaire::{Manager, State};
use binome_voix::moteurs;
use binome_voix::parole::EnergyDetector;
use binome_voix::transcription::{speech, transcribe_chunks};

fn dir() -> PathBuf {
    std::env::var_os("BINOME_MODELES_TEST")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/modeles-test")
        })
}

/// L'échantillon de whisper.cpp (discours de J. F. Kennedy, domaine public),
/// à une révision figée, comme un modèle du catalogue.
fn jfk_catalogue() -> Vec<catalogue::ModelSpec> {
    let mut c = catalogue::builtin();
    c.extend(
        catalogue::parse(
            &serde_json::json!([{
                "id": "jfk", "name": "jfk.wav", "engine": "whisper", "usage": "transcription",
                "languages": "en", "license": "domaine public", "page": "https://github.com/ggml-org/whisper.cpp",
                "why": "échantillon de test",
                "files": [{
                    "name": "jfk.wav",
                    "url": "https://raw.githubusercontent.com/ggml-org/whisper.cpp/c331e9ca30b539cb5104150cabd654b6d6cd011c/samples/jfk.wav",
                    "size": 352078,
                    "sha256": "59dfb9a4acb36fe2a2affc14bacbee2920ff435cb13cc314a08c13f66ba7860e"
                }]
            }])
            .to_string(),
        )
        .unwrap(),
    );
    c
}

/// Installe un modèle (s'il ne l'est pas) et rend son chemin.
async fn installed(m: &Arc<Manager>, id: &str) -> PathBuf {
    if let Some(p) = m.installed_path(id) {
        return p;
    }
    let mut rx = m.subscribe();
    m.install(id).unwrap();
    loop {
        let p = tokio::time::timeout(Duration::from_secs(600), rx.recv())
            .await
            .expect("téléchargement trop long")
            .unwrap();
        if p.id != id {
            continue;
        }
        match p.state {
            State::Installed => return m.installed_path(id).unwrap(),
            State::Error => panic!("{id} : {:?}", p.message),
            _ => {}
        }
    }
}

fn words(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[tokio::test]
#[ignore = "lent : télécharge Whisper tiny (32 Mo), Silero VAD et un échantillon"]
async fn whisper_transcribes_a_short_wav() {
    let m = Manager::new(jfk_catalogue(), dir());
    let wav = std::fs::read(installed(&m, "jfk").await).unwrap();
    let model = installed(&m, "whisper-tiny").await;
    let vad = installed(&m, "silero-vad").await;

    let text = tokio::task::spawn_blocking(move || {
        // Silero VAD : de la parole, moins longue que l'enregistrement.
        let mut silero = moteurs::load_detector(&vad).unwrap();
        let samples = binome_voix::audio::prepare(&wav).unwrap();
        let segments = silero.segments(&samples).unwrap();
        assert!(!segments.is_empty());
        let spoken: usize = segments.iter().map(|s| s.len()).sum();
        assert!(spoken < samples.len(), "{segments:?}");

        let s = speech(&wav, &mut EnergyDetector).unwrap();
        assert!((s.duration - 11.0).abs() < 0.1, "{}", s.duration);
        let mut engine = moteurs::load(Engine::Whisper, &model).unwrap();
        let started = std::time::Instant::now();
        let text = transcribe_chunks(&s.chunks, engine.as_mut(), "en").unwrap();
        eprintln!("whisper tiny : « {text} » en {:?}", started.elapsed());
        text
    })
    .await
    .unwrap();
    assert!(
        words(&text).contains("ask not what your country can do for you"),
        "{text}"
    );
}

#[tokio::test]
#[ignore = "lent : télécharge Parakeet (660 Mo) ; demande ONNX Runtime 1.24 ou plus"]
async fn parakeet_transcribes_a_short_wav() {
    if let Err(why) = moteurs::availability(Engine::Parakeet) {
        eprintln!("Parakeet indisponible ici : {why}");
        return;
    }
    let m = Manager::new(jfk_catalogue(), dir());
    let wav = std::fs::read(installed(&m, "jfk").await).unwrap();
    let model = installed(&m, "parakeet-tdt-0.6b-v3").await;
    let text = tokio::task::spawn_blocking(move || {
        let s = speech(&wav, &mut EnergyDetector).unwrap();
        let mut engine = moteurs::load(Engine::Parakeet, &model).unwrap();
        transcribe_chunks(&s.chunks, engine.as_mut(), "auto").unwrap()
    })
    .await
    .unwrap();
    assert!(
        words(&text).contains("ask not what your country can do for you"),
        "{text}"
    );
}
