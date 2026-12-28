//! Tests de [`Voice`] : état, choix du modèle et de l'action, transcription
//! avec le faux moteur, outils du PC.

use super::*;
use crate::audio::tests::{sine, wav};
use crate::outils::tests::{script, systemctl};

fn catalog() -> Vec<catalogue::ModelSpec> {
    let file = |name: &str, size: u64| {
        serde_json::json!({
            "name": name, "url": format!("https://h/{name}"), "size": size,
            "sha256": "0".repeat(64)
        })
    };
    let model = |id: &str, engine: &str, usage: &str, files: Vec<serde_json::Value>| {
        serde_json::json!({
            "id": id, "name": id.to_uppercase(), "engine": engine, "usage": usage,
            "languages": "fr", "license": "MIT", "page": "https://x", "why": "w", "files": files
        })
    };
    catalogue::parse(
        &serde_json::json!([
            model(
                "pk",
                "parakeet",
                "transcription",
                vec![file("a.onnx", 3), file("vocab.txt", 2)]
            ),
            model(
                "wh",
                "whisper",
                "transcription",
                vec![file("ggml-wh.bin", 4)]
            ),
            model("vad", "silero", "vad", vec![file("ggml-silero.bin", 1)]),
        ])
        .to_string(),
    )
    .unwrap()
}

struct Pc {
    models: tempfile::TempDir,
    bin: tempfile::TempDir,
    home: tempfile::TempDir,
}

impl Pc {
    fn new() -> Self {
        Self {
            models: tempfile::tempdir().unwrap(),
            bin: tempfile::tempdir().unwrap(),
            home: tempfile::tempdir().unwrap(),
        }
    }

    fn search(&self) -> Search {
        let dirs = vec![self.bin.path().to_path_buf()];
        let home = self.home.path().to_path_buf();
        Arc::new(move || (dirs.clone(), Some(home.clone())))
    }

    fn voice(&self) -> Arc<Voice> {
        Voice::new(
            Manager::new(catalog(), self.models.path().to_path_buf()),
            outils::builtin(),
            self.search(),
        )
    }

    fn fake(&self, fake: &FakeTranscriber) -> Arc<Voice> {
        Voice::with_fake(
            Manager::new(catalog(), self.models.path().to_path_buf()),
            outils::builtin(),
            self.search(),
            fake.clone(),
        )
    }

    /// Installe un modèle du faux catalogue (des fichiers à la bonne taille).
    fn install(&self, id: &str) {
        for f in &catalog().into_iter().find(|m| m.id == id).unwrap().files {
            let p = self.models.path().join(id).join(&f.name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, vec![0u8; f.size as usize]).unwrap();
        }
    }

    fn voxtype(&self) {
        script(self.bin.path(), "voxtype", "echo 'voxtype 0.7.5'");
        systemctl(self.bin.path(), &["voxtype"]);
    }
}

fn prefs(engine: VoiceEngine, model: &str) -> Prefs {
    Prefs {
        engine,
        model: model.into(),
        language: "auto".into(),
        auto_send: false,
        shortcut: "Ctrl+Space".into(),
        speech: Default::default(),
        reply: false,
    }
}

fn entry(id: &str, usage: Usage, state: State, usable: bool) -> ModelEntry {
    ModelEntry {
        id: id.into(),
        name: id.into(),
        engine: Engine::Whisper,
        usage,
        size: 1,
        languages: String::new(),
        license: String::new(),
        why: String::new(),
        source: None,
        state,
        received: 0,
        message: None,
        usable,
        reason: None,
        removable: false,
        path: None,
    }
}

fn tool(id: &str, working: bool) -> Tool {
    Tool {
        id: id.into(),
        name: id.into(),
        path: PathBuf::from("/x"),
        version: None,
        working,
        service: None,
        shortcut: None,
        controllable: false,
        toggle: None,
    }
}

#[test]
fn the_first_ready_model_is_chosen_unless_one_is_asked() {
    let models = [
        entry("vad", Usage::Vad, State::Installed, true),
        entry("sens", Usage::Sens, State::Installed, true),
        entry("absent", Usage::Transcription, State::Absent, true),
        entry("unusable", Usage::Transcription, State::Installed, false),
        entry("a", Usage::Transcription, State::Installed, true),
        entry("b", Usage::Transcription, State::Installed, true),
    ];
    assert_eq!(choose(&models, "auto").unwrap().id, "a");
    assert_eq!(choose(&models, "b").unwrap().id, "b");
    // Un modèle demandé mais pas prêt : aucun (on ne prend pas un autre en douce).
    assert_eq!(choose(&models, "absent"), None);
    assert_eq!(choose(&models, "unusable"), None);
    assert_eq!(choose(&models, "vad"), None);
    assert_eq!(choose(&models, "sens"), None);
    assert_eq!(choose(&models, "inconnu"), None);
    assert_eq!(choose(&models[..4], "auto"), None);
    assert!(models[4].ready());
    assert!(!models[2].ready());
    assert!(!models[3].ready());
}

