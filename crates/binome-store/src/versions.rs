//! Les versions des fichiers d'un projet (voir `docs/code.md`, § 2) : l'avant
//! et l'après de chaque fichier changé, sans Git et hors du dossier de
//! travail.
//!
//! ```text
//! <projet>/versions/
//!   versions.sqlite  ce que Binome a mesuré, les versions, les propositions
//!   objets/ab/cd…    un contenu compressé, rangé par son empreinte SHA-256
//! ```
//!
//! Ce module range ; il ne lit jamais les fichiers du projet (le moteur les
//! mesure, `binome_server::code`).

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use binome_langue::tr;
use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{Result, Store, StoreError, write_atomic};

/// Le dossier des versions, dans celui du projet.
pub const DOSSIER: &str = "versions";
/// Les copies de travail des agents, à côté (docs/copies.md).
pub const COPIES: &str = "copies";
const BASE: &str = "versions.sqlite";
const OBJETS: &str = "objets";
/// Un contenu rangé fait au plus 5 Mio (`binome_server::code` n'en garde pas
/// de plus gros) : au-delà, l'objet est abîmé.
pub const MAX_OBJET: u64 = 5 * 1024 * 1024;
/// Au plus autant de versions rendues d'un coup.
pub const MAX_VERSIONS: usize = 200;
/// Les changements de l'humain retenus pour les agents.
const MAX_NOTES: i64 = 5000;
/// Les propositions déjà répondues qu'on garde.
const MAX_REPONDUES: i64 = 200;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS racines (
    prefixe TEXT PRIMARY KEY,
    chemin  TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS connus (
    chemin    TEXT PRIMARY KEY,
    taille    INTEGER NOT NULL,
    date      INTEGER NOT NULL,
    empreinte TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS connus_empreinte ON connus (empreinte);
CREATE TABLE IF NOT EXISTS objets (
    empreinte TEXT PRIMARY KEY,
    taille    INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS versions (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    quand   TEXT NOT NULL,
    sorte   TEXT NOT NULL,
    auteur  TEXT,
    nom     TEXT NOT NULL,
    message TEXT,
    titre   TEXT NOT NULL,
    travail TEXT NOT NULL,
    simple  INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS changements (
    version INTEGER NOT NULL,
    chemin  TEXT NOT NULL,
    avant   TEXT,
    apres   TEXT,
    plus    INTEGER NOT NULL,
    moins   INTEGER NOT NULL,
    PRIMARY KEY (version, chemin)
);
CREATE INDEX IF NOT EXISTS changements_chemin ON changements (chemin, version);
CREATE INDEX IF NOT EXISTS changements_avant ON changements (avant);
CREATE INDEX IF NOT EXISTS changements_apres ON changements (apres);
CREATE TABLE IF NOT EXISTS notes (
    id     INTEGER PRIMARY KEY AUTOINCREMENT,
    chemin TEXT NOT NULL,
    genre  TEXT NOT NULL,
    dehors INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS vus (
    agent     TEXT PRIMARY KEY,
    precedent INTEGER NOT NULL,
    courant   INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS propositions (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    chemin      TEXT NOT NULL,
    commentaire TEXT NOT NULL,
    agent       TEXT NOT NULL,
    nom         TEXT NOT NULL,
    etat        TEXT NOT NULL,
    reponse     TEXT,
    quand       TEXT NOT NULL,
    plus        INTEGER NOT NULL,
    moins       INTEGER NOT NULL,
    base        TEXT,
    texte       TEXT NOT NULL
);
";

/// Qui a fait une version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sorte {
    Agent,
    Humain,
    /// Un changement que Binome a trouvé sur le disque, hors d'un tour.
    Dehors,
}

impl Sorte {
    fn mot(self) -> &'static str {
        match self {
            Sorte::Agent => "agent",
            Sorte::Humain => "humain",
            Sorte::Dehors => "dehors",
        }
    }

    fn lire(mot: &str) -> Sorte {
        match mot {
            "agent" => Sorte::Agent,
            "humain" => Sorte::Humain,
            _ => Sorte::Dehors,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Auteur {
    pub sorte: Sorte,
    /// L'id de l'agent ; `None` pour l'humain, le dehors et plusieurs agents.
    pub id: Option<String>,
    pub nom: String,
}

impl Auteur {
    pub fn agent(id: &str, nom: &str) -> Auteur {
        Auteur {
            sorte: Sorte::Agent,
            id: Some(id.into()),
            nom: nom.into(),
        }
    }

    pub fn plusieurs_agents() -> Auteur {
        Auteur {
            sorte: Sorte::Agent,
            id: None,
            nom: tr!("Plusieurs agents").into(),
        }
    }

    pub fn humain(nom: &str) -> Auteur {
        Auteur {
            sorte: Sorte::Humain,
            id: None,
            nom: nom.into(),
        }
    }

    pub fn dehors() -> Auteur {
        Auteur {
            sorte: Sorte::Dehors,
            id: None,
            nom: tr!("Hors de Binome").into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Genre {
    Cree,
    Modifie,
    Supprime,
}

impl Genre {
    pub fn mot(self) -> &'static str {
        match self {
            Genre::Cree => "cree",
            Genre::Modifie => "modifie",
            Genre::Supprime => "supprime",
        }
    }

    fn lire(mot: &str) -> Genre {
        match mot {
            "cree" => Genre::Cree,
            "supprime" => Genre::Supprime,
            _ => Genre::Modifie,
        }
    }
}

/// Un fichier changé : l'empreinte de son contenu avant et après (`None` : il
/// n'existait pas, ou plus).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trace {
    pub chemin: String,
    pub avant: Option<String>,
    pub apres: Option<String>,
    pub plus: u32,
    pub moins: u32,
}

impl Trace {
    pub fn genre(&self) -> Genre {
        match (&self.avant, &self.apres) {
            (None, _) => Genre::Cree,
            (_, None) => Genre::Supprime,
            _ => Genre::Modifie,
        }
    }
}

/// Un fichier changé, tel que l'interface le montre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Changement {
    pub chemin: String,
    pub genre: Genre,
    pub plus: u32,
    pub moins: u32,
    /// L'avant et l'après sont gardés : la différence se montre et s'annule.
    pub garde: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Version {
    pub id: i64,
    pub quand: String,
    pub auteur: Auteur,
    /// Le message de l'agent dont c'est le tour.
    pub message: Option<String>,
    pub titre: String,
    pub fichiers: Vec<Changement>,
}

/// Une version à ranger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nouvelle<'a> {
    pub quand: &'a str,
    pub auteur: &'a Auteur,
    pub message: Option<&'a str>,
    pub titre: &'a str,
    /// Le dossier de travail d'où elle vient.
    pub travail: &'a str,
    /// Un simple enregistrement : le suivant peut le rejoindre.
    pub simple: bool,
    pub traces: &'a [Trace],
}

/// Ce que Binome sait d'un fichier depuis la dernière mesure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connu {
    pub taille: u64,
    /// La date de changement, en nanosecondes ; 0 : à relire la prochaine fois.
    pub date: i64,
    pub empreinte: String,
}

/// Un fichier que l'humain a changé (`dehors` : trouvé changé sur le disque).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub chemin: String,
    pub genre: Genre,
    pub dehors: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EtatProposition {
    Attente,
    Appliquee,
    Refusee,
    Retiree,
}

impl EtatProposition {
    fn mot(self) -> &'static str {
        match self {
            EtatProposition::Attente => "attente",
            EtatProposition::Appliquee => "appliquee",
            EtatProposition::Refusee => "refusee",
            EtatProposition::Retiree => "retiree",
        }
    }

    fn lire(mot: &str) -> EtatProposition {
        match mot {
            "attente" => EtatProposition::Attente,
            "appliquee" => EtatProposition::Appliquee,
            "refusee" => EtatProposition::Refusee,
            _ => EtatProposition::Retiree,
        }
    }
}

/// Un changement que l'humain propose à un agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Proposition {
    pub id: i64,
    pub chemin: String,
    pub commentaire: String,
    /// L'id de l'agent.
    pub agent: String,
    pub etat: EtatProposition,
    pub reponse: Option<String>,
    pub quand: String,
    pub plus: u32,
    pub moins: u32,
    /// Le nom de l'humain qui propose.
    #[serde(skip)]
    pub nom: String,
    /// Le texte d'où part l'humain (`None` : un fichier à créer) et le sien ;
    /// effacés une fois la proposition répondue.
    #[serde(skip)]
    pub base: Option<String>,
    #[serde(skip)]
    pub texte: String,
}

/// L'empreinte SHA-256 d'un contenu, en hexadécimal.
pub fn empreinte(octets: &[u8]) -> String {
    Sha256::digest(octets)
        .iter()
        .map(|o| format!("{o:02x}"))
        .collect()
}

/// Les versions d'un projet, ouvertes.
pub struct Historique {
    conn: Connection,
    objets: PathBuf,
}

impl Store {
    /// Le dossier des versions d'un projet (créé à la première ouverture).
    pub fn dossier_versions(&self, id: &str) -> Result<PathBuf> {
        Ok(self.dir(id)?.join(DOSSIER))
    }

    /// Le dossier des documents convertis en PDF d'un projet : il se refait,
    /// et ne se sauvegarde pas (voir `docs/fichier.md` § 5).
    pub fn dossier_apercus(&self, id: &str) -> Result<PathBuf> {
        Ok(self.dir(id)?.join("conversions"))
    }
}

fn entier(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

impl Historique {
    pub fn ouvrir(dossier: &Path) -> Result<Historique> {
        let objets = dossier.join(OBJETS);
        fs::create_dir_all(&objets)?;
        let conn = Connection::open(dossier.join(BASE))?;
        // Une mesure perdue dans une coupure de courant se refait.
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Historique { conn, objets })
    }

    /// Tout ce que fait `f`, ou rien.
    pub fn lot<T, E: From<StoreError>>(&self, f: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
        let t = self
            .conn
            .unchecked_transaction()
            .map_err(StoreError::from)?;
        let out = f()?;
        t.commit().map_err(StoreError::from)?;
        Ok(out)
    }

    // --- Ce qui a été mesuré ----------------------------------------------

    /// Le dossier mesuré sous ce préfixe (vide : le dossier de travail) est
    /// `chemin`. Rend `true` si c'est nouveau : sa première mesure ne dit pas
    /// que tout vient d'être créé. Un autre dossier fait oublier l'ancien.
    pub fn poser_racine(&self, prefixe: &str, chemin: &str) -> Result<bool> {
        let connue: Option<String> = self
            .conn
            .query_row(
                "SELECT chemin FROM racines WHERE prefixe = ?1",
                [prefixe],
                |r| r.get(0),
            )
            .optional()?;
        if connue.as_deref() == Some(chemin) {
            return Ok(false);
        }
        if connue.is_some() {
            self.oublier_racine(prefixe)?;
        }
        self.conn.execute(
            "INSERT OR REPLACE INTO racines (prefixe, chemin) VALUES (?1, ?2)",
            params![prefixe, chemin],
        )?;
        Ok(true)
    }

    /// Les préfixes mesurés.
    pub fn racines(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT prefixe FROM racines ORDER BY prefixe")?;
        let out = stmt
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(out)
    }

    /// Oublie une racine et ses fichiers (les versions restent).
    pub fn oublier_racine(&self, prefixe: &str) -> Result<()> {
        for chemin in self.connus(prefixe)?.into_keys() {
            self.oublier(&chemin)?;
        }
        self.conn
            .execute("DELETE FROM racines WHERE prefixe = ?1", [prefixe])?;
        Ok(())
    }

    /// Les fichiers connus d'une racine, par chemin.
    pub fn connus(&self, prefixe: &str) -> Result<BTreeMap<String, Connu>> {
        let mut stmt = self
            .conn
            .prepare("SELECT chemin, taille, date, empreinte FROM connus")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                Connu {
                    taille: r.get::<_, i64>(1)? as u64,
                    date: r.get(2)?,
                    empreinte: r.get(3)?,
                },
            ))
        })?;
        let mut out = BTreeMap::new();
        for row in rows {
            let (chemin, connu) = row?;
            let dedans = match prefixe {
                // Un chemin du dossier de travail est relatif.
                "" => !chemin.starts_with('/'),
                p => chemin.starts_with(p),
            };
            if dedans {
                out.insert(chemin, connu);
            }
        }
        Ok(out)
    }

    pub fn connu(&self, chemin: &str) -> Result<Option<Connu>> {
        Ok(self
            .conn
            .query_row(
                "SELECT taille, date, empreinte FROM connus WHERE chemin = ?1",
                [chemin],
                |r| {
                    Ok(Connu {
                        taille: r.get::<_, i64>(0)? as u64,
                        date: r.get(1)?,
                        empreinte: r.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn retenir(&self, chemin: &str, c: &Connu) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO connus (chemin, taille, date, empreinte) VALUES (?1, ?2, ?3, ?4)",
            params![chemin, entier(c.taille), c.date, c.empreinte],
        )?;
        Ok(())
    }

    pub fn oublier(&self, chemin: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM connus WHERE chemin = ?1", [chemin])?;
        Ok(())
    }

    // --- Les contenus -----------------------------------------------------

    fn objet(&self, empreinte: &str) -> PathBuf {
        let (debut, reste) = empreinte.split_at(2);
        self.objets.join(debut).join(reste)
    }

    /// Ce contenu est-il gardé ?
    pub fn garde(&self, empreinte: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM objets WHERE empreinte = ?1",
                [empreinte],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// Garde un contenu. Rend la place qu'il ajoute (0 : il y était déjà).
    pub fn garder(&self, empreinte: &str, octets: &[u8]) -> Result<u64> {
        if self.garde(empreinte)? {
            return Ok(0);
        }
        let mut e = DeflateEncoder::new(Vec::new(), Compression::fast());
        e.write_all(octets)?;
        let compresse = e.finish()?;
        let chemin = self.objet(empreinte);
        if let Some(parent) = chemin.parent() {
            fs::create_dir_all(parent)?;
        }
        write_atomic(&chemin, &compresse)?;
        let taille = compresse.len() as u64;
        self.conn.execute(
            "INSERT INTO objets (empreinte, taille) VALUES (?1, ?2)",
            params![empreinte, entier(taille)],
        )?;
        Ok(taille)
    }

    /// Un contenu gardé ; `None` s'il ne l'est pas, ou s'il est abîmé.
    pub fn contenu(&self, voulue: &str) -> Result<Option<Vec<u8>>> {
        if !self.garde(voulue)? {
            return Ok(None);
        }
        let Ok(fichier) = fs::File::open(self.objet(voulue)) else {
            return Ok(None);
        };
        let mut octets = Vec::new();
        let lu = DeflateDecoder::new(fichier)
            .take(MAX_OBJET)
            .read_to_end(&mut octets);
        Ok((lu.is_ok() && empreinte(&octets) == voulue).then_some(octets))
    }

    /// La place que prennent les contenus, en octets.
    pub fn place(&self) -> Result<u64> {
        let place = "SELECT COALESCE(SUM(taille), 0) FROM objets";
        Ok(self.conn.query_row(place, [], |r| r.get::<_, i64>(0))? as u64)
    }

    fn jeter(&self, empreintes: Vec<String>) -> Result<()> {
        for e in empreintes {
            let _ = fs::remove_file(self.objet(&e));
            self.conn
                .execute("DELETE FROM objets WHERE empreinte = ?1", [e])?;
        }
        Ok(())
    }

    fn empreintes(&self, sql: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(sql)?;
        let out = stmt
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(out)
    }

    /// Jette les contenus que plus rien ne cite.
    fn jeter_inutiles(&self) -> Result<()> {
        let inutiles = self.empreintes(
            "SELECT empreinte FROM objets o
             WHERE NOT EXISTS (SELECT 1 FROM connus WHERE empreinte = o.empreinte)
               AND NOT EXISTS (SELECT 1 FROM changements WHERE avant = o.empreinte)
               AND NOT EXISTS (SELECT 1 FROM changements WHERE apres = o.empreinte)",
        )?;
        self.jeter(inutiles)
    }

    /// Tient dans `limite` octets : les versions les plus anciennes partent
    /// d'abord. Les contenus de la dernière mesure, d'où partira la prochaine
    /// version, n'en prennent que la moitié ; les plus gros partent d'abord.
    /// `0` : ne rien garder du tout.
    pub fn purger(&self, limite: u64) -> Result<()> {
        if limite == 0 {
            self.conn.execute_batch(
                "DELETE FROM versions; DELETE FROM changements; DELETE FROM connus; DELETE FROM racines;",
            )?;
            return self.jeter_inutiles();
        }
        self.jeter_inutiles()?;
        let moitie = entier(limite / 2);
        // Une version de moins à chaque tour, de la plus ancienne à la dernière ;
        // au premier, aucune.
        let anciennes = self
            .conn
            .prepare("SELECT id FROM versions ORDER BY id")?
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        for ancienne in std::iter::once(None).chain(anciennes.into_iter().map(Some)) {
            if let Some(id) = ancienne {
                self.conn
                    .execute("DELETE FROM changements WHERE version = ?1", [id])?;
                self.conn
                    .execute("DELETE FROM versions WHERE id = ?1", [id])?;
                self.jeter_inutiles()?;
            }
            if self.place()? <= limite {
                break;
            }
            self.alleger_mesure(moitie)?;
            if self.place()? <= limite {
                break;
            }
        }
        Ok(())
    }

    /// La place des contenus que seules les versions retiennent : ce que rend
    /// [`Historique::oublier_versions`].
    pub fn place_des_versions(&self) -> Result<u64> {
        let place = "SELECT COALESCE(SUM(taille), 0) FROM objets o
             WHERE NOT EXISTS (SELECT 1 FROM connus WHERE empreinte = o.empreinte)";
        Ok(self
            .conn
            .query_row(place, [], |r| r.get::<_, i64>(0))?
            .max(0) as u64)
    }

    /// Le nombre de versions gardées.
    pub fn nombre(&self) -> Result<u64> {
        let n = self
            .conn
            .query_row("SELECT COUNT(*) FROM versions", [], |r| r.get::<_, i64>(0))?;
        Ok(n.max(0) as u64)
    }

    /// Oublie toutes les versions, à la demande de l'humain. La dernière mesure
    /// reste : le prochain tour se compare encore à l'état d'aujourd'hui.
    pub fn oublier_versions(&self) -> Result<()> {
        self.conn
            .execute_batch("DELETE FROM versions; DELETE FROM changements;")?;
        self.jeter_inutiles()
    }

    /// Ramène à `permis` octets les contenus que seule la mesure retient : les
    /// plus gros partent d'abord.
    fn alleger_mesure(&self, permis: i64) -> Result<()> {
        let mut stmt = self.conn.prepare(
            "SELECT empreinte, taille FROM objets o
             WHERE NOT EXISTS (SELECT 1 FROM changements WHERE avant = o.empreinte)
               AND NOT EXISTS (SELECT 1 FROM changements WHERE apres = o.empreinte)
             ORDER BY taille DESC, empreinte",
        )?;
        let tailles = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut reste: i64 = tailles.iter().map(|(_, taille)| taille).sum();
        let partent = tailles
            .into_iter()
            .take_while(|(_, taille)| {
                let trop = reste > permis;
                reste -= taille;
                trop
            })
            .map(|(e, _)| e)
            .collect();
        self.jeter(partent)
    }

    // --- Les versions -----------------------------------------------------

    /// Range une version. Rend son id.
    pub fn ajouter(&self, v: &Nouvelle) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO versions (quand, sorte, auteur, nom, message, titre, travail, simple)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                v.quand,
                v.auteur.sorte.mot(),
                v.auteur.id,
                v.auteur.nom,
                v.message,
                v.titre,
                v.travail,
                v.simple
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        for t in v.traces {
            self.poser_trace(id, t)?;
        }
        Ok(id)
    }

    fn poser_trace(&self, version: i64, t: &Trace) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO changements (version, chemin, avant, apres, plus, moins)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![version, t.chemin, t.avant, t.apres, t.plus, t.moins],
        )?;
        Ok(())
    }

    /// Un enregistrement de plus rejoint la version `id` (`None` : le fichier
    /// est revenu à son état d'avant, la version n'a plus lieu d'être).
    pub fn rejoindre(&self, id: i64, quand: &str, t: Option<&Trace>) -> Result<()> {
        if let Some(t) = t {
            self.poser_trace(id, t)?;
            self.conn.execute(
                "UPDATE versions SET quand = ?2 WHERE id = ?1",
                params![id, quand],
            )?;
            return Ok(());
        }
        self.conn
            .execute("DELETE FROM changements WHERE version = ?1", [id])?;
        self.conn
            .execute("DELETE FROM versions WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Les versions, la plus récente d'abord : celles qui touchent `chemin`,
    /// plus anciennes que `avant`, `limite` au plus.
    pub fn versions(
        &self,
        chemin: Option<&str>,
        avant: Option<i64>,
        limite: usize,
    ) -> Result<Vec<Version>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, quand, sorte, auteur, nom, message, titre FROM versions v
             WHERE (?1 IS NULL OR EXISTS
                    (SELECT 1 FROM changements WHERE version = v.id AND chemin = ?1))
               AND (?2 IS NULL OR id < ?2)
             ORDER BY id DESC LIMIT ?3",
        )?;
        let limite = limite.clamp(1, MAX_VERSIONS) as i64;
        let mut out = stmt
            .query_map(params![chemin, avant, limite], lire_version)?
            .collect::<Result<Vec<Version>, _>>()?;
        for v in &mut out {
            v.fichiers = self.changements(v.id)?;
        }
        Ok(out)
    }

    pub fn version(&self, id: i64) -> Result<Option<Version>> {
        let v = self
            .conn
            .query_row(
                "SELECT id, quand, sorte, auteur, nom, message, titre FROM versions WHERE id = ?1",
                [id],
                lire_version,
            )
            .optional()?;
        let Some(mut v) = v else { return Ok(None) };
        v.fichiers = self.changements(id)?;
        Ok(Some(v))
    }

    fn changements(&self, version: i64) -> Result<Vec<Changement>> {
        self.traces(version)?
            .into_iter()
            .map(|t| {
                let cotes = [&t.avant, &t.apres];
                let mut garde = true;
                for e in cotes.into_iter().flatten() {
                    garde &= self.garde(e)?;
                }
                Ok(Changement {
                    genre: t.genre(),
                    chemin: t.chemin,
                    plus: t.plus,
                    moins: t.moins,
                    garde,
                })
            })
            .collect()
    }

    /// Les fichiers d'une version, par chemin.
    pub fn traces(&self, version: i64) -> Result<Vec<Trace>> {
        let mut stmt = self.conn.prepare(
            "SELECT chemin, avant, apres, plus, moins FROM changements WHERE version = ?1 ORDER BY chemin",
        )?;
        let out = stmt
            .query_map([version], |r| {
                Ok(Trace {
                    chemin: r.get(0)?,
                    avant: r.get(1)?,
                    apres: r.get(2)?,
                    plus: r.get(3)?,
                    moins: r.get(4)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(out)
    }

    /// Le dossier de travail d'où vient une version, et si c'est un simple
    /// enregistrement.
    pub fn origine(&self, version: i64) -> Result<Option<(String, bool)>> {
        Ok(self
            .conn
            .query_row(
                "SELECT travail, simple FROM versions WHERE id = ?1",
                [version],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    /// Les versions du tour qui a donné ce message, la plus récente d'abord.
    pub fn du_message(&self, message: &str) -> Result<Vec<i64>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM versions WHERE message = ?1 ORDER BY id DESC")?;
        let out = stmt
            .query_map([message], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(out)
    }

    // --- Ce que l'humain a changé, pour les agents ------------------------

    pub fn noter(&self, n: &Note) -> Result<()> {
        self.conn.execute(
            "INSERT INTO notes (chemin, genre, dehors) VALUES (?1, ?2, ?3)",
            params![n.chemin, n.genre.mot(), n.dehors],
        )?;
        self.conn.execute(
            "DELETE FROM notes WHERE id <= (SELECT MAX(id) FROM notes) - ?1",
            [MAX_NOTES],
        )?;
        Ok(())
    }

    /// Ce que l'humain a changé depuis le dernier tour de cet agent, qui en
    /// commence un. Rien à son premier tour : il découvre le projet.
    pub fn nouveautes(&self, agent: &str) -> Result<Vec<Note>> {
        let courant: Option<i64> = self
            .conn
            .query_row("SELECT courant FROM vus WHERE agent = ?1", [agent], |r| {
                r.get(0)
            })
            .optional()?;
        // Un id ne ressert jamais, même si la table se vide.
        let dernier: i64 = self.conn.query_row(
            "SELECT COALESCE((SELECT seq FROM sqlite_sequence WHERE name = 'notes'), 0)",
            [],
            |r| r.get(0),
        )?;
        let depuis = courant.unwrap_or(dernier);
        self.conn.execute(
            "INSERT OR REPLACE INTO vus (agent, precedent, courant) VALUES (?1, ?2, ?3)",
            params![agent, depuis, dernier],
        )?;
        self.notes_depuis(depuis)
    }

    /// Ce que l'humain a changé depuis le tour précédent de cet agent, tour en
    /// cours compris.
    pub fn relire_nouveautes(&self, agent: &str) -> Result<Vec<Note>> {
        let depuis: Option<i64> = self
            .conn
            .query_row("SELECT precedent FROM vus WHERE agent = ?1", [agent], |r| {
                r.get(0)
            })
            .optional()?;
        depuis.map_or(Ok(Vec::new()), |d| self.notes_depuis(d))
    }

    /// Les notes d'après `id`, une par fichier, la dernière.
    fn notes_depuis(&self, id: i64) -> Result<Vec<Note>> {
        let mut stmt = self
            .conn
            .prepare("SELECT chemin, genre, dehors FROM notes WHERE id > ?1 ORDER BY id")?;
        let rows = stmt.query_map([id], |r| {
            Ok(Note {
                chemin: r.get(0)?,
                genre: Genre::lire(&r.get::<_, String>(1)?),
                dehors: r.get(2)?,
            })
        })?;
        let mut par_chemin: BTreeMap<String, Note> = BTreeMap::new();
        for n in rows {
            let mut n = n?;
            // Créé puis modifié : l'agent ne connaît pas encore ce fichier.
            if let Some(avant) = par_chemin.get(&n.chemin)
                && avant.genre == Genre::Cree
                && n.genre == Genre::Modifie
            {
                n.genre = Genre::Cree;
            }
            par_chemin.insert(n.chemin.clone(), n);
        }
        Ok(par_chemin.into_values().collect())
    }

    // --- Les propositions -------------------------------------------------

    /// Range une proposition en attente (son `id` est ignoré). Rend son id.
    pub fn proposer(&self, p: &Proposition) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO propositions
             (chemin, commentaire, agent, nom, etat, quand, plus, moins, base, texte)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                p.chemin,
                p.commentaire,
                p.agent,
                p.nom,
                EtatProposition::Attente.mot(),
                p.quand,
                p.plus,
                p.moins,
                p.base,
                p.texte
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Les propositions, la plus récente d'abord.
    pub fn propositions(&self) -> Result<Vec<Proposition>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, chemin, commentaire, agent, etat, reponse, quand, plus, moins, nom, base, texte
             FROM propositions ORDER BY id DESC",
        )?;
        let out = stmt
            .query_map([], lire_proposition)?
            .collect::<Result<_, _>>()?;
        Ok(out)
    }

    pub fn proposition(&self, id: i64) -> Result<Option<Proposition>> {
        Ok(self.propositions()?.into_iter().find(|p| p.id == id))
    }

    /// Une réponse : l'état change, les textes s'effacent.
    pub fn repondre(&self, id: i64, etat: EtatProposition, reponse: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE propositions SET etat = ?2, reponse = ?3, base = NULL, texte = '' WHERE id = ?1",
            params![id, etat.mot(), reponse],
        )?;
        self.conn.execute(
            "DELETE FROM propositions WHERE etat <> 'attente' AND id NOT IN
             (SELECT id FROM propositions WHERE etat <> 'attente' ORDER BY id DESC LIMIT ?1)",
            [MAX_REPONDUES],
        )?;
        Ok(())
    }

    pub fn effacer_proposition(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM propositions WHERE id = ?1", [id])?;
        Ok(())
    }
}

fn lire_version(r: &Row) -> rusqlite::Result<Version> {
    Ok(Version {
        id: r.get(0)?,
        quand: r.get(1)?,
        auteur: Auteur {
            sorte: Sorte::lire(&r.get::<_, String>(2)?),
            id: r.get(3)?,
            nom: r.get(4)?,
        },
        message: r.get(5)?,
        titre: r.get(6)?,
        fichiers: Vec::new(),
    })
}

fn lire_proposition(r: &Row) -> rusqlite::Result<Proposition> {
    Ok(Proposition {
        id: r.get(0)?,
        chemin: r.get(1)?,
        commentaire: r.get(2)?,
        agent: r.get(3)?,
        etat: EtatProposition::lire(&r.get::<_, String>(4)?),
        reponse: r.get(5)?,
        quand: r.get(6)?,
        plus: r.get(7)?,
        moins: r.get(8)?,
        nom: r.get(9)?,
        base: r.get(10)?,
        texte: r.get(11)?,
    })
}

#[cfg(test)]
mod tests;
