//! L'historique du code des cartes (voir `docs/cartes.md`, § 10) : table
//! `card_versions` du journal du projet.

use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::{Journal, Result, now};

/// Au plus 200 versions par carte : les plus anciennes partent.
pub const MAX_VERSIONS: usize = 200;

/// Les tables, créées à l'ouverture du journal. Le module Rust d'une version
/// (docs/rust.md) et son back-end (docs/back-end.md) sont à part, quand elle en
/// a un : un journal d'avant n'a rien à convertir.
pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS card_versions (
     card       TEXT NOT NULL,
     n          INTEGER NOT NULL,
     at         TEXT NOT NULL,
     actor_id   TEXT NOT NULL,
     actor_name TEXT NOT NULL,
     summary    TEXT NOT NULL,
     html       TEXT NOT NULL,
     css        TEXT NOT NULL,
     js         TEXT NOT NULL,
     manifest   TEXT NOT NULL,
     PRIMARY KEY (card, n)
 );
 CREATE TABLE IF NOT EXISTS card_versions_rust (
     card       TEXT NOT NULL,
     n          INTEGER NOT NULL,
     rust       TEXT NOT NULL,
     PRIMARY KEY (card, n)
 );
 CREATE TABLE IF NOT EXISTS card_versions_backend (
     card       TEXT NOT NULL,
     n          INTEGER NOT NULL,
     backend    TEXT NOT NULL,
     PRIMARY KEY (card, n)
 );";

/// Le code d'une carte à ranger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewVersion<'a> {
    pub card: &'a str,
    pub actor_id: &'a str,
    pub actor_name: &'a str,
    pub summary: &'a str,
    pub html: &'a str,
    pub css: &'a str,
    pub js: &'a str,
    /// Son module Rust ; vide, elle n'en a pas.
    pub rust: &'a str,
    /// Le code de son back-end ; vide de même.
    pub backend: &'a str,
    /// Le manifeste en JSON.
    pub manifest: &'a str,
}

/// Une version, sans son code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionInfo {
    pub n: u32,
    pub at: String,
    pub actor_id: String,
    pub actor_name: String,
    pub summary: String,
}

/// Une version et son code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    #[serde(flatten)]
    pub info: VersionInfo,
    pub html: String,
    pub css: String,
    pub js: String,
    pub rust: String,
    pub backend: String,
    pub manifest: String,
}

impl Journal {
    /// Range le code d'une carte s'il diffère de sa dernière version ; rend
    /// le numéro de la nouvelle version, ou `None` si rien n'a changé.
    pub fn add_card_version(&self, v: &NewVersion) -> Result<Option<u32>> {
        let last = self.last_card_version(v.card)?;
        if let Some(l) = &last
            && (
                l.html.as_str(),
                l.css.as_str(),
                l.js.as_str(),
                l.rust.as_str(),
                l.backend.as_str(),
                l.manifest.as_str(),
            ) == (v.html, v.css, v.js, v.rust, v.backend, v.manifest)
        {
            return Ok(None);
        }
        let n = last.map_or(1, |l| l.info.n + 1);
        self.conn.execute(
            "INSERT INTO card_versions (card, n, at, actor_id, actor_name, summary, html, css, js, manifest)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![v.card, n, now(), v.actor_id, v.actor_name, v.summary, v.html, v.css, v.js, v.manifest],
        )?;
        if !v.rust.is_empty() {
            self.conn.execute(
                "INSERT INTO card_versions_rust (card, n, rust) VALUES (?1, ?2, ?3)",
                params![v.card, n, v.rust],
            )?;
        }
        if !v.backend.is_empty() {
            self.conn.execute(
                "INSERT INTO card_versions_backend (card, n, backend) VALUES (?1, ?2, ?3)",
                params![v.card, n, v.backend],
            )?;
        }
        // Les plus anciennes partent au-delà de la limite.
        for table in [
            "card_versions",
            "card_versions_rust",
            "card_versions_backend",
        ] {
            self.conn.execute(
                &format!("DELETE FROM {table} WHERE card = ?1 AND n <= ?2"),
                params![v.card, i64::from(n) - MAX_VERSIONS as i64],
            )?;
        }
        Ok(Some(n))
    }

