//! Modèles déjà téléchargés par les outils de dictée du PC (VoxType,
//! hyprwhspr), réutilisés tels quels : Binome ne les copie ni ne les efface.

use std::path::{Path, PathBuf};

use crate::catalogue::{Engine, Usage, valid_id};
use crate::outils::ToolSpec;

/// Un modèle trouvé dans le dossier d'un outil.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct External {
    /// `<outil>:<nom>`.
    pub id: String,
    pub name: String,
    pub engine: Engine,
    pub usage: Usage,
    /// Le fichier (Whisper, Silero) ou le dossier (Parakeet).
    pub path: PathBuf,
    pub size: u64,
    /// Le nom de l'outil.
    pub source: String,
}

/// Un dossier Parakeet : le vocabulaire, l'encodeur et le décodeur.
fn is_parakeet(dir: &Path) -> bool {
    let names: Vec<String> = std::fs::read_dir(dir)
        .map(|it| {
            it.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    let has = |prefix: &str| {
        names
            .iter()
            .any(|n| n.starts_with(prefix) && n.ends_with(".onnx"))
    };
    names.iter().any(|n| n == "vocab.txt") && has("encoder") && has("decoder_joint")
}

/// Taille d'un fichier, ou des fichiers d'un dossier.
fn size_of(path: &Path) -> u64 {
    match std::fs::read_dir(path) {
        Ok(it) => it
            .filter_map(|e| e.ok()?.metadata().ok())
            .map(|m| m.len())
            .sum(),
        Err(_) => std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
    }
}

/// Les modèles compatibles rangés dans les dossiers des outils.
pub fn find(tools: &[ToolSpec], home: Option<&Path>) -> Vec<External> {
    let Some(home) = home else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for tool in tools {
        let mut found = Vec::new();
        for rel in &tool.model_dirs {
            let Ok(entries) = std::fs::read_dir(home.join(rel)) else {
                continue;
            };
            for entry in entries.filter_map(|e| e.ok()) {
                let path = entry.path();
                let file = entry.file_name().to_string_lossy().into_owned();
                let (name, engine, usage) = if path.is_dir() {
                    if !is_parakeet(&path) {
                        continue;
                    }
                    (file, Engine::Parakeet, Usage::Transcription)
                } else {
                    let Some(stem) = file.strip_suffix(".bin").filter(|s| s.starts_with("ggml-"))
                    else {
                        continue;
                    };
                    if stem.contains("silero") {
                        (stem.to_string(), Engine::Silero, Usage::Vad)
                    } else {
                        (stem.to_string(), Engine::Whisper, Usage::Transcription)
                    }
                };
                let id = format!("{}:{}", tool.id, name.to_lowercase());
                if !valid_id(&id) {
                    continue;
                }
                found.push(External {
                    id,
                    name: format!("{name} ({})", tool.name),
                    engine,
                    usage,
                    size: size_of(&path),
                    path,
                    source: tool.name.clone(),
                });
            }
        }
        found.sort_by(|a, b| a.id.cmp(&b.id));
        out.extend(found);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outils;

    fn put(home: &Path, rel: &str, size: usize) {
        let p = home.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, vec![0u8; size]).unwrap();
    }

    #[test]
    fn whisper_silero_and_parakeet_models_of_the_tools_are_found() {
        let home = tempfile::tempdir().unwrap();
        let h = home.path();
        put(h, ".local/share/voxtype/models/ggml-base.en.bin", 10);
        put(h, ".local/share/voxtype/models/ggml-Small.bin", 11);
        put(h, ".local/share/voxtype/models/ggml-silero-v5.1.2.bin", 3);
        put(h, ".local/share/voxtype/models/notes.txt", 1);
        put(h, ".local/share/voxtype/models/autre.bin", 1);
        put(h, ".local/share/voxtype/models/ggml-a b.bin", 1);
        for f in [
            "vocab.txt",
            "encoder-model.int8.onnx",
            "decoder_joint-model.int8.onnx",
        ] {
            put(
                h,
                &format!(".local/share/voxtype/models/parakeet-tdt-0.6b-v3/{f}"),
                5,
            );
        }
        // Un dossier incomplet n'est pas un modèle.
        put(h, ".local/share/voxtype/models/parakeet-casse/vocab.txt", 5);
        put(h, ".local/share/pywhispercpp/models/ggml-tiny.bin", 7);
        let found = find(&outils::builtin(), Some(h));
        let ids: Vec<&str> = found.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "voxtype:ggml-base.en",
                "voxtype:ggml-silero-v5.1.2",
                "voxtype:ggml-small",
                "voxtype:parakeet-tdt-0.6b-v3",
                "hyprwhspr:ggml-tiny"
            ]
        );
        let base = &found[0];
        assert_eq!(base.name, "ggml-base.en (VoxType)");
        assert_eq!(
            (base.engine, base.usage),
            (Engine::Whisper, Usage::Transcription)
        );
        assert_eq!(
            base.path,
            h.join(".local/share/voxtype/models/ggml-base.en.bin")
        );
        assert_eq!((base.size, base.source.as_str()), (10, "VoxType"));
        assert_eq!(
            (found[1].engine, found[1].usage),
            (Engine::Silero, Usage::Vad)
        );
        assert_eq!(found[2].name, "ggml-Small (VoxType)");
        let pk = &found[3];
        assert_eq!(pk.engine, Engine::Parakeet);
        assert_eq!(
            pk.path,
            h.join(".local/share/voxtype/models/parakeet-tdt-0.6b-v3")
        );
        assert_eq!(pk.size, 15);
        assert_eq!(found[4].source, "hyprwhspr");
    }

    #[test]
    fn nothing_without_a_home_or_folders() {
        assert!(find(&outils::builtin(), None).is_empty());
        let home = tempfile::tempdir().unwrap();
        assert!(find(&outils::builtin(), Some(home.path())).is_empty());
    }

    #[test]
    fn a_parakeet_folder_needs_its_three_parts() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        assert!(!is_parakeet(d));
        put(d, "vocab.txt", 1);
        put(d, "encoder.onnx", 1);
        assert!(!is_parakeet(d));
        put(d, "decoder_joint.onnx", 1);
        assert!(is_parakeet(d));
        std::fs::remove_file(d.join("vocab.txt")).unwrap();
        assert!(!is_parakeet(d));
        put(d, "vocab.txt", 1);
        std::fs::remove_file(d.join("encoder.onnx")).unwrap();
        put(d, "encoder.txt", 1);
        assert!(!is_parakeet(d));
    }
}
