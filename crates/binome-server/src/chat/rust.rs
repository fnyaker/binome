//! Où se compile et tourne le Rust des cartes et des flux (voir `docs/rust.md`) :
//! toujours dans un conteneur, sans les secrets ni les dossiers du projet, et
//! sans réseau, sauf pour prendre les crates que l'humain a permises.

use std::path::Path;
use std::sync::Arc;

use binome_agents::acp::AcpCommand;
use binome_agents::container;
use binome_agents::places::Place as PlaceMachine;
use binome_core::recettes::{Outil, Recettes};
use binome_langue::tr;
use binome_machines::{Genre, Vie};
use binome_store::reseau::NetworkMode;
use binome_store::settings::ContainerPref;

use super::recettes::RECETTES;
use super::reseau::NetworkPolicy;
use super::{Chat, resources, runtime_choice};
use crate::maitre::Chez;
use crate::reseau::Gate;

/// Un conteneur de la chaîne Rust, prêt à partir.
pub(crate) struct Lancement {
    pub(crate) commande: AcpCommand,
    /// Ce qui le retire s'il dure trop.
    pub(crate) retirer: AcpCommand,
    /// Le réseau filtré, ouvert tant qu'elle tourne.
    pub(crate) _porte: Option<Gate>,
    /// Sa place sur la machine, rendue de même.
    pub(crate) _place: PlaceMachine,
    /// D'où il part : le conteneur du projet reste ouvert avec lui.
    pub(crate) _chez: Chez,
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
    ) -> Result<Lancement, String> {
        let inner = &self.inner;
        let effective = self.effective_project().ok_or(tr!("Projet illisible."))?;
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
            .ok_or(tr!(
                "Compiler du Rust demande Podman ou Docker, et aucun n'est installé sur ce PC."
            ))?;
        let image = container::ensure_recettes_image(&moteur, &image_rust(), false, |_| {}).await?;
        let chez = inner.chez(moteur, &effective, |_| {}).await?;
        chez.apporter(&image, |_| {}).await?;
        let rate = |e: std::io::Error| tr!("Conteneur de compilation : {e}.");
        let absolu = |d: &Path| d.canonicalize().map_err(rate);
        let (sources, home) = (absolu(sources)?, absolu(home)?);
        let filtre = chez.filtre(effective.network != NetworkMode::Unlimited);
        let (network, porte) = match (reseau, filtre) {
            (false, _) => (container::NetworkPlan::Off, None),
            (true, false) => (container::NetworkPlan::Host, None),
            (true, true) => {
                let policy = NetworkPolicy {
                    inner: Arc::downgrade(inner),
                    qui: super::Instance::principale(RECETTES),
                    harness: String::new(),
                    session: Arc::default(),
                    mcp_hosts: Vec::new(),
                };
                let prive = chez.dossier_de_sockets().map_err(rate)?;
                let gate = crate::reseau::open_gate(prive, Arc::new(policy), &[], Arc::default())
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
        let demande = options.demande(Genre::Recette, None, &image, Vie::Tour);
        let place = inner.agents.places().prendre(demande, |_| {}).await?;
        let suffixe = binome_core::new_id();
        let nom = container::container_name(&inner.project_id, "rust", &suffixe[..6]);
        let run = container::Run {
            image: &image,
            name: &nom,
            project_dir: &sources,
            home: &home,
            workdir: super::CONTAINER_WORKDIR,
            env: Vec::new(),
            program: programme,
        };
        let depart = chez.lancer(run, &options, &[])?;
        Ok(Lancement {
            commande: depart.commande,
            retirer: depart.retirer,
            _chez: chez,
            _porte: porte,
            _place: place,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_image_has_the_rust_tools_and_nothing_else() {
        let r = image_rust();
        assert_eq!(r.outils, [Outil::Rust]);
        assert_eq!(r.recettes, Recettes::vides().recettes);
    }
}
