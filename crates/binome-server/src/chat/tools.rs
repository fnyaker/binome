//! Ce que les agents peuvent faire par les outils MCP de Binome : écrire,
//! lire un fil, lister les fils, les agents et les dossiers (ouvrir et ranger un
//! fil sont dans [`super::fils`], les outils du canevas dans [`super::canvas`]).
//!
//! Chaque fonction renvoie le texte du résultat, ou le texte de l'erreur
//! (que l'agent lit, d'où des phrases complètes).

use binome_core::protocol::{Activity, Channel, ChatMessage, MessageStatus};
use binome_core::{Actor, ActorKind};
use binome_langue::{tr, trn};
use binome_store::{ProjectAgent, ProjectInfo};

use super::instance::en_est;
use binome_store::ContainerPref;

use super::{CONTAINER_WORKDIR, Chat, Instance, MAIN_CHANNEL, folders_report, new_message};

/// Nombre de messages lus par défaut, et au plus.
pub const READ_DEFAULT: usize = 20;
pub const READ_MAX: usize = 100;

/// Le texte d'un message ; d'un tour fini sans un mot, pourquoi il est vide.
fn dit_ou_rien(m: &ChatMessage) -> String {
    if !m.text.trim().is_empty() || !m.images.is_empty() || m.author_kind != ActorKind::Agent {
        return m.text.clone();
    }
    let outils = m
        .activities
        .iter()
        .filter(|a| matches!(a, Activity::Tool { .. }))
        .count();
    match m.status {
        MessageStatus::Cancelled => tr!("(rien écrit : son tour a été interrompu)").into(),
        MessageStatus::Error => tr!("(rien écrit : son tour a échoué)").into(),
        _ if outils > 0 => trn!(
            outils,
            "(rien écrit : son tour a fini après {n} action, sans réponse)",
            "(rien écrit : son tour a fini après {n} actions, sans réponse)"
        ),
        _ => tr!("(rien écrit : son tour a fini sans réponse)").into(),
    }
}

impl Chat {
    /// L'agent publie dans le fil ou dans un canal dont il est membre.
    pub(crate) fn tool_write(
        &self,
        qui: &Instance,
        channel: &str,
        text: &str,
    ) -> Result<String, String> {
        if text.trim().is_empty() {
            return Err(tr!("Le texte du message est vide.").into());
        }
        let (_, actor) = self.caller(qui)?;
        let mut st = self.inner.state.lock().unwrap();
        if st.closed {
            return Err(tr!("Le projet est fermé.").into());
        }
        let (id, name) = self.reachable(qui, channel)?;
        let mut message = new_message(&actor, &id, text, MessageStatus::Done);
        message.thread = qui.ailleurs_que(&id);
        self.inner.post(&mut st, message);
        Ok(tr!("Message publié dans {name}."))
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
            .map_err(|e| tr!("Lecture impossible : {e}"))?;
        // Un message encore en cours d'écriture n'est pas lisible.
        let lines: Vec<String> = messages
            .iter()
            .filter(|m| m.status != MessageStatus::Streaming)
            .map(|m| {
                let mut ligne = tr!("[{}] {} : {}", clock(&m.at), m.author_name, dit_ou_rien(m));
                if !m.images.is_empty() {
                    let noms = super::images::noms(&m.images);
                    ligne.push_str(&tr!(" (images jointes : {noms})"));
                }
                ligne
            })
            .collect();
        if lines.is_empty() {
            return Ok(tr!("(aucun message)").into());
        }
        Ok(lines.join("\n"))
    }

    /// Le fil principal, et ceux où l'agent travaille ou qu'il a ouverts, sans
    /// ceux qui sont rangés.
    pub(crate) fn tool_threads(&self, qui: &Instance) -> Result<String, String> {
        let (project, _) = self.caller(qui)?;
        let toi = |fil: &str| {
            if fil == qui.fil() {
                tr!(" (tu es ici)")
            } else {
                ""
            }
        };
        let mut lines = vec![tr!(
            "- {MAIN_CHANNEL} : le fil principal, avec l'humain et tous les agents{}",
            toi(MAIN_CHANNEL)
        )];
        let st = self.inner.state.lock().unwrap();
        for fil in self.inner.channels() {
            if fil.closed || !en_est(&fil, qui.agent()) {
                continue;
            }
            let travail = |m: &String| {
                let rt = st.agents.get(&Instance::new(m, &fil.id));
                rt.is_some_and(|rt| rt.running || rt.en_file.is_some())
            };
            let etat = if fil.members.iter().any(travail) {
                tr!("au travail")
            } else {
                tr!("au repos")
            };
            lines.push(tr!(
                "- « {} » (id {}) : {}, {etat}{}",
                fil.name,
                fil.id,
                member_names(&project, &fil),
                toi(&fil.id)
            ));
        }
        Ok(lines.join("\n"))
    }

