use super::*;
use crate::catalogue::{Engine, Usage};
use crate::gestionnaire::State;
use crate::outils::tests::script;

fn modele(usage: Usage, state: State) -> ModelEntry {
    ModelEntry {
        id: "st".into(),
        name: "Supertonic".into(),
        engine: Engine::Supertonic,
        usage,
        size: 1,
        languages: String::new(),
        license: String::new(),
        why: String::new(),
        source: None,
        state,
        received: 0,
        message: None,
        usable: true,
        reason: None,
        removable: true,
        path: Some("/m/st".into()),
    }
}

fn pret() -> Vec<ModelEntry> {
    vec![modele(Usage::Lecture, State::Installed)]
}

fn phrase(texte: &str, voix: &str) -> Phrase {
    Phrase {
        texte: texte.into(),
        voix: voix.into(),
        langue: "fr".into(),
        vitesse: 200,
    }
}

struct Pc {
    bin: tempfile::TempDir,
    home: tempfile::TempDir,
}

impl Pc {
    fn new() -> Self {
        Self {
            bin: tempfile::tempdir().unwrap(),
            home: tempfile::tempdir().unwrap(),
        }
    }

    fn lecteur(&self, kokoro: Option<String>) -> Arc<Lecteur> {
        let dirs = vec![self.bin.path().to_path_buf()];
        let home = self.home.path().to_path_buf();
        let search: Search = Arc::new(move || (dirs.clone(), Some(home.clone())));
        Arc::new(Lecteur::new(
            search,
            kokoro,
            Some(FauxSynthetiseur::default()),
        ))
    }

    fn voix_piper(&self, dossier: &str, nom: &str) {
        let d = self.home.path().join(dossier);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(format!("{nom}.onnx")), "x").unwrap();
        std::fs::write(d.join(format!("{nom}.onnx.json")), "{}").unwrap();
    }
}

fn ids(voix: &[Voix]) -> Vec<&str> {
    voix.iter().map(|v| v.id.as_str()).collect()
}

#[test]
fn le_son_est_ecrete_et_code_sur_16_bits() {
    let s = Son::nouveau(8000, &[0.0, 0.5, 1.0, 2.0, -2.0]);
    assert_eq!(s.frequence, 8000);
    assert_eq!(s.echantillons, [0, 16_383, 32_767, 32_767, -32_767]);
}

#[test]
fn le_faux_moteur_joue_une_note_douce() {
    let son = FauxSynthetiseur::default()
        .synthesize("ab", "f1", "fr", 1.0)
        .unwrap();
    assert_eq!(son.echantillons.len(), 1600);
    assert_eq!(son.echantillons[..3], [0, 554, 1092]);
    // Un dixième du volume, jamais plus.
    assert_eq!(son.echantillons.iter().max(), Some(&3276));
}

