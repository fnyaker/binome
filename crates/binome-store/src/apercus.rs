//! Les versions que les agents ont montrées à l'humain (voir
//! `docs/apercu.md` § 6) : l'avis reçu, le résultat des tests et une image de
//! chacune. Rangées dans `apercus/` du projet, les plus anciennes s'effacent.

use std::fs;
use std::path::PathBuf;

use binome_core::defauts::Defaut;
use binome_core::essais::Recul;
use serde::{Deserialize, Serialize};

use crate::{Result, Store};

/// Le dossier, dans celui du projet.
pub const DOSSIER: &str = "apercus";
const FICHIER: &str = "versions.json";
/// Au plus tant de versions gardées.
pub const MAX_VERSIONS: usize = 30;

/// Où en sont les tests complets d'une version.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EtatTests {
    /// Ils partiront quand l'humain aura trouvé la version bonne.
    #[default]
    ApresAvis,
    /// Sur le PC, l'humain doit d'abord accepter la commande.
    Accord,
    EnCours,
    Reussis,
    Echoues,
    /// Arrêtés : version rejetée ou remplacée, bouton, fermeture.
    Coupes,
    /// Le projet n'en a pas, ou ils n'ont pas pu partir : voir `raison`.
    Absents,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Tests {
    pub etat: EtatTests,
    /// La commande lancée.
    pub commande: String,
    /// En secondes, une fois finis.
    pub duree: Option<f64>,
    /// Ce qu'il faut retenir de leur sortie.
    pub resume: String,
    /// Pourquoi ils ne sont pas partis, ou pas allés au bout.
    pub raison: String,
    /// Ils ont déjà donné l'autre résultat sur le même code.
    pub instables: bool,
}

/// Ce que l'humain a répondu : `bon`, `changer` ou `annuler`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvisRendu {
    pub choix: String,
    pub texte: String,
    pub quand: String,
}

/// Une des façons de faire que l'agent propose, montrées côte à côte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Variante {
    /// Son image porte ce nom.
    pub id: String,
    pub nom: String,
    /// Sa page dans l'application.
    pub chemin: String,
    #[serde(default)]
    pub image: bool,
    /// L'humain a gardé celle-ci.
    #[serde(default)]
    pub choisie: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EtatDetection {
    EnCours,
    Finie,
    Coupee,
    /// Rien n'a pu être essayé : la raison le dit.
    Absente,
}

/// De petits défauts glissés un à un dans les lignes changées : un test en
/// attrape-t-il chacun (voir `docs/qualite.md` § 4) ?
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Detection {
    pub etat: EtatDetection,
    /// Combien seront essayés.
    #[serde(default)]
    pub prevus: u32,
    #[serde(default)]
    pub essayes: u32,
    /// Ceux qu'aucun test n'a vus.
    #[serde(default)]
    pub survivants: Vec<Defaut>,
    #[serde(default)]
    pub raison: String,
}

/// Une version montrée.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionMontree {
    pub id: String,
    pub quand: String,
    pub recette: String,
    /// L'agent qui la montre : son id, et son nom ce jour-là.
    pub agent: String,
    pub nom: String,
    pub question: String,
    #[serde(default)]
    pub avis: Option<AvisRendu>,
    #[serde(default)]
    pub tests: Tests,
    /// Son image est gardée.
    #[serde(default)]
    pub image: bool,
    /// Vide : une seule façon de faire.
    #[serde(default)]
    pub variantes: Vec<Variante>,
    /// Ce que les tests ont perdu depuis la dernière bonne version.
    #[serde(default)]
    pub reculs: Vec<Recul>,
    /// L'humain les a acceptés.
    #[serde(default)]
    pub reculs_vus: bool,
    /// Les tests qui semblent ne rien vérifier, « fichier : test ».
    #[serde(default)]
    pub creux: Vec<String>,
    /// Combien il y a de tests.
    #[serde(default)]
    pub nombre: u32,
    /// Ce que les tests attrapent, une fois éprouvés.
    #[serde(default)]
    pub detection: Option<Detection>,
}

impl VersionMontree {
    /// Des tests ont disparu, et l'humain ne l'a pas encore accepté.
    pub fn reculs_a_voir(&self) -> bool {
        !self.reculs.is_empty() && !self.reculs_vus
    }

    /// L'image `id` est-elle la sienne, ou celle d'une de ses variantes ?
    fn a_l_image(&self, id: &str) -> bool {
        self.id == id || self.variantes.iter().any(|x| x.id == id)
    }
}

impl Store {
    fn apercus(&self, projet: &str) -> Result<PathBuf> {
        Ok(self.dir(projet)?.join(DOSSIER))
    }

