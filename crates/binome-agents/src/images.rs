//! Les images de conteneurs que Binome a construites (voir
//! `docs/entretien.md` § 1) : les reconnaître, les peser, les retirer.
//!
//! Une image n'est à Binome que si son nom est exactement un de ceux qu'il
//! donne (voir `container::image_tag`) ; toutes les autres restent invisibles
//! ici. Le retrait n'est jamais forcé : le moteur refuse une image qui sert.

use std::collections::HashSet;

use binome_langue::tr;

use crate::acp::AcpCommand;
use crate::catalog::CATALOG;
use crate::container::{Runtime, engine_output};

/// Une image de Binome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// Le nom que donne le moteur (`localhost/binome-opencode:0123456789ab`).
    pub nom: String,
    /// `opencode`, `recettes`, `documents`…
    pub sorte: String,
    pub octets: u64,
    /// Un conteneur, en marche ou non, en est fait.
    pub sert: bool,
}

/// Le nom court d'une image de Binome (`binome-opencode:0123456789ab`) et sa
/// sorte ; `None` : elle n'est pas à lui. Podman range les images construites
/// ici sous `localhost/`.
fn reconnaitre(nom: &str) -> Option<(&str, &str)> {
    let court = nom.strip_prefix("localhost/").unwrap_or(nom);
    let (sorte, empreinte) = court.strip_prefix("binome-")?.split_once(':')?;
    let connue = matches!(sorte, "recettes" | "documents")
        || CATALOG
            .iter()
            .any(|a| a.id == sorte && a.container.is_some());
    let hexa = |c: char| c.is_ascii_digit() || ('a'..='f').contains(&c);
    (connue && empreinte.len() == 12 && empreinte.chars().all(hexa)).then_some((court, sorte))
}

/// Le nom court d'une image de Binome, celui de [`crate::container::image_tag`].
pub fn nom_court(nom: &str) -> Option<&str> {
    reconnaitre(nom).map(|(court, _)| court)
}

async fn demander(moteur: &Runtime, args: &[&str]) -> Result<String, String> {
    engine_output(&AcpCommand {
        program: moteur.path.clone(),
        args: args.iter().map(|a| a.to_string()).collect(),
        env: vec![],
    })
    .await
}

/// Les images de Binome que garde ce moteur, dans l'ordre de leur nom.
pub async fn lister(moteur: &Runtime) -> Result<Vec<Image>, String> {
    let vues = demander(moteur, &["images", "--format", "{{.Repository}}:{{.Tag}}"]).await?;
    let mut noms: Vec<&str> = vues.lines().map(str::trim).collect();
    noms.retain(|n| reconnaitre(n).is_some());
    noms.sort_unstable();
    noms.dedup();
    if noms.is_empty() {
        return Ok(Vec::new());
    }
    let conteneurs = demander(moteur, &["ps", "-a", "--format", "{{.Image}}"]).await?;
    let servent: HashSet<&str> = conteneurs
        .lines()
        .filter_map(|l| nom_court(l.trim()))
        .collect();
    let mut images = Vec::new();
    for nom in noms {
        let (court, sorte) = reconnaitre(nom).expect("gardée plus haut");
        // Retirée entre-temps, elle ne compte plus.
        let Ok(taille) =
            demander(moteur, &["image", "inspect", "--format", "{{.Size}}", nom]).await
        else {
            continue;
        };
        images.push(Image {
            nom: nom.into(),
            sorte: sorte.into(),
            octets: taille.trim().parse().unwrap_or(0),
            sert: servent.contains(court),
        });
    }
    Ok(images)
}

