//! Les recettes d'un projet (voir `docs/apercu.md`) : un fichier versionné
//! avec le projet nomme ses commandes (`construire`, `tester`, `montrer`…).
//! Ici, seulement le calcul : lire le fichier, le proposer d'après le projet,
//! résumer une sortie. Lancer est le travail du serveur.

pub mod proposer;
pub mod resume;

use std::collections::BTreeMap;

use binome_langue::tr;
use serde::{Deserialize, Serialize};

use crate::fichiers::{Chemin, Motif};

/// Le fichier des recettes, dans le dossier de travail du projet.
pub const FICHIER: &str = ".binome/recettes.json";
/// La version du fichier que ce Binome sait lire.
pub const VERSION: u32 = 1;
/// La recette qui sert l'application à montrer.
pub const MONTRER: &str = "montrer";
/// La recette qui passe tous les tests.
pub const TESTER: &str = "tester";
/// Les tests touchés par le changement, qui passent avant [`TESTER`]. Elle lit
/// les fichiers changés dans `$FICHIERS`.
pub const TESTER_VITE: &str = "tester-vite";
/// La recette qui publie : toujours soumise à l'accord de l'humain.
pub const DEPLOYER: &str = "deployer";
/// La recette qui remet la base et les fichiers d'essai à zéro. Elle réussie,
/// ce qui est montré repart.
pub const DONNEES: &str = "donnees";
/// La recette qui lance les conteneurs du projet, telle que Binome la propose.
pub const SERVICES: &str = "services";

const MAX_RECETTES: usize = 50;
const MAX_NOM: usize = 40;
const MAX_COMMANDE: usize = 4000;
/// Délai d'une recette, en secondes : par défaut, et au plus.
const DELAI: u32 = 600;
const DELAI_MAX: u32 = 24 * 3600;

/// Ce qu'on peut demander dans l'image, en plus de Node, Python et Git.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outil {
    /// La chaîne Rust stable, avec clippy, rustfmt et la cible WASM.
    Rust,
    /// Compilateurs C et C++, make, CMake.
    C,
    /// Le lanceur de commandes `just`.
    Just,
}

/// Comment l'aperçu suit les changements de fichiers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Recharge {
    /// Binome relance la commande, et montre la nouvelle version si elle démarre.
    #[default]
    Relance,
    /// L'outil recharge lui-même la page (Vite, Next…).
    Chaud,
    /// Rien d'automatique.
    Main,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recette {
    /// Vide quand `compose` la remplace.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub commande: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Dossier où elle se lance, relatif au dossier de travail.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dossier: String,
    /// Secondes au bout desquelles elle est arrêtée. Pour un serveur : le
    /// temps qu'il a pour répondre.
    #[serde(default = "delai", skip_serializing_if = "est_delai")]
    pub delai: u32,
    /// Elle sert une application web sur le port `$PORT` et ne finit pas.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub serveur: bool,
    /// Le port de l'application si elle n'écoute pas `$PORT`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "est_defaut")]
    pub recharge: Recharge,
    /// Elle ouvre une fenêtre (GTK, Qt, SDL, un jeu…) et non un port : la carte
    /// Aperçu montre son écran.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ecran: bool,
    /// Un fichier Compose du projet : Binome le vérifie et lance ses services.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub compose: String,
    /// Le service que montre l'aperçu ; absent : le premier qui a une page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    /// Motifs des fichiers qui relancent un serveur ; vide : tout le dossier
    /// de travail, sauf ce qui se fabrique (voir [`IGNORES`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surveille: Vec<String>,
}

impl Recette {
    /// `self`, puis `suite` si elle réussit, en une seule commande.
    pub fn puis(&self, suite: &Recette) -> Result<Recette, String> {
        if self.serveur || self.dossier != suite.dossier {
            return Err(tr!(
                "la recette « {TESTER_VITE} » n'est pas un serveur et se lance dans le même dossier que « {TESTER} »."
            ));
        }
        Ok(Recette {
            commande: format!("(\n{}\n) && (\n{}\n)", self.commande, suite.commande),
            delai: self.delai.saturating_add(suite.delai).min(DELAI_MAX),
            ..suite.clone()
        })
    }

