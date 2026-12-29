//! Coffre de secrets : les noms sont dans les réglages, les valeurs dans le
//! trousseau du système (Secret Service). Un secret devient une variable
//! d'environnement du conteneur de l'agent ; il n'entre jamais dans son
//! contexte, et toute valeur qui apparaîtrait dans le fil ou un journal est
//! masquée (voir `docs/securite.md`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use std::io::Read;

use binome_langue::tr;
use memchr::memmem;
use serde::{Deserialize, Serialize};

/// Un secret déclaré : son nom (celui de la variable d'environnement) et,
/// pour un secret de projet, les agents qui le reçoivent (absent : tous).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretRef {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents: Option<Vec<String>>,
}

/// Une valeur plus courte ne pourrait pas être masquée sans abîmer le texte.
pub const MIN_SECRET_LEN: usize = 4;

/// Les variables que Binome règle lui-même dans le conteneur.
const RESERVED: [&str; 6] = [
    "PATH",
    "HOME",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "NODE_USE_ENV_PROXY",
];

/// Vérifie le nom d'un secret : un nom de variable d'environnement, qui
/// n'est pas réglé par Binome.
pub fn validate_name(name: &str) -> Result<(), String> {
    let mut chars = name.chars();
    let first_ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    if !first_ok || name.len() > 128 || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(tr!(
            "« {name} » n'est pas un nom de variable (lettres, chiffres et _, sans chiffre au début)"
        ));
    }
    let upper = name.to_ascii_uppercase();
    if RESERVED.contains(&upper.as_str()) || upper.starts_with("BINOME_") {
        return Err(tr!("la variable {name} est réglée par Binome"));
    }
    Ok(())
}

/// Vérifie la valeur d'un secret.
pub fn validate_value(value: &str) -> Result<(), String> {
    if value.chars().count() < MIN_SECRET_LEN {
        return Err(tr!(
            "un secret fait au moins {MIN_SECRET_LEN} caractères : plus court, il ne pourrait pas être masqué"
        ));
    }
    if value.contains('\0') {
        return Err(tr!("un secret ne peut pas contenir le caractère nul").into());
    }
    Ok(())
}

/// Vérifie une liste de secrets : noms valides et uniques ; ceux de
/// l'application (`app`) vont à tous les agents.
pub fn validate_secrets(list: &[SecretRef], app: bool) -> Result<(), String> {
    for (i, s) in list.iter().enumerate() {
        validate_name(&s.name)?;
        if list[..i].iter().any(|o| o.name == s.name) {
            return Err(tr!("deux secrets s'appellent {}", s.name));
        }
        if app && s.agents.is_some() {
            return Err(tr!("un secret de l'application va à tous les agents").into());
        }
    }
    Ok(())
}

/// La clé d'un secret dans le trousseau : `application/<nom>` ou
/// `projet/<id>/<nom>`.
pub fn key(project: Option<&str>, name: &str) -> String {
    match project {
        None => format!("application/{name}"),
        Some(id) => format!("projet/{id}/{name}"),
    }
}

/// Où trouver la valeur d'un secret : les clés à essayer dans l'ordre (celle
/// du projet, puis celle de l'application pour un secret du même nom).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub name: String,
    pub keys: Vec<String>,
}

