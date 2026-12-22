//! Les modèles de cartes communs à tous les projets : un fichier JSON chacun
//! dans `.modeles/`, à côté des projets (voir `docs/modeles.md`).

use std::fs;
use std::path::PathBuf;

use binome_core::modeles::{Modele, identifiant};

use crate::{Result, Store, StoreError, write_atomic};

const DOSSIER: &str = ".modeles";

impl Store {
    fn fichier_modele(&self, id: &str) -> Result<PathBuf> {
        if id.is_empty() || id != identifiant(id) {
            return Err(StoreError::BadId(id.to_string()));
        }
        Ok(self.root().join(DOSSIER).join(format!("{id}.json")))
    }

    /// Les modèles communs, par nom. Un fichier illisible est ignoré.
    pub fn modeles_communs(&self) -> Vec<Modele> {
        let Ok(entrees) = fs::read_dir(self.root().join(DOSSIER)) else {
            return Vec::new();
        };
        let mut liste: Vec<Modele> = entrees
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| serde_json::from_slice(&fs::read(e.path()).ok()?).ok())
            .filter_map(|v| Modele::lire(&v).ok())
            .collect();
        liste.sort_by(|a, b| a.nom.cmp(&b.nom).then(a.id.cmp(&b.id)));
        liste
    }

    pub fn enregistrer_modele(&self, modele: &Modele) -> Result<()> {
        let fichier = self.fichier_modele(&modele.id)?;
        fs::create_dir_all(self.root().join(DOSSIER))?;
        write_atomic(&fichier, &serde_json::to_vec_pretty(modele)?)
    }

    /// Efface un modèle commun ; les cartes qui en viennent restent.
    pub fn effacer_modele(&self, id: &str) -> Result<()> {
        fs::remove_file(self.fichier_modele(id)?).map_err(|_| StoreError::NotFound(id.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn modele(id: &str, nom: &str) -> Modele {
        Modele::lire(&json!({ "id": id, "nom": nom, "version": 1, "html": "<p>" })).unwrap()
    }

    #[test]
    fn shared_models_are_files_next_to_the_projects() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path()).unwrap();
        assert!(s.modeles_communs().is_empty());
        s.enregistrer_modele(&modele("b", "Zèbre")).unwrap();
        s.enregistrer_modele(&modele("a", "Zèbre")).unwrap();
        s.enregistrer_modele(&modele("c", "Avion")).unwrap();
        let ids =
            |s: &Store| -> Vec<String> { s.modeles_communs().into_iter().map(|m| m.id).collect() };
        assert_eq!(ids(&s), ["c", "a", "b"]);
        assert_eq!(s.modeles_communs()[0], modele("c", "Avion"));
        let dossier = dir.path().join(".modeles");
        fs::write(dossier.join("casse.json"), "{").unwrap();
        fs::write(dossier.join("faux.json"), "{}").unwrap();
        fs::copy(dossier.join("a.json"), dossier.join("a.txt")).unwrap();
        assert_eq!(ids(&s), ["c", "a", "b"]);
        s.effacer_modele("a").unwrap();
        assert_eq!(ids(&s), ["c", "b"]);
        assert!(matches!(
            s.effacer_modele("a"),
            Err(StoreError::NotFound(_))
        ));
        assert!(matches!(
            s.effacer_modele("../b"),
            Err(StoreError::BadId(_))
        ));
        assert!(matches!(s.effacer_modele(""), Err(StoreError::BadId(_))));
        assert!(s.list_projects().unwrap().is_empty());
    }
}
