//! Les images jointes aux messages (voir `docs/captures.md`) : un fichier par
//! image dans `<projet>/images/`, donc sauvegardé et supprimé avec le projet.
//! Le journal ne garde que des références, dans la table `message_images`.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use binome_core::images::{Sorte, nom_propre};
use binome_core::protocol::{ChatMessage, ImageRef};
use rusqlite::params;

use crate::{Journal, Result, Store, StoreError, id_valide, write_atomic};

/// Le dossier des images, dans celui du projet.
pub(crate) const DOSSIER: &str = "images";

/// Une image envoyée mais jamais jointe à un message (page fermée entre les
/// deux) est effacée après ce délai, à l'ouverture du projet.
pub const DELAI_ORPHELINE: Duration = Duration::from_secs(24 * 3600);

/// La table, créée à l'ouverture du journal. Une table à part, et non une
/// colonne : le format des projets ne change pas.
pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS message_images (
     message_id TEXT PRIMARY KEY,
     images     TEXT NOT NULL
 );";

/// Le type d'une image d'après son id, ou `None` si ce n'en est pas un : un id
/// est fait par Binome et ne contient jamais de chemin.
fn sorte_de(id: &str) -> Option<Sorte> {
    let (nom, extension) = id.split_once('.')?;
    let sorte = Sorte::TOUTES
        .into_iter()
        .find(|s| s.extension() == extension)?;
    id_valide(nom).then_some(sorte)
}

impl Store {
    fn dossier_images(&self, projet: &str) -> Result<PathBuf> {
        Ok(self.dir(projet)?.join(DOSSIER))
    }

    /// Range une image dans le projet et rend sa référence. L'appelant a
    /// vérifié sa taille et reconnu son type.
    pub fn ajouter_image(
        &self,
        projet: &str,
        nom: &str,
        sorte: Sorte,
        octets: &[u8],
    ) -> Result<ImageRef> {
        self.project_modifiable(projet)?;
        let dossier = self.dossier_images(projet)?;
        fs::create_dir_all(&dossier)?;
        let id = format!("{}.{}", binome_core::new_id(), sorte.extension());
        write_atomic(&dossier.join(&id), octets)?;
        Ok(ImageRef {
            id,
            name: nom_propre(nom),
            mime: sorte.mime().into(),
            size: octets.len() as u64,
        })
    }

    /// La référence d'une image rangée dans le projet, d'après ce que cite un
    /// client : le type et la taille viennent du disque.
    pub fn verifier_image(&self, projet: &str, citee: &ImageRef) -> Result<ImageRef> {
        let introuvable = || StoreError::NotFound(citee.id.clone());
        let sorte = sorte_de(&citee.id).ok_or_else(introuvable)?;
        let fichier = self.dossier_images(projet)?.join(&citee.id);
        let size = fs::metadata(fichier).map_err(|_| introuvable())?.len();
        Ok(ImageRef {
            id: citee.id.clone(),
            name: nom_propre(&citee.name),
            mime: sorte.mime().into(),
            size,
        })
    }

    /// Les octets d'une image et son type MIME.
    pub fn lire_image(&self, projet: &str, id: &str) -> Result<(Vec<u8>, &'static str)> {
        let introuvable = || StoreError::NotFound(id.to_string());
        let sorte = sorte_de(id).ok_or_else(introuvable)?;
        let octets = fs::read(self.dossier_images(projet)?.join(id)).map_err(|_| introuvable())?;
        Ok((octets, sorte.mime()))
    }

    /// Efface les images d'un projet qu'aucun message ne cite et qui sont plus
    /// vieilles que `delai`. Rend leur nombre.
    pub fn purger_images(&self, projet: &str, journal: &Journal, delai: Duration) -> Result<usize> {
        if self.project_modifiable(projet).is_err() {
            return Ok(0);
        }
        let Ok(entrees) = fs::read_dir(self.dossier_images(projet)?) else {
            return Ok(0);
        };
        let citees = journal.images_citees()?;
        let limite = SystemTime::now().checked_sub(delai);
        let mut effacees = 0;
        for entree in entrees.flatten() {
            let citee = entree
                .file_name()
                .to_str()
                .is_some_and(|n| citees.contains(n));
            let date = entree.metadata().and_then(|m| m.modified()).ok();
            if !citee && date.is_some() && date <= limite && fs::remove_file(entree.path()).is_ok()
            {
                effacees += 1;
            }
        }
        Ok(effacees)
    }
}

impl Journal {
    /// Garde les références des images d'un message.
    pub(crate) fn garder_images(&self, m: &ChatMessage) -> Result<()> {
        if !m.images.is_empty() {
            self.conn.execute(
                "INSERT OR REPLACE INTO message_images (message_id, images) VALUES (?1, ?2)",
                params![m.id, serde_json::to_string(&m.images)?],
            )?;
        }
        Ok(())
    }