/// Les secrets d'un projet (tous, ou ceux que reçoit l'agent `agent`), triés
/// par nom. Un secret du projet remplace celui de l'application du même nom ;
/// sans valeur propre, il reprend la sienne.
pub fn sources(
    app: &[SecretRef],
    project: &[SecretRef],
    project_id: &str,
    agent: Option<&str>,
) -> Vec<Source> {
    let mut out: Vec<Source> = app
        .iter()
        .filter(|a| !project.iter().any(|p| p.name == a.name))
        .map(|a| Source {
            name: a.name.clone(),
            keys: vec![key(None, &a.name)],
        })
        .collect();
    for p in project {
        let receives = match (agent, &p.agents) {
            (Some(id), Some(list)) => list.iter().any(|a| a == id),
            _ => true,
        };
        if !receives {
            continue;
        }
        let mut keys = vec![key(Some(project_id), &p.name)];
        if app.iter().any(|a| a.name == p.name) {
            keys.push(key(None, &p.name));
        }
        out.push(Source {
            name: p.name.clone(),
            keys,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Le trousseau où sont rangées les valeurs.
pub trait Trousseau: Send + Sync {
    fn read(&self, key: &str) -> Result<Option<String>, String>;
    fn write(&self, key: &str, value: &str) -> Result<(), String>;
    /// Retirer une clé absente n'est pas une erreur.
    fn remove(&self, key: &str) -> Result<(), String>;
}

/// Les valeurs des secrets `sources` : la première clé qui en a une. Un
/// secret sans valeur est ignoré.
pub fn resolve(vault: &dyn Trousseau, sources: &[Source]) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for s in sources {
        for k in &s.keys {
            if let Some(value) = vault.read(k)? {
                out.push((s.name.clone(), value));
                break;
            }
        }
    }
    Ok(out)
}

/// Un trousseau en mémoire : pour les tests, et pour `BINOME_TROUSSEAU=memoire`
/// (les valeurs disparaissent à l'arrêt du moteur).
#[derive(Default)]
pub struct TrousseauMemoire {
    values: Mutex<HashMap<String, String>>,
}

impl Trousseau for TrousseauMemoire {
    fn read(&self, key: &str) -> Result<Option<String>, String> {
        Ok(self.values.lock().unwrap().get(key).cloned())
    }

    fn write(&self, key: &str, value: &str) -> Result<(), String> {
        self.values
            .lock()
            .unwrap()
            .insert(key.to_string(), value.to_string());
        Ok(())
    }

    fn remove(&self, key: &str) -> Result<(), String> {
        self.values.lock().unwrap().remove(key);
        Ok(())
    }
}

/// Le service sous lequel Binome range ses secrets.
const SERVICE: &str = "binome";

/// Le trousseau du système, par Secret Service (GNOME Keyring, KWallet,
/// KeePassXC…). S'il est injoignable, chaque opération le dit clairement : il
/// n'y a pas de repli en clair.
#[derive(Default)]
pub struct TrousseauSysteme {
    store: Mutex<Option<Arc<keyring_core::CredentialStore>>>,
}

#[mutants::skip] // demande un vrai Secret Service : remplacé par `TrousseauMemoire` dans les tests
fn unreachable(e: impl std::fmt::Display) -> String {
    tr!(
        "Le trousseau du système (Secret Service) est injoignable : {e}. Installe et déverrouille GNOME Keyring, KWallet ou KeePassXC pour ranger des secrets."
    )
}

impl TrousseauSysteme {
    #[mutants::skip] // demande un vrai Secret Service
    fn entry(&self, key: &str) -> Result<keyring_core::Entry, String> {
        let mut store = self.store.lock().unwrap();
        if store.is_none() {
            let created: Arc<keyring_core::CredentialStore> =
                zbus_secret_service_keyring_store::Store::new().map_err(unreachable)?;
            *store = Some(created);
        }
        keyring_core::Entry::new_in_store(store.as_ref().unwrap(), SERVICE, key)
            .map_err(unreachable)
    }
}

impl Trousseau for TrousseauSysteme {
    #[mutants::skip] // demande un vrai Secret Service
    fn read(&self, key: &str) -> Result<Option<String>, String> {
        match self.entry(key)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(e) => Err(unreachable(e)),
        }
    }

    #[mutants::skip] // demande un vrai Secret Service
    fn write(&self, key: &str, value: &str) -> Result<(), String> {
        self.entry(key)?.set_password(value).map_err(unreachable)
    }

    #[mutants::skip] // demande un vrai Secret Service
    fn remove(&self, key: &str) -> Result<(), String> {
        match self.entry(key)?.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(e) => Err(unreachable(e)),
        }
    }
}

/// Un fichier se lit par morceaux de cette taille.
const MORCEAU: u64 = 1 << 20;

/// Masque les valeurs de secrets dans un texte : chacune devient
/// `[secret <NOM>]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Masque {
    /// `(nom, valeur)`, la plus longue valeur d'abord.
    secrets: Vec<(String, String)>,
}

