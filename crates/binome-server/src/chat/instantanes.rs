//! Garder l'état d'un agent et en repartir (`docs/contexte.md`). Un
//! instantané est un résumé de passation que l'humain demande : aucun harness
//! ne sait rouvrir deux fois une même session, un résumé si.

use binome_core::Actor;
use binome_core::protocol::MessageStatus;
use binome_langue::{dire, tr};
use binome_store::ProjectAgent;
use time::OffsetDateTime;

use super::agents::free_name;
use super::contexte::Control;
use super::{Chat, Instance, MAIN_CHANNEL, Runtime, new_message, securite};

impl Chat {
    /// L'agent écrit un résumé de son travail, entre deux tours ; sa session
    /// continue. `fil` : celui où il travaille ; `None` : le principal.
    pub(crate) fn instantane(&self, agent_id: &str, fil: Option<&str>) -> Result<(), String> {
        let agent = self.agent(agent_id)?;
        let qui = self.dans_le_fil(&agent.id, fil)?;
        let mut st = self.inner.state.lock().unwrap();
        self.inner.request(&mut st, &qui, Control::Snapshot);
        Ok(())
    }

    /// Fait repartir d'un résumé l'agent qui l'a écrit, ou un `nouveau` qui
    /// lui ressemble, dans le fil principal. Rend son nom.
    pub(crate) fn repartir(
        &self,
        passation: &str,
        nouveau: bool,
        fil: Option<&str>,
    ) -> Result<String, String> {
        let resume = self
            .inner
            .journal
            .lock()
            .unwrap()
            .handoff(passation)
            .map_err(|e| e.to_string())?
            .ok_or(tr!("Ce résumé n'existe plus."))?;
        let mut agent = self.agent(&resume.agent_id)?;
        let mut qui = self.dans_le_fil(&agent.id, fil.filter(|_| !nouveau))?;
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
                        spawned_by: None,
                        based_on: None,
                        ..modele.clone()
                    };
                    p.agents.push(agent.clone());
                })
                .map_err(|e| e.to_string())?;
            self.inner.emit_agents(&info.agents);
            qui = Instance::principale(&agent.id);
        }
        let rt = st.agents.entry(qui.clone()).or_insert_with(Runtime::new);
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
            self.inner.publish_context(&mut st, &qui, None);
        }
        let texte = if nouveau {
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
        };
        let dit = new_message(&Actor::system(), qui.fil(), &texte, MessageStatus::Done);
        self.inner.post(&mut st, dit);
        Ok(agent.name)
    }

    /// Cet agent dans ce fil, s'il y travaille.
    fn dans_le_fil(&self, agent: &str, fil: Option<&str>) -> Result<Instance, String> {
        let fil = fil.unwrap_or(MAIN_CHANNEL);
        let dedans = fil == MAIN_CHANNEL
            || self
                .inner
                .find_channel(fil)
                .is_some_and(|c| c.members.iter().any(|m| m == agent));
        dedans
            .then(|| Instance::new(agent, fil))
            .ok_or(tr!("Cet agent ne travaille pas dans ce fil.").into())
    }

    /// Un agent du projet, si l'on peut le faire travailler.
    fn agent(&self, agent_id: &str) -> Result<ProjectAgent, String> {
        let project = self.project().ok_or(tr!("Projet illisible."))?;
        if project.archived {
            return Err(dire(securite::ARCHIVED_TEXT).into());
        }
        project
            .agents
            .into_iter()
            .find(|a| a.id == agent_id)
            .ok_or(tr!("Cet agent n'est plus dans le projet.").into())
    }
}
