//! Lire le fil par morceaux (docs/conversation.md § « Remonter le fil ») :
//! autour d'un message, avant ou après lui, au-delà des derniers messages que
//! reçoit l'interface en arrivant.

use binome_core::protocol::ChatMessage;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::{Journal, Result, StoreError};

/// Où lire dans le fil.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endroit<'a> {
    /// Autant de messages de chaque côté de celui-ci, dans son canal.
    Autour(&'a str),
    /// Les messages d'un canal d'avant celui-ci.
    Avant(&'a str),
    /// Ceux d'après.
    Apres(&'a str),
    /// Les derniers de ce canal.
    Fin(&'a str),
}

/// Des messages qui se suivent dans un canal, du plus ancien au plus récent.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub canal: String,
    pub messages: Vec<ChatMessage>,
    /// Il y en a de plus anciens.
    pub avant: bool,
    /// Le message qui suit ; `None` : c'est la fin du canal.
    pub apres: Option<String>,
}

impl Journal {
    /// Au plus `nombre` messages (de chaque côté, autour d'un message).
    pub fn page_du_fil(&self, ou: Endroit, nombre: usize) -> Result<Page> {
        let (canal, rang) = match ou {
            Endroit::Autour(id) | Endroit::Avant(id) | Endroit::Apres(id) => self.place_de(id)?,
            Endroit::Fin(canal) => (canal.to_owned(), i64::MAX),
        };
        let mut page = match ou {
            Endroit::Autour(id) => {
                let mut p = self.anciens(&canal, rang, nombre, Some(id))?;
                let (suite, apres) = self.suivants(&canal, rang - 1, nombre + 1)?;
                p.messages.extend(suite);
                p.apres = apres;
                p
            }
            Endroit::Avant(id) => self.anciens(&canal, rang, nombre, Some(id))?,
            Endroit::Apres(_) => {
                let (messages, apres) = self.suivants(&canal, rang, nombre)?;
                Page {
                    canal: String::new(),
                    messages,
                    avant: true,
                    apres,
                }
            }
            Endroit::Fin(_) => self.anciens(&canal, rang, nombre, None)?,
        };
        page.canal = canal;
        Ok(page)
    }

    fn place_de(&self, id: &str) -> Result<(String, i64)> {
        self.conn
            .query_row(
                "SELECT channel, rowid FROM messages WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(id.to_owned()))
    }

    /// Un message de plus que demandé dit s'il en reste.
    fn anciens(&self, canal: &str, rang: i64, nombre: usize, apres: Option<&str>) -> Result<Page> {
        let mut messages = self.lire_messages(
            "WHERE channel = ?1 AND rowid < ?2 ORDER BY rowid DESC LIMIT ?3",
            params![canal, rang, nombre as i64 + 1],
        )?;
        let avant = messages.len() > nombre;
        messages.truncate(nombre);
        messages.reverse();
        Ok(Page {
            canal: String::new(),
            messages,
            avant,
            apres: apres.map(String::from),
        })
    }

    fn suivants(
        &self,
        canal: &str,
        rang: i64,
        nombre: usize,
    ) -> Result<(Vec<ChatMessage>, Option<String>)> {
        let mut messages = self.lire_messages(
            "WHERE channel = ?1 AND rowid > ?2 ORDER BY rowid LIMIT ?3",
            params![canal, rang, nombre as i64 + 1],
        )?;
        let reste = messages.split_off(nombre.min(messages.len()));
        Ok((messages, reste.into_iter().next().map(|m| m.id)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{chat_message, journal_of};

    /// Dix messages du fil, « m0 » à « m9 », mêlés à ceux d'un canal.
    fn fil() -> (tempfile::TempDir, Journal) {
        let dir = tempfile::tempdir().unwrap();
        let (_, _, j) = journal_of(dir.path());
        for i in 0..10 {
            j.add_message(&chat_message(&format!("m{i}"), "x")).unwrap();
            if i % 3 == 0 {
                let mut c = chat_message(&format!("c{i}"), "x");
                c.channel = "c1".into();
                j.add_message(&c).unwrap();
            }
        }
        (dir, j)
    }
    fn vue(j: &Journal, ou: Endroit, nombre: usize) -> (String, bool, Option<String>) {
        let p = j.page_du_fil(ou, nombre).unwrap();
        assert!(p.messages.iter().all(|m| m.channel == p.canal));
        let ids: Vec<_> = p.messages.iter().map(|m| m.id.as_str()).collect();
        (ids.join(" "), p.avant, p.apres)
    }
    fn dit(ids: &str, avant: bool, apres: Option<&str>) -> (String, bool, Option<String>) {
        (ids.into(), avant, apres.map(String::from))
    }

    #[test]
    fn around_a_message_with_what_remains_on_both_sides() {
        let (_d, j) = fil();
        let autour = |id, n| vue(&j, Endroit::Autour(id), n);
        assert_eq!(autour("m5", 2), dit("m3 m4 m5 m6 m7", true, Some("m8")));
        assert_eq!(autour("m2", 2), dit("m0 m1 m2 m3 m4", false, Some("m5")));
        assert_eq!(autour("m7", 2), dit("m5 m6 m7 m8 m9", true, None));
        assert_eq!(autour("m0", 0), dit("m0", false, Some("m1")));
        // Dans son canal seulement.
        assert_eq!(autour("c3", 5), dit("c0 c3 c6 c9", false, None));
        assert_eq!(j.page_du_fil(Endroit::Autour("c3"), 1).unwrap().canal, "c1");
    }

    #[test]
    fn before_after_and_the_end_of_a_channel() {
        let (_d, j) = fil();
        let l = |ou, n| vue(&j, ou, n);
        assert_eq!(l(Endroit::Avant("m5"), 2), dit("m3 m4", true, Some("m5")));
        assert_eq!(l(Endroit::Avant("m2"), 2), dit("m0 m1", false, Some("m2")));
        assert_eq!(l(Endroit::Avant("m0"), 2), dit("", false, Some("m0")));
        assert_eq!(l(Endroit::Apres("m5"), 2), dit("m6 m7", true, Some("m8")));
        assert_eq!(l(Endroit::Apres("m7"), 2), dit("m8 m9", true, None));
        assert_eq!(l(Endroit::Apres("m9"), 2), dit("", true, None));
        assert_eq!(l(Endroit::Fin("c1"), 3), dit("c3 c6 c9", true, None));
        assert_eq!(l(Endroit::Fin("c1"), 4), dit("c0 c3 c6 c9", false, None));
        assert_eq!(l(Endroit::Fin("absent"), 4), dit("", false, None));
    }

    #[test]
    fn a_missing_message_is_said() {
        let (_d, j) = fil();
        for ou in [
            Endroit::Autour("zut"),
            Endroit::Avant("zut"),
            Endroit::Apres("zut"),
        ] {
            assert!(matches!(j.page_du_fil(ou, 2), Err(StoreError::NotFound(id)) if id == "zut"));
        }
    }
}
