//! Agents dupliquables et sous-agents : qui peut faire quoi, et les outils
//! MCP `creer_sous_agent` et `tuer_sous_agent`.
//!
//! Un agent **ordinaire** (ni dupliquable ni sous-agent) crée des sous-agents
//! à partir des agents **dupliquables**, dans la limite de `subagentLimit`
//! vivants, et peut les tuer. Un dupliquable ou un sous-agent ne crée ni ne
//! tue personne : un sous-agent ne peut donc pas se multiplier. Les règles
//! sont décrites dans `docs/canevas-et-sous-agents.md`.

use binome_core::protocol::{MessageStatus, ServerMsg};
use binome_store::heritage::Workspace;
use binome_store::{ProjectAgent, ProjectInfo};

use super::{Chat, Inner, Instance, State, new_message};

/// Ce qu'un agent demande pour son sous-agent.
#[derive(Default)]
pub(crate) struct SousAgent<'a> {
    pub name: Option<&'a str>,
    pub role: Option<&'a str>,
    pub mission: Option<&'a str>,
    /// Dans sa propre copie ; absent : comme l'agent copié.
    pub copie: Option<bool>,
}

/// La place d'un agent dans le projet (rien à voir avec `docs/roles.md`), avec ce que sa consigne doit dire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Role {
    /// Ni dupliquable ni sous-agent : crée et tue des sous-agents.
    Ordinary {
        /// Les noms des agents dupliquables du projet.
        duplicables: Vec<String>,
        /// Nombre maximal de sous-agents vivants.
        limit: u32,
    },
    /// Des copies de lui peuvent être créées par les agents ordinaires.
    Duplicable,
    /// Créé par un autre agent, à partir d'un dupliquable.
    Subagent { creator: String, base: String },
    /// Créé par un flux, le temps d'une étape.
    Flux,
}

impl Role {
    pub(crate) fn of(agent: &ProjectAgent, agents: &[ProjectAgent], limit: u32) -> Role {
        if super::flux::est_jetable(agent) {
            return Role::Flux;
        }
        if agent.is_subagent() {
            return Role::Subagent {
                creator: name_of(agents, agent.spawned_by.as_deref()),
                base: name_of(agents, agent.based_on.as_deref()),
            };
        }
        if agent.duplicable {
            return Role::Duplicable;
        }
        Role::Ordinary {
            duplicables: agents
                .iter()
                .filter(|a| a.duplicable)
                .map(|a| a.name.trim().to_string())
                .collect(),
            limit,
        }
    }
}

/// Le nom de l'agent `id`, ou l'identifiant lui-même s'il n'existe plus.
fn name_of(agents: &[ProjectAgent], id: Option<&str>) -> String {
    let id = id.unwrap_or_default();
    agents
        .iter()
        .find(|a| a.id == id)
        .map_or(id, |a| a.name.trim())
        .to_string()
}

/// Un agent ordinaire : ni dupliquable ni sous-agent.
fn is_ordinary(agent: &ProjectAgent) -> bool {
    !agent.duplicable && !agent.is_subagent()
}

/// Ce qu'on ajoute à une ligne de `lister_agents` : le rôle de l'agent.
pub(crate) fn role_suffix(agent: &ProjectAgent, agents: &[ProjectAgent]) -> String {
    if super::flux::est_jetable(agent) {
        " — agent jetable d'un flux".into()
    } else if agent.is_subagent() {
        format!(
            " — sous-agent de {} (copie de {})",
            name_of(agents, agent.spawned_by.as_deref()),
            name_of(agents, agent.based_on.as_deref())
        )
    } else if agent.duplicable {
        " — dupliquable".into()
    } else {
        String::new()
    }
}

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

/// L'erreur de rôle d'un agent qui ne peut ni créer ni tuer de sous-agents,
/// ou `None` s'il le peut.
fn role_error(agent: &ProjectAgent) -> Option<&'static str> {
    if agent.is_subagent() {
        Some("Tu es un sous-agent : tu ne peux pas créer ni tuer de sous-agents.")
    } else if agent.duplicable {
        Some("Tu es dupliquable : tu ne peux pas créer ni tuer de sous-agents.")
    } else {
        None
    }
}