impl Masque {
    pub fn new(mut secrets: Vec<(String, String)>) -> Self {
        secrets.retain(|(_, v)| v.chars().count() >= MIN_SECRET_LEN);
        secrets.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));
        Self { secrets }
    }

    /// Ce qu'il cache.
    pub fn valeurs(&self) -> Vec<String> {
        self.secrets.iter().map(|(_, v)| v.clone()).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.secrets.is_empty()
    }

    /// Le texte, chaque valeur de secret remplacée.
    pub fn mask(&self, text: &str) -> String {
        let mut out = text.to_string();
        for (name, value) in &self.secrets {
            if out.contains(value.as_str()) {
                out = out.replace(value.as_str(), &format!("[secret {name}]"));
            }
        }
        out
    }

    /// Une valeur de secret est-elle dans ce fichier de `taille` octets ?
    pub fn dans(&self, mut source: impl Read, taille: u64) -> std::io::Result<bool> {
        // La plus longue d'abord (voir `new`).
        let garde = self.secrets.first().map_or(0, |(_, v)| v.len());
        let mut fenetre = Vec::new();
        let mut trouve = false;
        // Un tour par morceau : un fichier qui grossit ne fait pas tourner sans fin.
        for _ in 0..taille.div_ceil(MORCEAU) {
            // La fin du morceau d'avant reste : un secret peut être à cheval.
            fenetre.drain(..fenetre.len().saturating_sub(garde));
            source.by_ref().take(MORCEAU).read_to_end(&mut fenetre)?;
            let mut secrets = self.secrets.iter();
            trouve |= secrets.any(|(_, v)| memmem::find(&fenetre, v.as_bytes()).is_some());
        }
        Ok(trouve)
    }

    /// Pour un texte qui s'écrit au fil de l'eau : la partie qu'on peut déjà
    /// montrer, masquée. La fin qui pourrait être le début d'un secret est
    /// retenue jusqu'au morceau suivant ; ce qui a été montré ne change plus.
    pub fn streamed(&self, raw: &str) -> String {
        let held = self
            .secrets
            .iter()
            .flat_map(|(_, value)| {
                // `raw` finit par `value[..k]` : `raw.len() - k` est une
                // frontière de caractère.
                (1..value.len())
                    .filter(move |&k| value.is_char_boundary(k) && raw.ends_with(&value[..k]))
            })
            .max()
            .unwrap_or(0);
        self.mask(&raw[..raw.len() - held])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_is_found_in_a_file_even_across_two_reads() {
        let m = Masque::new(vec![
            ("A".into(), "secret-long-1".into()),
            ("B".into(), "autre-secret".into()),
        ]);
        let dans = |v: &[u8]| m.dans(v, v.len() as u64).unwrap();
        assert!(dans(b"x secret-long-1 y"));
        assert!(dans(b"autre-secret"));
        assert!(!dans(b"secret-long-2"));
        assert!(!dans(b""));
        for avant in [(1 << 20) - 1, (1 << 20) - 12, 1 << 20, (2 << 20) - 5] {
            let mut gros = vec![b'x'; avant];
            gros.extend(b"secret-long-1");
            gros.extend(vec![b'y'; 1 << 20]);
            assert!(dans(&gros), "{avant}");
        }
        assert!(!Masque::default().dans(&b"tout"[..], 4).unwrap());
    }

    #[test]
    fn a_secret_is_named_like_an_environment_variable() {
        for ok in ["GITHUB_TOKEN", "_x", "a1", "Cle_2"] {
            assert_eq!(validate_name(ok), Ok(()), "{ok}");
        }
        assert!(validate_name(&"A".repeat(128)).is_ok());
        assert!(validate_name(&"A".repeat(129)).is_err());
        for bad in ["", "1A", "A-B", "A B", "é", "A=B"] {
            assert_eq!(
                validate_name(bad).unwrap_err(),
                format!(
                    "« {bad} » n'est pas un nom de variable (lettres, chiffres et _, sans chiffre au début)"
                )
            );
        }
        for reserved in [
            "PATH",
            "home",
            "HTTPS_PROXY",
            "no_proxy",
            "BINOME_RELAIS",
            "binome_x",
            "NODE_USE_ENV_PROXY",
            "HTTP_PROXY",
        ] {
            assert_eq!(
                validate_name(reserved).unwrap_err(),
                format!("la variable {reserved} est réglée par Binome")
            );
        }
    }

    #[test]
    fn a_secret_value_is_long_enough_to_be_masked() {
        assert_eq!(validate_value("abcd"), Ok(()));
        assert_eq!(validate_value("éèàù"), Ok(()));
        assert_eq!(
            validate_value("abc").unwrap_err(),
            "un secret fait au moins 4 caractères : plus court, il ne pourrait pas être masqué"
        );
        assert!(validate_value("ab\0cd").is_err());
    }

    fn secret(name: &str, agents: Option<&[&str]>) -> SecretRef {
        SecretRef {
            name: name.into(),
            agents: agents.map(|a| a.iter().map(|s| s.to_string()).collect()),
        }
    }

    #[test]
    fn secret_lists_are_checked() {
        assert_eq!(validate_secrets(&[], true), Ok(()));
        assert_eq!(
            validate_secrets(&[secret("A", None), secret("B", Some(&["a1"]))], false),
            Ok(())
        );
        assert_eq!(
            validate_secrets(&[secret("A", None), secret("A", None)], false).unwrap_err(),
            "deux secrets s'appellent A"
        );
        assert_eq!(
            validate_secrets(&[secret("A", Some(&[]))], true).unwrap_err(),
            "un secret de l'application va à tous les agents"
        );
        assert!(validate_secrets(&[secret("1", None)], false).is_err());
        let json = serde_json::to_value(secret("A", None)).unwrap();
        assert_eq!(json, serde_json::json!({ "name": "A" }));
    }

    #[test]
    fn keys_name_the_level() {
        assert_eq!(key(None, "TOKEN"), "application/TOKEN");
        assert_eq!(key(Some("p1"), "TOKEN"), "projet/p1/TOKEN");
    }

    #[test]
    fn the_project_replaces_the_application_and_chooses_its_agents() {
        let app = [secret("COMMUN", None), secret("PARTAGE", None)];
        let project = [
            secret("PARTAGE", Some(&["a1"])),
            secret("PROPRE", None),
            secret("AUTRE", Some(&["a2"])),
        ];
        let names = |list: Vec<Source>| list.into_iter().map(|s| s.name).collect::<Vec<_>>();
        assert_eq!(
            names(sources(&app, &project, "p", Some("a1"))),
            ["COMMUN", "PARTAGE", "PROPRE"]
        );
        assert_eq!(
            names(sources(&app, &project, "p", Some("a2"))),
            ["AUTRE", "COMMUN", "PROPRE"]
        );
        // Tous les secrets du projet, pour les masquer.
        let all = sources(&app, &project, "p", None);
        assert_eq!(names(all.clone()), ["AUTRE", "COMMUN", "PARTAGE", "PROPRE"]);
        assert_eq!(all[1].keys, ["application/COMMUN"]);
        assert_eq!(all[2].keys, ["projet/p/PARTAGE", "application/PARTAGE"]);
        assert_eq!(all[3].keys, ["projet/p/PROPRE"]);
    }

    #[test]
    fn values_come_from_the_first_key_that_has_one() {
        let vault = TrousseauMemoire::default();
        vault.write("application/A", "valeur-app").unwrap();
        vault.write("projet/p/A", "valeur-projet").unwrap();
        vault.write("application/B", "valeur-b").unwrap();
        let s = |name: &str, keys: &[&str]| Source {
            name: name.into(),
            keys: keys.iter().map(|k| k.to_string()).collect(),
        };
        let found = resolve(
            &vault,
            &[
                s("A", &["projet/p/A", "application/A"]),
                s("B", &["projet/p/B", "application/B"]),
                s("C", &["projet/p/C"]),
            ],
        )
        .unwrap();
        assert_eq!(
            found,
            [
                ("A".to_string(), "valeur-projet".to_string()),
                ("B".to_string(), "valeur-b".to_string())
            ]
        );
        vault.remove("projet/p/A").unwrap();
        vault.remove("absente").unwrap();
        assert_eq!(vault.read("projet/p/A"), Ok(None));
    }

    fn masque() -> Masque {
        Masque::new(vec![
            ("COURT".into(), "abc".into()),
            ("JETON".into(), "sk-12345".into()),
            ("LONG".into(), "sk-123456789".into()),
        ])
    }

    #[test]
    fn every_secret_value_is_masked_the_longest_first() {
        let m = masque();
        assert!(!m.is_empty());
        assert_eq!(m.valeurs(), ["sk-123456789", "sk-12345"]);
        assert!(Masque::default().is_empty());
        assert!(Masque::new(vec![("X".into(), "abc".into())]).is_empty());
        assert_eq!(
            m.mask("a sk-123456789 b sk-12345 c sk-12345"),
            "a [secret LONG] b [secret JETON] c [secret JETON]"
        );
        // Trop court pour être masqué sans abîmer le texte.
        assert_eq!(m.mask("abc"), "abc");
        assert_eq!(m.mask("rien"), "rien");
        let tie = Masque::new(vec![
            ("B".into(), "zzzz".into()),
            ("A".into(), "yyyy".into()),
        ]);
        assert_eq!(tie.mask("yyyy zzzz"), "[secret A] [secret B]");
    }

    #[test]
    fn a_streamed_text_holds_back_what_could_start_a_secret() {
        let m = masque();
        assert_eq!(m.streamed("voici sk-12"), "voici ");
        assert_eq!(m.streamed("voici sk-12345"), "voici ");
        assert_eq!(m.streamed("voici sk-12345 "), "voici [secret JETON] ");
        assert_eq!(m.streamed("voici s"), "voici ");
        assert_eq!(m.streamed("voici x"), "voici x");
        assert_eq!(m.streamed("sk-123456789"), "[secret LONG]");
        assert_eq!(m.streamed(""), "");
        assert_eq!(m.streamed("éésk"), "éé");
        // Un caractère de plusieurs octets n'est jamais coupé.
        let accent = Masque::new(vec![("E".into(), "éèàù".into())]);
        assert_eq!(accent.streamed("aé"), "a");
        assert_eq!(accent.streamed("aéè"), "a");
        assert_eq!(accent.streamed("éèàù!"), "[secret E]!");
        assert_eq!(accent.streamed("ù"), "ù");
        assert_eq!(Masque::default().streamed("tel quel"), "tel quel");
    }
}
