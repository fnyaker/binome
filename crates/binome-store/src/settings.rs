//! Réglages de l'application (`reglages.json` à la racine des projets) et
//! réglages propres à chaque projet.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// Comment un agent écrit dans le projet.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum WriteMode {
    /// Écriture directe, annulable.
    #[default]
    Direct,
    /// L'agent propose, l'humain accepte ou refuse.
    Suggestion,
}

/// Où tournent les agents : dans un conteneur (Podman ou Docker) ou
/// directement sur le PC.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ContainerPref {
    /// Podman s'il est installé, sinon Docker.
    #[default]
    Auto,
    Podman,
    Docker,
    /// Sur le PC, sans conteneur.
    Off,
}

/// Préférences pour un harness du PC (Claude Code, pi, Qwen Code, Codex…) :
/// le programme qui fait tourner les agents.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct HarnessPrefs {
    pub enabled: bool,
    /// Modèle par défaut (valeur de l'option ACP de catégorie `model`).
    pub model: Option<String>,
    /// Effort par défaut (option ACP de catégorie `thought_level`).
    pub effort: Option<String>,
}

impl Default for HarnessPrefs {
    fn default() -> Self {
        Self {
            enabled: true,
            model: None,
            effort: None,
        }
    }
}

/// Nombre de messages que les agents peuvent s'échanger sans l'humain.
pub const DEFAULT_RELAY_LIMIT: u32 = 8;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub theme: Theme,
    /// Par identifiant de harness ; un harness absent est actif.
    pub harnesses: BTreeMap<String, HarnessPrefs>,
    /// Harness qui fournit l'agent de chaque nouveau projet.
    pub default_harness: Option<String>,
    pub write_mode: WriteMode,
    /// Garde-fou : messages d'agents remis à d'autres agents depuis le dernier
    /// message humain, au-delà desquels on ne remet plus rien.
    pub relay_limit: u32,
    /// Moteur de conteneurs où tournent les agents.
    pub containers: ContainerPref,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            harnesses: BTreeMap::new(),
            default_harness: None,
            write_mode: WriteMode::default(),
            relay_limit: DEFAULT_RELAY_LIMIT,
            containers: ContainerPref::default(),
        }
    }
}

impl Settings {
    /// Harness décochés.
    pub fn disabled_harnesses(&self) -> Vec<String> {
        self.harnesses
            .iter()
            .filter(|(_, p)| !p.enabled)
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Préférences d'un harness (valeurs par défaut s'il n'en a pas).
    pub fn harness(&self, id: &str) -> HarnessPrefs {
        self.harnesses.get(id).cloned().unwrap_or_default()
    }
}

/// Nom de l'agent qu'un nouveau projet reçoit.
pub const DEFAULT_AGENT_NAME: &str = "Assistant";

/// Un agent : un participant IA du projet. Il tourne dans un harness, avec
/// un modèle et un effort ; un même harness peut fournir plusieurs agents.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectAgent {
    pub id: String,
    pub name: String,
    pub harness: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
}

impl ProjectAgent {
    /// L'agent par défaut d'un nouveau projet, avec les préférences du harness.
    pub fn new(harness: &str, prefs: HarnessPrefs) -> Self {
        Self {
            id: binome_core::new_id(),
            name: DEFAULT_AGENT_NAME.into(),
            harness: harness.into(),
            model: prefs.model,
            effort: prefs.effort,
        }
    }
}

/// Vérifie la liste des agents d'un projet : identifiants et noms uniques
/// (les agents se parleront par leur nom), harness renseigné.
pub fn validate_agents(agents: &[ProjectAgent]) -> Result<(), String> {
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for a in agents {
        let name = a.name.trim().to_lowercase();
        if name.is_empty() {
            return Err("un agent doit avoir un nom".into());
        }
        if a.id.is_empty() {
            return Err("un agent doit avoir un identifiant".into());
        }
        if a.harness.is_empty() {
            return Err(format!("l'agent « {} » doit avoir un harness", a.name));
        }
        if !ids.insert(a.id.as_str()) {
            return Err("deux agents ont le même identifiant".into());
        }
        if !names.insert(name.clone()) {
            return Err(format!("deux agents s'appellent « {name} »"));
        }
    }
    Ok(())
}

/// Phrase à taper pour confirmer la suppression d'un projet :
/// « supprimer » suivi du premier mot de son nom, en minuscules.
pub fn delete_phrase(name: &str) -> String {
    let word = name
        .split(|c: char| !c.is_alphanumeric())
        .find(|w| !w.is_empty())
        .unwrap_or("projet")
        .to_lowercase();
    format!("supprimer {word}")
}

