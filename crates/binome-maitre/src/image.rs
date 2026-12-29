//! L'image du conteneur de projet : l'image officielle de Podman, réglée pour
//! tourner sans aucun droit et sans réseau.

use std::path::Path;

use binome_agents::container::fnv1a;

use crate::{Commande, Moteur, commande, mots};

/// La version de Podman dans le conteneur de projet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Podman {
    /// Demande une machine aux groupes de contrôle v2.
    V6,
    /// La dernière à accepter les groupes de contrôle v1.
    V5,
}

impl Podman {
    /// Celle qui convient à la machine.
    pub fn pour(cgroups_v2: bool) -> Self {
        if cgroups_v2 { Podman::V6 } else { Podman::V5 }
    }

    /// Une étiquette qui ne change jamais de contenu.
    fn base(self) -> &'static str {
        match self {
            Podman::V6 => "quay.io/podman/stable:v6.2.1-immutable",
            Podman::V5 => "quay.io/podman/stable:v5.8.9-immutable",
        }
    }
}

/// Les fichiers copiés dans l'image.
const FICHIERS: [(&str, &str); 5] = [
    ("binome-maitre.sh", include_str!("image/binome-maitre.sh")),
    ("containers.conf", include_str!("image/containers.conf")),
    ("limites.conf", include_str!("image/limites.conf")),
    ("storage.conf", include_str!("image/storage.conf")),
    ("resolv.conf", include_str!("image/resolv.conf")),
];

/// Les appels système permis au conteneur avec Docker, dont le filtre d'office
/// refuse de créer un espace d'utilisateurs. C'est le filtre d'office de Podman
/// (projet containers-common, licence Apache 2.0) : il refuse tout le reste.
pub const SECCOMP: &str = include_str!("image/seccomp.json");

/// Le `Containerfile` de l'image.
pub fn containerfile(podman: Podman) -> String {
    // pas-un-texte : un Containerfile
    format!(
        r#"FROM {}
RUN dnf install -y --setopt=install_weak_deps=False iproute podman-compose socat util-linux && dnf clean all \
    && rm -rf /etc/containers/containers.conf.d /etc/containers/containers.rootless.conf.d /etc/containers/storage.rootful.conf.d /etc/containers/storage.rootless.conf.d \
    && mkdir -p /etc/containers/containers.conf.d /etc/containers/storage.rootful.conf.d /etc/binome /var/lib/shared/storage/overlay-images /var/lib/shared/storage/overlay-layers \
    && touch /var/lib/shared/storage/overlay-images/images.lock /var/lib/shared/storage/overlay-layers/layers.lock
COPY containers.conf /etc/containers/containers.conf.d/binome.conf
COPY limites.conf resolv.conf /etc/binome/
COPY storage.conf /etc/containers/storage.conf
# Podman 6 lit ce dossier en dernier ; Podman 5 ne le connaît pas.
COPY storage.conf /etc/containers/storage.rootful.conf.d/binome.conf
COPY binome-maitre.sh /usr/local/bin/binome-maitre
RUN printf 'root:0:65536\n' | tee /etc/subuid > /etc/subgid && chmod 755 /usr/local/bin/binome-maitre
# Sans quoi Podman 5 le répète dans la sortie de chaque sous-conteneur.
ENV PODMAN_IGNORE_CGROUPSV1_WARNING=1
USER root
ENTRYPOINT ["binome-maitre"]
CMD ["demarrer"]
"#,
        podman.base()
    )
}

/// `binome-maitre:<empreinte>` : l'image se refabrique quand un de ses fichiers
/// change, et seulement alors.
pub fn etiquette(podman: Podman) -> String {
    let mut tout = containerfile(podman);
    for (_, contenu) in FICHIERS {
        tout.push_str(contenu);
    }
    format!("binome-maitre:{:016x}", fnv1a(tout.as_bytes()))
}

/// Écrit dans `dossier` de quoi fabriquer l'image.
pub fn ecrire(dossier: &Path, podman: Podman) -> std::io::Result<()> {
    std::fs::write(dossier.join("Containerfile"), containerfile(podman))?;
    FICHIERS
        .iter()
        .try_for_each(|(nom, contenu)| std::fs::write(dossier.join(nom), contenu))
}

