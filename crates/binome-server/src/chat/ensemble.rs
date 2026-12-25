//! Travailler ensemble : ce que chaque agent sait des autres et de ce qui
//! s'est dit, à qui revient une réponse, et comment son travail se raconte
//! au fil de l'eau. Les règles sont décrites dans `docs/conversation.md`.

use std::collections::HashSet;

use binome_core::ActorKind;
use binome_core::protocol::{Activity, ChatMessage, MessageStatus};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::{Active, Inner, MAIN_CHANNEL, present};

/// Messages manqués redonnés à un agent, au plus.
const RATTRAPAGE_MAX: usize = 12;
/// Messages relus pour les trouver.
const RELECTURE: usize = 60;
/// Longueur d'un message manqué, en caractères.
const MANQUE_MAX: usize = 800;
/// Ce qu'un outil montre, en caractères : son début et sa fin.
const EXTRAIT_DEBUT: usize = 1000;
const EXTRAIT_FIN: usize = 3000;

/// Ce qu'une session d'agent a déjà reçu.
#[derive(Default)]
pub(super) struct Vu {
    /// Les agents du projet, tels qu'on les lui a présentés.
    pub(super) agents: Vec<String>,
    /// Les canaux où il a déjà travaillé.
    canaux: HashSet<String>,
    /// Les messages qu'il connaît.
    connus: HashSet<String>,
}

impl Vu {
    /// Ce qu'il faut lui dire si les agents du projet ont changé.
    pub(super) fn equipe(&mut self, agents: &[String]) -> Option<String> {
        if self.agents == agents {
            return None;
        }
        self.agents = agents.to_vec();
        Some(format!(
            "Les agents du projet sont maintenant : {}.",
            agents.join(", ")
        ))
    }
}

/// Les agents dont `batch` porte une demande faite dans le fil : la réponse
/// leur reviendra. Une réponse attendue (`retours`) n'est pas une demande,
/// sinon deux agents se répondraient sans fin.
pub(super) fn demandeurs(
    batch: &[ChatMessage],
    retours: Option<&mut HashSet<String>>,
) -> Vec<String> {
    let mut vide = HashSet::new();
    let retours = retours.unwrap_or(&mut vide);
    let mut out: Vec<String> = Vec::new();
    for m in batch {
        let retour = retours.remove(&m.id);
        if m.author_kind == ActorKind::Agent
            && m.channel == MAIN_CHANNEL
            && !retour
            && !out.contains(&m.author_id)
        {
            out.push(m.author_id.clone());
        }
    }
    out
}

/// Ce que la consigne dit de la façon de travailler avec l'humain, et avec
/// les autres agents quand il y en a (`equipe`).
pub(super) fn consigne(human: &str, equipe: bool, tools: bool) -> String {
    let mut text = format!(
        " Tu travailles avec {human}, pas à sa place : on te suit en direct. Avant de commencer, dis en une phrase ce que tu vas faire. Pendant le travail, signale en une phrase chaque étape finie, chaque surprise et chaque changement d'idée, au moment où ils arrivent, sans tout garder pour la fin. Pour un travail en plusieurs étapes, tiens à jour ta liste de tâches : elle s'affiche dans le fil. Si un choix change le résultat, présente deux ou trois options avec ta préférence et attends la réponse ; sinon avance, et dis ce que tu as choisi."
    );
    if tools {
        text.push_str(
            " Le canevas est votre espace commun : lis-le avant de commencer, et mets-y ce qui doit rester (plan, décisions, résultats), pas seulement dans le fil.",
        );
    }
    if equipe {
        text.push_str(
            " Les autres agents sont tes collègues. Avant un travail en plusieurs parties, vois ce que chacun peut prendre et partage-le ; fais relire par un autre ce qui compte avant de le rendre ; ne refais pas ce qu'un autre a fait. Une demande à un agent dit le but, les fichiers utiles et le résultat attendu. Sa réponse te revient d'elle-même, et la tienne revient à qui te sollicite : inutile de vous mentionner pour répondre, ni d'écrire pour seulement remercier. Quand les réponses sont là, fais-en la synthèse pour l'humain.",
        );
        if tools {
            text.push_str(" lister_agents dit qui est libre.");
        }
    }
    text
}

