//! Catalogue des modèles que Binome sait installer (voir `docs/voix.md`).
//!
//! Le catalogue est une donnée, `modeles.json`, pas du code : chaque fichier y
//! a son adresse figée (une révision précise), sa taille et son empreinte
//! SHA-256. La variable `BINOME_CATALOGUE_MODELES` peut le remplacer par un
//! autre fichier (test navigateur).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use binome_langue::donnees::{self, ParLangue, Textes};
use binome_langue::tr;
use serde::{Deserialize, Serialize};

/// Le catalogue livré avec Binome.
const BUILTIN: &str = include_str!("modeles.json");
const BUILTIN_EN: &str = include_str!("modeles.en.json");

/// Un texte du catalogue, dans la langue de Binome (`docs/langues.md` § 5) : le
/// catalogue se lit une fois, la langue peut changer ensuite.
pub fn dire(texte: &str) -> String {
    static TEXTES: ParLangue<Textes> = ParLangue::new(|code| match code {
        "en" => donnees::catalogue(BUILTIN_EN),
        _ => Textes::new(),
    });
    let traduit = TEXTES.lire().get(texte).and_then(|t| t.as_str());
    traduit.unwrap_or(texte).into()
}

/// Le moteur qui lit un modèle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Engine {
    /// Whisper, au format ggml de whisper.cpp.
    Whisper,
    /// Parakeet TDT, en ONNX.
    Parakeet,
    /// Silero VAD, au format ggml de whisper.cpp (détection de la parole).
    Silero,
    /// Granite Embedding, exécuté par `binome-connaissances`.
    Granite,
    /// Supertonic, en ONNX : il lit à voix haute (voir `docs/lecture.md`).
    Supertonic,
}

impl Engine {
    pub fn name(self) -> &'static str {
        match self {
            Engine::Whisper => "whisper",
            Engine::Parakeet => "parakeet",
            Engine::Silero => "silero",
            Engine::Granite => "granite",
            Engine::Supertonic => "supertonic",
        }
    }
}

/// À quoi sert un modèle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Usage {
    Transcription,
    /// Détection d'activité vocale.
    Vad,
    /// La recherche par le sens (voir `docs/connaissances.md`).
    Sens,
    /// Lire les réponses à voix haute (voir `docs/lecture.md`).
    Lecture,
}

/// Un fichier d'un modèle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFile {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

/// Un modèle du catalogue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSpec {
    pub id: String,
    pub name: String,
    pub engine: Engine,
    pub usage: Usage,
    pub languages: String,
    pub license: String,
    /// Page du modèle, pour l'humain.
    pub page: String,
    pub why: String,
    pub files: Vec<ModelFile>,
}

impl ModelSpec {
    /// Taille totale à télécharger.
    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    /// Le dossier du modèle dans le dossier des modèles.
    pub fn dir(&self, models: &Path) -> PathBuf {
        models.join(&self.id)
    }

    /// Ce que le moteur ouvre : le dossier pour les modèles en plusieurs
    /// fichiers, sinon le fichier.
    pub fn entry(&self, models: &Path) -> PathBuf {
        match self.engine {
            Engine::Parakeet | Engine::Granite | Engine::Supertonic => self.dir(models),
            _ => self.dir(models).join(&self.files[0].name),
        }
    }
}

/// Un identifiant : lettres minuscules, chiffres, `-`, `_`, `.`, `:`.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_.:".contains(c))
}

/// Un nom de fichier sans chemin.
fn valid_file_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\'])
        && !name.ends_with(".partiel")
}

/// Une adresse de téléchargement : HTTPS, ou HTTP vers le PC lui-même (tests).
fn valid_url(url: &str) -> bool {
    url.starts_with("https://")
        || url.starts_with("http://127.0.0.1:")
        || url.starts_with("http://localhost:")
}

