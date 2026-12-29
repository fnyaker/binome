//! Garder l'état d'un agent et en repartir (`docs/contexte.md`). Un
//! instantané est un résumé de passation que l'humain demande : aucun harness
//! ne sait rouvrir deux fois une même session, un résumé si.

use binome_langue::tr;
use binome_store::ProjectAgent;
use time::OffsetDateTime;

use super::contexte::Control;
use super::subagents::free_name;
use super::{Chat, Runtime, securite};

impl Chat {
    /// L'agent écrit un résumé de son travail, entre deux tours ; sa session
    /// continue.
    pub(crate) fn instantane(&self, agent_id: &str) -> Result<(), String> {
        let agent = self.agent(agent_id)?;
        let mut st = self.inner.state.lock().unwrap();
        self.inner.request(&mut st, &agent, Control::Snapshot);
        Ok(())
    }

    /// Fait repartir d'un résumé l'agent qui l'a écrit, ou un `nouveau` qui
    /// lui ressemble. Rend son nom.
    pub(crate) fn repartir(&self, passation: &str, nouveau: bool) -> Result<String, String> {
        let resume = self
            .inner
            .journal
            .lock()
            .unwrap()
            .handoff(passation)
            .map_err(|e| e.to_string())?
            .ok_or(tr!("Ce résumé n'existe plus."))?;
        let mut agent = self.agent(&resume.agent_id)?;
        let mut st = self.inner.state.lock().unwrap();
        if nouveau {
            let modele = agent.clone();
            let info = self
                .inner
                .store
                .update_project(&self.inner.project_id, |p| {
                    agent = ProjectAgent {
                        id: binome_core::new_id(),
                        name: free_name(&p.agents, modele.name.trim()),
                        duplicable: false,
                        spawned_by: None,
                        based_on: None,
                        ..modele.clone()
                    };
                    p.agents.push(agent.clone());
                })
                .map_err(|e| e.to_string())?;
            self.inner.emit_agents(&info.agents);
        }
        let rt = st
            .agents
            .entry(agent.id.clone())
            .or_insert_with(Runtime::new);
        if rt.running {
            return Err(tr!(
                "« {} » travaille : attends la fin de son tour, ou arrête-le.",
                agent.name
            ));
        }
        let ouverte = rt.session.take().is_some();
        rt.handoff = Some(resume.text);
        rt.oubli = Some(OffsetDateTime::now_utc());
        if ouverte {
            self.inner.publish_context(&mut st, &agent.id, None);
        }
        self.inner.post_system(
            &mut st,
            &if nouveau {
                tr!(
                    "« {} » repart d'un instantané de « {} » : il l'aura à son prochain message.",
                    agent.name,
                    resume.agent_name
                )
            } else {
                tr!(
                    "« {} » repart d'un instantané : il l'aura à son prochain message.",
                    agent.name
                )
            },
        );
        Ok(agent.name)
    }

    /// Un agent du projet, si l'on peut le faire travailler.
    fn agent(&self, agent_id: &str) -> Result<ProjectAgent, String> {
        let project = self.project().ok_or(tr!("Projet illisible."))?;
        if project.archived {
            return Err(securite::ARCHIVED_TEXT.into());
        }
        project
            .agents
            .into_iter()
            .find(|a| a.id == agent_id)
            .ok_or(tr!("Cet agent n'est plus dans le projet.").into())
    }
}
