//! L'image du serveur se construit à part du reste de la CI : ce que le
//! programme embarque hors de `crates/` doit y être copié, sinon la version ne
//! se publie pas (voir docs/installation-serveur.md § 8).

use std::path::{Path, PathBuf};

fn sources(dossier: &Path, vues: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dossier).unwrap() {
        let chemin = e.unwrap().path();
        if chemin.is_dir() {
            sources(&chemin, vues);
        } else if chemin.extension().is_some_and(|x| x == "rs") {
            vues.push(chemin);
        }
    }
}

/// `chemin` est-il l'un de ces chemins, ou dedans ?
fn dans<'a>(chemin: &str, mut ou: impl Iterator<Item = &'a str>) -> bool {
    ou.any(|d| Path::new(chemin).starts_with(d))
}

#[test]
fn l_image_du_serveur_a_tout_ce_que_le_programme_embarque() {
    let racine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let lire = |chemin: &str| std::fs::read_to_string(racine.join(chemin)).unwrap();
    let recette = lire("conteneurs/serveur/Containerfile");
    let etape = recette.split("AS programme\n").nth(1).unwrap();
    let etape = etape.split("\nFROM ").next().unwrap();
    let copies: Vec<&str> = etape
        .lines()
        .filter_map(|l| l.strip_prefix("COPY "))
        .flat_map(|l| l.split(' ').rev().skip(1))
        .collect();
    let ignore = lire("conteneurs/serveur/Containerfile.dockerignore");
    let (admis, exclus): (Vec<&str>, Vec<&str>) = ignore
        .lines()
        .filter(|l| *l != "**")
        .partition(|l| l.starts_with('!'));

    let mut fichiers = Vec::new();
    for e in std::fs::read_dir(racine.join("crates")).unwrap() {
        let src = e.unwrap().path().join("src");
        if src.is_dir() {
            sources(&src, &mut fichiers);
        }
    }
    let mut vus = 0;
    for fichier in fichiers {
        let code = std::fs::read_to_string(&fichier).unwrap();
        // Les essais ne sont pas dans le programme.
        let code = code.split("#[cfg(test)]\nmod ").next().unwrap();
        if !code.contains("include_") {
            continue;
        }
        for mot in code.split('"').skip(1).step_by(2) {
            let chemin = mot.trim_start_matches("../");
            let dehors = ["conteneurs/", "installation/", "plugins/", "web/"];
            if !dehors.iter().any(|d| chemin.starts_with(d)) || !racine.join(chemin).is_file() {
                continue;
            }
            vus += 1;
            let ou = fichier.display();
            assert!(
                dans(chemin, copies.iter().copied()),
                "{chemin}, pour {ou} : pas copié par conteneurs/serveur/Containerfile"
            );
            assert!(
                dans(chemin, admis.iter().map(|l| &l[1..]))
                    && !dans(chemin, exclus.iter().copied()),
                "{chemin}, pour {ou} : écarté par Containerfile.dockerignore"
            );
        }
    }
    assert!(vus > 15, "{vus} fichiers vus");
}
