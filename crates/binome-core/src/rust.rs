//! Le Rust des cartes et des flux (voir `docs/rust.md`) : les crates permises,
//! le projet Cargo écrit autour d'un module, et ce que dit le compilateur.

use binome_langue::{texte, tr};
use serde::Serialize;
use serde_json::Value;

/// Des crates connues, à cocher dans les réglages : ce qu'on y met, ce qu'elles
/// font, leur licence. Toutes compilées vers WASM avec Binome.
pub const CONNUES: [(&str, &str, &str); 11] = [
    (
        "glam@0.34",
        texte!("Vecteurs et matrices, pour la géométrie"),
        texte!("MIT ou Apache-2.0"),
    ),
    ("nalgebra@0.35", texte!("Algèbre linéaire"), "Apache-2.0"),
    (
        "ndarray@0.17",
        texte!("Tableaux à plusieurs dimensions"),
        texte!("MIT ou Apache-2.0"),
    ),
    (
        "rustfft@6",
        texte!("Transformée de Fourier"),
        texte!("MIT ou Apache-2.0"),
    ),
    (
        "num-complex@0.4",
        texte!("Nombres complexes"),
        texte!("MIT ou Apache-2.0"),
    ),
    (
        "petgraph@0.8",
        texte!("Graphes et plus courts chemins"),
        texte!("MIT ou Apache-2.0"),
    ),
    (
        "fastrand@2",
        texte!("Nombres au hasard"),
        texte!("MIT ou Apache-2.0"),
    ),
    (
        "csv@1",
        texte!("Lire et écrire du CSV"),
        texte!("MIT ou Unlicense"),
    ),
    (
        "regex@1",
        texte!("Expressions régulières"),
        texte!("MIT ou Apache-2.0"),
    ),
    (
        "serde@1+derive",
        texte!("Structures vers et depuis du texte"),
        texte!("MIT ou Apache-2.0"),
    ),
    (
        "serde_json@1",
        texte!("JSON avec serde"),
        texte!("MIT ou Apache-2.0"),
    ),
];

/// Au plus tant de crates permises.
const MAX_CRATES: usize = 50;

/// Les sources de la crate `binome`, écrites à côté de chaque module.
pub const CRATE_BINOME: [(&str, &str); 2] = [
    ("src/lib.rs", include_str!("../../binome-carte/src/lib.rs")),
    (
        "src/json.rs",
        include_str!("../../binome-carte/src/json.rs"),
    ),
];

const CARGO_BINOME: &str =
    "[package]\nname = \"binome\"\nversion = \"0.0.0\"\nedition = \"2024\"\n";

/// Une crate permise : `nom@version`, ou `nom@version+option+option`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crate<'a> {
    pub nom: &'a str,
    version: &'a str,
    options: Vec<&'a str>,
}

impl<'a> Crate<'a> {
    pub fn lire(texte: &'a str) -> Result<Crate<'a>, String> {
        let rate = || {
            tr!(
                "Crate invalide : « {texte} ». Écris nom@version, par exemple glam@0.34, ou serde@1+derive pour une option."
            )
        };
        let (nom, reste) = texte.split_once('@').ok_or_else(rate)?;
        let mut morceaux = reste.split('+');
        let version = morceaux.next().unwrap_or_default();
        let options: Vec<&str> = morceaux.collect();
        let que = |t: &str, permis: &str| {
            !t.is_empty()
                && t.len() <= 64
                && (t.chars()).all(|c| c.is_ascii_alphanumeric() || permis.contains(c))
        };
        let bon = que(nom, "-_")
            && que(version, ".-")
            && version.starts_with(|c: char| c.is_ascii_digit())
            && options.iter().all(|o| que(o, "-_"));
        // Celle que Binome fournit ne se remplace pas.
        if !bon || nom == "binome" {
            return Err(rate());
        }
        Ok(Crate {
            nom,
            version,
            options,
        })
    }
}

/// La liste des crates permises, telle que l'humain l'a réglée.
pub fn verifier_crates(liste: &[String]) -> Result<(), String> {
    if liste.len() > MAX_CRATES {
        return Err(tr!("Au plus {MAX_CRATES} crates permises."));
    }
    let mut noms = Vec::new();
    for texte in liste {
        let c = Crate::lire(texte)?;
        if noms.contains(&c.nom) {
            return Err(tr!("La crate « {} » est là deux fois.", c.nom));
        }
        noms.push(c.nom);
    }
    Ok(())
}

/// Ce que donne un module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sorte {
    /// Un module WASM pour une carte.
    Carte,
    /// Un programme pour une étape de flux.
    Programme,
}

