//! `binome carte` (docs/sdk-cartes.md) : du gabarit au fichier à partager.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};

use serde_json::Value;

/// La commande, dans un dossier `ici`, avec un Binome installé en français.
fn commande(args: &[&str], ici: &Path) -> Command {
    let data = ici.join("donnees");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("reglages.json"), r#"{"language":"fr"}"#).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_binome"));
    c.arg("--data").arg(data).arg("carte").args(args);
    c.current_dir(ici);
    c
}

fn binome(args: &[&str], ici: &Path) -> Output {
    commande(args, ici).output().unwrap()
}

/// Un moteur d'essai, arrêté quoi qu'il arrive.
struct Essai(Child);

impl Drop for Essai {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Essaie la carte « jauge » ; un faux navigateur écrit l'adresse dans
/// `ouvert`.
fn essayer(ici: &Path, options: &[&str]) -> Essai {
    use std::os::unix::fs::PermissionsExt;
    let faux = ici.join("faux");
    std::fs::create_dir(&faux).unwrap();
    let texte = format!("#!/bin/sh\nprintf %s \"$1\" > '{}/ouvert'\n", ici.display());
    std::fs::write(faux.join("xdg-open"), texte).unwrap();
    let droits = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(faux.join("xdg-open"), droits).unwrap();
    let chemins = std::env::var("PATH").unwrap_or_default();
    Essai(
        commande(&["essayer", "jauge", "--port-essai", "0"], ici)
            .args(options)
            .env("PATH", format!("{}:{chemins}", faux.display()))
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    )
}

#[test]
fn the_help_is_in_the_language_of_the_settings() {
    let t = tempfile::tempdir().unwrap();
    let r = binome(&["--help"], t.path());
    assert!(r.status.success());
    let aide = String::from_utf8_lossy(&r.stdout).to_string();
    assert!(aide.contains("Prépare un dossier"), "{aide}");
}

#[test]
fn a_card_is_prepared_then_packed() {
    let t = tempfile::tempdir().unwrap();
    let r = binome(&["nouvelle", "jauge"], t.path());
    assert!(r.status.success());
    assert!(String::from_utf8_lossy(&r.stdout).contains("binome carte essayer"));
    let r = binome(&["nouvelle", "jauge"], t.path());
    assert!(!r.status.success());
    assert!(String::from_utf8_lossy(&r.stderr).contains("n'est pas vide"));

    assert!(binome(&["emballer", "jauge"], t.path()).status.success());
    let lu = std::fs::read(t.path().join("jauge.binome.json")).unwrap();
    let v: Value = serde_json::from_slice(&lu).unwrap();
    assert_eq!(v["modeles"][0]["nom"], "jauge");
    let r = binome(&["emballer", "jauge", "--sortie", "x.json"], t.path());
    assert!(r.status.success() && t.path().join("x.json").exists());

    std::fs::write(t.path().join("jauge/modele.json"), "{").unwrap();
    for action in ["emballer", "essayer"] {
        let r = binome(&[action, "jauge"], t.path());
        assert!(!r.status.success(), "{action}");
        assert!(String::from_utf8_lossy(&r.stderr).contains("modele.json illisible"));
    }
}

#[test]
fn a_trial_says_what_it_took_from_the_folder() {
    let t = tempfile::tempdir().unwrap();
    assert!(binome(&["nouvelle", "jauge"], t.path()).status.success());
    let mut essai = essayer(t.path(), &["--sans-navigateur"]);
    let mut lignes = BufReader::new(essai.0.stdout.take().unwrap()).lines();
    let mut attendre = |mot: &str| lignes.any(|l| l.unwrap().contains(mot));
    assert!(attendre("Carte à l'essai : http://127.0.0.1:"));
    std::fs::write(t.path().join("jauge/modele.json"), "{").unwrap();
    assert!(attendre("Pas mise à jour : modele.json illisible"));
    std::fs::write(
        t.path().join("jauge/modele.json"),
        r#"{"id":"b","nom":"B","version":2}"#,
    )
    .unwrap();
    assert!(attendre("Carte mise à jour."));
    assert!(!t.path().join("ouvert").exists(), "aucun navigateur");
}

#[cfg(target_os = "linux")]
#[test]
fn a_trial_opens_in_the_browser() {
    let t = tempfile::tempdir().unwrap();
    assert!(binome(&["nouvelle", "jauge"], t.path()).status.success());
    let mut essai = essayer(t.path(), &[]);
    let mut lignes = BufReader::new(essai.0.stdout.take().unwrap()).lines();
    let dit = lignes.find_map(|l| Some(l.unwrap().split_once("l'essai : ")?.1.to_string()));
    let ouvert = t.path().join("ouvert");
    for _ in 0..500 {
        if std::fs::read_to_string(&ouvert).is_ok_and(|lu| Some(lu) == dit) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("{dit:?} ne s'est pas ouvert");
}

/// Le gabarit s'écrit dans la langue de Binome ; sans réglage, en anglais.
#[test]
fn a_new_card_speaks_the_language_of_binome() {
    let t = tempfile::tempdir().unwrap();
    assert!(binome(&["nouvelle", "a"], t.path()).status.success());
    let r = Command::new(env!("CARGO_BIN_EXE_binome"))
        .arg("--data")
        .arg(t.path().join("vide"))
        .args(["carte", "nouvelle", "b"])
        .current_dir(t.path())
        .status()
        .unwrap();
    assert!(r.success());
    let html = |d: &str| std::fs::read_to_string(t.path().join(d).join("carte.html")).unwrap();
    assert!(html("a").contains(">Ajouter</button>"), "{}", html("a"));
    assert!(html("b").contains(">Add</button>"), "{}", html("b"));
}
