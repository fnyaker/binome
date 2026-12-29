//! L'index : les sources, leurs passages, leurs mots et leur sens, dans une
//! base SQLite qui se refait si elle manque ou s'abîme.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;

use binome_langue::tr;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use sha2::{Digest, Sha256};

use crate::decoupe::Passage;
use crate::mots::{self, cherches};
use crate::sens::Vecteur;

/// À changer quand le format, le découpage ou les mots changent : l'index
/// d'avant se refait.
const FORMAT: i64 = 1;
const BASE: &str = "index.sqlite";
/// Passages comparés avant de réunir les deux recherches.
const RETENUS: usize = 60;
/// Passages d'une même source dans une réponse.
const PAR_SOURCE: usize = 3;
/// La constante de la fusion des rangs (RRF).
const K: f64 = 60.0;
/// Un passage plus loin du meilleur que cela ne parle pas de la question.
const ECART: f32 = 0.08;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS sources (
    id INTEGER PRIMARY KEY,
    cle TEXT NOT NULL UNIQUE,
    genre TEXT NOT NULL,
    portee TEXT NOT NULL,
    titre TEXT NOT NULL,
    empreinte TEXT NOT NULL,
    donnees TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS passages (
    id INTEGER PRIMARY KEY,
    source INTEGER NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    rang INTEGER NOT NULL,
    titre TEXT NOT NULL,
    texte TEXT NOT NULL,
    debut INTEGER,
    fin INTEGER,
    page INTEGER,
    vecteur BLOB
);
CREATE INDEX IF NOT EXISTS passages_source ON passages(source, rang);
CREATE INDEX IF NOT EXISTS passages_sans_vecteur ON passages(id) WHERE vecteur IS NULL;
CREATE VIRTUAL TABLE IF NOT EXISTS mots USING fts5(
    source, titre, texte, morceaux,
    content = '', contentless_delete = 1,
    tokenize = 'unicode61 remove_diacritics 2'
);
";

#[derive(Debug, thiserror::Error)]
pub enum Erreur {
    Base(#[from] rusqlite::Error),
    Disque(#[from] std::io::Error),
}

impl std::fmt::Display for Erreur {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let dit = match self {
            Erreur::Base(e) => tr!("index illisible : {e}"),
            Erreur::Disque(e) => tr!("index : {e}"),
        };
        f.write_str(&dit)
    }
}

type Resultat<T> = Result<T, Erreur>;

/// Un texte du projet, découpé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// Unique ; ce qui la retrouve (`fichier:notes/a.md`).
    pub cle: String,
    pub genre: String,
    /// Qui peut la lire : une recherche donne les portées qu'elle permet.
    pub portee: String,
    pub titre: String,
    /// Ce que le serveur veut retrouver avec elle, sans que l'index le lise.
    pub donnees: String,
    pub passages: Vec<Passage>,
}

/// Une question.
#[derive(Debug, Clone, Default)]
pub struct Demande<'a> {
    pub question: &'a str,
    /// Vide : tous les genres.
    pub genres: &'a [String],
    /// Les portées permises ; vide : rien.
    pub portees: &'a [String],
    /// Seulement les sources dont la clé commence ainsi.
    pub debut: Option<&'a str>,
    /// Le sens de la question, s'il se calcule.
    pub vecteur: Option<&'a Vecteur>,
    pub limite: usize,
}

/// Un passage trouvé.
#[derive(Debug, Clone, PartialEq)]
pub struct Trouve {
    pub cle: String,
    pub genre: String,
    pub titre: String,
    pub donnees: String,
    pub passage: Passage,
    pub par_les_mots: bool,
    pub par_le_sens: bool,
}

/// Où en est l'index.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Compte {
    pub passages: u64,
    /// Ceux dont le sens reste à calculer.
    pub sans_vecteur: u64,
}

/// L'index d'un projet, ouvert.
pub struct Index {
    conn: Connection,
}

fn empreinte(s: &Source) -> String {
    let mut h = Sha256::new();
    let mut ajouter = |t: &str| {
        h.update((t.len() as u64).to_le_bytes());
        h.update(t);
    };
    for t in [&s.genre, &s.portee, &s.titre, &s.donnees] {
        ajouter(t);
    }
    for p in &s.passages {
        ajouter(&p.titre);
        ajouter(&p.texte);
        ajouter(&format!("{:?}{:?}", p.lignes, p.page));
    }
    h.finalize().iter().map(|o| format!("{o:02x}")).collect()
}

