//! La transcription exacte des messages dits à voix haute (voir
//! `docs/conversation-vocale.md`), dans une table à part : le format des
//! projets ne change pas.

use binome_core::protocol::ChatMessage;
use rusqlite::{OptionalExtension, params};

use crate::{Journal, Result};

pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS message_dictees (
     message_id TEXT PRIMARY KEY,
     brut       TEXT NOT NULL
 );";

impl Journal {
    pub(crate) fn garder_dictee(&self, m: &ChatMessage) -> Result<()> {
        if let Some(brut) = &m.dictee {
            self.conn.execute(
                "INSERT OR REPLACE INTO message_dictees (message_id, brut) VALUES (?1, ?2)",
                params![m.id, brut],
            )?;
        }
        Ok(())
    }

    /// La transcription exacte du message `id`, ou du dernier message dicté :
    /// `(id du message, son canal, transcription)`.
    pub fn dictee(&self, id: Option<&str>) -> Result<Option<(String, String, String)>> {
        Ok(self
            .conn
            .query_row(
                "SELECT m.id, m.channel, d.brut FROM message_dictees d
                 JOIN messages m ON m.id = d.message_id
                 WHERE ?1 IS NULL OR m.id = ?1 ORDER BY m.rowid DESC LIMIT 1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?)
    }
}
