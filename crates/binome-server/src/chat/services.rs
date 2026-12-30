//! Le lancement des services d'un projet (voir `docs/services.md`) : Compose
//! ne reçoit que le fichier que Binome a écrit après avoir vérifié celui du
//! projet. Les services ne sortent sur Internet que si le réseau est illimité ;
//! on y entre par une passerelle, dont les sockets restent dans un dossier privé.

use std::sync::Arc;

use binome_agents::acp::AcpCommand;
use binome_agents::container::{self, Runtime as Engine, RuntimeChoice};
use binome_core::compose::Cadre;
use binome_core::recettes::Recettes;
use binome_langue::tr;
use binome_machines::{Genre, Vie};
use binome_store::coffre;
use binome_store::reseau::{NetworkMode, Rules};

use super::recettes::{Lancement, RECETTES};
use super::{Chat, Instance, resources, runtime_choice};
use crate::maitre::Chez;
use crate::recettes::apercu::Cible;
use crate::recettes::dossier_fabrique;
use crate::recettes::montage;
use crate::recettes::services::{EnMarche, Plan};

/// Ce que Compose écrit va dans un journal, pas dans un terminal.
const SOBRE: [(&str, &str); 5] = [
    ("COMPOSE_ANSI", "never"),
    ("COMPOSE_PROGRESS", "plain"),
    ("BUILDKIT_PROGRESS", "plain"),
    ("COMPOSE_MENU", "false"),
    ("NO_COLOR", "1"),
];

/// Le nom Compose d'une recette : il range ses conteneurs et ses volumes.
pub(crate) fn nom_compose(projet: &str, recette: &str) -> String {
    let propre = |c: char| {
        let c = c.to_ascii_lowercase();
        let bon = c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if bon { c } else { '-' }
    };
    let projet: String = projet.chars().map(propre).collect();
    format!("binome-{projet}-{recette}")
}

impl Chat {
    /// Le moteur des services : celui du projet, ou le premier trouvé quand ses
    /// agents travaillent sans conteneur.
    async fn moteur_des_services(&self, agent: Option<&Instance>) -> Result<Engine, String> {
        let (_, _, effective) = self.droits(agent)?;
        let choix = match runtime_choice(effective.containers) {
            RuntimeChoice::Off => RuntimeChoice::Auto,
            c => c,
        };
        let vus = self.inner.agents.snapshot().await.container_runtimes;
        container::pick(&vus, choix)
            .ok()
            .flatten()
            .ok_or_else(|| tr!("Les services demandent Podman ou Docker, et ce PC n'a pas celui que le projet attend.").into())
    }

    /// D'où partent les services.
    pub(crate) async fn chez_des_services(
        &self,
        agent: Option<&Instance>,
        etape: impl Fn(&str),
    ) -> Result<Chez, String> {
        let (_, _, mut effective) = self.droits(agent)?;
        // Lancés avant elle, ils s'arrêtent encore (voir `preparer_services`).
        effective.strong_barrier = false;
        let moteur = self.moteur_des_services(agent).await?;
        self.inner.chez(moteur, &effective, etape).await
    }

    /// Les noms des secrets que reçoivent les recettes de cet appelant.
    pub(crate) fn noms_des_secrets(&self, agent: Option<&Instance>) -> Result<Vec<String>, String> {
        let (project, _, _) = self.droits(agent)?;
        let settings = self.inner.store.settings();
        let settings = settings.map_err(|e| tr!("Réglages illisibles : {e}"))?;
        let siens = coffre::sources(
            &settings.secrets,
            &project.secrets,
            &self.inner.project_id,
            Some(agent.map_or(RECETTES, |a| a.agent())),
        );
        Ok(siens.into_iter().map(|s| s.name).collect())
    }

