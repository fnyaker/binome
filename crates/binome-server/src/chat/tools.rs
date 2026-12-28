//! Ce que les agents peuvent faire par les outils MCP de Binome : écrire,
//! ouvrir un canal, lire un canal, lister les canaux, les agents et les
//! dossiers (les outils du canevas sont dans [`super::canvas`], ceux des
//! sous-agents dans [`super::subagents`]).
//!
//! Chaque fonction renvoie le texte du résultat, ou le texte de l'erreur
//! (que l'agent lit, d'où des phrases complètes).

use binome_core::protocol::{Channel, MessageStatus};
use binome_core::{Actor, ActorKind};
use binome_store::ProjectInfo;

use super::instance::en_est;
use super::subagents::role_suffix;
use binome_store::ContainerPref;

use super::{CONTAINER_WORKDIR, Chat, Instance, MAIN_CHANNEL, folders_report, new_message};

/// Nombre de messages lus par défaut, et au plus.
pub const READ_DEFAULT: usize = 20;
pub const READ_MAX: usize = 100;

impl Chat {
    /// L'agent publie dans le fil ou dans un canal dont il est membre.
    pub(crate) fn tool_write(
        &self,
        qui: &Instance,
        channel: &str,
        text: &str,
    ) -> Result<String, String> {
        if text.trim().is_empty() {
            return Err("Le texte du message est vide.".into());
        }
        let (_, actor) = self.caller(qui)?;
        let mut st = self.inner.state.lock().unwrap();
        if st.closed {
            return Err("Le projet est fermé.".into());
        }
        let (id, name) = self.reachable(qui, channel)?;
        let mut message = new_message(&actor, &id, text, MessageStatus::Done);
        message.thread = qui.ailleurs_que(&id);
        self.inner.post(&mut st, message);
        Ok(format!("Message publié dans {name}."))
    }

    /// L'agent ouvre un canal avec les agents `names` (et lui-même), ou
    /// retrouve celui qui a exactement ces membres, et y publie `text`.
    /// Renvoie le nom du canal.
    pub(crate) fn tool_open(
        &self,
        qui: &Instance,
        names: &[String],
        text: &str,
        name: Option<&str>,
    ) -> Result<String, String> {
        if text.trim().is_empty() {
            return Err("Le texte du message est vide.".into());
        }
        let (project, actor) = self.caller(qui)?;
        let mut members = Vec::new();
        for wanted in names {
            let found = project
                .agents
                .iter()
                .find(|a| a.name.trim().to_lowercase() == wanted.trim().to_lowercase());
            let Some(found) = found else {
                return Err(format!(
                    "Agent inconnu : « {wanted} ». Utilise lister_agents pour connaître les noms."
                ));
            };
            if found.id != qui.agent() && !members.contains(&found.id) {
                members.push(found.id.clone());
            }
        }
        if members.is_empty() {
            return Err("Nomme au moins un autre agent que toi.".into());
        }
        let mut st = self.inner.state.lock().unwrap();
        if st.closed {
            return Err("Le projet est fermé.".into());
        }
        let (channel, _) = self
            .inner
            .open_channel((qui, Some(qui.fil())), name, &members, true)?;
        let mut message = new_message(&actor, &channel.id, text, MessageStatus::Done);
        message.thread = qui.ailleurs_que(&channel.id);
        self.inner.post(&mut st, message);
        Ok(channel.name)
    }

    /// Les `count` derniers messages du fil ou d'un canal dont l'agent est
    /// membre, une ligne `[heure] auteur : texte` chacun.
    pub(crate) fn tool_read(
        &self,
        agent_id: &str,
        channel: &str,
        count: usize,
    ) -> Result<String, String> {
        self.caller(agent_id)?;
        let (id, _) = self.reachable(agent_id, channel)?;
        let messages = self
            .inner
            .journal
            .lock()
            .unwrap()
            .recent_messages_in(&id, count.clamp(1, READ_MAX))
            .map_err(|e| format!("Lecture impossible : {e}"))?;
        // Un message encore en cours d'écriture n'est pas lisible.
        let lines: Vec<String> = messages
            .iter()
            .filter(|m| m.status != MessageStatus::Streaming)
            .map(|m| {
                let mut ligne = format!("[{}] {} : {}", clock(&m.at), m.author_name, m.text);
                if !m.images.is_empty() {
                    let noms = super::images::noms(&m.images);
                    ligne.push_str(&format!(" (images jointes : {noms})"));
                }
                ligne
            })
            .collect();
        if lines.is_empty() {
            return Ok("(aucun message)".into());
        }
        Ok(lines.join("\n"))
    }

    /// Le fil, et les canaux privés dont l'agent est membre.
    pub(crate) fn tool_channels(&self, agent_id: &str) -> Result<String, String> {
        let (project, _) = self.caller(agent_id)?;
        let mut lines = vec![format!(
            "- {MAIN_CHANNEL} : le fil commun, avec l'humain et tous les agents"
        )];
        for channel in self.inner.channels() {
            if en_est(&channel, agent_id) {
                lines.push(format!(
                    "- {} (id {}) : {}",
                    channel.name,
                    channel.id,
                    member_names(&project, &channel)
                ));
            }
        }
        Ok(lines.join("\n"))
    }

