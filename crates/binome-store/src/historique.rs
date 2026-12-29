//! Les conversations importées de ChatGPT et de Claude dans un projet
//! (docs/historique.md) : une base à part, `historique.sqlite`, créée au
//! premier import. L'index de recherche se refait depuis elle.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use binome_core::historique::{Conversation, Message, Piece, Service};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{Result, Store};

pub(crate) const FICHIER: &str = "historique.sqlite";
/// Un import écrit d'un bloc : qui veut écrire aussi attend son tour.
const ATTENTE: Duration = Duration::from_secs(60);

/// `AUTOINCREMENT` : le numéro d'une conversation effacée ne resert pas, et une
/// référence gardée dans le fil n'en désigne jamais une autre.
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS services (
    service TEXT PRIMARY KEY,
    importe TEXT NOT NULL,
    agents  INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS conversations (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    service   TEXT NOT NULL,
    origine   TEXT NOT NULL,
    titre     TEXT NOT NULL,
    cree      TEXT NOT NULL,
    modifie   TEXT NOT NULL,
    messages  INTEGER NOT NULL,
    empreinte TEXT NOT NULL,
    UNIQUE (service, origine)
);
CREATE INDEX IF NOT EXISTS conversations_date ON conversations(modifie DESC, id DESC);
CREATE TABLE IF NOT EXISTS messages (
    conversation INTEGER NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    rang   INTEGER NOT NULL,
    humain INTEGER NOT NULL,
    quand  TEXT,
    texte  TEXT NOT NULL,
    pieces TEXT NOT NULL,
    PRIMARY KEY (conversation, rang)
);
";

/// Ce qu'un service a donné à ce projet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Importe {
    pub service: Service,
    /// Le dernier import.
    pub importe: String,
    /// Les agents du projet peuvent les lire.
    pub agents: bool,
    pub conversations: u32,
    pub messages: u32,
    /// La plus ancienne et la plus récente.
    pub du: String,
    pub au: String,
}

/// Une conversation, sans ses messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Fiche {
    pub id: i64,
    pub service: Service,
    pub titre: String,
    pub cree: String,
    pub modifie: String,
    pub messages: u32,
    /// Change avec son contenu.
    #[serde(skip)]
    pub empreinte: String,
}

/// Ce qu'est devenue une conversation reçue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rangee {
    Neuve,
    MiseAJour,
    /// La même, ou une version plus ancienne que celle d'ici.
    Connue,
}

pub struct Historique {
    conn: Connection,
}

/// Un import en cours : tout, ou rien.
pub struct Import<'a> {
    t: Transaction<'a>,
    services: BTreeSet<Service>,
}

impl Store {
    fn chemin_historique(&self, id: &str) -> Result<PathBuf> {
        Ok(self.dir(id)?.join(FICHIER))
    }

    /// Les conversations importées ; `None` : ce projet n'en a jamais eu.
    pub fn historique(&self, id: &str) -> Result<Option<Historique>> {
        let chemin = self.chemin_historique(id)?;
        chemin
            .is_file()
            .then(|| Historique::ouvrir(&chemin))
            .transpose()
    }

    /// De quoi importer : la base est créée s'il le faut.
    pub fn historique_a_remplir(&self, id: &str) -> Result<Historique> {
        // Seulement dans un projet qui existe.
        self.project(id)?;
        Historique::ouvrir(&self.chemin_historique(id)?)
    }

    /// En copie une version cohérente dans `vers` ; `false` : il n'y en a pas.
    pub(crate) fn copier_historique(&self, id: &str, vers: &Path) -> Result<bool> {
        let Some(h) = self.historique(id)? else {
            return Ok(false);
        };
        h.conn.execute("VACUUM INTO ?1", [vers.to_string_lossy()])?;
        Ok(true)
    }
}

fn service(r: &Row, i: usize) -> rusqlite::Result<Service> {
    let code: String = r.get(i)?;
    Service::lire(&code).ok_or(rusqlite::Error::InvalidQuery)
}

const FICHE: &str = "id, service, titre, cree, modifie, messages, empreinte";

fn fiche(r: &Row) -> rusqlite::Result<Fiche> {
    Ok(Fiche {
        id: r.get(0)?,
        service: service(r, 1)?,
        titre: r.get(2)?,
        cree: r.get(3)?,
        modifie: r.get(4)?,
        messages: r.get(5)?,
        empreinte: r.get(6)?,
    })
}

fn empreinte(c: &Conversation) -> String {
    let tout = serde_json::json!([c.titre, c.cree, c.modifie, c.messages]);
    let h = Sha256::digest(tout.to_string());
    h.iter().map(|o| format!("{o:02x}")).collect()
}

