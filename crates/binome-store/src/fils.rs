//! D'où l'on écrit et d'où l'on ouvre un fil (voir `docs/fils.md`), dans des
//! tables à part : le format des projets ne change pas.

use binome_core::protocol::{Channel, ChatMessage};
use rusqlite::{OptionalExtension, params};

use crate::{Journal, Result};

pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS message_threads (
     message_id TEXT PRIMARY KEY,
     thread     TEXT NOT NULL
 );
 CREATE TABLE IF NOT EXISTS channel_parents (
     channel_id TEXT PRIMARY KEY,
     parent     TEXT NOT NULL
 );";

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

    pub(crate) fn garder_origine(&self, c: &Channel) -> Result<()> {
        if let Some(parent) = &c.parent {
            self.conn.execute(
                "INSERT OR REPLACE INTO channel_parents (channel_id, parent) VALUES (?1, ?2)",
                params![c.id, parent],
            )?;
        }
        Ok(())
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