    /// Les agents du projet : nom, harness, modèle, au travail ou libre ;
    /// « (toi) » pour l'appelant.
    pub(crate) fn tool_agents(&self, qui: &Instance) -> Result<String, String> {
        let (project, _) = self.caller(qui)?;
        let st = self.inner.state.lock().unwrap();
        let mut lines: Vec<String> = project
            .agents
            .iter()
            .map(|a| {
                let model = a.model.as_deref().unwrap_or("modèle par défaut");
                let me = if a.id == qui.agent() { " (toi)" } else { "" };
                let metier = self
                    .inner
                    .role_de(a)
                    .map(|r| format!(", rôle {}", r.name.trim()))
                    .unwrap_or_default();
                let role = role_suffix(a, &project.agents);
                let etat = match st.au_travail(&a.id) {
                    _ if a.id == qui.agent() => "",
                    true => ", au travail",
                    _ => ", libre",
                };
                format!(
                    "- {} : harness {}, {model}{metier}{role}{etat}{me}",
                    a.name.trim(),
                    a.harness
                )
            })
            .collect();
        // Utile seulement à qui a de quoi créer un sous-agent.
        if self.is_ordinary(qui) && project.agents.iter().any(|a| a.duplicable) {
            lines.extend(self.ligne_des_roles());
        }
        Ok(lines.join("\n"))
    }

    /// Le dossier de travail et les dossiers supplémentaires de l'agent : ceux
    /// de sa session ouverte (ce qui est vraiment monté), sinon ceux que lui
    /// donneraient les réglages.
    pub(crate) fn tool_folders(&self, qui: &Instance) -> Result<String, String> {
        let (project, _) = self.caller(qui)?;
        let active = {
            let st = self.inner.state.lock().unwrap();
            st.agents.get(qui).and_then(|rt| rt.session.clone())
        };
        let (place, container) = match active {
            Some(active) => (active.key.place.clone(), active.key.container.is_some()),
            None => {
                let settings = self
                    .inner
                    .store
                    .settings()
                    .map_err(|e| format!("Réglages illisibles : {e}"))?;
                let agent = project
                    .agents
                    .iter()
                    .find(|a| a.id == qui.agent())
                    .ok_or("Tu ne fais plus partie du projet.")?;
                let place = self.inner.place_of(qui, &project, agent, &settings)?;
                let containers = settings
                    .effective(&project.overrides, Some(&agent.overrides))
                    .containers;
                (place, containers != ContainerPref::Off)
            }
        };
        let workdir = if container {
            CONTAINER_WORKDIR.to_string()
        } else {
            place.workdir.display().to_string()
        };
        Ok(folders_report(&workdir, &place.folders, container))
    }

    /// Le projet et l'agent qui appelle (qui doit encore en faire partie).
    pub(crate) fn caller(&self, agent_id: &str) -> Result<(ProjectInfo, Actor), String> {
        let project = self
            .inner
            .store
            .project(&self.inner.project_id)
            .map_err(|e| format!("Projet illisible : {e}"))?;
        let Some(agent) = project.agents.iter().find(|a| a.id == agent_id) else {
            return Err("Tu ne fais plus partie du projet.".into());
        };
        let actor = Actor {
            id: agent.id.clone(),
            name: agent.name.clone(),
            kind: ActorKind::Agent,
        };
        Ok((project, actor))
    }

    /// Le canal désigné (`fil`, un id ou un nom), s'il existe et si l'agent
    /// en est membre : son id et son nom.
    pub(super) fn reachable(
        &self,
        agent_id: &str,
        reference: &str,
    ) -> Result<(String, String), String> {
        let reference = reference.trim();
        if reference.to_lowercase() == MAIN_CHANNEL {
            return Ok((MAIN_CHANNEL.into(), MAIN_CHANNEL.into()));
        }
        let Some(channel) = self.inner.find_channel(reference) else {
            return Err(format!(
                "Canal introuvable : « {reference} ». Utilise lister_canaux pour voir les tiens."
            ));
        };
        if !en_est(&channel, agent_id) {
            return Err(format!("Tu n'es pas membre du canal « {} ».", channel.name));
        }
        Ok((channel.id, channel.name))
    }
}

/// Les noms des membres d'un canal, séparés par des virgules.
fn member_names(project: &ProjectInfo, channel: &Channel) -> String {
    channel
        .members
        .iter()
        .map(|id| {
            project
                .agents
                .iter()
                .find(|a| &a.id == id)
                .map_or(id.as_str(), |a| a.name.trim())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// L'heure (`hh:mm`, UTC) d'une date RFC 3339.
fn clock(at: &str) -> &str {
    at.get(11..16).unwrap_or(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_is_the_hour_and_minute_of_the_date() {
        assert_eq!(clock("2026-01-02T03:04:05Z"), "03:04");
        assert_eq!(clock("2026-01-02T23:59:59.123456789Z"), "23:59");
        assert_eq!(clock("hier"), "hier");
        assert_eq!(clock(""), "");
    }
}
