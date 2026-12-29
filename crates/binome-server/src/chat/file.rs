//! La file des instances : un agent ne travaille que dans tant de fils à la fois
//! (`ProjectAgent::instances`). Les autres attendent qu'un tour finisse, ceux à
//! qui l'humain a écrit d'abord.

use std::sync::Arc;
use std::time::Duration;

use binome_core::ActorKind;
use binome_core::protocol::AgentState;
use binome_langue::trn;

use super::{Chat, Inner, Instance, MAIN_CHANNEL, State};

/// Un fil où rien ne se passe depuis ce temps rend la mémoire de sa session.
pub(super) const REPOS: Duration = Duration::from_mins(30);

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

    pub(super) fn faire_attendre(&self, st: &mut State, qui: &Instance, nom: &str, max: usize) {
        st.numero += 1;
        let numero = st.numero;
        if let Some(rt) = st.agents.get_mut(qui) {
            rt.en_file.get_or_insert(numero);
        }
        let detail = trn!(
            max,
            "En attente : « {nom} » travaille déjà dans {n} fil, son maximum.",
            "En attente : « {nom} » travaille déjà dans {n} fils, son maximum."
        );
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

    /// Un tour vient de finir dans un fil : sa session se fermera s'il en reste
    /// là. Celle du fil principal reste ouverte.
    pub(super) fn veiller_au_repos(self: &Arc<Self>, qui: &Instance) {
        if qui.fil() == MAIN_CHANNEL {
            return;
        }
        let (moi, repos) = (Arc::downgrade(self), *self.repos.lock().unwrap());
        tokio::spawn(async move {
            tokio::time::sleep(repos).await;
            if let Some(moi) = moi.upgrade() {
                moi.fermer_les_sessions_au_repos(repos);
            }
        });
    }

    /// Ferme la session des fils au repos depuis `depuis` ; la suivante relira
    /// ce qui s'y est dit.
    fn fermer_les_sessions_au_repos(&self, depuis: Duration) {
        let mut st = self.state.lock().unwrap();
        for (qui, rt) in &mut st.agents {
            let repose = rt.repos.is_some_and(|r| r.elapsed() >= depuis);
            let sert = rt.session.as_ref().is_none_or(|s| sert(s, &s.tenu));
            if qui.fil() == MAIN_CHANNEL || rt.running || !repose || sert {
                continue;
            }
            rt.session = None;
            self.forget_session(qui, rt);
        }
    }
}

/// Quelqu'un d'autre se sert-il de cette session, ou de son conteneur ?
/// L'humain y a peut-être un terminal ouvert.
fn sert<T>(session: &Arc<T>, conteneur: &Arc<()>) -> bool {
    Arc::strong_count(session) > 1 || Arc::strong_count(conteneur) > 1
}

impl Chat {
    /// Ferme maintenant la session des fils au repos depuis `depuis`.
    #[doc(hidden)]
    pub fn fermer_les_sessions_au_repos(&self, depuis: Duration) {
        self.inner.fermer_les_sessions_au_repos(depuis);
    }

    /// Les fils qui finiront un tour garderont leur session ouverte ce temps.
    #[doc(hidden)]
    pub fn regler_le_repos(&self, repos: Duration) {
        *self.inner.repos.lock().unwrap() = repos;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_is_in_use_while_someone_else_holds_it_or_its_container() {
        let (session, conteneur) = (Arc::new("session"), Arc::new(()));
        assert!(!sert(&session, &conteneur));
        let autre = Arc::clone(&session);
        assert!(sert(&session, &conteneur));
        drop(autre);
        let _terminal = Arc::clone(&conteneur);
        assert!(sert(&session, &conteneur));
    }
}