/// Le `Cargo.toml` d'un module qui veut les crates `voulues`, parmi celles
/// que l'humain `permet`.
pub fn cargo_toml(sorte: Sorte, voulues: &[String], permises: &[String]) -> Result<String, String> {
    let permises: Vec<Crate> = permises
        .iter()
        .filter_map(|c| Crate::lire(c).ok())
        .collect();
    let mut dependances = String::new();
    for nom in voulues {
        let Some(c) = permises.iter().find(|c| c.nom == nom) else {
            return Err(tr!(
                "La crate « {nom} » n'est pas permise : l'humain peut la cocher dans les Réglages, rubrique Cartes, « Crates permises »."
            ));
        };
        dependances.push_str(&format!(
            "{} = {{ version = \"{}\", features = {:?} }}\n",
            c.nom, c.version, c.options
        ));
    }
    let (cible, reglages) = match sorte {
        Sorte::Carte => (
            "[lib]\npath = \"lib.rs\"\ncrate-type = [\"cdylib\"]",
            "opt-level = 3\nlto = true\ncodegen-units = 1\npanic = \"abort\"\nstrip = true",
        ),
        // Un programme sert une fois : il se compile vite.
        Sorte::Programme => (
            "[[bin]]\nname = \"module\"\npath = \"main.rs\"",
            "opt-level = 2\nstrip = true",
        ),
    };
    Ok(format!(
        "[package]\nname = \"module\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n{cible}\n\n[dependencies]\nbinome = {{ path = \"binome\" }}\n{dependances}\n[profile.release]\n{reglages}\n\n[workspace]\n"
    ))
}

/// Les fichiers à compiler : le projet Cargo, la source, la crate `binome`.
pub fn fichiers(sorte: Sorte, cargo: &str, source: &str) -> Vec<(String, String)> {
    let nom = match sorte {
        Sorte::Carte => "lib.rs",
        Sorte::Programme => "main.rs",
    };
    let mut f = vec![
        ("Cargo.toml".to_string(), cargo.to_string()),
        (nom.to_string(), source.to_string()),
        ("binome/Cargo.toml".to_string(), CARGO_BINOME.to_string()),
    ];
    f.extend(CRATE_BINOME.map(|(n, t)| (format!("binome/{n}"), t.to_string())));
    f
}

/// Une erreur du compilateur, dans le module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub message: String,
    pub ligne: Option<u32>,
    pub colonne: Option<u32>,
    /// Ce que le compilateur conseille.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub aide: String,
}

/// Au plus tant d'erreurs gardées : les suivantes viennent souvent des premières.
const MAX_ERREURS: usize = 20;

