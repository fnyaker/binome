//! Une instance : un agent dans un de ses fils (voir `docs/fils.md`). Elle a sa
//! session, sa file, ses demandes et sa copie de travail ; ce qui se règle
//! (modèle, droits, pause, budget) reste à l'agent.

use std::ops::Deref;

use binome_core::ActorKind;
use binome_core::protocol::{AgentState, Channel, ChatMessage};

use super::MAIN_CHANNEL;

/// Se lit comme l'id de l'agent partout où le fil ne compte pas.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Instance {
    agent: String,
    fil: String,
}

/// Entre l'agent et le fil, dans une clé : aucun des deux ids n'en contient.
const ENTRE: char = '@';

impl Instance {
    pub(crate) fn new(agent: &str, fil: &str) -> Self {
        Self {
            agent: agent.into(),
            fil: fil.into(),
        }
    }

    /// L'agent dans le fil principal.
    pub(crate) fn principale(agent: &str) -> Self {
        Self::new(agent, MAIN_CHANNEL)
    }

    /// Celle qui a écrit ce message ; `None` : il n'est pas d'un agent.
    pub(crate) fn auteur(m: &ChatMessage) -> Option<Self> {
        (m.author_kind == ActorKind::Agent).then(|| Self::new(&m.author_id, m.author_thread()))
    }

    pub(crate) fn agent(&self) -> &str {
        &self.agent
    }

    pub(crate) fn fil(&self) -> &str {
        &self.fil
    }

    /// Son fil, s'il n'est pas celui-ci : d'où vient ce qu'elle y écrit.
    pub(super) fn ailleurs_que(&self, fil: &str) -> Option<String> {
        (self.fil != fil).then(|| self.fil.clone())
    }

    /// Un seul mot pour ranger ce qui est à elle : l'id de l'agent dans le fil
    /// principal, comme avant les fils.
    pub(crate) fn cle(&self) -> String {
        if self.fil == MAIN_CHANNEL {
            self.agent.clone()
        } else {
            format!("{}{ENTRE}{}", self.agent, self.fil)
        }
    }

    /// L'inverse de [`Instance::cle`].
    pub(crate) fn de_cle(cle: &str) -> Self {
        match cle.split_once(ENTRE) {
            Some((agent, fil)) => Self::new(agent, fil),
            None => Self::principale(cle),
        }
    }
}

impl Deref for Instance {
    type Target = str;

    fn deref(&self) -> &str {
        &self.agent
    }
}

/// L'agent qui a ouvert ce fil, là où il l'a fait ; `None` : l'humain, un flux.
pub(super) fn ouvreur(fil: &Channel) -> Option<Instance> {
    let parent = fil.parent.as_deref()?;
    Some(Instance::new(&fil.created_by, parent))
}

/// Cet agent peut-il lire ce fil et y écrire ?
pub(super) fn en_est(fil: &Channel, agent: &str) -> bool {
    fil.members.iter().any(|m| m == agent) || ouvreur(fil).is_some_and(|o| o.agent == agent)
}

impl super::Inner {
    /// Le nom d'un agent, et celui de son fil s'il n'est pas dans le principal.
    pub(super) fn nom_complet(&self, agent: &str, qui: &Instance) -> String {
        if qui.fil() == MAIN_CHANNEL {
            return agent.into();
        }
        match self.find_channel(qui.fil()) {
            Some(fil) => format!("{agent} ({})", fil.name),
            None => agent.into(),
        }
    }
}

/// Ce que l'humain doit voir d'abord, de l'état d'un agent dans tous ses fils.
fn urgence(etat: AgentState) -> u8 {
    match etat {
        AgentState::Idle => 0,
        AgentState::Starting => 1,
        AgentState::Thinking => 2,
        AgentState::Error => 3,
        AgentState::NeedsAuth => 4,
        AgentState::Waiting => 5,
    }
}

impl super::State {
    /// L'état d'un agent, tous ses fils confondus.
    pub(super) fn etat_de(&self, agent: &str) -> AgentState {
        self.agents
            .iter()
            .filter(|(i, _)| i.agent() == agent)
            .map(|(_, rt)| rt.state)
            .max_by_key(|e| urgence(*e))
            .unwrap_or(AgentState::Idle)
    }

