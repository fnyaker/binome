//! Les versions des flux (voir `docs/flux.md`, § 7), comme celles des cartes :
//! table `flux_versions` du journal du projet.

use rusqlite::{OptionalExtension, Row, params};
use serde::Serialize;

use crate::{Journal, Result, now};

/// La table, créée à l'ouverture du journal.
pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS flux_versions (
     flux       TEXT NOT NULL,
     n          INTEGER NOT NULL,
     at         TEXT NOT NULL,
     actor_id   TEXT NOT NULL,
     actor_name TEXT NOT NULL,
     agent      INTEGER NOT NULL,
     summary    TEXT NOT NULL,
     a_valider  INTEGER NOT NULL,
     json       TEXT NOT NULL,
     PRIMARY KEY (flux, n)
 );";

const COLONNES: &str = "n, at, actor_id, actor_name, agent, summary, a_valider, json";

/// Un état du flux à ranger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nouvelle<'a> {
    pub actor_id: &'a str,
    pub actor_name: &'a str,
    /// Un agent l'a écrit.
    pub agent: bool,
    pub summary: &'a str,
    /// L'humain ne l'a pas encore accepté.
    pub a_valider: bool,
    pub json: &'a str,
}

/// Une version d'un flux ; son contenu ne part pas vers l'interface tel quel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionFlux {
    pub n: u32,
    pub at: String,
    pub actor_id: String,
    pub actor_name: String,
    pub agent: bool,
    pub summary: String,
    pub a_valider: bool,
    #[serde(skip)]
    pub json: String,
}

fn ligne(r: &Row) -> rusqlite::Result<VersionFlux> {
    Ok(VersionFlux {
        n: r.get(0)?,
        at: r.get(1)?,
        actor_id: r.get(2)?,
        actor_name: r.get(3)?,
        agent: r.get(4)?,
        summary: r.get(5)?,
        a_valider: r.get(6)?,
        json: r.get(7)?,
    })
}

impl Journal {
    /// Range une version ; seules les `garder` dernières restent.
    pub fn flux_version_ajouter(&self, flux: &str, v: &Nouvelle, garder: u32) -> Result<()> {
        self.conn.execute(
            "INSERT INTO flux_versions (flux, n, at, actor_id, actor_name, agent, summary, a_valider, json)
             VALUES (?1, (SELECT COALESCE(MAX(n), 0) + 1 FROM flux_versions WHERE flux = ?1), ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![flux, now(), v.actor_id, v.actor_name, v.agent, v.summary, v.a_valider, v.json],
        )?;
        self.conn.execute(
            "DELETE FROM flux_versions WHERE flux = ?1 AND n <=
             (SELECT MAX(n) FROM flux_versions WHERE flux = ?1) - ?2",
            params![flux, garder],
        )?;
        Ok(())
    }

    /// Récrit la version `n`, sans changer sa date.
    pub fn flux_version_recrire(&self, flux: &str, n: u32, v: &Nouvelle) -> Result<()> {
        self.conn.execute(
            "UPDATE flux_versions SET summary = ?3, a_valider = ?4, json = ?5 WHERE flux = ?1 AND n = ?2",
            params![flux, n, v.summary, v.a_valider, v.json],
        )?;
        Ok(())
    }

    /// L'humain a accepté la dernière version, ou ne l'a plus acceptée.
    pub fn flux_version_a_valider(&self, flux: &str, a_valider: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE flux_versions SET a_valider = ?2 WHERE flux = ?1 AND n =
             (SELECT MAX(n) FROM flux_versions WHERE flux = ?1)",
            params![flux, a_valider],
        )?;
        Ok(())
    }

    pub fn flux_version_oublier(&self, flux: &str, n: u32) -> Result<()> {
        let sql = "DELETE FROM flux_versions WHERE flux = ?1 AND n = ?2";
        self.conn.execute(sql, params![flux, n])?;
        Ok(())
    }

