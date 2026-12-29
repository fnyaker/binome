//! Réglages du contexte des agents : contexte max et seuil de compactage, par
//! modèle au niveau de l'application, remplacés par le projet puis par
//! l'agent (voir `docs/contexte.md`).

use binome_langue::tr;
use serde::{Deserialize, Serialize};

use crate::heritage::{Overrides, inherit};
use crate::settings::Settings;

/// Seuil de compactage par défaut, en pour cent du contexte max.
pub const DEFAULT_COMPACT_AT: u8 = 80;
/// Plus petit contexte max qu'on peut régler, en jetons.
pub const MIN_CONTEXT_MAX: u64 = 1_000;
/// Plus grand contexte max qu'on peut régler, en jetons.
pub const MAX_CONTEXT_MAX: u64 = 100_000_000;
/// Plus petit seuil réglable (0 mis à part : jamais).
pub const MIN_COMPACT_AT: u8 = 10;

/// Ce que l'application règle pour un modèle d'un harness ; un champ absent
/// prend le défaut (le `size` annoncé, 80 %).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelContext {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_max: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact_at: Option<u8>,
}

/// Le contexte effectif d'un agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextSettings {
    /// Contexte max réglé ; `None` : celui qu'annonce le harness.
    pub max: Option<u64>,
    /// Seuil de compactage automatique en % ; 0 : jamais.
    pub compact_at: u8,
}

impl Settings {
    /// Le contexte effectif de l'agent `agent` (absent : le projet) qui tourne
    /// avec le modèle `model` du harness `harness`.
    pub fn context(
        &self,
        harness: &str,
        model: Option<&str>,
        project: &Overrides,
        agent: Option<&Overrides>,
    ) -> ContextSettings {
        let app = model
            .and_then(|m| self.harnesses.get(harness)?.models.get(m))
            .cloned()
            .unwrap_or_default();
        let project_max = project.context_max.map(Some);
        let agent_max = agent.and_then(|a| a.context_max).map(Some);
        let max = inherit(&app.context_max, project_max.as_ref(), agent_max.as_ref()).0;
        let compact_at = inherit(
            &app.compact_at.unwrap_or(DEFAULT_COMPACT_AT),
            project.compact_at.as_ref(),
            agent.and_then(|a| a.compact_at.as_ref()),
        )
        .0;
        ContextSettings { max, compact_at }
    }
}

/// Vérifie un contexte max et un seuil réglés.
pub fn validate(context_max: Option<u64>, compact_at: Option<u8>) -> Result<(), String> {
    if let Some(max) = context_max
        && !(MIN_CONTEXT_MAX..=MAX_CONTEXT_MAX).contains(&max)
    {
        return Err(tr!(
            "le contexte max doit être entre {MIN_CONTEXT_MAX} et {MAX_CONTEXT_MAX} jetons"
        ));
    }
    if let Some(pct) = compact_at
        && pct != 0
        && !(MIN_COMPACT_AT..=100).contains(&pct)
    {
        return Err(tr!(
            "le seuil de compactage doit valoir 0 (jamais) ou être entre {MIN_COMPACT_AT} et 100 %"
        ));
    }
    Ok(())
}

