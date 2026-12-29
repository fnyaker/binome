//! `binome capture` : une image de l'écran prise hors du navigateur, jointe au
//! message en cours du projet ouvert (voir `docs/captures.md`).
//!
//! La commande est faite pour un raccourci du bureau. Elle trouve le moteur par
//! son annonce (`.moteur.json`, dans le dossier des projets, lisible par
//! l'humain seul), prend l'image avec un outil du PC décrit dans
//! `outils-capture.json`, et la lui confie : rien ne part à un agent.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, bail};
use binome_agents::detect::find_command;
use binome_agents::ecran::{Outil, choisir, outils, session_ici};
use binome_langue::{dire, texte, tr};
use serde::{Deserialize, Serialize};

const ANNONCE: &str = ".moteur.json";
const ARRETE: &str = texte!("Binome ne tourne pas : lance-le et ouvre un projet, puis recommence.");

#[derive(clap::Args)]
pub struct Options {
    /// Capturer tout l'écran au lieu de choisir une zone.
    #[arg(long)]
    ecran: bool,

    /// Outil de capture à utiliser (grim, spectacle, gnome-screenshot…). Par
    /// défaut : le premier trouvé.
    #[arg(long)]
    outil: Option<String>,

    /// Envoyer cette image au lieu de capturer l'écran.
    #[arg(long, conflicts_with_all = ["ecran", "outil"])]
    fichier: Option<PathBuf>,

    /// Projet ouvert à qui l'envoyer, par son nom ou son id. Par défaut : celui
    /// que tu regardes.
    #[arg(long, default_value = "")]
    projet: String,
}

/// Ce que le moteur qui tourne dit de lui, dans le dossier des projets.
#[derive(Serialize, Deserialize)]
struct Moteur {
    port: u16,
    token: String,
}

/// L'annonce du moteur ; elle disparaît avec lui.
pub struct Annonce(PathBuf);

impl Annonce {
    /// Écrite d'un coup, avec les droits de l'humain seul (`tempfile`).
    pub fn ecrire(data: &Path, port: u16, token: &str) -> anyhow::Result<Annonce> {
        let chemin = data.join(ANNONCE);
        let fichier = tempfile::NamedTempFile::new_in(data)?;
        let token = token.to_string();
        serde_json::to_writer(&fichier, &Moteur { port, token })?;
        fichier.persist(&chemin)?;
        Ok(Annonce(chemin))
    }
}

