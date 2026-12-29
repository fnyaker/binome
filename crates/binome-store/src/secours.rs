//! Quand un agent tombe en panne (voir `docs/pannes.md`) : combien de fois
//! Binome relance son harness, et les modèles qui prennent le relais.

use binome_langue::{texte, tr};
use serde::{Deserialize, Serialize};

use crate::heritage::{Borne, Overrides};
use crate::settings::{ProjectAgent, Settings};

/// Un modèle qui prend le relais quand celui d'un agent échoue ou atteint sa
/// limite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Secours {
    pub harness: String,
    /// Absent : celui du harness.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

impl Secours {
    /// Le modèle réglé d'un agent.
    pub fn de(agent: &ProjectAgent) -> Self {
        Self {
            harness: agent.harness.clone(),
            model: agent.model.clone(),
            effort: agent.effort.clone(),
        }
    }

    /// Fait tourner l'agent avec ce modèle, là où son harness travaille : la
    /// machine demandée pour l'ancien ne vaut pas pour lui.
    pub fn donner(&self, agent: &mut ProjectAgent) {
        agent.harness.clone_from(&self.harness);
        agent.model.clone_from(&self.model);
        agent.effort.clone_from(&self.effort);
        agent.machine = None;
    }
}

/// Au plus autant de modèles de secours.
pub const MAX_SECOURS: usize = 8;

pub const HARNESS_RESTARTS: Borne = Borne {
    quoi: texte!("le nombre de relances d'un harness qui plante"),
    defaut: 1,
    min: 0,
    max: 5,
};
/// `0` : seulement quand l'humain le demande.
pub const FALLBACK_RETURN: Borne = Borne {
    quoi: texte!("le retour au premier modèle (en minutes)"),
    defaut: 60,
    min: 0,
    max: 10_080,
};

pub fn validate_fallback(liste: &[Secours]) -> Result<(), String> {
    if liste.len() > MAX_SECOURS {
        return Err(tr!("au plus {MAX_SECOURS} modèles de secours"));
    }
    if liste.iter().any(|s| s.harness.trim().is_empty()) {
        return Err(tr!("un modèle de secours n'a pas de harness").into());
    }
    Ok(())
}

/// Vérifie ces réglages au niveau de l'application.
pub fn validate(s: &Settings) -> Result<(), String> {
    validate_fallback(&s.model_fallback)?;
    HARNESS_RESTARTS.verifier(s.harness_restarts)?;
    FALLBACK_RETURN.verifier(s.fallback_return)
}

/// Vérifie ces réglages remplacés par un projet ou un agent.
pub fn validate_remplaces(o: &Overrides) -> Result<(), String> {
    validate_fallback(o.model_fallback.as_deref().unwrap_or_default())?;
    HARNESS_RESTARTS.verifier(o.harness_restarts.unwrap_or(HARNESS_RESTARTS.defaut))?;
    FALLBACK_RETURN.verifier(o.fallback_return.unwrap_or(FALLBACK_RETURN.defaut))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heritage::validate_overrides;

    fn secours(harness: &str, model: &str) -> Secours {
        Secours {
            harness: harness.into(),
            model: Some(model.into()),
            effort: None,
        }
    }

    #[test]
    fn an_agent_takes_the_model_that_replaces_its_own() {
        let mut a = ProjectAgent::new("claude", Default::default());
        a.effort = Some("haut".into());
        a.machine = Some(binome_machines::Choix::Seulement("pc".into()));
        let sien = Secours::de(&a);
        secours("codex", "x").donner(&mut a);
        assert_eq!(Secours::de(&a), secours("codex", "x"));
        assert_eq!(a.machine, None);
        sien.donner(&mut a);
        assert_eq!((a.harness.as_str(), a.model.as_deref()), ("claude", None));
        assert_eq!(a.effort.as_deref(), Some("haut"));
    }

    #[test]
    fn a_list_has_no_blank_and_an_end() {
        let n = |n: usize| -> Vec<Secours> {
            (0..n).map(|i| secours("codex", &i.to_string())).collect()
        };
        assert_eq!(validate_fallback(&[]), Ok(()));
        assert_eq!(validate_fallback(&n(8)), Ok(()));
        assert_eq!(
            validate_fallback(&n(9)).unwrap_err(),
            "au plus 8 modèles de secours"
        );
        let vide = validate_fallback(&[secours(" ", "a")]).unwrap_err();
        assert!(vide.contains("pas de harness"));
        // Un doublon, le temps de régler sa ligne, ne se refuse pas : il est
        // sauté quand la liste sert.
        let double = [secours("a", "1"), secours("a", "1")];
        assert_eq!(validate_fallback(&double), Ok(()));
    }

    #[test]
    fn the_three_levels_decide_and_each_is_checked() {
        let app = Settings {
            model_fallback: vec![secours("codex", "a")],
            ..Settings::default()
        };
        let rien = Overrides::default();
        let e = app.effective(&rien, None);
        assert_eq!((e.harness_restarts, e.fallback_return), (1, 60));
        assert_eq!(e.model_fallback, vec![secours("codex", "a")]);
        let projet = Overrides {
            model_fallback: Some(vec![]),
            harness_restarts: Some(3),
            ..Overrides::default()
        };
        let agent = Overrides {
            harness_restarts: Some(0),
            fallback_return: Some(5),
            ..Overrides::default()
        };
        let e = app.effective(&projet, Some(&agent));
        assert_eq!(e.model_fallback, vec![]);
        assert_eq!((e.harness_restarts, e.fallback_return), (0, 5));
        assert_eq!(validate_overrides(&projet, false), Ok(()));
        assert_eq!(validate_overrides(&agent, true), Ok(()));

        assert_eq!(validate(&app), Ok(()));
        let faux: [fn(&mut Settings, &mut Overrides); 3] = [
            |s, o| {
                s.model_fallback = vec![secours("", "a")];
                o.model_fallback = Some(s.model_fallback.clone());
            },
            |s, o| {
                s.harness_restarts = 6;
                o.harness_restarts = Some(6);
            },
            |s, o| {
                s.fallback_return = 10_081;
                o.fallback_return = Some(10_081);
            },
        ];
        for f in faux {
            let (mut s, mut o) = (Settings::default(), Overrides::default());
            f(&mut s, &mut o);
            assert!(validate(&s).is_err() && validate_overrides(&o, true).is_err());
        }
    }
}