/// Fabrique l'image avec ce qu'[`ecrire`] a mis dans `dossier`.
pub fn construire(moteur: &Moteur, podman: Podman, dossier: &Path) -> Commande {
    let mut args = mots(["build", "-t", &etiquette(podman), "-f"]).to_vec();
    // `-f` : Docker ne cherche pas `Containerfile` tout seul.
    args.push(dossier.join("Containerfile").display().to_string());
    args.push(dossier.display().to_string());
    commande(moteur, args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::essais::{ligne, podman};

    #[test]
    fn podman_six_needs_the_second_version_of_control_groups() {
        assert_eq!(Podman::pour(true), Podman::V6);
        assert_eq!(Podman::pour(false), Podman::V5);
        assert!(containerfile(Podman::V6).starts_with("FROM quay.io/podman/stable:v6."));
        assert!(containerfile(Podman::V5).starts_with("FROM quay.io/podman/stable:v5."));
    }

    /// La réserve est lue sans pouvoir y écrire : un volume neuf reprend ce que
    /// l'image a là, sans quoi Podman refuse de lancer quoi que ce soit.
    #[test]
    fn an_empty_reserve_is_already_a_store() {
        let recette = containerfile(Podman::V6);
        for fichier in ["overlay-images/images.lock", "overlay-layers/layers.lock"] {
            assert!(
                recette.contains(&format!(" /var/lib/shared/storage/{fichier}")),
                "{fichier}"
            );
        }
    }

    #[test]
    fn every_copied_file_is_written() {
        let d = tempfile::tempdir().unwrap();
        ecrire(d.path(), Podman::V6).unwrap();
        let recette = std::fs::read_to_string(d.path().join("Containerfile")).unwrap();
        assert_eq!(recette, containerfile(Podman::V6));
        let copies: Vec<&str> = recette
            .lines()
            .filter_map(|l| l.strip_prefix("COPY "))
            .flat_map(|l| {
                let mut noms: Vec<&str> = l.split(' ').collect();
                noms.pop();
                noms
            })
            .collect();
        for nom in &copies {
            assert!(d.path().join(nom).metadata().unwrap().len() > 0, "{nom}");
        }
        for (nom, _) in FICHIERS {
            assert!(copies.contains(&nom), "{nom}");
        }
        assert!(ecrire(&d.path().join("absent"), Podman::V6).is_err());
    }

    #[test]
    fn the_image_is_named_after_its_content() {
        let nom = etiquette(Podman::V6);
        assert_eq!(nom, etiquette(Podman::V6));
        assert_ne!(nom, etiquette(Podman::V5));
        let empreinte = nom.strip_prefix("binome-maitre:").unwrap();
        assert_eq!(empreinte.len(), 16);
        // Un fichier copié compte autant que la recette.
        let seule = fnv1a(containerfile(Podman::V6).as_bytes());
        assert_ne!(empreinte, format!("{seule:016x}"));
        assert_eq!(
            ligne(&construire(&podman(), Podman::V6, Path::new("/t"))),
            format!("build -t {nom} -f /t/Containerfile /t")
        );
    }

    #[test]
    fn sub_containers_share_nothing_by_default() {
        let regles = FICHIERS[1].1;
        for regle in [
            "netns = \"private\"",
            "pidns = \"private\"",
            "http_proxy = false",
            "cgroups = \"disabled\"",
        ] {
            assert!(regles.contains(regle), "{regle}");
        }
        // Avec des limites, rien d'autre ne change.
        assert_eq!(
            FICHIERS[2].1,
            regles.replace("cgroups = \"disabled\"", "cgroups = \"enabled\"")
        );
    }

    #[test]
    fn the_filter_of_system_calls_refuses_by_default() {
        let filtre: serde_json::Value = serde_json::from_str(SECCOMP).unwrap();
        assert_eq!(filtre["defaultAction"], "SCMP_ACT_ERRNO");
    }
}
