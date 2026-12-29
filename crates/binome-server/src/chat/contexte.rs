//! Contexte des agents : mesure (lue ou estimée), seuil de compactage,
//! commandes du fil et textes du compactage. Les règles sont dans
//! `docs/contexte.md`.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use binome_agents::{Compaction, CompactionStatus, Event, SessionError, StopReason, Usage};
use binome_core::protocol::{
    Activity, AgentContext, AgentState, ChatMessage, HarnessCommand, ServerMsg, ToolStatus,
};
use binome_langue::{dire, texte, tr};
use binome_store::contexte::ContextSettings;
use binome_store::passations::{HandoffReason, HandoffWay, NewHandoff};
use binome_store::{ProjectAgent, ProjectInfo};
use time::OffsetDateTime;
use tokio::sync::mpsc;

use super::{Active, Inner, Instance, Runtime, State, securite};

/// Caractères par jeton, pour l'estimation.
const CHARS_PER_TOKEN: usize = 4;

/// Le nombre de jetons estimé d'un texte de `chars` caractères.
pub(crate) fn estimate(chars: usize) -> u64 {
    chars.div_ceil(CHARS_PER_TOKEN) as u64
}

/// Le contexte max effectif : le plus petit du réglage et de l'annonce.
pub(crate) fn effective_max(configured: Option<u64>, announced: Option<u64>) -> Option<u64> {
    match (configured, announced) {
        (Some(c), Some(a)) => Some(c.min(a)),
        (c, a) => c.or(a),
    }
}

/// Le contexte a-t-il atteint le seuil de compactage ?
pub(crate) fn over_threshold(context: &AgentContext) -> bool {
    match context.max {
        Some(max) if context.compact_at > 0 => {
            u128::from(context.used) * 100 >= u128::from(max) * u128::from(context.compact_at)
        }
        _ => false,
    }
}

/// Ce que l'on sait du contexte d'une session : la dernière annonce du
/// harness, et la longueur de ce qu'elle a reçu et écrit depuis son début
/// (ou depuis le dernier compactage).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Track {
    reported: Option<Usage>,
    chars: usize,
    /// Vient d'être compactée (ou ouverte avec un résumé) : le premier tour
    /// qui suit ne déclenche pas de compactage automatique.
    fresh: bool,
}

impl Track {
    /// Ajoute du texte reçu ou écrit par la session.
    pub(crate) fn add(&mut self, chars: usize) {
        self.chars += chars;
    }

    /// Le harness annonce son contexte (`usage_update`).
    pub(crate) fn report(&mut self, usage: Usage) {
        self.reported = Some(usage);
    }

    /// Après un compactage : la mesure repart de `chars` caractères, jusqu'à
    /// la prochaine annonce.
    pub(crate) fn restart(&mut self, chars: usize) {
        *self = Track {
            reported: None,
            chars,
            fresh: true,
        };
    }

    /// À la fin d'un tour : rend vrai si c'était le premier après un
    /// compactage, et l'oublie.
    pub(crate) fn settle(&mut self) -> bool {
        std::mem::take(&mut self.fresh)
    }

    /// Le contexte à montrer, avec les réglages de l'agent.
    pub(crate) fn context(&self, settings: ContextSettings) -> AgentContext {
        let (used, announced) = match self.reported {
            Some(u) => (u.used, Some(u.size)),
            None => (estimate(self.chars), None),
        };
        AgentContext {
            used,
            max: effective_max(settings.max, announced),
            compact_at: settings.compact_at,
            estimated: self.reported.is_none(),
        }
    }
}

/// Une commande de Binome dans le champ du fil.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command {
    /// `/compacter`
    Compact,
    /// `/vider`
    Clear,
    /// `/contexte`
    Context,
    /// `/arreter`
    Stop,
}

/// Ce qu'un message de l'humain demande.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Parsed {
    Binome(Command),
    /// Une autre commande : son nom (sans `/`) et la ligne à envoyer telle
    /// quelle, mentions retirées.
    Other {
        name: String,
        line: String,
    },
}