#[test]
fn the_microphone_records_proposes_or_hands_over_to_the_tool() {
    let ready = [entry("a", Usage::Transcription, State::Installed, true)];
    let tools = [tool("x", false), tool("voxtype", true)];
    let binome = prefs(VoiceEngine::Binome, "auto");
    assert_eq!(
        action(&binome, &ready, &tools),
        Action::Record { model: "a".into() }
    );
    assert_eq!(action(&binome, &[], &tools), Action::Propose);
    let by_tool = prefs(VoiceEngine::Tool, "auto");
    assert_eq!(
        action(&by_tool, &ready, &tools),
        Action::Tool {
            tool: "voxtype".into()
        }
    );
    // Sans outil qui marche, on propose (installer un modèle, ou réparer l'outil).
    assert_eq!(action(&by_tool, &ready, &tools[..1]), Action::Propose);
    assert_eq!(
        action(&prefs(VoiceEngine::Off, "auto"), &ready, &tools),
        Action::Off
    );
    assert_eq!(
        serde_json::to_value(Action::Record { model: "a".into() }).unwrap(),
        serde_json::json!({ "kind": "record", "model": "a" })
    );
    assert_eq!(
        serde_json::to_value(Action::Tool { tool: "t".into() }).unwrap(),
        serde_json::json!({ "kind": "tool", "tool": "t" })
    );
}

#[tokio::test]
async fn the_status_lists_catalogue_models_then_those_of_the_tools() {
    let pc = Pc::new();
    let p = pc
        .home
        .path()
        .join(".local/share/voxtype/models/ggml-base.bin");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, "12345").unwrap();
    pc.install("wh");
    let v = pc.voice();
    let s = v.status(prefs(VoiceEngine::Binome, "auto")).await;
    let ids: Vec<&str> = s.models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["pk", "wh", "vad", "voxtype:ggml-base"]);
    let pk = &s.models[0];
    assert_eq!(
        (pk.name.as_str(), pk.size, pk.state),
        ("PK", 5, State::Absent)
    );
    assert_eq!(
        (pk.languages.as_str(), pk.license.as_str(), pk.why.as_str()),
        ("fr", "MIT", "w")
    );
    assert!(!pk.removable);
    assert_eq!(pk.source, None);
    let wh = &s.models[1];
    assert_eq!((wh.state, wh.received), (State::Installed, 4));
    assert!(wh.removable);
    assert_eq!(wh.path, Some(pc.models.path().join("wh/ggml-wh.bin")));
    let ext = &s.models[3];
    assert_eq!(ext.source.as_deref(), Some("VoxType"));
    assert_eq!(
        (ext.state, ext.size, ext.received),
        (State::Installed, 5, 5)
    );
    assert!(!ext.removable);
    assert_eq!(ext.path, Some(p));
    assert_eq!(ext.usage, Usage::Transcription);
    assert_eq!(s.models_dir, pc.models.path());
    assert_eq!(s.settings, prefs(VoiceEngine::Binome, "auto"));
    assert!(s.tools.is_empty());
    // Whisper est compilé (fonction par défaut) : le modèle installé sert.
    if cfg!(feature = "whisper") {
        assert!(wh.usable && wh.reason.is_none());
        assert_eq!(s.action, Action::Record { model: "wh".into() });
        assert!(s.engines.contains(&"whisper".to_string()));
    } else {
        assert!(!wh.usable);
        assert!(wh.reason.as_deref().unwrap().contains("whisper"));
        assert_eq!(s.action, Action::Propose);
    }
}

#[tokio::test]
async fn a_download_in_progress_shows_in_the_status() {
    let pc = Pc::new();
    std::fs::create_dir_all(pc.models.path().join("pk")).unwrap();
    std::fs::write(pc.models.path().join("pk/a.onnx.partiel"), "1").unwrap();
    let v = pc.voice();
    let pk = v.models().remove(0);
    assert_eq!((pk.state, pk.received), (State::Partial, 1));
    // Un modèle partiel s'efface aussi.
    assert!(pk.removable);
}

#[tokio::test]
async fn the_fake_engine_makes_every_model_usable() {
    let pc = Pc::new();
    let v = pc.fake(&FakeTranscriber::new("bonjour"));
    assert_eq!(v.engines(), ["faux"]);
    assert!(v.models().iter().all(|m| m.usable && m.reason.is_none()));
    let v = pc.voice();
    let engines = v.engines();
    assert_eq!(
        engines.contains(&"whisper".to_string()),
        cfg!(feature = "whisper")
    );
    assert_eq!(
        engines.contains(&"silero".to_string()),
        cfg!(feature = "whisper")
    );
    assert!(!engines.contains(&"faux".to_string()));
}

