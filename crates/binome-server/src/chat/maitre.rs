//! Ce que Binome confie au conteneur d'un projet, et d'où partent ses autres
//! conteneurs (voir [`crate::maitre`]).

use std::path::PathBuf;

use binome_agents::barriere;
use binome_agents::container::{self, Runtime as Engine};
use binome_maitre::gestion::{Confie, Ouverture};
use binome_store::heritage::Effective;

use super::Inner;
use crate::maitre::{Chez, verifier};

impl Inner {
    /// Ce moteur, avec la barrière si ces réglages la veulent
    /// (`docs/barriere.md`).
    pub(super) fn derriere(&self, moteur: Engine, effective: &Effective) -> Result<Engine, String> {
        verifier(effective)?;
        if !effective.strong_barrier {
            return Ok(moteur);
        }
        barriere::dresser(moteur, &self.agents.search_dirs())
    }

    /// D'où partent les conteneurs du projet, avec ces réglages et le moteur
    /// `moteur` ; `dire` reçoit l'étape longue.
    pub(super) async fn chez(
        &self,
        moteur: Engine,
        effective: &Effective,
        dire: impl Fn(&str),
    ) -> Result<Chez, String> {
        let moteur = self.derriere(moteur, effective)?;
        if !effective.project_container {
            return Ok(Chez::Machine(moteur));
        }
        let ouverture = self.ouverture().await?;
        let bail = self.maitres.ouvrir(&moteur, ouverture, dire).await?;
        Ok(Chez::Projet(bail))
    }

    /// Les dossiers du conteneur de projet. Il les reçoit tous d'un coup : en
    /// ajouter un demande de le rouvrir.
    async fn ouverture(&self) -> Result<Ouverture, String> {
        let (travail, supplementaires) =
            super::code::lieux(&self.store, &self.agents, &self.project_id, None)?;
        let absolu = |dossier: PathBuf| -> Result<PathBuf, String> {
            std::fs::create_dir_all(&dossier)
                .and_then(|()| dossier.canonicalize())
                .map_err(|e| format!("Dossier {} : {e}", dossier.display()))
        };
        let (store, id) = (&self.store, &self.project_id);
        let mut siens = vec![
            ("copies".to_string(), self.code.dossier_copies()),
            ("fils".to_string(), self.dossier_des_fils()),
            (
                "caches".to_string(),
                crate::recettes::dossier_caches(store, id),
            ),
            (
                "fabrique".to_string(),
                crate::recettes::dossier_fabrique(store, id),
            ),
            ("rust".to_string(), crate::rust::dossier(store, id)),
            ("backends".to_string(), super::backend::dossier(store, id)),
        ];
        // Ceux de tous les harness : un agent de plus ne doit pas demander
        // d'arrêter les autres.
        for harness in self.agents.snapshot().await.agents {
            let connu = binome_agents::catalog::agent(harness.id).and_then(|a| a.container);
            if connu.is_some() {
                let copie = container::home_copy(store.root(), harness.id);
                siens.push((format!("harness-{}", harness.id), copie));
            }
        }
        let mut dossiers = Vec::new();
        for (nom, dossier) in siens {
            dossiers.push(Confie {
                hote: absolu(dossier)?,
                nom,
                ecriture: true,
            });
        }
        let plugins = crate::plugins::depot::Depot::de(store).base();
        dossiers.push(Confie {
            hote: absolu(plugins)?,
            nom: "plugins".into(),
            ecriture: false,
        });
        for d in supplementaires.into_iter().filter(|d| d.problem.is_none()) {
            let hote = PathBuf::from(d.folder.path);
            // Son nom peut avoir des accents, ou changer.
            let nom = format!(
                "d-{:x}",
                container::fnv1a(hote.as_os_str().as_encoded_bytes())
            );
            dossiers.push(Confie {
                hote,
                nom,
                ecriture: d.folder.write,
            });
        }
        Ok(Ouverture {
            id: id.clone(),
            dossier: absolu(travail)?,
            dossiers,
        })
    }
}
