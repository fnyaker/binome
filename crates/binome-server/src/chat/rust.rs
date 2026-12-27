//! Où se compilent les modules Rust des cartes (voir `docs/rust.md`) :
//! toujours dans un conteneur, sans les secrets ni les dossiers du projet, et
//! sans réseau, sauf pour prendre les crates que l'humain a permises.

use std::path::Path;
use std::sync::Arc;

use binome_agents::container;
use binome_core::recettes::{Outil, Recettes};
use binome_store::reseau::NetworkMode;
use binome_store::settings::ContainerPref;
use tokio::process::Command;

use super::recettes::RECETTES;
use super::reseau::NetworkPolicy;
use super::{Chat, resources, runtime_choice};
use crate::reseau::Gate;

/// Une compilation prête à partir.
pub(crate) struct Compilation {
    pub(crate) commande: Command,
    /// Ce qui retire le conteneur s'il dure trop.
    pub(crate) retirer: Command,
    /// Le réseau filtré, ouvert tant qu'elle tourne.
    pub(crate) _porte: Option<Gate>,
}

/// L'image où la chaîne Rust est installée : celle d'une recette qui la demande.
pub(crate) fn image_rust() -> Recettes {
    Recettes {
        outils: vec![Outil::Rust],
        ..Recettes::vides()
    }
}

impl Chat {
    /// Les crates permises dans le projet, et la place des compilations en Mio.
    pub(crate) fn reglages_rust(&self) -> (Vec<String>, u32) {
        self.effective_project()
            .map(|e| (e.rust_crates, e.rust_cache_mb))
            .unwrap_or_default()
    }

    /// Où se gardent les modules du projet et ce qu'il faut pour les compiler.
    pub(crate) fn dossier_rust(&self) -> std::path::PathBuf {
        crate::rust::dossier(&self.inner.store, &self.inner.project_id)
    }

    /// Prépare `programme` dans l'image Rust : `sources` en lecture seule,
    /// `home` gardé d'une fois à l'autre.
    pub(crate) async fn preparer_rust(
        &self,
        sources: &Path,
        home: &Path,
        programme: Vec<String>,
        reseau: bool,
    ) -> Result<Compilation, String> {
        let inner = &self.inner;
        let effective = self.effective_project().ok_or("Projet illisible.")?;
        // Les crates sont du code d'ailleurs : jamais sur le PC, même quand
        // les agents y travaillent.
        let pref = match effective.containers {
            ContainerPref::Off => ContainerPref::Auto,
            p => p,
        };
        let moteurs = container::find_runtimes(&inner.agents.search_dirs());
        let moteur = container::pick(&moteurs, runtime_choice(pref))
            .ok()
            .flatten()
            .ok_or(
                "Compiler du Rust demande Podman ou Docker, et aucun n'est installé sur ce PC.",
            )?;
        let image = container::ensure_recettes_image(&moteur, &image_rust(), |_| {}).await?;
        let rate = |e: std::io::Error| format!("Conteneur de compilation : {e}.");
        let (network, porte) = match (reseau, effective.network) {
            (false, _) => (container::NetworkPlan::Off, None),
            (true, NetworkMode::Unlimited) => (container::NetworkPlan::Host, None),
            (true, _) => {
                let policy = NetworkPolicy {
                    inner: Arc::downgrade(inner),
                    agent_id: RECETTES.to_string(),
                    harness: String::new(),
                    session: Arc::default(),
                    mcp_hosts: Vec::new(),
                };
                let gate = crate::reseau::open_gate(Arc::new(policy), &[], Arc::default())
                    .map_err(rate)?;
                let dir = gate.dir().to_path_buf();
                let relays = Vec::new();
                (container::NetworkPlan::Filtered { dir, relays }, Some(gate))
            }
        };
        let limites = resources(&effective);
        let options = container::RunOptions {
            project: inner.project_id.clone(),
            read_only: true,
            cpus: limites.cpus,
            memory: limites.memory,
            network,
            ..Default::default()
        };
        let suffixe = binome_core::new_id();
        let nom = container::container_name(&inner.project_id, "rust", &suffixe[..6]);
        let run = container::Run {
            image: &image,
            name: &nom,
            project_dir: sources,
            home,
            workdir: super::CONTAINER_WORKDIR,
            env: Vec::new(),
            program: programme,
        };
        let en_commande = |c: binome_agents::acp::AcpCommand| {
            let mut p = Command::new(c.program);
            p.args(c.args);
            p
        };
        Ok(Compilation {
            commande: en_commande(container::run_program(&moteur, run, &options)),
            retirer: en_commande(container::remove_command(&moteur, &nom)),
            _porte: porte,
        })
    }
}
