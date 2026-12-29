//! La lecture à voix haute (voir `docs/lecture.md`) : les voix trouvées sur ce
//! PC (Supertonic installé par Binome, Piper et ses voix, un serveur Kokoro) et
//! une phrase transformée en son. Rien ne sort du PC.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use binome_agents::detect;
use binome_langue::tr;
use serde::Serialize;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::audio::encoder_wav;
use crate::catalogue::valid_id;
use crate::{Loaded, ModelEntry, Search, cached, moteurs};

/// Une phrase plus longue est refusée : la page les coupe bien avant.
pub const TEXTE_MAX: usize = 600;

/// Où répond Kokoro-FastAPI, sauf réglage contraire de l'humain.
pub const KOKORO: &str = "http://127.0.0.1:8880";

/// Au-delà, l'outil est tenu pour bloqué.
const DELAI: Duration = Duration::from_secs(60);

/// Vitesse d'élocution naturelle de Supertonic, d'après ses auteurs.
const VITESSE_SUPERTONIC: f32 = 1.05;

/// Un son mono, 16 bits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Son {
    pub frequence: u32,
    pub echantillons: Vec<i16>,
}

impl Son {
    pub fn nouveau(frequence: u32, valeurs: &[f32]) -> Self {
        Self {
            frequence,
            echantillons: valeurs
                .iter()
                .map(|v| (v.clamp(-1.0, 1.0) * 32_767.0) as i16)
                .collect(),
        }
    }
}

/// Un moteur de synthèse chargé. `vitesse` : 1 est la normale.
pub trait Synthesizer: Send {
    fn synthesize(
        &mut self,
        texte: &str,
        voix: &str,
        langue: &str,
        vitesse: f32,
    ) -> Result<Son, String>;
}

/// Une phrase reçue par le faux moteur : texte, voix, langue, vitesse.
pub type Lue = (String, String, String, f32);

/// Un faux moteur, pour les tests : une note douce d'autant plus longue que la
/// phrase l'est.
#[derive(Clone, Default)]
pub struct FauxSynthetiseur {
    pub lues: Arc<Mutex<Vec<Lue>>>,
}

impl Synthesizer for FauxSynthetiseur {
    fn synthesize(
        &mut self,
        texte: &str,
        voix: &str,
        langue: &str,
        vitesse: f32,
    ) -> Result<Son, String> {
        self.lues
            .lock()
            .unwrap()
            .push((texte.into(), voix.into(), langue.into(), vitesse));
        let n = (texte.chars().count() as f32 * 800.0 / vitesse) as usize;
        let son: Vec<f32> = (0..n).map(|i| (i as f32 * 0.17).sin() * 0.1).collect();
        Ok(Son::nouveau(16_000, &son))
    }
}

impl Voix {
    /// Telle qu'elle se montre : les voix trouvées sont gardées, et la langue
    /// de Binome peut changer entre-temps.
    fn montree(&self) -> Self {
        let mut v = self.clone();
        if let Moteur::Kokoro { voix, .. } = &self.moteur
            && let Some(langue) = langue_kokoro(voix)
        {
            v.name = format!("{voix} ({langue})");
        }
        v
    }
}

/// D'où vient une voix, et de quoi s'en servir.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Moteur {
    Supertonic { dossier: PathBuf, voix: String },
    Piper { commande: PathBuf, modele: PathBuf },
    Kokoro { serveur: String, voix: String },
}

/// Une voix prête à lire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Voix {
    /// `<source>:<voix>`, en minuscules.
    pub id: String,
    pub name: String,
    /// « Supertonic 3 », « Piper », « Kokoro ».
    pub source: String,
    /// Elle lit le français.
    pub french: bool,
    #[serde(skip)]
    moteur: Moteur,
}

/// La voix à prendre : celle demandée, ou (`auto`) la première qui lit le
/// français, dans l'ordre Supertonic, Piper, Kokoro.
pub fn choisir<'a>(voix: &'a [Voix], voulue: &str) -> Option<&'a Voix> {
    if voulue == "auto" {
        return voix.iter().find(|v| v.french);
    }
    voix.iter().find(|v| v.id == voulue)
}

