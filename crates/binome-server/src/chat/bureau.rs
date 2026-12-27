//! Une application à fenêtre ouverte sur le bureau de l'humain (voir
//! `docs/apercu.md` § 4) : ce que son conteneur reçoit de la session du PC.
//! Rien de tout cela sans le réglage « Applications à fenêtre ».

use std::path::{Path, PathBuf};

/// Où le conteneur trouve les sockets de la session.
const DEDANS: &str = "/run/bureau";
const X11: &str = "/tmp/.X11-unix";
/// Le processeur graphique.
const GPU: &str = "/dev/dri";

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Bureau {
    /// Des valeurs de `-v`.
    pub(super) volumes: Vec<String>,
    pub(super) env: Vec<String>,
    pub(super) appareils: Vec<String>,
}

/// Ce que la session du PC donne : `var` lit son environnement, `existe`
/// regarde ses fichiers.
pub(super) fn ouvrir(
    x11: bool,
    var: impl Fn(&str) -> Option<String>,
    existe: impl Fn(&Path) -> bool,
) -> Result<Bureau, String> {
    let var = |n: &str| var(n).filter(|v| !v.is_empty());
    let mut b = Bureau::default();
    let session = var("XDG_RUNTIME_DIR").map(PathBuf::from);
    // Un nom, ou un chemin complet.
    let wayland = var("WAYLAND_DISPLAY").and_then(|w| match w.starts_with('/') {
        true => Some(PathBuf::from(w)),
        false => Some(session.as_ref()?.join(w)),
    });
    if let Some(w) = wayland.filter(|w| existe(w)) {
        b.volumes
            .push(format!("{}:{DEDANS}/wayland-0", w.display()));
        b.env.push("WAYLAND_DISPLAY=wayland-0".into());
    }
    if x11 && let Some(ecran) = var("DISPLAY") {
        // « :0 » ou « :0.1 » ; un écran d'un autre PC n'a pas de socket.
        let numero = ecran.strip_prefix(':').unwrap_or_default();
        let numero = numero.split('.').next().unwrap_or_default();
        let socket = PathBuf::from(format!("{X11}/X{numero}"));
        if !numero.is_empty() && existe(&socket) {
            b.volumes.push(format!("{0}:{0}", socket.display()));
            b.env.push(format!("DISPLAY={ecran}"));
            if let Some(a) = var("XAUTHORITY").filter(|a| existe(Path::new(a))) {
                b.volumes.push(format!("{a}:{DEDANS}/xauthority:ro"));
                b.env.push(format!("XAUTHORITY={DEDANS}/xauthority"));
            }
        }
    }
    if b.volumes.is_empty() {
        return Err(format!(
            "Binome ne trouve pas ton bureau{} : ouvre-le depuis ta session, ou laisse les applications à fenêtre dans la carte Aperçu (Réglages, « Applications à fenêtre »).",
            if x11 {
                ""
            } else {
                " Wayland (X11 demande un accord à part)"
            }
        ));
    }
    b.env.push(format!("XDG_RUNTIME_DIR={DEDANS}"));
    if let Some(son) = session
        .map(|s| s.join("pulse/native"))
        .filter(|s| existe(s))
    {
        b.volumes
            .push(format!("{}:{DEDANS}/pulse/native", son.display()));
        b.env
            .push(format!("PULSE_SERVER=unix:{DEDANS}/pulse/native"));
    }
    if existe(Path::new(GPU)) {
        b.appareils.push(GPU.into());
    }
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn avec(x11: bool, vars: &[(&str, &str)], fichiers: &[&str]) -> Result<Bureau, String> {
        ouvrir(
            x11,
            |n| vars.iter().find(|v| v.0 == n).map(|v| v.1.to_string()),
            |f| fichiers.iter().any(|x| Path::new(x) == f),
        )
    }

    const SESSION: [(&str, &str); 4] = [
        ("XDG_RUNTIME_DIR", "/run/user/1000"),
        ("WAYLAND_DISPLAY", "wayland-1"),
        ("DISPLAY", ":0.0"),
        ("XAUTHORITY", "/h/.Xauthority"),
    ];
    const TOUT: [&str; 5] = [
        "/run/user/1000/wayland-1",
        "/run/user/1000/pulse/native",
        "/tmp/.X11-unix/X0",
        "/h/.Xauthority",
        "/dev/dri",
    ];

    #[test]
    fn a_window_on_the_desktop_gets_wayland_sound_and_graphics() {
        let b = avec(false, &SESSION, &TOUT).unwrap();
        assert_eq!(
            b.volumes,
            [
                "/run/user/1000/wayland-1:/run/bureau/wayland-0",
                "/run/user/1000/pulse/native:/run/bureau/pulse/native"
            ]
        );
        assert_eq!(
            b.env,
            [
                "WAYLAND_DISPLAY=wayland-0",
                "XDG_RUNTIME_DIR=/run/bureau",
                "PULSE_SERVER=unix:/run/bureau/pulse/native"
            ]
        );
        assert_eq!(b.appareils, ["/dev/dri"]);
        // Une socket nommée en entier, sans son ni processeur graphique.
        let b = avec(false, &[("WAYLAND_DISPLAY", "/w/s")], &["/w/s"]).unwrap();
        assert_eq!(b.volumes, ["/w/s:/run/bureau/wayland-0"]);
        assert!(b.appareils.is_empty());
    }

    #[test]
    fn x11_only_comes_with_its_own_consent() {
        let b = avec(true, &SESSION, &TOUT).unwrap();
        assert!(
            b.volumes
                .contains(&"/tmp/.X11-unix/X0:/tmp/.X11-unix/X0".into())
        );
        assert!(
            b.volumes
                .contains(&"/h/.Xauthority:/run/bureau/xauthority:ro".into())
        );
        assert!(b.env.contains(&"DISPLAY=:0.0".into()));
        assert!(b.env.contains(&"XAUTHORITY=/run/bureau/xauthority".into()));
        let seul = [("DISPLAY", ":1")];
        let b = avec(true, &seul, &["/tmp/.X11-unix/X1"]).unwrap();
        assert_eq!(b.env, ["DISPLAY=:1", "XDG_RUNTIME_DIR=/run/bureau"]);
        let e = avec(false, &seul, &["/tmp/.X11-unix/X1"]).unwrap_err();
        assert!(e.contains("Wayland (X11 demande un accord à part)"), "{e}");
    }

    #[test]
    fn without_a_session_nothing_opens() {
        for vars in [
            &[][..],
            &[("DISPLAY", "autre:0")],
            &[("DISPLAY", ":")],
            &[("WAYLAND_DISPLAY", "w")],
        ] {
            let e = avec(true, vars, &["/tmp/.X11-unix/X", "w"]).unwrap_err();
            assert!(e.starts_with("Binome ne trouve pas ton bureau : "), "{e}");
        }
        assert!(avec(true, &SESSION, &[]).is_err());
    }
}