impl Historique {
    fn ouvrir(chemin: &Path) -> Result<Historique> {
        let conn = Connection::open(chemin)?;
        conn.busy_timeout(ATTENTE)?;
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Historique { conn })
    }

    pub fn importer(&mut self) -> Result<Import<'_>> {
        let genre = rusqlite::TransactionBehavior::Immediate;
        Ok(Import {
            t: self.conn.transaction_with_behavior(genre)?,
            services: BTreeSet::new(),
        })
    }

    pub fn services(&self) -> Result<Vec<Importe>> {
        let mut q = self.conn.prepare(
            "SELECT s.service, s.importe, s.agents, count(*), sum(c.messages), min(c.cree), max(c.modifie)
             FROM services s JOIN conversations c ON c.service = s.service
             GROUP BY s.service ORDER BY s.service",
        )?;
        let lus = q.query_map([], |r| {
            Ok(Importe {
                service: service(r, 0)?,
                importe: r.get(1)?,
                agents: r.get(2)?,
                conversations: r.get(3)?,
                messages: r.get(4)?,
                du: r.get(5)?,
                au: r.get(6)?,
            })
        })?;
        Ok(lus.collect::<rusqlite::Result<_>>()?)
    }

    /// Les agents peuvent lire ce service, ou plus ; `false` : rien n'en a été
    /// importé.
    pub fn ouvrir_aux_agents(&self, service: Service, agents: bool) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE services SET agents = ?2 WHERE service = ?1",
            params![service.code(), agents],
        )?;
        Ok(n > 0)
    }

    /// Efface tout ce qui vient d'un service, du disque aussi.
    pub fn effacer(&mut self, service: Service) -> Result<bool> {
        let t = self.conn.transaction()?;
        let n = t.execute("DELETE FROM services WHERE service = ?1", [service.code()])?;
        t.execute(
            "DELETE FROM conversations WHERE service = ?1",
            [service.code()],
        )?;
        t.commit()?;
        self.conn
            .execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(n > 0)
    }

    /// Une page de conversations, la plus récente d'abord ; `service` : de lui
    /// seulement.
    pub fn liste(&self, service: Option<Service>, apres: u32, limite: u32) -> Result<Vec<Fiche>> {
        let mut q = self.conn.prepare(&format!(
            "SELECT {FICHE} FROM conversations WHERE ?1 IS NULL OR service = ?1
             ORDER BY modifie DESC, id DESC LIMIT ?2 OFFSET ?3"
        ))?;
        let lus = q.query_map(params![service.map(Service::code), limite, apres], fiche)?;
        Ok(lus.collect::<rusqlite::Result<_>>()?)
    }

    pub fn conversation(&self, id: i64) -> Result<Option<Fiche>> {
        let sql = format!("SELECT {FICHE} FROM conversations WHERE id = ?1");
        Ok(self.conn.query_row(&sql, [id], fiche).optional()?)
    }

    /// `limite` messages à partir du rang `de` (le premier : 1).
    pub fn messages(&self, id: i64, de: u32, limite: u32) -> Result<Vec<Message>> {
        let mut q = self.conn.prepare_cached(
            "SELECT humain, quand, texte, pieces FROM messages
             WHERE conversation = ?1 AND rang >= ?2 ORDER BY rang LIMIT ?3",
        )?;
        let lus = q.query_map(params![id, de, limite], |r| {
            let pieces: String = r.get(3)?;
            Ok(Message {
                humain: r.get(0)?,
                quand: r.get(1)?,
                texte: r.get(2)?,
                pieces: serde_json::from_str::<Vec<Piece>>(&pieces).unwrap_or_default(),
            })
        })?;
        Ok(lus.collect::<rusqlite::Result<_>>()?)
    }
}

