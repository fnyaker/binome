//! Du nom qu'annonce un harness au prix de son modèle.
//!
//! Formes relevées dans les adaptateurs aux versions épinglées par
//! `binome-agents/src/versions.rs` :
//! - Claude Code : `opus`, `sonnet`…, `claude-opus-5-5`, avec `[1m]` ou non, et
//!   `default`, qui ne dit pas le modèle ;
//! - Codex : `gpt-5.6-sol`, parfois suivi de l'effort (`[high]`, `/high`) ;
//! - opencode et pi : `fournisseur/modèle` ;
//! - Gemini CLI : `gemini-3.1-pro-preview`, ou `auto`, qui choisit seul ;
//! - Antigravity : pas encore relevé, il ne montre ses modèles qu'à un compte ;
//!   un nom inconnu n'a pas de prix ;
//! - Qwen Code : `modèle(connexion)`, qui ne dit pas qui sert le modèle.

use crate::{Prix, Tarifs};

/// Ce qu'on sait du prix d'un modèle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouve {
    /// Vendu à l'API.
    Api(Prix),
    /// Servi par le PC : gratuit, ce qui n'est pas « inconnu ».
    Local,
}

/// Les harness qui nomment leurs modèles sans fournisseur, et celui qui les
/// vend.
const MARQUES: &[(&str, &str)] = &[
    ("claude-code", "anthropic"),
    ("codex", "openai"),
    ("antigravity", "google"),
    ("gemini", "google"),
    ("copilot", "github-copilot"),
    ("grok", "xai"),
];

/// Les harness qui annoncent `fournisseur/modèle`, avec les noms de models.dev.
const AVEC_FOURNISSEUR: &[&str] = &["opencode", "pi"];

/// Les serveurs du PC : ceux que Binome sonde (`LOCAL_SERVERS`), et les noms
/// que leur donne la documentation d'opencode.
const LOCAUX: &[&str] = &[
    "omarchy",
    "ollama",
    "lm-studio",
    "llama-cpp",
    "lmstudio",
    "llama.cpp",
];

/// Ce qui peut suivre un nom sans changer le prix du modèle : la fenêtre d'un
/// million de jetons et l'effort. Tout autre suffixe rend le nom inconnu : un
/// mode rapide, par exemple, coûte plus cher.
const SUFFIXES: &[&str] = &[
    "1m", "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
];

impl Tarifs {
    /// Le prix du modèle que ce harness annonce ainsi, ou d'un modèle du
    /// serveur local de cet identifiant. `None` : nom inconnu ou ambigu.
    pub fn trouver(&self, harness: &str, modele: &str) -> Option<Trouve> {
        if LOCAUX.contains(&harness) {
            return local(modele);
        }
        let nom = sans_suffixe(modele);
        if AVEC_FOURNISSEUR.contains(&harness) {
            let (fournisseur, nom) = nom.split_once('/')?;
            return match fournisseur {
                f if LOCAUX.contains(&f) => local(nom),
                // Dans pi, le compte ChatGPT.
                "openai-codex" => self.exact("openai", nom),
                f => self.exact(f, nom),
            };
        }
        let (_, marque) = MARQUES.iter().find(|(h, _)| *h == harness)?;
        self.exact(marque, nom).or_else(|| {
            (harness == "claude-code")
                .then(|| self.le_plus_recent(nom))
                .flatten()
        })
    }

    /// Le modèle de ce nom, daté (`-20260922`) ou non.
    fn exact(&self, fournisseur: &str, nom: &str) -> Option<Trouve> {
        let modeles = self.modeles(fournisseur)?;
        let sans_date = nom
            .rsplit_once('-')
            .filter(|(_, d)| d.len() == 8 && d.bytes().all(|c| c.is_ascii_digit()))
            .and_then(|(base, _)| modeles.get(base));
        let prix = modeles.get(nom).or(sans_date)?;
        Some(Trouve::Api(prix.clone()))
    }

    /// Un alias de Claude Code (`opus`) lance la version la plus récente de sa
    /// famille.
    fn le_plus_recent(&self, alias: &str) -> Option<Trouve> {
        // `opus-5` n'est pas un alias.
        if alias.contains('-') {
            return None;
        }
        let version = |id: &str| -> Option<Vec<u32>> {
            let v = id.strip_prefix("claude-")?.strip_prefix(alias)?;
            // `5-5`, jamais `5-5-fast`.
            v.strip_prefix('-')?
                .split('-')
                .map(|n| n.parse().ok())
                .collect()
        };
        self.modeles("anthropic")?
            .iter()
            .filter_map(|(id, prix)| Some((version(id)?, prix)))
            .max_by(|(a, _), (b, _)| a.cmp(b))
            .map(|(_, prix)| Trouve::Api(prix.clone()))
    }
}

