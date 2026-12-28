//! Les outils du PC qui prennent une image de l'écran (voir
//! `docs/captures.md`), pour `binome capture` et le diagnostic.

use std::path::PathBuf;

use binome_langue::tr;
use serde::Deserialize;

use crate::detect::find_command;

const OUTILS: &str = include_str!("outils-capture.json");

/// Un outil de capture : une donnée, pas du code. Dans ses commandes,
/// `{fichier}` est l'image à écrire et `{selection}` ce qu'a écrit la commande
/// `selection`.
#[derive(Deserialize)]
pub struct Outil {
    pub id: String,
    pub name: String,
    /// Tous nécessaires.
    pub commands: Vec<String>,
    /// `wayland` ou `x11` si l'outil n'en sert qu'un.
    pub session: Option<String>,
    pub selection: Option<Vec<String>>,
    pub zone: Vec<String>,
    pub ecran: Vec<String>,
}

pub fn outils() -> Vec<Outil> {
    serde_json::from_str(OUTILS).expect("outils-capture.json est valide (testé)")
}

/// L'outil demandé, ou le premier installé qui sert cette session.
pub fn choisir<'a>(
    outils: &'a [Outil],
    voulu: Option<&str>,
    session: Option<&str>,
    dirs: &[PathBuf],
) -> Result<&'a Outil, String> {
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
        let outil = outils.iter().find(|o| o.id == id).ok_or_else(|| {
            let ids: Vec<&str> = outils.iter().map(|o| o.id.as_str()).collect();
            tr!("Outil inconnu : {id}. Outils connus : {}.", ids.join(", "))
        })?;
        if !installe(outil) {
            return Err(tr!(
                "{} n'est pas installé sur ce PC (il faut : {}).",
                outil.name,
                outil.commands.join(", ")
            ));
        }
        return Ok(outil);
    }
    outils
        .iter()
        .find(|o| sert(o) && installe(o))
        .ok_or_else(|| {
            let noms: Vec<&str> = outils
                .iter()
                .filter(|o| sert(o))
                .map(|o| o.name.as_str())
                .collect();
            tr!(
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

/// La session graphique de ce PC.
pub fn session_ici() -> Option<String> {
    session(
        std::env::var("XDG_SESSION_TYPE").ok(),
        std::env::var_os("WAYLAND_DISPLAY").is_some(),
    )
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    fn faux(dossier: &Path, nom: &str, script: &str) {
        let chemin = dossier.join(nom);
        std::fs::write(&chemin, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&chemin, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn message<T>(r: Result<T, String>) -> String {
        r.err().expect("une erreur")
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

    /// L'environnement est celui de tout le programme : ce test se relance dans
    /// un autre, qui n'a que ces variables.
    #[test]
    fn the_session_of_this_pc_is_read_in_its_environment() {
        const ATTENDUE: &str = "BINOME_ESSAI_SESSION";
        if let Ok(attendue) = std::env::var(ATTENDUE) {
            assert_eq!(session_ici().unwrap_or_default(), attendue);
            return;
        }
        for (xdg, wayland, attendue) in [
            (Some("x11"), None, "x11"),
            (None, Some("wayland-0"), "wayland"),
            (None, None, ""),
        ] {
            let sortie = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "ecran::tests::the_session_of_this_pc_is_read_in_its_environment",
                ])
                .env_remove("XDG_SESSION_TYPE")
                .env_remove("WAYLAND_DISPLAY")
                .env(ATTENDUE, attendue)
                .envs(xdg.map(|v| ("XDG_SESSION_TYPE", v)))
                .envs(wayland.map(|v| ("WAYLAND_DISPLAY", v)))
                .output()
                .unwrap();
            let dit = String::from_utf8_lossy(&sortie.stdout);
            assert!(sortie.status.success(), "{dit}");
            assert!(dit.contains("1 passed"), "{dit}");
        }
    }
}
