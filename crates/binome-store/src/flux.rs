//! Les exécutions des flux (voir `docs/flux.md`), gardées dans la table
//! `flux_executions` du journal du projet : de quoi relire chaque étape.

use rusqlite::{OptionalExtension, params};

use std::collections::BTreeMap;

use crate::{Journal, Result, Store};

/// Devant l'id du flux, pour l'essai d'une seule étape.
pub const ESSAI: &str = "essai:";

/// La table, créée à l'ouverture du journal.
pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS flux_executions (
     id    TEXT PRIMARY KEY,
     flux  TEXT NOT NULL,
     debut TEXT NOT NULL,
     finie INTEGER NOT NULL,
     json  TEXT NOT NULL
 );
 CREATE INDEX IF NOT EXISTS flux_executions_flux ON flux_executions (flux, debut);";

/// Une exécution telle qu'elle est rangée ; `json` est écrit et relu par le
/// moteur des flux.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Execution {
    pub id: String,
    pub flux: String,
    /// Date RFC 3339.
    pub debut: String,
    pub finie: bool,
    pub json: String,
}

impl Journal {
    /// Range une exécution, ou son nouvel état ; au plus `garder` exécutions
    /// finies restent pour un même flux.
    pub fn flux_ranger(&self, e: &Execution, garder: u32) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO flux_executions (id, flux, debut, finie, json) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![e.id, e.flux, e.debut, e.finie, e.json],
        )?;
        if e.finie {
            self.conn.execute(
                "DELETE FROM flux_executions WHERE flux = ?1 AND finie AND id NOT IN
                 (SELECT id FROM flux_executions WHERE flux = ?1 AND finie ORDER BY debut DESC, rowid DESC LIMIT ?2)",
                params![e.flux, garder],
            )?;
        }
        Ok(())
    }

    /// Les dernières exécutions, de la plus récente à la plus ancienne ; d'un
    /// flux, ou de tous.
    pub fn flux_executions(&self, flux: Option<&str>, limite: u32) -> Result<Vec<Execution>> {
        let mut q = self.conn.prepare(
            "SELECT id, flux, debut, finie, json FROM flux_executions
             WHERE ?1 IS NULL OR flux = ?1 ORDER BY debut DESC, rowid DESC LIMIT ?2",
        )?;
        let lignes = q.query_map(params![flux, limite], ligne)?;
        Ok(lignes.collect::<rusqlite::Result<_>>()?)
    }

    pub fn flux_execution(&self, id: &str) -> Result<Option<Execution>> {
        let sql = "SELECT id, flux, debut, finie, json FROM flux_executions WHERE id = ?1";
        Ok(self.conn.query_row(sql, [id], ligne).optional()?)
    }

    /// Celles que l'arrêt de Binome a coupées.
    pub fn flux_en_cours(&self) -> Result<Vec<Execution>> {
        let mut q = self.conn.prepare(
            "SELECT id, flux, debut, finie, json FROM flux_executions WHERE NOT finie ORDER BY debut",
        )?;
        Ok(q.query_map([], ligne)?.collect::<rusqlite::Result<_>>()?)
    }

    /// Oublie les exécutions, les essais et les versions des flux qui
    /// n'existent plus.
    pub fn flux_ne_garder_que(&self, existants: &[&str]) -> Result<()> {
        let mut q = self
            .conn
            .prepare("SELECT flux FROM flux_executions UNION SELECT flux FROM flux_versions")?;
        let connus = q.query_map([], |r| r.get::<_, String>(0))?;
        for flux in connus.collect::<rusqlite::Result<Vec<_>>>()? {
            let id = flux.strip_prefix(ESSAI).unwrap_or(&flux);
            if !existants.contains(&id) {
                self.conn
                    .execute("DELETE FROM flux_executions WHERE flux = ?1", [&flux])?;
                self.conn
                    .execute("DELETE FROM flux_versions WHERE flux = ?1", [&flux])?;
            }
        }
        Ok(())
    }
}

/// Le dossier des flux d'un projet, un fichier lisible par flux.
const DOSSIER: &str = "flux";
/// Les flux que l'humain garde pour tous ses projets.
const COMMUNS: &str = ".flux";

/// Écrit ces fichiers `<nom>.json` et retire les autres ; ce qui n'a pas
/// changé n'est pas réécrit.
fn ranger_fichiers(dossier: &std::path::Path, voulus: &BTreeMap<String, String>) -> Result<()> {
    if voulus.is_empty() && !dossier.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(dossier)?;
    for f in std::fs::read_dir(dossier)?.flatten() {
        let chemin = f.path();
        let json = chemin.extension().is_some_and(|e| e == "json");
        let nom = chemin.file_stem().and_then(|n| n.to_str()).unwrap_or("");
        if json && !voulus.contains_key(nom) {
            std::fs::remove_file(&chemin)?;
        }
    }
    for (nom, texte) in voulus {
        let chemin = dossier.join(format!("{nom}.json"));
        if std::fs::read_to_string(&chemin).ok().as_ref() != Some(texte) {
            crate::write_atomic(&chemin, texte.as_bytes())?;
        }
    }
    Ok(())
}

impl Store {
    /// Range la copie lisible des flux d'un projet (nom de fichier, contenu).
    pub fn exporter_flux(&self, id: &str, flux: &BTreeMap<String, String>) -> Result<()> {
        ranger_fichiers(&self.dir(id)?.join(DOSSIER), flux)
    }

    /// Le projet a-t-il des flux ? Lu sans ouvrir le projet.
    pub fn a_des_flux(&self, id: &str) -> bool {
        self.dir(id)
            .and_then(|d| Ok(std::fs::read_dir(d.join(DOSSIER))?.next().is_some()))
            .unwrap_or(false)
    }

