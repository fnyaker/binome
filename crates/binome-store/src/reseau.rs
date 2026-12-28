//! Réseau des conteneurs : les trois modes (liste blanche, liste noire,
//! illimité), les listes toutes faites (`reseau-listes.json`, des données et
//! non du code) et la règle qui dit si un nom de domaine est joignable. Le
//! proxy du moteur applique cette règle à chaque connexion (voir
//! `docs/securite.md`).

use std::collections::BTreeMap;
use std::net::IpAddr;

use binome_langue::donnees::{self, ParLangue};
use binome_langue::tr;
use serde::{Deserialize, Serialize};

use crate::heritage::{Effective, Overrides};
use crate::settings::Settings;

/// Comment le réseau d'un conteneur est filtré.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NetworkMode {
    /// Seuls les domaines cochés sont joignables (le plus sûr).
    #[default]
    Allowlist,
    /// Tout est joignable sauf les domaines listés.
    Blocklist,
    /// Le réseau du PC, sans filtre (`--network host`).
    Unlimited,
}

/// L'identifiant de la liste « fournisseur du modèle du harness ».
pub const PROVIDER_LIST: &str = "fournisseur";

/// Les listes toutes faites, lues dans `reseau-listes.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    /// La liste du fournisseur, propre à chaque harness.
    pub provider: ProviderList,
    pub lists: Vec<NetworkList>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderList {
    pub id: String,
    pub name: String,
    /// Les domaines du fournisseur de chaque harness, par identifiant.
    pub harnesses: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkList {
    pub id: String,
    pub name: String,
    pub group: String,
    pub domains: Vec<String>,
}

const LISTS: &str = include_str!("reseau-listes.json");
const LISTS_EN: &str = include_str!("reseau-listes.en.json");

/// Les listes toutes faites, dans la langue de Binome.
pub fn catalog() -> &'static Catalog {
    static CATALOG: ParLangue<Catalog> = ParLangue::new(|code| {
        let mut v = serde_json::from_str(LISTS).expect("reseau-listes.json est lisible (testé)");
        if code == "en" {
            donnees::traduire(&mut v, "", &donnees::catalogue(LISTS_EN));
        }
        serde_json::from_value(v).expect("reseau-listes.json est lisible (testé)")
    });
    CATALOG.lire()
}

/// Les domaines d'une liste toute faite, pour un agent du harness `harness`.
/// Une liste inconnue n'en a aucun.
pub fn list_domains(id: &str, harness: &str) -> Vec<String> {
    let catalog = catalog();
    if id == PROVIDER_LIST {
        return catalog
            .provider
            .harnesses
            .get(harness)
            .cloned()
            .unwrap_or_default();
    }
    catalog
        .lists
        .iter()
        .find(|l| l.id == id)
        .map(|l| l.domains.clone())
        .unwrap_or_default()
}

/// Un nom d'hôte tel que le proxy le compare : en minuscules, sans point
/// final ni crochets (IPv6). `None` s'il n'en est pas un.
pub fn normalize_host(host: &str) -> Option<String> {
    let host = host.trim().to_ascii_lowercase();
    let host = host.strip_suffix('.').unwrap_or(&host);
    if let Some(inner) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        return inner
            .parse::<std::net::Ipv6Addr>()
            .is_ok()
            .then(|| inner.to_string());
    }
    let bare = host;
    if bare.parse::<IpAddr>().is_ok() {
        return Some(bare.to_string());
    }
    let labels_ok = bare.split('.').all(|label| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    });
    (bare.len() <= 253 && labels_ok).then(|| bare.to_string())
}

/// Un domaine saisi par l'humain, normalisé : `*.exemple.fr` et
/// `Exemple.FR.` deviennent `exemple.fr` (un domaine couvre toujours ses
/// sous-domaines).
pub fn normalize_domain(entry: &str) -> Result<String, String> {
    let trimmed = entry.trim();
    let bare = trimmed.strip_prefix("*.").unwrap_or(trimmed);
    Some(bare)
        .filter(|b| !b.starts_with('['))
        .and_then(normalize_host)
        .ok_or_else(|| tr!("« {trimmed} » n'est pas un nom de domaine"))
}

