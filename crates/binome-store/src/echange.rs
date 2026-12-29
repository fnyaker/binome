//! Poser sur le disque un projet venu d'un fichier (voir `docs/partage.md`) :
//! en entier, ou pas du tout. Ce qu'il contient a déjà été vérifié.

use std::fs;
use std::path::{Path, PathBuf};

use binome_core::loro::LoroDoc;
use binome_core::protocol::{Channel, ChatMessage};

use crate::{ProjectAgent, ProjectInfo, Result, Store};

/// Un import en train de se préparer.
const EN_COURS: &str = ".import-en-cours";

/// Ce que l'import donne en plus du document.
#[derive(Default)]
pub struct Apport {
    pub accent: Option<String>,
    pub canaux: Vec<Channel>,
    pub messages: Vec<ChatMessage>,
}

/// Le dossier où l'import extrait ses fichiers ; il s'efface avec elle.
pub struct Preparation {
    dossier: PathBuf,
}

impl Preparation {
    pub fn dossier(&self) -> &Path {
        &self.dossier
    }
}

impl Drop for Preparation {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dossier);
    }
}

impl Store {
    /// Un dossier vide, sur le même disque que les projets.
    pub fn preparer_import(&self) -> Result<Preparation> {
        let dossier = self
            .root
            .join(format!("{EN_COURS}-{}", binome_core::new_id()));
        fs::create_dir_all(&dossier)?;
        Ok(Preparation { dossier })
    }

    /// Crée le projet et y pose ce qui a été préparé (`images`,
    /// `espace-agents`) et ses messages. Une erreur ne laisse rien.
    pub fn importer_projet(
        &self,
        nom: &str,
        agents: Vec<ProjectAgent>,
        preparation: &Preparation,
        apport: Apport,
        remplir: impl FnOnce(&LoroDoc) -> binome_core::Result<()>,
    ) -> Result<ProjectInfo> {
        let info = self.create_project_avec(nom, agents, remplir)?;
        let poser = || -> Result<ProjectInfo> {
            let dossier = self.dir(&info.id)?;
            for entree in fs::read_dir(preparation.dossier())? {
                let entree = entree?;
                fs::rename(entree.path(), dossier.join(entree.file_name()))?;
            }
            let journal = self.journal(&info.id)?;
            for c in &apport.canaux {
                journal.add_channel(c)?;
            }
            for m in &apport.messages {
                journal.add_message(m)?;
            }
            // Une autre personne a écrit ces cartes : même si les réglages d'ici
            // ouvrent le réseau à toutes, celles-ci le demandent.
            self.update_project(&info.id, |p| {
                p.accent = apport.accent.clone();
                p.overrides.card_network = Some(crate::heritage::CardNetwork::Ask);
            })
        };
        let pose = poser();
        if pose.is_err() {
            let _ = fs::remove_dir_all(self.root.join(&info.id));
        }
        pose
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_core::ActorKind;
    use binome_core::protocol::MessageStatus;

    fn message(id: &str) -> ChatMessage {
        ChatMessage {
            id: id.into(),
            channel: "fil".into(),
            author_id: "h".into(),
            author_name: "Léa".into(),
            author_kind: ActorKind::Human,
            text: "bonjour".into(),
            thought: String::new(),
            at: "2026-12-26T10:00:00Z".into(),
            status: MessageStatus::Done,
            activities: vec![],
            context: vec![],
            images: vec![],
            dictee: None,
            thread: None,
        }
    }

    #[test]
    fn a_project_is_posed_whole_or_not_at_all() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        let p = s.preparer_import().unwrap();
        fs::create_dir(p.dossier().join("espace-agents")).unwrap();
        fs::write(p.dossier().join("espace-agents/a.txt"), "x").unwrap();
        let apport = Apport {
            accent: Some("#112233".into()),
            messages: vec![message("m1")],
            ..Default::default()
        };
        let info = s
            .importer_projet("Neuf", vec![], &p, apport, |_| Ok(()))
            .unwrap();
        assert_eq!(info.accent.as_deref(), Some("#112233"));
        assert_eq!(
            info.overrides.card_network,
            Some(crate::heritage::CardNetwork::Ask)
        );
        let fichier = d.path().join(&info.id).join("espace-agents/a.txt");
        assert_eq!(fs::read_to_string(fichier).unwrap(), "x");
        let lus = s.journal(&info.id).unwrap().recent_messages(9).unwrap();
        assert_eq!(lus, [message("m1")]);
        let prepare = p.dossier().to_path_buf();
        drop(p);
        assert!(!prepare.exists());

        // Deux messages du même id : le projet entier est refusé.
        let p = s.preparer_import().unwrap();
        let apport = Apport {
            messages: vec![message("m1"), message("m1")],
            ..Default::default()
        };
        assert!(
            s.importer_projet("Raté", vec![], &p, apport, |_| Ok(()))
                .is_err()
        );
        drop(p);
        assert_eq!(s.list_projects().unwrap().len(), 1);
        let restes: Vec<_> = fs::read_dir(d.path())
            .unwrap()
            .filter_map(|e| Some(e.ok()?.file_name().to_string_lossy().into_owned()))
            .collect();
        assert_eq!(restes, [info.id]);
    }
}
