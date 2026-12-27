//! Remettre à des agents précis un message que Binome compose : la
//! notification du bouton « Notifier l'agent » (au nom de l'humain) et celle
//! d'une observation (au nom de Binome). Voir `docs/notifier.md`.

use binome_core::protocol::MessageStatus;
use binome_core::{Actor, ActorKind};
use binome_store::roles::Role;

use super::{Chat, MAIN_CHANNEL, new_message, securite};

/// Un agent du projet, vu par la file de tâches.
pub(crate) struct Poste {
    pub(crate) id: String,
    pub(crate) nom: String,
    /// Il travaille, ou a des messages en attente.
    pub(crate) occupe: bool,
    /// Il peut recevoir une tâche : ni occupé, ni en pause.
    pub(crate) libre: bool,
    role: Option<Role>,
}

impl Poste {
    /// A-t-il ce rôle, donné par son nom ou son id ?
    pub(crate) fn a_le_role(&self, role: &str) -> bool {
        let voulu = role.trim().to_lowercase();
        self.role
            .as_ref()
            .is_some_and(|r| r.id == role || r.name.trim().to_lowercase() == voulu)
    }
}

impl Chat {
    /// Les agents du projet, dans son ordre ; les sous-agents travaillent pour
    /// celui qui les a créés, la file ne les compte pas.
    pub(crate) fn postes(&self) -> Vec<Poste> {
        let Some(project) = self.project() else {
            return Vec::new();
        };
        let agents = project.agents.iter().filter(|a| a.spawned_by.is_none());
        agents
            .map(|a| {
                let occupe = self.is_busy(&a.id);
                Poste {
                    id: a.id.clone(),
                    nom: a.name.trim().to_string(),
                    occupe,
                    libre: !occupe && !project.pauses.contains_key(&a.id),
                    role: self.inner.role_de(a),
                }
            })
            .collect()
    }

    /// Publie `text` dans le fil au nom de `author` et le remet aux agents
    /// `agents` (des ids d'agents du projet), sans lire les mentions du
    /// texte : une note qui cite « @tous » ne réveille personne. Un message
    /// de l'humain compte comme les siens (il relance après un arrêt
    /// d'urgence, remet le garde-fou à zéro). Un message de Binome ne part
    /// pas après un arrêt d'urgence. Un projet archivé ne remet rien. Rend `true` si le message est publié.
    pub(crate) fn deliver(&self, author: &Actor, text: &str, agents: &[String]) -> bool {
        self.remettre(author, text, agents, false)
    }

    /// Comme [`Chat::deliver`], pour un message qu'un **agent** a provoqué
    /// (une tâche qu'il déplace en réveille un autre) : il compte dans le
    /// garde-fou des échanges entre agents (`relayLimit`).
    pub(crate) fn deliver_relais(&self, author: &Actor, text: &str, agents: &[String]) -> bool {
        self.remettre(author, text, agents, true)
    }

    fn remettre(&self, author: &Actor, text: &str, agents: &[String], relais: bool) -> bool {
        let inner = &self.inner;
        let mut st = inner.state.lock().unwrap();
        if st.closed {
            return false;
        }
        let human = author.kind == ActorKind::Human;
        if !human && st.halted {
            return false;
        }
        let Ok(project) = inner.store.project(&inner.project_id) else {
            return false;
        };
        if project.archived {
            if human && !st.archived_told {
                st.archived_told = true;
                inner.post_system(&mut st, securite::ARCHIVED_TEXT);
            }
            return false;
        }
        if human {
            st.relay_count = 0;
            st.relay_blocked = false;
            st.halted = false;
            st.human_name = author.name.clone();
        }
        if relais && !inner.relais_permis(&mut st, &project) {
            return false;
        }
        let mut message = new_message(author, MAIN_CHANNEL, text, MessageStatus::Done);
        message.text = inner.masque().mask(&message.text);
        inner.persist_new(&message);
        inner.emit(&binome_core::protocol::ServerMsg::Message {
            message: message.clone(),
        });
        for id in agents {
            inner.enqueue(&mut st, id, message.clone());
        }
        true
    }

    /// Ce que voit une carte de `createur` (absent : de l'humain) : le
    /// dossier de travail et les dossiers supplémentaires revérifiés — ceux
    /// que voit son agent, tous pour une carte de l'humain, aucun si l'agent
    /// n'est plus dans le projet (voir `docs/cartes.md` § 14).
    pub(crate) fn lieux_carte(
        &self,
        createur: Option<&str>,
    ) -> Result<(std::path::PathBuf, Vec<binome_store::folders::Checked>), String> {
        let inner = &self.inner;
        super::code::lieux(&inner.store, &inner.agents, &inner.project_id, createur)
    }