fn valid_sha256(h: &str) -> bool {
    h.len() == 64
        && h.chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// Lit et vérifie un catalogue.
pub fn parse(json: &str) -> Result<Vec<ModelSpec>, String> {
    let specs: Vec<ModelSpec> =
        serde_json::from_str(json).map_err(|e| tr!("catalogue illisible : {e}"))?;
    let mut ids = HashSet::new();
    for m in &specs {
        if !valid_id(&m.id) {
            return Err(tr!("identifiant de modèle invalide : « {} »", m.id));
        }
        if !ids.insert(m.id.as_str()) {
            return Err(tr!("deux modèles s'appellent « {} »", m.id));
        }
        if m.files.is_empty() {
            return Err(tr!("le modèle « {} » n'a aucun fichier", m.id));
        }
        let mut names = HashSet::new();
        for f in &m.files {
            if !valid_file_name(&f.name) || !names.insert(f.name.as_str()) {
                return Err(tr!("nom de fichier invalide : « {} »", f.name));
            }
            if !valid_url(&f.url) {
                return Err(tr!("adresse refusée (HTTPS seulement) : {}", f.url));
            }
            if !valid_sha256(&f.sha256) {
                return Err(tr!("empreinte SHA-256 invalide pour {}", f.name));
            }
            if f.size == 0 {
                return Err(tr!("taille nulle pour {}", f.name));
            }
        }
    }
    Ok(specs)
}

/// Le catalogue livré.
pub fn builtin() -> Vec<ModelSpec> {
    parse(BUILTIN).expect("le catalogue livré est valide (testé)")
}

/// Le catalogue d'un fichier, ou celui livré (`None`).
pub fn load(path: Option<&Path>) -> Result<Vec<ModelSpec>, String> {
    match path {
        None => Ok(builtin()),
        Some(p) => {
            let text = std::fs::read_to_string(p)
                .map_err(|e| tr!("catalogue {} illisible : {e}", p.display()))?;
            parse(&text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(file: serde_json::Value) -> String {
        serde_json::json!([{
            "id": "m", "name": "M", "engine": "whisper", "usage": "transcription",
            "languages": "fr", "license": "MIT", "page": "https://x", "why": "w",
            "files": [file]
        }])
        .to_string()
    }

    fn file() -> serde_json::Value {
        serde_json::json!({
            "name": "ggml-m.bin", "url": "https://h/m.bin", "size": 3,
            "sha256": "a".repeat(64)
        })
    }

    #[test]
    fn the_shipped_catalogue_is_translated() {
        let v = serde_json::from_str(BUILTIN).unwrap();
        let en = serde_json::from_str(BUILTIN_EN).unwrap();
        let fichier = "crates/binome-voix/src/modeles.en.json";
        let fautes = donnees::fautes(&v, "", &[], &en, fichier);
        assert!(fautes.is_empty(), "{}", fautes.join("\n"));
        assert_eq!(dire("Pour un petit PC."), "Pour un petit PC.");
    }

    #[test]
    fn the_shipped_catalogue_is_the_one_of_the_documentation() {
        let c = builtin();
        let ids: Vec<&str> = c.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "parakeet-tdt-0.6b-v3",
                "whisper-large-v3-turbo",
                "whisper-small",
                "whisper-tiny",
                "silero-vad",
                "granite-embedding-97m-r2",
                "supertonic-3"
            ]
        );
        let sizes: Vec<u64> = c.iter().map(ModelSpec::size).collect();
        assert_eq!(
            sizes,
            [
                660_024_212,
                574_041_195,
                190_085_487,
                32_152_673,
                885_098,
                220_191_240,
                401_276_744
            ]
        );
        assert_eq!(c[0].files.len(), 3);
        assert_eq!(c[0].license, "CC-BY-4.0");
        assert!(c[1..5].iter().all(|m| m.license == "MIT"));
        assert_eq!(c[5].license, "Apache-2.0");
        assert_eq!((c[5].usage, c[5].engine), (Usage::Sens, Engine::Granite));
        assert_eq!(c[6].license, "OpenRAIL-M");
        assert_eq!(
            (c[6].usage, c[6].engine, c[6].files.len()),
            (Usage::Lecture, Engine::Supertonic, 16)
        );
        assert_eq!(c[4].usage, Usage::Vad);
        assert_eq!(c[4].engine, Engine::Silero);
        // Adresses figées : une révision de 40 caractères, jamais une branche.
        for f in c.iter().flat_map(|m| &m.files) {
            let rev = f
                .url
                .strip_prefix("https://huggingface.co/")
                .and_then(|r| r.split("/resolve/").nth(1))
                .and_then(|r| r.split('/').next())
                .unwrap();
            assert_eq!(rev.len(), 40, "{}", f.url);
            assert!(f.url.ends_with(&format!("/{}", f.name)), "{}", f.url);
        }
    }

    #[test]
    fn a_model_opens_its_folder_or_its_file() {
        let c = builtin();
        let base = Path::new("/m");
        assert_eq!(c[0].entry(base), PathBuf::from("/m/parakeet-tdt-0.6b-v3"));
        assert_eq!(
            c[2].entry(base),
            PathBuf::from("/m/whisper-small/ggml-small-q5_1.bin")
        );
        assert_eq!(c[2].dir(base), PathBuf::from("/m/whisper-small"));
        assert_eq!(
            c[5].entry(base),
            PathBuf::from("/m/granite-embedding-97m-r2")
        );
        assert_eq!(c[6].entry(base), PathBuf::from("/m/supertonic-3"));
        let names: Vec<&str> = [
            Engine::Whisper,
            Engine::Parakeet,
            Engine::Silero,
            Engine::Granite,
            Engine::Supertonic,
        ]
        .iter()
        .map(|e| e.name())
        .collect();
        assert_eq!(
            names,
            ["whisper", "parakeet", "silero", "granite", "supertonic"]
        );
    }

    #[test]
    fn a_catalogue_is_checked() {
        assert!(parse(&one(file())).is_ok());
        let bad = |patch: serde_json::Value| {
            let mut f = file();
            for (k, v) in patch.as_object().unwrap() {
                f[k] = v.clone();
            }
            parse(&one(f)).unwrap_err()
        };
        assert!(bad(serde_json::json!({ "url": "http://h/m.bin" })).contains("HTTPS"));
        assert!(bad(serde_json::json!({ "url": "ftp://h" })).contains("HTTPS"));
        assert!(bad(serde_json::json!({ "sha256": "A".repeat(64) })).contains("SHA-256"));
        assert!(bad(serde_json::json!({ "sha256": "g".repeat(64) })).contains("SHA-256"));
        assert!(bad(serde_json::json!({ "sha256": "a".repeat(63) })).contains("SHA-256"));
        assert!(bad(serde_json::json!({ "size": 0 })).contains("taille"));
        for name in ["", ".", "..", "a/b", "a\\b", "m.bin.partiel"] {
            assert!(
                bad(serde_json::json!({ "name": name })).contains("nom"),
                "{name}"
            );
        }
        // Le PC lui-même, en HTTP : pour les tests.
        for url in ["http://127.0.0.1:9/m", "http://localhost:9/m"] {
            assert!(
                parse(&one(serde_json::json!({
                    "name": "m", "url": url, "size": 1, "sha256": "0".repeat(64)
                })))
                .is_ok()
            );
        }
        assert!(parse("{").unwrap_err().contains("illisible"));
    }

    #[test]
    fn ids_and_files_are_unique() {
        let two = format!(
            "[{0},{0}]",
            serde_json::from_str::<serde_json::Value>(&one(file())).unwrap()[0]
        );
        assert!(parse(&two).unwrap_err().contains("deux modèles"));
        let mut m: serde_json::Value = serde_json::from_str(&one(file())).unwrap();
        m[0]["files"] = serde_json::json!([file(), file()]);
        assert!(parse(&m.to_string()).unwrap_err().contains("nom"));
        m[0]["files"] = serde_json::json!([]);
        assert!(parse(&m.to_string()).unwrap_err().contains("aucun fichier"));
        m[0]["files"] = serde_json::json!([file()]);
        for id in ["", "Majuscule", "a b", "é"] {
            m[0]["id"] = serde_json::json!(id);
            assert!(
                parse(&m.to_string()).unwrap_err().contains("identifiant"),
                "{id}"
            );
        }
        assert!(valid_id("voxtype:ggml-base.en_1"));
        assert!(valid_id(&"a".repeat(100)));
        assert!(!valid_id(&"a".repeat(101)));
    }

    #[test]
    fn a_catalogue_file_replaces_the_shipped_one() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.json");
        std::fs::write(&p, one(file())).unwrap();
        assert_eq!(load(Some(&p)).unwrap()[0].id, "m");
        assert_eq!(load(None).unwrap(), builtin());
        assert!(
            load(Some(&dir.path().join("absent.json")))
                .unwrap_err()
                .contains("illisible")
        );
    }
}