    /// Prépare les services de `nom`, dont le fichier vient d'être lu ;
    /// `fabriquer` : leurs images seulement, sans rien lancer.
    pub(crate) async fn preparer_services(
        &self,
        nom: &str,
        recettes: &Recettes,
        plan: &Plan,
        agent: Option<&Instance>,
        fabriquer: bool,
        etape: impl Fn(&str),
    ) -> Result<Lancement, String> {
        let inner = &self.inner;
        let (project, _, effective) = self.droits(agent)?;
        if effective.strong_barrier {
            return Err(tr!("Les services ne partent pas encore derrière « Barrière renforcée » : coupe ce réglage pour ce projet, ou lance-les autrement.").into());
        }
        let settings = inner.store.settings();
        let settings = settings.map_err(|e| tr!("Réglages illisibles : {e}"))?;
        let values = inner.project_secrets(&settings, &project).await?;
        let secrets = inner.received_secrets(
            &settings,
            &project,
            agent.map_or(RECETTES, |a| a.agent()),
            values,
        );
        let chez = self.chez_des_services(agent, &etape).await?;
        let moteur = chez.moteur();
        let variables: Vec<&str> = SOBRE.iter().map(|(n, _)| *n).collect();
        let siennes = secrets.iter().map(|(n, _)| n.as_str());
        let variables: Vec<&str> = variables.into_iter().chain(siennes).collect();
        let (programme, debut) =
            container::compose(&moteur, &inner.agents.search_dirs(), &variables).await?;
        for note in &plan.compose.notes {
            etape(note);
        }
        // La passerelle n'a besoin que du relais, que cette image contient.
        let imbrique = effective.nested_podman;
        let image =
            container::ensure_recettes_image(chez.machine(), recettes, imbrique, &etape).await?;
        chez.apporter(&image, &etape).await?;
        let rate = |e: std::io::Error| tr!("Services : {e}.");
        montage::verifier(&plan.compose, &moteur, &programme, &debut).await?;
        plan.creer_les_dossiers().map_err(rate)?;
        let copie = plan
            .copier(&dossier_fabrique(&inner.store, &inner.project_id))
            .await?;
        // Hors du projet : un agent ne peut pas changer le fichier vérifié.
        let prive = chez.dossier_de_sockets().map_err(rate)?;
        let sockets = prive.path().join("s");
        std::fs::create_dir(&sockets).map_err(rate)?;
        let filtre = effective.network != NetworkMode::Unlimited;
        if !filtre && chez.filtre(false) {
            etape(tr!(
                "Dans le conteneur du projet, les services ne sortent pas sur Internet."
            ));
        }
        let limites = match chez.limites() {
            true => resources(&effective),
            false => Default::default(),
        };
        let compose = nom_compose(&inner.project_id, nom);
        let racine = plan.racine()?;
        // Un volume garde son chemin : un projet déplacé en reçoit un autre.
        let volume = format!("{compose}-projet-{:x}", container::fnv1a(racine.as_bytes()));
        // Podman et SELinux : comme pour les autres conteneurs de Binome.
        let securite = ["no-new-privileges:true", "label=disable"];
        let dedans = |dossier: &std::path::Path| chez.chemin(dossier);
        let vu = dedans(racine.as_ref())?;
        let copie_vue = copie.as_ref().map(|c| dedans(c.path())).transpose()?;
        let sockets_vues = dedans(&sockets)?;
        let composition = plan.compose.composition(&Cadre {
            nom: &compose,
            etiquette: (container::PROJECT_LABEL, &inner.project_id),
            ferme: filtre,
            cpus: limites.cpus.as_deref(),
            memoire: limites.memory.as_deref(),
            securite: &securite,
            projet: (&vu, &volume),
            copie: copie_vue.as_deref().unwrap_or_default(),
            passerelle: (&image, &sockets_vues),
            sockets: container::SOCKET_MOUNT,
            montre: plan
                .montre
                .as_ref()
                .map(|(s, p)| (s.as_str(), *p, container::APP_SOCKET)),
        });
        let fichier = prive.path().join("compose.json");
        std::fs::write(&fichier, composition.to_string()).map_err(rate)?;
        let fichier = dedans(&fichier)?;
        let commande = |suite: &[&str]| {
            let communs = ["-p", &compose, "-f", &fichier];
            let mut args = debut.clone();
            args.extend(communs.iter().chain(suite).map(|a| a.to_string()));
            let mut env: Vec<(String, String)> =
                SOBRE.map(|(n, v)| (n.to_string(), v.to_string())).to_vec();
            env.extend(secrets.iter().cloned());
            AcpCommand {
                program: programme.clone(),
                args,
                env,
            }
        };
        if fabriquer {
            return Ok(Lancement {
                programme: commande(&["build"]),
                dossier: prive.path().to_path_buf(),
                // Rien n'a démarré ; ce qui tourne déjà n'est pas à arrêter.
                retirer: None,
                cible: None,
                domaines: None,
                masque: inner.masque(),
                porte: None,
                place: None,
                _chez: Some(chez),
                bureau: false,
                services: None,
                prive: Some(prive),
                compose: true,
                _copie: copie,
            });
        }
        // Une place pour tout le fichier Compose : il lance lui-même ses
        // conteneurs.
        let ensemble = container::RunOptions {
            project: inner.project_id.clone(),
            ..Default::default()
        };
        let demande = ensemble.demande(Genre::Service, None, "compose", Vie::Ouverte);
        let attendre = |raison: &str| etape(&tr!("En attente d'une place : {raison}"));
        let place = inner.agents.places().prendre(demande, attendre).await?;
        let (marche, pris) = EnMarche::ouvrir(moteur, compose.clone(), plan, &sockets).await;
        for port in pris {
            etape(&tr!(
                "Le port {port} de ce PC est déjà pris : le service n'y répond pas, l'aperçu le montre quand même."
            ));
        }
        Ok(Lancement {
            programme: commande(&["up", "--build", "--remove-orphans"]),
            // Un dossier privé : Compose y chercherait un autre `.env`.
            dossier: prive.path().to_path_buf(),
            retirer: Some(commande(&["down", "--remove-orphans", "-t", "3"])),
            cible: plan
                .montre
                .as_ref()
                .map(|_| Cible::Unix(sockets.join(container::APP_SOCKET))),
            domaines: (effective.network == NetworkMode::Allowlist)
                .then(|| Rules::of(&effective, "").domains),
            masque: inner.masque(),
            porte: None,
            place: Some(place),
            _chez: Some(chez),
            bureau: false,
            services: Some(Arc::new(marche)),
            prive: Some(prive),
            compose: true,
            _copie: copie,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_compose_name_only_has_what_engines_accept() {
        assert_eq!(nom_compose("Ab_9.é", "services"), "binome-ab-9---services");
    }
}
