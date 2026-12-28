//! La file des instances : un agent ne travaille que dans tant de fils à la fois
//! (`ProjectAgent::instances`). Les autres attendent qu'un tour finisse, ceux à
//! qui l'humain a écrit d'abord.

use std::sync::Arc;

use binome_core::ActorKind;
use binome_core::protocol::AgentState;

use super::{Inner, Instance, State};

impl Inner {
    /// Dans combien de fils cet agent travaille au plus à la fois.
    fn au_plus(&self, agent: &str) -> Option<(String, usize)> {
        let project = self.store.project(&self.project_id).ok()?;
        let agent = project.agents.iter().find(|a| a.id == agent)?;
        let max = agent.instances(self.est_local(agent));
        Some((agent.name.trim().to_string(), max as usize))
    }

    /// Lance la tâche d'un agent dans un fil, s'il a de quoi faire et n'en a
    /// pas déjà une ; dans assez de fils déjà, celui-ci attend.
    pub(super) fn reveiller(self: &Arc<Self>, st: &mut State, qui: &Instance) {
        let closed = st.closed;
        let Some(rt) = st.agents.get(qui) else {
            return;
        };
        if closed || rt.running || (rt.pending.is_empty() && rt.control.is_none()) {
            return;
        }
        let occupes = st.au_travail(qui.agent());
        if occupes > 0
            && let Some((nom, max)) = self.au_plus(qui.agent())
            && occupes >= max
        {
            self.faire_attendre(st, qui, &nom, max);
            return;
        }
        let Some(rt) = st.agents.get_mut(qui) else {
            return;
        };
        rt.en_file = None;
        rt.running = true;
        let inner = Arc::clone(self);
        let id = qui.clone();
        rt.task = Some(tokio::spawn(async move { inner.run_agent(id).await }));
        self.revoir_les_files();
    }

    fn faire_attendre(&self, st: &mut State, qui: &Instance, nom: &str, max: usize) {
        st.numero += 1;
        let numero = st.numero;
        if let Some(rt) = st.agents.get_mut(qui) {
            rt.en_file.get_or_insert(numero);
        }
        let s = if max > 1 { "s" } else { "" };
        let detail =
            format!("En attente : « {nom} » travaille déjà dans {max} fil{s}, son maximum.");
        self.set_state(st, qui, AgentState::Starting, Some(detail));
    }

    /// Un fil de cet agent a fini : ceux qui attendaient repartent, autant
    /// qu'il y a de place.
    pub(super) fn relever(self: &Arc<Self>, st: &mut State, agent: &str) {
        let mut attendent: Vec<(bool, u64, Instance)> = st
            .agents
            .iter()
            .filter(|(i, _)| i.agent() == agent)
            .filter_map(|(i, rt)| {
                let humain = |m: &super::ChatMessage| m.author_kind == ActorKind::Human;
                let presse = rt.pending.iter().any(humain);
                Some((!presse, rt.en_file?, i.clone()))
            })
            .collect();
        attendent.sort_by_key(|(peut_attendre, numero, _)| (*peut_attendre, *numero));
        for (_, _, qui) in attendent {
            self.reveiller(st, &qui);
        }
    }
}
