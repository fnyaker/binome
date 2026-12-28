//! Lire les prix de models.dev, en entier ou réduits à ce qui sert ici.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde_json::{Map, Value, json};

/// D'où viennent les prix.
const SOURCE: &str = "https://models.dev/api.json";
/// Sa notice, à garder avec toute copie de ses données.
const LICENCE: &str = include_str!("../donnees/LICENCE-models.dev.txt");
/// Le tarif livré ; `examples/reduire.rs` le refait.
const LIVRES: &str = include_str!("../donnees/tarifs.json");

/// Les fournisseurs directs des harness du catalogue, seuls lus. Un
/// intermédiaire a ses propres prix, et un abonnement affiche des prix nuls
/// qui se liraient « gratuit ».
const DIRECTS: &[&str] = &[
    "alibaba",
    "anthropic",
    "deepseek",
    "github-copilot",
    "google",
    "minimax",
    "mistral",
    "moonshotai",
    "openai",
    "opencode",
    "xai",
    "zai",
];

/// Des prix, en millionièmes de dollar par million de jetons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tarif {
    pub entree: u64,
    pub sortie: u64,
    /// Sans prix annoncé, celui de l'entrée : relire du cache coûte moins, on
    /// ne promet donc pas trop peu.
    pub cache_lu: u64,
    /// Sans prix annoncé, celui de l'entrée aussi.
    pub cache_ecrit: u64,
}

/// Un autre tarif, quand le contexte d'un appel dépasse une taille.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palier {
    /// En jetons.
    pub au_dela: u64,
    pub tarif: Tarif,
}

/// Le prix d'un modèle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prix {
    pub base: Tarif,
    pub paliers: Vec<Palier>,
}

impl Prix {
    /// Le tarif d'un appel dont le contexte fait cette taille ; il vaut pour
    /// tous ses jetons.
    pub fn pour_contexte(&self, jetons: u64) -> &Tarif {
        self.paliers
            .iter()
            .filter(|p| jetons > p.au_dela)
            .max_by_key(|p| p.au_dela)
            .map_or(&self.base, |p| &p.tarif)
    }

    /// `None` : sans prix d'entrée et de sortie, le modèle n'a pas de prix.
    fn lire(cost: &Value) -> Option<Self> {
        // `context_over_200k` répète un palier de `tiers`, avec une taille
        // parfois fausse : il n'est pas lu.
        let paliers = cost["tiers"].as_array().into_iter().flatten();
        Some(Self {
            base: Tarif::lire(cost)?,
            paliers: paliers.filter_map(Palier::lire).collect(),
        })
    }
}

impl Palier {
    fn lire(v: &Value) -> Option<Self> {
        let au_dela = v["tier"]["size"].as_u64()?;
        let tarif = Tarif::lire(v)?;
        (v["tier"]["type"] == "context").then_some(Self { au_dela, tarif })
    }
}

impl Tarif {
    fn lire(v: &Value) -> Option<Self> {
        let prix = |cle: &str| v[cle].as_f64().and_then(en_millioniemes);
        let entree = prix("input")?;
        Some(Self {
            entree,
            sortie: prix("output")?,
            cache_lu: prix("cache_read").unwrap_or(entree),
            cache_ecrit: prix("cache_write").unwrap_or(entree),
        })
    }
}

/// Un prix en dollars ; négatif ou non fini, il est ignoré.
fn en_millioniemes(dollars: f64) -> Option<u64> {
    (dollars.is_finite() && dollars >= 0.0).then(|| (dollars * 1_000_000.0).round() as u64)
}

/// Les prix des modèles, par fournisseur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tarifs {
    /// Le jour où ils ont été pris, pour le tarif livré (`2026-12-28`).
    pub date: Option<String>,
    fournisseurs: BTreeMap<String, BTreeMap<String, Prix>>,
}

impl Tarifs {
    /// Le contenu de [`SOURCE`], ou le tarif réduit. Ce qui manque ou ne se lit
    /// pas est laissé de côté ; `None` : il n'y a là aucun prix.
    pub fn lire(json: &str) -> Option<Self> {
        let brut: Value = serde_json::from_str(json).ok()?;
        let mut fournisseurs = BTreeMap::new();
        for id in DIRECTS {
            let modeles: BTreeMap<_, _> = modeles_bruts(&brut, id)
                .filter_map(|(nom, m)| Some((nom.clone(), Prix::lire(&m["cost"])?)))
                .collect();
            if !modeles.is_empty() {
                fournisseurs.insert(id.to_string(), modeles);
            }
        }
        (!fournisseurs.is_empty()).then(|| Self {
            date: brut["date"].as_str().map(String::from),
            fournisseurs,
        })
    }

    /// Le tarif livré avec Binome.
    pub fn livres() -> &'static Self {
        static LUS: LazyLock<Tarifs> =
            LazyLock::new(|| Tarifs::lire(LIVRES).expect("un test lit le tarif livré"));
        &LUS
    }

    pub(crate) fn modeles(&self, fournisseur: &str) -> Option<&BTreeMap<String, Prix>> {
        self.fournisseurs.get(fournisseur)
    }
}