/// La saisie confirme-t-elle la suppression ? Casse et espaces ignorés.
pub fn confirms_delete(name: &str, typed: &str) -> bool {
    let typed = typed.split_whitespace().collect::<Vec<_>>().join(" ");
    typed.to_lowercase() == delete_phrase(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_take_defaults() {
        let s: Settings =
            serde_json::from_str(r#"{"harnesses":{"codex":{"enabled":false}}}"#).unwrap();
        assert_eq!(s.theme, Theme::System);
        assert_eq!(s.write_mode, WriteMode::Direct);
        assert_eq!(s.disabled_harnesses(), ["codex"]);
        assert!(s.harness("opencode").enabled);
        assert!(!s.harness("codex").enabled);
        let json = serde_json::to_value(Settings::default()).unwrap();
        assert_eq!(json["theme"], "system");
        assert_eq!(json["writeMode"], "direct");
        assert_eq!(json["defaultHarness"], serde_json::Value::Null);
        assert_eq!(json["relayLimit"], 8);
        assert_eq!(s.relay_limit, DEFAULT_RELAY_LIMIT);
        let custom: Settings = serde_json::from_str(r#"{"relayLimit":3}"#).unwrap();
        assert_eq!(custom.relay_limit, 3);
    }

    #[test]
    fn agents_run_in_containers_automatically_by_default() {
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(s.containers, ContainerPref::Auto);
        assert_eq!(
            serde_json::to_value(Settings::default()).unwrap()["containers"],
            "auto"
        );
        for (text, pref) in [
            ("auto", ContainerPref::Auto),
            ("podman", ContainerPref::Podman),
            ("docker", ContainerPref::Docker),
            ("off", ContainerPref::Off),
        ] {
            let s: Settings =
                serde_json::from_str(&format!(r#"{{"containers":"{text}"}}"#)).unwrap();
            assert_eq!(s.containers, pref);
            assert_eq!(serde_json::to_value(s).unwrap()["containers"], text);
        }
    }

    fn agent(id: &str, name: &str, harness: &str) -> ProjectAgent {
        ProjectAgent {
            id: id.into(),
            name: name.into(),
            harness: harness.into(),
            model: None,
            effort: None,
        }
    }

    #[test]
    fn a_harness_can_provide_several_agents() {
        let agents = [
            agent("a1", "Rédacteur", "opencode"),
            agent("a2", "Critique", "opencode"),
            agent("a3", "Codeur", "codex"),
        ];
        assert_eq!(validate_agents(&agents), Ok(()));
        assert_eq!(validate_agents(&[]), Ok(()));
    }

    #[test]
    fn agents_need_a_unique_id_and_name() {
        let err = |list: &[ProjectAgent]| validate_agents(list).unwrap_err();
        assert_eq!(
            err(&[agent("a1", "  ", "opencode")]),
            "un agent doit avoir un nom"
        );
        assert_eq!(
            err(&[agent("", "Rédacteur", "opencode")]),
            "un agent doit avoir un identifiant"
        );
        assert_eq!(
            err(&[agent("a1", "Rédacteur", "")]),
            "l'agent « Rédacteur » doit avoir un harness"
        );
        assert_eq!(
            err(&[agent("a1", "Rédacteur", "x"), agent("a1", "Critique", "x")]),
            "deux agents ont le même identifiant"
        );
        assert_eq!(
            err(&[
                agent("a1", "Rédacteur", "x"),
                agent("a2", " rédacteur ", "y")
            ]),
            "deux agents s'appellent « rédacteur »"
        );
    }

    #[test]
    fn the_default_agent_is_named_assistant() {
        let a = ProjectAgent::new("opencode", HarnessPrefs::default());
        assert_eq!(a.name, DEFAULT_AGENT_NAME);
        assert_eq!(a.harness, "opencode");
        let b = ProjectAgent::new(
            "opencode",
            HarnessPrefs {
                enabled: true,
                model: Some("m".into()),
                effort: Some("high".into()),
            },
        );
        assert_ne!(a.id, b.id, "chaque agent a son identifiant");
        assert!(!a.id.is_empty());
        assert_eq!(b.model.as_deref(), Some("m"));
        assert_eq!(b.effort.as_deref(), Some("high"));
    }

    #[test]
    fn delete_phrase_uses_the_first_word() {
        assert_eq!(delete_phrase("Calcul quantique"), "supprimer calcul");
        assert_eq!(delete_phrase("  Été 2026 !"), "supprimer été");
        assert_eq!(delete_phrase("!!!"), "supprimer projet");
        assert!(confirms_delete("Calcul quantique", "  Supprimer   CALCUL "));
        assert!(!confirms_delete("Calcul quantique", "supprimer"));
        assert!(!confirms_delete("Calcul quantique", "supprimer quantique"));
    }
}