/// Ce qu'a écrit `cargo build --message-format=json` : les erreurs du module.
pub fn erreurs(sortie: &str) -> Vec<Diagnostic> {
    let mut out: Vec<Diagnostic> = Vec::new();
    for ligne in sortie.lines() {
        let Ok(v) = serde_json::from_str::<Value>(ligne) else {
            continue;
        };
        let m = &v["message"];
        if v["reason"] != "compiler-message"
            || v["target"]["name"] != "module"
            || m["level"] != "error"
        {
            continue;
        }
        let vide = Vec::new();
        let spans = m["spans"].as_array().unwrap_or(&vide);
        let principal = spans.iter().find(|s| s["is_primary"] == true);
        // « aborting due to 2 previous errors » n'apprend rien.
        if principal.is_none() && !out.is_empty() {
            continue;
        }
        let nombre = |cle: &str| {
            principal
                .and_then(|s| s[cle].as_u64())
                .and_then(|n| u32::try_from(n).ok())
        };
        let texte = |v: &Value| v["message"].as_str().unwrap_or_default().to_string();
        let mut message = texte(m);
        // Le mot sur la flèche dit souvent l'essentiel (« expected f64, found &str »).
        if let Some(sur) = principal.and_then(|s| s["label"].as_str()) {
            message.push_str(&format!(" : {sur}"));
        }
        let d = Diagnostic {
            message,
            ligne: nombre("line_start"),
            colonne: nombre("column_start"),
            aide: (m["children"].as_array().unwrap_or(&vide).iter())
                .find(|c| c["level"] == "help")
                .map(texte)
                .unwrap_or_default(),
        };
        if !out.contains(&d) && out.len() < MAX_ERREURS {
            out.push(d);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn l(t: &[&str]) -> Vec<String> {
        t.iter().map(|t| t.to_string()).collect()
    }

    #[test]
    fn an_allowed_crate_has_a_name_and_a_version() {
        let c = Crate::lire("serde@1.0+derive+rc").unwrap();
        assert_eq!((c.nom, c.version), ("serde", "1.0"));
        assert_eq!(c.options, ["derive", "rc"]);
        let long = format!("{}@1", "a".repeat(65));
        for faux in [
            "glam",
            "glam@",
            "@1",
            "glam@*",
            "glam@x",
            "a b@1",
            "a\"@1",
            "glam@1\"",
            "glam@1+",
            "glam@1+a\"b",
            "binome@1",
            "glam@../x",
            &long,
        ] {
            let e = Crate::lire(faux).unwrap_err();
            assert!(e.contains(&format!("« {faux} »")), "{e}");
        }
        assert!(Crate::lire(&long[1..]).is_ok());
        let connues: Vec<String> = CONNUES.iter().map(|c| c.0.to_string()).collect();
        verifier_crates(&connues).unwrap();
        let e = verifier_crates(&l(&["glam@1", "glam@2"])).unwrap_err();
        assert_eq!(e, "La crate « glam » est là deux fois.");
        let n = |n: usize| (0..n).map(|i| format!("a{i}@1")).collect::<Vec<_>>();
        verifier_crates(&n(50)).unwrap();
        assert!(verifier_crates(&n(51)).is_err());
    }

    #[test]
    fn a_module_only_takes_the_allowed_crates() {
        let permises = l(&["glam@0.34", "serde@1+derive", "abimé"]);
        let t = cargo_toml(Sorte::Carte, &l(&["serde"]), &permises).unwrap();
        assert!(
            t.contains("binome = { path = \"binome\" }\nserde = { version = \"1\", features = [\"derive\"] }\n\n"),
            "{t}"
        );
        assert!(t.contains("cdylib") && t.contains("panic = \"abort\"") && !t.contains("glam"));
        let e = cargo_toml(Sorte::Carte, &l(&["rand"]), &permises).unwrap_err();
        assert!(e.starts_with("La crate « rand » n'est pas permise"), "{e}");
        let t = cargo_toml(Sorte::Programme, &[], &permises).unwrap();
        assert!(t.contains("[[bin]]") && !t.contains("cdylib") && !t.contains("serde"));
    }

    #[test]
    fn a_module_goes_with_the_sources_of_the_bridge() {
        let noms = |s| -> Vec<String> { fichiers(s, "c", "s").into_iter().map(|f| f.0).collect() };
        assert_eq!(
            noms(Sorte::Carte),
            [
                "Cargo.toml",
                "lib.rs",
                "binome/Cargo.toml",
                "binome/src/lib.rs",
                "binome/src/json.rs"
            ]
        );
        assert_eq!(noms(Sorte::Programme)[1], "main.rs");
        let f = fichiers(Sorte::Carte, "c", "s");
        assert_eq!((&*f[0].1, &*f[1].1), ("c", "s"));
        assert!(f[3].1.contains("macro_rules! exporter"));
    }

    #[test]
    fn the_errors_of_the_module_are_read_once() {
        let erreur = |nom: &str, niveau: &str, message: &str, span: Value| {
            json!({ "reason": "compiler-message", "target": { "name": nom },
                "message": { "level": niveau, "message": message, "spans": [span],
                    "children": [{ "level": "note", "message": "n" }, { "level": "help", "message": "essaie x" }] } })
            .to_string()
        };
        let la = json!({ "is_primary": true, "line_start": 3, "column_start": 5, "label": "attendu f64" });
        let ailleurs = json!({ "is_primary": false, "line_start": 9, "column_start": 9 });
        let sortie = [
            "du bruit".to_string(),
            json!({ "reason": "compiler-artifact" }).to_string(),
            erreur("glam", "error", "chez une autre", la.clone()),
            erreur("module", "warning", "pas grave", la.clone()),
            erreur("module", "error", "types", la.clone()),
            erreur("module", "error", "types", la.clone()),
            erreur("module", "error", "aborting", ailleurs.clone()),
        ]
        .join("\n");
        assert_eq!(
            erreurs(&sortie),
            [Diagnostic {
                message: "types : attendu f64".into(),
                ligne: Some(3),
                colonne: Some(5),
                aide: "essaie x".into()
            }]
        );
        // Une erreur sans lieu compte si elle est seule.
        let seule = erreurs(&erreur("module", "error", "linking", ailleurs));
        assert_eq!((&*seule[0].message, seule[0].ligne), ("linking", None));
        let mut beaucoup = String::new();
        for i in 0..30 {
            beaucoup += &erreur("module", "error", &format!("e{i}"), la.clone());
            beaucoup += "\n";
        }
        assert_eq!(erreurs(&beaucoup).len(), 20);
        assert_eq!(erreurs(""), []);
    }
}