#[tokio::test]
async fn une_phrase_est_lue_par_une_voix_de_ce_pc() {
    let pc = Pc::new();
    let voix = pc.home.path().join(".local/share/piper");
    std::fs::create_dir_all(&voix).unwrap();
    std::fs::write(voix.join("fr_FR-tom.onnx"), "x").unwrap();
    std::fs::write(voix.join("fr_FR-tom.onnx.json"), "{}").unwrap();
    script(
        pc.bin.path(),
        "piper",
        "[ \"$1\" = --version ] && echo 1 && exit 0\ncat > /dev/null\nprintf RIFFson",
    );
    let v = pc.fake(&FakeTranscriber::new(""));
    let phrase = Phrase {
        texte: "Bonjour.".into(),
        voix: "auto".into(),
        langue: "fr".into(),
        vitesse: 100,
    };
    assert_eq!(v.lire(&phrase).await.unwrap(), b"RIFFson");
}

#[tokio::test]
async fn a_recording_is_transcribed_with_the_chosen_model() {
    let pc = Pc::new();
    let fake = FakeTranscriber::new(" bonjour Binome ");
    let v = pc.fake(&fake);
    // À 16 kHz : le rééchantillonnage a ses tests (audio.rs), courts, pour que
    // ses mutants lents échouent vite au lieu de dépasser le délai.
    let speech: Vec<f32> = [sine(300.0, 16_000, 0.5, 0.0), sine(300.0, 16_000, 1.0, 0.3)].concat();
    let w = wav(16_000, 1, 16, false, &speech);
    let fr = Prefs {
        language: "fr".into(),
        ..prefs(VoiceEngine::Binome, "auto")
    };
    assert_eq!(v.transcribe(w.clone(), &fr).await, Err(VoiceError::NoModel));
    pc.install("pk");
    pc.install("wh");
    let t = v.transcribe(w.clone(), &fr).await.unwrap();
    assert_eq!(t.text, "bonjour Binome");
    assert!(t.heard);
    assert_eq!((t.language.as_str(), t.model.as_str()), ("fr", "pk"));
    assert!((t.duration - 1.5).abs() < 1e-9);
    assert_eq!(fake.calls.lock().unwrap()[0].1.as_deref(), Some("fr"));
    let t = v
        .transcribe(w.clone(), &prefs(VoiceEngine::Binome, "wh"))
        .await
        .unwrap();
    assert_eq!(t.model, "wh");
    // Le réglage « outil du PC » n'empêche pas de transcrire (cartes, flux).
    let t = v
        .transcribe(w, &prefs(VoiceEngine::Tool, "auto"))
        .await
        .unwrap();
    assert_eq!(t.model, "pk");

    // Du silence : rien d'entendu, le moteur n'est pas appelé.
    let calls = fake.calls.lock().unwrap().len();
    let silence = wav(16_000, 1, 16, false, &[0.0; 16_000]);
    let t = v.transcribe(silence, &fr).await.unwrap();
    assert_eq!((t.text.as_str(), t.heard), ("", false));
    assert_eq!(fake.calls.lock().unwrap().len(), calls);
    let e = v.transcribe(b"x".to_vec(), &fr).await.unwrap_err();
    assert!(matches!(
        e,
        VoiceError::Transcribe(TranscribeError::Audio(_))
    ));
}

#[cfg(feature = "whisper")]
#[tokio::test]
async fn a_broken_model_is_reported_and_silero_falls_back_to_energy() {
    let pc = Pc::new();
    pc.install("wh");
    pc.install("vad");
    let v = pc.voice();
    let speech: Vec<f32> = sine(300.0, 16_000, 1.0, 0.3);
    let w = wav(16_000, 1, 16, false, &speech);
    // Les fichiers installés ne sont pas de vrais modèles : Silero ne se charge
    // pas (on retombe sur l'énergie), puis Whisper refuse le sien.
    let e = v
        .transcribe(w, &prefs(VoiceEngine::Binome, "auto"))
        .await
        .unwrap_err();
    assert!(e.to_string().contains("modèle Whisper illisible"), "{e}");
}

#[tokio::test]
async fn tools_are_detected_once_then_on_demand() {
    let pc = Pc::new();
    let v = pc.voice();
    assert!(v.tools().await.is_empty());
    pc.voxtype();
    // Gardé en mémoire jusqu'à une nouvelle détection.
    assert!(v.tools().await.is_empty());
    let found = v.rescan().await;
    assert_eq!(found[0].id, "voxtype");
    assert_eq!(v.tools().await, found);
    let s = v.status(prefs(VoiceEngine::Tool, "auto")).await;
    assert_eq!(
        s.action,
        Action::Tool {
            tool: "voxtype".into()
        }
    );
}