/// Le texte sans les mentions des agents `names` ni `@tous`, espaces
/// resserrés.
pub(crate) fn strip_mentions(text: &str, names: &[String]) -> String {
    let mut words: Vec<&str> = Vec::new();
    let mut rest = text.trim();
    'outer: while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('@') {
            let mut candidates: Vec<&str> = names.iter().map(|n| n.trim()).collect();
            candidates.push("tous");
            // Le nom le plus long d'abord : « Critique Sévère » avant « Critique ».
            candidates.sort_by_key(|n| std::cmp::Reverse(n.chars().count()));
            for name in candidates.into_iter().filter(|n| !n.is_empty()) {
                let end = after
                    .char_indices()
                    .nth(name.chars().count())
                    .map_or(after.len(), |(i, _)| i);
                if after[..end].to_lowercase() == name.to_lowercase()
                    && after[end..].chars().next().is_none_or(|c| !is_word(c))
                {
                    rest = after[end..].trim_start();
                    continue 'outer;
                }
            }
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        words.push(&rest[..end]);
        rest = rest[end..].trim_start();
    }
    words.join(" ")
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Le message est-il une commande ? `names` : les noms des agents du projet,
/// dont les mentions peuvent précéder ou suivre la commande.
pub(crate) fn parse(text: &str, names: &[String]) -> Option<Parsed> {
    let line = strip_mentions(text, names);
    let body = line.strip_prefix('/')?;
    let name = body.split(' ').next().unwrap_or_default();
    if name.is_empty() || !name.chars().all(|c| is_word(c) || c == '-' || c == ':') {
        return None;
    }
    let command = match name.to_lowercase().as_str() {
        "compacter" => Command::Compact,
        "vider" => Command::Clear,
        "contexte" => Command::Context,
        // pas-un-texte : le nom de la commande
        "arreter" | "arrêter" => Command::Stop,
        _ => {
            return Some(Parsed::Other {
                name: name.to_string(),
                line,
            });
        }
    };
    Some(Parsed::Binome(command))
}

/// La consigne fixe du résumé de passation, après ce qui l'explique.
const HANDOFF_PROMPT: &str = texte!(
    "Écris ton résumé de passation, pour toi-même dans une session neuve, sous quatre titres : Décisions (ce qui a été décidé et pourquoi), État (où en est le travail), Fichiers (ceux que tu as touchés ou qu'il faudra relire), Suite (les prochaines étapes). Sois bref et précis, n'écris rien d'autre et ne mentionne personne."
);

/// Ce que l'agent reçoit pour écrire son résumé de passation.
fn handoff_prompt(instantane: bool) -> String {
    let pourquoi = if instantane {
        tr!("L'humain garde un instantané de ton travail, pour pouvoir repartir d'ici plus tard.")
    } else {
        tr!("Binome va compacter ton contexte.")
    };
    format!("{pourquoi} {}", dire(HANDOFF_PROMPT))
}

/// Ce que la consigne du premier tour d'une session neuve ajoute.
pub(crate) fn handoff_instruction(summary: &str) -> String {
    tr!("\n\nRésumé de passation de ta session précédente :\n{summary}")
}

/// Un nombre de jetons, les milliers séparés par une espace : `200 000`.
pub(crate) fn tokens(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// Pourquoi l'on compacte, dans le message système.
fn why(reason: HandoffReason, context: &AgentContext) -> String {
    match reason {
        HandoffReason::Threshold => tr!("(seuil de {} % atteint)", context.compact_at),
        HandoffReason::Command | HandoffReason::Harness | HandoffReason::Snapshot => {
            tr!("à ta demande").to_string()
        }
    }
}

/// Le message système d'un compactage fait par le harness (`/compact`).
pub(crate) fn compacted_by_harness(
    agent: &str,
    reason: HandoffReason,
    context: &AgentContext,
) -> String {
    tr!(
        "Contexte de « {agent} » compacté {} par son harness (/compact). Résumé de passation enregistré.",
        why(reason, context)
    )
}

/// Le message système d'un compactage par session neuve.
pub(crate) fn compacted_by_binome(
    agent: &str,
    reason: HandoffReason,
    context: &AgentContext,
) -> String {
    tr!(
        "Contexte de « {agent} » compacté {} par Binome : session neuve au prochain message, avec le résumé de passation.",
        why(reason, context)
    )
}

/// Le message système de `/contexte`.
pub(crate) fn report(
    agent: &str,
    context: Option<&AgentContext>,
    commands: &[HarnessCommand],
) -> String {
    let Some(c) = context else {
        return tr!("« {agent} » n'a pas de session ouverte : son contexte est vide.");
    };
    let how = if c.estimated {
        tr!("estimation")
    } else {
        tr!("annoncé par le harness")
    };
    let mut text = match c.max {
        Some(max) if max > 0 => tr!(
            "Contexte de « {agent} » : {} / {} jetons ({} %, {how}).",
            tokens(c.used),
            tokens(max),
            u128::from(c.used) * 100 / u128::from(max)
        ),
        _ => tr!(
            "Contexte de « {agent} » : {} jetons ({how}) ; contexte max inconnu, règle-le dans les Réglages (Modèles).",
            tokens(c.used)
        ),
    };
    match (c.compact_at, c.max) {
        (0, _) => text.push_str(tr!(" Compactage automatique désactivé.")),
        (pct, Some(max)) => text.push_str(&tr!(
            " Compactage automatique à {pct} % ({} jetons).",
            tokens(u64::try_from(u128::from(max) * u128::from(pct) / 100).unwrap_or(u64::MAX))
        )),
        (pct, None) => text.push_str(&tr!(" Compactage automatique à {pct} %.")),
    }
    if !commands.is_empty() {
        let names: Vec<String> = commands.iter().map(|c| format!("/{}", c.name)).collect();
        text.push_str(&tr!(" Commandes du harness : {}.", names.join(", ")));
    }
    text
}

/// Ce qu'une commande demande de faire entre deux tours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Control {
    Compact,
    Clear,
    Snapshot,
}