/// Ce qui sépare le texte déjà écrit (`raw`) de ce qui suit un outil : un
/// paragraphe, sinon les phrases d'avant et d'après se collent.
pub(super) fn saut(m: &ChatMessage, raw: &str) -> &'static str {
    let ici = longueur(&m.text);
    let outil = m
        .activities
        .iter()
        .any(|a| matches!(a, Activity::Tool { at, .. } if *at == ici));
    if outil && !raw.is_empty() && !raw.ends_with('\n') {
        "\n\n"
    } else {
        ""
    }
}

/// Situe un outil dans le texte du message : là où il est apparu.
pub(super) fn placer(activity: &mut Activity, m: &ChatMessage) {
    let Activity::Tool { id, at, .. } = activity else {
        return;
    };
    *at = m
        .activities
        .iter()
        .find_map(|a| match a {
            Activity::Tool { id: connu, at, .. } if connu == id => Some(*at),
            _ => None,
        })
        .unwrap_or_else(|| longueur(&m.text));
}

/// La longueur d'un texte pour JavaScript.
fn longueur(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Le début et la fin d'un long texte.
pub(super) fn extrait(text: &str) -> String {
    let total = text.chars().count();
    if total <= EXTRAIT_DEBUT + EXTRAIT_FIN {
        return text.to_string();
    }
    let debut: String = text.chars().take(EXTRAIT_DEBUT).collect();
    let fin: String = text.chars().skip(total - EXTRAIT_FIN).collect();
    format!("{debut}\n…\n{fin}")
}

/// Les messages de `recents` que l'agent ne connaît pas (`connus`), hors avis
/// de Binome, messages en cours et les siens (sauf dans une session `neuve`,
/// qui a tout oublié) : les derniers seulement.
fn manques<'a>(
    recents: &'a [ChatMessage],
    connus: &HashSet<String>,
    agent_id: &str,
    neuve: bool,
    oubli: Option<OffsetDateTime>,
) -> Vec<&'a ChatMessage> {
    let mut out: Vec<&ChatMessage> = recents
        .iter()
        .filter(|m| m.author_kind != ActorKind::System && m.status != MessageStatus::Streaming)
        .filter(|m| !m.text.trim().is_empty() && !connus.contains(&m.id))
        .filter(|m| oubli.is_none_or(|o| date(&m.at).is_some_and(|at| at > o)))
        .filter(|m| neuve || m.author_id != agent_id)
        .collect();
    out.drain(..out.len().saturating_sub(RATTRAPAGE_MAX));
    out
}

/// La date d'un message.
fn date(at: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(at, &Rfc3339).ok()
}

/// Un message manqué, raccourci et sans son contexte joint.
fn resume(m: &ChatMessage, channel_name: &str) -> String {
    let mut m = m.clone();
    m.context.clear();
    if let Some((fin, _)) = m.text.char_indices().nth(MANQUE_MAX) {
        m.text.truncate(fin);
        m.text.push('…');
    }
    present(&m, channel_name)
}

