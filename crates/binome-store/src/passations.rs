//! Résumés de passation : ce qu'un agent écrit avant chaque compactage de son
//! contexte, gardé dans la table `handoffs` du journal du projet (voir
//! `docs/contexte.md`).

use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::{Journal, Result, from_word, now, word};

/// Pourquoi le contexte a été compacté.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HandoffReason {
    /// Le seuil de compactage a été atteint.
    Threshold,
    /// L'humain l'a demandé (`/compacter`).
    Command,
    /// Le harness a compacté seul.
    Harness,
    /// Un instantané demandé par l'humain : la session continue.
    Snapshot,
}

/// Comment le contexte a été compacté.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HandoffWay {
    /// Par le harness (`/compact`, ou de lui-même).
    Harness,
    /// Par Binome : session neuve qui reçoit le résumé.
    Session,
}

/// Un résumé de passation enregistré.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Handoff {
    pub id: String,
    pub agent_id: String,
    pub agent_name: String,
    /// Date RFC 3339.
    pub at: String,
    pub reason: HandoffReason,
    pub way: HandoffWay,
    /// Jetons utilisés au moment du compactage.
    pub used: u64,
    /// Contexte max à ce moment, s'il était connu.
    pub max: Option<u64>,
    pub text: String,
}

/// Ce qu'on donne pour enregistrer un résumé ; l'id et la date viennent du
/// journal.
#[derive(Debug, Clone)]
pub struct NewHandoff<'a> {
    pub agent_id: &'a str,
    pub agent_name: &'a str,
    pub reason: HandoffReason,
    pub way: HandoffWay,
    pub used: u64,
    pub max: Option<u64>,
    pub text: &'a str,
}

/// Nombre de résumés rendus par défaut, et au plus.
pub const DEFAULT_LIMIT: usize = 50;
pub const MAX_LIMIT: usize = 500;

/// La table, créée à l'ouverture du journal.
pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS handoffs (
     id         TEXT PRIMARY KEY,
     agent_id   TEXT NOT NULL,
     agent_name TEXT NOT NULL,
     at         TEXT NOT NULL,
     reason     TEXT NOT NULL,
     way        TEXT NOT NULL,
     used       INTEGER NOT NULL,
     max        INTEGER,
     text       TEXT NOT NULL
 );";

