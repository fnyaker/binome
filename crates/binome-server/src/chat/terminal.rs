//! Où s'ouvre un terminal de l'humain (voir `docs/terminal.md`) : le conteneur
//! du projet, le même que celui des recettes, ou celui d'un agent qui tourne.

use std::sync::Arc;

use binome_agents::acp::AcpCommand;
use binome_agents::container::{self, Runtime as Engine};
use binome_core::recettes::{Recette, Recettes};
use binome_langue::tr;

use super::recettes::Lancement;
use super::{CONTAINER_WORKDIR, Chat, Instance};

/// Ce que lance un terminal dans un conteneur : bash s'il y est.
const SHELL: &str = "export TERM=xterm-256color COLORTERM=truecolor; command -v bash >/dev/null 2>&1 && exec bash -l; exec sh -l";

/// Le conteneur d'un agent, tant que sa session tourne.
#[derive(Clone)]
pub(crate) struct ConteneurAgent {
    pub(crate) agent: String,
    pub(crate) nom: String,
    moteur: Engine,
    conteneur: String,
    /// Tant qu'il vit, la session ne se ferme pas faute de travail.
    _tenu: Arc<()>,
}

/// Un nom de fichier, d'après l'id d'une carte.
fn sur(id: &str) -> String {
    id.chars().filter(char::is_ascii_alphanumeric).collect()
}

impl ConteneurAgent {
    /// La commande qui y ouvre un terminal, et celle qui l'y ferme : couper la
    /// première laisserait le shell tourner dans le conteneur.
    pub(crate) fn commandes(&self, carte: &str) -> (AcpCommand, AcpCommand) {
        let pid = format!("/tmp/.binome-terminal-{}", sur(carte));
        let ouvrir = format!("echo $$ > {pid}; {SHELL}");
        let fermer = format!(
            "p=$(cat {pid}) || exit 0; rm -f {pid}; kill -HUP -- -$p 2>/dev/null; sleep 1; kill -KILL -- -$p 2>/dev/null; true"
        );
        let dans = |script: &str| {
            let mots = ["sh", "-c", script];
            container::exec_command(&self.moteur, &self.conteneur, CONTAINER_WORKDIR, &mots)
        };
        (container::avec_terminal(dans(&ouvrir)), dans(&fermer))
    }
}

impl Chat {
    /// Un shell dans un conteneur neuf du projet : l'image, le réseau, les
    /// dossiers et les secrets d'une recette lancée par l'humain.
    pub(crate) async fn terminal_du_projet(
        &self,
        recettes: &Recettes,
        ports: &[u16],
        etape: impl Fn(&str),
    ) -> Result<Lancement, String> {
        let shell = Recette {
            commande: SHELL.into(),
            ..Recette::default()
        };
        let mut l = self
            .preparer_recette(recettes, &shell, None, None, ports, etape)
            .await?;
        if l.retirer.is_none() {
            return Err(tr!("Le projet n'a pas de conteneur.").into());
        }
        l.programme = container::avec_terminal(l.programme);
        Ok(l)
    }

    /// Les conteneurs des agents en marche, dans l'ordre du projet.
    pub(crate) fn conteneurs_des_agents(&self) -> Vec<ConteneurAgent> {
        let inner = &self.inner;
        let Ok(projet) = inner.store.project(&inner.project_id) else {
            return Vec::new();
        };
        let st = inner.state.lock().unwrap();
        let de = |(a, qui): (&binome_store::ProjectAgent, Instance)| {
            let s = st.agents.get(&qui)?.session.as_ref()?;
            Some(ConteneurAgent {
                moteur: s.chez.as_ref().filter(|_| s.session.is_alive())?.moteur(),
                conteneur: s.conteneur.clone()?,
                _tenu: s.tenu.clone(),
                agent: qui.cle(),
                nom: inner.nom_complet(&a.name, &qui),
            })
        };
        let tous = projet.agents.iter();
        tous.flat_map(|a| st.instances_de(&a.id).into_iter().map(move |i| (a, i)))
            .filter_map(de)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_agents::container::RuntimeKind;

    #[test]
    fn a_terminal_in_an_agent_container_is_closed_from_inside() {
        let c = ConteneurAgent {
            agent: "a1".into(),
            nom: "Ada".into(),
            moteur: Engine::new(RuntimeKind::Podman, "/bin/podman".into()),
            conteneur: "binome-p-a1".into(),
            _tenu: Arc::default(),
        };
        let (ouvrir, fermer) = c.commandes("7@12;rm -rf");
        assert_eq!(ouvrir.args[..4], ["exec", "-i", "-t", "-w"]);
        assert_eq!(ouvrir.args[4..8], ["/projet", "binome-p-a1", "sh", "-c"]);
        let pid = "/tmp/.binome-terminal-712rmrf";
        assert!(ouvrir.args[8].starts_with(&format!("echo $$ > {pid}; export TERM")));
        assert!(!fermer.args.contains(&"-t".to_string()));
        assert!(fermer.args[7].starts_with(&format!("p=$(cat {pid}) || exit 0;")));
    }
}