impl Index {
    /// Ouvre l'index de ce dossier ; un index abîmé ou d'un autre format se
    /// refait, vide.
    pub fn ouvrir(dossier: &Path) -> Resultat<Index> {
        match Index::essayer(dossier) {
            Ok(Some(index)) => Ok(index),
            Ok(None) | Err(Erreur::Base(_)) => {
                for suite in ["", "-wal", "-shm"] {
                    match fs::remove_file(dossier.join(format!("{BASE}{suite}"))) {
                        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                        _ => {}
                    }
                }
                Index::essayer(dossier)?.ok_or(Erreur::Base(rusqlite::Error::InvalidQuery))
            }
            Err(e) => Err(e),
        }
    }

    /// `None` : un autre format.
    fn essayer(dossier: &Path) -> Resultat<Option<Index>> {
        fs::create_dir_all(dossier)?;
        let conn = Connection::open(dossier.join(BASE))?;
        // Ce qu'une coupure de courant perd se réindexe.
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON;",
        )?;
        let format: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if format != 0 && format != FORMAT {
            return Ok(None);
        }
        conn.execute_batch(SCHEMA)?;
        conn.pragma_update(None, "user_version", FORMAT)?;
        Ok(Some(Index { conn }))
    }

    /// Range une source à la place de celle de même clé ; `false` : rien n'a
    /// changé. Un passage au même texte garde son sens.
    pub fn poser(&self, s: &Source) -> Resultat<bool> {
        let neuve = empreinte(s);
        let t = self.conn.unchecked_transaction()?;
        let avant: Option<(i64, String)> = t
            .query_row(
                "SELECT id, empreinte FROM sources WHERE cle = ?1",
                [&s.cle],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if avant.as_ref().is_some_and(|(_, e)| *e == neuve) {
            return Ok(false);
        }
        let mut gardes: HashMap<(String, String), Vec<u8>> = HashMap::new();
        if let Some((id, _)) = avant {
            let mut q = t.prepare_cached(
                "SELECT titre, texte, vecteur FROM passages WHERE source = ?1 AND vecteur IS NOT NULL",
            )?;
            for l in q.query_map([id], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?)))? {
                let (texte, vecteur) = l?;
                gardes.insert(texte, vecteur);
            }
            effacer(&t, id)?;
        }
        t.execute(
            "INSERT INTO sources (cle, genre, portee, titre, empreinte, donnees)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![s.cle, s.genre, s.portee, s.titre, neuve, s.donnees],
        )?;
        let source = t.last_insert_rowid();
        for (rang, p) in s.passages.iter().enumerate() {
            let vecteur = gardes.get(&(p.titre.clone(), p.texte.clone()));
            t.prepare_cached(
                "INSERT INTO passages (source, rang, titre, texte, debut, fin, page, vecteur)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?
            .execute(params![
                source,
                rang as i64,
                p.titre,
                p.texte,
                p.lignes.map(|l| l.0),
                p.lignes.map(|l| l.1),
                p.page,
                vecteur
            ])?;
            let id = t.last_insert_rowid();
            let morceaux = [&s.titre, &p.titre, &p.texte].map(|t| mots::morceaux(t));
            t.prepare_cached(
                "INSERT INTO mots (rowid, source, titre, texte, morceaux) VALUES (?1, ?2, ?3, ?4, ?5)",
            )?
            .execute(params![id, s.titre, p.titre, p.texte, morceaux.join(" ")])?;
        }
        t.commit()?;
        Ok(true)
    }

    /// Oublie une source ; `false` : elle n'y était pas.
    pub fn retirer(&self, cle: &str) -> Resultat<bool> {
        let t = self.conn.unchecked_transaction()?;
        let id: Option<i64> = t
            .query_row("SELECT id FROM sources WHERE cle = ?1", [cle], |r| r.get(0))
            .optional()?;
        if let Some(id) = id {
            effacer(&t, id)?;
        }
        t.commit()?;
        Ok(id.is_some())
    }

    /// Les sources d'un genre : leur clé et leurs données.
    pub fn sources(&self, genre: &str) -> Resultat<BTreeMap<String, String>> {
        let mut q = self
            .conn
            .prepare_cached("SELECT cle, donnees FROM sources WHERE genre = ?1")?;
        let lues = q.query_map([genre], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(lues.collect::<Result<_, _>>()?)
    }

    pub fn compte(&self) -> Resultat<Compte> {
        let lire = |sql: &str| self.conn.query_row(sql, [], |r| r.get::<_, i64>(0));
        Ok(Compte {
            passages: lire("SELECT count(*) FROM passages")? as u64,
            sans_vecteur: lire("SELECT count(*) FROM passages WHERE vecteur IS NULL")? as u64,
        })
    }

    /// Des passages dont le sens reste à calculer, les derniers rangés
    /// d'abord : leur numéro et ce qu'il faut en lire.
    pub fn sans_vecteur(&self, limite: usize) -> Resultat<Vec<(i64, String)>> {
        let mut q = self.conn.prepare_cached(
            "SELECT p.id, s.titre, p.titre, p.texte FROM passages p JOIN sources s ON s.id = p.source
             WHERE p.vecteur IS NULL ORDER BY p.id DESC LIMIT ?1",
        )?;
        let lus = q.query_map([limite as i64], |r| {
            let (source, titre, texte): (String, String, String) =
                (r.get(1)?, r.get(2)?, r.get(3)?);
            Ok((r.get(0)?, format!("{source}\n{titre}\n{texte}")))
        })?;
        Ok(lus.collect::<Result<_, _>>()?)
    }

    /// Range des sens calculés. Un passage disparu entre-temps est ignoré.
    pub fn poser_vecteurs(&self, calcules: &[(i64, Vecteur)]) -> Resultat<()> {
        let t = self.conn.unchecked_transaction()?;
        for (id, v) in calcules {
            t.prepare_cached("UPDATE passages SET vecteur = ?2 WHERE id = ?1")?
                .execute(params![id, v.octets()])?;
        }
        t.commit()?;
        Ok(())
    }

    /// Oublie tous les sens (un autre modèle, ou plus aucun).
    pub fn oublier_vecteurs(&self) -> Resultat<()> {
        self.conn.execute(
            "UPDATE passages SET vecteur = NULL WHERE vecteur IS NOT NULL",
            [],
        )?;
        Ok(())
    }

    /// Les passages qui répondent le mieux, d'abord le meilleur.
    pub fn chercher(&self, d: &Demande) -> Resultat<Vec<Trouve>> {
        let mots = cherches(d.question);
        let par_mots = self.par_mots(d, &mots)?;
        let par_sens = self.par_sens(d)?;
        let mut notes: HashMap<i64, f64> = HashMap::new();
        for liste in [&par_mots, &par_sens] {
            for (rang, id) in liste.iter().enumerate() {
                *notes.entry(*id).or_default() += note(rang);
            }
        }
        let (mots_de, sens_de): (HashSet<i64>, HashSet<i64>) = (
            par_mots.into_iter().collect(),
            par_sens.into_iter().collect(),
        );
        let mut trouves: Vec<(f64, i64, Trouve)> = Vec::with_capacity(notes.len());
        for (id, mut note) in notes {
            let mut t = self.passage(id)?;
            // Ce qui porte le nom de ce qu'on cherche passe devant.
            if mots::tous_dans(&format!("{} {}", t.titre, t.passage.titre), &mots) {
                note += self::note(0);
            }
            t.par_les_mots = mots_de.contains(&id);
            t.par_le_sens = sens_de.contains(&id);
            trouves.push((note, id, t));
        }
        trouves.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut par_source: HashMap<String, usize> = HashMap::new();
        Ok(trouves
            .into_iter()
            .map(|(_, _, t)| t)
            .filter(|t| {
                let n = par_source.entry(t.cle.clone()).or_default();
                *n += 1;
                *n <= PAR_SOURCE
            })
            .take(d.limite)
            .collect())
    }

    fn par_mots(&self, d: &Demande, mots: &[String]) -> Resultat<Vec<i64>> {
        if mots.is_empty() {
            return Ok(Vec::new());
        }
        let (ou, valeurs) = filtre(d);
        let sql = format!(
            "SELECT p.id FROM mots JOIN passages p ON p.id = mots.rowid JOIN sources s ON s.id = p.source
             WHERE mots MATCH ? AND {ou} ORDER BY bm25(mots, 4.0, 3.0, 1.0, 0.7), p.id LIMIT {RETENUS}"
        );
        let tout = std::iter::once(mots::requete(mots)).chain(valeurs);
        let mut q = self.conn.prepare(&sql)?;
        let lus = q.query_map(params_from_iter(tout), |r| r.get(0))?;
        Ok(lus.collect::<Result<_, _>>()?)
    }

    fn par_sens(&self, d: &Demande) -> Resultat<Vec<i64>> {
        let Some(v) = d.vecteur else {
            return Ok(Vec::new());
        };
        let (ou, valeurs) = filtre(d);
        let mut q = self.conn.prepare(&format!(
            "SELECT p.id, p.vecteur FROM passages p JOIN sources s ON s.id = p.source
             WHERE p.vecteur IS NOT NULL AND {ou}"
        ))?;
        let mut lus = q.query(params_from_iter(valeurs))?;
        let mut proches: Vec<(f32, i64)> = Vec::new();
        while let Some(l) = lus.next()? {
            proches.push((
                v.proche(l.get_ref(1)?.as_blob().unwrap_or_default()),
                l.get(0)?,
            ));
        }
        proches.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let seuil = proches.first().map_or(0.0, |p| p.0 - ECART);
        Ok(proches
            .into_iter()
            .take(RETENUS)
            .take_while(|p| p.0 >= seuil)
            .map(|p| p.1)
            .collect())
    }

    fn passage(&self, id: i64) -> Resultat<Trouve> {
        let mut q = self.conn.prepare_cached(
            "SELECT s.cle, s.genre, s.titre, s.donnees, p.titre, p.texte, p.debut, p.fin, p.page
             FROM passages p JOIN sources s ON s.id = p.source WHERE p.id = ?1",
        )?;
        Ok(q.query_row([id], |r| {
            Ok(Trouve {
                cle: r.get(0)?,
                genre: r.get(1)?,
                titre: r.get(2)?,
                donnees: r.get(3)?,
                passage: lire_passage(r, 4)?,
                par_les_mots: false,
                par_le_sens: false,
            })
        })?)
    }

    /// Une source, si une de ces portées la permet.
    pub fn source(&self, cle: &str, portees: &[String]) -> Resultat<Option<Source>> {
        let lue = self
            .conn
            .query_row(
                "SELECT id, cle, genre, portee, titre, donnees FROM sources WHERE cle = ?1",
                [cle],
                |r| {
                    let s = Source {
                        cle: r.get(1)?,
                        genre: r.get(2)?,
                        portee: r.get(3)?,
                        titre: r.get(4)?,
                        donnees: r.get(5)?,
                        passages: Vec::new(),
                    };
                    Ok((r.get::<_, i64>(0)?, s))
                },
            )
            .optional()?;
        let Some((id, mut s)) = lue.filter(|(_, s)| portees.contains(&s.portee)) else {
            return Ok(None);
        };
        let mut q = self.conn.prepare_cached(
            "SELECT titre, texte, debut, fin, page FROM passages WHERE source = ?1 ORDER BY rang",
        )?;
        let lus = q.query_map([id], |r| lire_passage(r, 0))?;
        s.passages = lus.collect::<Result<_, _>>()?;
        Ok(Some(s))
    }
}