/// Le titre de l'activité d'un compactage du harness.
const HARNESS_COMPACTION: &str = texte!("Compactage du contexte par le harness");

impl Inner {
    /// Un message de l'humain qui est une commande de Binome : publié sans
    /// être remis, puis exécuté pour les agents visés. Rend `false` pour un
    /// message ordinaire.
    pub(super) fn command(self: &Arc<Self>, st: &mut State, message: &ChatMessage) -> bool {
        let Ok(project) = self.store.project(&self.project_id) else {
            return false;
        };
        let names: Vec<String> = project.agents.iter().map(|a| a.name.clone()).collect();
        let Some(Parsed::Binome(command)) = parse(&message.text, &names) else {
            return false;
        };
        st.human_name = message.author_name.clone();
        self.publish(&mut message.clone());
        for qui in &self.visees(&project, message) {
            let Some(agent) = project.agents.iter().find(|a| a.id == qui.agent()) else {
                continue;
            };
            match command {
                Command::Stop => {
                    if let Some(active) = self.halt(st, qui) {
                        tokio::spawn(async move { active.session.cancel().await });
                    }
                }
                Command::Context => {
                    let rt = st.agents.get(qui);
                    let text = report(
                        &agent.name,
                        rt.and_then(|r| r.context).as_ref(),
                        rt.map(|r| r.commands.as_slice()).unwrap_or_default(),
                    );
                    self.post_system(st, &text);
                }
                Command::Compact if project.archived => {
                    self.post_system(st, dire(securite::ARCHIVED_TEXT));
                }
                Command::Compact => self.request(st, qui, Control::Compact),
                Command::Clear => self.request(st, qui, Control::Clear),
            }
        }
        true
    }

    /// Les instances que vise une commande de l'humain : dans un fil à part,
    /// celles qui y travaillent, pas l'agent qui l'a ouvert d'ailleurs.
    fn visees(&self, project: &ProjectInfo, message: &ChatMessage) -> Vec<Instance> {
        let mut qui = self.destinataires(project, message, &[]);
        qui.retain(|i| i.fil() == message.channel);
        qui
    }

    /// Demande un compactage ou un vidage, fait par la tâche de l'agent entre
    /// deux tours. Sans session ouverte, elle dit qu'il n'y a rien à faire.
    pub(super) fn request(self: &Arc<Self>, st: &mut State, qui: &Instance, control: Control) {
        let rt = st
            .agents
            .entry(qui.clone())
            .or_insert_with(super::Runtime::new);
        rt.control = Some(control);
        self.reveiller(st, qui);
    }

    /// Le contexte effectif d'un agent qui tourne avec `model`.
    pub(super) fn context_settings(
        &self,
        agent: &ProjectAgent,
        model: Option<&str>,
    ) -> ContextSettings {
        let settings = self.store.settings().unwrap_or_default();
        let project = self
            .store
            .project(&self.project_id)
            .map(|p| p.overrides)
            .unwrap_or_default();
        settings.context(&agent.harness, model, &project, Some(&agent.overrides))
    }