/// L'agent dupliquable `base` (nom, casse ignorée) dont `agent_id` peut créer
/// une copie, ou l'erreur que l'agent lit : rôle de l'appelant, puis base
/// inconnue, puis base non dupliquable.
fn spawn_base<'a>(
    project: &'a ProjectInfo,
    agent_id: &str,
    base: &str,
) -> Result<&'a ProjectAgent, String> {
    let me = project
        .agents
        .iter()
        .find(|a| a.id == agent_id)
        .ok_or("Tu ne fais plus partie du projet.")?;
    if let Some(error) = role_error(me) {
        return Err(error.into());
    }
    let wanted = base.trim().to_lowercase();
    let Some(base) = project
        .agents
        .iter()
        .find(|a| a.name.trim().to_lowercase() == wanted)
    else {
        return Err(format!(
            "Agent inconnu : « {} ». Utilise lister_agents pour connaître les noms.",
            base.trim()
        ));
    };
    if !base.duplicable {
        let names: Vec<_> = project
            .agents
            .iter()
            .filter(|a| a.duplicable)
            .map(|a| a.name.trim())
            .collect();
        let available = if names.is_empty() {
            "Aucun agent n'est dupliquable dans ce projet.".to_string()
        } else {
            format!("Dupliquables : {}.", names.join(", "))
        };
        return Err(format!(
            "« {} » n'est pas dupliquable. {available}",
            base.name.trim()
        ));
    }
    Ok(base)
}

impl Chat {
    /// Le nom de l'agent dupliquable `base` si `agent_id` peut en créer des
    /// copies (sans compter la limite, vue à la création).
    pub(crate) fn check_spawn(&self, agent_id: &str, base: &str) -> Result<String, String> {
        let (project, _) = self.caller(agent_id)?;
        spawn_base(&project, agent_id, base).map(|b| b.name.trim().to_string())
    }

    /// L'agent est-il ordinaire (donc autorisé à créer et tuer des sous-agents) ?
    pub(crate) fn is_ordinary(&self, agent_id: &str) -> bool {
        self.caller(agent_id)
            .ok()
            .and_then(|(project, _)| project.agents.into_iter().find(|a| a.id == agent_id))
            .is_some_and(|a| is_ordinary(&a))
    }