/// Retire une image de Binome, sans jamais forcer.
pub async fn retirer(moteur: &Runtime, nom: &str) -> Result<(), String> {
    if reconnaitre(nom).is_none() {
        return Err(tr!("Cette image n'est pas à Binome.").into());
    }
    demander(moteur, &["image", "rm", nom])
        .await
        .map(|_| ())
        .map_err(|e| {
            tr!("Le moteur de conteneurs garde cette image, un conteneur s'en sert sans doute ({e}).")
        })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::container::RuntimeKind;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn only_the_exact_names_of_binome_are_recognised() {
        let court = "binome-opencode:0123456789ab";
        assert_eq!(nom_court(court), Some(court));
        assert_eq!(nom_court(&format!("localhost/{court}")), Some(court));
        for sorte in ["recettes", "documents", "claude-code"] {
            assert!(nom_court(&format!("binome-{sorte}:0123456789ab")).is_some());
        }
        for autre in [
            "binome-opencode:latest",
            "binome-opencode:0123456789a",
            "binome-opencode:0123456789abc",
            "binome-opencode:0123456789aB",
            "binome-opencode:0123456789ag",
            "binome-opencode",
            // Copilot n'a pas d'image.
            "binome-copilot:0123456789ab",
            "binome-moi:0123456789ab",
            "binome-:0123456789ab",
            "docker.io/binome-opencode:0123456789ab",
            "localhost/localhost/binome-opencode:0123456789ab",
            "monbinome-opencode:0123456789ab",
            "node:22-bookworm-slim",
            "",
        ] {
            assert_eq!(nom_court(autre), None, "{autre}");
        }
    }

    fn faux(d: &std::path::Path) -> Runtime {
        let path = d.join("podman");
        let script = r#"#!/bin/sh
d=$(dirname "$0")
echo "$*" >> "$d/log"
case "$1 $2" in
  "images --format") cat "$d/images" ;;
  "ps -a") cat "$d/servent" ;;
  "image inspect")
    case "$5" in *:ffffffffffff) exit 1 ;; *recettes*) echo "?" ;; *) echo 1500 ;; esac ;;
  "image rm") [ ! -e "$d/refuse" ] ;;
esac
"#;
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        Runtime {
            kind: RuntimeKind::Podman,
            path,
        }
    }

    #[tokio::test]
    async fn the_images_of_others_are_never_listed_nor_removed() {
        let d = tempfile::tempdir().unwrap();
        let ecrire = |n: &str, t: &str| std::fs::write(d.path().join(n), t).unwrap();
        let log = || std::fs::read_to_string(d.path().join("log")).unwrap();
        let moteur = faux(d.path());
        ecrire("images", "docker.io/library/node:22\n<none>:<none>\n");
        assert_eq!(lister(&moteur).await, Ok(vec![]));
        assert_eq!(log().lines().count(), 1, "rien à peser");
        let a = "localhost/binome-opencode:0123456789ab";
        let b = "localhost/binome-recettes:aaaaaaaaaaaa";
        ecrire(
            "images",
            &format!(
                "node:22\n{b}\n{a}\n{a}\nlocalhost/binome-recettes:ffffffffffff\nlocalhost/perso:1\n"
            ),
        );
        ecrire("servent", "node:22\nbinome-opencode:0123456789ab\n");
        let image = |nom: &str, sorte: &str, octets, sert| Image {
            nom: nom.into(),
            sorte: sorte.into(),
            octets,
            sert,
        };
        assert_eq!(
            lister(&moteur).await,
            Ok(vec![
                image(a, "opencode", 1500, true),
                image(b, "recettes", 0, false),
            ])
        );
        let err = retirer(&moteur, "node:22").await.unwrap_err();
        assert!(err.contains("pas à Binome"), "{err}");
        assert!(!log().contains("image rm"));
        assert_eq!(retirer(&moteur, b).await, Ok(()));
        assert!(log().ends_with(&format!("image rm {b}\n")), "sans forcer");
        ecrire("refuse", "");
        let err = retirer(&moteur, a).await.unwrap_err();
        assert!(err.contains("s'en sert sans doute"), "{err}");
    }

    #[tokio::test]
    async fn an_engine_that_fails_says_so() {
        let moteur = Runtime {
            kind: RuntimeKind::Docker,
            path: "/rien/docker".into(),
        };
        assert!(lister(&moteur).await.is_err());
    }
}
