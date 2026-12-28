//! Ce qu'un fil sait de plus qu'un canal (voir `docs/fils.md`), dans des
//! tables à part : le format des projets ne change pas.

use binome_core::protocol::{Channel, ChatMessage, ThreadSettings};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::{Journal, Result};

pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS message_threads (
     message_id TEXT PRIMARY KEY,
     thread     TEXT NOT NULL
 );
 CREATE TABLE IF NOT EXISTS channel_details (
     channel_id TEXT PRIMARY KEY,
     details    TEXT NOT NULL
 );";

/// Ce qui est rangé dans `channel_details`, en JSON.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Details {
    #[serde(skip_serializing_if = "Option::is_none")]
    parent: Option<String>,
    #[serde(skip_serializing_if = "ThreadSettings::is_empty")]
    settings: ThreadSettings,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    closed: bool,
}

impl Journal {
    pub(crate) fn garder_fil(&self, m: &ChatMessage) -> Result<()> {
        if let Some(thread) = &m.thread {
            self.conn.execute(
                "INSERT OR REPLACE INTO message_threads (message_id, thread) VALUES (?1, ?2)",
                params![m.id, thread],
            )?;
        }
        Ok(())
    }

    /// Range tout ce qu'un fil a de plus que sa ligne dans `channels`.
    fn garder_details(&self, c: &Channel) -> Result<()> {
        let details = Details {
            parent: c.parent.clone(),
            settings: c.settings.clone(),
            closed: c.closed,
        };
        self.conn.execute(
            "INSERT OR REPLACE INTO channel_details (channel_id, details) VALUES (?1, ?2)",
            params![c.id, serde_json::to_string(&details)?],
        )?;
        Ok(())
    }

    /// Enregistre un nouveau fil.
    pub fn add_channel(&self, c: &Channel) -> Result<()> {
        self.conn.execute(
            "INSERT INTO channels (id, name, members, created_by, at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                c.id,
                c.name,
                serde_json::to_string(&c.members)?,
                c.created_by,
                c.at
            ],
        )?;
        self.garder_details(c)
    }

    /// Range un fil fini, ou le rouvre ; `None` : il n'existe pas, ou il
    /// l'était déjà.
    pub fn close_channel(&self, id: &str, closed: bool) -> Result<Option<Channel>> {
        let fil = self.channels()?.into_iter().find(|c| c.id == id);
        let Some(mut fil) = fil.filter(|c| c.closed != closed) else {
            return Ok(None);
        };
        fil.closed = closed;
        self.garder_details(&fil)?;
        Ok(Some(fil))
    }

    /// Les fils à part, du plus ancien au plus récent.
    pub fn channels(&self) -> Result<Vec<Channel>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, members, created_by, at, details FROM channels
             LEFT JOIN channel_details ON channel_id = id ORDER BY channels.rowid",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, name, members, created_by, at, details) = row?;
            let details: Details = match details {
                Some(json) => serde_json::from_str(&json)?,
                None => Details::default(),
            };
            out.push(Channel {
                id,
                name,
                members: serde_json::from_str(&members)?,
                created_by,
                at,
                parent: details.parent,
                settings: details.settings,
                closed: details.closed,
            });
        }
        Ok(out)
    }

    /// L'id du dernier message que cet auteur a écrit depuis ce fil.
    pub fn last_message_of(&self, author_id: &str, thread: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM messages LEFT JOIN message_threads ON message_id = id
                 WHERE author_id = ?1 AND COALESCE(thread, channel) = ?2
                 ORDER BY messages.rowid DESC LIMIT 1",
                [author_id, thread],
                |r| r.get(0),
            )
            .optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::journal_of;

    fn fil(id: &str) -> Channel {
        Channel {
            id: id.into(),
            name: id.into(),
            members: vec!["a1".into()],
            created_by: "a1".into(),
            parent: Some("fil".into()),
            at: "2026-01-02T03:04:05Z".into(),
            settings: ThreadSettings {
                role: None,
                effort: Some("low".into()),
                copy: Some(true),
            },
            closed: false,
        }
    }

    #[test]
    fn a_thread_keeps_its_settings_and_closes_and_opens_again() {
        let dir = tempfile::tempdir().unwrap();
        let (store, id, j) = journal_of(dir.path());
        let (mut a, b) = (fil("c1"), fil("c2"));
        j.add_channel(&a).unwrap();
        j.add_channel(&b).unwrap();
        assert_eq!(j.close_channel("c1", false).unwrap(), None);
        assert_eq!(j.close_channel("absent", true).unwrap(), None);
        a.closed = true;
        assert_eq!(j.close_channel("c1", true).unwrap(), Some(a.clone()));
        assert_eq!(j.close_channel("c1", true).unwrap(), None);
        drop(j);
        let j = store.journal(&id).unwrap();
        assert_eq!(j.channels().unwrap(), [a.clone(), b]);
        a.closed = false;
        assert_eq!(j.close_channel("c1", false).unwrap(), Some(a));
    }

    #[test]
    fn a_channel_from_before_the_threads_has_nothing_more() {
        let dir = tempfile::tempdir().unwrap();
        let (_, _, j) = journal_of(dir.path());
        j.add_channel(&fil("c1")).unwrap();
        j.conn.execute("DELETE FROM channel_details", []).unwrap();
        let ancien = Channel {
            parent: None,
            settings: ThreadSettings::default(),
            ..fil("c1")
        };
        assert_eq!(j.channels().unwrap(), [ancien]);
    }
}