impl Journal {
    /// Enregistre un résumé de passation et le rend, daté.
    pub fn add_handoff(&self, h: &NewHandoff) -> Result<Handoff> {
        let handoff = Handoff {
            id: binome_core::new_id(),
            agent_id: h.agent_id.to_string(),
            agent_name: h.agent_name.to_string(),
            at: now(),
            reason: h.reason,
            way: h.way,
            used: h.used,
            max: h.max,
            text: h.text.to_string(),
        };
        self.conn.execute(
            "INSERT INTO handoffs (id, agent_id, agent_name, at, reason, way, used, max, text)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                handoff.id,
                handoff.agent_id,
                handoff.agent_name,
                handoff.at,
                word(&handoff.reason),
                word(&handoff.way),
                handoff.used as i64,
                handoff.max.map(|m| m as i64),
                handoff.text
            ],
        )?;
        Ok(handoff)
    }

    /// Un résumé par son id.
    pub fn handoff(&self, id: &str) -> Result<Option<Handoff>> {
        Ok(self
            .handoffs(None, MAX_LIMIT)?
            .into_iter()
            .find(|h| h.id == id))
    }

    /// Les résumés de passation (d'un agent, ou de tous), le plus récent
    /// d'abord ; `limit` est ramené entre 1 et [`MAX_LIMIT`].
    pub fn handoffs(&self, agent: Option<&str>, limit: usize) -> Result<Vec<Handoff>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, agent_id, agent_name, at, reason, way, used, max, text FROM handoffs
             WHERE (?1 IS NULL OR agent_id = ?1)
             ORDER BY rowid DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![agent, limit.clamp(1, MAX_LIMIT) as i64], |r| {
            Ok((
                Handoff {
                    id: r.get(0)?,
                    agent_id: r.get(1)?,
                    agent_name: r.get(2)?,
                    at: r.get(3)?,
                    reason: HandoffReason::Command,
                    way: HandoffWay::Session,
                    used: r.get::<_, i64>(6)? as u64,
                    max: r.get::<_, Option<i64>>(7)?.map(|m| m as u64),
                    text: r.get(8)?,
                },
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (mut h, reason, way) = row?;
            h.reason = from_word(&reason)?;
            h.way = from_word(&way)?;
            out.push(h);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;

    fn new<'a>(
        agent: &'a str,
        reason: HandoffReason,
        way: HandoffWay,
        text: &'a str,
    ) -> NewHandoff<'a> {
        NewHandoff {
            agent_id: agent,
            agent_name: "Assistant",
            reason,
            way,
            used: 170_000,
            max: Some(200_000),
            text,
        }
    }

    #[test]
    fn handoffs_are_kept_and_read_back_most_recent_first() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.create_project("p").unwrap();
        let j = store.journal(&p.id).unwrap();
        assert!(j.handoffs(None, 10).unwrap().is_empty());
        let first = j
            .add_handoff(&new(
                "a1",
                HandoffReason::Threshold,
                HandoffWay::Harness,
                "un",
            ))
            .unwrap();
        assert!(!first.id.is_empty());
        assert!(first.at.contains('T'), "{}", first.at);
        let second = j
            .add_handoff(&NewHandoff {
                max: None,
                used: 12,
                ..new("a2", HandoffReason::Command, HandoffWay::Session, "deux")
            })
            .unwrap();
        let third = j
            .add_handoff(&new(
                "a1",
                HandoffReason::Harness,
                HandoffWay::Harness,
                "trois",
            ))
            .unwrap();
        // Relu par un autre journal : c'est bien enregistré.
        let j = store.journal(&p.id).unwrap();
        assert_eq!(
            j.handoffs(None, 10).unwrap(),
            [third.clone(), second.clone(), first.clone()]
        );
        assert_eq!(j.handoffs(Some("a1"), 10).unwrap(), [third.clone(), first]);
        assert_eq!(j.handoffs(Some("a2"), 10).unwrap()[0].max, None);
        assert_eq!(j.handoffs(Some("a2"), 10).unwrap()[0].used, 12);
        assert_eq!(j.handoffs(None, 1).unwrap(), std::slice::from_ref(&third));
        assert_eq!(j.handoffs(None, 0).unwrap(), [third], "au moins un");
        assert!(j.handoffs(Some("a9"), 10).unwrap().is_empty());
        assert_eq!(j.handoff(&second.id).unwrap(), Some(second));
        assert_eq!(j.handoff("absent").unwrap(), None);
    }

    #[test]
    fn at_most_500_handoffs_are_read_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.create_project("p").unwrap();
        let j = store.journal(&p.id).unwrap();
        for _ in 0..=MAX_LIMIT {
            j.add_handoff(&new("a1", HandoffReason::Command, HandoffWay::Session, "x"))
                .unwrap();
        }
        assert_eq!(j.handoffs(None, usize::MAX).unwrap().len(), MAX_LIMIT);
        assert_eq!(DEFAULT_LIMIT, 50);
    }

    #[test]
    fn reasons_and_ways_have_their_json_names() {
        let h = Handoff {
            id: "h".into(),
            agent_id: "a".into(),
            agent_name: "A".into(),
            at: "t".into(),
            reason: HandoffReason::Threshold,
            way: HandoffWay::Session,
            used: 1,
            max: None,
            text: "x".into(),
        };
        let json = serde_json::to_value(&h).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "id": "h", "agentId": "a", "agentName": "A", "at": "t",
                "reason": "threshold", "way": "session", "used": 1, "max": null, "text": "x"
            })
        );
        for (r, w) in [
            (HandoffReason::Command, "command"),
            (HandoffReason::Harness, "harness"),
        ] {
            assert_eq!(serde_json::to_value(r).unwrap(), w);
        }
        assert_eq!(
            serde_json::to_value(HandoffWay::Harness).unwrap(),
            "harness"
        );
    }
}
