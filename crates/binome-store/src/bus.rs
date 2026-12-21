//! Les dernières valeurs du bus des cartes (voir `docs/cartes.md`, § 12) :
//! table `bus_dernieres` du journal du projet, pour qu'une carte qui
//! s'abonne après un redémarrage reçoive encore la dernière valeur d'un sujet.

use rusqlite::params;

use crate::{Journal, Result};

/// La table, créée à l'ouverture du journal. `canevas` vide : tout le projet.
pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS bus_dernieres (
     sujet     TEXT NOT NULL,
     canevas   TEXT NOT NULL,
     evenement TEXT NOT NULL,
     PRIMARY KEY (sujet, canevas)
 );";

impl Journal {
    /// Range la dernière valeur d'un sujet vers un canevas (`None` : tout le
    /// projet), en JSON ; elle remplace la précédente.
    pub fn bus_ecrire_derniere(
        &self,
        sujet: &str,
        canevas: Option<&str>,
        evenement: &str,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO bus_dernieres (sujet, canevas, evenement) VALUES (?1, ?2, ?3)
             ON CONFLICT (sujet, canevas) DO UPDATE SET evenement = excluded.evenement",
            params![sujet, canevas.unwrap_or_default(), evenement],
        )?;
        Ok(())
    }

    /// Toutes les dernières valeurs, en JSON, par sujet puis canevas.
    pub fn bus_dernieres(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT evenement FROM bus_dernieres ORDER BY sujet, canevas")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use crate::Store;

    #[test]
    fn the_last_values_are_kept_per_topic_and_canvas() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let id = store.create_project("p").unwrap().id;
        let j = store.journal(&id).unwrap();
        assert!(j.bus_dernieres().unwrap().is_empty());
        j.bus_ecrire_derniere("x", None, "1").unwrap();
        j.bus_ecrire_derniere("x", Some("a"), "2").unwrap();
        j.bus_ecrire_derniere("b", None, "3").unwrap();
        j.bus_ecrire_derniere("x", None, "4").unwrap();
        assert_eq!(j.bus_dernieres().unwrap(), ["3", "4", "2"]);
        drop(j);
        // Elles restent après la réouverture du journal.
        let j = store.journal(&id).unwrap();
        assert_eq!(j.bus_dernieres().unwrap().len(), 3);
    }
}