#[tokio::test]
async fn a_tool_is_toggled_by_its_id() {
    let pc = Pc::new();
    let log = pc.home.path().join("appels");
    script(
        pc.bin.path(),
        "voxtype",
        &format!(
            "[ \"$1\" = --version ] && {{ echo 'voxtype 0.7.5'; exit 0; }}\necho \"$@\" >> {}",
            log.display()
        ),
    );
    systemctl(pc.bin.path(), &["voxtype"]);
    let v = pc.voice();
    assert_eq!(
        v.toggle("hex").await,
        Err(VoiceError::UnknownTool("hex".into()))
    );
    v.toggle("voxtype").await.unwrap();
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "record toggle\n");
    script(
        pc.bin.path(),
        "voxtype",
        "[ \"$1\" = --version ] && echo 1 || exit 4",
    );
    v.rescan().await;
    assert_eq!(
        v.toggle("voxtype").await.unwrap_err().to_string(),
        "VoxType a échoué : code 4"
    );
}

#[test]
fn errors_are_said_in_french() {
    assert!(
        VoiceError::NoModel
            .to_string()
            .starts_with("aucun modèle de transcription installé")
    );
    assert_eq!(
        VoiceError::UnknownTool("x".into()).to_string(),
        "outil de dictée introuvable : x"
    );
    assert_eq!(VoiceError::Tool("t".into()).to_string(), "t");
    assert_eq!(
        VoiceError::Transcribe(TranscribeError::Engine("e".into())).to_string(),
        "transcription : e"
    );
}

#[test]
fn a_loaded_model_is_kept_until_its_path_changes() {
    let mut slot: Option<(PathBuf, Box<dyn Transcriber>)> = None;
    let mut loads = 0;
    let mut load = |text: &str| {
        loads += 1;
        Ok(Box::new(FakeTranscriber::new(text)) as Box<dyn Transcriber>)
    };
    let a = Path::new("/a");
    let first = cached(&mut slot, a, || load("un")).unwrap();
    assert_eq!(first.transcribe(&[], None).unwrap(), "un");
    let again = cached(&mut slot, a, || load("deux")).unwrap();
    assert_eq!(again.transcribe(&[], None).unwrap(), "un");
    let other = cached(&mut slot, Path::new("/b"), || load("trois")).unwrap();
    assert_eq!(other.transcribe(&[], None).unwrap(), "trois");
    assert_eq!(loads, 2);
    let failed = cached(&mut slot, Path::new("/c"), || Err("non".to_string()));
    assert_eq!(failed.err(), Some("non".to_string()));
    // Un échec ne garde pas l'ancien modèle sous le nouveau chemin.
    assert!(slot.is_none());
}

#[test]
fn silero_sert_s_il_est_pret_et_sans_faux_moteur() {
    let with_path = |mut m: ModelEntry| {
        m.path = Some(PathBuf::from(format!("/m/{}", m.id)));
        m
    };
    let vad = with_path(entry("vad", Usage::Vad, State::Installed, true));
    let wh = with_path(entry("wh", Usage::Transcription, State::Installed, true));
    let models = vec![wh.clone(), vad.clone()];
    assert_eq!(vad_path(&models, false), Some(PathBuf::from("/m/vad")));
    // Le faux moteur garde la détection par l'énergie.
    assert_eq!(vad_path(&models, true), None);
    // Un modèle de transcription n'est pas un détecteur.
    assert_eq!(vad_path(&[wh], false), None);
    // Pas installé, ou inutilisable : l'énergie.
    let mut partial = vad.clone();
    partial.state = State::Partial;
    assert_eq!(vad_path(&[partial], false), None);
    let mut unusable = vad;
    unusable.usable = false;
    assert_eq!(vad_path(&[unusable], false), None);
}

#[test]
fn un_moteur_absent_rend_ses_modeles_inutilisables() {
    let pc = Pc::new();
    let models = pc.voice().models();
    for (id, engine) in [("pk", Engine::Parakeet), ("wh", Engine::Whisper)] {
        let m = models.iter().find(|m| m.id == id).unwrap();
        let expected = moteurs::availability(engine);
        assert_eq!(m.usable, expected.is_ok(), "{id}");
        assert_eq!(m.reason, expected.err(), "{id}");
    }
}

#[test]
fn chaque_texte_du_catalogue_livre_peut_se_traduire() {
    for m in catalogue::builtin() {
        for texte in [&m.languages, &m.why] {
            assert!(DU_CATALOGUE.contains(&texte.as_str()), "{texte}");
        }
        assert_eq!(du_catalogue(&m.why), m.why);
    }
    assert_eq!(du_catalogue("Ailleurs"), "Ailleurs");
}
