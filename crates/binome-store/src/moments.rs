//! Le journal relu pour la ligne du temps (docs/reperes.md § 5).

use rusqlite::params;

use crate::{Journal, JournalEntry, Result};

impl Journal {
    /// Les `limite` entrées d'avant `avant`, de la plus récente à la plus ancienne.
    pub fn entrees_avant(&self, avant: i64, limite: usize) -> Result<Vec<JournalEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT seq, at, actor_id, actor_name, actor_kind, summary, size
             FROM journal WHERE seq < ?1 ORDER BY seq DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![avant, limite as i64], |r| {
            Ok(JournalEntry {
                seq: r.get(0)?,
                at: r.get(1)?,
                actor_id: r.get(2)?,
                actor_name: r.get(3)?,
                actor_kind: r.get(4)?,
                summary: r.get(5)?,
                size: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Donne à `lire`, dans l'ordre, la mise à jour Loro de chaque entrée à
    /// partir de `depuis`.
    pub fn mises_a_jour(&self, depuis: i64, mut lire: impl FnMut(i64, &[u8])) -> Result<()> {
        let mut stmt = self
            .conn
            .prepare("SELECT seq, update_bin FROM journal WHERE seq >= ?1 ORDER BY seq")?;
        let mut rows = stmt.query(params![depuis])?;
        while let Some(r) = rows.next()? {
            lire(r.get(0)?, r.get_ref(1)?.as_blob().unwrap_or_default());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use binome_core::Actor;

    use crate::Store;

    #[test]
    fn the_journal_is_read_backwards_by_page_and_its_updates_forwards() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.create_project("P").unwrap();
        let j = store.journal(&p.id).unwrap();
        for i in 1..=4u8 {
            j.append(&Actor::system(), &format!("n{i}"), &[i]).unwrap();
        }
        let page = |avant, limite| -> Vec<(i64, String)> {
            let l = j.entrees_avant(avant, limite).unwrap();
            l.into_iter().map(|e| (e.seq, e.summary)).collect()
        };
        assert_eq!(page(i64::MAX, 2), [(5, "n4".into()), (4, "n3".into())]);
        assert_eq!(page(4, 1), [(3, "n2".into())]);
        assert_eq!(page(3, 9).len(), 2);
        assert_eq!(page(1, 9), []);
        let mut lues = Vec::new();
        j.mises_a_jour(4, |seq, maj| lues.push((seq, maj.to_vec())))
            .unwrap();
        assert_eq!(lues, [(4, vec![3]), (5, vec![4])]);
    }
}