/// Vérifie les réglages de contexte de chaque modèle de l'application.
pub fn validate_settings(settings: &Settings) -> Result<(), String> {
    for prefs in settings.harnesses.values() {
        for m in prefs.models.values() {
            validate(m.context_max, m.compact_at)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::HarnessPrefs;

    fn app() -> Settings {
        let mut s = Settings::default();
        let mut prefs = HarnessPrefs::default();
        prefs.models.insert(
            "fort".into(),
            ModelContext {
                context_max: Some(200_000),
                compact_at: Some(70),
            },
        );
        prefs.models.insert(
            "local".into(),
            ModelContext {
                context_max: Some(32_000),
                compact_at: None,
            },
        );
        s.harnesses.insert("opencode".into(), prefs);
        s
    }

    #[test]
    fn the_application_gives_a_value_per_model_and_80_percent_by_default() {
        let s = app();
        let none = Overrides::default();
        assert_eq!(
            s.context("opencode", Some("fort"), &none, None),
            ContextSettings {
                max: Some(200_000),
                compact_at: 70
            }
        );
        assert_eq!(
            s.context("opencode", Some("local"), &none, None),
            ContextSettings {
                max: Some(32_000),
                compact_at: 80
            }
        );
        // Modèle sans réglage, modèle inconnu, autre harness : le défaut.
        let default = ContextSettings {
            max: None,
            compact_at: DEFAULT_COMPACT_AT,
        };
        assert_eq!(s.context("opencode", Some("rapide"), &none, None), default);
        assert_eq!(s.context("opencode", None, &none, None), default);
        assert_eq!(s.context("pi", Some("fort"), &none, None), default);
        assert_eq!(DEFAULT_COMPACT_AT, 80);
    }

    #[test]
    fn the_project_then_the_agent_replace_the_model_value() {
        let s = app();
        let project = Overrides {
            context_max: Some(100_000),
            compact_at: Some(50),
            ..Default::default()
        };
        assert_eq!(
            s.context("opencode", Some("fort"), &project, None),
            ContextSettings {
                max: Some(100_000),
                compact_at: 50
            }
        );
        let agent = Overrides {
            context_max: Some(8_000),
            ..Default::default()
        };
        assert_eq!(
            s.context("opencode", Some("fort"), &project, Some(&agent)),
            ContextSettings {
                max: Some(8_000),
                compact_at: 50
            },
            "le seuil reste celui du projet"
        );
        let agent = Overrides {
            compact_at: Some(0),
            ..Default::default()
        };
        assert_eq!(
            s.context(
                "opencode",
                Some("fort"),
                &Overrides::default(),
                Some(&agent)
            ),
            ContextSettings {
                max: Some(200_000),
                compact_at: 0
            },
            "le contexte max reste celui du modèle"
        );
    }

    #[test]
    fn model_values_are_written_only_when_set() {
        let json = serde_json::to_value(HarnessPrefs::default()).unwrap();
        assert!(json.get("models").is_none(), "{json}");
        let s = app();
        let json = serde_json::to_value(&s.harnesses["opencode"]).unwrap();
        assert_eq!(
            json["models"],
            serde_json::json!({
                "fort": { "contextMax": 200000, "compactAt": 70 },
                "local": { "contextMax": 32000 }
            })
        );
        let back: HarnessPrefs = serde_json::from_value(json).unwrap();
        assert_eq!(back, s.harnesses["opencode"]);
        // D'anciens réglages, sans modèles, se relisent.
        let old: HarnessPrefs = serde_json::from_str(r#"{"enabled":false}"#).unwrap();
        assert!(old.models.is_empty());
    }

    #[test]
    fn bounds_are_checked() {
        assert_eq!(validate(None, None), Ok(()));
        for max in [MIN_CONTEXT_MAX, MAX_CONTEXT_MAX, 200_000] {
            assert_eq!(validate(Some(max), None), Ok(()), "{max}");
        }
        for max in [0, MIN_CONTEXT_MAX - 1, MAX_CONTEXT_MAX + 1] {
            assert_eq!(
                validate(Some(max), None).unwrap_err(),
                "le contexte max doit être entre 1000 et 100000000 jetons",
                "{max}"
            );
        }
        for pct in [0, MIN_COMPACT_AT, 80, 100] {
            assert_eq!(validate(None, Some(pct)), Ok(()), "{pct}");
        }
        for pct in [1, MIN_COMPACT_AT - 1, 101] {
            assert_eq!(
                validate(None, Some(pct)).unwrap_err(),
                "le seuil de compactage doit valoir 0 (jamais) ou être entre 10 et 100 %",
                "{pct}"
            );
        }
    }

    #[test]
    fn every_model_of_the_application_is_checked() {
        assert_eq!(validate_settings(&app()), Ok(()));
        let mut s = app();
        s.harnesses.get_mut("opencode").unwrap().models.insert(
            "x".into(),
            ModelContext {
                context_max: None,
                compact_at: Some(5),
            },
        );
        assert!(validate_settings(&s).is_err());
        let mut s = app();
        s.harnesses.get_mut("opencode").unwrap().models.insert(
            "x".into(),
            ModelContext {
                context_max: Some(10),
                compact_at: None,
            },
        );
        assert!(validate_settings(&s).is_err());
    }
}