    /// Retient et diffuse le contexte d'un agent.
    pub(super) fn publish_context(
        &self,
        st: &mut State,
        qui: &Instance,
        context: Option<AgentContext>,
    ) {
        if let Some(rt) = st.agents.get_mut(qui) {
            rt.context = context;
            if context.is_none() {
                self.annoncer_images(qui, rt, None);
            }
        }
        self.emit(&ServerMsg::Context {
            agent_id: qui.to_string(),
            thread: qui.fil().to_string(),
            context,
        });
    }

    /// La session d'un agent est fermée (arrêt, changement de réglages) : sa
    /// jauge et ses commandes se vident, s'il en avait.
    pub(super) fn forget_session(&self, qui: &Instance, rt: &mut Runtime) {
        if !std::mem::take(&mut rt.commands).is_empty() {
            self.emit(&ServerMsg::Commands {
                agent_id: qui.to_string(),
                thread: qui.fil().to_string(),
                commands: Vec::new(),
            });
        }
        self.annoncer_images(qui, rt, None);
        if rt.context.take().is_some() {
            self.emit(&ServerMsg::Context {
                agent_id: qui.to_string(),
                thread: qui.fil().to_string(),
                context: None,
            });
        }
    }

    /// Après un tour : les commandes du harness, si elles ont changé, et le
    /// contexte.
    pub(super) fn after_turn(
        &self,
        st: &mut State,
        qui: &Instance,
        active: &Active,
        settings: ContextSettings,
    ) {
        let commands = active.session.commands();
        if let Some(rt) = st.agents.get_mut(qui)
            && rt.commands != commands
        {
            rt.commands = commands.clone();
            self.emit(&ServerMsg::Commands {
                agent_id: qui.to_string(),
                thread: qui.fil().to_string(),
                commands,
            });
        }
        let context = active.track.lock().unwrap().context(settings);
        self.publish_context(st, qui, Some(context));
    }

    /// À la fin d'un tour : le contexte de l'agent a-t-il atteint son seuil ?
    /// Jamais au premier tour après un compactage, pour qu'un résumé trop
    /// long ne fasse pas compacter à chaque tour.
    pub(super) fn over_threshold(&self, qui: &Instance) -> bool {
        let st = self.state.lock().unwrap();
        st.agents.get(qui).is_some_and(|rt| {
            rt.session
                .as_ref()
                .is_some_and(|a| !a.track.lock().unwrap().settle())
                && rt.context.as_ref().is_some_and(over_threshold)
        })
    }

    /// Le harness compacte seul pendant un tour : une activité du message en
    /// cours ; une fois fini, un message système et son résumé au journal.
    pub(super) fn harness_compaction(
        self: &Arc<Self>,
        qui: &Instance,
        message_id: &str,
        c: Compaction,
        active: &Active,
        settings: ContextSettings,
    ) -> Option<Activity> {
        let status = match c.status {
            CompactionStatus::Completed => ToolStatus::Completed,
            CompactionStatus::Failed | CompactionStatus::Cancelled => ToolStatus::Failed,
            CompactionStatus::InProgress | CompactionStatus::Other(_) => ToolStatus::InProgress,
        };
        if c.status == CompactionStatus::Completed {
            let mut st = self.state.lock().unwrap();
            let name = st
                .in_flight
                .get(message_id)
                .map(|m| m.author_name.clone())
                .unwrap_or_default();
            let context = active.track.lock().unwrap().context(settings);
            let summary = self.masque().mask(c.summary.as_deref().unwrap_or_default());
            self.add_handoff(&NewHandoff {
                agent_id: qui,
                agent_name: &name,
                reason: HandoffReason::Harness,
                way: HandoffWay::Harness,
                used: context.used,
                max: context.max,
                text: &summary,
            });
            active
                .track
                .lock()
                .unwrap()
                .restart(summary.chars().count());
            // Son résumé a pu perdre la consigne : elle revient au tour suivant.
            active.instructed.store(false, Ordering::SeqCst);
            self.post_system(
                &mut st,
                &tr!("Le harness de « {name} » a compacté son contexte."),
            );
        }
        Some(Activity::tool(
            &format!("compaction-{}", c.id),
            dire(HARNESS_COMPACTION),
            status,
        ))
    }

