//! La qualité des tests d'un projet dans le temps (voir `docs/qualite.md`) :
//! les tests que l'humain connaît, une mesure à chaque passage complet, et les
//! bugs qu'ils ont laissé passer. Rangé dans `apercus/` du projet.

use std::fs;

use binome_core::essais::Releves;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::apercus::{DOSSIER, EtatTests};
use crate::{Result, Store};

const REFERENCE: &str = "tests.json";
const QUALITE: &str = "qualite.json";
/// Au plus tant de mesures, et tant de bugs.
pub const MESURES_MAX: usize = 300;

/// Un passage complet des tests.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mesure {
    pub quand: String,
    pub version: String,
    /// `reussis` ou `echoues`.
    pub etat: EtatTests,
    /// En secondes.
    pub duree: f64,
    /// Combien il y a de tests, et combien semblent ne rien vérifier.
    #[serde(default)]
    pub tests: u32,
    #[serde(default)]
    pub creux: u32,
    /// Un autre résultat sur le même code.
    #[serde(default)]
    pub instable: bool,
    /// Les petits défauts essayés, et ceux qu'aucun test n'a vus.
    #[serde(default)]
    pub defauts: u32,
    #[serde(default)]
    pub survivants: u32,
}

/// Ce qui aurait dû attraper un bug.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Genre {
    /// Pas encore dit.
    #[default]
    Inconnu,
    /// Un exemple simple de la demande.
    Exemple,
    /// Une valeur limite, une propriété, une entrée au hasard.
    Limites,
    /// Un parcours complet dans l'application.
    Parcours,
    /// Une image comparée.
    Image,
    /// Plusieurs choses en même temps, un délai.
    Moment,
    Autre,
}

/// Un bug que les tests ont laissé passer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bug {
    pub id: String,
    pub quand: String,
    pub resume: String,
    #[serde(default)]
    pub genre: Genre,
    /// Le test qui l'attrape maintenant ; vide : pas encore.
    #[serde(default)]
    pub test: String,
}

/// Du plus ancien au plus récent.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Qualite {
    pub mesures: Vec<Mesure>,
    pub bugs: Vec<Bug>,
}

impl Store {
    fn lire_qualite<T: DeserializeOwned>(&self, projet: &str, fichier: &str) -> Option<T> {
        let chemin = self.dir(projet).ok()?.join(DOSSIER).join(fichier);
        serde_json::from_slice(&fs::read(chemin).ok()?).ok()
    }

    fn garder(&self, projet: &str, fichier: &str, v: &impl Serialize) -> Result<()> {
        let dossier = self.dir(projet)?.join(DOSSIER);
        // Pas `create_dir_all` : un projet supprimé entre-temps ne renaît pas.
        if !dossier.is_dir() {
            fs::create_dir(&dossier)?;
        }
        crate::write_atomic(&dossier.join(fichier), &serde_json::to_vec(v)?)
    }

    /// Les tests de la dernière version que l'humain a trouvée bonne ; `None` :
    /// il n'y en a pas encore.
    pub fn tests_connus(&self, projet: &str) -> Option<Releves> {
        self.lire_qualite(projet, REFERENCE)
    }

    pub fn garder_tests_connus(&self, projet: &str, r: &Releves) -> Result<()> {
        self.garder(projet, REFERENCE, r)
    }

    /// Un fichier illisible ne bloque pas le projet : l'histoire repart de zéro.
    pub fn qualite(&self, projet: &str) -> Qualite {
        self.lire_qualite(projet, QUALITE).unwrap_or_default()
    }

    /// Garde la fin de l'histoire.
    pub fn garder_qualite(&self, projet: &str, q: &Qualite) -> Result<()> {
        let mut q = q.clone();
        let fin = |n: usize| n.saturating_sub(MESURES_MAX);
        q.mesures.drain(..fin(q.mesures.len()));
        q.bugs.drain(..fin(q.bugs.len()));
        self.garder(projet, QUALITE, &q)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quality_of_the_tests_is_kept_over_time() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        let p = s.create_project("Appli").unwrap().id;
        assert_eq!(
            (s.tests_connus(&p), s.qualite(&p)),
            (None, Qualite::default())
        );
        let r = binome_core::essais::relever("def test_a():\n  assert x\n").unwrap();
        let r = Releves::from([("test_a.py".to_string(), r)]);
        s.garder_tests_connus(&p, &r).unwrap();
        assert_eq!(s.tests_connus(&p), Some(r.clone()));

        let mesure = |n: usize| Mesure {
            quand: n.to_string(),
            version: "v".into(),
            etat: EtatTests::Reussis,
            duree: 1.5,
            tests: 3,
            creux: 1,
            instable: false,
            defauts: 0,
            survivants: 0,
        };
        let bug = |n: usize| Bug {
            id: n.to_string(),
            quand: String::new(),
            resume: "Total faux".into(),
            genre: Genre::Limites,
            test: String::new(),
        };
        let q = Qualite {
            mesures: (0..=MESURES_MAX).map(mesure).collect(),
            bugs: (0..=MESURES_MAX).map(bug).collect(),
        };
        s.garder_qualite(&p, &q).unwrap();
        let lue = s.qualite(&p);
        assert_eq!(
            (lue.mesures.len(), lue.bugs.len()),
            (MESURES_MAX, MESURES_MAX)
        );
        assert_eq!((&lue.mesures[0], &lue.bugs[0]), (&mesure(1), &bug(1)));
        assert_eq!(
            serde_json::to_value(&lue.bugs[0]).unwrap()["genre"],
            "limites"
        );
        // Les versions montrées vivent à côté, sans y toucher.
        s.garder_versions_montrees(&p, &[]).unwrap();
        assert_eq!(s.tests_connus(&p), Some(r));

        fs::write(d.path().join(&p).join("apercus/qualite.json"), "{").unwrap();
        assert_eq!(s.qualite(&p), Qualite::default());
        assert_eq!(s.qualite("../x"), Qualite::default());
        s.trash_project(&p).unwrap();
        assert!(s.garder_qualite(&p, &q).is_err());
        assert!(!d.path().join(&p).exists());
    }
}
