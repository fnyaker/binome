//! Persistance des projets.
//!
//! ```text
//! <racine>/
//!   <id projet>/
//!     project.json   index lisible : id, nom, dates
//!     projet.loro    instantané Loro complet (état de référence)
//!     journal.sqlite journal des mises à jour, signées par acteur
//! ```
//!
//! Le dossier reste lisible hors de Binome et peut être versionné avec Git.

use std::fs;
use std::path::{Path, PathBuf};

use binome_core::loro::{ExportMode, LoroDoc};
use binome_core::protocol::{ChatMessage, MessageStatus};
use binome_core::{Actor, ActorKind, ops};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

pub mod settings;

pub use settings::{DEFAULT_RELAY_LIMIT, HarnessPrefs, ProjectAgent, Settings, Theme, WriteMode};

const INDEX_FILE: &str = "project.json";
const SETTINGS_FILE: &str = "reglages.json";
const TRASH_DIR: &str = ".corbeille";
const DELETED_AT_FILE: &str = "supprime-le.txt";
const SNAPSHOT_FILE: &str = "projet.loro";
const JOURNAL_FILE: &str = "journal.sqlite";

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("projet introuvable : {0}")]
    NotFound(String),
    #[error("identifiant de projet invalide : {0}")]
    BadId(String),
    #[error("entrée/sortie : {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON : {0}")]
    Json(#[from] serde_json::Error),
    #[error("SQLite : {0}")]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Core(#[from] binome_core::CoreError),
    #[error("Loro : {0}")]
    Loro(String),
}

pub type Result<T, E = StoreError> = std::result::Result<T, E>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    pub id: String,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
    /// Agents du projet ; le premier est l'agent par défaut.
    #[serde(default)]
    pub agents: Vec<ProjectAgent>,
    /// Surcharge le mode d'écriture des réglages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub write_mode: Option<WriteMode>,
}