/// Ce que vaut un rang (0 : le premier) dans une liste.
fn note(rang: usize) -> f64 {
    1.0 / (K + rang as f64 + 1.0)
}

/// Un passage, dont les cinq colonnes commencent à `i`.
fn lire_passage(r: &rusqlite::Row, i: usize) -> rusqlite::Result<Passage> {
    let (debut, fin): (Option<u32>, Option<u32>) = (r.get(i + 2)?, r.get(i + 3)?);
    Ok(Passage {
        titre: r.get(i)?,
        texte: r.get(i + 1)?,
        lignes: debut.zip(fin),
        page: r.get(i + 4)?,
    })
}

fn effacer(t: &Connection, source: i64) -> rusqlite::Result<()> {
    t.execute(
        "DELETE FROM mots WHERE rowid IN (SELECT id FROM passages WHERE source = ?1)",
        [source],
    )?;
    t.execute("DELETE FROM sources WHERE id = ?1", [source])?;
    Ok(())
}

/// Ce qu'une demande permet de voir, en SQL, et ses valeurs.
fn filtre(d: &Demande) -> (String, Vec<String>) {
    let places = |n: usize| vec!["?"; n].join(", ");
    let mut ou = format!("s.portee IN ({})", places(d.portees.len()));
    let mut valeurs = d.portees.to_vec();
    if !d.genres.is_empty() {
        ou += &format!(" AND s.genre IN ({})", places(d.genres.len()));
        valeurs.extend_from_slice(d.genres);
    }
    if let Some(debut) = d.debut {
        // Sans motif : le début exact, `%` et `_` compris.
        ou += " AND substr(s.cle, 1, length(?)) = ?";
        valeurs.extend([debut.to_string(), debut.to_string()]);
    }
    (ou, valeurs)
}

#[cfg(test)]
mod tests;