/// Les voix d'un Supertonic installé.
fn voix_supertonic(modele: &ModelEntry) -> Vec<Voix> {
    let Some(dossier) = &modele.path else {
        return Vec::new();
    };
    let femmes = (1..=5).map(|n| (format!("f{n}"), tr!("Femme {n}")));
    let hommes = (1..=5).map(|n| (format!("m{n}"), tr!("Homme {n}")));
    femmes
        .chain(hommes)
        .map(|(voix, nom)| Voix {
            id: format!("{}:{voix}", modele.id),
            name: nom,
            source: modele.name.clone(),
            french: true,
            moteur: Moteur::Supertonic {
                dossier: dossier.clone(),
                voix,
            },
        })
        .collect()
}

/// Les dossiers où l'on range d'habitude les voix de Piper.
const DOSSIERS_PIPER: &[&str] = &[
    ".local/share/piper",
    ".local/share/piper/voices",
    ".local/share/piper-voices",
    ".local/share/piper-tts",
];

/// Les voix de Piper : un `.onnx` et sa description `.onnx.json`.
fn fichiers_piper(home: &Path) -> Vec<(String, PathBuf)> {
    let mut trouves: Vec<(String, PathBuf)> = DOSSIERS_PIPER
        .iter()
        .filter_map(|d| std::fs::read_dir(home.join(d)).ok())
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter_map(|p| {
            let nom = p.file_name()?.to_str()?.strip_suffix(".onnx")?.to_string();
            let description = p.with_file_name(format!("{nom}.onnx.json"));
            let id = format!("piper:{}", nom.to_lowercase());
            (description.is_file() && valid_id(&id)).then_some((nom, p))
        })
        .collect();
    trouves.sort();
    trouves.dedup_by(|a, b| a.0 == b.0);
    trouves
}

/// Piper et ses voix. Le nom `piper` est aussi celui d'un réglage de souris :
/// sans voix sur le disque, rien n'est lancé.
async fn voix_piper(dirs: &[PathBuf], home: Option<&Path>) -> Vec<Voix> {
    let fichiers = home.map(fichiers_piper).unwrap_or_default();
    let commande = ["piper-tts", "piper"]
        .iter()
        .find_map(|c| detect::find_command(c, dirs));
    let (Some(commande), false) = (commande, fichiers.is_empty()) else {
        return Vec::new();
    };
    if detect::version_of(&commande).await.is_none() {
        return Vec::new();
    }
    fichiers
        .into_iter()
        .map(|(nom, modele)| Voix {
            id: format!("piper:{}", nom.to_lowercase()),
            french: nom.starts_with("fr_"),
            name: nom,
            source: "Piper".into(),
            moteur: Moteur::Piper {
                commande: commande.clone(),
                modele,
            },
        })
        .collect()
}

/// La première lettre d'une voix de Kokoro dit sa langue.
fn langue_kokoro(voix: &str) -> Option<&'static str> {
    Some(match voix.chars().next()? {
        'a' => tr!("anglais des États-Unis"),
        'b' => tr!("anglais"),
        'e' => tr!("espagnol"),
        'f' => tr!("français"),
        'h' => tr!("hindi"),
        'i' => tr!("italien"),
        'j' => tr!("japonais"),
        'p' => tr!("portugais"),
        'z' => tr!("chinois"),
        _ => return None,
    })
}

fn client(delai: Duration) -> Option<reqwest::Client> {
    // Un mandataire n'a rien à faire entre Binome et ce PC.
    reqwest::Client::builder()
        .no_proxy()
        .timeout(delai)
        .build()
        .ok()
}

/// Les voix d'un serveur Kokoro qui tourne sur ce PC, les françaises d'abord.
async fn voix_kokoro(serveur: &str) -> Vec<Voix> {
    let lire = async {
        let r = client(Duration::from_millis(1500))?
            .get(format!("{serveur}/v1/audio/voices"))
            .send()
            .await
            .ok()?;
        r.error_for_status()
            .ok()?
            .json::<serde_json::Value>()
            .await
            .ok()
    };
    let reponse = lire.await.unwrap_or_default();
    let mut voix: Vec<Voix> = reponse["voices"]
        .as_array()
        .into_iter()
        .flatten()
        // Selon la version : un nom, ou un objet qui le porte.
        .filter_map(|v| v.as_str().or_else(|| v["id"].as_str()))
        .filter_map(|v| {
            langue_kokoro(v)?;
            Some(Voix {
                id: format!("kokoro:{v}"),
                name: v.into(),
                source: "Kokoro".into(),
                french: v.starts_with('f'),
                moteur: Moteur::Kokoro {
                    serveur: serveur.into(),
                    voix: v.into(),
                },
            })
        })
        .filter(|v| valid_id(&v.id))
        .collect();
    voix.sort_by_key(|v| !v.french);
    voix
}

