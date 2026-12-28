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

/// Supertonic dit la phrase, Whisper la réécrit : la synthèse est comprise.
#[tokio::test]
#[ignore = "lent : télécharge Supertonic (401 Mo) et Whisper small (190 Mo) ; demande ONNX Runtime 1.24 ou plus"]
async fn supertonic_se_fait_comprendre_en_francais() {
    if let Err(why) = moteurs::availability(Engine::Supertonic) {
        eprintln!("Supertonic indisponible ici : {why}");
        return;
    }
    let m = Manager::new(catalogue::builtin(), dir());
    let supertonic = installed(&m, "supertonic-3").await;
    let whisper = installed(&m, "whisper-small").await;
    tokio::task::spawn_blocking(move || {
        let t = std::time::Instant::now();
        let mut lecteur = moteurs::load_synthesizer(&supertonic).unwrap();
        eprintln!("chargement : {:?}", t.elapsed());
        let mut oreille = moteurs::load(Engine::Whisper, &whisper).unwrap();
        let phrases = [
            (
                "f1",
                "fr",
                "J'ai corrigé les trois erreurs du fichier de configuration.",
                "trois erreurs du fichier de configuration",
            ),
            (
                "m2",
                "auto",
                "Veux-tu que je lance les tests maintenant ?",
                "que je lance les tests maintenant",
            ),
            (
                "f3",
                "en",
                "The build is green, and nothing else is left to do.",
                "nothing else is left to do",
            ),
            // Les nombres passent en lettres : en chiffres, il les lit mal.
            (
                "f2",
                "auto",
                "Il reste 214 fichiers à relire, et le port 5120 est pris.",
                "le port 5120 est pris",
            ),
        ];
        for (voix, langue, texte, attendu) in phrases {
            let t = std::time::Instant::now();
            let son = lecteur.synthesize(texte, voix, langue, 1.0).unwrap();
            let duree = son.echantillons.len() as f64 / son.frequence as f64;
            eprintln!("{voix} : {duree:.1} s de son en {:?}", t.elapsed());
            let wav = binome_voix::audio::encoder_wav(son.frequence, &son.echantillons);
            if let Some(d) = std::env::var_os("BINOME_SONS_TEST") {
                std::fs::write(
                    PathBuf::from(d).join(format!("supertonic-{voix}-{langue}.wav")),
                    &wav,
                )
                .unwrap();
            }
            let s = speech(&wav, &mut EnergyDetector).unwrap();
            let entendu = transcribe_chunks(&s.chunks, oreille.as_mut(), "auto").unwrap();
            eprintln!("entendu : « {entendu} »");
            assert!(words(&entendu).contains(attendu), "{entendu}");
        }
    })
    .await
    .unwrap();
}
