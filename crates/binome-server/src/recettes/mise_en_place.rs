//! Le fichier des recettes (voir `docs/apercu.md`) : le lire, le proposer
//! d'après le projet, et l'écrire quand l'humain accepte ou donne une commande.

use std::path::Path;

use binome_core::fichiers::Chemin;
use binome_core::recettes::proposer::proposer;
use binome_core::recettes::{FICHIER, IGNORES, MONTRER, Recette, Recettes};
use binome_langue::tr;
use serde::{Deserialize, Serialize};

use super::Ailleurs;
use crate::fichiers::Racines;
use crate::room::Room;

/// Où chercher une application quand la racine du projet n'en a pas.
const PROFONDEUR: usize = 2;
const DOSSIERS_MAX: usize = 200;
const APPLICATIONS_MAX: usize = 8;

/// Une application reconnue dans un sous-dossier du projet.
#[derive(Debug, Serialize)]
pub(crate) struct Application {
    dossier: String,
    commande: String,
}

/// La commande que l'humain donne pour montrer son application.
#[derive(Debug, Deserialize)]
pub(crate) struct Commande {
    commande: String,
    #[serde(default)]
    dossier: String,
    #[serde(default)]
    port: Option<u16>,
    /// Elle ouvre une fenêtre, pas une page web.
    #[serde(default)]
    ecran: bool,
}

/// Les recettes que Binome propose pour `dossier` ("" : la racine).
fn proposees(racines: &Racines, dossier: &str) -> Recettes {
    let r = proposer(|nom| {
        let chemin = match dossier {
            "" => nom.to_string(),
            d => format!("{d}/{nom}"),
        };
        let reel = racines.lire_chemin(&Chemin::lire(&chemin).ok()?).ok()?;
        std::fs::read_to_string(reel).ok()
    });
    if dossier.is_empty() {
        r
    } else {
        r.dans(dossier)
    }
}

/// Les sous-dossiers du projet, sans ceux qui se fabriquent ni les cachés.
fn sous_dossiers(travail: &Path) -> Vec<String> {
    walkdir::WalkDir::new(travail)
        .max_depth(PROFONDEUR)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            let nom = e.file_name().to_string_lossy();
            e.depth() == 0
                || (e.file_type().is_dir()
                    && !nom.starts_with('.')
                    && !IGNORES.contains(&nom.as_ref()))
        })
        .filter_map(Result::ok)
        .filter(|e| e.depth() > 0)
        .take(DOSSIERS_MAX)
        .filter_map(|e| Some(e.path().strip_prefix(travail).ok()?.to_str()?.to_string()))
        .collect()
}

impl Room {
    pub(crate) fn racines_recettes(&self) -> Result<Racines, String> {
        self.racines_de(None)
    }

    /// Le fichier des recettes du projet ; `None` s'il n'existe pas.
    pub(crate) fn recettes(&self) -> Result<Option<Recettes>, String> {
        self.recettes_dans(None)
    }

    fn racines_dans(&self, ailleurs: Option<&Ailleurs>) -> Result<Racines, String> {
        match ailleurs {
            Some(a) => Racines::nouvelles(&a.dossier, &[]),
            None => self.racines_recettes(),
        }
    }

    /// Celles d'une copie de travail : l'agent a pu les changer.
    pub(crate) fn recettes_dans(
        &self,
        ailleurs: Option<&Ailleurs>,
    ) -> Result<Option<Recettes>, String> {
        let racines = self.racines_dans(ailleurs)?;
        if racines.travail().join(FICHIER).symlink_metadata().is_err() {
            return Ok(None);
        }
        let reel = racines.lire_chemin(&Chemin::lire(FICHIER)?)?;
        let texte = std::fs::read_to_string(reel).map_err(|e| format!("{FICHIER} : {e}."))?;
        Recettes::lire(&texte).map(Some)
    }

    /// Des recettes proposées d'après les fichiers du projet.
    pub(crate) fn proposer_recettes(&self) -> Result<Recettes, String> {
        self.proposer_recettes_dans(None)
    }

