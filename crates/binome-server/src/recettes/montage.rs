//! Un service ne reçoit une partie du projet que par un sous-chemin de volume :
//! le moteur l'ouvre sans laisser un lien sortir du projet. Tous ne savent pas
//! le faire, et les plus vieux l'ignorent sans le dire.

use std::path::Path;
use std::process::Stdio;

use binome_agents::container::{Runtime, RuntimeKind};
use binome_agents::detect;
use binome_core::compose::Compose;
use binome_langue::tr;
use tokio::process::Command;

/// Les deux premiers nombres d'une version.
fn version(texte: &str) -> Option<(u32, u32)> {
    let debut = texte.find(|c: char| c.is_ascii_digit())?;
    let mut nombres = texte[debut..].split(|c: char| !c.is_ascii_digit());
    let mut lire = || nombres.next()?.parse().ok();
    Some((lire()?, lire()?))
}

/// Ce moteur et ce Compose, d'après ce qu'ils disent d'eux, savent-ils monter
/// un sous-chemin ?
fn sait_monter(moteur: RuntimeKind, sa_version: &str, compose: &str) -> bool {
    let au_moins = |texte: &str, v| version(texte).is_some_and(|lue| lue >= v);
    if let Some((_, suite)) = compose.split_once("podman-compose") {
        return au_moins(suite, (1, 6)) && au_moins(sa_version, (5, 4));
    }
    match moteur {
        RuntimeKind::Docker => au_moins(sa_version, (26, 0)),
        // Avant, il passait outre pour docker-compose.
        RuntimeKind::Podman => au_moins(sa_version, (6, 0)),
    }
}

async fn dire(programme: &Path, args: &[String]) -> String {
    let mut c = Command::new(programme);
    c.args(args).kill_on_drop(true).stdin(Stdio::null());
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    let Ok(enfant) = detect::spawn(&mut c).await else {
        return String::new();
    };
    let lu = enfant.wait_with_output().await;
    lu.map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// Refuse un fichier qui partage une partie du projet quand ce PC ne sait pas la
/// monter sans risque.
pub(crate) async fn verifier(
    compose: &Compose,
    moteur: &Runtime,
    programme: &Path,
    debut: &[String],
) -> Result<(), String> {
    let partiels = compose.partiels();
    if partiels.is_empty() {
        return Ok(());
    }
    let (nom, format) = match moteur.kind {
        RuntimeKind::Docker => ("Docker", "{{.Server.Version}}"),
        RuntimeKind::Podman => ("Podman", "{{.Client.Version}}"),
    };
    let sienne = ["version", "--format", format].map(String::from);
    let demande = moteur.commande(sienne.to_vec());
    let mut suite = debut.to_vec();
    suite.push("version".into());
    let (sienne, son_compose) = tokio::join!(
        dire(&demande.program, &demande.args),
        dire(programme, &suite)
    );
    if sait_monter(moteur.kind, &sienne, &son_compose) {
        return Ok(());
    }
    Err(tr!(
        "Ces services partagent une partie du projet ({}), et {nom} {} ne sait pas la garder fermée : il faut Docker 26, Podman 6, ou podman-compose 1.6 avec Podman 5.4. Sinon, partage le projet entier (« .:/app ») et choisis le dossier avec « working_dir ».",
        partiels.join(", "),
        sienne.trim(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compose(monte: &str) -> Compose {
        let monde = binome_core::compose::Monde {
            variables: &Default::default(),
            secrets: &[],
            chemin: &|c| Ok(c.into()),
            texte: &|_| Err("absent".into()),
        };
        let texte = format!("services: {{ web: {{ image: x, volumes: ['{monte}:/x'] }} }}");
        Compose::lire("c", &texte, &monde).unwrap()
    }

    #[tokio::test]
    async fn an_old_engine_is_asked_and_refused() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("moteur");
        // Podman 5.4 : assez pour podman-compose, trop peu pour docker-compose.
        let script = "#!/bin/sh\ncase \"$*\" in\n'version --format {{.Client.Version}}') echo 5.4.0 ;;\n'neuf version') echo podman-compose version 1.6.0 ;;\nesac\n";
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let moteur = Runtime::new(RuntimeKind::Podman, path.clone());
        let essai = async |monte: &str, avec: &str| {
            verifier(&compose(monte), &moteur, &path, &[avec.to_string()]).await
        };
        assert_eq!(essai("./src", "neuf").await, Ok(()));
        assert_eq!(essai(".", "vieux").await, Ok(()), "le projet entier");
        let dit = essai("./src", "vieux").await.unwrap_err();
        assert!(dit.contains("(web), et Podman 5.4.0 ne sait pas"), "{dit}");
    }

    /// Un moteur qu'on vient d'installer peut être encore tenu en écriture.
    #[tokio::test]
    async fn an_engine_still_being_written_is_asked_again() {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("moteur");
        let mut f = std::fs::File::create(&path).unwrap();
        f.write_all(b"#!/bin/sh\necho 6.0.0\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let lache = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(60));
            drop(f);
        });
        assert_eq!(dire(&path, &[]).await, "6.0.0\n");
        lache.join().unwrap();
    }

    #[test]
    fn only_a_recent_engine_mounts_a_part_of_the_project() {
        use RuntimeKind::{Docker, Podman};
        let dc = "Docker Compose version v5.8.1";
        let pc = |v: &str| format!("podman-compose version {v}\npodman version 9.9.9");
        for (moteur, version, compose, sait) in [
            (Docker, "29.10.2", dc, true),
            (Docker, "26.0.0", dc, true),
            (Docker, "25.9.9", dc, false),
            (Docker, "", dc, false),
            (Docker, "26", dc, false),
            (Podman, "6.0.0", dc, true),
            (Podman, "5.8.6", dc, false),
            (Podman, "5.4.0", &pc("1.6.0"), true),
            (Podman, "5.3.9", &pc("1.6.0"), false),
            (Podman, "6.1.0", &pc("1.5.0"), false),
        ] {
            assert_eq!(
                sait_monter(moteur, version, compose),
                sait,
                "{version} {compose}"
            );
        }
    }
}
