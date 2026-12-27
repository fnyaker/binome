//! L'écran d'une application à fenêtre (`binome-ecran.sh`), avec de faux
//! TigerVNC, openbox et xprop : ce qu'il lance, quand il est prêt, comment il
//! finit. Voir `docs/apercu.md` § 4.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use binome_agents::container::ECRAN;

fn programme(d: &Path, nom: &str, corps: &str) {
    let f = d.join(nom);
    std::fs::write(&f, format!("#!/bin/sh\n{corps}\n")).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Un dossier de faux programmes : l'écran 7, et une fenêtre dès que `vue`
/// existe.
fn faux(serveur: &str) -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    let ici = d.path().display();
    std::fs::write(d.path().join("ecran.sh"), ECRAN).unwrap();
    programme(
        d.path(),
        "Xvnc",
        &format!("echo \"$*\" > {ici}/xvnc; {serveur}"),
    );
    programme(
        d.path(),
        "openbox",
        &format!("echo \"$DISPLAY\" > {ici}/openbox; exec sleep 60"),
    );
    programme(
        d.path(),
        "xprop",
        &format!(
            "[ -e {ici}/vue ] && echo '_NET_CLIENT_LIST(WINDOW): window id # 0x200003' || echo '_NET_CLIENT_LIST(WINDOW): window id # '"
        ),
    );
    d
}

fn commande(d: &Path, chemin: &str, mots: &[&str]) -> Command {
    let mut c = Command::new("sh");
    c.arg(d.join("ecran.sh"))
        .arg(d.join("s"))
        .args(mots)
        .env("PATH", chemin)
        .env("WAYLAND_DISPLAY", "wayland-0")
        .env_remove("LANG")
        .env_remove("XMODIFIERS")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    c
}

fn chemin(d: &Path) -> String {
    format!("{}:{}", d.display(), std::env::var("PATH").unwrap())
}

fn texte(s: &Output) -> (Option<i32>, String, String) {
    let t = |v: &[u8]| String::from_utf8_lossy(v).trim().to_string();
    (s.status.code(), t(&s.stdout), t(&s.stderr))
}

#[test]
fn the_application_gets_a_screen_of_its_own() {
    let d = faux("echo 7 >&3; exec sleep 60");
    let mut lance = commande(
        d.path(),
        &chemin(d.path()),
        &["sh", "-c", "echo $DISPLAY-$WAYLAND_DISPLAY-$LIBGL_ALWAYS_SOFTWARE $LANG $XMODIFIERS; while [ ! -e \"$0/fini\" ]; do sleep 0.05; done; exit 4", d.path().to_str().unwrap()],
    )
    .spawn()
    .unwrap();
    let pret = d.path().join("s.prete");
    std::thread::sleep(Duration::from_millis(600));
    assert!(!pret.exists(), "pas encore de fenêtre");
    std::fs::write(d.path().join("vue"), "").unwrap();
    let debut = Instant::now();
    while !pret.exists() && debut.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(pret.exists(), "la fenêtre est là");
    assert!(lance.try_wait().unwrap().is_none());
    // Fermée, elle n'est plus là ; le programme, si.
    std::fs::remove_file(d.path().join("vue")).unwrap();
    let debut = Instant::now();
    while pret.exists() && debut.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!pret.exists(), "la fenêtre est fermée");
    assert!(lance.try_wait().unwrap().is_none());
    std::fs::write(d.path().join("fini"), "").unwrap();
    let (code, dit, erreur) = texte(&lance.wait_with_output().unwrap());
    assert_eq!(
        (code, dit.as_str()),
        (Some(4), ":7--1 C.UTF-8 @im=none"),
        "{erreur}"
    );
    let lu = |f: &str| std::fs::read_to_string(d.path().join(f)).unwrap();
    assert_eq!(lu("openbox").trim(), ":7");
    let args = lu("xvnc");
    let socket = d.path().join("s");
    for attendu in [
        "-SecurityTypes None",
        "-rfbport -1",
        "-nolisten tcp",
        "-nolisten local",
        &format!("-rfbunixpath {}", socket.display()),
    ] {
        assert!(args.contains(attendu), "{attendu} : {args}");
    }
}

#[test]
fn what_is_missing_is_named() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("ecran.sh"), ECRAN).unwrap();
    for nom in ["sh", "mktemp", "echo"] {
        let vrai = Command::new("sh")
            .args(["-c", &format!("command -v {nom}")])
            .output()
            .unwrap();
        let vrai = String::from_utf8(vrai.stdout).unwrap();
        if vrai.starts_with('/') {
            std::os::unix::fs::symlink(vrai.trim(), d.path().join(nom)).unwrap();
        }
    }
    programme(d.path(), "openbox", "");
    let s = Command::new("/bin/sh")
        .arg(d.path().join("ecran.sh"))
        .args(["s", "x"])
        .env("PATH", d.path())
        .output()
        .unwrap();
    let (code, _, erreur) = texte(&s);
    assert_eq!(code, Some(69));
    assert!(
        erreur.ends_with("Paquets Debian : tigervnc-standalone-server x11-utils."),
        "{erreur}"
    );
}

#[test]
fn a_screen_that_does_not_start_says_why() {
    let d = faux("echo 'Fatal server error' >&2; exit 1");
    let s = commande(d.path(), &chemin(d.path()), &["echo", "jamais"])
        .output()
        .unwrap();
    let (code, dit, erreur) = texte(&s);
    assert_eq!((code, dit.as_str()), (Some(70), ""));
    assert_eq!(
        erreur,
        "Fatal server error\nL'écran de l'application n'a pas démarré."
    );
}

#[test]
fn a_screen_without_its_window_manager_stops_and_says_why() {
    let d = faux("echo 7 >&3; exec sleep 60");
    programme(d.path(), "openbox", "echo 'pas de thème' >&2; exit 1");
    let s = commande(d.path(), &chemin(d.path()), &["sleep", "60"])
        .output()
        .unwrap();
    let (code, _, erreur) = texte(&s);
    assert_eq!(code, Some(70));
    assert_eq!(
        erreur,
        "pas de thème\nLe gestionnaire de fenêtres de l'écran s'est arrêté."
    );
}
