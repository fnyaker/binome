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
use binome_core::{Actor, ops};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

const INDEX_FILE: &str = "project.json";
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
             );",
        )?;
        Ok(Self { conn })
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
}
