//! Les fichiers du moteur et les catalogues de `langues/`.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;

use serde_json::{Value, json};
use walkdir::WalkDir;

use super::cles::cles;
use super::constantes::modules_de_test;
use super::reperer::reperer;

pub type Catalogue = BTreeMap<String, Value>;

/// Ce que `docs/langues.md` et les messages font taper.
pub const OUTIL: &str = "cargo run -q -p binome-langue --example textes --";

/// Les crates sans texte à traduire ici : l'outil lui-même, et ce que les
/// cartes compilent en WASM.
const HORS: [&str; 3] = ["binome-langue", "binome-langue-macro", "binome-carte"];
/// Des programmes qui ne servent qu'aux tests.
const PROGRAMMES: [&str; 2] = ["binome-faux-harness.rs", "binome-pont-test.rs"];

pub fn racine() -> PathBuf {
    let r = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    r.canonicalize().unwrap_or(r)
}

/// Un chemin depuis la racine du dépôt, avec des barres `/`.
pub fn court(f: &Path) -> String {
    let f = f.strip_prefix(racine()).unwrap_or(f);
    f.to_string_lossy().replace('\\', "/")
}

pub fn lire(f: &Path) -> Result<String, String> {
    fs::read_to_string(f).map_err(|e| format!("{} : {e}", court(f)))
}

/// Les fichiers du moteur, sans les tests, et leur source.
pub fn fichiers() -> Result<Vec<(PathBuf, String)>, String> {
    let mut tous = Vec::new();
    let mut tests = HashSet::new();
    let crates = racine().join("crates");
    for e in WalkDir::new(&crates).sort_by_file_name() {
        let f = e.map_err(|e| e.to_string())?.into_path();
        let Ok(dedans) = f.strip_prefix(&crates) else {
            continue;
        };
        let parties: Vec<String> = dedans
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let nom = parties.last().map(String::as_str).unwrap_or_default();
        if parties.len() < 3
            || parties[1] != "src"
            || HORS.contains(&parties[0].as_str())
            || !nom.ends_with(".rs")
            || nom == "tests.rs"
            || PROGRAMMES.contains(&nom)
            || parties.contains(&"tests".to_string())
        {
            continue;
        }
        let source = lire(&f)?;
        let dossier = f.parent().unwrap_or(&f).to_path_buf();
        // `a.rs` range ses modules dans `a/`, `mod.rs` et `lib.rs` à côté d'eux.
        let enfants = match nom {
            "mod.rs" | "lib.rs" | "main.rs" => dossier.clone(),
            _ => f.with_extension(""),
        };
        for (module, chemin) in
            modules_de_test(&source).map_err(|e| format!("{} : {e}", court(&f)))?
        {
            match chemin {
                Some(c) => tests.insert(dossier.join(c)),
                None => {
                    tests.insert(enfants.join(&module));
                    tests.insert(enfants.join(format!("{module}.rs")))
                }
            };
        }
        tous.push((f, source));
    }
    tous.retain(|(f, _)| !f.ancestors().any(|a| tests.contains(a)));
    Ok(tous)
}

fn langues() -> PathBuf {
    racine().join("crates/binome-langue/langues")
}

pub fn chemin_du_reste() -> PathBuf {
    langues().join("reste.json")
}

fn chemin_du_catalogue(langue: &str) -> Result<PathBuf, String> {
    let correct = (2..=3).contains(&langue.split('-').next().unwrap_or_default().len())
        && langue.chars().all(|c| c.is_ascii_alphabetic() || c == '-');
    if !correct {
        return Err(format!("Langue inconnue : « {langue} »."));
    }
    Ok(langues().join(format!("{langue}.json")))
}

/// Un catalogue ; vide s'il n'existe pas encore.
pub fn lire_catalogue(f: &Path) -> Result<Catalogue, String> {
    if !f.exists() {
        return Ok(Catalogue::new());
    }
    serde_json::from_str(&lire(f)?).map_err(|e| format!("{} : {e}", court(f)))
}

/// Un catalogue tel qu'il s'écrit : une ligne par clé, triées.
pub fn ecrit(c: &Catalogue) -> String {
    let lignes: Vec<String> = c
        .iter()
        .map(|(cle, v)| {
            let valeur = match v {
                Value::Object(formes) if !formes.is_empty() => {
                    let formes: Vec<String> = formes
                        .iter()
                        .map(|(k, v)| format!("{}: {v}", json!(k)))
                        .collect();
                    format!("{{ {} }}", formes.join(", "))
                }
                _ => v.to_string(),
            };
            format!("\n  {}: {valeur}", json!(cle))
        })
        .collect();
    let fin = if c.is_empty() { "" } else { "\n" };
    format!("{{{}{fin}}}\n", lignes.join(","))
}

