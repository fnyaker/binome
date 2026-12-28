//! Apprendre en travaillant, l'humain en juge (voir `docs/apprentissage.md`) :
//! les réglages, et ce qu'ils ajoutent à la consigne d'un agent.

use binome_langue::{dire, texte, tr};
use serde::{Deserialize, Serialize};

/// Le détail d'une justification ; éteint par défaut (une réponse plus longue
/// coûte plus de jetons).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ExplainLevel {
    #[default]
    Off,
    /// Une phrase par choix.
    Short,
    /// La raison, l'autre option, le prix du choix.
    Detailed,
    /// Pas à pas, pour quelqu'un qui débute.
    Beginner,
}

impl ExplainLevel {
    fn consigne(self) -> Option<&'static str> {
        match self {
            ExplainLevel::Off => None,
            ExplainLevel::Short => Some(COURTE),
            ExplainLevel::Detailed => Some(DETAILLEE),
            ExplainLevel::Beginner => Some(PAS_A_PAS),
        }
    }

    fn nom(self) -> &'static str {
        match self {
            ExplainLevel::Off => tr!("éteintes"),
            ExplainLevel::Short => tr!("en une phrase"),
            ExplainLevel::Detailed => tr!("détaillées"),
            ExplainLevel::Beginner => tr!("pas à pas"),
        }
    }
}

const COURTE: &str = texte!(
    "Explications : quand tu fais un choix (composant, valeur, bibliothèque, structure), dis pourquoi en une phrase."
);
const DETAILLEE: &str = texte!(
    "Explications : quand tu fais un choix (composant, valeur, bibliothèque, structure), dis la raison, l'autre option sérieuse et pourquoi tu l'écartes, et ce que ce choix coûte. Reste court."
);
const PAS_A_PAS: &str = texte!(
    "Explications : {humain} débute. Explique chaque choix pas à pas : définis un mot technique à sa première apparition, montre le calcul ou la ligne de code en cause, puis dis comment le vérifier soi-même (une mesure, un test). Un exemple tiré du projet vaut mieux qu'une généralité."
);
const ESSAIE: &str = texte!(
    "Essaie d'abord : {humain} veut chercher avant toi. Devant un choix ou un problème qui apprend quelque chose (une valeur, un composant, un algorithme, la cause d'une panne), demande-lui sa proposition avant de donner la tienne. Pose la question dans la carte « Prédictions » (modèle predictions ; lire_modele dit comment, crée-la si le projet n'en a pas), ou dans le fil si tu ne peux pas écrire dans une carte. Dis-le en une phrase, sans indice, puis finis ton tour. Si {humain} passe, dans la carte ou en écrivant « passe », réponds tout de suite, sans insister. Une tâche simple, urgente ou déjà tranchée se fait sans rien demander."
);
const CONFIANCE: &str = texte!(
    "Confiance : finis chaque réponse qui affirme quelque chose par une ligne de cette forme exacte : « Confiance : moyenne. Incertain : la valeur de C3. Sources : docs/alim.md:12 ; mesure de ce matin. » La confiance est haute, moyenne ou basse ; haute seulement si tu as vérifié. Écris « rien » s'il n'y a pas d'incertitude, « aucune » s'il n'y a pas de source. Jamais cette ligne quand on te demande une forme précise, comme du JSON."
);

/// Les réglages d'apprentissage qu'un modèle de projet peut allumer, et rien
/// d'autre : aucun ne donne un droit. Absent : le projet garde le sien.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reglages {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explain_level: Option<ExplainLevel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub try_first: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence_badge: Option<bool>,
}

impl Reglages {
    pub fn est_vide(&self) -> bool {
        *self == Reglages::default()
    }

    /// Prend de `autre` ce qui manque ici.
    pub fn completer(&mut self, autre: &Reglages) {
        self.explain_level = self.explain_level.or(autre.explain_level);
        self.try_first = self.try_first.or(autre.try_first);
        self.confidence_badge = self.confidence_badge.or(autre.confidence_badge);
    }