    /// Les versions montrées, la plus récente d'abord. Un fichier illisible ne
    /// bloque pas le projet : l'historique repart de zéro.
    pub fn versions_montrees(&self, projet: &str) -> Vec<VersionMontree> {
        let lu = self
            .apercus(projet)
            .ok()
            .and_then(|d| fs::read(d.join(FICHIER)).ok());
        lu.and_then(|o| serde_json::from_slice(&o).ok())
            .unwrap_or_default()
    }

    /// Garde ces versions, et efface les images de celles qui n'y sont plus.
    pub fn garder_versions_montrees(
        &self,
        projet: &str,
        versions: &[VersionMontree],
    ) -> Result<()> {
        let dossier = self.apercus(projet)?;
        // Pas `create_dir_all` : un projet supprimé entre-temps ne renaît pas.
        if !dossier.is_dir() {
            fs::create_dir(&dossier)?;
        }
        crate::write_atomic(&dossier.join(FICHIER), &serde_json::to_vec(versions)?)?;
        for e in fs::read_dir(&dossier)?.filter_map(std::result::Result::ok) {
            let nom = e.file_name().to_string_lossy().into_owned();
            if let Some(id) = nom.strip_suffix(".png")
                && !versions.iter().any(|v| v.a_l_image(id))
            {
                fs::remove_file(e.path())?;
            }
        }
        Ok(())
    }

    /// Où est l'image de la version `version`.
    pub fn image_montree(&self, projet: &str, version: &str) -> Result<PathBuf> {
        // Un id est écrit par Binome ; celui d'une adresse, par n'importe qui.
        if !crate::id_valide(version) {
            return Err(crate::StoreError::BadId(version.to_string()));
        }
        Ok(self.apercus(projet)?.join(format!("{version}.png")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(id: &str) -> VersionMontree {
        VersionMontree {
            id: id.into(),
            quand: "2026-12-26T00:00:00Z".into(),
            recette: "montrer".into(),
            agent: "a1".into(),
            nom: "Assistant".into(),
            question: "Ça va ?".into(),
            avis: None,
            tests: Tests::default(),
            image: true,
            variantes: vec![Variante {
                id: format!("{id}-a"),
                nom: "A".into(),
                chemin: "/a".into(),
                image: true,
                choisie: false,
            }],
            reculs: vec![],
            reculs_vus: false,
            creux: vec![],
            nombre: 0,
            detection: None,
        }
    }

    #[test]
    fn shown_versions_are_kept_with_their_pictures() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        let p = s.create_project("Appli").unwrap().id;
        assert_eq!(s.versions_montrees(&p), []);
        let toutes = [version("deux"), version("un")];
        s.garder_versions_montrees(&p, &toutes).unwrap();
        for v in ["un", "un-a", "deux", "deux-a"] {
            fs::write(s.image_montree(&p, v).unwrap(), v).unwrap();
        }
        assert_eq!(s.versions_montrees(&p), toutes);
        s.garder_versions_montrees(&p, &toutes[..1]).unwrap();
        assert!(s.image_montree(&p, "deux").unwrap().exists());
        assert!(s.image_montree(&p, "deux-a").unwrap().exists());
        assert!(!s.image_montree(&p, "un").unwrap().exists());
        assert!(!s.image_montree(&p, "un-a").unwrap().exists());
        assert!(s.image_montree(&p, "../project").is_err());
        fs::write(d.path().join(&p).join("apercus/versions.json"), "{").unwrap();
        assert_eq!(s.versions_montrees(&p), []);
        assert_eq!(s.versions_montrees("../x"), []);
        s.trash_project(&p).unwrap();
        assert!(s.garder_versions_montrees(&p, &toutes).is_err());
        assert!(!d.path().join(&p).exists(), "le projet ne renaît pas");
    }

    #[test]
    fn a_version_is_written_for_the_interface() {
        let mut v = version("un");
        v.tests.etat = EtatTests::EnCours;
        let j = serde_json::to_value(&v).unwrap();
        assert_eq!(j["tests"]["etat"], "en-cours");
        // Ce qu'une version plus ancienne de Binome n'écrivait pas.
        let ancien = serde_json::json!({ "id": "a", "quand": "", "recette": "montrer",
            "agent": "a1", "nom": "A", "question": "" });
        let lue: VersionMontree = serde_json::from_value(ancien).unwrap();
        assert_eq!((lue.tests.etat, lue.image), (EtatTests::ApresAvis, false));
        assert_eq!(lue.variantes, []);
        assert!(!lue.reculs_a_voir());
        v.reculs = vec![Recul::default()];
        assert!(v.reculs_a_voir());
        v.reculs_vus = true;
        assert!(!v.reculs_a_voir());
    }
}
