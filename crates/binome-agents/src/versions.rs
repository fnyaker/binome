//! Les versions npm des harness (voir `docs/entretien.md` § 2) : chacune est
//! épinglée ici, et l'humain peut passer à une autre. Rien ne suit tout seul la
//! dernière publiée.
//!
//! Une version finit dans un `Containerfile` et sur une ligne de commande :
//! [`Version::lire`] n'accepte que des chiffres, des points et une étiquette.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::catalog::CATALOG;

/// Les versions choisies par l'humain, par paquet ; vide : celles d'origine.
pub type Choisies = BTreeMap<String, String>;

/// Les versions avec lesquelles cette version de Binome a été écrite.
pub const ORIGINE: &[(&str, &str)] = &[
    ("@agentclientprotocol/claude-agent-acp", "0.120.1"),
    ("@agentclientprotocol/codex-acp", "2.18.0"),
    ("@anthropic-ai/claude-code", "2.1.358"),
    ("@earendil-works/pi-coding-agent", "1.12.0"),
    ("@google/gemini-cli", "0.74.1"),
    ("@openai/codex", "0.180.0"),
    ("@qwen-code/qwen-code", "0.32.0"),
    ("opencode-ai", "1.19.6"),
    ("pi-acp", "0.0.36"),
];

/// `1.2.3` ou `1.2.3-beta.1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    nombres: [u64; 3],
    etiquette: Option<String>,
}

impl Version {
    pub fn lire(texte: &str) -> Option<Version> {
        let (nombres, etiquette) = match texte.split_once('-') {
            Some((n, e)) => (n, Some(e)),
            None => (texte, None),
        };
        let permis = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-');
        if etiquette.is_some_and(|e| e.is_empty() || e.len() > 40 || !e.chars().all(permis)) {
            return None;
        }
        let mut morceaux = nombres.split('.').map(|n| {
            let chiffres = n.len() <= 9 && n.chars().all(|c| c.is_ascii_digit());
            // Vide, il ne se lit pas comme un nombre.
            chiffres.then(|| n.parse().ok()).flatten()
        });
        let nombres = [morceaux.next()??, morceaux.next()??, morceaux.next()??];
        morceaux.next().is_none().then_some(Version {
            nombres,
            etiquette: etiquette.map(String::from),
        })
    }

    /// La première version d'un texte libre (`2.1.340 (Claude Code)`).
    pub fn trouver(texte: &str) -> Option<Version> {
        let mots = texte.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ','));
        mots.into_iter()
            .find_map(|m| Version::lire(m.strip_prefix('v').unwrap_or(m)))
    }

    pub fn finale(&self) -> bool {
        self.etiquette.is_none()
    }

    /// Une version finale suit ses essais (`1.0.0-beta` avant `1.0.0`).
    pub fn plus_recente_que(&self, autre: &Version) -> bool {
        let rang = |v: &Version| (v.nombres, v.finale());
        match rang(self).cmp(&rang(autre)) {
            Ordering::Greater => true,
            Ordering::Less => false,
            Ordering::Equal => self.etiquette > autre.etiquette,
        }
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [a, b, c] = self.nombres;
        write!(f, "{a}.{b}.{c}")?;
        match &self.etiquette {
            Some(e) => write!(f, "-{e}"),
            None => Ok(()),
        }
    }
}

/// La version d'origine d'un paquet du catalogue.
pub fn origine(paquet: &str) -> Option<&'static str> {
    ORIGINE.iter().find(|(p, _)| *p == paquet).map(|(_, v)| *v)
}

/// La version à installer : celle de l'humain, sinon celle d'origine. Un choix
/// illisible ne compte pas.
pub fn version_de(paquet: &str, choisies: &Choisies) -> String {
    let choisie = choisies.get(paquet).and_then(|v| Version::lire(v));
    match (choisie, origine(paquet)) {
        (Some(v), _) => v.to_string(),
        (None, Some(v)) => v.into(),
        // Aucun paquet du catalogue n'en est là (un test le vérifie).
        (None, None) => "latest".into(),
    }
}