/// Ce qui empêche de lire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LectureError {
    /// Aucune voix ; ou celle des réglages n'est plus là.
    SansVoix(Option<String>),
    Texte(String),
    Moteur(String),
}

impl std::fmt::Display for LectureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LectureError::SansVoix(None) => {
                write!(
                    f,
                    "{}",
                    tr!("aucune voix sur ce PC : installe Supertonic pour lire les messages")
                )
            }
            LectureError::SansVoix(Some(v)) => write!(
                f,
                "{}",
                tr!("la voix « {v} » n'est plus là : choisis-en une autre dans Réglages, Voix")
            ),
            LectureError::Texte(e) => write!(f, "{e}"),
            LectureError::Moteur(e) => write!(f, "{}", tr!("lecture : {e}")),
        }
    }
}

/// Une phrase à lire.
#[derive(Debug, Clone, PartialEq)]
pub struct Phrase {
    pub texte: String,
    /// `auto`, ou l'identifiant d'une voix.
    pub voix: String,
    /// `auto`, ou un code comme `fr`.
    pub langue: String,
    /// En pour cent : 100 est la vitesse normale.
    pub vitesse: u32,
}

/// Ce qui lit à voix haute.
pub struct Lecteur {
    search: Search,
    /// Le serveur Kokoro à sonder.
    kokoro: Option<String>,
    /// Les voix des outils du PC, cherchées une fois.
    trouvees: tokio::sync::Mutex<Option<Vec<Voix>>>,
    faux: Option<FauxSynthetiseur>,
    moteur: Loaded<dyn Synthesizer>,
    /// Une phrase à la fois. Une demande abandonnée par la page quitte la file
    /// sans rien calculer.
    tour: tokio::sync::Mutex<()>,
}

impl Lecteur {
    pub fn new(search: Search, kokoro: Option<String>, faux: Option<FauxSynthetiseur>) -> Self {
        Self {
            search,
            kokoro,
            trouvees: tokio::sync::Mutex::default(),
            faux,
            moteur: Arc::default(),
            tour: tokio::sync::Mutex::default(),
        }
    }

    /// Ce que le faux moteur a lu (tests).
    pub fn lues(&self) -> Vec<Lue> {
        self.faux
            .as_ref()
            .map(|f| f.lues.lock().unwrap().clone())
            .unwrap_or_default()
    }

    /// Oublie les voix des outils : la prochaine demande les cherche.
    pub async fn oublier(&self) {
        self.trouvees.lock().await.take();
    }

    /// Toutes les voix prêtes, celles de Binome d'abord.
    pub async fn voix(&self, modeles: &[ModelEntry]) -> Vec<Voix> {
        let mut voix: Vec<Voix> = modeles
            .iter()
            .filter(|m| m.usage == crate::catalogue::Usage::Lecture && m.ready())
            .flat_map(voix_supertonic)
            .collect();
        let mut trouvees = self.trouvees.lock().await;
        if trouvees.is_none() {
            let (dirs, home) = (self.search)();
            let kokoro = async {
                match &self.kokoro {
                    Some(s) => voix_kokoro(s).await,
                    None => Vec::new(),
                }
            };
            let (mut v, k) = tokio::join!(voix_piper(&dirs, home.as_deref()), kokoro);
            v.extend(k);
            *trouvees = Some(v);
        }
        voix.extend(trouvees.iter().flatten().map(Voix::montree));
        voix
    }

