//! Les modèles (cartes, canevas, flux) communs à tous les projets : un fichier JSON chacun
//! dans `.modeles/`, à côté des projets (voir `docs/modeles.md`).

use std::fs;
use std::path::{Path, PathBuf};

use binome_core::modeles::{Modele, identifiant};
use binome_langue::tr;

use crate::{Result, Store, StoreError, write_atomic};

const DOSSIER: &str = ".modeles";
/// Où étaient les flux gardés pour tous les projets, avant d'être des modèles.
const ANCIENS_FLUX: &str = ".flux";

/// Fait des flux gardés par un ancien Binome des modèles communs. Ce qui ne se
/// lit pas reste où il est.
pub(crate) fn reprendre_flux(racine: &Path) {
    let ancien = racine.join(ANCIENS_FLUX);
    let Ok(entrees) = fs::read_dir(&ancien) else {
        return;
    };
    let mut fichiers: Vec<PathBuf> = entrees.flatten().map(|e| e.path()).collect();
    fichiers.sort();
    for f in fichiers {
        let _ = reprendre_un(racine, &f);
    }
    // Vide, il disparaît ; sinon ce qui reste s'y trouve encore.
    let _ = fs::remove_dir(&ancien);
}

fn reprendre_un(racine: &Path, fichier: &Path) -> std::result::Result<(), String> {
    let texte = fs::read(fichier).map_err(|e| e.to_string())?;
    let flux: serde_json::Value = serde_json::from_slice(&texte).map_err(|e| e.to_string())?;
    let nom = flux["nom"].as_str().unwrap_or_default().trim().to_string();
    let description = flux["description"].as_str().unwrap_or_default().to_string();
    let dossier = racine.join(DOSSIER);
    let pris = |id: &str| dossier.join(format!("{id}.json")).exists();
    let mut id = identifiant(&nom);
    if pris(&id) {
        id += "-flux";
    }
    if pris(&id) {
        return Err(tr!("« {id} » est déjà un modèle"));
    }
    let m = Modele::de_flux((&id, &nom, &description), 1, flux);
    let v = serde_json::to_value(&m).map_err(|e| e.to_string())?;
    let m = Modele::lire(&v)?;
    fs::create_dir_all(&dossier).map_err(|e| e.to_string())?;
    let texte = serde_json::to_vec_pretty(&m).map_err(|e| e.to_string())?;
    write_atomic(&dossier.join(format!("{id}.json")), &texte).map_err(|e| e.to_string())?;
    fs::remove_file(fichier).map_err(|e| e.to_string())
}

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
    fn flows_kept_by_an_older_binome_become_models() {
        let dir = tempfile::tempdir().unwrap();
        let ancien = dir.path().join(".flux");
        fs::create_dir_all(&ancien).unwrap();
        let s = Store::open(dir.path()).unwrap();
        assert!(!ancien.exists(), "vide, il s'en va");
        s.enregistrer_modele(&modele("tri", "Tri")).unwrap();
        fs::create_dir_all(&ancien).unwrap();
        let ecrire = |f: &str, v: serde_json::Value| {
            fs::write(ancien.join(f), v.to_string()).unwrap();
        };
        ecrire(
            "relire.json",
            json!({ "nom": "Relire", "description": "Deux fois." }),
        );
        ecrire("tri.json", json!({ "nom": "Tri" }));
        ecrire("sans-nom.json", json!({}));
        let s = Store::open(dir.path()).unwrap();
        let lus: Vec<(String, String, bool)> = s
            .modeles_communs()
            .into_iter()
            .map(|m| (m.id, m.description, m.flux.is_some()))
            .collect();
        let attendu = [
            ("relire", "Deux fois.", true),
            ("tri", "", false),
            ("tri-flux", "", true),
        ];
        assert_eq!(lus, attendu.map(|(a, b, c)| (a.into(), b.into(), c)));
        assert_eq!(
            s.modeles_communs()[0].flux,
            Some(json!({ "nom": "Relire", "description": "Deux fois." }))
        );
        let restent: Vec<_> = fs::read_dir(&ancien).unwrap().flatten().collect();
        assert_eq!(restent.len(), 1, "l'illisible n'est pas perdu");
        // Deux noms pris : rien ne s'écrase.
        ecrire("tri.json", json!({ "nom": "Tri" }));
        Store::open(dir.path()).unwrap();
        assert!(ancien.join("tri.json").exists());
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