/// `paquet@version`, tel que npm et npx le prennent.
pub fn exact(paquet: &str, choisies: &Choisies) -> String {
    format!("{paquet}@{}", version_de(paquet, choisies))
}

/// Tous les paquets npm que Binome installe ou lance, pour tous les harness.
pub fn paquets() -> Vec<&'static str> {
    let mut l: Vec<_> = CATALOG
        .iter()
        .filter_map(|a| a.container)
        .flat_map(|r| r.packages.iter().copied())
        .collect();
    l.sort_unstable();
    l.dedup();
    l
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Launch;

    #[test]
    fn only_a_plain_version_is_read() {
        for bon in [
            "1.2.3",
            "0.0.36",
            "123456789.0.1",
            "1.2.3-beta.1",
            "1.0.0-rc-2",
        ] {
            assert_eq!(Version::lire(bon).unwrap().to_string(), bon);
        }
        let long = format!("1.2.3-{}", "a".repeat(41));
        for mauvais in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "1..3",
            "v1.2.3",
            "1.2.x",
            "+1.2.3",
            "1234567890.0.0",
            "1.2.3-",
            "1.2.3 && rm",
            "1.2.3-a b",
            "1.2.3-a;b",
            "latest",
            "1.2.3\nRUN x",
            &long,
        ] {
            assert_eq!(Version::lire(mauvais), None, "{mauvais:?}");
        }
        assert!(Version::lire(&long[..46]).is_some());
    }

    #[test]
    fn versions_are_ordered_like_npm_orders_them() {
        let v = |t: &str| Version::lire(t).unwrap();
        for (recente, ancienne) in [
            ("1.2.4", "1.2.3"),
            ("1.10.0", "1.9.9"),
            ("2.0.0", "1.99.99"),
            ("1.0.0", "1.0.0-beta"),
            ("1.0.0-beta.2", "1.0.0-beta.1"),
            ("1.0.1-beta", "1.0.0"),
        ] {
            assert!(v(recente).plus_recente_que(&v(ancienne)), "{recente}");
            assert!(!v(ancienne).plus_recente_que(&v(recente)), "{ancienne}");
        }
        assert!(!v("1.0.0").plus_recente_que(&v("1.0.0")));
        assert!(v("1.0.0").finale() && !v("1.0.0-a").finale());
    }

    #[test]
    fn a_version_is_found_in_what_a_command_says() {
        let dite = |t: &str| Version::trouver(t).map(|v| v.to_string());
        assert_eq!(dite("2.1.340 (Claude Code)").unwrap(), "2.1.340");
        assert_eq!(dite("codex-cli 0.180.0").unwrap(), "0.180.0");
        assert_eq!(dite("opencode (v1.19.6), x").unwrap(), "1.19.6");
        assert_eq!(dite("inconnue"), None);
    }

    #[test]
    fn every_package_of_the_catalogue_is_pinned() {
        let tous = paquets();
        for a in CATALOG {
            if let Launch::Npx { package, .. } = a.launch {
                assert!(tous.contains(&package), "{package}");
            }
        }
        let origines: Vec<_> = ORIGINE.iter().map(|(p, _)| *p).collect();
        assert_eq!(tous, origines, "rangés, et chacun épinglé une fois");
        for (p, v) in ORIGINE {
            assert!(Version::lire(v).unwrap().finale(), "{p}");
        }
    }

    #[test]
    fn the_choice_of_the_human_wins_when_it_can_be_read() {
        let choix = |v: &str| Choisies::from([("pi-acp".to_string(), v.to_string())]);
        assert_eq!(exact("pi-acp", &Choisies::new()), "pi-acp@0.0.36");
        assert_eq!(exact("pi-acp", &choix("0.0.40")), "pi-acp@0.0.40");
        assert_eq!(exact("pi-acp", &choix("latest")), "pi-acp@0.0.36");
        assert_eq!(exact("opencode-ai", &choix("0.0.40")), "opencode-ai@1.19.6");
        assert_eq!(origine("inconnu"), None);
        assert_eq!(exact("inconnu", &Choisies::new()), "inconnu@latest");
    }
}