    #[mutants::skip] // journalisation seulement : l'échec d'écriture est signalé, pas géré
    fn add_handoff(&self, handoff: &NewHandoff) {
        if let Err(e) = self.journal.lock().unwrap().add_handoff(handoff) {
            // pas-un-texte : journal technique
            Self::log_store_error("résumé de passation non enregistré", &e);
        }
    }

    /// Un tour que Binome fait faire à l'agent pour lui-même (résumé,
    /// `/compact`) : rien n'est publié ; rend le texte écrit et la fin du tour.
    /// Une demande d'autorisation y est refusée.
    async fn side_turn(
        self: &Arc<Self>,
        qui: &Instance,
        agent: &ProjectAgent,
        active: &Active,
        prompt: &str,
    ) -> (String, Result<StopReason, SessionError>) {
        let _au_travail = match self.mettre_au_travail(qui, active).await {
            Ok(t) => t,
            Err(e) => return (String::new(), Err(e)),
        };
        let debut = Instant::now();
        let (tx, mut events) = mpsc::unbounded_channel();
        let blocks = [prompt.to_string()];
        let call = active.session.prompt(&blocks, tx);
        tokio::pin!(call);
        let mut text = String::new();
        let mut chars = prompt.chars().count();
        let mut on = |event: Event| match event {
            Event::Text(t) => {
                chars += t.chars().count();
                text.push_str(&t);
            }
            Event::Thought(t) => chars += t.chars().count(),
            Event::Usage(u) => active.track.lock().unwrap().report(u),
            _ => {}
        };
        let result = loop {
            tokio::select! {
                Some(event) = events.recv() => on(event),
                result = &mut call => break result,
            }
        };
        while let Ok(event) = events.try_recv() {
            on(event);
        }
        active.track.lock().unwrap().add(chars);
        self.compter(agent, active, chars, debut.elapsed());
        (text, result)
    }

    /// Compacte le contexte d'un agent : son résumé de passation, puis
    /// `/compact` si son harness l'annonce, sinon une session neuve.
    pub(super) async fn compact(self: &Arc<Self>, qui: &Instance, reason: HandoffReason) {
        let Some(mut agent) = self
            .store
            .project(&self.project_id)
            .ok()
            .and_then(|p| p.agents.into_iter().find(|a| a.id == qui.agent()))
        else {
            return;
        };
        let instantane = reason == HandoffReason::Snapshot;
        let active = {
            let mut st = self.state.lock().unwrap();
            let active = st
                .agents
                .get(qui)
                .and_then(|rt| rt.session.clone())
                .filter(|a| a.session.is_alive());
            if active.is_none() {
                let name = &agent.name;
                let text = if instantane {
                    tr!("« {name} » n'a pas de session ouverte : rien à garder.")
                } else {
                    tr!("« {name} » n'a pas de session ouverte : rien à compacter.")
                };
                self.post_system(&mut st, &text);
            } else {
                let detail = Some(tr!("Résumé de passation…").to_string());
                self.set_state(&mut st, qui, AgentState::Thinking, detail);
                // Un arrêt vaut pour ce travail dès maintenant.
                if let Some(rt) = st.agents.get_mut(qui) {
                    rt.arrete = false;
                }
            }
            active
        };
        let Some(active) = active else { return };
        self.en_service(&mut self.state.lock().unwrap(), qui, &mut agent);
        let settings = self.context_settings(&agent, active.session.model().as_deref());
        let before = active.track.lock().unwrap().context(settings);
        let demande = handoff_prompt(instantane);
        let (summary, result) = self.side_turn(qui, &agent, &active, &demande).await;
        let summary = self.masque().mask(summary.trim());
        if !matches!(result, Ok(StopReason::EndTurn)) || summary.is_empty() {
            let mut st = self.state.lock().unwrap();
            if result.is_err() {
                self.drop_session(&mut st, qui, &active);
            }
            self.set_state(&mut st, qui, AgentState::Idle, None);
            let name = &agent.name;
            let text = if instantane {
                tr!("Instantané de « {name} » annulé : le résumé de passation n'a pas abouti.")
            } else {
                tr!("Compactage de « {name} » annulé : le résumé de passation n'a pas abouti.")
            };
            return self.post_system(&mut st, &text);
        }
        let by_harness = !instantane && active.session.has_command("compact");
        self.add_handoff(&NewHandoff {
            agent_id: qui,
            agent_name: &agent.name,
            reason,
            way: if by_harness {
                HandoffWay::Harness
            } else {
                HandoffWay::Session
            },
            used: before.used,
            max: before.max,
            text: &summary,
        });
        if instantane {
            let mut st = self.state.lock().unwrap();
            let context = active.track.lock().unwrap().context(settings);
            self.publish_context(&mut st, qui, Some(context));
            self.set_state(&mut st, qui, AgentState::Idle, None);
            let text = tr!(
                "Instantané de « {} » gardé. Pour repartir de là : son contexte, dans la liste des agents.",
                agent.name
            );
            return self.post_system(&mut st, &text);
        }
        if by_harness {
            {
                let mut st = self.state.lock().unwrap();
                let detail = Some(tr!("Compactage (/compact)…").to_string());
                self.set_state(&mut st, qui, AgentState::Thinking, detail);
            }
            active
                .track
                .lock()
                .unwrap()
                .restart(summary.chars().count());
            let (_, result) = self.side_turn(qui, &agent, &active, "/compact").await;
            if result.is_ok() {
                active.instructed.store(false, Ordering::SeqCst);
                let mut st = self.state.lock().unwrap();
                let context = active.track.lock().unwrap().context(settings);
                self.publish_context(&mut st, qui, Some(context));
                self.set_state(&mut st, qui, AgentState::Idle, None);
                let text = compacted_by_harness(&agent.name, reason, &before);
                return self.post_system(&mut st, &text);
            }
        }
        // Une session neuve, qui recevra le résumé.
        let mut st = self.state.lock().unwrap();
        self.drop_session(&mut st, qui, &active);
        if let Some(rt) = st.agents.get_mut(qui) {
            rt.handoff = Some(summary);
            rt.oubli = Some(OffsetDateTime::now_utc());
        }
        self.set_state(&mut st, qui, AgentState::Idle, None);
        let text = compacted_by_binome(&agent.name, reason, &before);
        self.post_system(&mut st, &text);
    }

