//! Persistance des projets.
//!
//! ```text
//! <racine>/
//!   <id projet>/
//!     project.json   index lisible : id, nom, dates
//!     projet.loro    instantané Loro complet (état de référence)
//!     journal.sqlite journal des mises à jour, signées par acteur
//!     images/        images jointes aux messages (voir `docs/captures.md`)
//!     apercus/       versions montrées à l'humain (voir `docs/apercu.md`)
//!     conversions/   documents convertis, qui se refont (voir `docs/fichier.md`)
//!     historique.sqlite  conversations importées (voir `docs/historique.md`)
//!     versions/      versions des fichiers (voir `docs/code.md`)
//! ```
//!
//! Le dossier reste lisible hors de Binome et peut être versionné avec Git.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use binome_core::loro::{ExportMode, LoroDoc};
use binome_core::protocol::{Channel, ChatMessage, MessageStatus};
use binome_core::{Actor, ActorKind, ops};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

pub mod acces;
pub mod apercus;
pub mod appels;
pub mod bilan;
pub mod bus;
pub mod cartes;
pub mod coffre;
pub mod coffre_fichier;
pub mod conso;
pub mod contexte;
pub mod dictees;
pub mod echange;
pub mod fil;
pub mod flux;
pub mod flux_versions;
pub mod folders;
pub mod format;
pub mod heritage;
pub mod historique;
pub mod images;
pub mod modeles;
pub mod modeles_image;
mod moments;
pub mod passations;
pub mod permissions;
pub mod poids;
pub mod projets;
pub mod qualite;
pub mod reseau;
pub mod roles;
pub mod sauvegardes;
pub mod secours;
pub mod serveurs_mcp;
pub mod settings;
pub mod versions;

pub use folders::ExtraFolder;
pub use heritage::{ApprovalKind, ApprovalMode, Effective, Limit, Overrides};

pub use settings::{
    ContainerPref, DEFAULT_RELAY_LIMIT, DEFAULT_SUBAGENT_LIMIT, HarnessPrefs, ProjectAgent,
    Settings, Speech, Theme, VoiceEngine, WriteMode,
};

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
    #[error("« {0} » vient d'une version plus récente de Binome : il s'ouvre en lecture seule")]
    ReadOnly(String),
    #[error("la sauvegarde est abîmée ({0})")]
    Abimee(String),
}

pub type Result<T, E = StoreError> = std::result::Result<T, E>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    pub id: String,
    /// Numéro du format du projet (voir [`format`]) ; absent : 1.
    #[serde(default = "format::format_initial")]
    pub format: u32,
    /// Projet plus récent que cette version de Binome : il s'ouvre en lecture
    /// seule. Calculé à la lecture, jamais écrit.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
    /// Agents du projet ; le premier est l'agent par défaut.
    #[serde(default)]
    pub agents: Vec<ProjectAgent>,
    /// Les agents en pause, par id (voir `docs/pannes.md`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub pauses: std::collections::BTreeMap<String, binome_core::protocol::Pause>,
    /// Les réglages que le projet remplace (mode d'écriture, conteneurs,
    /// limites, approbations…), rangés à plat (voir `docs/securite.md`).
    #[serde(flatten)]
    pub overrides: Overrides,
    /// Projet archivé : les agents sont arrêtés et ne se réveillent plus.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
    /// Accent propre au projet (`#rrggbb`) ; aucun : celui des réglages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    /// Dossiers du PC partagés avec les agents du projet, en plus de ceux des
    /// réglages (voir `docs/dossiers.md`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_folders: Vec<ExtraFolder>,
    /// Serveurs MCP que l'humain ajoute aux agents du projet, en plus de ceux
    /// des réglages (voir `docs/serveurs-mcp.md`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp_servers: Vec<serveurs_mcp::ServeurMcp>,
    /// Dossier de travail choisi par l'humain ; aucun : `espace-agents`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workdir: Option<String>,
    /// Les secrets du projet (noms et agents qui les reçoivent ; les valeurs
    /// sont dans le trousseau du système).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secrets: Vec<coffre::SecretRef>,
    /// Ce que le projet dit des plugins ; pour les autres, il suit
    /// l'application (voir `docs/plugins.md`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugins: Vec<binome_core::plugins::Retenu>,
}

/// Accès à la racine des projets.
#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
    /// Tenu de la lecture à l'écriture d'un index de projet : le canevas qui
    /// s'enregistre ne remet pas d'anciens réglages.
    index: Arc<Mutex<()>>,
}