/// Les modèles d'un fournisseur ; le tarif réduit les range sous
/// `fournisseurs`.
fn modeles_bruts<'a>(brut: &'a Value, id: &str) -> impl Iterator<Item = (&'a String, &'a Value)> {
    let racine = brut.get("fournisseurs").unwrap_or(brut);
    racine[id]["models"].as_object().into_iter().flatten()
}

/// Réduit le contenu de [`SOURCE`], pris ce jour-là, à ce que lit
/// [`Tarifs::lire`] : même forme, un modèle par ligne. `None` : aucun prix.
pub fn reduire(json: &str, date: &str) -> Option<String> {
    let lus = Tarifs::lire(json)?;
    let brut: Value = serde_json::from_str(json).ok()?;
    let garder = |v: &Value, cles: &[&str]| -> Map<String, Value> {
        cles.iter()
            .filter_map(|c| Some((c.to_string(), v.get(c)?.clone())))
            .collect()
    };
    let prix = ["input", "output", "cache_read", "cache_write"];
    let fournisseurs: Vec<String> = lus
        .fournisseurs
        .iter()
        .map(|(id, modeles)| {
            let lignes: Vec<String> = modeles_bruts(&brut, id)
                .filter(|(nom, _)| modeles.contains_key(*nom))
                .map(|(nom, m)| {
                    let mut cost = garder(&m["cost"], &prix);
                    if let Some(paliers) = m["cost"]["tiers"].as_array() {
                        let cles = [&prix[..], &["tier"]].concat();
                        let paliers: Vec<_> = paliers.iter().map(|p| garder(p, &cles)).collect();
                        cost.insert("tiers".into(), json!(paliers));
                    }
                    format!("{}:{}", json!(nom), json!({ "cost": cost }))
                })
                .collect();
            format!(
                "{}:{{\"models\":{{\n{}\n}}}}",
                json!(id),
                lignes.join(",\n")
            )
        })
        .collect();
    Some(format!(
        "{{\"source\":{},\n\"date\":{},\n\"licence\":{},\n\"fournisseurs\":{{\n{}\n}}}}\n",
        json!(SOURCE),
        json!(date),
        json!(LICENCE),
        fournisseurs.join(",\n")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Trouve;

    const M: u64 = 1_000_000;

    fn un(cost: &str) -> Option<Prix> {
        let json = format!(
            r#"{{ "openai": {{ "models": {{
                "temoin": {{ "cost": {{ "input": 1, "output": 1 }} }},
                "x": {{ "cost": {cost} }} }} }} }}"#
        );
        match Tarifs::lire(&json).unwrap().trouver("codex", "x")? {
            Trouve::Api(prix) => Some(prix.clone()),
            Trouve::Local => unreachable!(),
        }
    }

    fn t(entree: u64, sortie: u64, cache_lu: u64, cache_ecrit: u64) -> Tarif {
        Tarif {
            entree,
            sortie,
            cache_lu,
            cache_ecrit,
        }
    }

    #[test]
    fn prices_are_read_in_millionths_of_a_dollar() {
        let prix = un(r#"{ "input": 2, "output": 10.5, "cache_read": 0.0028,
            "cache_write": 2.5, "reasoning": 3, "neuf": {} }"#)
        .unwrap();
        assert_eq!(prix.base, t(2 * M, 10_500_000, 2_800, 2_500_000));
        assert_eq!(prix.paliers, []);
        // 2,3 s'écrit mal en binaire : arrondi, jamais tronqué.
        assert_eq!(
            un(r#"{ "input": 2.3, "output": 1.1 }"#)
                .unwrap()
                .base
                .entree,
            2_300_000
        );
    }

    #[test]
    fn a_missing_cache_price_is_the_one_of_the_input() {
        let prix = un(r#"{ "input": 2, "output": 10 }"#).unwrap();
        assert_eq!(prix.base, t(2 * M, 10 * M, 2 * M, 2 * M));
        // Impossible : ignoré, comme s'il manquait.
        let prix = un(r#"{ "input": 2, "output": 10, "cache_read": -1, "cache_write": "x" }"#);
        assert_eq!(prix.unwrap().base, t(2 * M, 10 * M, 2 * M, 2 * M));
        let gratuit = un(r#"{ "input": 2, "output": 0, "cache_read": 0 }"#).unwrap();
        assert_eq!(gratuit.base, t(2 * M, 0, 0, 2 * M));
    }

    #[test]
    fn a_model_without_a_usable_price_is_left_out() {
        for cost in [
            r#"{ "input": 2 }"#,
            r#"{ "output": 2 }"#,
            r#"{ "input": -2, "output": 2 }"#,
            r#"{ "input": 2, "output": null }"#,
            "null",
            "[]",
        ] {
            assert_eq!(un(cost), None, "{cost}");
        }
        let v = |n: f64| en_millioniemes(n);
        assert_eq!((v(0.0), v(-0.1)), (Some(0), None));
        assert_eq!((v(f64::INFINITY), v(f64::NAN)), (None, None));
    }

    #[test]
    fn a_price_can_grow_with_the_context() {
        let prix = un(r#"{ "input": 1, "output": 2, "tiers": [
            { "input": 5, "output": 6, "tier": { "type": "context", "size": 256000 } },
            { "input": 3, "output": 4, "cache_read": 1, "tier": { "type": "context", "size": 32000 } },
            { "input": 9, "output": 9, "tier": { "type": "autre", "size": 1 } },
            { "input": 9, "output": 9, "tier": { "type": "context" } },
            { "input": 9, "tier": { "type": "context", "size": 1 } }
        ] }"#)
        .unwrap();
        assert_eq!(prix.paliers.len(), 2);
        let entree = |contexte| prix.pour_contexte(contexte).entree / M;
        assert_eq!([0, 32_000, 32_001].map(entree), [1, 1, 3]);
        assert_eq!([256_000, 256_001].map(entree), [3, 5]);
        assert_eq!(*prix.pour_contexte(40_000), t(3 * M, 4 * M, M, 3 * M));
    }

    #[test]
    fn what_cannot_be_read_does_not_hide_the_rest() {
        let json = r#"{ "nouveau": 3, "anthropic": { "models": [] }, "google": {},
            "openai": { "neuf": 1, "models": { "a": 3, "b": {}, "x": { "cost": { "input": 1, "output": 1 } } } } }"#;
        let lus = Tarifs::lire(json).unwrap();
        assert!(lus.trouver("codex", "x").is_some());
        assert!(lus.trouver("codex", "b").is_none());
        for vide in [
            "",
            "pas du JSON",
            "[]",
            "{}",
            r#"{ "openai": { "models": {} } }"#,
        ] {
            assert_eq!(Tarifs::lire(vide), None, "{vide}");
        }
        // Un abonnement affiche des prix nuls : il n'est pas lu.
        let plan = r#"{ "zai-coding-plan": { "models": { "x": { "cost": { "input": 0, "output": 0 } } } } }"#;
        assert_eq!(Tarifs::lire(plan), None);
    }

    #[test]
    fn a_reduced_list_gives_the_same_prices() {
        let json = r#"{
            "openrouter": { "models": { "x": { "cost": { "input": 1, "output": 1 } } } },
            "openai": { "name": "OpenAI", "models": {
                "sans-prix": { "name": "S" },
                "x": { "name": "X", "cost": { "input": 1, "output": 2, "cache_read": 0.1,
                    "input_audio": 4, "context_over_200k": { "input": 3 },
                    "tiers": [{ "input": 3, "output": 4, "tier": { "type": "context", "size": 9 } }] } },
                "y": { "cost": { "input": 1, "output": 2, "cache_write": 5 } } } },
            "xai": { "models": { "z": { "cost": { "input": 1, "output": 2 } } } } }"#;
        let reduit = reduire(json, "2026-01-02").unwrap();
        let lignes: Vec<_> = reduit.lines().collect();
        assert_eq!(
            lignes[4..],
            [
                r#""openai":{"models":{"#,
                r#""x":{"cost":{"cache_read":0.1,"input":1,"output":2,"tiers":[{"input":3,"output":4,"tier":{"size":9,"type":"context"}}]}},"#,
                r#""y":{"cost":{"cache_write":5,"input":1,"output":2}}"#,
                "}},",
                r#""xai":{"models":{"#,
                r#""z":{"cost":{"input":1,"output":2}}"#,
                "}}",
                "}}",
            ]
        );
        let lus = Tarifs::lire(&reduit).unwrap();
        assert_eq!(lus.date.as_deref(), Some("2026-01-02"));
        let direct = Tarifs::lire(json).unwrap();
        assert_eq!(direct.date, None);
        assert_eq!(Tarifs { date: None, ..lus }, direct);
        assert_eq!(reduire("{}", "2026-01-02"), None);
        assert_eq!(reduire("non", "2026-01-02"), None);
    }

    #[test]
    fn the_shipped_prices_are_small_dated_and_credited() {
        assert!(LIVRES.len() < 100_000, "{} octets", LIVRES.len());
        let brut: Value = serde_json::from_str(LIVRES).unwrap();
        assert_eq!(brut["source"], SOURCE);
        let licence = brut["licence"].as_str().unwrap();
        assert!(licence.starts_with("MIT License"));
        assert!(licence.contains("Copyright (c) 2025 models.dev"));
        assert!(licence.contains("shall be included in all"));
        let livres = Tarifs::livres();
        let date = livres.date.as_deref().unwrap();
        assert_eq!(date.len(), 10);
        // Fabriqué par l'exemple, pas à la main.
        assert_eq!(reduire(LIVRES, date).as_deref(), Some(LIVRES));
        for f in DIRECTS {
            assert!(livres.modeles(f).is_some_and(|m| !m.is_empty()), "{f}");
        }
        for alias in ["opus", "sonnet", "haiku", "fable"] {
            assert!(livres.trouver("claude-code", alias).is_some(), "{alias}");
        }
    }
}