    pub(crate) fn proposer_recettes_dans(
        &self,
        ailleurs: Option<&Ailleurs>,
    ) -> Result<Recettes, String> {
        Ok(proposees(&self.racines_dans(ailleurs)?, ""))
    }

    /// Les applications reconnues dans les sous-dossiers, quand rien ne dit
    /// encore comment montrer le projet.
    pub(crate) fn applications(&self) -> Result<Vec<Application>, String> {
        let racines = self.racines_recettes()?;
        let trouvees = sous_dossiers(racines.travail()).into_iter();
        Ok(trouvees
            .filter_map(|dossier| {
                let r = proposees(&racines, &dossier).recettes.remove(MONTRER)?;
                Some(Application {
                    dossier: dossier.clone(),
                    commande: r.quoi(),
                })
            })
            .take(APPLICATIONS_MAX)
            .collect())
    }

    pub(super) fn ecrire_recettes(&self, r: &Recettes) -> Result<(), String> {
        if self.lecture_seule() {
            return Err(tr!("Le projet est ouvert en lecture seule.").into());
        }
        // Ce qu'on écrit doit se relire.
        let texte = r.json();
        Recettes::lire(&texte)?;
        let racines = self.racines_recettes()?;
        let cible = racines.chemin_ecriture(&Chemin::lire(FICHIER)?)?;
        std::fs::write(cible, texte).map_err(|e| format!("{FICHIER} : {e}."))
    }

    /// Écrit les recettes proposées, si le projet n'en a pas encore.
    pub(crate) fn ecrire_recettes_proposees(&self) -> Result<(), String> {
        if self.recettes()?.is_some() {
            return Err(tr!("{FICHIER} existe déjà."));
        }
        let r = self.proposer_recettes()?;
        if r.recettes.is_empty() {
            return Err(
                tr!("Rien à proposer : aucun outil connu n'est reconnu dans le projet.").into(),
            );
        }
        self.ecrire_recettes(&r)
    }

    /// Ajoute de quoi montrer l'application du sous-dossier `dossier`. Une
    /// recette `montrer` déjà écrite n'est jamais remplacée.
    pub(crate) fn montrer_dossier(&self, dossier: &str) -> Result<(), String> {
        let mut r = match self.recettes()? {
            Some(r) => r,
            None => self.proposer_recettes()?,
        };
        if r.recettes.contains_key(MONTRER) {
            return Err(tr!("La recette « {MONTRER} » existe déjà."));
        }
        let mut du_dossier = proposees(&self.racines_recettes()?, dossier);
        let montrer = du_dossier
            .recettes
            .remove(MONTRER)
            .ok_or_else(|| tr!("Aucune application reconnue dans « {dossier} »."))?;
        r.recettes.insert(MONTRER.into(), montrer);
        r.outils.extend(du_dossier.outils);
        self.ecrire_recettes(&r)
    }

    /// Règle la recette `nom` sur la commande de l'humain. Le reste du
    /// fichier, et les autres réglages de cette recette, ne changent pas.
    pub(crate) fn definir_recette(&self, nom: &str, c: Commande) -> Result<(), String> {
        let mut r = self.recettes()?.unwrap_or_else(Recettes::vides);
        let recette = r
            .recettes
            .entry(nom.into())
            .or_insert_with(|| Recette::nouvelle(""));
        recette.commande = c.commande.trim().into();
        recette.dossier = c.dossier.trim().trim_matches('/').into();
        recette.ecran = c.ecran;
        recette.port = c.port.filter(|_| !c.ecran);
        recette.serveur = true;
        // Une commande remplace le fichier Compose.
        recette.compose.clear();
        recette.service = None;
        self.ecrire_recettes(&r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subfolders_are_searched_two_levels_down_without_built_ones() {
        let d = tempfile::tempdir().unwrap();
        for s in ["b/c/trop", "a", "node_modules/x", ".cache", "b/dist"] {
            std::fs::create_dir_all(d.path().join(s)).unwrap();
        }
        std::fs::write(d.path().join("a/fichier"), "").unwrap();
        assert_eq!(sous_dossiers(d.path()), ["a", "b", "b/c"]);
    }
}
