//! Ce qui s'est passé depuis un moment donné, pour le résumé au retour de
//! l'humain (voir `docs/notifications.md`) : des comptes, sans contenu.

use binome_core::protocol::MessageStatus;
use rusqlite::params;

use crate::{Journal, Result, now, word};

/// La fin de chaque message d'agent : `messages.at` est son début, et un tour
/// peut durer plus que l'absence de l'humain. Un message d'avant cette table
/// compte par son début.
pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS message_fins (
     message_id TEXT PRIMARY KEY,
     at         TEXT NOT NULL
 );";

/// Un message fini.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fini {
    pub id: String,
    pub auteur: String,
    pub nom: String,
    /// `human`, `agent` ou `system`.
    pub genre: String,
    /// Il s'est arrêté sur une erreur.
    pub erreur: bool,
    pub quand: String,
}

/// Combien de fois quelqu'un a changé le projet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ecritures {
    pub auteur: String,
    pub nom: String,
    pub genre: String,
    pub nombre: u64,
}

impl Journal {
    /// Retient quand un message a fini ; la première fois compte.
    pub(crate) fn noter_fin(&self, message: &str, status: MessageStatus) -> Result<()> {
        if status != MessageStatus::Streaming {
            self.conn.execute(
                "INSERT OR IGNORE INTO message_fins (message_id, at) VALUES (?1, ?2)",
                params![message, now()],
            )?;
        }
        Ok(())
    }

    /// Les messages finis après `depuis` (RFC 3339, UTC), dans l'ordre ; pas
    /// ceux que l'humain a arrêtés.
    pub fn finis_depuis(&self, depuis: &str) -> Result<Vec<Fini>> {
        let mut stmt = self.conn.prepare(
            "SELECT m.id, author_id, author_name, author_kind, status, COALESCE(f.at, m.at) AS fin
             FROM messages m LEFT JOIN message_fins f ON f.message_id = m.id
             WHERE fin > ?1 AND status IN (?2, ?3) ORDER BY fin, m.rowid",
        )?;
        let erreur = word(&MessageStatus::Error);
        let lus = stmt.query_map(params![depuis, word(&MessageStatus::Done), erreur], |r| {
            Ok(Fini {
                id: r.get(0)?,
                auteur: r.get(1)?,
                nom: r.get(2)?,
                genre: r.get(3)?,
                erreur: r.get::<_, String>(4)? == erreur,
                quand: r.get(5)?,
            })
        })?;
        Ok(lus.collect::<Result<_, _>>()?)
    }