/// `entry` (un domaine normalisé) couvre-t-il `host` : le domaine lui-même ou
/// un de ses sous-domaines ?
pub fn covers(entry: &str, host: &str) -> bool {
    host == entry
        || host
            .strip_suffix(entry)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

/// Ce que dit la règle d'un domaine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Allowed,
    /// Liste blanche : le domaine n'est dans aucune liste cochée.
    NotListed,
    /// Liste noire : le domaine est listé.
    Blocked,
}

/// La règle réseau d'un agent : son mode et les domaines qui comptent (ceux
/// des listes cochées et les siens en liste blanche, ceux qu'il bloque en
/// liste noire).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    pub mode: NetworkMode,
    pub domains: Vec<String>,
}

impl Rules {
    /// La règle d'un agent du harness `harness`, avec ses réglages effectifs.
    pub fn of(effective: &Effective, harness: &str) -> Self {
        let domains = match effective.network {
            NetworkMode::Allowlist => effective
                .network_lists
                .iter()
                .flat_map(|id| list_domains(id, harness))
                .chain(effective.network_allow.iter().cloned())
                .collect(),
            NetworkMode::Blocklist => effective.network_block.clone(),
            NetworkMode::Unlimited => Vec::new(),
        };
        Self {
            mode: effective.network,
            domains,
        }
    }

    /// Le domaine `host` (normalisé) est-il joignable ?
    pub fn verdict(&self, host: &str) -> Verdict {
        let listed = self.domains.iter().any(|d| covers(d, host));
        match (self.mode, listed) {
            (NetworkMode::Unlimited, _) | (NetworkMode::Allowlist, true) => Verdict::Allowed,
            (NetworkMode::Blocklist, false) => Verdict::Allowed,
            (NetworkMode::Allowlist, false) => Verdict::NotListed,
            (NetworkMode::Blocklist, true) => Verdict::Blocked,
        }
    }
}

/// Normalise une liste de domaines, ou dit lequel ne va pas.
fn normalize_all(domains: &mut [String]) -> Result<(), String> {
    for d in domains.iter_mut() {
        *d = normalize_domain(d)?;
    }
    Ok(())
}

/// Vérifie que chaque liste cochée existe.
fn check_lists(lists: &[String]) -> Result<(), String> {
    let catalog = catalog();
    match lists
        .iter()
        .find(|id| *id != PROVIDER_LIST && !catalog.lists.iter().any(|l| &l.id == *id))
    {
        Some(id) => Err(tr!("liste réseau inconnue : {id}")),
        None => Ok(()),
    }
}

/// Vérifie et normalise les réglages réseau d'un projet ou d'un agent.
pub fn normalize_overrides(o: &mut Overrides) -> Result<(), String> {
    check_lists(o.network_lists.as_deref().unwrap_or_default())?;
    normalize_all(o.network_allow.as_deref_mut().unwrap_or_default())?;
    normalize_all(o.network_block.as_deref_mut().unwrap_or_default())
}