impl Import<'_> {
    pub fn ranger(&mut self, c: &Conversation) -> Result<Rangee> {
        let service = c.service.code();
        self.services.insert(c.service);
        let avant: Option<(i64, String, String)> = self
            .t
            .prepare_cached(
                "SELECT id, empreinte, modifie FROM conversations WHERE service = ?1 AND origine = ?2",
            )?
            .query_row(params![service, c.origine], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        let neuve = empreinte(c);
        let (id, issue) = match avant {
            Some((_, e, modifie)) if e == neuve || c.modifie < modifie => {
                return Ok(Rangee::Connue);
            }
            Some((id, ..)) => {
                self.t.execute(
                    "UPDATE conversations SET titre = ?2, cree = ?3, modifie = ?4, messages = ?5, empreinte = ?6
                     WHERE id = ?1",
                    params![id, c.titre, c.cree, c.modifie, c.messages.len() as i64, neuve],
                )?;
                self.t
                    .execute("DELETE FROM messages WHERE conversation = ?1", [id])?;
                (id, Rangee::MiseAJour)
            }
            None => {
                self.t.execute(
                    "INSERT INTO conversations (service, origine, titre, cree, modifie, messages, empreinte)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![service, c.origine, c.titre, c.cree, c.modifie, c.messages.len() as i64, neuve],
                )?;
                (self.t.last_insert_rowid(), Rangee::Neuve)
            }
        };
        let mut q = self.t.prepare_cached(
            "INSERT INTO messages (conversation, rang, humain, quand, texte, pieces)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for (rang, m) in (1i64..).zip(&c.messages) {
            let pieces = serde_json::to_string(&m.pieces)?;
            q.execute(params![id, rang, m.humain, m.quand, m.texte, pieces])?;
        }
        Ok(issue)
    }

    /// Garde tout ce qui a été rangé. Un service déjà là garde son accès.
    pub fn finir(self, quand: &str) -> Result<()> {
        for s in &self.services {
            self.t.execute(
                "INSERT INTO services (service, importe) VALUES (?1, ?2)
                 ON CONFLICT (service) DO UPDATE SET importe = ?2",
                params![s.code(), quand],
            )?;
        }
        Ok(self.t.commit()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(humain: bool, texte: &str) -> Message {
        Message {
            humain,
            quand: Some("2025-01-01T00:00:00Z".into()),
            texte: texte.into(),
            pieces: vec![Piece {
                nom: "a.txt".into(),
                texte: None,
            }],
        }
    }

    fn conversation(service: Service, origine: &str, modifie: &str, dits: &[&str]) -> Conversation {
        Conversation {
            service,
            origine: origine.into(),
            titre: format!("T {origine}"),
            cree: "2025-01-01T00:00:00Z".into(),
            modifie: modifie.into(),
            messages: dits
                .iter()
                .enumerate()
                .map(|(i, t)| message(i % 2 == 0, t))
                .collect(),
        }
    }

    fn projet() -> (tempfile::TempDir, Store, String) {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(d.path()).unwrap();
        let id = store.create_project("p").unwrap().id;
        (d, store, id)
    }

    fn ranger(h: &mut Historique, l: &[Conversation], quand: &str) -> Vec<Rangee> {
        let mut i = h.importer().unwrap();
        let issues = l.iter().map(|c| i.ranger(c).unwrap()).collect();
        i.finir(quand).unwrap();
        issues
    }

    #[test]
    fn nothing_is_created_before_the_first_import() {
        let (d, store, id) = projet();
        assert!(store.historique(&id).unwrap().is_none());
        assert!(store.historique_a_remplir("absent").is_err());
        assert!(!d.path().join("absent").exists());
        let h = store.historique_a_remplir(&id).unwrap();
        assert_eq!(h.services().unwrap(), []);
        assert!(store.historique(&id).unwrap().is_some());
    }

    #[test]
    fn a_newer_archive_updates_and_an_older_one_changes_nothing() {
        let (_d, store, id) = projet();
        let mut h = store.historique_a_remplir(&id).unwrap();
        let g = Service::ChatGpt;
        let a = conversation(g, "a", "2025-02-01T00:00:00Z", &["un", "deux"]);
        let b = conversation(g, "b", "2025-03-01T00:00:00Z", &["trois"]);
        let c = conversation(Service::Claude, "a", "2025-01-15T00:00:00Z", &["quatre"]);
        let tous = [a.clone(), b.clone(), c.clone()];
        assert_eq!(ranger(&mut h, &tous, "q1"), [Rangee::Neuve; 3]);
        let avant = h.liste(None, 0, 10).unwrap();
        let titres = |l: &[Fiche]| l.iter().map(|f| f.titre.clone()).collect::<Vec<_>>();
        assert_eq!(titres(&avant), ["T b", "T a", "T a"]);
        assert_eq!(titres(&h.liste(None, 1, 1).unwrap()), ["T a"]);
        let siennes = h.liste(Some(Service::Claude), 0, 10).unwrap();
        assert_eq!(siennes, [avant[2].clone()]);

        assert!(h.ouvrir_aux_agents(g, true).unwrap());
        let suite = conversation(g, "a", "2025-04-01T00:00:00Z", &["un", "deux", "cinq"]);
        let vieille = conversation(g, "b", "2025-02-01T00:00:00Z", &["avant"]);
        let issues = ranger(&mut h, &[suite.clone(), vieille, b], "q2");
        assert_eq!(issues, [Rangee::MiseAJour, Rangee::Connue, Rangee::Connue]);
        let apres = h.liste(None, 0, 10).unwrap();
        // Elle garde son numéro : une référence d'avant la retrouve.
        assert_eq!(apres[0].id, avant[1].id);
        assert_ne!(apres[0].empreinte, avant[1].empreinte);
        assert_eq!(h.conversation(apres[0].id).unwrap(), Some(apres[0].clone()));
        assert_eq!(h.messages(apres[0].id, 1, 10).unwrap(), suite.messages);
        assert_eq!(h.messages(apres[0].id, 2, 1).unwrap(), suite.messages[1..2]);
        assert_eq!(h.messages(apres[1].id, 1, 10).unwrap()[0].texte, "trois");

        let s = h.services().unwrap();
        let attendu = Importe {
            service: g,
            importe: "q2".into(),
            agents: true,
            conversations: 2,
            messages: 4,
            du: "2025-01-01T00:00:00Z".into(),
            au: "2025-04-01T00:00:00Z".into(),
        };
        assert_eq!(s[0], attendu);
        assert_eq!((s[1].importe.as_str(), s[1].agents), ("q1", false));
    }

    /// Le service ne date pas toujours une correction.
    #[test]
    fn a_change_of_the_same_date_is_taken() {
        let (_d, store, id) = projet();
        let mut h = store.historique_a_remplir(&id).unwrap();
        let c = |t| conversation(Service::Claude, "a", "2025-02-01T00:00:00Z", &[t]);
        ranger(&mut h, &[c("un")], "q1");
        assert_eq!(ranger(&mut h, &[c("deux")], "q2"), [Rangee::MiseAJour]);
    }

    /// Un message moyen ne prend pas une page entière à lui seul.
    #[test]
    fn the_file_stays_close_to_what_was_said() {
        let (d, store, id) = projet();
        let mut h = store.historique_a_remplir(&id).unwrap();
        let dit = "mot ".repeat(325);
        let c = conversation(
            Service::Claude,
            "a",
            "2025-02-01T00:00:00Z",
            &[dit.as_str(); 1000],
        );
        ranger(&mut h, &[c], "q");
        drop(h);
        let pris = std::fs::metadata(d.path().join(&id).join(FICHIER)).unwrap();
        assert!(pris.len() < 2 * 1300 * 1000, "{} octets", pris.len());
    }

    #[test]
    fn an_import_cut_short_leaves_nothing() {
        let (_d, store, id) = projet();
        let mut h = store.historique_a_remplir(&id).unwrap();
        let a = conversation(Service::Claude, "a", "2025-02-01T00:00:00Z", &["un"]);
        let mut i = h.importer().unwrap();
        i.ranger(&a).unwrap();
        drop(i);
        assert_eq!(h.liste(None, 0, 10).unwrap(), []);
    }

    #[test]
    fn erasing_a_service_leaves_no_trace_on_the_disk() {
        let (d, store, id) = projet();
        let mut h = store.historique_a_remplir(&id).unwrap();
        let g = conversation(
            Service::ChatGpt,
            "a",
            "2025-02-01T00:00:00Z",
            &["confidence"],
        );
        let c = conversation(Service::Claude, "a", "2025-02-01T00:00:00Z", &["gardée"]);
        ranger(&mut h, &[g.clone(), c], "q");
        let vieux = h.liste(Some(Service::ChatGpt), 0, 1).unwrap()[0].id;
        assert!(h.effacer(Service::ChatGpt).unwrap());
        assert!(!h.effacer(Service::ChatGpt).unwrap());
        assert!(!h.ouvrir_aux_agents(Service::ChatGpt, true).unwrap());
        assert_eq!(h.conversation(vieux).unwrap(), None);
        assert_eq!(h.messages(vieux, 1, 10).unwrap(), []);
        assert_eq!(h.services().unwrap().len(), 1);
        let octets = |suite: &str| {
            let f = d.path().join(&id).join(format!("{FICHIER}{suite}"));
            String::from_utf8_lossy(&std::fs::read(f).unwrap_or_default()).into_owned()
        };
        let tout = octets("") + &octets("-wal");
        assert!(tout.contains("gardée") && !tout.contains("confidence"));
        // Un numéro effacé ne resert pas.
        ranger(&mut h, &[g], "q");
        assert!(h.liste(Some(Service::ChatGpt), 0, 1).unwrap()[0].id > vieux);
    }
}