    /// Ferme la session `active` de l'agent, si c'est toujours la sienne.
    fn drop_session(&self, st: &mut State, qui: &Instance, active: &Arc<Active>) {
        if let Some(rt) = st.agents.get_mut(qui)
            && rt.session.as_ref().is_some_and(|s| Arc::ptr_eq(s, active))
        {
            rt.session = None;
            self.publish_context(st, qui, None);
        }
    }

    /// `/vider` : ferme la session sans résumé.
    pub(super) fn clear(self: &Arc<Self>, qui: &Instance) {
        let name = self
            .store
            .project(&self.project_id)
            .ok()
            .and_then(|p| p.agents.into_iter().find(|a| a.id == qui.agent()))
            .map(|a| a.name)
            .unwrap_or_default();
        let mut st = self.state.lock().unwrap();
        let Some(rt) = st.agents.get_mut(qui) else {
            return;
        };
        rt.handoff = None;
        rt.oubli = Some(OffsetDateTime::now_utc());
        let text = if rt.session.take().is_some() {
            self.publish_context(&mut st, qui, None);
            tr!("Session de « {name} » vidée : la prochaine repart de la consigne, sans résumé.")
        } else {
            tr!("« {name} » n'a pas de session ouverte : rien à vider.")
        };
        self.post_system(&mut st, &text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(used: u64, max: Option<u64>, compact_at: u8) -> AgentContext {
        AgentContext {
            used,
            max,
            compact_at,
            estimated: false,
        }
    }

    #[test]
    fn four_characters_make_a_token_rounded_up() {
        assert_eq!(estimate(0), 0);
        assert_eq!(estimate(1), 1);
        assert_eq!(estimate(4), 1);
        assert_eq!(estimate(5), 2);
        assert_eq!(estimate(400), 100);
    }

    #[test]
    fn the_smaller_of_the_setting_and_the_announce_wins() {
        assert_eq!(effective_max(None, None), None);
        assert_eq!(effective_max(Some(32_000), None), Some(32_000));
        assert_eq!(effective_max(None, Some(200_000)), Some(200_000));
        assert_eq!(effective_max(Some(32_000), Some(200_000)), Some(32_000));
        assert_eq!(effective_max(Some(500_000), Some(200_000)), Some(200_000));
    }

    #[test]
    fn the_threshold_is_a_percentage_of_the_max() {
        assert!(!over_threshold(&ctx(79_999, Some(100_000), 80)));
        assert!(over_threshold(&ctx(80_000, Some(100_000), 80)));
        assert!(over_threshold(&ctx(95_000, Some(100_000), 80)));
        // Jamais : seuil à 0, ou contexte max inconnu.
        assert!(!over_threshold(&ctx(100_000, Some(100_000), 0)));
        assert!(!over_threshold(&ctx(1_000_000, None, 80)));
        // Pas de débordement sur de grands nombres.
        assert!(over_threshold(&ctx(u64::MAX, Some(u64::MAX), 100)));
        assert!(!over_threshold(&ctx(u64::MAX - 1, Some(u64::MAX), 100)));
    }

    fn settings(max: Option<u64>, compact_at: u8) -> ContextSettings {
        ContextSettings { max, compact_at }
    }

    #[test]
    fn the_track_estimates_until_the_harness_reports() {
        let mut t = Track::default();
        assert_eq!(
            t.context(settings(Some(10_000), 80)),
            AgentContext {
                used: 0,
                max: Some(10_000),
                compact_at: 80,
                estimated: true
            }
        );
        t.add(10);
        t.add(3);
        assert_eq!(t.context(settings(None, 80)).used, 4);
        t.report(Usage {
            used: 1_200,
            size: 200_000,
        });
        assert_eq!(
            t.context(settings(Some(32_000), 70)),
            AgentContext {
                used: 1_200,
                max: Some(32_000),
                compact_at: 70,
                estimated: false
            }
        );
        assert_eq!(t.context(settings(None, 70)).max, Some(200_000));
        // Une annonce l'emporte sur ce qui est ajouté ensuite.
        t.add(1_000_000);
        assert_eq!(t.context(settings(None, 70)).used, 1_200);
        assert!(!t.settle());
        t.restart(8);
        assert!(t.settle(), "le premier tour après un compactage");
        assert!(!t.settle());
        assert_eq!(
            t.context(settings(None, 70)),
            AgentContext {
                used: 2,
                max: None,
                compact_at: 70,
                estimated: true
            }
        );
    }

    fn names() -> Vec<String> {
        vec![
            "Assistant".into(),
            "Critique".into(),
            "Critique Sévère".into(),
        ]
    }

    #[test]
    fn mentions_are_stripped_wherever_they_are() {
        let n = names();
        assert_eq!(strip_mentions("@Assistant /compacter", &n), "/compacter");
        assert_eq!(strip_mentions("/compacter @critique", &n), "/compacter");
        assert_eq!(
            strip_mentions("  /web  agent   client  ", &n),
            "/web agent client"
        );
        assert_eq!(strip_mentions("@tous /vider", &n), "/vider");
        assert_eq!(
            strip_mentions("@Critique Sévère /contexte", &n),
            "/contexte"
        );
        // Pas une mention : un nom inconnu, un nom collé à un mot.
        assert_eq!(strip_mentions("@Bob /x", &n), "@Bob /x");
        assert_eq!(strip_mentions("@Assistante /x", &n), "@Assistante /x");
        assert_eq!(strip_mentions("@tousse", &n), "@tousse");
        assert_eq!(strip_mentions("@", &n), "@");
        assert_eq!(strip_mentions("", &n), "");
        assert_eq!(strip_mentions("@Assistant, /x", &n), ", /x");
    }

    #[test]
    fn binome_commands_are_recognised() {
        let n = names();
        let binome = |t: &str| parse(t, &n);
        assert_eq!(binome("/compacter"), Some(Parsed::Binome(Command::Compact)));
        assert_eq!(
            binome("@Critique /Compacter"),
            Some(Parsed::Binome(Command::Compact))
        );
        assert_eq!(binome("/vider @tous"), Some(Parsed::Binome(Command::Clear)));
        assert_eq!(binome("/contexte"), Some(Parsed::Binome(Command::Context)));
        assert_eq!(binome("/arreter"), Some(Parsed::Binome(Command::Stop)));
        assert_eq!(binome("/arrêter"), Some(Parsed::Binome(Command::Stop)));
        assert_eq!(
            binome("/compact @Assistant"),
            Some(Parsed::Other {
                name: "compact".into(),
                line: "/compact".into()
            })
        );
        assert_eq!(
            binome("@Assistant /web agent client"),
            Some(Parsed::Other {
                name: "web".into(),
                line: "/web agent client".into()
            })
        );
        assert_eq!(
            binome("/mcp:outil-x a"),
            Some(Parsed::Other {
                name: "mcp:outil-x".into(),
                line: "/mcp:outil-x a".into()
            })
        );
        // Pas des commandes.
        for t in [
            "bonjour /compacter",
            "/",
            "/ compacter",
            "/tmp/x cassé",
            "//",
            "compacter",
        ] {
            assert_eq!(binome(t), None, "{t}");
        }
    }

    #[test]
    fn tokens_are_grouped_by_thousands() {
        assert_eq!(tokens(0), "0");
        assert_eq!(tokens(999), "999");
        assert_eq!(tokens(1_000), "1 000");
        assert_eq!(tokens(12_345), "12 345");
        assert_eq!(tokens(200_000), "200 000");
        assert_eq!(tokens(1_234_567), "1 234 567");
    }

    #[test]
    fn the_handoff_request_says_why_first() {
        let (compacter, garder) = (handoff_prompt(false), handoff_prompt(true));
        assert_eq!(
            compacter,
            format!("Binome va compacter ton contexte. {HANDOFF_PROMPT}")
        );
        assert_eq!(
            garder,
            format!(
                "L'humain garde un instantané de ton travail, pour pouvoir repartir d'ici plus tard. {HANDOFF_PROMPT}"
            )
        );
    }

    #[test]
    fn the_handoff_texts() {
        assert!(HANDOFF_PROMPT.contains("résumé de passation"));
        for title in ["Décisions", "État", "Fichiers", "Suite"] {
            assert!(HANDOFF_PROMPT.contains(title), "{title}");
        }
        assert_eq!(
            handoff_instruction("Suite : tester."),
            "\n\nRésumé de passation de ta session précédente :\nSuite : tester."
        );
        let c = ctx(170_000, Some(200_000), 80);
        assert_eq!(
            compacted_by_harness("Assistant", HandoffReason::Threshold, &c),
            "Contexte de « Assistant » compacté (seuil de 80 % atteint) par son harness (/compact). Résumé de passation enregistré."
        );
        assert_eq!(
            compacted_by_binome("Assistant", HandoffReason::Command, &c),
            "Contexte de « Assistant » compacté à ta demande par Binome : session neuve au prochain message, avec le résumé de passation."
        );
        assert_eq!(
            compacted_by_binome("A", HandoffReason::Harness, &c),
            compacted_by_binome("A", HandoffReason::Command, &c)
        );
    }

    #[test]
    fn the_context_report() {
        assert_eq!(
            report("Assistant", None, &[]),
            "« Assistant » n'a pas de session ouverte : son contexte est vide."
        );
        let commands = [
            HarnessCommand {
                name: "compact".into(),
                description: String::new(),
                hint: None,
            },
            HarnessCommand {
                name: "init".into(),
                description: String::new(),
                hint: None,
            },
        ];
        assert_eq!(
            report(
                "Assistant",
                Some(&ctx(12_345, Some(200_000), 80)),
                &commands
            ),
            "Contexte de « Assistant » : 12 345 / 200 000 jetons (6 %, annoncé par le harness). Compactage automatique à 80 % (160 000 jetons). Commandes du harness : /compact, /init."
        );
        let estimated = AgentContext {
            estimated: true,
            ..ctx(999, None, 75)
        };
        assert_eq!(
            report("A", Some(&estimated), &[]),
            "Contexte de « A » : 999 jetons (estimation) ; contexte max inconnu, règle-le dans les Réglages (Modèles). Compactage automatique à 75 %."
        );
        assert_eq!(
            report("A", Some(&ctx(1, Some(1_000), 0)), &[]),
            "Contexte de « A » : 1 / 1 000 jetons (0 %, annoncé par le harness). Compactage automatique désactivé."
        );
        assert_eq!(
            report("A", Some(&ctx(u64::MAX, Some(u64::MAX), 100)), &[]),
            format!(
                "Contexte de « A » : {} / {} jetons (100 %, annoncé par le harness). Compactage automatique à 100 % ({} jetons).",
                tokens(u64::MAX),
                tokens(u64::MAX),
                tokens(u64::MAX)
            )
        );
        // Un contexte max nul (annonce bizarre) n'est pas une division par zéro.
        assert!(report("A", Some(&ctx(5, Some(0), 80)), &[]).contains("contexte max inconnu"));
    }
}