    /// Les agents du projet : nom, harness, modèle, prix, au travail ou libre ;
    /// « (toi) » pour l'appelant.
    pub(crate) async fn tool_agents(&self, qui: &Instance) -> Result<String, String> {
        let (project, _) = self.caller(qui)?;
        let offres = self.offres(qui, &project).await;
        let st = self.inner.state.lock().unwrap();
        let mut lines: Vec<String> = project
            .agents
            .iter()
            .map(|a| {
                let model = a.model.as_deref().unwrap_or(tr!("modèle par défaut"));
                let effort = a
                    .effort
                    .as_ref()
                    .map(|e| tr!(", effort {e}"))
                    .unwrap_or_default();
                let me = if a.id == qui.agent() {
                    tr!(" (toi)")
                } else {
                    ""
                };
                let metier = self
                    .inner
                    .role_de(a)
                    .map(|r| tr!(", rôle {}", r.name.trim()))
                    .unwrap_or_default();
                let passage = if a.de_passage() {
                    tr!(", agent jetable d'un flux")
                } else {
                    ""
                };
                let etat = match st.au_travail(&a.id) {
                    0 => tr!(", libre").to_string(),
                    1 => tr!(", au travail dans 1 fil").to_string(),
                    n => tr!(", au travail dans {n} fils"),
                };
                tr!(
                    "- {} : harness {}, {model}{effort}{metier}{passage}{etat}{me} ; {}",
                    a.name.trim(),
                    a.harness,
                    offres.get(&a.id).map_or("", String::as_str)
                )
            })
            .collect();
        lines.extend(self.ligne_des_roles());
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
                    .map_err(|e| tr!("Réglages illisibles : {e}"))?;
                let agent = project
                    .agents
                    .iter()
                    .find(|a| a.id == qui.agent())
                    .ok_or(tr!("Tu ne fais plus partie du projet."))?;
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

    /// Le nom exact de cet agent du projet.
    pub(crate) fn nom_d_agent(&self, qui: &Instance, nom: &str) -> Result<String, String> {
        let (project, _) = self.caller(qui)?;
        let agent = agent_nomme(&project, nom).ok_or_else(|| inconnu(nom))?;
        Ok(agent.name.trim().to_string())
    }

    /// Le projet et l'agent qui appelle (qui doit encore en faire partie).
    pub(crate) fn caller(&self, agent_id: &str) -> Result<(ProjectInfo, Actor), String> {
        let project = self
            .inner
            .store
            .project(&self.inner.project_id)
            .map_err(|e| tr!("Projet illisible : {e}"))?;
        let Some(agent) = project.agents.iter().find(|a| a.id == agent_id) else {
            return Err(tr!("Tu ne fais plus partie du projet.").into());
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
            return Err(tr!(
                "Fil introuvable : « {reference} ». Utilise lister_fils pour voir les tiens."
            ));
        };
        if !en_est(&channel, agent_id) {
            return Err(tr!(
                "Tu ne travailles pas dans le fil « {} ».",
                channel.name
            ));
        }
        Ok((channel.id, channel.name))
    }
}

/// L'agent de ce nom, sans tenir compte de la casse.
pub(super) fn agent_nomme<'a>(project: &'a ProjectInfo, nom: &str) -> Option<&'a ProjectAgent> {
    let nom = nom.trim().to_lowercase();
    let mut agents = project.agents.iter();
    agents.find(|a| a.name.trim().to_lowercase() == nom)
}

pub(super) fn inconnu(nom: &str) -> String {
    tr!(
        "Agent inconnu : « {} ». Utilise lister_agents pour connaître les noms.",
        nom.trim()
    )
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
    fn an_empty_answer_says_why_it_is_empty() {
        let acteur = |kind| Actor {
            id: "a1".into(),
            name: "Architecte".into(),
            kind,
        };
        let message =
            |kind, texte: &str, status| new_message(&acteur(kind), MAIN_CHANNEL, texte, status);
        let muet = |status| message(ActorKind::Agent, " \n", status);
        for (status, dit) in [
            (MessageStatus::Done, "a fini sans réponse"),
            (MessageStatus::Cancelled, "interrompu"),
            (MessageStatus::Error, "échoué"),
        ] {
            let texte = dit_ou_rien(&muet(status));
            assert!(
                texte.starts_with("(rien écrit") && texte.contains(dit),
                "{texte}"
            );
        }
        let mut agi = muet(MessageStatus::Done);
        agi.activities = vec![
            serde_json::from_value(serde_json::json!({ "kind": "plan", "id": "plan", "entries": [] })).unwrap(),
            serde_json::from_value(
                serde_json::json!({ "kind": "tool", "id": "1", "title": "t", "category": null, "status": "completed" }),
            )
            .unwrap(),
        ];
        assert!(dit_ou_rien(&agi).contains("après 1 action,"));
        // Ce qui n'est pas une réponse vide se lit tel quel.
        let dit = message(ActorKind::Agent, "oui", MessageStatus::Done);
        assert_eq!(dit_ou_rien(&dit), "oui");
        let humain = message(ActorKind::Human, "", MessageStatus::Done);
        assert_eq!(dit_ou_rien(&humain), "");
    }

    #[test]
    fn the_clock_is_the_hour_and_minute_of_the_date() {
        assert_eq!(clock("2026-01-02T03:04:05Z"), "03:04");
        assert_eq!(clock("2026-01-02T23:59:59.123456789Z"), "23:59");
        assert_eq!(clock("hier"), "hier");
        assert_eq!(clock(""), "");
    }
}