    /// Les versions d'un flux, la plus récente d'abord.
    pub fn flux_versions(&self, flux: &str) -> Result<Vec<VersionFlux>> {
        let mut q = self.conn.prepare(&format!(
            "SELECT {COLONNES} FROM flux_versions WHERE flux = ?1 ORDER BY n DESC"
        ))?;
        Ok(q.query_map([flux], ligne)?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn flux_version(&self, flux: &str, n: u32) -> Result<Option<VersionFlux>> {
        let sql = format!("SELECT {COLONNES} FROM flux_versions WHERE flux = ?1 AND n = ?2");
        let lue = self.conn.query_row(&sql, params![flux, n], ligne);
        Ok(lue.optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;

    fn v<'a>(json: &'a str, summary: &'a str) -> Nouvelle<'a> {
        Nouvelle {
            actor_id: "h",
            actor_name: "Maître",
            agent: false,
            summary,
            a_valider: false,
            json,
        }
    }

    fn journal() -> (tempfile::TempDir, Journal) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.create_project("p").unwrap();
        let j = store.journal(&p.id).unwrap();
        (dir, j)
    }

    #[test]
    fn versions_are_counted_per_flow_and_the_oldest_leave() {
        let (_d, j) = journal();
        for i in 1..=5 {
            j.flux_version_ajouter("f", &v(&i.to_string(), "x"), 3)
                .unwrap();
        }
        j.flux_version_ajouter("g", &v("a", "création"), 3).unwrap();
        let n = |f: &str| -> Vec<(u32, String)> {
            let l = j.flux_versions(f).unwrap().into_iter();
            l.map(|v| (v.n, v.json)).collect()
        };
        assert_eq!(n("f"), [(5, "5".into()), (4, "4".into()), (3, "3".into())]);
        assert_eq!(n("g"), [(1, "a".into())]);
        assert_eq!(j.flux_version("f", 4).unwrap().unwrap().json, "4");
        assert_eq!(j.flux_version("f", 2).unwrap(), None);
        // Le réglage baisse : les plus anciennes partent à la suivante.
        j.flux_version_ajouter("f", &v("6", "x"), 1).unwrap();
        assert_eq!(n("f"), [(6, "6".into())]);
        // Un flux supprimé les emporte.
        j.flux_ne_garder_que(&["f"]).unwrap();
        assert_eq!((n("f").len(), n("g").len()), (1, 0));
    }

    #[test]
    fn the_last_version_can_be_written_again_accepted_or_forgotten() {
        let (_d, j) = journal();
        j.flux_version_ajouter("f", &v("1", "création"), 9).unwrap();
        let agent = Nouvelle {
            actor_id: "a1",
            actor_name: "Ada",
            agent: true,
            a_valider: true,
            ..v("2", "nom")
        };
        j.flux_version_ajouter("f", &agent, 9).unwrap();
        let lue = |n| j.flux_version("f", n).unwrap().unwrap();
        let vue = lue(2);
        assert!(vue.agent && vue.a_valider && vue.at.contains('T'));
        assert_eq!(
            (vue.actor_id.as_str(), vue.actor_name.as_str()),
            ("a1", "Ada")
        );
        j.flux_version_a_valider("f", false).unwrap();
        assert!(!lue(2).a_valider);
        j.flux_version_a_valider("f", true).unwrap();
        assert!(lue(2).a_valider && !lue(1).a_valider);
        j.flux_version_recrire("f", 2, &v("3", "nom, et un autre changement"))
            .unwrap();
        let apres = lue(2);
        assert_eq!((apres.json.as_str(), apres.at), ("3", vue.at));
        assert_eq!(apres.summary, "nom, et un autre changement");
        assert_eq!(apres.actor_id, "a1", "l'auteur reste");
        assert_eq!(lue(1).json, "1");
        j.flux_version_oublier("f", 2).unwrap();
        assert_eq!(j.flux_versions("f").unwrap().len(), 1);
        assert_eq!(
            serde_json::to_value(lue(1)).unwrap(),
            serde_json::json!({
                "n": 1, "at": lue(1).at, "actorId": "h", "actorName": "Maître",
                "agent": false, "summary": "création", "aValider": false
            })
        );
    }
}
