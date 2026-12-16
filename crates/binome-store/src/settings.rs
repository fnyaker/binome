//! Réglages de l'application (`reglages.json` à la racine des projets) et
//! réglages propres à chaque projet.

use std::collections::BTreeMap;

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

/// Préférences pour un agent du PC.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentPrefs {
    pub enabled: bool,
    /// Modèle par défaut (valeur de l'option ACP de catégorie `model`).
    pub model: Option<String>,
    /// Effort par défaut (option ACP de catégorie `thought_level`).
    pub effort: Option<String>,
}

impl Default for AgentPrefs {
    fn default() -> Self {
        Self {
            enabled: true,
            model: None,
            effort: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub theme: Theme,
    /// Par identifiant d'agent ; un agent absent est actif.
    pub agents: BTreeMap<String, AgentPrefs>,
    /// Agent ajouté à chaque nouveau projet.
    pub default_agent: Option<String>,
    pub write_mode: WriteMode,
}

impl Settings {
    /// Agents décochés.
    pub fn disabled_agents(&self) -> Vec<String> {
        self.agents
            .iter()
            .filter(|(_, p)| !p.enabled)
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Préférences d'un agent (valeurs par défaut s'il n'en a pas).
    pub fn agent(&self, id: &str) -> AgentPrefs {
        self.agents.get(id).cloned().unwrap_or_default()
    }
}

/// Un agent attaché à un projet, avec le modèle et l'effort choisis.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectAgent {
    pub id: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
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
            serde_json::from_str(r#"{"agents":{"codex":{"enabled":false}}}"#).unwrap();
        assert_eq!(s.theme, Theme::System);
        assert_eq!(s.write_mode, WriteMode::Direct);
        assert_eq!(s.disabled_agents(), ["codex"]);
        assert!(s.agent("opencode").enabled);
        assert!(!s.agent("codex").enabled);
        let json = serde_json::to_value(Settings::default()).unwrap();
        assert_eq!(json["theme"], "system");
        assert_eq!(json["writeMode"], "direct");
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