impl Store {
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        fs::create_dir_all(&root)?;
        modeles::reprendre_flux(&root);
        Ok(Self {
            root,
            index: Arc::default(),
        })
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
                && let Ok(info) = format::lire_index(&raw)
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
        format::lire_index(&raw)
    }

    /// Crée un projet avec son canevas principal.
    pub fn create_project(&self, name: &str) -> Result<ProjectInfo> {
        self.create_project_avec(name, Vec::new(), |_| Ok(()))
    }

    /// Crée un projet, ses agents, et ce que `remplir` pose dans son document.
    /// Une erreur ne laisse rien sur le disque.
    pub fn create_project_avec(
        &self,
        name: &str,
        agents: Vec<ProjectAgent>,
        remplir: impl FnOnce(&LoroDoc) -> binome_core::Result<()>,
    ) -> Result<ProjectInfo> {
        let name = name.trim();
        let name = if name.is_empty() {
            "Projet sans titre"
        } else {
            name
        };
        let doc = LoroDoc::new();
        ops::init_project(&doc, name)?;
        remplir(&doc)?;
        doc.commit();
        self.ecrire_nouveau(&binome_core::new_id(), name, agents, &doc)
    }

    /// Écrit un projet neuf, en entier ou pas du tout.
    fn ecrire_nouveau(
        &self,
        id: &str,
        name: &str,
        agents: Vec<ProjectAgent>,
        doc: &LoroDoc,
    ) -> Result<ProjectInfo> {
        let ecrit = self.ecrire_fichiers(id, name, agents, doc);
        if ecrit.is_err() {
            let _ = fs::remove_dir_all(self.root.join(id));
        }
        ecrit
    }

    fn ecrire_fichiers(
        &self,
        id: &str,
        name: &str,
        agents: Vec<ProjectAgent>,
        doc: &LoroDoc,
    ) -> Result<ProjectInfo> {
        let dir = self.root.join(id);
        fs::create_dir_all(&dir)?;

        let now = now();
        let info = ProjectInfo {
            id: id.to_string(),
            format: format::FORMAT_ACTUEL,
            read_only: false,
            name: name.to_string(),
            created_at: now.clone(),
            updated_at: now,
            pauses: Default::default(),
            agents,
            overrides: Overrides::default(),
            archived: false,
            accent: None,
            extra_folders: Vec::new(),
            mcp_servers: Vec::new(),
            workdir: None,
            secrets: Vec::new(),
            plugins: Vec::new(),
        };
        write_atomic(&dir.join(INDEX_FILE), &serde_json::to_vec_pretty(&info)?)?;
        self.save_snapshot(id, doc)?;
        let journal = self.journal(id)?;
        // Ce que pose le modèle n'est pas un geste de l'humain.
        journal.add_engine_peer(doc.peer_id())?;
        journal.append(
            &Actor::system(),
            "création du projet",
            &doc.export(ExportMode::all_updates())
                .map_err(|e| StoreError::Loro(e.to_string()))?,
        )?;
        self.project(id)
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
        self.project_modifiable(id)?;
        let bytes = doc
            .export(ExportMode::Snapshot)
            .map_err(|e| StoreError::Loro(e.to_string()))?;
        write_atomic(&dir.join(SNAPSHOT_FILE), &bytes)?;

        let _index = self.index.lock().unwrap();
        let mut info = self.project_modifiable(id)?;
        if let Some(name) = ops::project_name(doc) {
            info.name = name;
        }
        info.updated_at = now();
        write_atomic(&dir.join(INDEX_FILE), &serde_json::to_vec_pretty(&info)?)
    }

    /// Modifie les réglages d'un projet (agents, mode d'écriture). L'identité,
    /// le nom et la date de création ne changent pas.
    pub fn update_project(
        &self,
        id: &str,
        f: impl FnOnce(&mut ProjectInfo),
    ) -> Result<ProjectInfo> {
        let _index = self.index.lock().unwrap();
        let current = self.project_modifiable(id)?;
        let mut next = current.clone();
        f(&mut next);
        next.id = current.id;
        next.format = current.format;
        next.read_only = false;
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
        let mut target = trash.join(id);
        if target.exists() {
            // Supprimé, restauré d'une sauvegarde, supprimé encore.
            target = trash.join(format!("{id}-{}", binome_core::new_id()));
        }
        fs::rename(self.dir(id)?, &target)?;
        fs::write(target.join(DELETED_AT_FILE), now())?;
        Ok(())
    }

    /// Efface les projets mis à la corbeille il y a plus de `max_age`.
    /// `avant` reçoit d'abord les clés, dans le trousseau, des secrets que plus
    /// aucune copie du projet ne déclare ; s'il échoue, le projet attend la
    /// purge suivante, sinon rien ne saurait plus les effacer.
    /// Renvoie le nombre de projets effacés.
    pub fn purge_trash(
        &self,
        max_age: time::Duration,
        avant: impl Fn(&[String]) -> std::result::Result<(), String>,
    ) -> Result<usize> {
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
            if !deleted_at.is_some_and(|t| expired(t, now, max_age)) {
                continue;
            }
            if avant(&self.secrets_orphelins(&path)?).is_err() {
                continue;
            }
            fs::remove_dir_all(&path)?;
            purged += 1;
        }
        Ok(purged)
    }

    /// Les projets de la corbeille, le plus récemment supprimé d'abord.
    pub fn corbeille(&self) -> Vec<Jete> {
        let entrees = fs::read_dir(self.root.join(TRASH_DIR)).into_iter();
        let mut out: Vec<Jete> = entrees
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| {
                let (chemin, dossier) = (e.path(), e.file_name().into_string().ok()?);
                let raw = fs::read(chemin.join(INDEX_FILE)).ok();
                let info = raw.and_then(|r| format::lire_index(&r).ok());
                let quand = fs::read_to_string(chemin.join(DELETED_AT_FILE));
                Some(Jete {
                    dossier,
                    chemin,
                    nom: info.map(|i| i.name),
                    quand: quand.unwrap_or_default().trim().to_string(),
                })
            })
            .collect();
        out.sort_by(|a, b| b.quand.cmp(&a.quand));
        out
    }

    /// Efface tout de suite un projet de la corbeille, nommé par son dossier.
    /// `avant` : comme pour [`Store::purge_trash`], mais son échec se dit.
    pub fn jeter(
        &self,
        dossier: &str,
        avant: impl Fn(&[String]) -> std::result::Result<(), String>,
    ) -> std::result::Result<(), String> {
        let jete = self.corbeille().into_iter().find(|j| j.dossier == dossier);
        let jete = jete.ok_or("Ce projet n'est plus dans la corbeille.")?;
        let cles = self
            .secrets_orphelins(&jete.chemin)
            .map_err(|e| e.to_string())?;
        avant(&cles)?;
        fs::remove_dir_all(&jete.chemin).map_err(|e| e.to_string())
    }

    /// Les clés des secrets du projet rangé dans `jete` (un dossier de la
    /// corbeille) que ni le projet vivant du même identifiant, restauré d'une
    /// sauvegarde, ni une autre copie dans la corbeille ne déclare.
    fn secrets_orphelins(&self, jete: &Path) -> Result<Vec<String>> {
        let lire = |dossier: &Path| {
            let raw = fs::read(dossier.join(INDEX_FILE)).ok()?;
            format::lire_index(&raw).ok()
        };
        let Some(info) = lire(jete) else {
            return Ok(Vec::new());
        };
        let mut gardes: Vec<String> = Vec::new();
        let corbeille = fs::read_dir(self.root.join(TRASH_DIR))?;
        let copies = corbeille
            .filter_map(|e| Some(e.ok()?.path()))
            .filter(|autre| autre != jete);
        for copie in copies.chain([self.dir(&info.id)?]) {
            if let Some(autre) = lire(&copie)
                && autre.id == info.id
            {
                gardes.extend(autre.secrets.into_iter().map(|s| s.name));
            }
        }
        Ok(info
            .secrets
            .iter()
            .filter(|s| !gardes.contains(&s.name))
            .map(|s| coffre::key(Some(&info.id), &s.name))
            .collect())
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

    /// Le journal d'un projet. Celui d'un projet en lecture seule est une copie
    /// en mémoire : ce qu'on y écrit ne va jamais sur le disque.
    pub fn journal(&self, id: &str) -> Result<Journal> {
        let path = self.dir(id)?.join(JOURNAL_FILE);
        if !self.project(id).is_ok_and(|p| p.read_only) {
            return Journal::open(&path);
        }
        let mut conn = Connection::open_in_memory()?;
        conn.restore("main", &path, None::<fn(rusqlite::backup::Progress)>)?;
        Journal::prepare(conn)
    }

    /// Où se range l'index des connaissances d'un projet
    /// (`docs/connaissances.md` § 2), hors des sauvegardes.
    pub fn dossier_connaissances(&self, id: &str) -> Result<PathBuf> {
        Ok(self.dir(id)?.join("connaissances"))
    }

    /// Ce que Binome retient des méthodes d'un projet (`docs/methodes.md` § 2) :
    /// empreintes, versions, lectures.
    pub fn suivi_methodes(&self, id: &str) -> Result<PathBuf> {
        Ok(self.dir(id)?.join("methodes"))
    }

    /// Les méthodes de tous les projets, et ce que Binome en retient.
    pub fn methodes_communes(&self) -> (PathBuf, PathBuf) {
        let racine = self.root.join("methodes");
        (racine.join("fiches"), racine)
    }

    /// Dossier d'un projet. Refuse tout identifiant qui sortirait de la racine.
    fn dir(&self, id: &str) -> Result<PathBuf> {
        if !id_valide(id) {
            return Err(StoreError::BadId(id.to_string()));
        }
        Ok(self.root.join(id))
    }
}

/// Un projet de la corbeille.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Jete {
    /// Le nom de son dossier dans la corbeille.
    pub dossier: String,
    pub chemin: PathBuf,
    /// `None` : son index ne se lit plus.
    pub nom: Option<String>,
    /// Quand il y est arrivé (RFC 3339), vide si on ne sait plus.
    pub quand: String,
}

/// Un identifiant de projet : jamais un chemin.
pub(crate) fn id_valide(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Un accord donné en mode « la première fois », et retenu depuis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Accord {
    pub agent_id: String,
    pub kind: ApprovalKind,
    /// Le domaine ouvert, pour un accès réseau.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    /// Date RFC 3339.
    pub at: String,
}

/// Quels accords oublier : un champ absent ne filtre pas, vide oublie tout.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Oubli {
    pub agent: Option<String>,
    pub kind: Option<ApprovalKind>,
    pub domain: Option<String>,
}

/// Ce qu'une entrée du journal d'audit décrit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AuditKind {
    /// Un outil MCP de Binome.
    Tool,
    /// Une commande ou un outil du harness (ACP).
    Command,
    /// Un fichier touché, quand on le sait.
    File,
    /// Une connexion réseau autorisée ou refusée.
    Network,
    /// Une approbation demandée, accordée ou refusée.
    Approval,
}

/// Une action d'agent à ajouter au journal d'audit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAudit {
    pub agent_id: String,
    pub agent_name: String,
    pub kind: AuditKind,
    pub action: String,
    pub detail: String,
    pub outcome: String,
}

/// Une entrée du journal d'audit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEntry {
    pub seq: i64,
    pub at: String,
    pub agent_id: String,
    pub agent_name: String,
    pub kind: AuditKind,
    pub action: String,
    pub detail: String,
    pub outcome: String,
}

/// Le filtre de lecture du journal d'audit ; un champ absent ne filtre pas.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditFilter {
    pub agent: Option<String>,
    pub kind: Option<AuditKind>,
    /// Cherché dans l'action, le détail et le résultat (casse ignorée).
    #[serde(rename = "q")]
    pub text: Option<String>,
    /// Seulement les entrées plus anciennes que celle-ci (pages suivantes).
    pub before: Option<i64>,
    pub limit: Option<usize>,
}

impl AuditFilter {
    /// Le nombre d'entrées à rendre : 100 par défaut, de 1 à 500.
    pub fn bounded_limit(&self) -> usize {
        self.limit.unwrap_or(100).clamp(1, 500)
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
        Self::prepare(Connection::open(path)?)
    }