    /// Les flux gardés pour tous les projets : nom de fichier et contenu.
    pub fn flux_communs(&self) -> BTreeMap<String, String> {
        let fichiers = std::fs::read_dir(self.root().join(COMMUNS));
        fichiers
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|f| {
                let chemin = f.path();
                let nom = chemin.file_stem()?.to_str()?.to_string();
                chemin.extension().filter(|e| *e == "json")?;
                Some((nom, std::fs::read_to_string(&chemin).ok()?))
            })
            .collect()
    }

    /// Garde un flux pour tous les projets, ou l'oublie (`None`). `nom` est
    /// déjà un identifiant.
    pub fn garder_flux_commun(&self, nom: &str, texte: Option<&str>) -> Result<()> {
        let mut tous = self.flux_communs();
        match texte {
            Some(t) => drop(tous.insert(nom.to_string(), t.to_string())),
            None => drop(tous.remove(nom)),
        }
        ranger_fichiers(&self.root().join(COMMUNS), &tous)
    }
}

fn ligne(r: &rusqlite::Row) -> rusqlite::Result<Execution> {
    Ok(Execution {
        id: r.get(0)?,
        flux: r.get(1)?,
        debut: r.get(2)?,
        finie: r.get(3)?,
        json: r.get(4)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;

    fn e(id: &str, flux: &str, debut: u32, finie: bool) -> Execution {
        Execution {
            id: id.into(),
            flux: flux.into(),
            debut: format!("2026-01-01T00:00:{debut:02}Z"),
            finie,
            json: format!("{{\"n\":{debut}}}"),
        }
    }

    fn ids(l: Vec<Execution>) -> String {
        l.into_iter().map(|e| e.id).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn executions_are_kept_updated_and_trimmed_per_flow() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let j = store
            .journal(&store.create_project("P").unwrap().id)
            .unwrap();
        for (id, flux, debut) in [("a", "f", 1), ("b", "f", 2), ("x", "g", 3), ("c", "f", 4)] {
            j.flux_ranger(&e(id, flux, debut, true), 50).unwrap();
        }
        j.flux_ranger(&e("d", "f", 5, false), 1).unwrap();
        assert_eq!(
            ids(j.flux_executions(None, 10).unwrap()),
            "d c x b a",
            "rien n'est effacé avant la fin"
        );
        assert_eq!(ids(j.flux_executions(None, 2).unwrap()), "d c");
        assert_eq!(ids(j.flux_executions(Some("f"), 10).unwrap()), "d c b a");
        assert_eq!(ids(j.flux_en_cours().unwrap()), "d");
        assert_eq!(j.flux_execution("d").unwrap(), Some(e("d", "f", 5, false)));
        assert_eq!(j.flux_execution("z").unwrap(), None);

        j.flux_ranger(&e("d", "f", 5, true), 2).unwrap();
        assert_eq!(
            ids(j.flux_executions(None, 10).unwrap()),
            "d c x",
            "deux par flux"
        );
        assert_eq!(ids(j.flux_en_cours().unwrap()), "");
        j.flux_ranger(&e("essai", "essai:f", 9, true), 2).unwrap();
        j.flux_ranger(&e("essai-g", "essai:g", 9, true), 2).unwrap();
        j.flux_ne_garder_que(&["g", "f"]).unwrap();
        assert!(j.flux_execution("essai").unwrap().is_some());
        j.flux_ne_garder_que(&["g"]).unwrap();
        assert_eq!(ids(j.flux_executions(None, 10).unwrap()), "essai-g x");
    }

    #[test]
    fn a_running_execution_is_never_trimmed() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let j = store
            .journal(&store.create_project("P").unwrap().id)
            .unwrap();
        j.flux_ranger(&e("a", "f", 1, false), 1).unwrap();
        j.flux_ranger(&e("b", "f", 2, true), 1).unwrap();
        j.flux_ranger(&e("c", "f", 3, true), 1).unwrap();
        assert_eq!(ids(j.flux_executions(None, 10).unwrap()), "c a");
    }

    #[test]
    fn flows_have_a_readable_copy_and_a_library_for_every_project() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(d.path()).unwrap();
        let p = store.create_project("P").unwrap().id;
        let table = |l: &[(&str, &str)]| -> BTreeMap<String, String> {
            l.iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect()
        };
        store.exporter_flux(&p, &table(&[])).unwrap();
        assert!(!store.a_des_flux(&p));
        assert!(!d.path().join(&p).join("flux").exists(), "rien à écrire");
        store
            .exporter_flux(&p, &table(&[("a", "1"), ("b", "2")]))
            .unwrap();
        assert!(store.a_des_flux(&p));
        let lire = |n: &str| std::fs::read_to_string(d.path().join(&p).join("flux").join(n)).ok();
        assert_eq!(
            (lire("a.json"), lire("b.json")),
            (Some("1".into()), Some("2".into()))
        );
        // Un fichier que Binome n'a pas écrit reste.
        std::fs::write(d.path().join(&p).join("flux/notes.txt"), "x").unwrap();
        store.exporter_flux(&p, &table(&[("b", "3")])).unwrap();
        assert_eq!((lire("a.json"), lire("b.json")), (None, Some("3".into())));
        assert_eq!(lire("notes.txt").as_deref(), Some("x"));
        assert!(!store.a_des_flux("absent"));

        assert!(store.flux_communs().is_empty());
        store.garder_flux_commun("a", Some("1")).unwrap();
        store.garder_flux_commun("b", Some("2")).unwrap();
        store.garder_flux_commun("a", None).unwrap();
        assert_eq!(store.flux_communs(), table(&[("b", "2")]));
        assert_eq!(store.list_projects().unwrap().len(), 1, "pas un projet");
    }
}
