//! Ce que la conversation donne au résumé (voir `resume`) : les demandes en
//! attente et l'état des agents, sans aucun texte de message ni de commande.

use binome_core::protocol::{AgentState, ApprovalKind, Pause};

use super::Chat;

/// Une demande qui attend l'humain.
pub(crate) struct EnAttente {
    pub(crate) id: String,
    pub(crate) message: String,
    pub(crate) agent: String,
    pub(crate) genre: ApprovalKind,
}

/// Un agent du projet.
pub(crate) struct EtatAgent {
    pub(crate) id: String,
    pub(crate) nom: String,
    pub(crate) etat: AgentState,
    pub(crate) pause: Option<Pause>,
}

impl Chat {
    pub(crate) fn en_attente(&self) -> Vec<EnAttente> {
        let infos: Vec<_> = {
            let st = self.inner.state.lock().unwrap();
            st.permissions.iter().map(|p| p.info.clone()).collect()
        };
        let une = |p: binome_core::protocol::Permission| EnAttente {
            agent: self.agent_name(&p.agent_id),
            id: p.request_id,
            message: p.message_id,
            genre: p.kind,
        };
        infos.into_iter().map(une).collect()
    }

    /// Bouge chaque fois qu'un agent change d'état.
    pub(crate) fn changements(&self) -> u64 {
        self.inner.state.lock().unwrap().changements
    }

    pub(crate) fn etats_agents(&self) -> Vec<EtatAgent> {
        let Some(projet) = self.project() else {
            return Vec::new();
        };
        let st = self.inner.state.lock().unwrap();
        let un = |a: &binome_store::ProjectAgent| EtatAgent {
            id: a.id.clone(),
            nom: a.name.clone(),
            etat: st.agents.get(&a.id).map_or(AgentState::Idle, |r| r.state),
            pause: projet.pauses.get(&a.id).copied(),
        };
        projet.agents.iter().map(un).collect()
    }
}
