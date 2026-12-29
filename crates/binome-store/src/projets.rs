//! Les modèles de projet que l'humain garde : un fichier JSON chacun dans
//! `.modeles-de-projet/`, à côté des projets (voir `docs/modeles-de-projet.md`).

use std::fs;
use std::path::PathBuf;

use binome_core::modeles::identifiant;
use binome_core::projets::{ModeleDeProjet, livres};
use binome_langue::tr;

use crate::{Result, Store, StoreError, write_atomic};

const DOSSIER: &str = ".modeles-de-projet";
/// Un fichier plus gros est ignoré, et ne s'écrit pas.
const MAX_OCTETS: u64 = 5 * 1024 * 1024;

fn est_livre(id: &str) -> bool {
    livres().iter().any(|m| m.id == id)
}

impl Store {
    fn fichier_modele_de_projet(&self, id: &str) -> Result<PathBuf> {
        if id.is_empty() || id != identifiant(id) {
            return Err(StoreError::BadId(id.to_string()));
        }
        Ok(self.root().join(DOSSIER).join(format!("{id}.json")))
    }

    /// Les modèles de projet gardés, par nom. Chaque fichier est vérifié comme
    /// s'il venait d'ailleurs : illisible, trop gros, ou sous un autre nom que
    /// son id, il est ignoré.
    pub fn modeles_de_projet(&self) -> Vec<ModeleDeProjet> {
        let Ok(entrees) = fs::read_dir(self.root().join(DOSSIER)) else {
            return Vec::new();
        };
        let mut liste: Vec<ModeleDeProjet> = entrees
            .flatten()
            .filter_map(|e| {
                let nom = e.file_name().into_string().ok()?;
                self.lire_modele_de_projet(nom.strip_suffix(".json")?)
            })
            .collect();
        liste.sort_by(|a, b| a.nom.cmp(&b.nom).then(a.id.cmp(&b.id)));
        liste
    }

    fn lire_modele_de_projet(&self, id: &str) -> Option<ModeleDeProjet> {
        let fichier = self.fichier_modele_de_projet(id).ok()?;
        if fs::metadata(&fichier).ok()?.len() > MAX_OCTETS {
            return None;
        }
        let v = serde_json::from_slice(&fs::read(fichier).ok()?).ok()?;
        let m = ModeleDeProjet::lire(&v).ok()?;
        (m.id == id && !est_livre(id)).then_some(m)
    }

    /// Garde un modèle de projet, à la place de celui du même id.
    pub fn enregistrer_modele_de_projet(&self, modele: &ModeleDeProjet) -> Result<()> {
        let fichier = self.fichier_modele_de_projet(&modele.id)?;
        if est_livre(&modele.id) {
            return Err(StoreError::BadId(modele.id.clone()));
        }
        let octets = serde_json::to_vec_pretty(modele)?;
        if octets.len() as u64 > MAX_OCTETS {
            return Err(std::io::Error::other(tr!("modèle de projet trop gros")).into());
        }
        fs::create_dir_all(self.root().join(DOSSIER))?;
        write_atomic(&fichier, &octets)
    }

    /// Efface un modèle gardé ; les projets qui en viennent restent.
    pub fn effacer_modele_de_projet(&self, id: &str) -> Result<()> {
        fs::remove_file(self.fichier_modele_de_projet(id)?)
            .map_err(|_| StoreError::NotFound(id.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn modele(id: &str, nom: &str) -> ModeleDeProjet {
        ModeleDeProjet::lire(&json!({ "id": id, "nom": nom, "version": 1 })).unwrap()
    }

    #[test]
    fn kept_project_models_are_checked_files() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path()).unwrap();
        assert!(s.modeles_de_projet().is_empty());
        for (id, nom) in [("b", "Zèbre"), ("a", "Zèbre"), ("c", "Avion")] {
            s.enregistrer_modele_de_projet(&modele(id, nom)).unwrap();
        }
        let ids = || -> Vec<String> { s.modeles_de_projet().into_iter().map(|m| m.id).collect() };
        assert_eq!(ids(), ["c", "a", "b"]);
        assert_eq!(s.modeles_de_projet()[0], modele("c", "Avion"));

        // Ce que quelqu'un d'autre a pu écrire là.
        let dossier = dir.path().join(DOSSIER);
        let ecrire = |f: &str, v: serde_json::Value| {
            fs::write(dossier.join(f), v.to_string()).unwrap();
        };
        fs::write(dossier.join("casse.json"), "{").unwrap();
        ecrire("autre.json", json!(modele("a", "Pris")));
        ecrire("Maj.json", json!(modele("a", "Pris")));
        ecrire("a.txt", json!(modele("a", "Pris")));
        ecrire("logiciel.json", json!(modele("logiciel", "Faux livré")));
        ecrire(
            "droit.json",
            json!({ "id": "droit", "nom": "D", "version": 1, "network": "unlimited" }),
        );
        assert_eq!(ids(), ["c", "a", "b"]);

        s.effacer_modele_de_projet("a").unwrap();
        assert_eq!(ids(), ["c", "b"]);
        assert!(matches!(
            s.effacer_modele_de_projet("a"),
            Err(StoreError::NotFound(_))
        ));
        for id in ["../b", "", "b/../c"] {
            assert!(matches!(
                s.effacer_modele_de_projet(id),
                Err(StoreError::BadId(_))
            ));
        }
        for id in ["../x", "logiciel"] {
            let m = ModeleDeProjet {
                id: id.into(),
                ..modele("a", "A")
            };
            assert!(matches!(
                s.enregistrer_modele_de_projet(&m),
                Err(StoreError::BadId(_))
            ));
        }
        assert!(s.list_projects().unwrap().is_empty());
    }

    #[test]
    fn a_kept_model_has_a_maximum_size() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path()).unwrap();
        let mut m = modele("gros", "Gros");
        m.contenu.notes = vec![String::new()];
        let vide = serde_json::to_vec_pretty(&m).unwrap().len();
        m.contenu.notes = vec!["x".repeat(5 * 1024 * 1024 - vide)];
        s.enregistrer_modele_de_projet(&m).unwrap();
        assert_eq!(s.modeles_de_projet().len(), 1);
        m.contenu.notes[0].push('x');
        let e = s.enregistrer_modele_de_projet(&m).unwrap_err();
        assert!(e.to_string().contains("modèle de projet trop gros"), "{e}");
        let fichier = dir.path().join(DOSSIER).join("gros.json");
        fs::write(&fichier, serde_json::to_vec_pretty(&m).unwrap()).unwrap();
        assert!(s.modeles_de_projet().is_empty());
    }
}
