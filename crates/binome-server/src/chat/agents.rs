//! Les agents du projet : en ajouter, en retirer, arrêter ce qui tourne pour
//! eux.

use binome_core::protocol::{MessageStatus, ServerMsg};
use binome_store::ProjectAgent;

use super::{Chat, Inner, Instance, State};

/// Le nom d'une copie de `base` : « base 2 », « base 3 »… le premier libre.
/// Parmi les `n + 1` premiers noms, au plus `n` sont pris (un par agent).
pub(super) fn free_name(agents: &[ProjectAgent], base: &str) -> String {
    (2..=agents.len() + 2)
        .map(|n| format!("{base} {n}"))
        .find(|name| !name_taken(agents, name))
        .expect("moins de noms pris que de noms essayés")
}

/// Un agent porte-t-il déjà ce nom (casse et espaces de bord ignorés) ?
pub(super) fn name_taken(agents: &[ProjectAgent], name: &str) -> bool {
    agents
        .iter()
        .any(|a| a.name.trim().to_lowercase() == name.trim().to_lowercase())
}

impl Chat {
    /// Ajoute au projet les agents d'une option de modèle, sauf ceux dont le nom
    /// est déjà pris ; rend les noms ajoutés.
    pub(crate) fn ajouter_agents(
        &self,
        neufs: Vec<ProjectAgent>,
    ) -> binome_store::Result<Vec<String>> {
        if neufs.is_empty() {
            return Ok(Vec::new());
        }
        let mut noms = Vec::new();
        let info = self
            .inner
            .store
            .update_project(&self.inner.project_id, |p| {
                for a in neufs {
                    if !name_taken(&p.agents, &a.name) {
                        noms.push(a.name.clone());
                        p.agents.push(a);
                    }
                }
            })?;
        self.inner.emit_agents(&info.agents);
        Ok(noms)
    }
}

impl Inner {
    /// Diffuse la liste complète des agents du projet.
    pub(super) fn emit_agents(&self, agents: &[ProjectAgent]) {
        let agents = agents
            .iter()
            .filter_map(|a| serde_json::to_value(a).ok())
            .collect();
        self.emit(&ServerMsg::Agents { agents });
    }

    /// Arrête tout ce qui tourne pour un agent : sa tâche, sa session, son
    /// message en cours (qui passe à `cancelled`), ses demandes d'autorisation
    /// et sa file ; son état est oublié.
    pub(super) fn stop_runtime(&self, st: &mut State, qui: &Instance) {
        // La session s'arrête avec l'état retiré (le processus est tué à sa fermeture).
        if let Some(mut rt) = st.agents.remove(qui) {
            if let Some(task) = rt.task.take() {
                task.abort();
            }
            self.forget_session(qui, &mut rt);
        }
        let flying: Vec<String> = st
            .in_flight
            .iter()
            .filter(|(_, m)| Instance::auteur(m).as_ref() == Some(qui))
            .map(|(id, _)| id.clone())
            .collect();
        for id in flying {
            if let Some(mut message) = st.in_flight.remove(&id) {
                message.status = MessageStatus::Cancelled;
                self.persist_update(&message);
                self.emit(&ServerMsg::Message { message });
            }
        }
        self.drop_permissions_of(st, qui);
        st.attentes.retain(|_, a| a.agent != *qui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(id: &str, name: &str) -> ProjectAgent {
        ProjectAgent {
            id: id.into(),
            name: name.into(),
            harness: "opencode".into(),
            model: None,
            effort: None,
            machine: None,
            role: None,
            max_instances: None,
            efforts: None,
            options: Default::default(),
            spawned_by: None,
            based_on: None,
            folders: None,
            mcp: None,

            overrides: Default::default(),
        }
    }

    #[test]
    fn a_copy_takes_the_first_free_numbered_name() {
        let mut agents = vec![agent("a", "Ouvrier")];
        assert_eq!(free_name(&agents, "Ouvrier"), "Ouvrier 2");
        agents.push(agent("b", " ouvrier 2 "));
        assert_eq!(free_name(&agents, "Ouvrier"), "Ouvrier 3");
        agents.push(agent("c", "Ouvrier 4"));
        assert_eq!(free_name(&agents, "Ouvrier"), "Ouvrier 3");
        // Le dernier nom essayé peut être le seul libre.
        let taken = [agent("a", "Ouvrier 2")];
        assert_eq!(free_name(&taken, "Ouvrier"), "Ouvrier 3");
    }

    #[test]
    fn names_are_compared_without_case_or_edge_spaces() {
        let agents = vec![agent("a", " Rédacteur ")];
        assert!(name_taken(&agents, "rédacteur"));
        assert!(name_taken(&agents, " RÉDACTEUR "));
        assert!(!name_taken(&agents, "Rédacteur 2"));
    }
}
