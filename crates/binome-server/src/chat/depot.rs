//! Où tourne le Git d'un projet et qui signe ses commits (voir
//! `docs/code.md`, § 4). Le reste est dans [`crate::depot`].

use std::sync::Arc;

use binome_agents::places::Places;
use binome_agents::{barriere, container};
use binome_langue::tr;
use binome_store::settings::{ContainerPref, GitIdentity};

use super::{Chat, resources, runtime_choice};
use crate::depot::lancer::{Conteneur, Pc};

impl Chat {
    /// Le coffre du moteur.
    pub(crate) fn coffre(&self) -> &std::sync::Arc<crate::coffre::Coffre> {
        &self.inner.coffre
    }

    /// Git sur le PC, dans un dossier de Binome.
    pub(crate) fn git_du_pc(&self) -> Pc {
        Pc {
            home: self.inner.agents.home(),
        }
    }

    /// Les places de la machine, pour ce qui y tourne sans agent.
    pub(crate) fn places(&self) -> Arc<Places> {
        Arc::clone(self.inner.agents.places())
    }

    /// Le conteneur où Git tourne dans le dossier du projet, sans son image ;
    /// `None` : le PC. Un seul agent en conteneur suffit : il a pu écrire
    /// dans `.git`, et rien de cela ne doit s'exécuter sur le PC. Sans moteur
    /// de conteneurs, c'est une erreur, jamais un repli sur le PC.
    pub(crate) fn conteneur_git(&self) -> Result<Option<Conteneur>, String> {
        self.conteneur(false)
    }

    /// Le conteneur du navigateur des agents, sans son image. Il montre des
    /// pages venues de partout : un moteur installé sert, même quand les agents
    /// travaillent sur le PC. `None` : il n'y en a pas.
    pub(crate) fn conteneur_navigateur(&self) -> Result<Option<Conteneur>, String> {
        if container::find_runtimes(&self.inner.agents.search_dirs()).is_empty() {
            return Ok(None);
        }
        self.conteneur(true)
    }

    /// `toujours` : même si tout le projet travaille sur le PC.
    fn conteneur(&self, toujours: bool) -> Result<Option<Conteneur>, String> {
        let inner = &self.inner;
        let project = inner
            .store
            .project(&inner.project_id)
            .map_err(|e| tr!("Projet illisible : {e}"))?;
        let choix = std::iter::once(None)
            .chain(project.agents.iter().map(|a| Some(&a.overrides)))
            .map(|agent| inner.effective(&project, agent))
            .find(|e| e.containers != ContainerPref::Off);
        let effective = match choix {
            Some(e) => e,
            None if toujours => inner.effective(&project, None),
            None => return Ok(None),
        };
        let pref = match effective.containers {
            ContainerPref::Off => ContainerPref::Auto,
            p => p,
        };
        let moteurs = container::find_runtimes(&inner.agents.search_dirs());
        let moteur = container::pick(&moteurs, runtime_choice(pref))?
            .ok_or(tr!("Aucun moteur de conteneurs."))?;
        let moteur = match effective.strong_barrier {
            true => barriere::dresser(moteur, &inner.agents.search_dirs())?,
            false => moteur,
        };
        let home = crate::recettes::dossier_caches(&inner.store, &inner.project_id);
        let limites = resources(&effective);
        Ok(Some(Conteneur {
            moteur,
            image: String::new(),
            projet: inner.project_id.clone(),
            home,
            cpus: limites.cpus,
            memory: limites.memory,
        }))
    }

    /// Où se cherchent les programmes du PC.
    pub(crate) fn dossiers_de_programmes(&self) -> Vec<std::path::PathBuf> {
        self.inner.agents.search_dirs()
    }

    /// LibreOffice sur le PC.
    pub(crate) fn soffice(&self) -> Option<std::path::PathBuf> {
        let dossiers = self.dossiers_de_programmes();
        ["soffice", "libreoffice"]
            .iter()
            .find_map(|nom| binome_agents::detect::find_command(nom, &dossiers))
    }

    /// Où se gardent les documents convertis du projet.
    pub(crate) fn dossier_apercus(&self) -> Result<std::path::PathBuf, String> {
        let dossier = self.inner.store.dossier_apercus(&self.inner.project_id);
        dossier.map_err(|e| tr!("Projet illisible : {e}"))
    }

    /// L'auteur donné à Binome, pour ce projet ou pour tous.
    pub(crate) fn identite_gardee(&self) -> Option<GitIdentity> {
        self.effective_project()?.git_identity
    }

    /// Garde l'auteur des commits : de ce projet, ou de l'application. Jamais
    /// dans la configuration de Git.
    pub(crate) fn garder_identite(
        &self,
        identite: &GitIdentity,
        projet: bool,
    ) -> Result<(), String> {
        let erreur = |e| tr!("Réglages illisibles : {e}");
        let (store, gardee) = (&self.inner.store, Some(identite.clone()));
        if projet {
            let id = &self.inner.project_id;
            return store
                .update_project(id, |p| p.overrides.git_identity = gardee)
                .map(|_| ())
                .map_err(erreur);
        }
        let mut settings = store.settings().map_err(erreur)?;
        settings.git_identity = gardee;
        store.save_settings(&settings).map_err(erreur)
    }
}
