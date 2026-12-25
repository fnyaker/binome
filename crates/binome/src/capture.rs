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
use serde::{Deserialize, Serialize};

const ANNONCE: &str = ".moteur.json";
const OUTILS: &str = include_str!("outils-capture.json");
const ARRETE: &str = "Binome ne tourne pas : lance-le et ouvre un projet, puis recommence.";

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

/// Un outil de capture : une donnée, pas du code. Dans ses commandes,
/// `{fichier}` est l'image à écrire et `{selection}` ce qu'a écrit la commande
/// `selection`.
#[derive(Deserialize)]
struct Outil {
    id: String,
    name: String,
    /// Tous nécessaires.
    commands: Vec<String>,
    /// `wayland` ou `x11` si l'outil n'en sert qu'un.
    session: Option<String>,
    selection: Option<Vec<String>>,
    zone: Vec<String>,
    ecran: Vec<String>,
}

fn outils() -> Vec<Outil> {
    serde_json::from_str(OUTILS).expect("outils-capture.json est valide (testé)")
}

/// L'outil demandé, ou le premier installé qui sert cette session.
fn choisir<'a>(
    outils: &'a [Outil],
    voulu: Option<&str>,
    session: Option<&str>,
    dirs: &[PathBuf],
) -> anyhow::Result<&'a Outil> {
    let installe = |o: &Outil| o.commands.iter().all(|c| find_command(c, dirs).is_some());
    let sert = |o: &Outil| {
        let ici = (o.id == "screencapture") == cfg!(target_os = "macos");
        let bonne = match (o.session.as_deref(), session) {
            (Some(voulue), Some(session)) => voulue == session,
            _ => true,
        };
        ici && bonne
    };
    if let Some(id) = voulu {
        let outil = outils.iter().find(|o| o.id == id).with_context(|| {
            let ids: Vec<&str> = outils.iter().map(|o| o.id.as_str()).collect();
            format!("Outil inconnu : {id}. Outils connus : {}.", ids.join(", "))
        })?;
        if !installe(outil) {
            bail!(
                "{} n'est pas installé sur ce PC (il faut : {}).",
                outil.name,
                outil.commands.join(", ")
            );
        }
        return Ok(outil);
    }
    outils
        .iter()
        .find(|o| sert(o) && installe(o))
        .with_context(|| {
            let noms: Vec<&str> = outils
                .iter()
                .filter(|o| sert(o))
                .map(|o| o.name.as_str())
                .collect();
            format!(
                "Aucun outil de capture trouvé sur ce PC. Installe l'un de ceux-ci : {}. Ou envoie une image déjà prise : binome capture --fichier image.png.",
                noms.join(", ")
            )
        })
}

/// Le type de session graphique, s'il est connu.
fn session(xdg: Option<String>, wayland: bool) -> Option<String> {
    match xdg.as_deref() {
        Some("wayland" | "x11") => xdg,
        _ => wayland.then(|| "wayland".into()),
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
        format!(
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
    let annonce = std::fs::read(data.join(ANNONCE)).context(ARRETE)?;
    let moteur: Moteur = serde_json::from_slice(&annonce).context(ARRETE)?;
    let (octets, nom) = match &options.fichier {
        Some(f) => (
            std::fs::read(f).with_context(|| format!("lecture de {}", f.display()))?,
            f.file_name().unwrap_or_default().to_string_lossy().into(),
        ),
        None => {
            let session = session(
                std::env::var("XDG_SESSION_TYPE").ok(),
                std::env::var_os("WAYLAND_DISPLAY").is_some(),
            );
            let outils = outils();
            let outil = choisir(&outils, options.outil.as_deref(), session.as_deref(), dirs)?;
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
            Ok(f) => bail!("{e} L'image est gardée : {}.", f.display()),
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
        .context(ARRETE)?;
    if reponse.status() == reqwest::StatusCode::UNAUTHORIZED {
        bail!(ARRETE);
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
        Ok(projet) => format!("Capture jointe au message en cours de « {projet} »."),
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
    fn the_shipped_tools_write_the_requested_file() {
        let outils = outils();
        for o in &outils {
            for modele in [&o.zone, &o.ecran] {
                assert!(o.commands.contains(&modele[0]), "{}", o.id);
                assert_eq!(modele.last().unwrap(), "{fichier}", "{}", o.id);
            }
            assert_eq!(
                o.selection.is_some(),
                o.zone.iter().any(|m| m == "{selection}"),
                "{}",
                o.id
            );
            assert!(matches!(
                o.session.as_deref(),
                None | Some("wayland" | "x11")
            ));
        }
        let ids: Vec<&str> = outils.iter().map(|o| o.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "screencapture",
                "grim",
                "spectacle",
                "gnome-screenshot",
                "xfce4-screenshooter",
                "maim",
                "scrot"
            ]
        );
    }

    #[test]
    fn the_first_installed_tool_of_the_session_is_chosen() {
        let bin = tempfile::tempdir().unwrap();
        let dirs = [bin.path().to_path_buf()];
        let outils = outils();
        let choix = |voulu, session| choisir(&outils, voulu, session, &dirs).map(|o| &*o.id);

        let aucun = message(choix(None, None));
        assert!(aucun.contains("Aucun outil de capture"), "{aucun}");
        assert!(aucun.contains("grim et slurp, Spectacle"), "{aucun}");
        assert!(aucun.contains("--fichier"), "{aucun}");
        assert!(
            !aucun.contains("macOS"),
            "seulement ce qui marche ici : {aucun}"
        );
        let x11 = message(choix(None, Some("x11")));
        assert!(!x11.contains("grim") && x11.contains("maim"), "{x11}");

        faux(bin.path(), "grim", "");
        faux(bin.path(), "scrot", "");
        assert_eq!(choix(None, None).unwrap(), "scrot", "grim attend slurp");
        faux(bin.path(), "slurp", "");
        assert_eq!(choix(None, None).unwrap(), "grim");
        assert_eq!(choix(None, Some("wayland")).unwrap(), "grim");
        assert_eq!(choix(None, Some("x11")).unwrap(), "scrot");
        // Demandé : la session ne compte plus.
        assert_eq!(choix(Some("grim"), Some("x11")).unwrap(), "grim");
        assert_eq!(
            message(choix(Some("maim"), None)),
            "maim n'est pas installé sur ce PC (il faut : maim)."
        );
        assert!(message(choix(Some("rien"), None)).starts_with("Outil inconnu : rien."));
    }

    #[test]
    fn the_session_is_guessed_from_the_environment() {
        let s = |xdg: Option<&str>, wayland| session(xdg.map(Into::into), wayland);
        assert_eq!(s(Some("x11"), true).as_deref(), Some("x11"));
        assert_eq!(s(Some("wayland"), false).as_deref(), Some("wayland"));
        assert_eq!(s(Some("tty"), true).as_deref(), Some("wayland"));
        assert_eq!(s(None, true).as_deref(), Some("wayland"));
        assert_eq!(s(Some("tty"), false), None);
    }

    #[test]
    fn a_zone_goes_through_the_selection_and_giving_up_takes_nothing() {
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
            assert!(e.contains("grim et slurp a échoué"), "{e}");
        }
    }
}