    /// Le programme `binome`, s'il est connu.
    pub(crate) fn programme(&self) -> Option<std::path::PathBuf> {
        self.inner.mcp.command()
    }

    /// Les secrets du projet ont été lus : ce qui se montre est masqué.
    pub(crate) fn masque_pret(&self) -> bool {
        let lu = &self.inner.masque_loaded;
        lu.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Les canaux privés du projet ; ceux d'un agent seulement, s'il est donné.
    pub(crate) fn canaux_prives(&self, agent: Option<&str>) -> Vec<String> {
        let canaux = self.inner.channels().into_iter();
        canaux
            .filter(|c| agent.is_none_or(|a| c.members.iter().any(|m| m == a)))
            .map(|c| c.id)
            .collect()
    }

    /// Les réglages effectifs d'un agent du projet.
    pub(crate) fn effective_agent(&self, agent_id: &str) -> Option<binome_store::Effective> {
        let project = self.project()?;
        let agent = project.agents.iter().find(|a| a.id == agent_id)?;
        Some(self.inner.effective(&project, Some(&agent.overrides)))
    }

    /// Les projets et les réglages sur le disque.
    pub(crate) fn store(&self) -> &binome_store::Store {
        &self.inner.store
    }

    /// Le projet, tel qu'il est enregistré.
    pub(crate) fn project(&self) -> Option<binome_store::ProjectInfo> {
        self.inner.store.project(&self.inner.project_id).ok()
    }

    /// Les réglages effectifs du projet (sans agent).
    pub(crate) fn effective_project(&self) -> Option<binome_store::Effective> {
        let project = self.project()?;
        Some(self.inner.effective(&project, None))
    }

    /// Le nom d'un agent du projet, ou son id s'il n'y est plus.
    pub(crate) fn agent_name(&self, agent_id: &str) -> String {
        self.project()
            .and_then(|p| p.agents.into_iter().find(|a| a.id == agent_id))
            .map_or(agent_id.to_string(), |a| a.name)
    }

    /// Un message de Binome dans le fil, que personne ne reçoit.
    pub(crate) fn say_system(&self, text: &str) {
        let mut st = self.inner.state.lock().unwrap();
        if !st.closed {
            self.inner.post_system(&mut st, text);
        }
    }

    /// Arrêt d'urgence en cours : rien ne repart seul.
    pub(crate) fn is_halted(&self) -> bool {
        self.inner.state.lock().unwrap().halted
    }

    /// L'agent travaille-t-il, ou a-t-il des messages en attente ?
    pub(crate) fn is_busy(&self, agent_id: &str) -> bool {
        self.inner
            .state
            .lock()
            .unwrap()
            .agents
            .get(agent_id)
            .is_some_and(|rt| rt.running || !rt.pending.is_empty())
    }

    /// Un agent du projet travaille-t-il, ou a-t-il des messages en attente ?
    pub(crate) fn quelqu_un_travaille(&self) -> bool {
        let st = self.inner.state.lock().unwrap();
        st.agents
            .values()
            .any(|rt| rt.running || !rt.pending.is_empty())
    }

    /// Le débit du bus des cartes (événements par seconde) d'un agent, ou du
    /// projet pour une carte de l'humain (réglage à trois niveaux).
    pub(crate) fn bus_rate(&self, agent_id: Option<&str>) -> u32 {
        let inner = &self.inner;
        let Ok(project) = inner.store.project(&inner.project_id) else {
            return binome_store::heritage::DEFAULT_BUS_RATE;
        };
        let agent = project
            .agents
            .iter()
            .find(|a| Some(a.id.as_str()) == agent_id);
        inner
            .effective(&project, agent.map(|a| &a.overrides))
            .bus_rate
    }

    /// Le délai des observations de l'agent (réglage à trois niveaux), en ms.
    pub(crate) fn observation_delay(&self, agent_id: &str) -> u32 {
        let inner = &self.inner;
        let Ok(project) = inner.store.project(&inner.project_id) else {
            return binome_store::heritage::DEFAULT_OBSERVATION_DELAY_MS;
        };
        let agent = project.agents.iter().find(|a| a.id == agent_id);
        inner
            .effective(&project, agent.map(|a| &a.overrides))
            .observation_delay
    }
}
