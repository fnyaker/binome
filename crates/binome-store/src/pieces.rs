//! Les documents que les cartes s'échangent (voir `docs/back-end.md` § 5) :
//! où ils sont rangés, et ce qui les cite encore dans le projet. Leurs octets
//! sont écrits et lus par le moteur.

use std::collections::HashSet;
use std::path::PathBuf;

use rusqlite::types::ValueRef;

use crate::{Journal, Result, Store};

/// Leur dossier, dans celui du projet : un fichier par document, nommé par son
/// empreinte.
pub const DOSSIER: &str = "pieces";

/// Ce que le journal garde et que quelqu'un peut relire : les messages, les
/// valeurs du bus, les flux, le code d'avant. Les mises à jour du document
/// n'en sont pas : elles citeraient à jamais ce que le projet a lâché.
const TABLES: [&str; 6] = [
    "messages",
    "bus_dernieres",
    "flux_executions",
    "card_versions",
    "card_versions_rust",
    "card_versions_backend",
];

/// Une empreinte sha-256 telle que Binome l'écrit : 64 chiffres hexadécimaux
/// en minuscules. Rien d'autre ne devient un nom de fichier.
pub fn est_empreinte(texte: &str) -> bool {
    texte.len() == 64
        && texte
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Ajoute à `vers` les empreintes qu'un texte cite, où qu'elles soient.
pub fn relever_empreintes(texte: &str, vers: &mut HashSet<String>) {
    let mots = texte.split(|c: char| !c.is_ascii_alphanumeric());
    vers.extend(mots.filter(|m| est_empreinte(m)).map(String::from));
}

impl Store {
    /// Le dossier des documents d'un projet ; il peut ne pas exister.
    pub fn dossier_pieces(&self, id: &str) -> Result<PathBuf> {
        Ok(self.dir(id)?.join(DOSSIER))
    }
}

impl Journal {
    /// Ajoute à `vers` les empreintes que cite le journal du projet.
    pub fn relever_empreintes(&self, vers: &mut HashSet<String>) -> Result<()> {
        for table in TABLES {
            let mut stmt = self.conn.prepare(&format!("SELECT * FROM {table}"))?;
            let colonnes = stmt.column_count();
            let mut lignes = stmt.query([])?;
            while let Some(ligne) = lignes.next()? {
                for i in 0..colonnes {
                    if let ValueRef::Text(t) = ligne.get_ref(i)? {
                        relever_empreintes(&String::from_utf8_lossy(t), vers);
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_core::ActorKind;
    use binome_core::protocol::{ChatMessage, MessageStatus};

    fn empreinte(c: char) -> String {
        c.to_string().repeat(64)
    }

    #[test]
    fn a_fingerprint_is_never_a_path() {
        assert!(est_empreinte(&empreinte('a')) && est_empreinte(&"09af".repeat(16)));
        for faux in [
            "",
            "a",
            "../../../../../../../../../../../../../../../../../../../etc/hosts",
            &empreinte('A'),
            &empreinte('g'),
            &empreinte('`'),
            &"a".repeat(63),
            &"a".repeat(65),
            &format!("{}/", "a".repeat(63)),
        ] {
            assert!(!est_empreinte(faux), "{faux}");
        }
    }

    #[test]
    fn a_text_cites_whole_fingerprints_only() {
        let (a, b, c) = (empreinte('a'), empreinte('b'), empreinte('c'));
        let mut vus = HashSet::new();
        let texte = format!(r#"{{"document":"{a}"}} voir /d/x/{b}/nom.csv, pas z{c} ni {c}{c}"#);
        relever_empreintes(&texte, &mut vus);
        assert_eq!(vus, HashSet::from([a, b]));
    }

    #[test]
    fn the_journal_tells_what_it_still_cites() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        let id = s.create_project("P").unwrap().id;
        assert_eq!(
            s.dossier_pieces(&id).unwrap(),
            d.path().join(&id).join("pieces")
        );
        assert!(s.dossier_pieces("../x").is_err());
        let j = s.journal(&id).unwrap();
        let mut vus = HashSet::new();
        j.relever_empreintes(&mut vus).unwrap();
        assert!(vus.is_empty());

        j.bus_ecrire_derniere("projet/x", None, &format!("[\"{}\"]", empreinte('a')))
            .unwrap();
        j.add_message(&ChatMessage {
            id: "m".into(),
            channel: "fil".into(),
            author_id: "h".into(),
            author_name: "Léa".into(),
            author_kind: ActorKind::Human,
            text: format!("regarde {}", empreinte('b')),
            thought: String::new(),
            at: "2026-12-28T10:00:00Z".into(),
            status: MessageStatus::Done,
            activities: vec![],
            context: vec![],
            images: vec![],
            dictee: None,
        })
        .unwrap();
        let code = empreinte('e');
        j.add_card_version(&crate::cartes::NewVersion {
            card: "c",
            actor_id: "h",
            actor_name: "Léa",
            summary: "",
            html: "",
            css: "",
            js: "",
            rust: "",
            backend: &code,
            manifest: "{}",
        })
        .unwrap();
        // Une mise à jour du document ne retient rien.
        let humain = binome_core::Actor {
            id: "h".into(),
            name: "Léa".into(),
            kind: ActorKind::Human,
        };
        j.append(&humain, &empreinte('c'), empreinte('d').as_bytes())
            .unwrap();
        j.relever_empreintes(&mut vus).unwrap();
        assert_eq!(vus, HashSet::from(['a', 'b', 'e'].map(empreinte)));
    }
}