    /// Lit une phrase : un WAV.
    pub async fn lire(
        self: &Arc<Self>,
        modeles: &[ModelEntry],
        p: &Phrase,
    ) -> Result<Vec<u8>, LectureError> {
        let texte = p.texte.trim().to_string();
        if texte.is_empty() || texte.chars().count() > TEXTE_MAX {
            return Err(LectureError::Texte(tr!(
                "une phrase à lire a de 1 à {TEXTE_MAX} caractères"
            )));
        }
        let voix = self.voix(modeles).await;
        let voix = choisir(&voix, &p.voix)
            .ok_or_else(|| LectureError::SansVoix((p.voix != "auto").then(|| p.voix.clone())))?;
        let vitesse = p.vitesse as f32 / 100.0;
        let _tour = self.tour.lock().await;
        match voix.moteur.clone() {
            Moteur::Supertonic { dossier, voix } => {
                let (moi, langue) = (self.clone(), p.langue.clone());
                tokio::task::spawn_blocking(move || {
                    moi.supertonic(&dossier, &texte, &voix, &langue, vitesse)
                })
                .await
                .expect("la synthèse ne panique pas")
            }
            Moteur::Piper { commande, modele } => piper(&commande, &modele, &texte, vitesse).await,
            Moteur::Kokoro { serveur, voix } => kokoro(&serveur, &voix, &texte, vitesse).await,
        }
        .map_err(LectureError::Moteur)
    }

    fn supertonic(
        &self,
        dossier: &Path,
        texte: &str,
        voix: &str,
        langue: &str,
        vitesse: f32,
    ) -> Result<Vec<u8>, String> {
        let mut place = self.moteur.lock().unwrap();
        let moteur = cached(&mut place, dossier, || match &self.faux {
            Some(f) => Ok(Box::new(f.clone())),
            None => moteurs::load_synthesizer(dossier),
        })?;
        let son = moteur.synthesize(texte, voix, langue, vitesse * VITESSE_SUPERTONIC)?;
        Ok(encoder_wav(son.frequence, &son.echantillons))
    }
}

/// Un WAV, ou l'explication de l'outil.
fn verifier_wav(son: Vec<u8>, nom: &str) -> Result<Vec<u8>, String> {
    if son.starts_with(b"RIFF") {
        return Ok(son);
    }
    Err(tr!("{nom} n'a pas rendu de son"))
}

/// `piper -m <voix> -f -` : le texte sur l'entrée, le WAV sur la sortie. Les
/// deux Piper (C++ et Python) comprennent ces options.
async fn piper(
    commande: &Path,
    modele: &Path,
    texte: &str,
    vitesse: f32,
) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new(commande);
    cmd.arg("--model")
        .arg(modele)
        .args(["--output_file", "-", "--length_scale"])
        .arg(format!("{:.2}", 1.0 / vitesse))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let echec = |e: String| tr!("Piper : {e}");
    let mut enfant = detect::spawn(&mut cmd)
        .await
        .map_err(|e| echec(e.to_string()))?;
    // Une phrase par ligne : la nôtre n'en a qu'une.
    let ligne = format!("{}\n", texte.replace(['\n', '\r'], " "));
    let mut entree = enfant.stdin.take().expect("entrée ouverte ci-dessus");
    // Un outil qui meurt sans lire se voit à son code de sortie.
    let _ = entree.write_all(ligne.as_bytes()).await;
    drop(entree);
    let sortie = tokio::time::timeout(DELAI, enfant.wait_with_output())
        .await
        .map_err(|_| echec(tr!("pas de réponse en une minute").into()))?
        .map_err(|e| echec(e.to_string()))?;
    if !sortie.status.success() {
        let raison = String::from_utf8_lossy(&sortie.stderr);
        let raison = raison
            .trim()
            .lines()
            .last()
            .unwrap_or(tr!("échec sans raison"));
        return Err(echec(raison.to_string()));
    }
    verifier_wav(sortie.stdout, "Piper")
}

/// L'API de Kokoro-FastAPI, celle d'OpenAI.
async fn kokoro(serveur: &str, voix: &str, texte: &str, vitesse: f32) -> Result<Vec<u8>, String> {
    let echec = |e: reqwest::Error| tr!("Kokoro : {}", e.without_url());
    let r = client(DELAI)
        .ok_or("client HTTP")?
        .post(format!("{serveur}/v1/audio/speech"))
        .json(&serde_json::json!({
            "model": "kokoro", "input": texte, "voice": voix,
            "response_format": "wav", "speed": vitesse, "stream": false,
        }))
        .send()
        .await
        .map_err(echec)?
        .error_for_status()
        .map_err(echec)?;
    verifier_wav(r.bytes().await.map_err(echec)?.to_vec(), "Kokoro")
}

#[cfg(test)]
#[cfg(unix)]
#[path = "synthese_tests.rs"]
mod tests;
