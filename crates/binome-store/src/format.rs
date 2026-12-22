//! Le format des projets : un numéro dans `project.json`, une conversion par
//! numéro, une sauvegarde juste avant. Voir `docs/sauvegardes.md`.

use std::path::Path;

use rusqlite::Connection;
use serde_json::Value;
use time::OffsetDateTime;

use crate::sauvegardes::{Depot, Options, Raison};
use crate::{INDEX_FILE, JOURNAL_FILE, ProjectInfo, Result, Store, StoreError, write_atomic};

/// Le format que cette version écrit.
///
/// - 1 : tous les projets d'avant le numéro (absent de `project.json`).
/// - 2 : le numéro, et la colonne `context` des messages.
pub const FORMAT_ACTUEL: u32 = 2;

/// Une conversion : d'un format au suivant, dans le dossier du projet. Elle
/// doit pouvoir reprendre après une coupure (le numéro est écrit en dernier).
type Conversion = fn(&Path) -> Result<()>;

/// `CONVERSIONS[n - 1]` passe du format n au format n + 1.
const CONVERSIONS: [Conversion; FORMAT_ACTUEL as usize - 1] = [vers_2];

/// Le format d'un projet sans numéro.
pub(crate) fn format_initial() -> u32 {
    1
}

/// Lit `project.json`. Un projet plus récent que Binome peut avoir des champs
/// incompris : son identité suffit pour l'ouvrir en lecture seule.
pub(crate) fn lire_index(brut: &[u8]) -> Result<ProjectInfo> {
    let v: Value = serde_json::from_slice(brut)?;
    let format = v["format"].as_u64().unwrap_or(1);
    if format <= FORMAT_ACTUEL.into() {
        return Ok(serde_json::from_value(v)?);
    }
    let mut info = match serde_json::from_value::<ProjectInfo>(v.clone()) {
        Ok(info) => info,
        Err(_) => {
            let cles = ["id", "name", "createdAt", "updatedAt", "format"];
            serde_json::from_value(cles.iter().map(|c| (c.to_string(), v[c].clone())).collect())?
        }
    };
    // Comme un projet archivé : ses agents restent arrêtés.
    (info.read_only, info.archived) = (true, true);
    Ok(info)
}

impl Store {
    /// Le projet, ou l'erreur qui dit pourquoi il ne s'écrit pas.
    pub(crate) fn project_modifiable(&self, id: &str) -> Result<ProjectInfo> {
        let info = self.project(id)?;
        if info.read_only {
            return Err(StoreError::ReadOnly(info.name));
        }
        Ok(info)
    }

    /// Amène un projet au format actuel, après l'avoir sauvegardé dans
    /// `depot`. Sans sauvegarde, rien n'est converti. Rend vrai s'il l'a été.
    pub fn convertir(&self, id: &str, depot: &Depot) -> Result<bool> {
        let info = self.project(id)?;
        if info.format >= FORMAT_ACTUEL {
            return Ok(false);
        }
        self.sauvegarder(
            depot,
            id,
            Raison::Conversion,
            &Options::default(),
            OffsetDateTime::now_utc(),
        )?;
        let dossier = self.dir(id)?;
        for convertir in &CONVERSIONS[info.format as usize - 1..] {
            convertir(&dossier)?;
        }
        let converti = ProjectInfo {
            format: FORMAT_ACTUEL,
            ..info
        };
        write_atomic(
            &dossier.join(INDEX_FILE),
            &serde_json::to_vec_pretty(&converti)?,
        )?;
        Ok(true)
    }
}

/// Un journal d'avant les canaux n'a pas la colonne `context` des messages.
fn vers_2(dossier: &Path) -> Result<()> {
    let conn = Connection::open(dossier.join(JOURNAL_FILE))?;
    let colonnes = conn
        .prepare("PRAGMA table_info(messages)")?
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    // Aucune colonne : la table n'existe pas encore, l'ouverture la crée.
    if !colonnes.is_empty() && !colonnes.iter().any(|c| c == "context") {
        conn.execute(
            "ALTER TABLE messages ADD COLUMN context TEXT NOT NULL DEFAULT '[]'",
            [],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_conversion_can_start_again() {
        let dir = tempfile::tempdir().unwrap();
        // Sans journal : rien à convertir.
        vers_2(dir.path()).unwrap();
        let conn = Connection::open(dir.path().join(JOURNAL_FILE)).unwrap();
        conn.execute_batch("CREATE TABLE messages (id TEXT); INSERT INTO messages VALUES ('m');")
            .unwrap();
        // Coupée avant le numéro de format, elle repart sans erreur.
        vers_2(dir.path()).unwrap();
        vers_2(dir.path()).unwrap();
        let context: String = conn
            .query_row("SELECT context FROM messages", [], |r| r.get(0))
            .unwrap();
        assert_eq!(context, "[]");
    }

    #[test]
    fn an_index_without_a_number_is_the_first_format() {
        let lu = lire_index(br#"{"id":"a","name":"A","createdAt":"","updatedAt":""}"#).unwrap();
        assert_eq!((lu.format, lu.read_only), (1, false));
        assert!(lire_index(b"pas du JSON").is_err());
        // Un projet de cette version illisible reste une erreur.
        assert!(lire_index(br#"{"id":"a","format":2}"#).is_err());
        assert!(lire_index(br#"{"format":99}"#).is_err());
    }
}