impl Drop for Annonce {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Prépare une commande de l'outil, trouvée dans `dirs`.
fn commande(modele: &[String], fichier: &str, selection: &str, dirs: &[PathBuf]) -> Command {
    let mots = modele.iter().map(|m| match m.as_str() {
        "{fichier}" => fichier,
        "{selection}" => selection,
        mot => mot,
    });
    let mots: Vec<&str> = mots.collect();
    let programme = find_command(mots[0], dirs).unwrap_or_else(|| mots[0].into());
    let mut c = Command::new(programme);
    c.args(&mots[1..]).stdin(Stdio::null());
    c
}

/// Prend l'image avec `outil`. Une sélection abandonnée n'écrit rien.
fn prendre(outil: &Outil, ecran: bool, dirs: &[PathBuf]) -> anyhow::Result<Vec<u8>> {
    let dossier = tempfile::tempdir()?;
    let fichier = dossier.path().join("capture.png");
    let chemin = fichier.to_string_lossy();
    let rate = || {
        tr!(
            "Aucune image : sélection abandonnée, ou {} a échoué (essaie un autre --outil).",
            outil.name
        )
    };
    let mut choix = String::new();
    if let (false, Some(modele)) = (ecran, &outil.selection) {
        let sortie = commande(modele, &chemin, "", dirs)
            .stderr(Stdio::inherit())
            .output()
            .with_context(rate)?;
        choix = String::from_utf8_lossy(&sortie.stdout).trim().to_string();
        if !sortie.status.success() || choix.is_empty() {
            bail!(rate());
        }
    }
    let modele = if ecran { &outil.ecran } else { &outil.zone };
    let statut = commande(modele, &chemin, &choix, dirs)
        .stdout(Stdio::null())
        .status()
        .with_context(rate)?;
    let octets = std::fs::read(&fichier).unwrap_or_default();
    if !statut.success() || octets.is_empty() {
        bail!(rate());
    }
    Ok(octets)
}

/// Lit l'annonce, prend l'image et la confie au moteur : le nom du projet.
async fn capturer(options: &Options, data: &Path, dirs: &[PathBuf]) -> anyhow::Result<String> {
    let annonce = std::fs::read(data.join(ANNONCE)).context(dire(ARRETE))?;
    let moteur: Moteur = serde_json::from_slice(&annonce).context(dire(ARRETE))?;
    let (octets, nom) = match &options.fichier {
        Some(f) => (
            std::fs::read(f).with_context(|| tr!("lecture de {}", f.display()))?,
            f.file_name().unwrap_or_default().to_string_lossy().into(),
        ),
        None => {
            let outils = outils();
            let outil = choisir(
                &outils,
                options.outil.as_deref(),
                session_ici().as_deref(),
                dirs,
            )
            .map_err(anyhow::Error::msg)?;
            (
                prendre(outil, options.ecran, dirs)?,
                "capture.png".to_string(),
            )
        }
    };
    match confier(&moteur, &options.projet, &nom, octets.clone()).await {
        Ok(projet) => Ok(projet),
        // L'image vient d'être prise : elle ne se perd pas.
        Err(e) if options.fichier.is_none() => match garder(&octets) {
            Ok(f) => bail!("{}", tr!("{e} L'image est gardée : {}.", f.display())),
            Err(_) => Err(e),
        },
        Err(e) => Err(e),
    }
}

/// Garde une image que le moteur n'a pas prise, dans le dossier temporaire.
fn garder(octets: &[u8]) -> anyhow::Result<PathBuf> {
    let (mut fichier, chemin) = tempfile::Builder::new()
        .prefix("capture-binome-")
        .suffix(".png")
        .tempfile()?
        .keep()?;
    fichier.write_all(octets)?;
    Ok(chemin)
}

/// Envoie l'image au moteur ; rend le nom du projet qui l'a reçue.
async fn confier(
    moteur: &Moteur,
    projet: &str,
    nom: &str,
    octets: Vec<u8>,
) -> anyhow::Result<String> {
    // Jamais par un proxy : le jeton et l'image restent sur la machine.
    let reponse = reqwest::Client::builder()
        .no_proxy()
        .build()?
        .post(format!("http://127.0.0.1:{}/api/captures", moteur.port))
        .query(&[("nom", nom), ("projet", projet)])
        .header("x-binome-token", &moteur.token)
        .body(octets)
        .send()
        .await
        .context(dire(ARRETE))?;
    if reponse.status() == reqwest::StatusCode::UNAUTHORIZED {
        bail!(dire(ARRETE));
    }
    if !reponse.status().is_success() {
        bail!(reponse.text().await?);
    }
    #[derive(Deserialize)]
    struct Recue {
        projet: String,
    }
    Ok(reponse.json::<Recue>().await?.projet)
}

/// La commande : le résultat s'affiche et, lancée par un raccourci du bureau
/// (donc sans terminal), passe aussi par une notification si le PC sait faire.
pub async fn lancer(options: Options, data: &Path) -> anyhow::Result<()> {
    let dirs = binome_agents::detect::search_dirs();
    let resultat = capturer(&options, data, &dirs).await;
    let texte = match &resultat {
        Ok(projet) => tr!("Capture jointe au message en cours de « {projet} »."),
        Err(e) => e.to_string(),
    };
    if !std::io::stderr().is_terminal()
        && let Some(notifier) = find_command("notify-send", &dirs)
    {
        let _ = Command::new(notifier).args(["Binome", &texte]).status();
    }
    resultat?;
    println!("{texte}");
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn faux(dossier: &Path, nom: &str, script: &str) {
        let chemin = dossier.join(nom);
        std::fs::write(&chemin, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&chemin, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn message<T>(r: anyhow::Result<T>) -> String {
        r.err().expect("une erreur").to_string()
    }

    #[test]
    fn a_zone_goes_through_the_selection_and_giving_up_takes_nothing() {
        let _seul = crate::PROGRAMMES.lock().unwrap_or_else(|e| e.into_inner());
        let bin = tempfile::tempdir().unwrap();
        let dirs = [bin.path().to_path_buf()];
        let outils = outils();
        let grim = outils.iter().find(|o| o.id == "grim").unwrap();
        faux(bin.path(), "slurp", "echo '10,20 30x40'");
        faux(
            bin.path(),
            "grim",
            "for f; do :; done\nprintf '%s|' \"$@\" > \"$f\"",
        );
        let lu = |ecran| String::from_utf8(prendre(grim, ecran, &dirs).unwrap()).unwrap();
        let zone = lu(false);
        assert!(zone.starts_with("-g|10,20 30x40|/"), "{zone}");
        assert!(zone.ends_with("/capture.png|"), "{zone}");
        assert!(lu(true).starts_with('/'), "tout l'écran, sans sélection");

        // Échap : slurp échoue, ou ne dit rien.
        for script in ["echo '10,20 30x40'; exit 1", "exit 0"] {
            faux(bin.path(), "slurp", script);
            let e = message(prendre(grim, false, &dirs));
            assert!(e.contains("sélection abandonnée"), "{e}");
        }
        // L'outil échoue, ou n'écrit rien.
        for script in ["for f; do :; done\necho x > \"$f\"; exit 1", "exit 0"] {
            faux(bin.path(), "grim", script);
            let e = message(prendre(grim, true, &dirs));
            assert!(e.contains("grim + slurp a échoué"), "{e}");
        }
    }
}