type Fichiers = Vec<(PathBuf, String)>;
type Cles = BTreeMap<String, Option<String>>;

/// `lire` sur chaque source, dans l'ordre, un cœur par part : analyser tout le
/// moteur prend des secondes.
fn chacun<T: Send>(
    fichiers: &Fichiers,
    lire: impl Fn(&str) -> Result<T, String> + Sync,
) -> Result<Vec<T>, String> {
    let coeurs = thread::available_parallelism().map_or(1, usize::from);
    let part = fichiers.len().div_ceil(coeurs).max(1);
    let un =
        |(f, source): &(PathBuf, String)| lire(source).map_err(|e| format!("{} : {e}", court(f)));
    thread::scope(|s| {
        let parts: Vec<_> = fichiers
            .chunks(part)
            .map(|p| s.spawn(|| p.iter().map(un).collect::<Result<Vec<T>, _>>()))
            .collect();
        let mut tous = Vec::new();
        for p in parts {
            tous.extend(p.join().map_err(|_| "Analyse interrompue.")??);
        }
        Ok(tous)
    })
}

/// Toutes les clés du moteur ; pour celles qui s'accordent, leur pluriel.
pub fn cles_utilisees() -> Result<Cles, String> {
    cles_de(&fichiers()?)
}

fn cles_de(fichiers: &Fichiers) -> Result<Cles, String> {
    let mut r = BTreeMap::new();
    for c in chacun(fichiers, cles)? {
        for cle in c.simples {
            r.entry(cle).or_insert(None);
        }
        for (un, plusieurs) in c.accordes {
            r.insert(un, Some(plusieurs));
        }
    }
    Ok(r)
}