    /// Les ids de toutes les images que cite un message.
    fn images_citees(&self) -> Result<HashSet<String>> {
        let mut stmt = self.conn.prepare("SELECT images FROM message_images")?;
        let listes = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut ids = HashSet::new();
        for liste in listes {
            ids.extend(
                serde_json::from_str::<Vec<ImageRef>>(&liste)?
                    .into_iter()
                    .map(|i| i.id),
            );
        }
        Ok(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_core::ActorKind;
    use binome_core::protocol::MessageStatus;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nimage";

    fn banc() -> (tempfile::TempDir, Store, String) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let id = store.create_project("P").unwrap().id;
        (dir, store, id)
    }

    fn message(id: &str, images: Vec<ImageRef>) -> ChatMessage {
        ChatMessage {
            id: id.into(),
            channel: "fil".into(),
            author_id: "h".into(),
            author_name: "Humain".into(),
            author_kind: ActorKind::Human,
            text: "regarde".into(),
            thought: String::new(),
            at: "2026-01-02T03:04:05Z".into(),
            status: MessageStatus::Done,
            activities: vec![],
            context: vec![],
            images,
            dictee: None,
            thread: None,
        }
    }

    #[test]
    fn an_unsent_image_waits_a_day() {
        assert_eq!(DELAI_ORPHELINE.as_secs(), 86_400);
    }

    #[test]
    fn an_image_is_a_file_of_the_project_and_the_journal_keeps_its_reference() {
        let (dir, store, id) = banc();
        let image = store
            .ajouter_image(&id, "x/écran.png", Sorte::Png, PNG)
            .unwrap();
        assert_eq!(
            (image.name.as_str(), image.mime.as_str(), image.size),
            ("écran.png", "image/png", PNG.len() as u64)
        );
        let fichier = dir.path().join(&id).join("images").join(&image.id);
        assert_eq!(std::fs::read(fichier).unwrap(), PNG);
        assert_eq!(
            store.lire_image(&id, &image.id).unwrap(),
            (PNG.to_vec(), "image/png")
        );

        // Ce que cite un client est relu sur le disque, sauf le nom, nettoyé.
        let mut citee = image.clone();
        citee.mime = "text/html".into();
        citee.size = 0;
        citee.name = "../écran.png".into();
        assert_eq!(store.verifier_image(&id, &citee).unwrap(), image);
        citee.id = "../project.json".into();
        assert!(matches!(
            store.verifier_image(&id, &citee),
            Err(StoreError::NotFound(_))
        ));
        citee.id = "absente.png".into();
        assert!(matches!(
            store.verifier_image(&id, &citee),
            Err(StoreError::NotFound(_))
        ));

        let j = store.journal(&id).unwrap();
        j.add_message(&message("m1", vec![image.clone()])).unwrap();
        j.add_message(&message("m2", vec![])).unwrap();
        let lus = store.journal(&id).unwrap().recent_messages(10).unwrap();
        assert_eq!(lus[0].images, std::slice::from_ref(&image));
        assert!(lus[1].images.is_empty());
        assert_eq!(j.recent_messages_in("fil", 2).unwrap()[0].images, [image]);
        // Les octets ne sont pas dans le journal.
        let brut = std::fs::read(dir.path().join(&id).join("journal.sqlite")).unwrap();
        assert!(!brut.windows(PNG.len()).any(|w| w == PNG));
    }

    #[test]
    fn an_image_id_never_leaves_its_folder() {
        let (dir, store, id) = banc();
        std::fs::write(dir.path().join(&id).join("secret.png"), PNG).unwrap();
        std::fs::create_dir_all(dir.path().join(&id).join("images")).unwrap();
        for faux in [
            "../secret.png",
            "..",
            "",
            ".png",
            "a.svg",
            "a.png.exe",
            "sans-extension",
            "absente.png",
            "a/b.png",
        ] {
            assert!(
                matches!(store.lire_image(&id, faux), Err(StoreError::NotFound(_))),
                "{faux}"
            );
        }
        assert!(store.lire_image("../x", "a.png").is_err());
        assert!(
            store
                .ajouter_image("inconnu", "a", Sorte::Png, PNG)
                .is_err()
        );
    }

    #[test]
    fn only_old_images_that_no_message_cites_are_erased() {
        let (_dir, store, id) = banc();
        let j = store.journal(&id).unwrap();
        // Sans dossier d'images : rien à faire.
        assert_eq!(store.purger_images(&id, &j, Duration::ZERO).unwrap(), 0);
        let citee = store.ajouter_image(&id, "a", Sorte::Png, PNG).unwrap();
        let perdue = store.ajouter_image(&id, "b", Sorte::Jpeg, PNG).unwrap();
        j.add_message(&message("m1", vec![citee.clone()])).unwrap();
        // Trop récente : elle attend peut-être dans une page ouverte.
        assert_eq!(store.purger_images(&id, &j, DELAI_ORPHELINE).unwrap(), 0);
        assert!(store.lire_image(&id, &perdue.id).is_ok());
        assert_eq!(store.purger_images(&id, &j, Duration::ZERO).unwrap(), 1);
        assert!(store.lire_image(&id, &perdue.id).is_err());
        assert!(store.lire_image(&id, &citee.id).is_ok());
    }

    #[test]
    fn a_newer_project_is_left_alone() {
        let (dir, store, id) = banc();
        let perdue = store.ajouter_image(&id, "b", Sorte::Png, PNG).unwrap();
        let index = dir.path().join(&id).join("project.json");
        let mut v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&index).unwrap()).unwrap();
        v["format"] = 99.into();
        std::fs::write(&index, v.to_string()).unwrap();
        let j = store.journal(&id).unwrap();
        assert_eq!(store.purger_images(&id, &j, Duration::ZERO).unwrap(), 0);
        assert!(store.lire_image(&id, &perdue.id).is_ok());
        assert!(matches!(
            store.ajouter_image(&id, "a", Sorte::Png, PNG),
            Err(StoreError::ReadOnly(_))
        ));
    }
}