    /// Les versions d'une carte, la plus récente d'abord.
    pub fn card_versions(&self, card: &str) -> Result<Vec<VersionInfo>> {
        let mut stmt = self.conn.prepare(
            "SELECT n, at, actor_id, actor_name, summary FROM card_versions
             WHERE card = ?1 ORDER BY n DESC",
        )?;
        let rows = stmt.query_map(params![card], |r| {
            Ok(VersionInfo {
                n: r.get(0)?,
                at: r.get(1)?,
                actor_id: r.get(2)?,
                actor_name: r.get(3)?,
                summary: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// La version `n` d'une carte.
    pub fn card_version(&self, card: &str, n: u32) -> Result<Option<Version>> {
        self.version_where(card, "n = ?2", n)
    }

    /// La dernière version d'une carte.
    pub fn last_card_version(&self, card: &str) -> Result<Option<Version>> {
        self.version_where(card, "?2 = ?2 ORDER BY n DESC", 0)
    }

    fn version_where(&self, card: &str, condition: &str, n: u32) -> Result<Option<Version>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT n, at, actor_id, actor_name, summary, html, css, js, manifest, COALESCE(rust, ''), COALESCE(backend, '')
             FROM card_versions LEFT JOIN card_versions_rust USING (card, n)
             LEFT JOIN card_versions_backend USING (card, n) WHERE card = ?1 AND {condition} LIMIT 1"
        ))?;
        let mut rows = stmt.query_map(params![card, n], |r| {
            Ok(Version {
                info: VersionInfo {
                    n: r.get(0)?,
                    at: r.get(1)?,
                    actor_id: r.get(2)?,
                    actor_name: r.get(3)?,
                    summary: r.get(4)?,
                },
                html: r.get(5)?,
                css: r.get(6)?,
                js: r.get(7)?,
                manifest: r.get(8)?,
                rust: r.get(9)?,
                backend: r.get(10)?,
            })
        })?;
        Ok(rows.next().transpose()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;

    fn v<'a>(card: &'a str, js: &'a str, summary: &'a str) -> NewVersion<'a> {
        NewVersion {
            card,
            actor_id: "a1",
            actor_name: "Assistant",
            summary,
            html: "<p>x</p>",
            css: "",
            js,
            rust: "",
            backend: "",
            manifest: "{}",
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
    fn versions_are_numbered_and_read_back_most_recent_first() {
        let (_d, j) = journal();
        assert!(j.card_versions("c1").unwrap().is_empty());
        assert_eq!(j.last_card_version("c1").unwrap(), None);
        assert_eq!(
            j.add_card_version(&v("c1", "a()", "création")).unwrap(),
            Some(1)
        );
        assert_eq!(
            j.add_card_version(&v("c2", "x()", "création")).unwrap(),
            Some(1),
            "chaque carte compte les siennes"
        );
        assert_eq!(
            j.add_card_version(&NewVersion {
                actor_id: "h-1",
                actor_name: "Maître",
                ..v("c1", "b()", "modifiée par l'humain")
            })
            .unwrap(),
            Some(2)
        );
        let liste = j.card_versions("c1").unwrap();
        assert_eq!(liste.len(), 2);
        assert_eq!(liste[0].n, 2);
        assert_eq!(liste[0].actor_id, "h-1");
        assert_eq!(liste[0].actor_name, "Maître");
        assert_eq!(liste[0].summary, "modifiée par l'humain");
        assert!(liste[0].at.contains('T'), "{}", liste[0].at);
        assert_eq!(liste[1].n, 1);
        assert_eq!(liste[1].summary, "création");
        let une = j.card_version("c1", 1).unwrap().unwrap();
        assert_eq!(une.info, liste[1]);
        assert_eq!(
            (
                une.html.as_str(),
                une.css.as_str(),
                une.js.as_str(),
                une.manifest.as_str()
            ),
            ("<p>x</p>", "", "a()", "{}")
        );
        assert_eq!(j.last_card_version("c1").unwrap().unwrap().js, "b()");
        assert_eq!(j.card_version("c1", 3).unwrap(), None);
        assert_eq!(j.card_version("c9", 1).unwrap(), None);
    }

    #[test]
    fn the_same_code_is_not_kept_twice() {
        let (_d, j) = journal();
        assert_eq!(
            j.add_card_version(&v("c1", "a()", "création")).unwrap(),
            Some(1)
        );
        assert_eq!(j.add_card_version(&v("c1", "a()", "rien")).unwrap(), None);
        // Chaque partie du code compte.
        for change in [
            NewVersion {
                html: "<p>y</p>",
                ..v("c1", "a()", "html")
            },
            NewVersion {
                css: "p{}",
                ..v("c1", "a()", "css")
            },
            NewVersion {
                manifest: "{\"lit\":[\"n\"]}",
                ..v("c1", "a()", "manifeste")
            },
            v("c1", "b()", "js"),
            NewVersion {
                rust: "fn f() {}",
                ..v("c1", "b()", "rust")
            },
            NewVersion {
                backend: "import binome",
                ..v("c1", "b()", "back-end")
            },
        ] {
            assert!(
                j.add_card_version(&change).unwrap().is_some(),
                "{}",
                change.summary
            );
        }
        assert_eq!(j.card_versions("c1").unwrap().len(), 7);
        let rust = |n| j.card_version("c1", n).unwrap().unwrap().rust;
        assert_eq!((rust(5), rust(6)), (String::new(), "fn f() {}".into()));
        let backend = |n| j.card_version("c1", n).unwrap().unwrap().backend;
        assert_eq!(
            (backend(6), backend(7)),
            (String::new(), "import binome".into())
        );
        // Revenir à un code déjà vu fait une nouvelle version.
        assert_eq!(
            j.add_card_version(&v("c1", "a()", "retour à la version 1"))
                .unwrap(),
            Some(8)
        );
    }

    #[test]
    fn at_most_200_versions_are_kept_per_card() {
        let (_d, j) = journal();
        for i in 0..=MAX_VERSIONS {
            j.add_card_version(&NewVersion {
                rust: "r",
                backend: "b",
                ..v("c1", &i.to_string(), "x")
            })
            .unwrap();
        }
        j.add_card_version(&v("c2", "autre", "x")).unwrap();
        let liste = j.card_versions("c1").unwrap();
        assert_eq!(liste.len(), MAX_VERSIONS);
        assert_eq!(liste[0].n as usize, MAX_VERSIONS + 1);
        assert_eq!(liste[MAX_VERSIONS - 1].n, 2, "la plus ancienne est partie");
        assert_eq!(j.card_version("c1", 1).unwrap(), None);
        assert_eq!(j.card_versions("c2").unwrap().len(), 1);
        for table in ["card_versions_rust", "card_versions_backend"] {
            let sql = format!("SELECT COUNT(*) FROM {table}");
            let restent: u32 = j.conn.query_row(&sql, [], |r| r.get(0)).unwrap();
            assert_eq!(restent as usize, MAX_VERSIONS, "{table}");
        }
    }

    #[test]
    fn a_version_has_its_json_names() {
        let info = VersionInfo {
            n: 3,
            at: "t".into(),
            actor_id: "a".into(),
            actor_name: "A".into(),
            summary: "s".into(),
        };
        assert_eq!(
            serde_json::to_value(&info).unwrap(),
            serde_json::json!({ "n": 3, "at": "t", "actorId": "a", "actorName": "A", "summary": "s" })
        );
        let v = Version {
            info,
            html: "h".into(),
            css: "c".into(),
            js: "j".into(),
            rust: String::new(),
            backend: String::new(),
            manifest: "{}".into(),
        };
        assert_eq!(serde_json::to_value(&v).unwrap()["html"], "h");
        assert_eq!(serde_json::to_value(&v).unwrap()["n"], 3);
    }
}