    /// Chaque réglage donné, en mots.
    pub fn en_mots(&self) -> Vec<String> {
        let oui = |b: bool| if b { tr!("allumé") } else { tr!("éteint") };
        let mut out = Vec::new();
        if let Some(n) = self.explain_level {
            out.push(tr!("Explications des agents : {}", n.nom()));
        }
        if let Some(b) = self.try_first {
            out.push(tr!("Essaie d'abord : {}", oui(b)));
        }
        if let Some(b) = self.confidence_badge {
            out.push(tr!("Badge de confiance : {}", oui(b)));
        }
        out
    }

    /// Ce que ces réglages ajoutent à la consigne ; vide : rien.
    pub fn consigne(&self) -> String {
        let essaie = (self.try_first == Some(true)).then_some(ESSAIE);
        let confiance = (self.confidence_badge == Some(true)).then_some(CONFIANCE);
        let textes = [
            self.explain_level.and_then(ExplainLevel::consigne),
            essaie,
            confiance,
        ];
        textes
            .into_iter()
            .flatten()
            .map(dire)
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn lire(v: serde_json::Value) -> Reglages {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn nothing_is_added_unless_it_is_turned_on() {
        assert_eq!(Reglages::default().consigne(), "");
        let eteints =
            lire(json!({ "explainLevel": "off", "tryFirst": false, "confidenceBadge": false }));
        assert_eq!(eteints.consigne(), "");
        assert!(!eteints.est_vide() && Reglages::default().est_vide());
    }

    #[test]
    fn each_setting_adds_its_own_instruction() {
        for (niveau, attendu) in [
            ("short", COURTE),
            ("detailed", DETAILLEE),
            ("beginner", PAS_A_PAS),
        ] {
            assert_eq!(lire(json!({ "explainLevel": niveau })).consigne(), attendu);
        }
        assert_eq!(lire(json!({ "tryFirst": true })).consigne(), ESSAIE);
        assert_eq!(
            lire(json!({ "confidenceBadge": true })).consigne(),
            CONFIANCE
        );
        assert_eq!(
            lire(json!({ "explainLevel": "short", "tryFirst": true, "confidenceBadge": true }))
                .consigne(),
            format!("{COURTE}\n\n{ESSAIE}\n\n{CONFIANCE}")
        );
        // Ce que la consigne nomme existe.
        assert!(
            crate::modeles::livres()
                .iter()
                .any(|m| m.id == "predictions" && m.nom == "Prédictions")
        );
    }

    /// `web/src/confiance.ts` lit cette ligne, dans les deux langues.
    #[test]
    fn the_confidence_line_has_the_words_the_page_reads() {
        assert!(CONFIANCE.contains("« Confiance : moyenne. Incertain : "));
        let anglais = binome_langue::traduit_en("en", CONFIANCE).unwrap();
        for voulu in [
            "“Confidence: medium. Uncertain: ",
            ". Sources: ",
            "high, medium or low",
            "“nothing”",
            "“none”",
        ] {
            assert!(anglais.contains(voulu), "{voulu}");
        }
    }

    #[test]
    fn a_model_sets_nothing_else() {
        assert!(serde_json::from_value::<Reglages>(json!({ "approvals": {} })).is_err());
        assert!(serde_json::from_value::<Reglages>(json!({ "explainLevel": "max" })).is_err());
        assert_eq!(
            serde_json::to_value(Reglages::default()).unwrap(),
            json!({})
        );
    }

    #[test]
    fn what_is_already_set_wins() {
        let mut r = lire(json!({ "explainLevel": "off", "tryFirst": false }));
        r.completer(&lire(
            json!({ "explainLevel": "beginner", "tryFirst": true, "confidenceBadge": true }),
        ));
        assert_eq!(
            r,
            lire(json!({ "explainLevel": "off", "tryFirst": false, "confidenceBadge": true }))
        );
    }

    #[test]
    fn the_settings_are_told_in_words() {
        assert_eq!(Reglages::default().en_mots(), Vec::<String>::new());
        for (niveau, nom) in [
            ("off", "éteintes"),
            ("short", "en une phrase"),
            ("detailed", "détaillées"),
            ("beginner", "pas à pas"),
        ] {
            assert_eq!(
                lire(json!({ "explainLevel": niveau })).en_mots(),
                [format!("Explications des agents : {nom}")]
            );
        }
        assert_eq!(
            lire(json!({ "tryFirst": true, "confidenceBadge": false })).en_mots(),
            ["Essaie d'abord : allumé", "Badge de confiance : éteint"]
        );
    }
}