    /// Crée les tables qui manquent.
    fn prepare(conn: Connection) -> Result<Self> {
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
                 activities  TEXT NOT NULL,
                 context     TEXT NOT NULL DEFAULT '[]'
             );
             CREATE TABLE IF NOT EXISTS approvals (
                 agent_id TEXT NOT NULL,
                 kind     TEXT NOT NULL,
                 at       TEXT NOT NULL,
                 PRIMARY KEY (agent_id, kind)
             );
             CREATE TABLE IF NOT EXISTS network_grants (
                 agent_id TEXT NOT NULL,
                 domain   TEXT NOT NULL,
                 at       TEXT NOT NULL,
                 PRIMARY KEY (agent_id, domain)
             );
             CREATE TABLE IF NOT EXISTS audit (
                 seq        INTEGER PRIMARY KEY AUTOINCREMENT,
                 at         TEXT NOT NULL,
                 agent_id   TEXT NOT NULL,
                 agent_name TEXT NOT NULL,
                 kind       TEXT NOT NULL,
                 action     TEXT NOT NULL,
                 detail     TEXT NOT NULL,
                 outcome    TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS channels (
                 id         TEXT PRIMARY KEY,
                 name       TEXT NOT NULL,
                 members    TEXT NOT NULL,
                 created_by TEXT NOT NULL,
                 at         TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS engine_peers (
                 peer TEXT PRIMARY KEY
             );
             CREATE TABLE IF NOT EXISTS notify_points (
                 key       TEXT PRIMARY KEY,
                 frontiers BLOB NOT NULL
             );",
        )?;
        conn.execute_batch(passations::SCHEMA)?;
        conn.execute_batch(cartes::SCHEMA)?;
        conn.execute_batch(bus::SCHEMA)?;
        conn.execute_batch(images::SCHEMA)?;
        conn.execute_batch(dictees::SCHEMA)?;
        conn.execute_batch(flux::SCHEMA)?;
        conn.execute_batch(flux_versions::SCHEMA)?;
        conn.execute_batch(bilan::SCHEMA)?;
        Ok(Self { conn })
    }

