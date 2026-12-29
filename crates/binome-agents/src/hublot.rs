//! L'image d'un bureau Hublot (voir `docs/hublot.md` § 5 et 8) : ses sources
//! sont dans Binome, et elle se compile dans un conteneur, une fois par machine.

use std::time::Duration;

use crate::container::{self, RELAY, Runtime, fnv1a};

/// Compiler le programme du bureau demande de télécharger Rust.
const DELAI: Duration = Duration::from_secs(1800);

const CONTAINERFILE: &str = include_str!("../../../conteneurs/hublot/Containerfile");
/// Les réglages communs des crates ; voir [`cargo_toml`].
const CARGO: &str = include_str!("../../../Cargo.toml");

macro_rules! sources {
    ($($chemin:literal),* $(,)?) => {
        [$(($chemin, include_str!(concat!("../../../", $chemin)))),*]
    };
}

/// Ce que copie le `Containerfile`.
const SOURCES: [(&str, &str); 18] = sources![
    "conteneurs/hublot/Cargo.lock",
    "conteneurs/hublot/Cargo.toml",
    "conteneurs/hublot/build.rs",
    "conteneurs/hublot/demarrer.sh",
    "conteneurs/hublot/src/bureau.rs",
    "conteneurs/hublot/src/flux.rs",
    "conteneurs/hublot/src/main.rs",
    "conteneurs/hublot/src/video.rs",
    "conteneurs/hublot/src/x264.c",
    "crates/binome-hublot/Cargo.toml",
    "crates/binome-hublot/src/clavier.rs",
    "crates/binome-hublot/src/gestes.rs",
    "crates/binome-hublot/src/lib.rs",
    "crates/binome-hublot/src/messages.rs",
    "crates/binome-hublot/src/partage.rs",
    "crates/binome-hublot/src/qualite.rs",
    "crates/binome-hublot/src/touches.rs",
    "crates/binome-hublot/src/trames.rs",
];

/// Le `Cargo.toml` de la racine, sans les dépendances des autres crates : les
/// changer ne refait pas l'image.
fn cargo_toml() -> String {
    let mut dependances = false;
    let garder = |l: &&str| {
        if l.starts_with('[') {
            dependances = *l == "[workspace.dependencies]";
        }
        !dependances
            || l.starts_with('[')
            || l.starts_with("serde = ")
            || l.starts_with("serde_json = ")
    };
    CARGO
        .lines()
        .filter(garder)
        .map(|l| format!("{l}\n"))
        .collect()
}

