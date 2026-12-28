//! Mesure un partage sur une copie d'un vrai dossier :
//! `cargo run --release -p binome-partage --example mesurer -- <dossier>`.
//! Le dossier donné n'est que lu.

use std::path::Path;
use std::time::Instant;

use binome_partage::{Arrivee, Depot, Limites};

fn temps<T>(quoi: &str, f: impl FnOnce() -> T) -> T {
    let debut = Instant::now();
    let r = f();
    println!("{quoi} : {} ms", debut.elapsed().as_millis());
    r
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = std::env::args().nth(1).ok_or("il faut un dossier")?;
    let essai = std::env::temp_dir().join(format!("binome-mesure-{}", std::process::id()));
    let ici = |nom: &str| essai.join(nom);
    let depot = Depot::ouvrir(&ici("depot"), Limites::default())?;
    let ecarts = temps("premier fil", || {
        depot.ouvrir_fil("source", Path::new(&source), &ici("projet"))
    })?;
    println!("  restés sur place : {}", ecarts.len());
    // La suite se passe dans cette copie.
    let depot = Depot::ouvrir(&ici("depot2"), Limites::default())?;
    let (projet, fil) = (ici("projet"), ici("fil"));
    depot.ouvrir_fil("a", &projet, &fil)?;
    std::thread::sleep(std::time::Duration::from_secs(4));
    temps("sauvegarde, tout relu", || depot.sauver("a", &fil))?;
    temps("sauvegarde sans changement", || depot.sauver("a", &fil))?;
    std::fs::write(fil.join("mesure.txt"), "x")?;
    temps("sauvegarde d'un fichier changé", || {
        depot.sauver("a", &fil)
    })?;
    temps("partage d'un fichier", || {
        depot.partager("a", &fil, &projet, "Mesure")
    })?;
    let autre = Depot::ouvrir(&ici("autre"), Limites::default())?;
    let mut flux = Vec::new();
    temps("envoi entier", || depot.envoyer("a", &[], &mut flux))?;
    println!("  {} octets", flux.len());
    temps("réception entière", || {
        autre.recevoir("a", Arrivee::Suite, &flux[..], u64::MAX >> 1)
    })?;
    temps("dossier refait", || autre.refaire("a", &ici("refait")))?;
    std::fs::write(fil.join("mesure.txt"), "y")?;
    depot.sauver("a", &fil)?;
    let mut suite = Vec::new();
    let connus = autre.connus()?;
    temps("envoi d'un fichier changé", || {
        depot.envoyer("a", &connus, &mut suite)
    })?;
    println!("  {} octets", suite.len());
    std::fs::remove_dir_all(&essai)?;
    Ok(())
}