    /// Dans combien de fils il a un tour en cours.
    pub(super) fn au_travail(&self, agent: &str) -> usize {
        let toutes = self.agents.iter();
        toutes
            .filter(|(i, rt)| i.agent() == agent && rt.running)
            .count()
    }

    /// Les instances d'un agent, dans tous ses fils.
    pub(super) fn instances_de(&self, agent: &str) -> Vec<Instance> {
        let siennes = self.agents.keys().filter(|i| i.agent() == agent);
        siennes.cloned().collect()
    }

    /// Celle qu'un message attend, sinon celle du fil principal : pour ce qui
    /// se décide pour tout l'agent.
    pub(super) fn qui_attend(&self, agent: &str) -> Instance {
        self.instances_de(agent)
            .into_iter()
            .find(|i| !self.agents[i].pending.is_empty())
            .unwrap_or_else(|| Instance::principale(agent))
    }
}

/// Raccourci des tests : l'instance d'une clé.
#[cfg(test)]
pub(crate) fn inst(cle: &str) -> Instance {
    Instance::de_cle(cle)
}

#[cfg(test)]
impl From<&str> for Instance {
    fn from(cle: &str) -> Self {
        Self::de_cle(cle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_instance_has_one_word_that_reads_back() {
        let principale = Instance::principale("a1");
        assert_eq!(principale.cle(), "a1");
        let ailleurs = Instance::new("a1", "c1");
        assert_eq!(ailleurs.cle(), "a1@c1");
        for i in [principale, ailleurs] {
            assert_eq!(Instance::de_cle(&i.cle()), i);
            assert_eq!((&*i, i.agent()), ("a1", "a1"));
        }
    }

    #[test]
    fn the_most_pressing_state_speaks_for_the_agent() {
        let etats = [
            AgentState::Idle,
            AgentState::Starting,
            AgentState::Thinking,
            AgentState::Error,
            AgentState::NeedsAuth,
            AgentState::Waiting,
        ];
        assert!(etats.is_sorted_by(|a, b| urgence(*a) < urgence(*b)));
    }

    #[tokio::test]
    async fn an_agent_is_seen_through_its_own_threads() {
        let dir = tempfile::tempdir().unwrap();
        let (chat, _, _) = super::super::tests::chat_in(dir.path(), vec![]);
        let mut st = chat.inner.state.lock().unwrap();
        for (cle, etat) in [
            ("a1", AgentState::Idle),
            ("a1@c1", AgentState::Error),
            ("a1@c2", AgentState::Thinking),
            ("a2@c1", AgentState::Waiting),
        ] {
            let mut rt = super::super::Runtime::new();
            rt.state = etat;
            st.agents.insert(inst(cle), rt);
        }
        assert_eq!(st.etat_de("a1"), AgentState::Error);
        assert_eq!(st.etat_de("a2"), AgentState::Waiting);
        assert_eq!(st.etat_de("a3"), AgentState::Idle);

        // Rien ne l'attend : le fil principal. Sinon, là où on l'attend.
        assert_eq!(st.qui_attend("a2"), inst("a2"));
        let message = super::super::new_message(
            &binome_core::Actor::system(),
            "c2",
            "x",
            binome_core::protocol::MessageStatus::Done,
        );
        let rt = st.agents.get_mut(&inst("a1@c2")).unwrap();
        rt.pending.push(message);
        assert_eq!(st.qui_attend("a1"), inst("a1@c2"));
    }

    #[test]
    fn what_comes_from_another_thread_names_it() {
        let i = Instance::new("a1", "c1");
        assert_eq!(i.ailleurs_que("c1"), None);
        assert_eq!(i.ailleurs_que("fil").as_deref(), Some("c1"));
    }

    #[test]
    fn a_thread_opened_by_an_agent_is_followed_from_where_it_was() {
        let mut fil = Channel {
            id: "c1".into(),
            name: "Revue".into(),
            members: vec!["a2".into()],
            created_by: "a1".into(),
            at: String::new(),
            parent: Some("c0".into()),
            settings: Default::default(),
            closed: false,
        };
        assert_eq!(ouvreur(&fil), Some(Instance::new("a1", "c0")));
        assert!(en_est(&fil, "a1") && en_est(&fil, "a2") && !en_est(&fil, "a3"));
        // Ouvert par l'humain : ceux qui y travaillent, seuls.
        fil.parent = None;
        assert_eq!(ouvreur(&fil), None);
        assert!(!en_est(&fil, "a1"));
    }
}