    /// Retient un pair Loro du moteur : ses changements ne sont pas ceux de
    /// l'humain (voir `docs/notifier.md`). Le pair est écrit en texte, ses
    /// 64 bits ne tiennent pas dans un entier SQLite signé.
    pub fn add_engine_peer(&self, peer: u64) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO engine_peers (peer) VALUES (?1)",
            params![peer.to_string()],
        )?;
        Ok(())
    }

    /// Tous les pairs Loro qu'a eus le moteur pour ce projet.
    pub fn engine_peers(&self) -> Result<std::collections::HashSet<u64>> {
        let mut stmt = self.conn.prepare("SELECT peer FROM engine_peers")?;
        let peers = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(peers.iter().filter_map(|p| p.parse().ok()).collect())
    }

    /// Le point de l'historique (frontières Loro encodées) retenu sous `key`
    /// (`agent:<id>`, `observation:<id>`).
    pub fn notify_point(&self, key: &str) -> Result<Option<Vec<u8>>> {
        let mut stmt = self
            .conn
            .prepare("SELECT frontiers FROM notify_points WHERE key = ?1")?;
        let mut rows = stmt.query_map(params![key], |r| r.get::<_, Vec<u8>>(0))?;
        Ok(rows.next().transpose()?)
    }

    pub fn set_notify_point(&self, key: &str, frontiers: &[u8]) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO notify_points (key, frontiers) VALUES (?1, ?2)",
            params![key, frontiers],
        )?;
        Ok(())
    }

    pub fn forget_notify_point(&self, key: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM notify_points WHERE key = ?1", params![key])?;
        Ok(())
    }

    /// Retient que l'humain a accordé une catégorie d'actions à un agent
    /// (mode « la première fois »).
    pub fn remember_approval(&self, agent_id: &str, kind: ApprovalKind) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO approvals (agent_id, kind, at) VALUES (?1, ?2, ?3)",
            params![agent_id, word(&kind), now()],
        )?;
        Ok(())
    }

    /// L'humain a-t-il déjà accordé cette catégorie à cet agent ?
    pub fn is_approved(&self, agent_id: &str, kind: ApprovalKind) -> Result<bool> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM approvals WHERE agent_id = ?1 AND kind = ?2",
            params![agent_id, word(&kind)],
            |r| r.get(0),
        )?;
        Ok(n > 0)
    }

    /// Retient que l'humain a autorisé un domaine à un agent (accès réseau
    /// nouveau, mode « la première fois »).
    pub fn grant_domain(&self, agent_id: &str, domain: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO network_grants (agent_id, domain, at) VALUES (?1, ?2, ?3)",
            params![agent_id, domain, now()],
        )?;
        Ok(())
    }

    /// L'humain a-t-il déjà autorisé ce domaine à cet agent ?
    pub fn is_domain_granted(&self, agent_id: &str, domain: &str) -> Result<bool> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM network_grants WHERE agent_id = ?1 AND domain = ?2",
            params![agent_id, domain],
            |r| r.get(0),
        )?;
        Ok(n > 0)
    }

    /// Les accords retenus, le plus récent d'abord.
    pub fn accords(&self) -> Result<Vec<Accord>> {
        let mut requete = self.conn.prepare(
            "SELECT agent_id, kind, NULL, at FROM approvals
             UNION ALL SELECT agent_id, 'network', domain, at FROM network_grants
             ORDER BY 4 DESC, 1, 3",
        )?;
        let lignes = requete.query_map([], |r| {
            Ok((r.get(0)?, r.get::<_, String>(1)?, r.get(2)?, r.get(3)?))
        })?;
        lignes
            .map(|l| {
                let (agent_id, kind, domain, at) = l?;
                Ok(Accord {
                    agent_id,
                    kind: from_word(&kind)?,
                    domain,
                    at,
                })
            })
            .collect()
    }

    /// Oublie des accords retenus : ces actions se demanderont à nouveau.
    pub fn oublier_accords(&self, o: &Oubli) -> Result<()> {
        let kind = o.kind.as_ref().map(word);
        if o.domain.is_none() {
            self.conn.execute(
                "DELETE FROM approvals WHERE (?1 IS NULL OR agent_id = ?1) AND (?2 IS NULL OR kind = ?2)",
                params![o.agent, kind],
            )?;
        }
        if o.kind.is_none_or(|k| k == ApprovalKind::Network) {
            self.conn.execute(
                "DELETE FROM network_grants WHERE (?1 IS NULL OR agent_id = ?1) AND (?2 IS NULL OR domain = ?2)",
                params![o.agent, o.domain],
            )?;
        }
        Ok(())
    }

    /// Ajoute une action d'agent au journal d'audit (les secrets sont déjà
    /// masqués par l'appelant).
    pub fn audit(&self, e: &NewAudit) -> Result<()> {
        self.conn.execute(
            "INSERT INTO audit (at, agent_id, agent_name, kind, action, detail, outcome)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                now(),
                e.agent_id,
                e.agent_name,
                word(&e.kind),
                e.action,
                e.detail,
                e.outcome
            ],
        )?;
        Ok(())
    }

    /// Les entrées du journal d'audit qui passent le filtre, la plus récente
    /// d'abord.
    pub fn audit_entries(&self, f: &AuditFilter) -> Result<Vec<AuditEntry>> {
        let kind = f.kind.as_ref().map(word);
        let text = f.text.as_ref().map(|t| {
            let escaped = t
                .to_lowercase()
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            format!("%{escaped}%")
        });
        let mut stmt = self.conn.prepare(
            "SELECT seq, at, agent_id, agent_name, kind, action, detail, outcome FROM audit
             WHERE (?1 IS NULL OR agent_id = ?1)
               AND (?2 IS NULL OR kind = ?2)
               AND (?3 IS NULL OR lower(action) LIKE ?3 ESCAPE '\\'
                    OR lower(detail) LIKE ?3 ESCAPE '\\'
                    OR lower(outcome) LIKE ?3 ESCAPE '\\')
               AND (?4 IS NULL OR seq < ?4)
             ORDER BY seq DESC LIMIT ?5",
        )?;
        let rows = stmt.query_map(
            params![f.agent, kind, text, f.before, f.bounded_limit() as i64],
            |r| {
                Ok((
                    AuditEntry {
                        seq: r.get(0)?,
                        at: r.get(1)?,
                        agent_id: r.get(2)?,
                        agent_name: r.get(3)?,
                        kind: AuditKind::Tool,
                        action: r.get(5)?,
                        detail: r.get(6)?,
                        outcome: r.get(7)?,
                    },
                    r.get::<_, String>(4)?,
                ))
            },
        )?;
        let mut out = Vec::new();
        for row in rows {
            let (mut e, kind) = row?;
            e.kind = from_word(&kind)?;
            out.push(e);
        }
        Ok(out)
    }

    /// Enregistre un nouveau canal privé.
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
        Ok(())
    }

    /// Les canaux privés, du plus ancien au plus récent.
    pub fn channels(&self) -> Result<Vec<Channel>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name, members, created_by, at FROM channels ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, name, members, created_by, at) = row?;
            out.push(Channel {
                id,
                name,
                members: serde_json::from_str(&members)?,
                created_by,
                at,
            });
        }
        Ok(out)
    }

    /// Le canal désigné par son id, ou à défaut par son nom (casse ignorée).
    pub fn find_channel(&self, reference: &str) -> Result<Option<Channel>> {
        let reference = reference.trim();
        let channels = self.channels()?;
        let wanted = reference.to_lowercase();
        let position = channels.iter().position(|c| c.id == reference).or_else(|| {
            channels
                .iter()
                .position(|c| c.name.to_lowercase() == wanted)
        });
        Ok(position.map(|i| channels[i].clone()))
    }

    /// Le canal qui a exactement ces membres, quel que soit l'ordre.
    pub fn channel_with_members(&self, members: &[String]) -> Result<Option<Channel>> {
        let mut wanted = members.to_vec();
        wanted.sort();
        Ok(self.channels()?.into_iter().find(|c| {
            let mut have = c.members.clone();
            have.sort();
            have == wanted
        }))
    }

    /// `wanted` si aucun canal ne le porte déjà (casse ignorée, et « fil » est
    /// pris), sinon `wanted 2`, `wanted 3`…
    pub fn unique_channel_name(&self, wanted: &str) -> Result<String> {
        let mut taken: Vec<String> = self
            .channels()?
            .into_iter()
            .map(|c| c.name.to_lowercase())
            .collect();
        taken.push("fil".into());
        let is_free = |n: &str| !taken.contains(&n.to_lowercase());
        if is_free(wanted) {
            return Ok(wanted.to_string());
        }
        let name = (2..10_000)
            .map(|n| format!("{wanted} {n}"))
            .find(|n| is_free(n))
            .expect("il y a toujours un nom libre parmi tant de numéros");
        Ok(name)
    }

    /// Les `limit` derniers messages d'un canal, du plus ancien au plus récent.
    pub fn recent_messages_in(&self, channel: &str, limit: usize) -> Result<Vec<ChatMessage>> {
        let mut out = self.latest_messages(Some(channel), limit)?;
        out.reverse();
        Ok(out)
    }

    /// L'id du dernier message de cet auteur, tous canaux confondus.
    pub fn last_message_of(&self, author_id: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM messages WHERE author_id = ?1 ORDER BY rowid DESC LIMIT 1",
                [author_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Enregistre un nouveau message de la conversation.
    pub fn add_message(&self, m: &ChatMessage) -> Result<()> {
        self.conn.execute(
            "INSERT INTO messages
                 (id, channel, author_id, author_name, author_kind, text, thought, at, status, activities, context)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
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
                serde_json::to_string(&m.activities)?,
                serde_json::to_string(&m.context)?
            ],
        )?;
        self.garder_dictee(m)?;
        self.garder_images(m)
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
        self.noter_fin(&m.id, m.status)
    }

    /// Les `limit` derniers messages, du plus ancien au plus récent.
    pub fn recent_messages(&self, limit: usize) -> Result<Vec<ChatMessage>> {
        let mut out = self.latest_messages(None, limit)?;
        out.reverse();
        Ok(out)
    }

    /// Les messages les plus récents d'abord, ceux d'un seul canal si `channel`
    /// est donné.
    fn latest_messages(&self, channel: Option<&str>, limit: usize) -> Result<Vec<ChatMessage>> {
        let limit = limit as i64;
        match channel {
            Some(channel) => self.lire_messages(
                "WHERE channel = ?1 ORDER BY rowid DESC LIMIT ?2",
                params![channel, limit],
            ),
            None => self.lire_messages("ORDER BY rowid DESC LIMIT ?1", params![limit]),
        }
    }

    /// Les messages que choisit et range `suite` (la fin de la requête).
    pub(crate) fn lire_messages(
        &self,
        suite: &str,
        params: impl rusqlite::Params,
    ) -> Result<Vec<ChatMessage>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT id, channel, author_id, author_name, author_kind, text, thought, at, status, activities, context,
                    (SELECT images FROM message_images WHERE message_id = messages.id),
                    (SELECT brut FROM message_dictees WHERE message_id = messages.id)
             FROM messages {suite}"
        ))?;
        let rows: Vec<RawMessage> = stmt
            .query_map(params, raw_message)?
            .collect::<Result<_, _>>()?;
        let mut out = Vec::new();
        for (mut m, (kind, status, activities, context, images)) in rows {
            m.author_kind = from_word(&kind)?;
            m.status = from_word(&status)?;
            m.activities = serde_json::from_str(&activities)?;
            m.context = serde_json::from_str(&context)?;
            if let Some(images) = images {
                m.images = serde_json::from_str(&images)?;
            }
            out.push(m);
        }
        Ok(out)
    }

    /// Un message resté « streaming » (le moteur s'est arrêté pendant qu'il
    /// s'écrivait) ne se terminera jamais : on le passe en erreur.
    /// Renvoie le nombre de messages corrigés.
    pub fn fail_streaming_messages(&self) -> Result<usize> {
        let en_cours = word(&MessageStatus::Streaming);
        self.conn.execute(
            "INSERT OR IGNORE INTO message_fins (message_id, at)
             SELECT id, ?1 FROM messages WHERE status = ?2",
            params![now(), en_cours],
        )?;
        Ok(self.conn.execute(
            "UPDATE messages SET status = ?1 WHERE status = ?2",
            params![word(&MessageStatus::Error), en_cours],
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

    /// Une écriture qui continue la précédente (une frappe, un pas de
    /// glissement) : même acteur, même résumé, moins de [`SUITE`] après. Elle
    /// allonge la dernière entrée au lieu d'en ajouter une. Le document garde
    /// tout l'historique : l'entrée ne garde que la dernière mise à jour.
    pub fn append_suite(&self, actor: &Actor, summary: &str, update: &[u8]) -> Result<()> {
        let avant = (OffsetDateTime::now_utc() - SUITE)
            .format(&Rfc3339)
            .unwrap_or_default();
        let prolongees = self.conn.execute(
            "UPDATE journal SET at = ?1, size = size + ?2, update_bin = ?3
             WHERE seq = (SELECT MAX(seq) FROM journal)
               AND actor_id = ?4 AND summary = ?5 AND at > ?6",
            params![now(), update.len() as i64, update, actor.id, summary, avant],
        )?;
        if prolongees == 0 {
            self.append(actor, summary, update)?;
        }
        Ok(())
    }

    /// Les `limit` dernières entrées, de la plus récente à la plus ancienne.
    pub fn recent(&self, limit: usize) -> Result<Vec<JournalEntry>> {
        self.entrees_avant(i64::MAX, limit)
    }
}

/// Un message tel que la base le donne : les champs simples, puis ceux qui
/// restent à décoder (genre d'auteur, état, activités, contexte, images).
type RawMessage = (
    ChatMessage,
    (String, String, String, String, Option<String>),
);

fn raw_message(r: &rusqlite::Row) -> rusqlite::Result<RawMessage> {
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
            context: Vec::new(),
            images: Vec::new(),
            dictee: r.get(12)?,
        },
        (r.get(4)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?),
    ))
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

/// Au-delà, une écriture de même résumé ouvre une nouvelle entrée du journal.
const SUITE: time::Duration = time::Duration::minutes(5);

fn now() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_default()
}