#[tokio::test]
async fn supertonic_installe_donne_dix_voix() {
    let l = Pc::new().lecteur(None);
    let v = l.voix(&pret()).await;
    assert_eq!(v.len(), 10);
    assert_eq!((v[0].id.as_str(), v[0].name.as_str()), ("st:f1", "Femme 1"));
    assert_eq!((v[9].id.as_str(), v[9].name.as_str()), ("st:m5", "Homme 5"));
    assert_eq!(v[0].source, "Supertonic");
    assert_eq!(choisir(&v, "auto").unwrap().id, "st:f1");
    assert_eq!(choisir(&v, "st:m2").unwrap().id, "st:m2");
    assert!(choisir(&v, "st:m9").is_none());
    // Ni un modèle d'un autre usage, ni un modèle pas encore là.
    assert!(
        l.voix(&[modele(Usage::Sens, State::Installed)])
            .await
            .is_empty()
    );
    assert!(
        l.voix(&[modele(Usage::Lecture, State::Partial)])
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn une_phrase_devient_un_wav_avec_la_voix_et_la_vitesse_choisies() {
    let l = Pc::new().lecteur(None);
    let wav = l
        .lire(&pret(), &phrase("  Bonjour.  ", "st:m2"))
        .await
        .unwrap();
    let r = hound::WavReader::new(std::io::Cursor::new(wav)).unwrap();
    assert_eq!(r.spec().sample_rate, 16_000);
    // 8 caractères à 800 échantillons, deux fois plus vite, au rythme de Supertonic.
    assert_eq!(r.duration(), 3047);
    assert_eq!(
        l.lues(),
        [("Bonjour.".into(), "m2".into(), "fr".into(), 2.1)]
    );
}

#[tokio::test]
async fn sans_voix_ou_sans_texte_l_erreur_dit_quoi_faire() {
    let l = Pc::new().lecteur(None);
    let e = l.lire(&[], &phrase("Oui.", "auto")).await.unwrap_err();
    assert_eq!(e, LectureError::SansVoix(None));
    assert!(e.to_string().contains("installe Supertonic"), "{e}");
    let e = l
        .lire(&pret(), &phrase("Oui.", "piper:x"))
        .await
        .unwrap_err();
    assert!(e.to_string().contains("« piper:x » n'est plus là"), "{e}");
    for texte in ["", "  ", &"a".repeat(TEXTE_MAX + 1)] {
        let e = l.lire(&pret(), &phrase(texte, "auto")).await.unwrap_err();
        assert!(e.to_string().contains("de 1 à 600 caractères"), "{e}");
    }
    assert!(
        l.lire(&pret(), &phrase(&"é".repeat(TEXTE_MAX), "auto"))
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn piper_et_ses_voix_se_trouvent_comme_les_outils_de_dictee() {
    let pc = Pc::new();
    pc.voix_piper(".local/share/piper", "fr_FR-siwis-medium");
    pc.voix_piper(".local/share/piper", "en_US-amy-low");
    pc.voix_piper(".local/share/piper/voices", "fr_FR-siwis-medium");
    // Sans sa description, ce n'est pas une voix.
    std::fs::write(pc.home.path().join(".local/share/piper/seul.onnx"), "x").unwrap();
    let l = pc.lecteur(None);
    // Des voix, mais pas de programme pour les lire.
    assert!(l.voix(&[]).await.is_empty());

    let vu = pc.home.path().join("vu");
    script(
        pc.bin.path(),
        "piper",
        &format!(
            "[ \"$1\" = --version ] && echo 'piper 1.9.2' && exit 0\necho \"$@\" > {0}\ncat >> {0}\nprintf RIFFson",
            vu.display()
        ),
    );
    // Cherchées une fois, puis à la demande.
    assert!(l.voix(&[]).await.is_empty());
    l.oublier().await;
    let v = l.voix(&[]).await;
    assert_eq!(ids(&v), ["piper:en_us-amy-low", "piper:fr_fr-siwis-medium"]);
    assert_eq!(
        (v[1].source.as_str(), v[1].name.as_str()),
        ("Piper", "fr_FR-siwis-medium")
    );
    assert_eq!(choisir(&v, "auto").unwrap().id, "piper:fr_fr-siwis-medium");
    // Le modèle installé par Binome passe devant.
    assert_eq!(choisir(&l.voix(&pret()).await, "auto").unwrap().id, "st:f1");

    let son = l.lire(&[], &phrase("Un\ndeux", "auto")).await.unwrap();
    assert_eq!(son, b"RIFFson");
    let recu = std::fs::read_to_string(&vu).unwrap();
    let modele = pc
        .home
        .path()
        .join(".local/share/piper/fr_FR-siwis-medium.onnx");
    assert_eq!(
        recu,
        format!(
            "--model {} --output_file - --length_scale 0.50\nUn deux\n",
            modele.display()
        )
    );
}

#[tokio::test]
async fn un_piper_qui_echoue_dit_pourquoi() {
    let pc = Pc::new();
    pc.voix_piper(".local/share/piper", "fr_FR-tom");
    let essai = async |corps: &str| {
        script(pc.bin.path(), "piper-tts", corps);
        let l = pc.lecteur(None);
        l.lire(&[], &phrase("Oui.", "auto"))
            .await
            .unwrap_err()
            .to_string()
    };
    let e = essai("[ \"$1\" = --version ] && echo 1 && exit 0\necho avant >&2\necho 'voix abîmée' >&2\nexit 3").await;
    assert_eq!(e, "lecture : Piper : voix abîmée");
    let e = essai("[ \"$1\" = --version ] && echo 1 && exit 0\nexit 3").await;
    assert_eq!(e, "lecture : Piper : échec sans raison");
    let e = essai("[ \"$1\" = --version ] && echo 1 && exit 0\ncat > /dev/null; echo rien").await;
    assert_eq!(e, "lecture : Piper n'a pas rendu de son");
    // Un programme muet n'est pas Piper.
    let e = essai("exit 0").await;
    assert!(e.contains("aucune voix"), "{e}");
}

async fn faux_kokoro() -> (String, Arc<Mutex<Vec<serde_json::Value>>>) {
    let recues: Arc<Mutex<Vec<serde_json::Value>>> = Arc::default();
    let r = recues.clone();
    let app = axum::Router::new()
        .route(
            "/v1/audio/voices",
            axum::routing::get(|| async {
                axum::Json(serde_json::json!({
                    "voices": ["af_heart", { "id": "ff_siwis" }, "xx", 3, "a b", ""]
                }))
            }),
        )
        .route(
            "/v1/audio/speech",
            axum::routing::post(
                move |axum::Json(v): axum::Json<serde_json::Value>| async move {
                    let panne = v["input"] == "Panne.";
                    r.lock().unwrap().push(v);
                    if panne {
                        (axum::http::StatusCode::INTERNAL_SERVER_ERROR, "")
                    } else {
                        (axum::http::StatusCode::OK, "RIFFkokoro")
                    }
                },
            ),
        );
    let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", ecoute.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(ecoute, app).await.unwrap() });
    (url, recues)
}

#[tokio::test]
async fn un_serveur_kokoro_de_ce_pc_prete_ses_voix() {
    let (url, recues) = faux_kokoro().await;
    let l = Pc::new().lecteur(Some(url));
    let v = l.voix(&[]).await;
    assert_eq!(ids(&v), ["kokoro:ff_siwis", "kokoro:af_heart"]);
    assert_eq!(v[0].name, "ff_siwis (français)");
    // Gardée sans sa langue, qui s'écrit dans celle de Binome au moment voulu.
    let gardees = l.trouvees.lock().await.clone().unwrap();
    assert_eq!(gardees[0].name, "ff_siwis");
    assert_eq!((v[0].french, v[1].french), (true, false));
    assert_eq!(
        l.lire(&[], &phrase("Oui.", "auto")).await.unwrap(),
        b"RIFFkokoro"
    );
    assert_eq!(
        recues.lock().unwrap()[0],
        serde_json::json!({
            "model": "kokoro", "input": "Oui.", "voice": "ff_siwis",
            "response_format": "wav", "speed": 2.0, "stream": false
        })
    );
    let e = l.lire(&[], &phrase("Panne.", "auto")).await.unwrap_err();
    assert!(e.to_string().starts_with("lecture : Kokoro : "), "{e}");
    // Personne n'écoute à cette adresse.
    let l = Pc::new().lecteur(Some("http://127.0.0.1:1".into()));
    assert!(l.voix(&[]).await.is_empty());
}

#[tokio::test]
async fn un_serveur_kokoro_muet_ne_fait_pas_attendre() {
    // Il accepte la connexion et ne répond jamais.
    let muet = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", muet.local_addr().unwrap());
    let l = Pc::new().lecteur(Some(url));
    let voix = tokio::time::timeout(Duration::from_secs(10), l.voix(&[])).await;
    assert_eq!(voix, Ok(Vec::new()));
}

#[test]
fn la_langue_d_une_voix_de_kokoro_se_lit_a_sa_premiere_lettre() {
    let langues: Vec<_> = "abefhijpz"
        .chars()
        .map(|c| langue_kokoro(&c.to_string()).unwrap())
        .collect();
    assert_eq!(
        langues,
        [
            "anglais des États-Unis",
            "anglais",
            "espagnol",
            "français",
            "hindi",
            "italien",
            "japonais",
            "portugais",
            "chinois"
        ]
    );
    assert_eq!(langue_kokoro("x"), None);
    assert_eq!(langue_kokoro(""), None);
}
