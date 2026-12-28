//! Les textes en dur du moteur (docs/langues.md), en ligne de commande :
//! `cargo run -q -p binome-langue --example textes -- liste|remplacer|…`

#[path = "../outil/mod.rs"]
mod outil;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use outil::catalogue::{
    ajouter, chemin_du_reste, compter, court, ecrit, fichiers, lire, lire_catalogue, manquants,
    racine, verifier,
};
use outil::constantes::{Portee, lectures, usages};
use outil::reperer::{remplacer, reperer};

const USAGE: &str = "cargo run -q -p binome-langue --example textes -- <commande>
  liste [fichiers…]
  remplacer <fichiers…>
  manquants <langue>
  ajouter <langue> <fichier.json>
  verifier
  reste";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let fait = match args[..] {
        ["liste", ref l @ ..] => liste(l),
        ["remplacer", ref l @ ..] if !l.is_empty() => remplace(l),
        ["manquants", langue] => manquants(langue).map(|c| print!("{}", ecrit(&c))),
        ["ajouter", langue, f] => lire_catalogue(Path::new(f))
            .and_then(|c| ajouter(langue, c))
            .map(|dit| println!("{dit}")),
        ["verifier"] => match verifier() {
            Ok(l) if !l.is_empty() => Err(l.join("\n")),
            r => r.map(drop),
        },
        ["reste"] => compter()
            .and_then(|c| fs::write(chemin_du_reste(), ecrit(&c)).map_err(|e| e.to_string())),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match fait {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// Les fichiers nommés, d'ici ou de la racine du dépôt.
fn nommes(l: &[&str]) -> Result<Vec<(PathBuf, String)>, String> {
    l.iter()
        .map(|f| {
            let ici = PathBuf::from(f);
            let f = if ici.exists() { ici } else { racine().join(f) };
            let f = f
                .canonicalize()
                .map_err(|e| format!("{} : {e}", f.display()))?;
            let source = lire(&f)?;
            Ok((f, source))
        })
        .collect()
}

fn liste(l: &[&str]) -> Result<(), String> {
    let mut comptes = Vec::new();
    let (mut autos, mut mains) = (0, 0);
    for (f, source) in if l.is_empty() {
        fichiers()?
    } else {
        nommes(l)?
    } {
        let nom = court(&f);
        let trouves = reperer(&source).map_err(|e| format!("{nom} : {e}"))?;
        for r in &trouves {
            let texte = r.texte.replace('\n', "⏎");
            match r.pourquoi {
                None => println!("{nom}:{}  auto  {texte}", r.ligne),
                Some(p) => println!("{nom}:{}  main  {texte}  [{p}]", r.ligne),
            }
        }
        let auto = trouves.iter().filter(|r| r.pourquoi.is_none()).count();
        let main = trouves.len() - auto;
        autos += auto;
        mains += main;
        if !trouves.is_empty() {
            comptes.push(format!(
                "{:>5}  {nom} ({auto} auto, {main} main)",
                trouves.len()
            ));
        }
    }
    println!("\n{}", comptes.join("\n"));
    println!("{:>5}  en tout ({autos} auto, {mains} main)", autos + mains);
    Ok(())
}

/// Le dossier de la crate d'un fichier.
fn crate_de(f: &Path) -> Option<&Path> {
    f.ancestors().find(|d| d.join("Cargo.toml").exists())
}

fn remplace(l: &[&str]) -> Result<(), String> {
    let mut changes = Vec::new();
    for (f, source) in nommes(l)? {
        let neuf = remplacer(&source).map_err(|e| format!("{} : {e}", court(&f)))?;
        if neuf != source {
            fs::write(&f, &neuf).map_err(|e| e.to_string())?;
            println!("{} : fait", court(&f));
        }
        changes.push((f, neuf));
    }
    let mut a_faire = BTreeSet::new();
    let mut tous = None;
    for (f, source) in &changes {
        if source.contains("binome_langue")
            && let Some(d) = crate_de(f)
            && !lire(&d.join("Cargo.toml"))?.contains("\nbinome-langue.workspace")
        {
            a_faire.insert(format!(
                "{} : ajoute « binome-langue.workspace = true » aux dépendances",
                court(&d.join("Cargo.toml"))
            ));
        }
        for (nom, portee, ici) in usages(source).map_err(|e| format!("{} : {e}", court(f)))? {
            let mut lues: Vec<String> = ici.iter().map(|l| format!("{}:{l}", court(f))).collect();
            // Une constante privée se voit aussi des modules de son fichier.
            let dossier = match f.file_stem().and_then(|n| n.to_str()) {
                Some("mod" | "lib" | "main") => f.parent().unwrap_or(f).to_path_buf(),
                _ => f.with_extension(""),
            };
            if tous.is_none() {
                tous = Some(fichiers()?);
            }
            for (autre, s) in tous.iter().flatten() {
                let vue = match portee {
                    Portee::Partout => true,
                    Portee::Crate => crate_de(autre) == crate_de(f),
                    Portee::Module => autre.starts_with(&dossier),
                };
                if vue && autre != f {
                    let l = lectures(s, &nom).map_err(|e| format!("{} : {e}", court(autre)))?;
                    lues.extend(l.iter().map(|l| format!("{}:{l}", court(autre))));
                }
            }
            if !lues.is_empty() {
                a_faire.insert(format!(
                    "{nom} ({}) : son texte se lit avec dire : {}",
                    court(f),
                    lues.join(", ")
                ));
            }
        }
    }
    println!("\nÀ la main, avant cargo fmt :");
    for a in a_faire {
        println!("  {a}");
    }
    Ok(())
}