/// Les noms entre accolades d'un texte.
fn noms(t: &str) -> BTreeSet<&str> {
    t.split('{')
        .skip(1)
        .filter_map(|s| s.split_once('}'))
        .map(|(nom, _)| nom)
        .filter(|n| !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_'))
        .collect()
}

/// Ce qui ne va pas dans une traduction, ou `None`.
pub fn defaut(cle: &str, traduit: &Value) -> Option<String> {
    let formes: Vec<&Value> = match traduit {
        Value::Object(o) => o.values().collect(),
        v => vec![v],
    };
    let textes: Vec<&str> = formes
        .iter()
        .filter_map(|v| v.as_str())
        .filter(|t| !t.trim().is_empty())
        .collect();
    if textes.is_empty() || textes.len() < formes.len() {
        return Some("traduction vide".into());
    }
    if traduit.is_object() && traduit.get("other").is_none() {
        return Some("forme « other » absente".into());
    }
    let cle = cle.split("||").next().unwrap_or_default();
    for t in textes {
        // Une forme accordée peut taire son nombre : « One file ».
        let voulus = |t| {
            let mut n: BTreeSet<&str> = noms(t);
            if traduit.is_object() {
                n.remove("n");
            }
            n.into_iter().collect::<Vec<_>>().join(", ")
        };
        if voulus(t) != voulus(cle) {
            return Some(format!(
                "noms différents : « {} » dans la clé, « {} » dans « {t} »",
                voulus(cle),
                voulus(t)
            ));
        }
        // Un texte collé à un autre tient à ses espaces et à ses lignes.
        let bords = |t: &str| {
            let debut = t.len() - t.trim_start().len();
            (t[..debut].to_string(), t[t.trim_end().len()..].to_string())
        };
        if bords(t) != bords(cle) {
            return Some(format!(
                "les blancs du début ou de la fin changent dans « {t} »"
            ));
        }
    }
    None
}

/// Les clés à traduire dans une langue, prêtes à remplir.
pub fn manquants(langue: &str) -> Result<Catalogue, String> {
    let c = lire_catalogue(&chemin_du_catalogue(langue)?)?;
    Ok(manquants_de(&c, cles_utilisees()?))
}

fn manquants_de(c: &Catalogue, utilisees: Cles) -> Catalogue {
    utilisees
        .into_iter()
        // Une clé devenue accordée depuis n'a pas encore ses formes.
        .filter(|(cle, pluriel)| match c.get(cle) {
            None => true,
            Some(v) => pluriel.is_some() && v.is_string(),
        })
        .map(|(cle, pluriel)| {
            let vide = match pluriel {
                None => json!(""),
                Some(_) => json!({ "one": "", "other": "" }),
            };
            (cle, vide)
        })
        .collect()
}

/// Ajoute des traductions, toutes ou aucune ; `Err` dit ce qui ne va pas.
pub fn ajouter(langue: &str, neuves: Catalogue) -> Result<String, String> {
    let f = chemin_du_catalogue(langue)?;
    let utilisees = cles_utilisees()?;
    let refus: Vec<String> = neuves
        .iter()
        .filter_map(|(cle, t)| {
            let d = match utilisees.get(cle) {
                None => Some("clé absente du code".into()),
                Some(Some(_)) if t.is_string() => {
                    Some("il faut une forme par nombre ({ one, other })".into())
                }
                Some(_) => defaut(cle, t),
            };
            d.map(|d| format!("« {cle} » : {d}"))
        })
        .collect();
    if !refus.is_empty() {
        return Err(format!(
            "Rien n'est ajouté, {} à corriger :\n{}",
            refus.len(),
            refus.join("\n")
        ));
    }
    let n = neuves.len();
    let mut c = lire_catalogue(&f)?;
    c.extend(neuves);
    fs::write(&f, ecrit(&c)).map_err(|e| e.to_string())?;
    Ok(format!("{n} traductions ajoutées à {}.", court(&f)))
}

/// Le nombre de textes en dur, par fichier qui en a.
pub fn compter() -> Result<Catalogue, String> {
    compter_dans(&fichiers()?)
}

fn compter_dans(fichiers: &Fichiers) -> Result<Catalogue, String> {
    let nombres = chacun(fichiers, |source| Ok(reperer(source)?.len()))?;
    Ok(fichiers
        .iter()
        .zip(nombres)
        .filter(|(_, n)| *n > 0)
        .map(|((f, _), n)| (court(f), json!(n)))
        .collect())
}

/// Tout ce qui ne va pas, une phrase par faute, avec quoi faire.
pub fn verifier() -> Result<Vec<String>, String> {
    let mut fautes = Vec::new();
    let reste = lire_catalogue(&chemin_du_reste())?;
    let nombre = |v: Option<&Value>| v.and_then(Value::as_u64).unwrap_or(0);
    let fichiers = fichiers()?;
    for (f, n) in compter_dans(&fichiers)? {
        let (n, permis) = (nombre(Some(&n)), nombre(reste.get(&f)));
        if n > permis {
            fautes.push(format!(
                "{f} : {n} textes en dur, {permis} permis. Écris-les avec tr!(\"…\"), trn!(…) ou texte!(\"…\") ; « {OUTIL} liste {f} » les montre. Un mot que personne ne lit : « // pas-un-texte : raison » sur la ligne d'avant."
            ));
        }
    }
    let utilisees = cles_de(&fichiers)?;
    let entrees = fs::read_dir(langues()).map_err(|e| e.to_string())?;
    let mut noms: Vec<String> = entrees
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    noms.sort();
    for langue in noms.iter().filter_map(|n| n.strip_suffix(".json")) {
        let Ok(f) = chemin_du_catalogue(langue) else {
            continue; // reste.json
        };
        let nom = court(&f);
        let sans: Vec<String> = manquants_de(&lire_catalogue(&f)?, utilisees.clone())
            .into_keys()
            .collect();
        if !sans.is_empty() {
            let suite = if sans.len() > 5 { "…" } else { "" };
            fautes.push(format!(
                "{langue} : {} textes sans traduction (« {} »{suite}). « {OUTIL} manquants {langue} > a-traduire.json », remplis-le, puis « {OUTIL} ajouter {langue} a-traduire.json ».",
                sans.len(),
                sans[..sans.len().min(5)].join(" », « ")
            ));
        }
        for (cle, traduit) in lire_catalogue(&f)? {
            // Les clés de `crates/binome-langue-macro/tests/macros.rs`.
            if !utilisees.contains_key(&cle) && !cle.starts_with("Essai : ") {
                fautes.push(format!(
                    "{langue} : « {cle} » n'est plus dans le code, retire-le de {nom}."
                ));
            }
            if let Some(d) = defaut(&cle, &traduit) {
                fautes.push(format!("{langue} : « {cle} » : {d}. Corrige {nom}."));
            }
        }
    }
    Ok(fautes)
}