impl Inner {
    /// Ce qui s'est dit dans le canal sans que l'agent le reçoive : sans ça,
    /// un agent appelé en cours de route répond à côté.
    pub(super) fn rattrapage(
        &self,
        agent_id: &str,
        active: &Active,
        batch: &[ChatMessage],
        channel_name: &str,
    ) -> Option<String> {
        let channel = &batch.first()?.channel;
        // Ce qui l'attend lui sera remis à son tour.
        let (attendus, oubli) = {
            let st = self.state.lock().unwrap();
            let rt = st.agents.get(agent_id)?;
            let ids: Vec<String> = rt
                .pending
                .iter()
                .chain(batch)
                .map(|m| m.id.clone())
                .collect();
            (ids, rt.oubli)
        };
        let recents = self
            .journal
            .lock()
            .unwrap()
            .recent_messages_in(channel, RELECTURE)
            .unwrap_or_default();
        let mut vu = active.vu.lock().unwrap();
        let neuve = vu.canaux.insert(channel.clone());
        vu.connus.extend(attendus);
        let lignes: Vec<String> = manques(&recents, &vu.connus, agent_id, neuve, oubli)
            .into_iter()
            .map(|m| resume(m, channel_name))
            .collect();
        // Un message encore en cours sera redonné une fois fini.
        vu.connus.extend(
            recents
                .into_iter()
                .filter(|m| m.status != MessageStatus::Streaming)
                .map(|m| m.id),
        );
        (!lignes.is_empty()).then(|| {
            format!(
                "Dit ici sans toi, pour information (n'y réponds pas) :\n{}",
                lignes.join("\n")
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::new_message;
    use binome_core::Actor;
    use binome_core::protocol::ToolStatus;

    fn msg(id: &str, kind: ActorKind, author: &str, text: &str) -> ChatMessage {
        let actor = Actor {
            id: author.into(),
            name: author.into(),
            kind,
        };
        let mut m = new_message(&actor, MAIN_CHANNEL, text, MessageStatus::Done);
        m.id = id.into();
        m
    }

    #[test]
    fn a_request_gets_its_answer_back_but_an_answer_does_not() {
        let mut prive = msg("4", ActorKind::Agent, "a4", "en privé");
        prive.channel = "c1".into();
        let batch = [
            msg("1", ActorKind::Human, "h", "salut"),
            msg("2", ActorKind::Agent, "a2", "@Moi ?"),
            msg("3", ActorKind::Agent, "a3", "voici"),
            msg("5", ActorKind::Agent, "a2", "@Moi encore"),
            prive,
        ];
        assert_eq!(demandeurs(&batch, None), ["a2", "a3"]);
        let mut retours = HashSet::from(["3".to_string(), "9".to_string()]);
        assert_eq!(demandeurs(&batch, Some(&mut retours)), ["a2"]);
        assert_eq!(retours, HashSet::from(["9".to_string()]), "consommé");
    }

    #[test]
    fn the_team_is_told_again_only_when_it_changes() {
        let noms = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut vu = Vu {
            agents: noms(&["A"]),
            ..Default::default()
        };
        assert_eq!(vu.equipe(&noms(&["A"])), None);
        assert_eq!(
            vu.equipe(&noms(&["A", "B"])).as_deref(),
            Some("Les agents du projet sont maintenant : A, B.")
        );
        assert_eq!(vu.equipe(&noms(&["A", "B"])), None);
    }

    #[test]
    fn the_instruction_only_speaks_of_what_the_agent_has() {
        let seul = consigne("Maître", false, false);
        assert!(seul.starts_with(" Tu travailles avec Maître"), "{seul}");
        assert!(!seul.contains("canevas") && !seul.contains("collègues"));
        let outils = consigne("Maître", false, true);
        assert!(outils.contains("canevas") && !outils.contains("collègues"));
        let equipe = consigne("Maître", true, false);
        assert!(equipe.contains("collègues") && !equipe.contains("lister_agents"));
        assert!(consigne("Maître", true, true).ends_with("lister_agents dit qui est libre."));
    }

    #[test]
    fn a_tool_is_placed_where_the_text_was_when_it_appeared() {
        let mut m = msg("1", ActorKind::Agent, "a1", "é𝄞");
        assert_eq!(saut(&m, "é𝄞"), "", "pas d'outil");
        let mut outil = Activity::tool("t", "Lire", ToolStatus::Pending);
        placer(&mut outil, &m);
        let Activity::Tool { at, .. } = &outil else {
            panic!()
        };
        assert_eq!(*at, 3, "unités UTF-16");
        m.activities.push(outil);
        assert_eq!(saut(&m, "é𝄞"), "\n\n");
        assert_eq!(saut(&m, "é\n"), "");
        assert_eq!(saut(&m, ""), "");
        m.text.push_str("\n\nsuite");
        assert_eq!(saut(&m, "suite"), "", "le texte a repris");
        // Sa mise à jour ne le déplace pas ; un autre outil prend sa place à lui.
        let mut suite = Activity::tool("t", "Lire", ToolStatus::Completed);
        placer(&mut suite, &m);
        assert!(matches!(suite, Activity::Tool { at: 3, .. }));
        let mut autre = Activity::tool("u", "Lire", ToolStatus::Completed);
        placer(&mut autre, &m);
        assert!(matches!(autre, Activity::Tool { at: 10, .. }));
    }

    #[test]
    fn a_long_output_keeps_its_beginning_and_its_end() {
        let juste = "é".repeat(EXTRAIT_DEBUT + EXTRAIT_FIN);
        assert_eq!(extrait(&juste), juste);
        let long = format!(
            "{}{}",
            "a".repeat(EXTRAIT_DEBUT),
            "b".repeat(EXTRAIT_FIN + 1)
        );
        assert_eq!(
            extrait(&long),
            format!(
                "{}\n…\n{}",
                "a".repeat(EXTRAIT_DEBUT),
                "b".repeat(EXTRAIT_FIN)
            )
        );
    }

    #[test]
    fn missed_messages_are_the_latest_ones_the_agent_does_not_know() {
        let mut en_cours = msg("4", ActorKind::Agent, "a2", "je tape");
        en_cours.status = MessageStatus::Streaming;
        let recents = [
            msg("1", ActorKind::Human, "h", "un"),
            msg("2", ActorKind::System, "binome", "avis"),
            msg("3", ActorKind::Agent, "a1", "moi"),
            en_cours,
            msg("5", ActorKind::Agent, "a2", " "),
            msg("6", ActorKind::Agent, "a2", "six"),
        ];
        let ids = |connus: &[&str], neuve| -> Vec<String> {
            let connus = connus.iter().map(|s| s.to_string()).collect();
            manques(&recents, &connus, "a1", neuve, None)
                .iter()
                .map(|m| m.id.clone())
                .collect()
        };
        assert_eq!(ids(&[], true), ["1", "3", "6"]);
        assert_eq!(ids(&[], false), ["1", "6"]);
        assert_eq!(ids(&["1"], false), ["6"]);
        let beaucoup: Vec<_> = (0..20)
            .map(|i| msg(&i.to_string(), ActorKind::Human, "h", "x"))
            .collect();
        let gardes = manques(&beaucoup, &HashSet::new(), "a1", true, None);
        assert_eq!(gardes.len(), RATTRAPAGE_MAX);
        assert_eq!(gardes[0].id, "8");
        // Un contexte vidé le reste : seul ce qui suit est redonné.
        let mut apres = msg("20", ActorKind::Human, "h", "x");
        let oubli = date(&apres.at).unwrap();
        let pile = [apres.clone()];
        assert!(manques(&pile, &HashSet::new(), "a1", true, Some(oubli)).is_empty());
        apres.at = "2999-01-01T00:00:00Z".into();
        let deux = [msg("1", ActorKind::Human, "h", "x"), apres];
        let oubli = oubli + time::Duration::hours(1);
        let gardes = manques(&deux, &HashSet::new(), "a1", true, Some(oubli));
        assert_eq!(gardes.iter().map(|m| &m.id).collect::<Vec<_>>(), ["20"]);
    }

    #[test]
    fn a_missed_message_is_shortened() {
        let court = msg("1", ActorKind::Human, "h", &"é".repeat(MANQUE_MAX));
        assert_eq!(resume(&court, ""), format!("[fil] h : {}", court.text));
        let long = msg("1", ActorKind::Human, "h", &"é".repeat(MANQUE_MAX + 1));
        assert_eq!(resume(&long, ""), format!("[fil] h : {}…", court.text));
    }
}