/// Un modèle d'un serveur du PC. Ollama relaie aussi des modèles distants
/// (`…:cloud`, `…-cloud`) : ceux-là ne sont pas gratuits.
fn local(modele: &str) -> Option<Trouve> {
    (!modele.is_empty() && !modele.ends_with("cloud")).then_some(Trouve::Local)
}

/// `nom[1m]`, `nom[high]` et `nom/high` → `nom`.
fn sans_suffixe(modele: &str) -> &str {
    let coupe = match modele.strip_suffix(']') {
        Some(debut) => debut.rsplit_once('['),
        None => modele.rsplit_once('/'),
    };
    match coupe {
        Some((nom, suffixe)) if SUFFIXES.contains(&suffixe) => nom,
        _ => modele,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_agents::{CATALOG, LOCAL_SERVERS};

    /// Chaque modèle a son prix d'entrée pour nom.
    fn tarifs() -> Tarifs {
        let json = r#"{
            "anthropic": { "models": {
                "claude-opus-4-8": { "cost": { "input": 48, "output": 1 } },
                "claude-opus-5": { "cost": { "input": 50, "output": 1 } },
                "claude-opus-5-6": { "cost": { "input": 56, "output": 1 } },
                "claude-opus-5-5": { "cost": { "input": 55, "output": 1 } },
                "claude-opus-4-5-20251101": { "cost": { "input": 45, "output": 1 } },
                "claude-opus-9-fast": { "cost": { "input": 99, "output": 1 } },
                "claude-sonnet-5-10": { "cost": { "input": 510, "output": 1 } },
                "claude-sonnet-5-9": { "cost": { "input": 59, "output": 1 } }
            } },
            "openai": { "models": {
                "gpt-5.6-sol": { "cost": { "input": 5, "output": 1 } },
                "gpt-5.1-codex-max": { "cost": { "input": 6, "output": 1 } }
            } },
            "google": { "models": { "gemini-4-neon": { "cost": { "input": 3, "output": 1 } } } },
            "xai": { "models": { "grok-4.7": { "cost": { "input": 7, "output": 1 } } } },
            "github-copilot": { "models": {
                "claude-opus-5.6": { "cost": { "input": 4, "output": 1 } } } },
            "alibaba": { "models": {
                "qwen4-max": { "cost": { "input": 8, "output": 1 } },
                "kimi/kimi-k3": { "cost": { "input": 9, "output": 1 } } } }
        }"#;
        Tarifs::lire(json).unwrap()
    }

    /// Le prix d'entrée en dollars ; `None` : pas de prix.
    fn entree(harness: &str, modele: &str) -> Option<u64> {
        match tarifs().trouver(harness, modele)? {
            Trouve::Api(prix) => Some(prix.base.entree / 1_000_000),
            Trouve::Local => panic!("{modele} n'est pas local"),
        }
    }

    #[test]
    fn a_harness_names_the_models_of_its_own_vendor() {
        assert_eq!(entree("claude-code", "claude-opus-5-5"), Some(55));
        assert_eq!(entree("codex", "gpt-5.6-sol"), Some(5));
        assert_eq!(entree("gemini", "gemini-4-neon"), Some(3));
        assert_eq!(entree("antigravity", "gemini-4-neon"), Some(3));
        // Antigravity sert aussi des modèles d'autres éditeurs, à ses prix.
        assert_eq!(entree("antigravity", "claude-opus-5-5"), None);
        assert_eq!(entree("grok", "grok-4.7"), Some(7));
        assert_eq!(entree("copilot", "claude-opus-5.6"), Some(4));
        // Jamais ceux d'un autre.
        assert_eq!(entree("codex", "claude-opus-5-5"), None);
        assert_eq!(entree("claude-code", "gpt-5.6-sol"), None);
        assert_eq!(entree("claude-code", "openai/gpt-5.6-sol"), None);
    }

    #[test]
    fn context_and_effort_do_not_change_the_model() {
        assert_eq!(entree("claude-code", "claude-opus-5-5[1m]"), Some(55));
        assert_eq!(entree("codex", "gpt-5.6-sol[high]"), Some(5));
        assert_eq!(entree("codex", "gpt-5.6-sol/xhigh"), Some(5));
        assert_eq!(entree("opencode", "openai/gpt-5.6-sol/low"), Some(5));
        assert_eq!(entree("codex", "gpt-5.1-codex-max"), Some(6));
        // Un autre suffixe peut changer le prix.
        assert_eq!(entree("claude-code", "claude-opus-5-5[fast]"), None);
        assert_eq!(entree("claude-code", "claude-opus-5-5-fast"), None);
        assert_eq!(entree("codex", "gpt-5.6-sol/priority"), None);
        assert_eq!(entree("claude-code", "claude-opus-5-5]"), None);
        assert_eq!(entree("claude-code", "[1m]"), None);
    }

    #[test]
    fn an_alias_is_the_newest_of_its_family() {
        assert_eq!(entree("claude-code", "opus"), Some(56));
        assert_eq!(entree("claude-code", "opus[1m]"), Some(56));
        // 5.10 est plus récent que 5.9.
        assert_eq!(entree("claude-code", "sonnet"), Some(510));
        assert_eq!(entree("claude-code", "haiku"), None);
        for flou in ["default", "best", "opusplan", "claude", "opus-5", ""] {
            assert_eq!(entree("claude-code", flou), None, "{flou}");
        }
        // Seul Claude Code a ces alias.
        assert_eq!(entree("copilot", "opus"), None);
        assert_eq!(entree("opencode", "anthropic/opus"), None);
        assert_eq!(entree("gemini", "auto"), None);
    }

    #[test]
    fn a_dated_name_is_the_model_itself() {
        assert_eq!(entree("claude-code", "claude-opus-5-5-20260922"), Some(55));
        assert_eq!(entree("claude-code", "claude-opus-4-5-20251101"), Some(45));
        assert_eq!(entree("claude-code", "claude-opus-5-5-2026092"), None);
        assert_eq!(entree("claude-code", "claude-opus-5-5-2026092x"), None);
        assert_eq!(entree("claude-code", "claude-opus-6-20260922"), None);
    }

    #[test]
    fn some_harnesses_name_the_provider_too() {
        for h in ["opencode", "pi"] {
            assert_eq!(entree(h, "anthropic/claude-opus-5-5"), Some(55));
            assert_eq!(entree(h, "alibaba/kimi/kimi-k3"), Some(9));
            // Sans fournisseur, on ne sait pas à qui il est acheté.
            assert_eq!(entree(h, "claude-opus-5-5"), None);
            // Un intermédiaire a ses propres prix.
            assert_eq!(entree(h, "openrouter/anthropic/claude-opus-5-5"), None);
        }
        // Le compte ChatGPT de pi : l'équivalent au prix de l'API.
        assert_eq!(entree("pi", "openai-codex/gpt-5.6-sol"), Some(5));
    }

    #[test]
    fn a_harness_that_does_not_say_who_serves_the_model_has_no_price() {
        assert_eq!(entree("qwen-code", "qwen4-max(openai)"), None);
        assert_eq!(entree("qwen-code", "qwen4-max"), None);
        for h in ["cursor", "goose", "kimi", "kilo", "devin", "inconnu"] {
            assert_eq!(entree(h, "claude-opus-5-5"), None, "{h}");
            assert_eq!(entree(h, "anthropic/claude-opus-5-5"), None, "{h}");
        }
    }

    #[test]
    fn a_local_model_is_free_and_not_unknown() {
        let t = tarifs();
        for s in LOCAL_SERVERS {
            assert_eq!(t.trouver(s.id, "qwen3.8-27b"), Some(Trouve::Local));
            let nom = format!("{}/qwen3.8-27b", s.id);
            assert_eq!(t.trouver("opencode", &nom), Some(Trouve::Local));
        }
        assert_eq!(t.trouver("pi", "ollama/hf.co/a/b"), Some(Trouve::Local));
        assert_eq!(t.trouver("opencode", "lmstudio/x"), Some(Trouve::Local));
        // Ollama relaie aussi des modèles distants.
        assert_eq!(t.trouver("ollama", "gpt-oss:120b-cloud"), None);
        assert_eq!(t.trouver("pi", "ollama/kimi-k3:cloud"), None);
        assert_eq!(t.trouver("pi", "ollama-cloud/kimi-k3"), None);
        // Sans nom, on ne sait pas.
        assert_eq!(t.trouver("ollama", ""), None);
        assert_eq!(t.trouver("claude-code", "ollama/x"), None);
    }

    #[test]
    fn the_harnesses_are_those_of_the_catalog() {
        for h in MARQUES.iter().map(|(h, _)| h).chain(AVEC_FOURNISSEUR) {
            assert!(CATALOG.iter().any(|a| a.id == *h), "{h}");
        }
    }
}
