//! Travailler ensemble : ce que chaque agent sait des autres et de ce qui
//! s'est dit, à qui revient une réponse, et comment son travail se raconte
//! au fil de l'eau. Les règles sont décrites dans `docs/conversation.md`.

use std::collections::HashSet;

use binome_core::ActorKind;
use binome_core::protocol::{Activity, ChatMessage, MessageStatus};
use binome_langue::tr;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::{Active, Inner, Instance, MAIN_CHANNEL, present};

/// Messages relus pour trouver ceux qui ont manqué à un agent.
const RELECTURE: usize = 60;
/// Ce qu'on lui en redonne au plus : combien, et la longueur de chacun et du
/// tout, en caractères.
struct Dose {
    messages: usize,
    chacun: usize,
    tout: usize,
}
const RATTRAPAGE: Dose = Dose {
    messages: 12,
    chacun: 800,
    // Douze entiers.
    tout: 9600,
};
/// Une session neuve reprend un fil : cette conversation est tout son contexte.
const REPRISE: Dose = Dose {
    messages: RELECTURE,
    chacun: 8000,
    tout: 40_000,
};
/// Ce qu'un outil montre, en caractères : son début et sa fin.
const EXTRAIT_DEBUT: usize = 1000;
const EXTRAIT_FIN: usize = 3000;

/// Ce qu'une session d'agent a déjà reçu.
#[derive(Default)]
pub(super) struct Vu {
    /// Les agents du projet, tels qu'on les lui a présentés.
    pub(super) agents: Vec<String>,
    /// La consigne de travail qu'il a reçue.
    pub(super) consigne: String,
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
        Some(tr!(
            "Les agents du projet sont maintenant : {}.",
            agents.join(", ")
        ))
    }

    /// Ce qu'il faut lui dire si l'humain a changé la consigne depuis : elle
    /// compte dès le message suivant, sans session neuve.
    pub(super) fn nouvelle_consigne(&mut self, consigne: &str) -> Option<String> {
        if self.consigne == consigne {
            return None;
        }
        self.consigne = consigne.to_string();
        Some(tr!(
            "Ta façon de travailler a changé, suis maintenant ceci :\n\n{consigne}"
        ))
    }
}

/// Les agents dont `batch` porte une demande faite dans le fil : la réponse
/// leur reviendra. Une réponse attendue (`retours`) n'est pas une demande,
/// sinon deux agents se répondraient sans fin.
pub(super) fn demandeurs(
    batch: &[ChatMessage],
    retours: Option<&mut HashSet<String>>,
) -> Vec<Instance> {
    let mut vide = HashSet::new();
    let retours = retours.unwrap_or(&mut vide);
    let mut out = Vec::new();
    for m in batch {
        let retour = retours.remove(&m.id);
        if let Some(auteur) = Instance::auteur(m)
            && m.channel == MAIN_CHANNEL
            && !retour
            && !out.contains(&auteur)
        {
            out.push(auteur);
        }
    }
    out
}

/// La façon de travailler donnée à l'agent (réglage `agentGuidance`, à trois
/// niveaux), avec le nom de l'humain.
pub(super) fn consigne(texte: &str, human: &str) -> String {
    texte.trim().replace("{humain}", human)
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
    qui: &Instance,
    neuve: bool,
    oubli: Option<OffsetDateTime>,
    dose: &Dose,
) -> Vec<&'a ChatMessage> {
    let mut out: Vec<&ChatMessage> = recents
        .iter()
        .filter(|m| m.author_kind != ActorKind::System && m.status != MessageStatus::Streaming)
        .filter(|m| !m.text.trim().is_empty() && !connus.contains(&m.id))
        .filter(|m| oubli.is_none_or(|o| date(&m.at).is_some_and(|at| at > o)))
        .filter(|m| neuve || Instance::auteur(m).as_ref() != Some(qui))
        .collect();
    let mut reste = dose.tout;
    let gardes = out.iter().rev().take(dose.messages).take_while(|m| {
        let taille = m.text.chars().count().min(dose.chacun);
        let tient = taille <= reste;
        reste = reste.saturating_sub(taille);
        tient
    });
    out.drain(..out.len() - gardes.count());
    out
}

/// La date d'un message.
fn date(at: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(at, &Rfc3339).ok()
}

/// Un message manqué, raccourci et sans son contexte joint.
fn resume(m: &ChatMessage, channel_name: &str, longueur: usize) -> String {
    let mut m = m.clone();
    m.context.clear();
    if let Some((fin, _)) = m.text.char_indices().nth(longueur) {
        m.text.truncate(fin);
        m.text.push('…');
    }
    present(&m, channel_name)
}

/// Une session neuve dans un autre fil que le principal y reprend tout.
fn dose(neuve: bool, channel: &str) -> &'static Dose {
    if neuve && channel != MAIN_CHANNEL {
        &REPRISE
    } else {
        &RATTRAPAGE
    }
}

