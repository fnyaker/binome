//! La capture d'un aperçu : un Chromium sans fenêtre, dans un profil jetable,
//! charge la page et rend son image et sa console.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::LazyLock;
use std::time::Duration;

use binome_langue::tr;
use regex::Regex;
use tokio::process::Command;

use crate::navigateur::lieu::{Lieu, Photo, photographe};

/// Les navigateurs qui savent le faire, du plus probable au moins probable.
const NAVIGATEURS: [&str; 8] = [
    "chromium",
    "chromium-browser",
    "google-chrome-stable",
    "google-chrome",
    "chrome",
    "brave",
    "brave-browser",
    "microsoft-edge",
];
const DELAI: Duration = Duration::from_secs(45);
/// Au plus tant de messages de la console.
const MESSAGES: usize = 40;

/// Une ligne de console dans le journal de Chromium : `…INFO:CONSOLE:12] "…",
/// source: http://… (12)` ; un message peut tenir sur plusieurs lignes.
static CONSOLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)\[[^\]\n]*:CONSOLE[:(]\d+\)?\] "(.*?)", source: ([^\n]*) \((\d+)\)(?:\n|$)"#)
        .unwrap()
});

pub(super) struct Capture {
    pub(super) png: Vec<u8>,
    pub(super) console: Vec<String>,
}

/// Le premier navigateur trouvé dans `dossiers`.
pub(crate) fn navigateur(dossiers: &[PathBuf]) -> Option<PathBuf> {
    NAVIGATEURS
        .iter()
        .flat_map(|n| dossiers.iter().map(move |d| d.join(n)))
        .find(|p| p.is_file())
}

/// Les options de Chromium ; `domaines` : les seuls qu'il peut résoudre.
fn options(
    profil: &Path,
    image: &Path,
    (largeur, hauteur): (u32, u32),
    attente: Duration,
    domaines: Option<&[String]>,
) -> Vec<String> {
    let mut o = vec![
        "--headless".into(),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        "--disable-extensions".into(),
        "--disable-background-networking".into(),
        "--disable-component-update".into(),
        "--hide-scrollbars".into(),
        "--force-webrtc-ip-handling-policy=disable_non_proxied_udp".into(),
        format!("--user-data-dir={}", profil.display()),
        format!("--window-size={largeur},{hauteur}"),
        "--enable-logging=stderr".into(),
        // Le temps de la page avance d'un coup : ses minuteries passent.
        format!("--virtual-time-budget={}", attente.as_millis()),
        format!("--screenshot={}", image.display()),
    ];
    if let Some(domaines) = domaines {
        let mut regles = "MAP * ~NOTFOUND , EXCLUDE *.localhost".to_string();
        for d in domaines {
            regles.push_str(&format!(" , EXCLUDE {d} , EXCLUDE *.{d}"));
        }
        o.push(format!("--host-resolver-rules={regles}"));
    }
    o
}

/// Les messages de la console, dans l'ordre, sans l'adresse du billet.
fn console(journal: &str) -> Vec<String> {
    CONSOLE
        .captures_iter(journal)
        .take(MESSAGES)
        .map(|c| {
            let source = c[2].split_once(".localhost").map_or(&c[2], |(_, r)| {
                r.trim_start_matches(|c: char| c == ':' || c.is_ascii_digit())
            });
            format!("{} ({source}:{})", &c[1], &c[3])
        })
        .collect()
}

pub(super) async fn capturer(
    lieu: &Lieu,
    page: &Photo<'_>,
    taille: (u32, u32),
    attente: Duration,
) -> Result<Capture, String> {
    let rate = |e: std::io::Error| tr!("Capture impossible : {e}.");
    let dossier = tempfile::tempdir().map_err(rate)?;
    let image = dossier.path().join("apercu.png");
    let profil = dossier.path().join("profil");
    let (mut commande, garde) = match lieu {
        Lieu::Machine(programme) => {
            let mut c = Command::new(programme);
            c.args(options(&profil, &image, taille, attente, page.domaines))
                .arg(page.adresse);
            (c, None)
        }
        Lieu::Conteneur(c) => {
            // C'est le proxy qui choisit les domaines.
            let siennes =
                |profil: &Path, image: &Path| options(profil, image, taille, attente, None);
            let (c, garde) = photographe(c, page, siennes).await.map_err(rate)?;
            (c, Some(garde))
        }
    };
    let sortie = commande
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .output();
    let sortie = tokio::time::timeout(DELAI, sortie)
        .await
        .map_err(|_| tr!("Capture impossible : le navigateur n'a pas fini à temps.").to_string())?
        .map_err(rate)?;
    let journal = String::from_utf8_lossy(&sortie.stderr);
    let png = match garde {
        Some(_) => Some(sortie.stdout).filter(|p| !p.is_empty()),
        None => std::fs::read(&image).ok(),
    };
    let png = png.ok_or_else(|| {
        let fin: Vec<&str> = journal.lines().rev().take(3).collect();
        tr!(
            "Capture impossible : le navigateur n'a pas rendu d'image. {}",
            fin.into_iter().rev().collect::<Vec<_>>().join(" / ")
        )
    })?;
    Ok(Capture {
        png,
        console: console(&journal),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_console_is_read_in_the_browser_log() {
        let journal = "[1:2:1222/10.8:ERROR:dbus/bus.cc:405] Failed \"x\"\n\
            [1:1:1222/10.8:INFO:CONSOLE:1] \"début\nligne \"deux\"\", source: http://apercu-ab.localhost:7071/i.js?v=1 (12)\n\
            [1:1:1222/10.8:WARNING:x.cc(3)] autre\n\
            [1:1:1222/10.8:INFO:CONSOLE(7)] \"Uncaught Error: cassé\", source: http://x/ (7)\n";
        assert_eq!(
            console(journal),
            [
                "début\nligne \"deux\" (/i.js?v=1:12)",
                "Uncaught Error: cassé (http://x/:7)"
            ]
        );
        let long = "[1:INFO:CONSOLE:1] \"a\", source: b (1)\n".repeat(MESSAGES + 5);
        assert_eq!(console(&long).len(), MESSAGES);
    }

    #[test]
    fn a_filtered_browser_only_resolves_what_is_allowed() {
        let o = |d: Option<&[String]>| {
            options(
                Path::new("/p"),
                Path::new("/i.png"),
                (390, 844),
                Duration::from_millis(2500),
                d,
            )
        };
        let libre = o(None);
        assert!(!libre.iter().any(|a| a.contains("resolver")));
        for attendu in [
            "--user-data-dir=/p",
            "--window-size=390,844",
            "--virtual-time-budget=2500",
            "--screenshot=/i.png",
        ] {
            assert!(libre.iter().any(|a| a == attendu), "{attendu}");
        }
        assert_eq!(
            o(Some(&["exemple.fr".into()])).last().unwrap(),
            "--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE *.localhost , EXCLUDE exemple.fr , EXCLUDE *.exemple.fr"
        );
    }

    #[test]
    fn the_first_known_browser_is_taken() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let dossiers = [a.path().to_path_buf(), b.path().to_path_buf()];
        assert_eq!(navigateur(&dossiers), None);
        std::fs::write(a.path().join("brave"), "").unwrap();
        std::fs::create_dir(a.path().join("chromium")).unwrap();
        std::fs::write(b.path().join("chromium"), "").unwrap();
        assert_eq!(navigateur(&dossiers), Some(b.path().join("chromium")));
    }
}