    /// La même, qui lit ces chemins dans `$FICHIERS`, un par ligne.
    pub fn sur(&self, fichiers: &[String]) -> Recette {
        let liste = fichiers.join("\n").replace('\'', r"'\''");
        Recette {
            commande: format!("export FICHIERS='{liste}'\n{}", self.commande),
            ..self.clone()
        }
    }
}

fn delai() -> u32 {
    DELAI
}

impl Default for Recette {
    /// Une commande à lancer dans le dossier de travail, sans rien de plus.
    fn default() -> Recette {
        Recette {
            commande: String::new(),
            description: String::new(),
            dossier: String::new(),
            delai: DELAI,
            serveur: false,
            port: None,
            recharge: Recharge::default(),
            ecran: false,
            compose: String::new(),
            service: None,
            surveille: Vec::new(),
        }
    }
}

fn est_delai(d: &u32) -> bool {
    *d == DELAI
}

fn est_defaut<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// Les dossiers que la surveillance ignore toujours : ce qui se fabrique.
pub const IGNORES: [&str; 11] = [
    ".git",
    ".binome",
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".vite",
    ".cache",
    ".venv",
    "__pycache__",
];

/// Un changement de `chemin` (relatif au dossier de travail) relance-t-il
/// l'aperçu ?
pub fn relance(r: &Recette, chemin: &str) -> bool {
    if r.surveille.is_empty() {
        return !chemin.split('/').any(|p| IGNORES.contains(&p));
    }
    Chemin::lire(chemin).is_ok_and(|c| {
        r.surveille
            .iter()
            .any(|m| Motif::lire(m).is_ok_and(|m| m.correspond(&c)))
    })
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recettes {
    pub version: u32,
    /// Ce que l'image du conteneur contient en plus.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outils: Vec<Outil>,
    /// Paquets Debian à ajouter à l'image.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paquets: Vec<String>,
    pub recettes: BTreeMap<String, Recette>,
}

impl Recettes {
    /// Un fichier neuf, sans recette.
    pub fn vides() -> Recettes {
        Recettes {
            version: VERSION,
            ..Recettes::default()
        }
    }

    /// Les mêmes recettes, vues d'un dossier plus haut : chacune se lance
    /// dans `dossier`.
    pub fn dans(mut self, dossier: &str) -> Recettes {
        for r in self.recettes.values_mut() {
            if r.est_compose() {
                r.compose = format!("{dossier}/{}", r.compose);
                continue;
            }
            r.dossier = match r.dossier.as_str() {
                "" => dossier.to_string(),
                d => format!("{dossier}/{d}"),
            };
        }
        self
    }

    /// Lit et vérifie le fichier ; l'erreur dit quoi corriger.
    pub fn lire(texte: &str) -> Result<Recettes, String> {
        #[derive(Deserialize)]
        struct Tete {
            version: u32,
        }
        let faux = |e: serde_json::Error| tr!("{FICHIER} illisible : {e}.");
        let tete: Tete = serde_json::from_str(texte).map_err(faux)?;
        if tete.version != VERSION {
            return Err(tr!(
                "{FICHIER} est en version {}, ce Binome lit la version {VERSION}.",
                tete.version
            ));
        }
        let mut r: Recettes = serde_json::from_str(texte).map_err(faux)?;
        r.verifier()?;
        for r in r.recettes.values_mut() {
            // Elles tournent aussi jusqu'à ce qu'on les arrête.
            r.serveur |= r.ecran || r.est_compose();
        }
        r.outils.sort();
        r.outils.dedup();
        r.paquets.sort();
        r.paquets.dedup();
        Ok(r)
    }

    fn verifier(&self) -> Result<(), String> {
        if self.recettes.len() > MAX_RECETTES {
            return Err(tr!("{FICHIER} : {MAX_RECETTES} recettes au plus."));
        }
        if let Some(p) = self.paquets.iter().find(|p| !est_paquet(p)) {
            return Err(tr!("{FICHIER} : « {p} » n'est pas un nom de paquet."));
        }
        for (nom, r) in &self.recettes {
            r.verifier(nom)
                .map_err(|e| tr!("{FICHIER}, recette « {nom} » : {e}."))?;
        }
        Ok(())
    }

    /// La recette `nom`, ou une erreur qui donne les noms connus.
    pub fn trouver(&self, nom: &str) -> Result<&Recette, String> {
        self.recettes.get(nom).ok_or_else(|| {
            let noms: Vec<&str> = self.recettes.keys().map(String::as_str).collect();
            tr!(
                "Recette introuvable : « {nom} ». Recettes : {}.",
                noms.join(", ")
            )
        })
    }

    pub fn json(&self) -> String {
        serde_json::to_string_pretty(self).expect("des recettes s'écrivent") + "\n"
    }
}

impl Recette {
    /// Une recette qui lance `commande`, sans rien d'autre de réglé.
    pub fn nouvelle(commande: &str) -> Recette {
        Recette {
            commande: commande.into(),
            ..Recette::default()
        }
    }

    /// Lance-t-elle les services d'un fichier Compose ?
    pub fn est_compose(&self) -> bool {
        !self.compose.is_empty()
    }

    /// Ce qu'elle lance, en une ligne.
    pub fn quoi(&self) -> String {
        if self.est_compose() {
            tr!("les services de {}", self.compose)
        } else {
            self.commande.clone()
        }
    }

    fn verifier(&self, nom: &str) -> Result<(), String> {
        if !est_nom(nom) {
            return Err(tr!(
                "un nom a de 1 à {MAX_NOM} minuscules sans accent, chiffres ou tirets"
            ));
        }
        if self.est_compose() {
            if !self.commande.is_empty() || !self.dossier.is_empty() || self.ecran {
                return Err(tr!(
                    "« compose » va sans « commande », sans « dossier » et sans « ecran »"
                )
                .into());
            }
            if !dedans(&self.compose) {
                return Err(tr!("« compose » est un fichier du dossier de travail").into());
            }
        } else if self.service.is_some() {
            return Err(tr!("« service » va avec « compose »").into());
        } else if self.commande.trim().is_empty() || self.commande.chars().count() > MAX_COMMANDE {
            return Err(tr!(
                "une commande de 1 à {MAX_COMMANDE} caractères est attendue"
            ));
        }
        if self.commande.contains('\0') {
            return Err(tr!("la commande contient un caractère interdit").into());
        }
        if !dedans(&self.dossier) {
            return Err(tr!("« dossier » doit rester dans le dossier de travail").into());
        }
        if !(1..=DELAI_MAX).contains(&self.delai) {
            return Err(tr!("« delai » va de 1 à {DELAI_MAX} secondes"));
        }
        if self.ecran && self.port.is_some() {
            return Err(tr!("une recette « ecran » n'a pas de port").into());
        }
        if self.port == Some(0) {
            return Err(tr!("« port » va de 1 à 65535").into());
        }
        if let Some(m) = self.surveille.iter().find(|m| Motif::lire(m).is_err()) {
            return Err(tr!("motif « surveille » invalide : « {m} »"));
        }
        Ok(())
    }
}

/// De 1 à 40 minuscules sans accent, chiffres ou tirets.
pub fn est_nom(nom: &str) -> bool {
    let tenu = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    (1..=MAX_NOM).contains(&nom.len()) && nom.chars().all(tenu)
}

/// Un chemin relatif qui ne sort pas de son dossier.
fn dedans(chemin: &str) -> bool {
    !chemin.starts_with('/')
        && !chemin.contains(['\0', '\\'])
        && !chemin.split('/').any(|p| p == "..")
}

/// Un nom de paquet Debian : rien qui puisse être une option ou du shell.
pub(crate) fn est_paquet(nom: &str) -> bool {
    let bon = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "+-.".contains(c);
    nom.len() >= 2 && nom.starts_with(|c: char| c.is_ascii_alphanumeric()) && nom.chars().all(bon)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn lire(v: Value) -> Result<Recettes, String> {
        Recettes::lire(&v.to_string())
    }

    #[test]
    fn the_quick_tests_run_before_the_long_ones() {
        let r = |commande: &str, dossier: &str| Recette {
            commande: commande.into(),
            dossier: dossier.into(),
            ..Recette::default()
        };
        let sortie = |r: &Recette| {
            let s = std::process::Command::new("sh")
                .args(["-c", &r.commande])
                .output()
                .unwrap();
            let texte = String::from_utf8(s.stdout).unwrap();
            (texte, s.status.code().unwrap())
        };
        let vite = r("echo \"$FICHIERS\" # vite", "a");
        let deux = vite.puis(&r("echo tout; exit 4", "a")).unwrap();
        assert_eq!((deux.delai, deux.dossier.as_str()), (2 * DELAI, "a"));
        assert_eq!(sortie(&deux), ("\ntout\n".into(), 4));
        let fichiers = ["l'un $(x)".to_string(), "b".into()];
        assert_eq!(
            sortie(&deux.sur(&fichiers)),
            ("l'un $(x)\nb\ntout\n".into(), 4)
        );
        // Un échec rapide n'attend pas la suite.
        assert_eq!(
            sortie(&r("exit 3", "").puis(&r("echo tout", "")).unwrap()),
            (String::new(), 3)
        );
        assert!(r("", "a").puis(&r("", "b")).is_err());
        let serveur = Recette {
            serveur: true,
            ..r("", "")
        };
        assert!(serveur.puis(&r("", "")).is_err());
        let long = Recette {
            delai: DELAI_MAX,
            ..r("", "")
        };
        assert_eq!(long.puis(&long).unwrap().delai, DELAI_MAX);
    }

    #[test]
    fn recipes_of_a_subfolder_run_there() {
        let r = lire(json!({ "version": 1, "recettes": {
            "a": { "commande": "x" }, "b": { "commande": "y", "dossier": "web" }
        }}))
        .unwrap()
        .dans("site");
        assert_eq!(r.recettes["a"].dossier, "site");
        assert_eq!(r.recettes["b"].dossier, "site/web");
        assert_eq!(
            Recettes::vides().json(),
            "{\n  \"version\": 1,\n  \"recettes\": {}\n}\n"
        );
    }

    fn une(champs: Value) -> Result<Recettes, String> {
        lire(json!({ "version": 1, "recettes": { "a": champs } }))
    }

    #[test]
    fn a_file_is_read_with_its_defaults_and_written_back_short() {
        let r = lire(json!({
            "version": 1, "outils": ["rust", "c", "rust"], "paquets": ["libssl-dev", "g++"],
            "recettes": { "montrer": { "commande": "npm run dev", "serveur": true, "recharge": "chaud" } }
        }))
        .unwrap();
        assert_eq!(r.outils, [Outil::Rust, Outil::C]);
        assert_eq!(r.paquets, ["g++", "libssl-dev"]);
        let m = r.trouver("montrer").unwrap();
        assert_eq!((m.delai, m.recharge, m.port), (600, Recharge::Chaud, None));
        assert_eq!(
            serde_json::from_str::<Value>(&r.json()).unwrap(),
            json!({
                "version": 1, "outils": ["rust", "c"], "paquets": ["g++", "libssl-dev"],
                "recettes": { "montrer": { "commande": "npm run dev", "serveur": true, "recharge": "chaud" } }
            })
        );
        assert_eq!(
            r.trouver("x").unwrap_err(),
            "Recette introuvable : « x ». Recettes : montrer."
        );
        let court = une(json!({ "commande": "a", "delai": 5 })).unwrap();
        assert!(court.json().contains("\"delai\": 5"));
        assert!(
            !court.json().contains("recharge"),
            "le défaut ne s'écrit pas"
        );
    }

    #[test]
    fn a_wrong_file_says_what_to_fix() {
        assert!(Recettes::lire("{").unwrap_err().contains("illisible"));
        assert_eq!(
            lire(json!({ "version": 2, "recettes": 3 })).unwrap_err(),
            ".binome/recettes.json est en version 2, ce Binome lit la version 1."
        );
        let e = |v: Value| une(v).unwrap_err();
        assert!(e(json!({ "commande": "a", "inconnu": 1 })).contains("inconnu"));
        assert!(e(json!({ "commande": " " })).contains("de 1 à 4000 caractères"));
        assert!(e(json!({ "commande": "a\u{0}" })).contains("interdit"));
        assert!(e(json!({ "commande": "a".repeat(4001) })).contains("4000"));
        assert!(une(json!({ "commande": "a".repeat(4000) })).is_ok());
        for d in ["/etc", "..", "a/../../b", "a\\b"] {
            assert!(
                e(json!({ "commande": "a", "dossier": d })).contains("dossier"),
                "{d}"
            );
        }
        assert!(une(json!({ "commande": "a", "dossier": "web/a..b" })).is_ok());
        for (delai, bon) in [(0, false), (1, true), (86400, true), (86401, false)] {
            assert_eq!(
                une(json!({ "commande": "a", "delai": delai })).is_ok(),
                bon,
                "{delai}"
            );
        }
        assert!(e(json!({ "commande": "a", "port": 0 })).contains("port"));
        assert!(une(json!({ "commande": "a", "port": 1 })).is_ok());
        assert!(e(json!({ "commande": "a", "surveille": ["src/**", "../x"] })).contains("../x"));
    }

    #[test]
    fn names_and_packages_cannot_hide_a_command() {
        let nom = |n: &str| lire(json!({ "version": 1, "recettes": { n: { "commande": "a" } } }));
        for bon in ["tester", "test-2", &"a".repeat(40)] {
            assert!(nom(bon).is_ok(), "{bon}");
        }
        for faux in ["", "Tester", "a b", "é", "a_b", &"a".repeat(41)] {
            assert!(
                nom(faux).unwrap_err().contains("un nom a de 1 à 40"),
                "{faux}"
            );
        }
        let p = |p: &str| lire(json!({ "version": 1, "paquets": [p], "recettes": {} }));
        for bon in ["g++", "libgtk-3-dev", "gcc-12", "7zip"] {
            assert!(p(bon).is_ok(), "{bon}");
        }
        for faux in ["", "a", "-y", "a;b", "a b", "Curl"] {
            assert_eq!(
                p(faux).unwrap_err(),
                format!(".binome/recettes.json : « {faux} » n'est pas un nom de paquet.")
            );
        }
    }

    #[test]
    fn a_window_or_services_also_run_until_stopped() {
        let r = une(json!({ "commande": "./jeu", "ecran": true })).unwrap();
        assert!(r.recettes["a"].serveur && r.recettes["a"].ecran);
        assert_eq!(r.recettes["a"].quoi(), "./jeu");
        let r = une(json!({ "compose": "sous/compose.yaml", "service": "web", "port": 80 }));
        let r = r.unwrap().recettes["a"].clone();
        assert!(r.serveur && r.est_compose() && r.commande.is_empty());
        assert_eq!(r.quoi(), "les services de sous/compose.yaml");
        assert!(!r.sur(&[]).ecran);
        let e = |v: Value| une(v).unwrap_err();
        for v in [
            json!({ "compose": "c", "commande": "x" }),
            json!({ "compose": "c", "dossier": "x" }),
            json!({ "compose": "c", "ecran": true }),
        ] {
            assert!(e(v).contains("va sans « commande »"));
        }
        assert!(e(json!({ "compose": "../c" })).contains("un fichier du dossier de travail"));
        assert!(e(json!({ "commande": "x", "service": "web" })).contains("va avec « compose »"));
        assert!(
            e(json!({ "commande": "x", "ecran": true, "port": 1 })).contains("n'a pas de port")
        );
        assert!(e(json!({ "ecran": true })).contains("4000 caractères"));
    }

    #[test]
    fn at_most_fifty_recipes() {
        let n = |n: usize| {
            let r: BTreeMap<String, Value> = (0..n)
                .map(|i| (format!("r{i}"), json!({ "commande": "a" })))
                .collect();
            lire(json!({ "version": 1, "recettes": r }))
        };
        assert!(n(50).is_ok());
        assert!(n(51).unwrap_err().contains("50 recettes au plus"));
    }

    #[test]
    fn what_is_built_does_not_relaunch_the_preview() {
        let r = |s: &[&str]| {
            une(json!({ "commande": "a", "surveille": s }))
                .unwrap()
                .recettes["a"]
                .clone()
        };
        let tout = r(&[]);
        assert!(relance(&tout, "src/main.rs"));
        assert!(relance(&tout, "index.html"));
        assert!(!relance(&tout, "target/debug/x"));
        assert!(!relance(&tout, "web/node_modules/a/b.js"));
        assert!(!relance(&tout, ".binome/recettes.json"));
        let src = r(&["src/**", "*.toml"]);
        assert!(relance(&src, "src/a/b.rs"));
        assert!(relance(&src, "Cargo.toml"));
        assert!(!relance(&src, "README.md"));
    }

    #[test]
    fn a_compose_file_seen_from_above_keeps_its_folder() {
        let r = Recettes::lire(
            r#"{ "version": 1, "recettes": { "montrer": { "compose": "compose.yaml" } } }"#,
        )
        .unwrap()
        .dans("site");
        let vue = &r.recettes["montrer"];
        assert_eq!((&*vue.compose, &*vue.dossier), ("site/compose.yaml", ""));
    }
}