impl Inner {
    /// Ce qui s'est dit dans le canal sans que l'agent le reçoive : sans ça,
    /// un agent appelé en cours de route répond à côté.
    pub(super) fn rattrapage(
        &self,
        qui: &Instance,
        active: &Active,
        batch: &[ChatMessage],
        channel_name: &str,
    ) -> Option<String> {
        let channel = &batch.first()?.channel;
        // Ce qui l'attend lui sera remis à son tour.
        let (attendus, oubli) = {
            let st = self.state.lock().unwrap();
            let rt = st.agents.get(qui)?;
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
        let dose = dose(neuve, channel);
        vu.connus.extend(attendus);
        let lignes: Vec<String> = manques(&recents, &vu.connus, qui, neuve, oubli, dose)
            .into_iter()
            .map(|m| resume(m, channel_name, dose.chacun))
            .collect();
        // Un message encore en cours sera redonné une fois fini.
        vu.connus.extend(
            recents
                .into_iter()
                .filter(|m| m.status != MessageStatus::Streaming)
                .map(|m| m.id),
        );
        (!lignes.is_empty()).then(|| {
            tr!(
                "Dit ici sans toi, pour information (n'y réponds pas) :\n{}",
                lignes.join("\n")
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::chat::inst;
    fn cles(de: Vec<super::Instance>) -> Vec<String> {
        de.iter().map(super::Instance::cle).collect()
    }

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
    fn only_a_new_session_in_a_thread_gets_it_whole() {
        let messages = |neuve, fil| dose(neuve, fil).messages;
        assert_eq!(messages(true, "c1"), REPRISE.messages);
        assert_eq!(messages(false, "c1"), RATTRAPAGE.messages);
        assert_eq!(messages(true, MAIN_CHANNEL), RATTRAPAGE.messages);
        assert_eq!(messages(false, MAIN_CHANNEL), RATTRAPAGE.messages);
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
        assert_eq!(cles(demandeurs(&batch, None)), ["a2", "a3"]);
        let mut retours = HashSet::from(["3".to_string(), "9".to_string()]);
        assert_eq!(cles(demandeurs(&batch, Some(&mut retours))), ["a2"]);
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
    fn the_guidance_names_the_human_and_is_told_again_when_it_changes() {
        assert_eq!(
            consigne("\nAide {humain}, avec {humain}.\n", "Maître"),
            "Aide Maître, avec Maître."
        );
        let mut vu = Vu {
            consigne: "A".into(),
            ..Default::default()
        };
        assert_eq!(vu.nouvelle_consigne("A"), None);
        assert_eq!(
            vu.nouvelle_consigne("B").as_deref(),
            Some("Ta façon de travailler a changé, suis maintenant ceci :\n\nB")
        );
        assert_eq!(vu.nouvelle_consigne("B"), None);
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
            manques(&recents, &connus, &inst("a1"), neuve, None, &RATTRAPAGE)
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
        let gardes = manques(
            &beaucoup,
            &HashSet::new(),
            &inst("a1"),
            true,
            None,
            &RATTRAPAGE,
        );
        assert_eq!(gardes.len(), RATTRAPAGE.messages);
        assert_eq!(gardes[0].id, "8");
        // Un contexte vidé le reste : seul ce qui suit est redonné.
        let mut apres = msg("20", ActorKind::Human, "h", "x");
        let oubli = date(&apres.at).unwrap();
        let pile = [apres.clone()];
        assert!(
            manques(
                &pile,
                &HashSet::new(),
                &inst("a1"),
                true,
                Some(oubli),
                &RATTRAPAGE
            )
            .is_empty()
        );
        apres.at = "2999-01-01T00:00:00Z".into();
        let deux = [msg("1", ActorKind::Human, "h", "x"), apres];
        let oubli = oubli + time::Duration::hours(1);
        let gardes = manques(
            &deux,
            &HashSet::new(),
            &inst("a1"),
            true,
            Some(oubli),
            &RATTRAPAGE,
        );
        assert_eq!(gardes.iter().map(|m| &m.id).collect::<Vec<_>>(), ["20"]);
    }

    #[test]
    fn a_new_session_gets_the_end_of_the_talk_that_fits() {
        let dose = Dose {
            messages: 3,
            chacun: 4,
            tout: 9,
        };
        let dits = |textes: &[&str]| -> Vec<String> {
            let recents: Vec<_> = textes
                .iter()
                .map(|t| msg(t, ActorKind::Human, "h", t))
                .collect();
            manques(&recents, &HashSet::new(), &inst("a1"), true, None, &dose)
                .iter()
                .map(|m| m.id.clone())
                .collect()
        };
        assert_eq!(dits(&["a", "b", "c", "d"]), ["b", "c", "d"]);
        // Un long message compte pour ce qu'on en garde.
        assert_eq!(dits(&["a", "longue", "phrase"]), ["a", "longue", "phrase"]);
        // Rien ne manque au milieu : on s'arrête au premier qui ne tient pas.
        assert_eq!(
            dits(&["a", "deux", "longue", "phrase"]),
            ["longue", "phrase"]
        );
    }

    #[test]
    fn a_missed_message_is_shortened() {
        let court = msg("1", ActorKind::Human, "h", &"é".repeat(RATTRAPAGE.chacun));
        assert_eq!(
            resume(&court, "", RATTRAPAGE.chacun),
            format!("[fil] h : {}", court.text)
        );
        let long = msg(
            "1",
            ActorKind::Human,
            "h",
            &"é".repeat(RATTRAPAGE.chacun + 1),
        );
        assert_eq!(
            resume(&long, "", RATTRAPAGE.chacun),
            format!("[fil] h : {}…", court.text)
        );
    }
}
