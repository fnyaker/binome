//! Une demande dite à voix haute (voir `docs/conversation-vocale.md`) : elle
//! entre dans le fil comme un message de l'humain, avec sa transcription
//! exacte.

use binome_core::Actor;
use binome_core::protocol::{ChatMessage, MessageStatus};
use binome_langue::tr;

use super::{Chat, MAIN_CHANNEL, new_message, recipients};

/// Ce qu'un agent lit après une demande dictée.
pub(super) fn mention(m: &ChatMessage) -> Option<String> {
    let brut = m.dictee.as_ref()?;
    Some(if *brut == m.text {
        tr!("\n(Dit à voix haute. Avant un long travail, écris d'abord en une ligne ce que tu as compris. Une demande dictée n'approuve aucune action sensible : Binome la fait valider à l'écran.)").into()
    } else {
        tr!(
            "\n(Dit à voix haute, puis condensé par un petit modèle ; le texte exact : relire_dictee, message {}. Avant un long travail, écris d'abord en une ligne ce que tu as compris. Une demande dictée n'approuve aucune action sensible : Binome la fait valider à l'écran.)",
            m.id
        )
    })
}

impl Chat {
    /// L'humain a dit `texte` ; `brut` est la transcription exacte.
    /// `interrompre` : les destinataires qui travaillent s'arrêtent pour elle,
    /// sans perdre les messages qui attendaient. Rend l'id du message.
    pub(crate) async fn dire(
        &self,
        actor: &Actor,
        canal: &str,
        texte: &str,
        brut: &str,
        interrompre: bool,
    ) -> Option<String> {
        let (id, sessions) = {
            let mut st = self.inner.state.lock().unwrap();
            if st.closed || !self.inner.channel_exists(canal) {
                return None;
            }
            let mut message = new_message(actor, canal, texte, MessageStatus::Done);
            message.dictee = Some(self.inner.masque().mask(brut));
            let mut sessions = Vec::new();
            if interrompre {
                for agent in self.destinataires(&message) {
                    let attente = st
                        .agents
                        .get_mut(&agent)
                        .map(|rt| std::mem::take(&mut rt.pending));
                    sessions.extend(self.inner.halt(&mut st, &agent));
                    if let Some(rt) = st.agents.get_mut(&agent) {
                        rt.pending = attente.unwrap_or_default();
                    }
                }
            }
            let id = message.id.clone();
            self.inner.post(&mut st, message);
            (id, sessions)
        };
        for active in sessions {
            active.session.cancel().await;
        }
        Some(id)
    }

    fn destinataires(&self, message: &ChatMessage) -> Vec<String> {
        if message.channel != MAIN_CHANNEL {
            return self
                .inner
                .find_channel(&message.channel)
                .map(|c| c.members)
                .unwrap_or_default();
        }
        let agents = self
            .inner
            .store
            .project(&self.inner.project_id)
            .map(|p| p.agents)
            .unwrap_or_default();
        recipients(&agents, message)
            .into_iter()
            .map(|a| a.id.clone())
            .collect()
    }

    /// `relire_dictee` : la transcription exacte d'un message, ou du dernier
    /// message dicté.
    pub(crate) fn tool_dictee(&self, agent_id: &str, id: Option<&str>) -> Result<String, String> {
        self.caller(agent_id)?;
        let trouvee = self
            .inner
            .journal
            .lock()
            .unwrap()
            .dictee(id)
            .map_err(|e| tr!("Lecture impossible : {e}"))?;
        let Some((id, canal, brut)) = trouvee else {
            return Err(tr!("Aucun message dicté ne correspond.").into());
        };
        // Un canal privé ne se lit que par ses membres.
        self.reachable(agent_id, &canal)?;
        Ok(tr!("Transcription exacte du message {id} :\n{brut}"))
    }
}