    /// Crée un sous-agent, copie de l'agent dupliquable `base`, et lui envoie
    /// la `mission` dans un canal privé s'il y en a une.
    pub(crate) fn tool_spawn(
        &self,
        qui: &Instance,
        base: &str,
        voulu: SousAgent<'_>,
    ) -> Result<String, String> {
        let SousAgent {
            name,
            role,
            mission,
            copie,
        } = voulu;
        let mut st = self.inner.state.lock().unwrap();
        if st.closed {
            return Err("Le projet est fermé.".into());
        }
        let (project, actor) = self.caller(qui)?;
        let base = spawn_base(&project, qui, base)?;
        let caller = project.agents.iter().find(|a| a.id == qui.agent());
        let limit = self
            .inner
            .effective(&project, caller.map(|a| &a.overrides))
            .subagent_limit;
        let alive = project
            .agents
            .iter()
            .filter(|a| a.spawned_by.as_deref() == Some(qui))
            .count();
        if alive >= limit as usize {
            return Err(format!(
                "Tu as déjà {alive} sous-agents (limite {limit}) : tue ceux qui ont fini avec tuer_sous_agent."
            ));
        }
        let base_name = base.name.trim().to_string();
        let role = role.map(|r| self.role_demande(base, r)).transpose()?;
        let name = match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(name) if name_taken(&project.agents, name) => {
                return Err(format!("Le nom « {name} » est déjà pris."));
            }
            Some(name) => name.to_string(),
            // Un sous-agent prend le nom de son rôle, sinon celui de son modèle.
            None => match &role {
                Some(r) if !name_taken(&project.agents, &r.name) => r.name.trim().to_string(),
                Some(r) => free_name(&project.agents, r.name.trim()),
                None => free_name(&project.agents, &base_name),
            },
        };
        let mut overrides = base.overrides.clone();
        if let Some(oui) = copie {
            overrides.workspace = Some(if oui {
                Workspace::Copy
            } else {
                Workspace::Shared
            });
        }
        let mut copy = ProjectAgent {
            id: binome_core::new_id(),
            name: name.clone(),
            harness: base.harness.clone(),
            model: base.model.clone(),
            effort: base.effort.clone(),
            machine: base.machine.clone(),
            role: role
                .as_ref()
                .map_or_else(|| base.role.clone(), |r| Some(r.id.clone())),
            duplicable: false,
            spawned_by: Some(qui.to_string()),
            based_on: Some(base.id.clone()),
            folders: base.folders.clone(),
            mcp: base.mcp.clone(),
            overrides,
        };
        if let Some(modele) = role.as_ref().and_then(|r| r.advised.as_ref()) {
            modele.donner(&mut copy);
        }
        let info = self
            .inner
            .store
            .update_project(&self.inner.project_id, |p| p.agents.push(copy.clone()))
            .map_err(|e| format!("Création impossible : {e}"))?;
        self.inner.emit_agents(&info.agents);
        self.inner.post_system(
            &mut st,
            &format!(
                "{} a créé le sous-agent « {name} » (copie de {base_name}).",
                actor.name.trim()
            ),
        );
        let mut answer = format!("Sous-agent « {name} » créé à partir de « {base_name} ».");
        if let Some(mission) = mission.filter(|m| !m.trim().is_empty()) {
            let members = [copy.id.clone()];
            let (channel, _) = self
                .inner
                .open_channel((qui, Some(qui.fil())), None, &members, true)
                .map_err(|e| format!("Sous-agent créé, mais pas la mission : {e}"))?;
            let mut message = new_message(&actor, &channel.id, mission, MessageStatus::Done);
            message.thread = qui.ailleurs_que(&channel.id);
            self.inner.post(&mut st, message);
            answer.push_str(&format!(
                " Mission envoyée dans le canal « {} ».",
                channel.name
            ));
        }
        Ok(answer)
    }

    /// Tue le sous-agent désigné par son nom ou son id.
    pub(crate) fn tool_kill(&self, agent_id: &str, target: &str) -> Result<String, String> {
        let (project, actor) = self.caller(agent_id)?;
        let me = project
            .agents
            .iter()
            .find(|a| a.id == agent_id)
            .ok_or("Tu ne fais plus partie du projet.")?;
        if let Some(error) = role_error(me) {
            return Err(error.into());
        }
        let wanted = target.trim().to_lowercase();
        let found = project
            .agents
            .iter()
            .find(|a| a.id == target.trim() || a.name.trim().to_lowercase() == wanted)
            .filter(|a| a.is_subagent());
        let Some(victim) = found else {
            return Err(format!(
                "« {} » n'est pas un sous-agent : tu ne peux tuer que des sous-agents.",
                target.trim()
            ));
        };
        self.kill_agent(actor.name.trim(), &victim.id)?;
        Ok(format!("Sous-agent « {} » tué.", victim.name.trim()))
    }

    /// L'humain tue un sous-agent. Un sous-agent n'en crée pas : il n'y en a
    /// pas d'autres à arrêter avec lui.
    pub(crate) fn tuer_sous_agent(&self, humain: &str, agent_id: &str) -> Result<(), String> {
        let sous_agent = self
            .project()
            .and_then(|p| p.agents.into_iter().find(|a| a.id == agent_id))
            .is_some_and(|a| a.is_subagent());
        if !sous_agent {
            return Err(
                "Seul un sous-agent se tue ; un agent se retire dans les réglages du projet."
                    .into(),
            );
        }
        let humain = humain.trim();
        self.kill_agent(
            if humain.is_empty() {
                "L'humain"
            } else {
                humain
            },
            agent_id,
        )
    }

    /// Tue un agent : sa tâche est interrompue, sa session arrêtée, son
    /// message en cours annulé, sa file vidée, et il quitte le projet.
    /// `killer` est le nom de celui qui le tue (pour le message système).
    pub(crate) fn kill_agent(&self, killer: &str, agent_id: &str) -> Result<(), String> {
        let mut st = self.inner.state.lock().unwrap();
        if st.closed {
            return Err("Le projet est fermé.".into());
        }
        let name = self
            .inner
            .store
            .project(&self.inner.project_id)
            .ok()
            .and_then(|p| p.agents.into_iter().find(|a| a.id == agent_id))
            .map(|a| a.name.trim().to_string())
            .ok_or("Cet agent n'existe plus.")?;
        let info = self
            .inner
            .store
            .update_project(&self.inner.project_id, |p| {
                p.agents.retain(|a| a.id != agent_id);
                p.pauses.remove(agent_id);
            })
            .map_err(|e| format!("Suppression impossible : {e}"))?;
        for qui in st.instances_de(agent_id) {
            self.inner.stop_runtime(&mut st, &qui);
        }
        self.inner.emit_agents(&info.agents);
        self.inner.post_system(
            &mut st,
            &format!("{killer} a tué le sous-agent « {name} »."),
        );
        drop(st);
        self.inner.trier_copies();
        Ok(())
    }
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
            duplicable: false,
            spawned_by: None,
            based_on: None,
            folders: None,
            mcp: None,

            overrides: Default::default(),
        }
    }

    fn team() -> Vec<ProjectAgent> {
        let mut base = agent("b", " Ouvrier ");
        base.duplicable = true;
        let mut copy = agent("c", "Ouvrier 2");
        copy.spawned_by = Some("a".into());
        copy.based_on = Some("b".into());
        vec![agent("a", "Chef"), base, copy]
    }

    #[test]
    fn the_role_comes_from_the_agent_definition() {
        let agents = team();
        assert_eq!(
            Role::of(&agents[0], &agents, 4),
            Role::Ordinary {
                duplicables: vec!["Ouvrier".into()],
                limit: 4
            }
        );
        assert_eq!(Role::of(&agents[1], &agents, 4), Role::Duplicable);
        assert_eq!(
            Role::of(&agents[2], &agents, 4),
            Role::Subagent {
                creator: "Chef".into(),
                base: "Ouvrier".into()
            }
        );
        // Celui d'un flux n'a pas de créateur à qui rendre compte.
        let mut jetable = agent("j", "Ouvrier 3");
        jetable.spawned_by = Some("flux:e1".into());
        assert_eq!(Role::of(&jetable, &agents, 4), Role::Flux);
        assert_eq!(role_suffix(&jetable, &agents), " — agent jetable d'un flux");
        // Un créateur qui n'existe plus est nommé par son identifiant.
        let orphan = &agents[2];
        assert_eq!(
            Role::of(orphan, &agents[1..], 4),
            Role::Subagent {
                creator: "a".into(),
                base: "Ouvrier".into()
            }
        );
    }

    #[test]
    fn only_an_ordinary_agent_is_ordinary() {
        let agents = team();
        assert!(is_ordinary(&agents[0]));
        assert!(!is_ordinary(&agents[1]));
        assert!(!is_ordinary(&agents[2]));
    }

    #[test]
    fn role_errors_name_the_role() {
        let agents = team();
        assert_eq!(role_error(&agents[0]), None);
        assert_eq!(
            role_error(&agents[1]),
            Some("Tu es dupliquable : tu ne peux pas créer ni tuer de sous-agents.")
        );
        assert_eq!(
            role_error(&agents[2]),
            Some("Tu es un sous-agent : tu ne peux pas créer ni tuer de sous-agents.")
        );
    }

    #[test]
    fn the_agent_list_shows_roles() {
        let agents = team();
        assert_eq!(role_suffix(&agents[0], &agents), "");
        assert_eq!(role_suffix(&agents[1], &agents), " — dupliquable");
        assert_eq!(
            role_suffix(&agents[2], &agents),
            " — sous-agent de Chef (copie de Ouvrier)"
        );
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
