//! Ce que ce PC garde des projets du serveur (voir `docs/miroir.md` et
//! `docs/conteneurs-distants.md`) : un miroir du dossier de chacun, et la
//! configuration des harness qui y travaillent.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use binome_connecteur::{Entrant, Lien};
use binome_distant::{Dossiers, Foyer, Offre, Pret, Trame};
use binome_langue::tr;
use binome_maitre::gestion::Confie;
use binome_miroir::{Poste, sur_un_flux};
use futures_util::future::BoxFuture;

/// Le dossier confié où sont ces configurations, une par harness.
const FOYERS: &str = "foyers";

pub struct Miroirs {
    poste: Arc<Poste>,
    foyers: PathBuf,
}

impl Miroirs {
    /// `racine` : un dossier à Binome, pour lui seul.
    pub fn nouveaux(racine: &Path) -> Arc<Self> {
        Arc::new(Self {
            poste: Arc::new(Poste::nouveau(racine.join("projets"))),
            foyers: racine.join(FOYERS),
        })
    }

    /// Répond à un échange du dossier d'un projet.
    pub async fn echanger(&self, entrant: Entrant) {
        let projet = entrant.entete.details["projet"].as_str();
        let projet = projet.unwrap_or_default().to_owned();
        let (poste, id) = (self.poste.clone(), projet.clone());
        let fait = sur_un_flux(entrant.flux, move |de, vers| poste.servir(&id, de, vers)).await;
        if let Err(e) = fait {
            tracing::warn!(projet, "échange du dossier d'un projet : {e}");
        }
    }
}

/// Dit au serveur les projets acceptés (absent : tous).
pub async fn offrir(mut entrant: Entrant, projets: Option<BTreeSet<String>>) {
    // Si le lien lâche, le serveur redemandera.
    let _ = Trame::Offre(Offre { projets })
        .ecrire(&mut entrant.flux)
        .await;
}

/// Partagé entre l'atelier, qui lance, et la réponse aux échanges.
pub struct Dedans(pub Arc<Miroirs>);

impl Dossiers for Dedans {
    fn preparer<'a>(&'a self, _: &'a Lien, projet: &'a str) -> BoxFuture<'a, Result<Pret, String>> {
        let foyers = self.0.foyers.join(projet);
        Box::pin(async move {
            let dossier = self.0.poste.dossier(projet).map_err(|e| e.to_string())?;
            if !dossier.is_dir() {
                return Err(tr!("Le dossier du projet n'est pas encore sur ce PC.").into());
            }
            std::fs::create_dir_all(&foyers).map_err(|e| tr!("Disque de ce PC : {e}"))?;
            Ok(Pret {
                projet: dossier,
                confies: vec![Confie {
                    hote: foyers,
                    nom: FOYERS.into(),
                    ecriture: true,
                }],
            })
        })
    }

    fn ranger(&self, projet: &str, foyer: &Foyer) -> Result<(), String> {
        let dossier = self.0.foyers.join(projet).join(&foyer.harness);
        std::fs::create_dir_all(&dossier).map_err(|e| tr!("Disque de ce PC : {e}"))?;
        for (chemin, contenu) in &foyer.fichiers {
            binome_partage::deposer(&dossier, chemin, contenu.as_bytes())
                .map_err(|e| tr!("« {chemin} » ne s'écrit pas sur ce PC : {e}"))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn foyer(chemin: &str, contenu: &str) -> Foyer {
        Foyer {
            harness: "claude-code".into(),
            fichiers: [(chemin.to_string(), contenu.to_string())].into(),
        }
    }

    #[test]
    fn la_configuration_se_range_par_projet_et_par_harness() {
        let d = tempfile::tempdir().unwrap();
        let ici = Dedans(Miroirs::nouveaux(d.path()));
        let dossier = d.path().join("foyers/p1/claude-code");
        for contenu in ["a", "b"] {
            ici.ranger("p1", &foyer(".claude/x", contenu)).unwrap();
            let lu = std::fs::read_to_string(dossier.join(".claude/x"));
            assert_eq!(lu.unwrap(), contenu);
        }
        let dit = ici.ranger("p1", &foyer("../../y", "a")).unwrap_err();
        assert!(dit.contains("../../y"), "{dit}");
        assert!(!d.path().join("foyers/y").exists());
        std::fs::write(d.path().join("foyers/p2"), "").unwrap();
        let dit = ici.ranger("p2", &foyer("x", "a")).unwrap_err();
        assert!(dit.contains("Disque"), "{dit}");
    }
}