/// L'image commune à tous les bureaux, et ce qu'il faut pour la construire.
fn base() -> (String, Vec<(&'static str, String)>) {
    let mut fichiers = vec![("Cargo.toml", cargo_toml())];
    fichiers.extend(SOURCES.map(|(chemin, texte)| (chemin, texte.to_string())));
    let contenu: String = fichiers
        .iter()
        .map(|(c, t)| format!("{c}\0{t}\0"))
        .collect();
    let empreinte = fnv1a(contenu.as_bytes());
    let texte = format!("{CONTAINERFILE}LABEL fr.binome.hublot={empreinte:016x}\n");
    (texte, fichiers)
}

/// L'image d'un bureau qui en demande plus : ses paquets, et le relais du réseau
/// filtré, qui tourne avec Node.
fn complete(base: &str, paquets: &[String], reseau: bool) -> String {
    let mut tous: Vec<&str> = paquets.iter().map(String::as_str).collect();
    let mut relais = String::new();
    if reseau {
        tous.extend(["ca-certificates", "nodejs"]);
        relais = format!(
            "COPY binome-relais.js /usr/local/bin/binome-relais\n\
             RUN chmod +x /usr/local/bin/binome-relais\n\
             LABEL fr.binome.relais={:016x}\n",
            fnv1a(RELAY.as_bytes())
        );
    }
    tous.sort_unstable();
    tous.dedup();
    format!(
        "FROM {base}\n\
         RUN apt-get update && apt-get install -y --no-install-recommends {} && rm -rf /var/lib/apt/lists/*\n\
         {relais}",
        tous.join(" ")
    )
}

/// L'image d'un bureau, construite si elle manque.
pub async fn ensure_hublot_image(
    runtime: &Runtime,
    paquets: &[String],
    reseau: bool,
    progress: impl Fn(&str),
) -> Result<String, String> {
    let (texte, fichiers) = base();
    let image =
        container::ensure_built_with(runtime, "hublot", &texte, &fichiers, &progress, DELAI)
            .await?;
    if paquets.is_empty() && !reseau {
        return Ok(image);
    }
    let texte = complete(&image, paquets, reseau);
    container::ensure_built_with(runtime, "hublot", &texte, &[], &progress, DELAI).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// Un fichier ajouté au bureau doit partir dans l'image.
    #[test]
    fn every_source_of_the_desktop_is_shipped() {
        let racine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for dossier in ["conteneurs/hublot/src", "crates/binome-hublot/src"] {
            for f in std::fs::read_dir(racine.join(dossier)).unwrap() {
                let nom = format!("{dossier}/{}", f.unwrap().file_name().to_string_lossy());
                assert!(SOURCES.iter().any(|(c, _)| *c == nom), "{nom}");
            }
        }
    }

    /// Le bureau se compile sans les autres crates de Binome.
    #[test]
    fn the_shared_crate_stands_alone() {
        let toml = include_str!("../../binome-hublot/Cargo.toml");
        let (_, dependances) = toml.split_once("\n[dependencies]\n").unwrap();
        assert!(!dependances.contains("binome"), "{dependances}");
    }

    /// Binome récrit les sources sans leurs droits.
    #[test]
    fn the_desktop_can_start() {
        assert!(CONTAINERFILE.contains("RUN chmod 755 /usr/local/bin/hublot-demarrer"));
    }

    #[test]
    fn the_shared_settings_forget_the_other_crates() {
        let t = cargo_toml();
        for voulu in [
            "[workspace]\n",
            "members = ",
            "edition = ",
            "\nserde = ",
            "\nserde_json = ",
        ] {
            assert!(t.contains(voulu), "{voulu} : {t}");
        }
        for autre in ["axum", "binome-core", "loro"] {
            assert!(!t.contains(autre), "{autre}");
        }
    }

    #[test]
    fn an_image_is_the_common_one_and_what_the_card_adds() {
        let (texte, fichiers) = base();
        assert!(texte.starts_with(CONTAINERFILE) && texte.contains("\nLABEL fr.binome.hublot="));
        assert_eq!(fichiers.len(), SOURCES.len() + 1);
        let p = ["gimp", "ca-certificates"].map(String::from);
        let t = complete("binome-hublot:1", &p, true);
        assert!(t.starts_with("FROM binome-hublot:1\nRUN "), "{t}");
        assert!(
            t.contains("--no-install-recommends ca-certificates gimp nodejs && rm"),
            "{t}"
        );
        assert!(t.contains("COPY binome-relais.js "), "{t}");
        let t = complete("b", &p[..1], false);
        assert!(
            t.contains(" gimp && rm") && !t.contains("relais") && !t.contains("nodejs"),
            "{t}"
        );
    }

    /// Un moteur qui n'a que les images qu'il a construites.
    #[tokio::test]
    async fn only_what_a_card_adds_is_built_apart() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("podman");
        let script = r#"#!/bin/sh
d=$(dirname "$0")
case "$1" in
  image) for i; do :; done; grep -qx "$i" "$d/images" ;;
  build) while [ "$1" != -t ]; do shift; done; echo "$2" >> "$d/images" ;;
esac
"#;
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(d.path().join("images"), "").unwrap();
        let moteur = Runtime::new(container::RuntimeKind::Podman, path);
        let faites = || std::fs::read_to_string(d.path().join("images")).unwrap();
        let nue = ensure_hublot_image(&moteur, &[], false, |_| {}).await;
        let nue = nue.unwrap();
        assert!(nue.starts_with("binome-hublot:"), "{nue}");
        assert_eq!(faites(), format!("{nue}\n"));
        let gimp = ["gimp".to_string()];
        for (paquets, reseau) in [(&gimp[..], false), (&[], true)] {
            let image = ensure_hublot_image(&moteur, paquets, reseau, |_| {}).await;
            let image = image.unwrap();
            assert_ne!(image, nue);
            assert_eq!(faites().lines().last(), Some(&*image));
        }
        assert_eq!(faites().lines().count(), 3);
    }
}