/// Vérifie et normalise les réglages réseau de l'application.
pub fn normalize_settings(s: &mut Settings) -> Result<(), String> {
    check_lists(&s.network_lists)?;
    normalize_all(&mut s.network_allow)?;
    normalize_all(&mut s.network_block)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_lists_are_translated() {
        let v = serde_json::from_str(LISTS).unwrap();
        let en = serde_json::from_str(LISTS_EN).unwrap();
        let fichier = "crates/binome-store/src/reseau-listes.en.json";
        let fautes = donnees::fautes(&v, "", &[], &en, fichier);
        assert!(fautes.is_empty(), "{}", fautes.join("\n"));
    }

    #[test]
    fn the_data_file_is_read_and_every_list_is_well_formed() {
        let c = catalog();
        assert_eq!(c.provider.id, PROVIDER_LIST);
        assert_eq!(c.provider.name, "Fournisseur du modèle du harness");
        let ids: Vec<&str> = c.lists.iter().map(|l| l.id.as_str()).collect();
        for wanted in [
            "npm",
            "pypi",
            "crates-io",
            "debian",
            "arch",
            "github",
            "gitlab",
            "hugging-face",
            "conteneurs",
        ] {
            assert!(ids.contains(&wanted), "{wanted}");
        }
        let all = c
            .lists
            .iter()
            .flat_map(|l| l.domains.iter())
            .chain(c.provider.harnesses.values().flatten());
        for d in all {
            assert_eq!(normalize_domain(d).as_deref(), Ok(d.as_str()), "{d}");
        }
        assert!(c.lists.iter().all(|l| !l.domains.is_empty()));
    }

    #[test]
    fn the_provider_list_depends_on_the_harness() {
        assert!(list_domains(PROVIDER_LIST, "claude-code").contains(&"api.anthropic.com".into()));
        assert!(list_domains(PROVIDER_LIST, "codex").contains(&"api.openai.com".into()));
        let agy = list_domains(PROVIDER_LIST, "antigravity");
        for hote in ["daily-cloudcode-pa.googleapis.com", "oauth2.googleapis.com"] {
            assert!(agy.contains(&hote.into()), "{hote}");
        }
        assert!(list_domains(PROVIDER_LIST, "inconnu").is_empty());
        assert_eq!(
            list_domains("npm", "claude-code"),
            ["registry.npmjs.org", "registry.yarnpkg.com"]
        );
        assert!(list_domains("aucune", "claude-code").is_empty());
    }

    #[test]
    fn hosts_are_lowercase_without_final_dot_or_brackets() {
        assert_eq!(
            normalize_host(" Api.GitHub.com. ").as_deref(),
            Some("api.github.com")
        );
        assert_eq!(normalize_host("[::1]").as_deref(), Some("::1"));
        assert_eq!(normalize_host("10.0.0.1").as_deref(), Some("10.0.0.1"));
        assert_eq!(normalize_host("localhost").as_deref(), Some("localhost"));
        assert_eq!(
            normalize_host("a_b.exemple.fr").as_deref(),
            Some("a_b.exemple.fr")
        );
        let long_label = "a".repeat(63);
        assert!(normalize_host(&long_label).is_some());
        assert!(normalize_host(&"a".repeat(64)).is_none());
        let long = vec!["abc"; 63].join(".");
        assert_eq!(long.len(), 251);
        assert!(normalize_host(&long).is_some());
        assert!(normalize_host(&format!("{long}.ab")).is_none());
        for bad in [
            "",
            "a..b",
            "-a.fr",
            "a-.fr",
            "exemple.fr/x",
            "a b",
            "é.fr",
            "x:80",
            "[nope]",
        ] {
            assert_eq!(normalize_host(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_domain_entry_is_normalized_or_refused() {
        assert_eq!(
            normalize_domain("*.Exemple.FR.").as_deref(),
            Ok("exemple.fr")
        );
        assert_eq!(normalize_domain("  pypi.org ").as_deref(), Ok("pypi.org"));
        assert_eq!(
            normalize_domain("192.168.1.2").as_deref(),
            Ok("192.168.1.2")
        );
        assert_eq!(
            normalize_domain(" https://x.fr ").unwrap_err(),
            "« https://x.fr » n'est pas un nom de domaine"
        );
        assert!(normalize_domain("").is_err());
        assert!(normalize_domain("[::1]").is_err());
        assert!(normalize_domain("*.").is_err());
    }

    #[test]
    fn a_domain_covers_itself_and_its_subdomains_only() {
        assert!(covers("github.com", "github.com"));
        assert!(covers("github.com", "api.github.com"));
        assert!(covers("github.com", "a.b.github.com"));
        assert!(!covers("github.com", "evilgithub.com"));
        assert!(!covers("github.com", "github.com.evil.fr"));
        assert!(!covers("api.github.com", "github.com"));
    }

    fn effective(mode: NetworkMode, lists: &[&str], allow: &[&str], block: &[&str]) -> Effective {
        let s = Settings {
            network: mode,
            network_lists: lists.iter().map(|s| s.to_string()).collect(),
            network_allow: allow.iter().map(|s| s.to_string()).collect(),
            network_block: block.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        s.effective(&Overrides::default(), None)
    }

    #[test]
    fn the_allowlist_lets_through_the_checked_lists_and_own_domains_only() {
        let e = effective(
            NetworkMode::Allowlist,
            &[PROVIDER_LIST, "npm"],
            &["exemple.fr"],
            &["pypi.org"],
        );
        let rules = Rules::of(&e, "claude-code");
        assert_eq!(rules.mode, NetworkMode::Allowlist);
        assert_eq!(rules.verdict("api.anthropic.com"), Verdict::Allowed);
        assert_eq!(rules.verdict("registry.npmjs.org"), Verdict::Allowed);
        assert_eq!(rules.verdict("www.exemple.fr"), Verdict::Allowed);
        assert_eq!(rules.verdict("api.openai.com"), Verdict::NotListed);
        // Les domaines bloqués ne comptent qu'en liste noire.
        assert_eq!(rules.verdict("pypi.org"), Verdict::NotListed);
        // Le fournisseur d'un autre harness.
        let codex = Rules::of(&e, "codex");
        assert_eq!(codex.verdict("api.openai.com"), Verdict::Allowed);
        assert_eq!(codex.verdict("api.anthropic.com"), Verdict::NotListed);
    }

    #[test]
    fn the_blocklist_lets_everything_through_but_the_listed_domains() {
        let e = effective(
            NetworkMode::Blocklist,
            &[PROVIDER_LIST],
            &["exemple.fr"],
            &["pub.fr"],
        );
        let rules = Rules::of(&e, "claude-code");
        assert_eq!(rules.domains, ["pub.fr"]);
        assert_eq!(rules.verdict("ads.pub.fr"), Verdict::Blocked);
        assert_eq!(rules.verdict("exemple.fr"), Verdict::Allowed);
        assert_eq!(rules.verdict("n-importe-quoi.org"), Verdict::Allowed);
    }

    #[test]
    fn unlimited_lets_everything_through() {
        let e = effective(NetworkMode::Unlimited, &[], &[], &["pub.fr"]);
        let rules = Rules::of(&e, "claude-code");
        assert!(rules.domains.is_empty());
        assert_eq!(rules.verdict("pub.fr"), Verdict::Allowed);
    }

    #[test]
    fn the_modes_have_their_json_names_and_the_allowlist_is_the_default() {
        assert_eq!(NetworkMode::default(), NetworkMode::Allowlist);
        for (mode, text) in [
            (NetworkMode::Allowlist, "allowlist"),
            (NetworkMode::Blocklist, "blocklist"),
            (NetworkMode::Unlimited, "unlimited"),
        ] {
            assert_eq!(serde_json::to_value(mode).unwrap(), text);
        }
    }

    #[test]
    fn network_settings_are_checked_and_normalized() {
        let mut o = Overrides {
            network_lists: Some(vec![PROVIDER_LIST.into(), "npm".into()]),
            network_allow: Some(vec!["*.Exemple.fr".into()]),
            network_block: Some(vec!["PUB.fr.".into()]),
            ..Default::default()
        };
        assert_eq!(normalize_overrides(&mut o), Ok(()));
        assert_eq!(
            o.network_allow.as_deref(),
            Some(&["exemple.fr".to_string()][..])
        );
        assert_eq!(
            o.network_block.as_deref(),
            Some(&["pub.fr".to_string()][..])
        );
        assert_eq!(normalize_overrides(&mut Overrides::default()), Ok(()));
        let mut unknown = Overrides {
            network_lists: Some(vec!["nulle-part".into()]),
            ..Default::default()
        };
        assert_eq!(
            normalize_overrides(&mut unknown).unwrap_err(),
            "liste réseau inconnue : nulle-part"
        );
        let mut bad_block = Overrides {
            network_block: Some(vec!["a b".into()]),
            ..Default::default()
        };
        assert!(normalize_overrides(&mut bad_block).is_err());
        let mut bad_allow = Overrides {
            network_allow: Some(vec!["x/y".into()]),
            ..Default::default()
        };
        assert!(normalize_overrides(&mut bad_allow).is_err());

        let mut s = Settings {
            network_allow: vec!["A.fr".into()],
            network_block: vec!["B.fr".into()],
            ..Default::default()
        };
        assert_eq!(normalize_settings(&mut s), Ok(()));
        assert_eq!(
            (s.network_allow[0].as_str(), s.network_block[0].as_str()),
            ("a.fr", "b.fr")
        );
        s.network_lists.push("nulle-part".into());
        assert!(normalize_settings(&mut s).is_err());
        let mut bad = Settings {
            network_allow: vec!["a b".into()],
            ..Default::default()
        };
        assert!(normalize_settings(&mut bad).is_err());
        let mut bad = Settings {
            network_block: vec!["a b".into()],
            ..Default::default()
        };
        assert!(normalize_settings(&mut bad).is_err());
    }
}