/// Accès à la racine des projets.
#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Projets connus, du plus récemment modifié au plus ancien.
    pub fn list_projects(&self) -> Result<Vec<ProjectInfo>> {
        let mut out = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let path = entry?.path().join(INDEX_FILE);
            if let Ok(raw) = fs::read(&path)
                && let Ok(info) = serde_json::from_slice::<ProjectInfo>(&raw)
            {
                out.push(info);
            }
        }
        out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Ok(out)
    }

    pub fn project(&self, id: &str) -> Result<ProjectInfo> {
        let raw = fs::read(self.dir(id)?.join(INDEX_FILE))
            .map_err(|_| StoreError::NotFound(id.to_string()))?;
        Ok(serde_json::from_slice(&raw)?)
    }

    /// Crée un projet avec son canevas principal.
    pub fn create_project(&self, name: &str) -> Result<ProjectInfo> {
        let name = name.trim();
        let name = if name.is_empty() {
            "Projet sans titre"
        } else {
            name
        };
        let id = binome_core::new_id();
        let dir = self.root.join(&id);
        fs::create_dir_all(&dir)?;

        let doc = LoroDoc::new();
        ops::init_project(&doc, name)?;
        doc.commit();

        let now = now();
        let info = ProjectInfo {
            id: id.clone(),
            name: name.to_string(),
            created_at: now.clone(),
            updated_at: now,
            agents: Vec::new(),
            write_mode: None,
        };
        write_atomic(&dir.join(INDEX_FILE), &serde_json::to_vec_pretty(&info)?)?;
        self.save_snapshot(&id, &doc)?;
        let journal = self.journal(&id)?;
        journal.append(
            &Actor::system(),
            "création du projet",
            &doc.export(ExportMode::all_updates())
                .map_err(|e| StoreError::Loro(e.to_string()))?,
        )?;
        self.project(&info.id)
    }

    /// Charge l'état complet d'un projet.
    pub fn load_doc(&self, id: &str) -> Result<LoroDoc> {
        let path = self.dir(id)?.join(SNAPSHOT_FILE);
        let bytes = fs::read(&path).map_err(|_| StoreError::NotFound(id.to_string()))?;
        let doc = LoroDoc::new();
        doc.import(&bytes)
            .map_err(|e| StoreError::Loro(e.to_string()))?;
        Ok(doc)
    }

    /// Écrit l'instantané et met à jour l'index (nom, date de modification).
    pub fn save_snapshot(&self, id: &str, doc: &LoroDoc) -> Result<()> {
        let dir = self.dir(id)?;
        let bytes = doc
            .export(ExportMode::Snapshot)
            .map_err(|e| StoreError::Loro(e.to_string()))?;
        write_atomic(&dir.join(SNAPSHOT_FILE), &bytes)?;

        let index = dir.join(INDEX_FILE);
        if let Ok(raw) = fs::read(&index) {
            let mut info: ProjectInfo = serde_json::from_slice(&raw)?;
            if let Some(name) = ops::project_name(doc) {
                info.name = name;
            }
            info.updated_at = now();
            write_atomic(&index, &serde_json::to_vec_pretty(&info)?)?;
        }
        Ok(())
    }

    /// Modifie les réglages d'un projet (agents, mode d'écriture). L'identité,
    /// le nom et la date de création ne changent pas.
    pub fn update_project(
        &self,
        id: &str,
        f: impl FnOnce(&mut ProjectInfo),
    ) -> Result<ProjectInfo> {
        let current = self.project(id)?;
        let mut next = current.clone();
        f(&mut next);
        next.id = current.id;
        next.name = current.name;
        next.created_at = current.created_at;
        next.updated_at = now();
        write_atomic(
            &self.dir(id)?.join(INDEX_FILE),
            &serde_json::to_vec_pretty(&next)?,
        )?;
        Ok(next)
    }

    /// Met un projet à la corbeille ; il sera effacé par [`Store::purge_trash`].
    pub fn trash_project(&self, id: &str) -> Result<()> {
        self.project(id)?;
        let trash = self.root.join(TRASH_DIR);
        fs::create_dir_all(&trash)?;
        let target = trash.join(id);
        fs::rename(self.dir(id)?, &target)?;
        fs::write(target.join(DELETED_AT_FILE), now())?;
        Ok(())
    }

    /// Efface les projets mis à la corbeille il y a plus de `max_age`.
    /// Renvoie le nombre de projets effacés.
    pub fn purge_trash(&self, max_age: time::Duration) -> Result<usize> {
        let Ok(entries) = fs::read_dir(self.root.join(TRASH_DIR)) else {
            return Ok(0);
        };
        let now = OffsetDateTime::now_utc();
        let mut purged = 0;
        for entry in entries {
            let path = entry?.path();
            let deleted_at = fs::read_to_string(path.join(DELETED_AT_FILE))
                .ok()
                .and_then(|t| OffsetDateTime::parse(t.trim(), &Rfc3339).ok());
            if deleted_at.is_some_and(|t| expired(t, now, max_age)) {
                fs::remove_dir_all(&path)?;
                purged += 1;
            }
        }
        Ok(purged)
    }

    /// Réglages de l'application ; valeurs par défaut s'il n'y en a pas encore.
    pub fn settings(&self) -> Result<Settings> {
        match fs::read(self.root.join(SETTINGS_FILE)) {
            Ok(raw) => Ok(serde_json::from_slice(&raw)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        write_atomic(
            &self.root.join(SETTINGS_FILE),
            &serde_json::to_vec_pretty(settings)?,
        )
    }

    pub fn journal(&self, id: &str) -> Result<Journal> {
        Journal::open(&self.dir(id)?.join(JOURNAL_FILE))
    }

    /// Dossier d'un projet. Refuse tout identifiant qui sortirait de la racine.
    fn dir(&self, id: &str) -> Result<PathBuf> {
        let ok = !id.is_empty()
            && id.len() <= 64
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !ok {
            return Err(StoreError::BadId(id.to_string()));
        }
        Ok(self.root.join(id))
    }
}

/// Journal des mises à jour d'un projet : qui a changé quoi, et quand.
///
/// Chaque entrée garde la mise à jour Loro brute ; on peut donc rejouer
/// l'histoire ou attribuer chaque changement à son acteur.
pub struct Journal {
    conn: Connection,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JournalEntry {
    pub seq: i64,
    pub at: String,
    pub actor_id: String,
    pub actor_name: String,
    pub actor_kind: String,
    pub summary: String,
    pub size: i64,
}

impl Journal {
    fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS journal (
                 seq        INTEGER PRIMARY KEY AUTOINCREMENT,
                 at         TEXT NOT NULL,
                 actor_id   TEXT NOT NULL,
                 actor_name TEXT NOT NULL,
                 actor_kind TEXT NOT NULL,
                 summary    TEXT NOT NULL,
                 size       INTEGER NOT NULL,
                 update_bin BLOB NOT NULL
             );
             CREATE TABLE IF NOT EXISTS messages (
                 id          TEXT PRIMARY KEY,
                 channel     TEXT NOT NULL,
                 author_id   TEXT NOT NULL,
                 author_name TEXT NOT NULL,
                 author_kind TEXT NOT NULL,
                 text        TEXT NOT NULL,
                 thought     TEXT NOT NULL,
                 at          TEXT NOT NULL,
                 status      TEXT NOT NULL,
                 activities  TEXT NOT NULL
             );",
        )?;
        Ok(Self { conn })
    }

    /// Enregistre un nouveau message de la conversation.
    pub fn add_message(&self, m: &ChatMessage) -> Result<()> {
        self.conn.execute(
            "INSERT INTO messages
                 (id, channel, author_id, author_name, author_kind, text, thought, at, status, activities)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                m.id,
                m.channel,
                m.author_id,
                m.author_name,
                word(&m.author_kind),
                m.text,
                m.thought,
                m.at,
                word(&m.status),
                serde_json::to_string(&m.activities)?
            ],
        )?;
        Ok(())
    }

    /// Remplace le contenu d'un message (texte, réflexion, état, activités).
    pub fn update_message(&self, m: &ChatMessage) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE messages SET text = ?2, thought = ?3, status = ?4, activities = ?5
             WHERE id = ?1",
            params![
                m.id,
                m.text,
                m.thought,
                word(&m.status),
                serde_json::to_string(&m.activities)?
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(m.id.clone()));
        }
        Ok(())
    }

    /// Les `limit` derniers messages, du plus ancien au plus récent.
    pub fn recent_messages(&self, limit: usize) -> Result<Vec<ChatMessage>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, channel, author_id, author_name, author_kind, text, thought, at, status, activities
             FROM messages ORDER BY rowid DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit as i64], |r| {
            Ok((
                ChatMessage {
                    id: r.get(0)?,
                    channel: r.get(1)?,
                    author_id: r.get(2)?,
                    author_name: r.get(3)?,
                    author_kind: ActorKind::Human,
                    text: r.get(5)?,
                    thought: r.get(6)?,
                    at: r.get(7)?,
                    status: MessageStatus::Done,
                    activities: Vec::new(),
                },
                (
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, String>(9)?,
                ),
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (mut m, (kind, status, activities)) = row?;
            m.author_kind = from_word(&kind)?;
            m.status = from_word(&status)?;
            m.activities = serde_json::from_str(&activities)?;
            out.push(m);
        }
        out.reverse();
        Ok(out)
    }

    /// Un message resté « streaming » (le moteur s'est arrêté pendant qu'il
    /// s'écrivait) ne se terminera jamais : on le passe en erreur.
    /// Renvoie le nombre de messages corrigés.
    pub fn fail_streaming_messages(&self) -> Result<usize> {
        Ok(self.conn.execute(
            "UPDATE messages SET status = ?1 WHERE status = ?2",
            params![word(&MessageStatus::Error), word(&MessageStatus::Streaming)],
        )?)
    }

    pub fn append(&self, actor: &Actor, summary: &str, update: &[u8]) -> Result<()> {
        let kind = serde_json::to_value(actor.kind)?;
        self.conn.execute(
            "INSERT INTO journal (at, actor_id, actor_name, actor_kind, summary, size, update_bin)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                now(),
                actor.id,
                actor.name,
                kind.as_str().unwrap_or("human"),
                summary,
                update.len() as i64,
                update
            ],
        )?;
        Ok(())
    }

    /// Les `limit` dernières entrées, de la plus récente à la plus ancienne.
    pub fn recent(&self, limit: usize) -> Result<Vec<JournalEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT seq, at, actor_id, actor_name, actor_kind, summary, size
             FROM journal ORDER BY seq DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit as i64], |r| {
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
}