/// Écrit dans un fichier temporaire puis renomme : jamais de fichier à moitié écrit.
/// Une seule écriture à la fois : deux pour un même fichier se prendraient le
/// temporaire, qui garde un nom fixe pour qu'un arrêt brutal n'en laisse qu'un.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    static ECRITURE: Mutex<()> = Mutex::new(());
    let _seul = ECRITURE.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_core::protocol::{ContextItem, ContextKind};
    use binome_core::schema::ROOT_CANVAS;

    #[test]
    fn a_project_is_created_whole_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let agent = ProjectAgent::new("opencode", HarnessPrefs::default());
        let p = store
            .create_project_avec(" P ", vec![agent.clone()], |d| {
                ops::create_note(d, ROOT_CANVAS, 0.0, 0.0, "posée").map(|_| ())
            })
            .unwrap();
        assert_eq!((p.name.as_str(), &p.agents), ("P", &vec![agent]));
        assert_eq!(
            store.dossier_connaissances(&p.id).unwrap(),
            dir.path().join(&p.id).join("connaissances")
        );
        assert_eq!(
            store.suivi_methodes(&p.id).unwrap(),
            dir.path().join(&p.id).join("methodes")
        );
        assert!(store.suivi_methodes("../ailleurs").is_err());
        let communes = dir.path().join("methodes");
        assert_eq!(
            store.methodes_communes(),
            (communes.join("fiches"), communes)
        );
        let doc = store.load_doc(&p.id).unwrap();
        let notes = ops::elements_of(&doc, ROOT_CANVAS);
        assert_eq!(ops::element_info(&doc, &notes[0]).unwrap().text, "posée");
        // Le journal retient que le moteur l'a posée.
        assert_eq!(
            store.journal(&p.id).unwrap().engine_peers().unwrap().len(),
            1
        );
        let refus = store.create_project_avec("R", Vec::new(), |_| {
            Err(binome_core::CoreError::Refus("non".into()))
        });
        assert_eq!(refus.unwrap_err().to_string(), "non");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_project_that_cannot_be_written_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let doc = LoroDoc::new();
        ops::init_project(&doc, "P").unwrap();
        // Un dossier à la place de l'instantané : l'écriture échoue.
        fs::create_dir_all(dir.path().join("p1").join(SNAPSHOT_FILE)).unwrap();
        assert!(store.ecrire_nouveau("p1", "P", Vec::new(), &doc).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn several_writers_of_one_file_never_trip_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let ici = dir.path().join("a.json");
        std::thread::scope(|s| {
            for n in 0..4u8 {
                let ici = &ici;
                s.spawn(move || {
                    for _ in 0..500 {
                        write_atomic(ici, &[n; 64]).unwrap();
                    }
                });
            }
        });
        let ecrit = fs::read(&ici).unwrap();
        assert!(ecrit.len() == 64 && ecrit.iter().all(|o| *o == ecrit[0]));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn saving_the_canvas_never_brings_old_settings_back() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let id = store.create_project("P").unwrap().id;
        let fini = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                let autre = store.clone();
                let doc = autre.load_doc(&id).unwrap();
                while !fini.load(std::sync::atomic::Ordering::Relaxed) {
                    autre.save_snapshot(&id, &doc).unwrap();
                }
            });
            let perdu = (0..300).find(|i| {
                let nom = format!("Agent {i}");
                let agent = serde_json::json!({ "id": "a", "name": nom, "harness": "x" });
                let agent = serde_json::from_value(agent).unwrap();
                let ecrit = store.update_project(&id, |p| p.agents = vec![agent]);
                std::thread::sleep(std::time::Duration::from_micros(200));
                ecrit.is_err() || store.project(&id).unwrap().agents[0].name != nom
            });
            fini.store(true, std::sync::atomic::Ordering::Relaxed);
            assert_eq!(perdu, None);
        });
    }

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
    fn the_journal_extends_the_last_entry_while_someone_types() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.create_project("j").unwrap();
        let j = store.journal(&p.id).unwrap();
        let acteur = |id: &str| Actor {
            id: id.into(),
            name: id.into(),
            kind: binome_core::ActorKind::Human,
        };
        let lignes = || -> Vec<(String, String, i64)> {
            let l = j.recent(10).unwrap().into_iter();
            l.map(|e| (e.actor_id, e.summary, e.size)).collect()
        };
        let creation = lignes();
        let suite = |qui: &str, quoi: &str| j.append_suite(&acteur(qui), quoi, b"abc").unwrap();
        for _ in 0..3 {
            suite("h1", "édition");
        }
        assert_eq!(lignes()[0], ("h1".into(), "édition".into(), 9));
        assert_eq!(lignes().len(), creation.len() + 1);
        // Un autre acteur ou un autre geste coupe la suite.
        suite("h2", "édition");
        suite("h1", "édition");
        suite("h1", "déplacement");
        assert_eq!(lignes().len(), creation.len() + 4);
        assert_eq!(lignes()[0], ("h1".into(), "déplacement".into(), 3));
        // Une pause de plus de cinq minutes aussi.
        let vieillir = |minutes: i64| {
            let at = OffsetDateTime::now_utc() - time::Duration::minutes(minutes);
            let at = at.format(&Rfc3339).unwrap();
            j.conn
                .execute(
                    "UPDATE journal SET at = ?1 WHERE summary = 'déplacement'",
                    [at],
                )
                .unwrap();
        };
        vieillir(4);
        suite("h1", "déplacement");
        assert_eq!(lignes()[0].2, 6);
        vieillir(6);
        suite("h1", "déplacement");
        assert_eq!(lignes()[0].2, 3);
        assert_eq!(lignes().len(), creation.len() + 5);
    }

    pub(crate) fn chat_message(id: &str, text: &str) -> ChatMessage {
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
            context: Vec::new(),
            images: vec![],
            dictee: None,
        }
    }

    fn channel(id: &str, name: &str, members: &[&str]) -> Channel {
        Channel {
            id: id.into(),
            name: name.into(),
            members: members.iter().map(|m| m.to_string()).collect(),
            created_by: "Maître".into(),
            at: "2026-01-02T03:04:05Z".into(),
        }
    }

    pub(crate) fn journal_of(dir: &Path) -> (Store, String, Journal) {
        let store = Store::open(dir).unwrap();
        let p = store.create_project("m").unwrap();
        let j = store.journal(&p.id).unwrap();
        (store, p.id, j)
    }

    #[test]
    fn un_message_dicte_garde_sa_transcription_exacte() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let info = store.create_project("Voix").unwrap();
        let j = store.journal(&info.id).unwrap();
        assert_eq!(j.dictee(None).unwrap(), None);
        for (id, brut) in [
            ("m1", Some("euh un")),
            ("m2", Some("euh deux")),
            ("m3", None),
        ] {
            let mut m = chat_message(id, "condensé");
            m.dictee = brut.map(String::from);
            j.add_message(&m).unwrap();
        }
        let lus: Vec<_> = j.recent_messages(10).unwrap();
        let bruts: Vec<_> = lus.iter().map(|m| m.dictee.as_deref()).collect();
        assert_eq!(bruts, [Some("euh un"), Some("euh deux"), None]);
        let dictee = |id| j.dictee(id).unwrap().map(|(id, _, b)| (id, b));
        assert_eq!(dictee(None), Some(("m2".into(), "euh deux".into())));
        assert_eq!(dictee(Some("m1")), Some(("m1".into(), "euh un".into())));
        assert_eq!(dictee(Some("m3")), None);
        assert_eq!(j.dictee(None).unwrap().unwrap().1, lus[1].channel);
    }

    #[test]
    fn messages_keep_their_context() {
        let dir = tempfile::tempdir().unwrap();
        let (store, id, j) = journal_of(dir.path());
        let mut m = chat_message("m1", "avec contexte");
        m.context = vec![
            ContextItem {
                id: "n1".into(),
                kind: ContextKind::Note,
                title: "Idée".into(),
                text: "Un texte".into(),
            },
            ContextItem {
                id: "c1".into(),
                kind: ContextKind::Canvas,
                title: "Canevas".into(),
                text: "…".into(),
            },
        ];
        j.add_message(&m).unwrap();
        j.add_message(&chat_message("m2", "sans")).unwrap();
        let back = store.journal(&id).unwrap().recent_messages(10).unwrap();
        assert_eq!(back[0], m);
        assert!(back[1].context.is_empty());
    }

    #[test]
    fn channels_are_stored_and_listed_in_order_of_creation() {
        let dir = tempfile::tempdir().unwrap();
        let (store, id, j) = journal_of(dir.path());
        assert!(j.channels().unwrap().is_empty());
        let a = channel("c1", "Critique · Rédacteur", &["a2", "a3"]);
        let b = channel("c2", "Revue", &["a1", "a2", "a3"]);
        j.add_channel(&a).unwrap();
        j.add_channel(&b).unwrap();
        assert_eq!(j.channels().unwrap(), [a.clone(), b.clone()]);
        // Elles survivent à une réouverture du journal.
        assert_eq!(store.journal(&id).unwrap().channels().unwrap(), [a, b]);
        // Un identifiant ne sert qu'une fois.
        assert!(j.add_channel(&channel("c1", "Autre", &["a1"])).is_err());
    }

    #[test]
    fn a_channel_is_found_by_id_or_by_name_ignoring_case() {
        let dir = tempfile::tempdir().unwrap();
        let (_, _, j) = journal_of(dir.path());
        let eric = channel("c1", "Éric · Zoé", &["a1", "a2"]);
        let revue = channel("c2", "Revue", &["a1", "a2", "a3"]);
        j.add_channel(&eric).unwrap();
        j.add_channel(&revue).unwrap();
        assert_eq!(j.find_channel("c2").unwrap(), Some(revue.clone()));
        assert_eq!(j.find_channel("REVUE").unwrap(), Some(revue.clone()));
        assert_eq!(j.find_channel("  revue ").unwrap(), Some(revue));
        assert_eq!(j.find_channel("éric · zoé").unwrap(), Some(eric.clone()));
        assert_eq!(j.find_channel("ÉRIC · ZOÉ").unwrap(), Some(eric));
        assert_eq!(j.find_channel("inconnu").unwrap(), None);
        assert_eq!(j.find_channel("").unwrap(), None);
        // Un id l'emporte sur un nom identique.
        j.add_channel(&channel("c3", "c1", &["a1"])).unwrap();
        assert_eq!(j.find_channel("c1").unwrap().unwrap().name, "Éric · Zoé");
    }

    #[test]
    fn a_channel_is_found_by_its_exact_members_whatever_the_order() {
        let dir = tempfile::tempdir().unwrap();
        let (_, _, j) = journal_of(dir.path());
        let duo = channel("c1", "Duo", &["a1", "a2"]);
        let trio = channel("c2", "Trio", &["a1", "a2", "a3"]);
        j.add_channel(&duo).unwrap();
        j.add_channel(&trio).unwrap();
        let ids = |m: &[&str]| m.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            j.channel_with_members(&ids(&["a1", "a2"])).unwrap(),
            Some(duo.clone())
        );
        assert_eq!(
            j.channel_with_members(&ids(&["a2", "a1"])).unwrap(),
            Some(duo)
        );
        assert_eq!(
            j.channel_with_members(&ids(&["a3", "a1", "a2"])).unwrap(),
            Some(trio)
        );
        assert_eq!(j.channel_with_members(&ids(&["a1"])).unwrap(), None);
        assert_eq!(j.channel_with_members(&ids(&["a1", "a4"])).unwrap(), None);
        assert_eq!(j.channel_with_members(&[]).unwrap(), None);
    }

    #[test]
    fn channel_names_are_made_unique_and_never_take_the_main_channel_name() {
        let dir = tempfile::tempdir().unwrap();
        let (_, _, j) = journal_of(dir.path());
        assert_eq!(j.unique_channel_name("Revue").unwrap(), "Revue");
        j.add_channel(&channel("c1", "Revue", &["a1"])).unwrap();
        assert_eq!(j.unique_channel_name("revue").unwrap(), "revue 2");
        j.add_channel(&channel("c2", "revue 2", &["a2"])).unwrap();
        assert_eq!(j.unique_channel_name("REVUE").unwrap(), "REVUE 3");
        assert_eq!(j.unique_channel_name("Autre").unwrap(), "Autre");
        assert_eq!(j.unique_channel_name("fil").unwrap(), "fil 2");
        assert_eq!(j.unique_channel_name("FIL").unwrap(), "FIL 2");
    }

    #[test]
    fn the_messages_of_one_channel_are_read_apart() {
        let dir = tempfile::tempdir().unwrap();
        let (_, _, j) = journal_of(dir.path());
        for (id, channel) in [
            ("m1", "fil"),
            ("m2", "c1"),
            ("m3", "fil"),
            ("m4", "c1"),
            ("m5", "c1"),
        ] {
            let mut m = chat_message(id, id);
            m.channel = channel.into();
            j.add_message(&m).unwrap();
        }
        let ids = |channel: &str, limit| {
            j.recent_messages_in(channel, limit)
                .unwrap()
                .into_iter()
                .map(|m| m.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("c1", 10), ["m2", "m4", "m5"]);
        assert_eq!(ids("c1", 2), ["m4", "m5"]);
        assert_eq!(ids("fil", 10), ["m1", "m3"]);
        assert!(ids("absent", 10).is_empty());
    }

    #[test]
    fn the_last_message_of_an_author_is_found_in_any_channel() {
        let dir = tempfile::tempdir().unwrap();
        let (_, _, j) = journal_of(dir.path());
        for (id, auteur, canal) in [("m1", "a1", "fil"), ("m2", "a1", "c1"), ("m3", "a2", "fil")] {
            let mut m = chat_message(id, id);
            m.author_id = auteur.into();
            m.channel = canal.into();
            j.add_message(&m).unwrap();
        }
        assert_eq!(j.last_message_of("a1").unwrap().as_deref(), Some("m2"));
        assert_eq!(j.last_message_of("a2").unwrap().as_deref(), Some("m3"));
        assert_eq!(j.last_message_of("a3").unwrap(), None);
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
        first.activities = vec![binome_core::protocol::Activity::tool(
            "t",
            "Outil",
            binome_core::protocol::ToolStatus::Pending,
        )];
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
            theme: Theme::Encre,
            accent: Some("#ff6b4a".into()),
            default_harness: Some("opencode".into()),
            containers: ContainerPref::Docker,
            ..Default::default()
        };
        s.harnesses.insert(
            "opencode".into(),
            HarnessPrefs {
                enabled: true,
                model: Some("qwen".into()),
                effort: Some("high".into()),
                ..Default::default()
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
    fn a_project_saved_before_the_inheritance_is_read_as_is() {
        let old = r#"{"id":"p1","name":"Ancien","createdAt":"t","updatedAt":"t",
            "agents":[{"id":"a1","name":"A","harness":"opencode"}],"writeMode":"suggestion"}"#;
        let info: ProjectInfo = serde_json::from_str(old).unwrap();
        assert_eq!(info.overrides.write_mode, Some(WriteMode::Suggestion));
        assert_eq!(info.agents[0].overrides, Overrides::default());
        assert!(!info.archived);
        // Et il se réécrit à la même place, sans champ vide.
        let json = serde_json::to_value(&info).unwrap();
        assert_eq!(json["writeMode"], "suggestion");
        assert!(json.get("overrides").is_none() && json.get("archived").is_none());
        assert!(json["agents"][0].get("approvals").is_none());
        let mut agent = info.agents[0].clone();
        agent.overrides.cpus = Some(Limit::Fixed(2));
        assert_eq!(serde_json::to_value(&agent).unwrap()["cpus"], 2);
    }

    #[test]
    fn an_approval_is_remembered_per_agent_and_kind() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.create_project("a").unwrap();
        let j = store.journal(&p.id).unwrap();
        assert!(!j.is_approved("a1", ApprovalKind::Delete).unwrap());
        j.remember_approval("a1", ApprovalKind::Delete).unwrap();
        // Deux fois ne gêne pas.
        j.remember_approval("a1", ApprovalKind::Delete).unwrap();
        assert!(j.is_approved("a1", ApprovalKind::Delete).unwrap());
        assert!(!j.is_approved("a2", ApprovalKind::Delete).unwrap());
        assert!(!j.is_approved("a1", ApprovalKind::Permission).unwrap());
        // Gardé dans le journal du projet.
        let again = store.journal(&p.id).unwrap();
        assert!(again.is_approved("a1", ApprovalKind::Delete).unwrap());
    }

    #[test]
    fn engine_peers_and_notification_points_are_kept_in_the_journal() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.create_project("a").unwrap();
        let j = store.journal(&p.id).unwrap();
        // Le moteur a créé le projet.
        let mut attendus = j.engine_peers().unwrap();
        assert_eq!(attendus.len(), 1);
        j.add_engine_peer(7).unwrap();
        j.add_engine_peer(7).unwrap();
        // Un identifiant de pair Loro occupe les 64 bits.
        j.add_engine_peer(u64::MAX).unwrap();
        let peers = store.journal(&p.id).unwrap().engine_peers().unwrap();
        attendus.extend([7, u64::MAX]);
        assert_eq!(peers, attendus);

        assert_eq!(j.notify_point("agent:a1").unwrap(), None);
        j.set_notify_point("agent:a1", &[1, 2]).unwrap();
        j.set_notify_point("agent:a1", &[3]).unwrap();
        j.set_notify_point("observation:o1", &[]).unwrap();
        let again = store.journal(&p.id).unwrap();
        assert_eq!(again.notify_point("agent:a1").unwrap(), Some(vec![3]));
        assert_eq!(again.notify_point("observation:o1").unwrap(), Some(vec![]));
        again.forget_notify_point("agent:a1").unwrap();
        assert_eq!(again.notify_point("agent:a1").unwrap(), None);
    }

    #[test]
    fn a_network_grant_is_remembered_per_agent_and_domain() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.create_project("a").unwrap();
        let j = store.journal(&p.id).unwrap();
        assert!(!j.is_domain_granted("a1", "exemple.fr").unwrap());
        j.grant_domain("a1", "exemple.fr").unwrap();
        j.grant_domain("a1", "exemple.fr").unwrap();
        assert!(j.is_domain_granted("a1", "exemple.fr").unwrap());
        assert!(!j.is_domain_granted("a1", "autre.fr").unwrap());
        assert!(!j.is_domain_granted("a2", "exemple.fr").unwrap());
        // Une catégorie d'approbation n'est pas un domaine.
        assert!(!j.is_approved("a1", ApprovalKind::Network).unwrap());
        let again = store.journal(&p.id).unwrap();
        assert!(again.is_domain_granted("a1", "exemple.fr").unwrap());
    }

    fn entry(agent: &str, kind: AuditKind, action: &str, outcome: &str) -> NewAudit {
        NewAudit {
            agent_id: agent.into(),
            agent_name: format!("Agent {agent}"),
            kind,
            action: action.into(),
            detail: format!("détail de {action}"),
            outcome: outcome.into(),
        }
    }

    #[test]
    fn the_audit_log_is_kept_and_read_back_filtered_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.create_project("a").unwrap();
        let j = store.journal(&p.id).unwrap();
        assert!(j.audit_entries(&AuditFilter::default()).unwrap().is_empty());
        j.audit(&entry("a1", AuditKind::Tool, "ecrire", "ok"))
            .unwrap();
        j.audit(&entry("a2", AuditKind::Network, "Exemple.fr:443", "refusé"))
            .unwrap();
        j.audit(&entry("a1", AuditKind::Approval, "Suppression", "accordée"))
            .unwrap();
        j.audit(&entry("a1", AuditKind::Command, "ls", "terminé"))
            .unwrap();
        j.audit(&entry("a1", AuditKind::File, "src/a.rs", "lu"))
            .unwrap();

        let all = j.audit_entries(&AuditFilter::default()).unwrap();
        assert_eq!(all.len(), 5);
        assert_eq!(all[0].action, "src/a.rs");
        assert_eq!(all[4].action, "ecrire");
        assert!(all[0].seq > all[1].seq);
        assert_eq!(all[4].agent_name, "Agent a1");
        assert_eq!(all[4].detail, "détail de ecrire");
        assert_eq!(all[4].outcome, "ok");
        assert_eq!(all[4].kind, AuditKind::Tool);
        assert!(!all[4].at.is_empty());

        let only = |f: AuditFilter| {
            j.audit_entries(&f)
                .unwrap()
                .into_iter()
                .map(|e| e.action)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            only(AuditFilter {
                agent: Some("a2".into()),
                ..Default::default()
            }),
            ["Exemple.fr:443"]
        );
        assert_eq!(
            only(AuditFilter {
                kind: Some(AuditKind::Approval),
                ..Default::default()
            }),
            ["Suppression"]
        );
        // Le texte se cherche dans l'action, le détail et le résultat, sans
        // tenir compte de la casse.
        assert_eq!(
            only(AuditFilter {
                text: Some("exemple".into()),
                ..Default::default()
            }),
            ["Exemple.fr:443"]
        );
        assert_eq!(
            only(AuditFilter {
                text: Some("ACCORD".into()),
                ..Default::default()
            }),
            ["Suppression"]
        );
        assert_eq!(
            only(AuditFilter {
                text: Some("de ls".into()),
                ..Default::default()
            }),
            ["ls"]
        );
        assert_eq!(
            only(AuditFilter {
                text: Some("100%".into()),
                ..Default::default()
            }),
            Vec::<String>::new()
        );
        assert_eq!(
            only(AuditFilter {
                agent: Some("a1".into()),
                limit: Some(2),
                ..Default::default()
            }),
            ["src/a.rs", "ls"]
        );
        let before = all[1].seq;
        assert_eq!(
            only(AuditFilter {
                before: Some(before),
                ..Default::default()
            }),
            ["Suppression", "Exemple.fr:443", "ecrire"]
        );
        assert_eq!(
            only(AuditFilter {
                agent: Some("a1".into()),
                kind: Some(AuditKind::Tool),
                text: Some("ecr".into()),
                before: Some(before),
                limit: Some(10),
            }),
            ["ecrire"]
        );
    }

    #[test]
    fn the_audit_limit_is_bounded() {
        assert_eq!(AuditFilter::default().bounded_limit(), 100);
        let f = |n| {
            AuditFilter {
                limit: Some(n),
                ..Default::default()
            }
            .bounded_limit()
        };
        assert_eq!(f(0), 1);
        assert_eq!(f(7), 7);
        assert_eq!(f(500), 500);
        assert_eq!(f(501), 500);
    }

    #[test]
    fn audit_kinds_have_their_json_names() {
        for (kind, text) in [
            (AuditKind::Tool, "tool"),
            (AuditKind::Command, "command"),
            (AuditKind::File, "file"),
            (AuditKind::Network, "network"),
            (AuditKind::Approval, "approval"),
        ] {
            assert_eq!(serde_json::to_value(kind).unwrap(), text);
        }
    }

    #[test]
    fn project_settings_survive_snapshots() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.create_project("p").unwrap();
        assert!(p.agents.is_empty());
        assert_eq!(p.overrides, Overrides::default());
        assert!(!p.archived, "un projet n'est pas archivé par défaut");
        assert_eq!(p.accent, None, "aucun accent propre par défaut");
        assert!(p.extra_folders.is_empty());
        assert_eq!(p.workdir, None, "espace-agents par défaut");
        let raw = std::fs::read_to_string(dir.path().join(&p.id).join("project.json")).unwrap();
        assert!(
            !raw.contains("extraFolders")
                && !raw.contains("mcpServers")
                && !raw.contains("workdir"),
            "{raw}"
        );
        let agents = vec![ProjectAgent {
            id: "a1".into(),
            name: "Rédacteur".into(),
            harness: "opencode".into(),
            model: Some("qwen".into()),
            effort: None,
            machine: None,
            role: None,
            duplicable: true,
            spawned_by: None,
            based_on: None,
            folders: Some(vec!["Docs".into()]),
            mcp: Some(vec!["cao".into()]),
            overrides: Default::default(),
        }];
        let updated = store
            .update_project(&p.id, |info| {
                info.agents = agents.clone();
                info.overrides.write_mode = Some(WriteMode::Suggestion);
                info.archived = true;
                info.accent = Some("#4a9eff".into());
                info.extra_folders = vec![ExtraFolder {
                    path: "/d".into(),
                    name: "D".into(),
                    write: false,
                }];
                info.workdir = Some("/travail".into());
                info.mcp_servers = vec![
                    serde_json::from_value(serde_json::json!({
                        "name": "cao", "kind": "command", "command": "uvx"
                    }))
                    .unwrap(),
                ];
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
        assert_eq!(again.overrides.write_mode, Some(WriteMode::Suggestion));
        assert!(again.archived);
        assert_eq!(again.accent.as_deref(), Some("#4a9eff"));
        assert_eq!(again.extra_folders[0].name, "D");
        assert_eq!(again.workdir.as_deref(), Some("/travail"));
        assert_eq!(again.mcp_servers[0].name, "cao");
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
        let purger = || store.purge_trash(time::Duration::days(30), |_| Ok(()));
        assert_eq!(purger().unwrap(), 0);
        let old = (OffsetDateTime::now_utc() - time::Duration::days(31))
            .format(&Rfc3339)
            .unwrap();
        std::fs::write(trashed.join("supprime-le.txt"), old).unwrap();
        assert_eq!(purger().unwrap(), 1);
        assert!(!trashed.exists());
        assert_eq!(store.list_projects().unwrap(), vec![keep]);
    }

    #[test]
    fn one_project_of_the_trash_is_erased_on_request() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        assert_eq!(store.corbeille(), []);
        let mettre = |nom: &str, quand: &str| {
            let p = store.create_project(nom).unwrap();
            store
                .update_project(&p.id, |p| {
                    p.secrets = vec![coffre::SecretRef {
                        name: "CLE".into(),
                        agents: None,
                    }]
                })
                .unwrap();
            store.trash_project(&p.id).unwrap();
            let chemin = dir.path().join(TRASH_DIR).join(&p.id);
            fs::write(chemin.join(DELETED_AT_FILE), format!("{quand}\n")).unwrap();
            p.id
        };
        let vieux = mettre("Vieux", "2026-01-01T00:00:00Z");
        let neuf = mettre("Neuf", "2026-02-01T00:00:00Z");
        // Un fichier perdu là n'est pas un projet ; un index illisible, si.
        fs::write(dir.path().join(TRASH_DIR).join("note.txt"), "x").unwrap();
        fs::create_dir(dir.path().join(TRASH_DIR).join("casse")).unwrap();
        let vus: Vec<_> = store
            .corbeille()
            .into_iter()
            .map(|j| (j.dossier, j.nom, j.quand))
            .collect();
        let ligne = |id: &str, nom: &str, q: &str| (id.into(), Some(nom.into()), q.into());
        assert_eq!(
            vus,
            [
                ligne(&neuf, "Neuf", "2026-02-01T00:00:00Z"),
                ligne(&vieux, "Vieux", "2026-01-01T00:00:00Z"),
                ("casse".into(), None, String::new()),
            ]
        );
        // Le trousseau refuse : le projet reste, et l'erreur se dit.
        assert_eq!(
            store.jeter(&vieux, |_| Err("fermé".into())),
            Err("fermé".into())
        );
        assert_eq!(store.corbeille().len(), 3);
        let cles = std::cell::RefCell::new(Vec::new());
        let garder = |c: &[String]| {
            cles.borrow_mut().extend_from_slice(c);
            Ok(())
        };
        store.jeter(&vieux, garder).unwrap();
        assert_eq!(*cles.borrow(), [format!("projet/{vieux}/CLE")]);
        assert!(!dir.path().join(TRASH_DIR).join(&vieux).exists());
        assert!(dir.path().join(TRASH_DIR).join(&neuf).exists());
        // Un nom qui n'est pas dans la liste ne mène nulle part.
        for faux in ["..", &vieux, "note.txt", ""] {
            assert!(
                store
                    .jeter(faux, |_| Ok(()))
                    .unwrap_err()
                    .contains("corbeille")
            );
        }
        assert!(dir.path().join(TRASH_DIR).join("note.txt").exists());
    }

    #[test]
    fn a_purged_project_gives_the_secrets_no_other_copy_declares() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let declarer = |id: &str, noms: &[&str]| {
            store
                .update_project(id, |p| {
                    p.secrets = noms
                        .iter()
                        .map(|n| coffre::SecretRef {
                            name: n.to_string(),
                            agents: None,
                        })
                        .collect()
                })
                .unwrap();
        };
        let autre = store.create_project("autre").unwrap();
        declarer(&autre.id, &["A"]);
        let p = store.create_project("jeter").unwrap();
        let vivant = dir.path().join(&p.id);
        let garde = dir.path().join("garde");
        let copier = |de: &Path, vers: &Path| {
            fs::create_dir_all(vers).unwrap();
            fs::copy(de.join(INDEX_FILE), vers.join(INDEX_FILE)).unwrap();
        };
        declarer(&p.id, &["B"]);
        copier(&vivant, &garde);
        declarer(&p.id, &["A", "B"]);
        store.trash_project(&p.id).unwrap();
        // Restauré d'une sauvegarde qui déclare B, puis supprimé encore.
        copier(&garde, &vivant);
        let vus = std::cell::RefCell::new(Vec::new());
        let purger = |reponse: std::result::Result<(), String>| {
            vus.borrow_mut().clear();
            let n = store.purge_trash(time::Duration::ZERO, |cles| {
                vus.borrow_mut().extend_from_slice(cles);
                reponse.clone()
            });
            (n.unwrap(), vus.borrow().clone())
        };
        let cle = |nom: &str| format!("projet/{}/{nom}", p.id);
        // Le trousseau ne répond pas : le projet attend.
        assert_eq!(purger(Err("fermé".into())), (0, vec![cle("A")]));
        store.trash_project(&p.id).unwrap();
        let copies = || fs::read_dir(dir.path().join(TRASH_DIR)).unwrap().count();
        assert_eq!(copies(), 2);
        let recent = fs::read_dir(dir.path().join(TRASH_DIR))
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|d| d.file_name().unwrap() != p.id.as_str())
            .unwrap();
        fs::write(recent.join(DELETED_AT_FILE), "2999-01-01T00:00:00Z").unwrap();
        assert_eq!(purger(Ok(())), (1, vec![cle("A")]), "B sert encore");
        fs::write(recent.join(DELETED_AT_FILE), "2020-01-01T00:00:00Z").unwrap();
        assert_eq!(purger(Ok(())), (1, vec![cle("B")]));
        assert_eq!(copies(), 0);
        // Un index illisible n'empêche pas d'effacer.
        let casse = dir.path().join(TRASH_DIR).join("casse");
        fs::create_dir_all(&casse).unwrap();
        fs::write(casse.join(DELETED_AT_FILE), "2020-01-01T00:00:00Z").unwrap();
        assert_eq!(purger(Ok(())), (1, vec![]));
    }

    #[test]
    fn remembered_approvals_are_listed_and_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let p = store.create_project("p").unwrap();
        let j = store.journal(&p.id).unwrap();
        assert_eq!(j.accords().unwrap(), []);
        let remplir = || {
            j.remember_approval("a1", ApprovalKind::Permission).unwrap();
            j.remember_approval("a1", ApprovalKind::Delete).unwrap();
            j.remember_approval("a2", ApprovalKind::Delete).unwrap();
            j.grant_domain("a1", "exemple.fr").unwrap();
            j.grant_domain("a1", "autre.fr").unwrap();
        };
        remplir();
        let lus = |j: &Journal| -> Vec<(String, ApprovalKind, Option<String>)> {
            let mut v: Vec<_> = j
                .accords()
                .unwrap()
                .into_iter()
                .map(|a| (a.agent_id, a.kind, a.domain))
                .collect();
            v.sort_by_key(|a| format!("{a:?}"));
            v
        };
        assert_eq!(lus(&j).len(), 5);
        assert!(j.accords().unwrap().iter().all(|a| a.at.contains('T')));

        let un = |agent: &str, kind, domain: Option<&str>| Oubli {
            agent: Some(agent.into()),
            kind: Some(kind),
            domain: domain.map(String::from),
        };
        // Un accord, pas celui de l'autre agent ni les autres.
        j.oublier_accords(&un("a1", ApprovalKind::Delete, None))
            .unwrap();
        assert!(!j.is_approved("a1", ApprovalKind::Delete).unwrap());
        assert!(j.is_approved("a2", ApprovalKind::Delete).unwrap());
        assert!(j.is_approved("a1", ApprovalKind::Permission).unwrap());
        assert_eq!(lus(&j).len(), 4);
        // Un seul domaine.
        j.oublier_accords(&un("a1", ApprovalKind::Network, Some("autre.fr")))
            .unwrap();
        assert!(j.is_domain_granted("a1", "exemple.fr").unwrap());
        assert!(!j.is_domain_granted("a1", "autre.fr").unwrap());
        // Tout un agent, puis tout.
        j.oublier_accords(&Oubli {
            agent: Some("a1".into()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(lus(&j), [("a2".into(), ApprovalKind::Delete, None)]);
        remplir();
        j.oublier_accords(&Oubli::default()).unwrap();
        assert_eq!(j.accords().unwrap(), []);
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