    /// Qui a changé le document après `depuis`, le plus actif d'abord ; chacun
    /// porte son dernier nom.
    pub fn ecritures_depuis(&self, depuis: &str) -> Result<Vec<Ecritures>> {
        // Avec un seul MAX, SQLite prend les autres colonnes sur sa ligne.
        let mut stmt = self.conn.prepare(
            "SELECT actor_id, actor_name, actor_kind, COUNT(*) AS n, MAX(seq) AS dernier FROM journal
             WHERE at > ?1 GROUP BY actor_id ORDER BY n DESC, dernier DESC",
        )?;
        let lus = stmt.query_map(params![depuis], |r| {
            Ok(Ecritures {
                auteur: r.get(0)?,
                nom: r.get(1)?,
                genre: r.get(2)?,
                nombre: r.get::<_, i64>(3)?.unsigned_abs(),
            })
        })?;
        Ok(lus.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use binome_core::protocol::ChatMessage;
    use binome_core::{Actor, ActorKind};

    fn message(id: &str, at: &str, status: MessageStatus) -> ChatMessage {
        ChatMessage {
            id: id.into(),
            channel: "general".into(),
            author_id: "a1".into(),
            author_name: "Ada".into(),
            author_kind: ActorKind::Agent,
            text: String::new(),
            thought: String::new(),
            at: at.into(),
            status,
            activities: Vec::new(),
            context: Vec::new(),
            images: Vec::new(),
            dictee: None,
            thread: None,
        }
    }

    const VIEUX: &str = "2020-01-01T00:00:00Z";
    const APRES: &str = "2021-01-01T00:00:00Z";

    fn journal() -> (tempfile::TempDir, Journal) {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        let p = s.create_project("P").unwrap();
        let j = s.journal(&p.id).unwrap();
        (d, j)
    }

    #[test]
    fn a_message_counts_when_it_ends_not_when_it_starts() {
        let (_d, j) = journal();
        // Commencé avant l'absence, encore en cours : rien à dire.
        j.add_message(&message("m1", VIEUX, MessageStatus::Streaming))
            .unwrap();
        // D'avant la table des fins : son début compte.
        j.add_message(&message("m0", VIEUX, MessageStatus::Done))
            .unwrap();
        j.add_message(&message("m2", "2022-01-01T00:00:00Z", MessageStatus::Done))
            .unwrap();
        j.update_message(&message("m1", VIEUX, MessageStatus::Streaming))
            .unwrap();
        let ids = |depuis: &str| -> Vec<String> {
            j.finis_depuis(depuis)
                .unwrap()
                .into_iter()
                .map(|f| f.id)
                .collect()
        };
        assert_eq!(ids(APRES), ["m2"]);
        j.update_message(&message("m1", VIEUX, MessageStatus::Error))
            .unwrap();
        assert_eq!(ids(APRES), ["m2", "m1"]);
        assert_eq!(ids("2000-01-01T00:00:00Z"), ["m0", "m2", "m1"]);
        let f = j.finis_depuis(APRES).unwrap().pop().unwrap();
        assert!(f.erreur && !j.finis_depuis(APRES).unwrap()[0].erreur);
        assert_eq!(
            (f.auteur.as_str(), f.nom.as_str(), f.genre.as_str()),
            ("a1", "Ada", "agent")
        );
        let arrete = message("m3", "2023-01-01T00:00:00Z", MessageStatus::Cancelled);
        j.add_message(&arrete).unwrap();
        assert_eq!(
            ids(APRES),
            ["m2", "m1"],
            "arrêté par l'humain : pas une nouvelle"
        );
        // Relu et rangé plus tard, un message n'a toujours fini qu'une fois.
        let fin = f.quand;
        j.update_message(&message("m1", VIEUX, MessageStatus::Error))
            .unwrap();
        assert_eq!(j.finis_depuis(APRES).unwrap()[1].quand, fin);
        assert!(j.finis_depuis(&fin).unwrap().is_empty());
        // Fini d'un coup, sans être passé par une étape : sa fin compte aussi.
        j.add_message(&message("m4", VIEUX, MessageStatus::Streaming))
            .unwrap();
        j.update_message(&message("m4", VIEUX, MessageStatus::Done))
            .unwrap();
        assert_eq!(ids(APRES), ["m2", "m1", "m4"]);
    }

    #[test]
    fn a_message_cut_by_a_crash_ends_at_the_restart() {
        let (_d, j) = journal();
        j.add_message(&message("m1", VIEUX, MessageStatus::Streaming))
            .unwrap();
        assert_eq!(j.fail_streaming_messages().unwrap(), 1);
        let f = j.finis_depuis(APRES).unwrap();
        assert!(f.len() == 1 && f[0].erreur);
        assert_eq!(j.fail_streaming_messages().unwrap(), 0);
    }

    #[test]
    fn writes_are_counted_by_author() {
        let (_d, j) = journal();
        let de = |id: &str, nom: &str| Actor {
            id: id.into(),
            name: nom.into(),
            kind: ActorKind::Human,
        };
        for (id, nom) in [("a", "Léa"), ("b", "Tom"), ("b", "Thomas")] {
            j.append(&de(id, nom), "note", b"x").unwrap();
        }
        let e: Vec<_> = j
            .ecritures_depuis(APRES)
            .unwrap()
            .into_iter()
            .filter(|e| e.genre == "human")
            .collect();
        let dits: Vec<_> = e
            .iter()
            .map(|e| (e.auteur.as_str(), e.nom.as_str(), e.nombre))
            .collect();
        assert_eq!(dits, [("b", "Thomas", 2), ("a", "Léa", 1)]);
        assert!(
            j.ecritures_depuis("2999-01-01T00:00:00Z")
                .unwrap()
                .is_empty()
        );
    }
}