/// Un mot d'énumération JSON (« agent », « done »…) tel qu'on le range en base.
fn word<T: Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default()
}

fn from_word<T: serde::de::DeserializeOwned>(w: &str) -> Result<T> {
    Ok(serde_json::from_value(serde_json::Value::String(
        w.to_string(),
    ))?)
}

/// Mis à la corbeille à `deleted_at`, le projet a-t-il dépassé `max_age` ?
fn expired(deleted_at: OffsetDateTime, now: OffsetDateTime, max_age: time::Duration) -> bool {
    now - deleted_at > max_age
}

fn now() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_default()
}

/// Écrit dans un fichier temporaire puis renomme : jamais de fichier à moitié écrit.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_core::schema::ROOT_CANVAS;

    #[test]
    fn create_list_load() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.create_project("  Mon sujet ").unwrap();
        assert_eq!(p.name, "Mon sujet");
        assert_eq!(store.list_projects().unwrap(), vec![p.clone()]);

        let doc = store.load_doc(&p.id).unwrap();
        ops::create_note(&doc, ROOT_CANVAS, 0.0, 0.0, "note").unwrap();
        doc.get_map("meta").insert("name", "Renommé").unwrap();
        doc.commit();
        store.save_snapshot(&p.id, &doc).unwrap();

        let again = store.load_doc(&p.id).unwrap();
        assert_eq!(ops::elements_of(&again, ROOT_CANVAS).len(), 1);
        assert_eq!(store.project(&p.id).unwrap().name, "Renommé");
    }

    #[test]
    fn journal_records_actor() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.create_project("j").unwrap();
        let j = store.journal(&p.id).unwrap();
        let actor = Actor {
            id: "h1".into(),
            name: "Maître".into(),
            kind: binome_core::ActorKind::Human,
        };
        j.append(&actor, "note", &[1, 2, 3]).unwrap();
        let entries = j.recent(10).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].actor_name, "Maître");
        assert_eq!(entries[0].actor_kind, "human");
        assert_eq!(entries[1].actor_kind, "system");
    }

    fn chat_message(id: &str, text: &str) -> ChatMessage {
        ChatMessage {
            id: id.into(),
            channel: "fil".into(),
            author_id: "a1".into(),
            author_name: "Assistant".into(),
            author_kind: ActorKind::Agent,
            text: text.into(),
            thought: String::new(),
            at: "2026-01-02T03:04:05Z".into(),
            status: MessageStatus::Streaming,
            activities: Vec::new(),
        }
    }

    #[test]
    fn messages_are_stored_and_read_back_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.create_project("m").unwrap();
        let j = store.journal(&p.id).unwrap();
        assert!(j.recent_messages(10).unwrap().is_empty());

        let mut first = chat_message("m1", "un");
        first.author_kind = ActorKind::Human;
        first.status = MessageStatus::Done;
        first.thought = "pensée".into();
        first.activities = vec![binome_core::protocol::Activity::Tool {
            id: "t".into(),
            title: "Outil".into(),
            status: binome_core::protocol::ToolStatus::Pending,
        }];
        j.add_message(&first).unwrap();
        j.add_message(&chat_message("m2", "deux")).unwrap();
        j.add_message(&chat_message("m3", "trois")).unwrap();

        // Les plus récents, dans l'ordre d'écriture, même après mise à jour.
        let mut second = chat_message("m2", "deux, fini");
        second.status = MessageStatus::Cancelled;
        second.thought = "réfléchi".into();
        second.activities = vec![binome_core::protocol::Activity::plan(vec![])];
        j.update_message(&second).unwrap();
        let last_two = j.recent_messages(2).unwrap();
        let ids: Vec<_> = last_two.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["m2", "m3"]);
        assert_eq!(last_two[0], {
            let mut s = second.clone();
            s.at = "2026-01-02T03:04:05Z".into();
            s
        });
        assert_eq!(j.recent_messages(10).unwrap().len(), 3);
        assert_eq!(j.recent_messages(10).unwrap()[0], first);

        // Un autre accès au même journal les relit.
        let again = store.journal(&p.id).unwrap().recent_messages(10).unwrap();
        assert_eq!(again.len(), 3);
        assert_eq!(again[0].author_kind, ActorKind::Human);
    }

    #[test]
    fn updating_leaves_the_author_and_date_alone() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.create_project("m").unwrap();
        let j = store.journal(&p.id).unwrap();
        j.add_message(&chat_message("m1", "début")).unwrap();
        let mut changed = chat_message("m1", "fin");
        changed.author_name = "Autre".into();
        changed.channel = "autre".into();
        changed.at = "2030-01-01T00:00:00Z".into();
        j.update_message(&changed).unwrap();
        let got = &j.recent_messages(1).unwrap()[0];
        assert_eq!(got.text, "fin");
        assert_eq!(got.author_name, "Assistant");
        assert_eq!(got.channel, "fil");
        assert_eq!(got.at, "2026-01-02T03:04:05Z");
    }

    #[test]
    fn updating_an_unknown_message_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.create_project("m").unwrap();
        let j = store.journal(&p.id).unwrap();
        assert!(matches!(
            j.update_message(&chat_message("absent", "x")),
            Err(StoreError::NotFound(id)) if id == "absent"
        ));
        j.add_message(&chat_message("m1", "x")).unwrap();
        assert!(j.add_message(&chat_message("m1", "y")).is_err());
    }

    #[test]
    fn interrupted_messages_become_errors() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.create_project("m").unwrap();
        let j = store.journal(&p.id).unwrap();
        assert_eq!(j.fail_streaming_messages().unwrap(), 0);
        j.add_message(&chat_message("m1", "en cours")).unwrap();
        let mut done = chat_message("m2", "fini");
        done.status = MessageStatus::Done;
        j.add_message(&done).unwrap();
        assert_eq!(j.fail_streaming_messages().unwrap(), 1);
        let all = j.recent_messages(10).unwrap();
        assert_eq!(all[0].status, MessageStatus::Error);
        assert_eq!(all[1].status, MessageStatus::Done);
        assert_eq!(j.fail_streaming_messages().unwrap(), 0);
    }

    #[test]
    fn rejects_path_escape() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        assert!(matches!(
            store.load_doc("../etc"),
            Err(StoreError::BadId(_))
        ));
        assert!(matches!(
            store.load_doc("absent"),
            Err(StoreError::NotFound(_))
        ));
    }

    fn is_rfc3339(s: &str) -> bool {
        OffsetDateTime::parse(s, &Rfc3339).is_ok()
    }

    #[test]
    fn dates_are_rfc3339() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.create_project("d").unwrap();
        assert!(is_rfc3339(&p.created_at), "{}", p.created_at);
        assert!(is_rfc3339(&p.updated_at), "{}", p.updated_at);
        let entries = store.journal(&p.id).unwrap().recent(1).unwrap();
        assert!(is_rfc3339(&entries[0].at), "{}", entries[0].at);
    }

    #[test]
    fn accepts_dash_and_underscore_ids() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        for id in ["a-b", "a_b", &"x".repeat(64)] {
            assert!(
                matches!(store.load_doc(id), Err(StoreError::NotFound(_))),
                "{id}"
            );
        }
        for id in ["", "a/b", "a.b", &"x".repeat(65)] {
            assert!(
                matches!(store.load_doc(id), Err(StoreError::BadId(_))),
                "{id}"
            );
        }
    }

    #[test]
    fn settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        assert_eq!(store.settings().unwrap(), Settings::default());
        let mut s = Settings {
            theme: Theme::Dark,
            default_harness: Some("opencode".into()),
            ..Default::default()
        };
        s.harnesses.insert(
            "opencode".into(),
            HarnessPrefs {
                enabled: true,
                model: Some("qwen".into()),
                effort: Some("high".into()),
            },
        );
        store.save_settings(&s).unwrap();
        assert_eq!(Store::open(dir.path()).unwrap().settings().unwrap(), s);
        assert!(dir.path().join("reglages.json").exists());
        assert!(
            store.list_projects().unwrap().is_empty(),
            "les réglages ne sont pas un projet"
        );
    }

    #[test]
    fn project_settings_survive_snapshots() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.create_project("p").unwrap();
        assert!(p.agents.is_empty());
        assert_eq!(p.write_mode, None);
        let agents = vec![ProjectAgent {
            id: "a1".into(),
            name: "Rédacteur".into(),
            harness: "opencode".into(),
            model: Some("qwen".into()),
            effort: None,
        }];
        let updated = store
            .update_project(&p.id, |info| {
                info.agents = agents.clone();
                info.write_mode = Some(WriteMode::Suggestion);
                info.name = "ignoré".into();
            })
            .unwrap();
        assert_eq!(updated.agents, agents);
        assert_eq!(
            updated.name, "p",
            "le nom vient du document, pas des réglages"
        );
        let doc = store.load_doc(&p.id).unwrap();
        store.save_snapshot(&p.id, &doc).unwrap();
        let again = store.project(&p.id).unwrap();
        assert_eq!(again.agents, agents);
        assert_eq!(again.write_mode, Some(WriteMode::Suggestion));
        assert!(matches!(
            store.update_project("absent", |_| {}),
            Err(StoreError::NotFound(_))
        ));
    }

    #[test]
    fn trashed_projects_disappear_then_are_purged() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let keep = store.create_project("garder").unwrap();
        let gone = store.create_project("jeter").unwrap();
        store.trash_project(&gone.id).unwrap();
        assert_eq!(store.list_projects().unwrap(), vec![keep.clone()]);
        assert!(matches!(
            store.load_doc(&gone.id),
            Err(StoreError::NotFound(_))
        ));
        let trashed = dir.path().join(".corbeille").join(&gone.id);
        assert!(trashed.join("projet.loro").exists());
        assert!(matches!(
            store.trash_project(&gone.id),
            Err(StoreError::NotFound(_))
        ));

        // Récent : gardé ; daté de plus de 30 jours : effacé.
        assert_eq!(store.purge_trash(time::Duration::days(30)).unwrap(), 0);
        let old = (OffsetDateTime::now_utc() - time::Duration::days(31))
            .format(&Rfc3339)
            .unwrap();
        std::fs::write(trashed.join("supprime-le.txt"), old).unwrap();
        assert_eq!(store.purge_trash(time::Duration::days(30)).unwrap(), 1);
        assert!(!trashed.exists());
        assert_eq!(store.list_projects().unwrap(), vec![keep]);
    }

    #[test]
    fn unreadable_settings_are_an_error() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("reglages.json")).unwrap();
        assert!(Store::open(dir.path()).unwrap().settings().is_err());
    }

    #[test]
    fn expiry_is_strictly_after_the_delay() {
        let t = OffsetDateTime::parse("2026-01-31T00:00:00Z", &Rfc3339).unwrap();
        let month = time::Duration::days(30);
        assert!(!expired(t, t + month, month));
        assert!(expired(t, t + month + time::Duration::seconds(1), month));
    }
}
