//! Quand un agent ne va pas au bout de son tour (voir `docs/pannes.md`) :
//! Binome relance un harness qui plante, passe à un modèle de secours, ou
//! s'arrête et dit pourquoi. L'humain peut aussi le mettre en pause.

use std::sync::Arc;

use binome_agents::SessionError;
use binome_core::protocol::{Activity, AgentState, ChatMessage, Pause, ServerMsg};
use binome_store::secours::Secours;
use binome_store::{ProjectAgent, ProjectInfo, Settings};
use time::OffsetDateTime;

use super::{Chat, Inner, Instance, Launch, Runtime, State, deconnecte, ensemble, flux};

/// Plus que toutes les relances de tous les modèles de secours : la boucle a
/// une fin quoi qu'il arrive.
const MAX_ESSAIS: u32 = 64;
/// Ce qu'on redonne au plus du texte d'un essai interrompu.
const MAX_REPRIS: usize = 4000;

/// Pourquoi un tour n'a pas abouti.
pub(super) enum Fin {
    /// Quelqu'un l'a arrêté : rien à reprendre.
    Arret(String),
    Panne(Box<Panne>),
}

pub(super) struct Panne {
    pub(super) etat: AgentState,
    /// Ce que l'humain lit.
    pub(super) texte: String,
    /// La cause, en court.
    pub(super) detail: String,
    /// Le harness s'est arrêté, ou n'a pas répondu : le relancer peut suffire.
    pub(super) plantage: bool,
    /// L'ordinateur où il travaillait est parti.
    pub(super) partie: Option<String>,
    /// Ce que l'agent avait commencé à répondre.
    pub(super) commence: Option<ChatMessage>,
}

impl Panne {
    /// L'agent ne peut pas être lancé, avant toute session.
    pub(super) fn reglage(texte: String) -> Fin {
        Fin::Panne(Box::new(Panne {
            etat: AgentState::Error,
            detail: texte.clone(),
            texte,
            plantage: false,
            partie: None,
            commence: None,
        }))
    }

    /// Il ne travaille que sur cette machine, et elle est éteinte.
    fn machine(agent: &ProjectAgent, nom: String) -> Fin {
        Fin::Panne(Box::new(Panne {
            etat: AgentState::Error,
            texte: format!(
                "L'agent « {} » ne travaille que sur « {nom} », qui est éteinte.",
                agent.name
            ),
            detail: format!("« {nom} » est éteinte"),
            plantage: false,
            partie: None,
            commence: None,
        }))
    }

    /// La session a échoué ; `commence` : pendant un tour, et ce qu'il en
    /// reste.
    pub(super) fn session(
        agent: &ProjectAgent,
        e: SessionError,
        commence: Option<ChatMessage>,
    ) -> Fin {
        let plantage = matches!(
            e,
            SessionError::Spawn(_) | SessionError::Timeout(_) | SessionError::Exited(_)
        );
        let partie = match &e {
            SessionError::Machine(nom) => Some(nom.clone()),
            _ => None,
        };
        let (etat, texte, detail) = match e {
            SessionError::NeedsAuth(detail) => {
                (AgentState::NeedsAuth, deconnecte(agent, &detail), detail)
            }
            e if commence.is_some() => (
                AgentState::Error,
                format!("L'agent « {} » a rencontré une erreur : {e}", agent.name),
                e.to_string(),
            ),
            e => (
                AgentState::Error,
                format!("L'agent « {} » n'a pas pu démarrer : {e}", agent.name),
                e.to_string(),
            ),
        };
        Fin::Panne(Box::new(Panne {
            etat,
            texte,
            detail,
            plantage,
            partie,
            commence,
        }))
    }

    /// Ce que l'essai suivant doit savoir de celui-ci : rien s'il n'avait
    /// rien fait.
    pub(super) fn a_reprendre(&self) -> Option<String> {
        let m = self.commence.as_ref()?;
        let faits: Vec<&str> = m
            .activities
            .iter()
            .filter_map(|a| match a {
                Activity::Tool { title, .. } => Some(title.as_str()),
                Activity::Plan { .. } => None,
            })
            .collect();
        // Une machine partie en plein tour a pu garder du travail qu'il n'avait
        // pas encore dit.
        if m.text.trim().is_empty() && faits.is_empty() && self.partie.is_none() {
            return None;
        }
        let mut dit = format!(
            "Un premier essai de ce tour s'est interrompu ({}). Vérifie l'état des fichiers et du canevas, et continue sans refaire ce qui est fait.",
            self.detail
        );
        if !faits.is_empty() {
            dit.push_str(&format!(
                "\nActions déjà lancées :\n- {}",
                faits.join("\n- ")
            ));
        }
        if !m.text.trim().is_empty() {
            let texte: String = m.text.trim().chars().take(MAX_REPRIS).collect();
            dit.push_str(&format!("\nDéjà écrit : {texte}"));
        }
        Some(dit)
    }
}

/// Un agent qui tourne sur un modèle de secours.
pub(super) struct EnSecours {
    modele: Secours,
    /// Son propre modèle, au moment du relais : changé depuis, on y revient.
    premier: Secours,
    /// Quand réessayer le premier ; `None` : quand l'humain le demande.
    jusqua: Option<OffsetDateTime>,
    /// Il attend le retour de sa machine, et rien d'autre.
    machine: bool,
}

impl EnSecours {
    /// L'agent tel qu'il tourne en ce moment.
    pub(super) fn sur(secours: Option<&Self>, agent: &ProjectAgent) -> ProjectAgent {
        let mut agent = agent.clone();
        if let Some(s) = secours.filter(|s| s.premier == Secours::de(&agent)) {
            s.modele.donner(&mut agent);
        }
        agent
    }
}

/// Le nom d'un modèle, tel que l'humain le lit.
fn nom(s: &Secours) -> String {
    let harness =
        binome_agents::catalog::agent(&s.harness).map_or(s.harness.clone(), |h| h.name.to_string());
    match &s.model {
        Some(m) => format!("{m} ({harness})"),
        None => harness,
    }
}

/// Le modèle qui suit `actuel` dans la liste ; `premier` : celui de l'agent,
/// qu'on ne reprend pas. Un doublon ne sert qu'une fois. `joignable` : sa
/// machine est là.
fn suivant<'a>(
    liste: &'a [Secours],
    actuel: Option<&Secours>,
    premier: &Secours,
    joignable: impl Fn(&Secours) -> bool,
) -> Option<&'a Secours> {
    let depuis = actuel.and_then(|a| liste.iter().position(|s| s == a));
    liste
        .iter()
        .enumerate()
        .skip(depuis.map_or(0, |i| i + 1))
        .find(|(i, s)| *s != premier && !liste[..*i].contains(s) && joignable(s))
        .map(|(_, s)| s)
}

/// « 45 min », « 2 h », « 1 h 30 ».
pub(super) fn duree(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m:02}"),
    }
}

impl Inner {
    /// Un tour, avec ses relances et ses modèles de secours. Rend la réponse,
    /// ou pourquoi il n'y en a pas.
    pub(super) async fn turn(
        self: &Arc<Self>,
        qui: &Instance,
        batch: Vec<ChatMessage>,
        attente: Option<&flux::Attente>,
    ) -> Result<ChatMessage, String> {
        let demandeurs = {
            let mut st = self.state.lock().unwrap();
            let rt = st.agents.get_mut(qui).map(|rt| &mut rt.retours);
            ensemble::demandeurs(&batch, rt)
        };
        let mut repris: Option<String> = None;
        let mut relances = 0;
        for _ in 0..MAX_ESSAIS {
            let essai = self.essai(qui, &batch, attente, demandeurs.clone(), repris.clone());
            let panne = match essai.await {
                Ok(done) => return Ok(done),
                Err(Fin::Arret(raison)) => return Err(raison),
                Err(Fin::Panne(panne)) => panne,
            };
            // Un essai qui n'a rien fait n'efface pas ce que sait le précédent.
            repris = panne.a_reprendre().or(repris);
            let mut st = self.state.lock().unwrap();
            if self.reprendre_ailleurs(&mut st, qui, &panne) {
                continue;
            }
            let Some(relance) = self.suite(&mut st, qui, &panne, relances) else {
                self.set_state(&mut st, qui, panne.etat, Some(panne.detail.clone()));
                self.post_system(&mut st, &panne.texte);
                return Err(panne.texte);
            };
            relances = if relance { relances + 1 } else { 0 };
        }
        Err(flux::ARRETE.into())
    }

    /// Son ordinateur est parti : le tour recommence, sur une autre machine s'il
    /// peut, sinon avec un modèle de secours, sinon au retour de la sienne. Dit
    /// au fil ce qui se passe, sauf si rien n'avait commencé.
    fn reprendre_ailleurs(self: &Arc<Self>, st: &mut State, qui: &Instance, panne: &Panne) -> bool {
        let Some(partie) = &panne.partie else {
            return false;
        };
        let places = self.agents.places();
        if let Some(machines) = self.machines.get() {
            machines.constater(&self.store, places, partie);
        }
        let (Ok(settings), Ok(project)) =
            (self.store.settings(), self.store.project(&self.project_id))
        else {
            return false;
        };
        let agent = project.agents.iter().find(|a| a.id == qui.agent());
        let (Some(agent), Some(rt)) = (agent, st.agents.get(qui)) else {
            return false;
        };
        if st.halted || st.closed || rt.arrete {
            return false;
        }
        let ou = match places.eteinte(&settings.machine_de(agent)) {
            None => "reprend ailleurs, avec ce qui est déjà dans le projet",
            // `sans_sa_machine` annonce le relais.
            Some(_) if self.releve(rt, agent, &settings).is_some() => return true,
            Some(_) => "attend son retour",
        };
        if panne.commence.is_some() {
            let texte = format!(
                "« {partie} » s'est éteinte pendant que « {} » y travaillait : son tour {ou}.",
                agent.name
            );
            self.post_system(st, &texte);
        }
        true
    }

    /// Le modèle de secours qui suit pour cet agent, parmi ceux dont la machine
    /// n'est pas éteinte.
    fn releve(&self, rt: &Runtime, agent: &ProjectAgent, settings: &Settings) -> Option<Secours> {
        let project = self.store.project(&self.project_id).ok()?;
        let reglages = settings.effective(&project.overrides, Some(&agent.overrides));
        let places = self.agents.places();
        suivant(
            &reglages.model_fallback,
            rt.secours.as_ref().map(|s| &s.modele),
            &Secours::de(agent),
            |s| {
                let ou = settings.machine_du_harness(&s.harness);
                places.eteinte(&ou).is_none()
            },
        )
        .cloned()
    }

    /// La machine de l'agent est éteinte et un modèle de secours peut prendre
    /// le relais : ce tour passe à lui. Sans relève, l'agent attend sa machine.
    pub(super) fn sans_sa_machine(
        &self,
        qui: &Instance,
        agent: &ProjectAgent,
        launch: &Launch,
    ) -> Option<Fin> {
        let Launch::Container(plan) = launch else {
            return None;
        };
        let nom = self.agents.places().eteinte(&plan.machine)?;
        let settings = self.store.settings().ok()?;
        let project = self.store.project(&self.project_id).ok()?;
        // Le sien, pas celui qui le remplace en ce moment.
        let sien = project.agents.iter().find(|a| a.id == agent.id)?;
        let st = self.state.lock().unwrap();
        self.releve(st.agents.get(qui)?, sien, &settings)?;
        Some(Panne::machine(agent, nom))
    }

    /// Après une panne : relancer (`Some(true)`), passer au modèle suivant
    /// (`Some(false)`), ou s'arrêter là. L'annonce dans le fil.
    fn suite(
        self: &Arc<Self>,
        st: &mut State,
        qui: &Instance,
        panne: &Panne,
        relances: u32,
    ) -> Option<bool> {
        let halted = st.halted || st.closed;
        let project = self.store.project(&self.project_id).ok()?;
        let agent = project.agents.iter().find(|a| a.id == qui.agent())?;
        let reglages = self.effective(&project, Some(&agent.overrides));
        let rt = st.agents.get_mut(qui)?;
        if halted || rt.arrete {
            return None;
        }
        if panne.plantage && relances < reglages.harness_restarts {
            let texte = format!("{} Binome le relance.", phrase(&panne.texte));
            self.post_system(st, &texte);
            return Some(true);
        }
        let settings = self.store.settings().ok()?;
        let Some(modele) = self.releve(rt, agent, &settings) else {
            // Au prochain message, on repart du premier.
            rt.secours = None;
            self.annoncer_secours(qui, None);
            return None;
        };
        let premier = Secours::de(agent);
        let sa_machine = self.agents.places().eteinte(&settings.machine_de(agent));
        let minutes = reglages.fallback_return;
        let retour = match (&sa_machine, minutes) {
            (Some(m), _) => format!(", et reprend {} quand « {m} » revient", nom(&premier)),
            (None, 0) => String::new(),
            (None, n) => format!(", et réessaie {} dans {}", nom(&premier), duree(n)),
        };
        let texte = format!(
            "{} Il continue avec {}{retour}.",
            phrase(&panne.texte),
            nom(&modele)
        );
        self.annoncer_secours(qui, Some(nom(&modele)));
        let delai = sa_machine.is_none() && minutes > 0;
        rt.secours = Some(EnSecours {
            modele,
            premier,
            jusqua: delai
                .then(|| OffsetDateTime::now_utc() + time::Duration::minutes(i64::from(minutes))),
            machine: sa_machine.is_some(),
        });
        self.post_system(st, &texte);
        Some(false)
    }

    fn annoncer_secours(&self, qui: &Instance, modele: Option<String>) {
        self.emit(&ServerMsg::AgentFallback {
            agent_id: qui.to_string(),
            thread: qui.fil().to_string(),
            model: modele,
        });
    }

    /// Donne à l'agent le modèle sur lequel il tourne en ce moment.
    pub(super) fn en_service(&self, st: &mut State, qui: &Instance, agent: &mut ProjectAgent) {
        let Some(rt) = st.agents.get_mut(qui) else {
            return;
        };
        let Some(s) = &rt.secours else { return };
        let revenue = s.machine
            && self.store.settings().is_ok_and(|reglages| {
                let sienne = reglages.machine_de(agent);
                self.agents.places().eteinte(&sienne).is_none()
            });
        let fini = revenue || s.jusqua.is_some_and(|t| t <= OffsetDateTime::now_utc());
        if fini || s.premier != Secours::de(agent) {
            rt.secours = None;
            self.annoncer_secours(qui, None);
        } else {
            s.modele.donner(agent);
        }
    }

    /// L'agent n'a pas lu cet avis sur sa copie : il l'aura au prochain essai.
    pub(super) fn garder_avis(&self, qui: &Instance, avis: Option<String>) {
        if let Some(avis) = avis
            && let Err(e) = self.code.prevenir_copie(&qui.cle(), avis)
        {
            Self::log_store_error("avis sur une copie non gardé", &e.texte());
        }
    }

    /// La raison de la pause d'un agent.
    pub(super) fn pause(&self, project: &ProjectInfo, agent_id: &str) -> Option<Pause> {
        project.pauses.get(agent_id).copied()
    }

    /// Le modèle de secours d'un agent, pour l'état donné à l'interface.
    pub(super) fn secours(rt: Option<&Runtime>) -> Option<String> {
        rt.and_then(|rt| rt.secours.as_ref())
            .map(|s| nom(&s.modele))
    }

    /// Met un agent en pause, ou l'en sort : il finit son tour, puis ce qu'on
    /// lui écrit l'attend. Rend `false` si rien n'a changé.
    pub(super) fn mettre_en_pause(
        self: &Arc<Self>,
        agent_id: &str,
        pause: Option<Pause>,
    ) -> Result<bool, String> {
        self.poser_pause(&mut self.state.lock().unwrap(), agent_id, pause)
    }

    pub(super) fn poser_pause(
        self: &Arc<Self>,
        st: &mut State,
        agent_id: &str,
        pause: Option<Pause>,
    ) -> Result<bool, String> {
        let mut avant = None;
        self.store
            .update_project(&self.project_id, |p| {
                avant = p.pauses.get(agent_id).copied();
                match pause {
                    Some(raison) => p.pauses.insert(agent_id.to_string(), raison),
                    None => p.pauses.remove(agent_id),
                };
            })
            .map_err(|e| e.to_string())?;
        if avant == pause {
            return Ok(false);
        }
        self.emit(&ServerMsg::AgentPause {
            agent_id: agent_id.to_string(),
            pause,
        });
        if pause.is_none() {
            for qui in st.instances_de(agent_id) {
                self.reveiller(st, &qui);
            }
            self.revoir_les_files();
        }
        Ok(true)
    }

    /// Un agent commence ou finit : la file de tâches s'accorde. Rien ne se
    /// fait ici même, le verrou de l'état peut être tenu.
    pub(super) fn revoir_les_files(&self) {
        let (Some(salle), Ok(runtime)) = (
            self.salle.get().cloned(),
            tokio::runtime::Handle::try_current(),
        ) else {
            return;
        };
        runtime.spawn(async move {
            if let Some(salle) = salle.upgrade() {
                salle.revoir_les_files();
            }
        });
    }

    /// Lance la tâche d'un agent, s'il a de quoi faire et n'en a pas déjà une.
    pub(super) fn reveiller(self: &Arc<Self>, st: &mut State, qui: &Instance) {
        let closed = st.closed;
        let Some(rt) = st.agents.get_mut(qui) else {
            return;
        };
        if closed || rt.running || (rt.pending.is_empty() && rt.control.is_none()) {
            return;
        }
        rt.running = true;
        self.revoir_les_files();
        let inner = Arc::clone(self);
        let id = qui.clone();
        rt.task = Some(tokio::spawn(async move { inner.run_agent(id).await }));
    }
}

/// Une cause suivie d'une autre phrase finit par un point.
fn phrase(texte: &str) -> String {
    let texte = texte.trim_end();
    if texte.ends_with(['.', '!', '?', '…']) {
        texte.to_string()
    } else {
        format!("{texte}.")
    }
}

impl Chat {
    /// Met un agent en pause ou l'en sort, à la demande de l'humain.
    pub(crate) fn pauser(&self, agent_id: &str, pause: bool) -> Result<(), String> {
        let agent = self
            .project()
            .and_then(|p| p.agents.into_iter().find(|a| a.id == agent_id))
            .ok_or("Cet agent n'est plus dans le projet.")?;
        if !pause {
            self.inner.lever_les_freins(agent_id)?;
        }
        if !self
            .inner
            .mettre_en_pause(agent_id, pause.then_some(Pause::Human))?
        {
            return Ok(());
        }
        let quoi = if pause {
            "est en pause : ce que tu lui écris l'attend."
        } else {
            "reprend."
        };
        self.say_system(&format!("« {} » {quoi}", agent.name));
        Ok(())
    }

    /// L'agent revient à son propre modèle dès son prochain tour.
    pub(crate) fn premier_modele(&self, agent_id: &str) {
        let mut st = self.inner.state.lock().unwrap();
        for qui in st.instances_de(agent_id) {
            let rt = st.agents.get_mut(&qui);
            if rt.is_some_and(|rt| rt.secours.take().is_some()) {
                self.inner.annoncer_secours(&qui, None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::inst;
    use binome_core::Actor;
    use binome_core::protocol::MessageStatus;

    fn s(harness: &str, model: Option<&str>) -> Secours {
        Secours {
            harness: harness.into(),
            model: model.map(String::from),
            effort: None,
        }
    }

    /// Toutes les machines sont là.
    fn suite_de<'a>(l: &'a [Secours], a: Option<&Secours>, p: &Secours) -> Option<&'a Secours> {
        suivant(l, a, p, |_| true)
    }

    #[test]
    fn a_model_whose_machine_is_off_is_skipped() {
        let liste = [s("pi", None), s("codex", None)];
        let joignable = |s: &Secours| s.harness != "pi";
        let autre = s("claude", None);
        let apres = |a: Option<&Secours>| suivant(&liste, a, &autre, joignable);
        assert_eq!(apres(None), Some(&liste[1]));
        assert_eq!(apres(Some(&liste[1])), None);
    }

    #[test]
    fn the_next_model_follows_the_list_and_skips_the_agent_s_own() {
        let (a, b, c) = (s("codex", Some("a")), s("codex", Some("b")), s("pi", None));
        let liste = [a.clone(), b.clone(), c.clone()];
        let autre = s("claude", None);
        assert_eq!(suite_de(&liste, None, &autre), Some(&a));
        assert_eq!(suite_de(&liste, None, &a), Some(&b));
        assert_eq!(suite_de(&liste, Some(&a), &b), Some(&c));
        assert_eq!(suite_de(&liste, Some(&c), &autre), None);
        // La liste a changé entre-temps : on la reprend du début.
        assert_eq!(suite_de(&liste, Some(&s("x", None)), &autre), Some(&a));
        assert_eq!(suite_de(&[], None, &autre), None);
        // Un doublon est sauté : la liste a toujours une fin.
        let doublon = [a.clone(), b.clone(), a.clone(), c.clone()];
        assert_eq!(suite_de(&doublon, Some(&b), &autre), Some(&c));
        assert_eq!(suite_de(&doublon[..3], Some(&b), &autre), None);
    }

    fn plantee(plantage: bool) -> Panne {
        Panne {
            etat: AgentState::Error,
            texte: "Il a planté".into(),
            detail: "planté".into(),
            plantage,
            partie: None,
            commence: None,
        }
    }

    /// Une machine éteinte ne compte pas comme un harness qui plante : le tour
    /// reprend ailleurs, attend sa machine, ou passe au modèle de secours.
    #[tokio::test]
    async fn a_turn_cut_by_its_machine_starts_again() {
        let dir = tempfile::tempdir().unwrap();
        let (chat, id, _) = super::super::tests::chat_in(dir.path(), vec![]);
        let inner = &chat.inner;
        let places = inner.agents.places();
        let machine = |allumee| binome_machines::Machine {
            coeurs: binome_machines::Coeurs::milliemes(1000),
            memoire_mo: 1000,
            gpu: false,
            allumee,
            plafonds: Default::default(),
            projets: None,
        };
        places.regler_machine("tour", machine(true)).unwrap();
        let commence =
            super::super::new_message(&Actor::system(), "fil", "", MessageStatus::Streaming);
        let agent = ProjectAgent::new("opencode", Default::default());
        let partie = |commence: Option<&ChatMessage>| {
            let e = SessionError::Machine("tour".into());
            match Panne::session(&agent, e, commence.cloned()) {
                Fin::Panne(p) if !p.plantage && p.partie.as_deref() == Some("tour") => *p,
                _ => panic!("la machine partie se dit"),
            }
        };
        // Même sans un mot : le travail a pu commencer.
        let repris = partie(Some(&commence)).a_reprendre().unwrap();
        assert!(repris.contains("premier essai"), "{repris}");
        assert_eq!(partie(None).a_reprendre(), None);

        let dernier = || {
            let fil = inner
                .journal
                .lock()
                .unwrap()
                .recent_messages_in("fil", 1)
                .unwrap();
            fil.last().map(|m| m.text.clone()).unwrap_or_default()
        };
        let mut st = inner.state.lock().unwrap();
        let essayer = |st: &mut State, arrete, panne: &Panne| {
            let mut rt = Runtime::new();
            rt.arrete = arrete;
            st.agents.insert("a1".into(), rt);
            inner.reprendre_ailleurs(st, &inst("a1"), panne)
        };
        assert!(!essayer(&mut st, false, &plantee(true)));
        assert!(!essayer(&mut st, true, &partie(Some(&commence))));
        assert!(essayer(&mut st, false, &partie(None)));
        assert!(!dernier().contains("« tour »"));
        assert!(essayer(&mut st, false, &partie(Some(&commence))));
        assert!(dernier().contains("reprend ailleurs"), "{}", dernier());

        let lier = |secours: Option<Vec<Secours>>| {
            let regle = inner.store.update_project(&id, |p| {
                p.agents[0].machine = Some(binome_machines::Choix::Seulement("tour".into()));
                p.overrides.model_fallback = secours;
            });
            regle.unwrap();
        };
        lier(None);
        places.regler_machine("tour", machine(false)).unwrap();
        assert!(essayer(&mut st, false, &partie(Some(&commence))));
        assert!(dernier().contains("attend son retour"), "{}", dernier());
        // Le relais s'annonce lui-même.
        lier(Some(vec![s("codex", Some("b"))]));
        let avant = dernier();
        inner.post_system(&mut st, "témoin");
        assert!(essayer(&mut st, false, &partie(Some(&commence))));
        assert!(avant != dernier() && dernier() == "témoin");
        for (halted, closed) in [(true, false), (false, true)] {
            (st.halted, st.closed) = (halted, closed);
            assert!(!essayer(&mut st, false, &partie(None)));
        }
    }

    #[tokio::test]
    async fn a_broken_turn_starts_again_only_if_nobody_stopped_it() {
        let dir = tempfile::tempdir().unwrap();
        let (chat, _, _) = super::super::tests::chat_in(dir.path(), vec![]);
        let mut st = chat.inner.state.lock().unwrap();
        // (arrêt d'urgence, agent arrêté, projet fermé) : la suite donnée.
        for (halted, arrete, closed, suite) in [
            (false, false, false, Some(true)),
            (false, true, false, None),
            (true, false, false, None),
            (false, false, true, None),
        ] {
            let mut rt = Runtime::new();
            rt.arrete = arrete;
            st.agents.insert("a1".into(), rt);
            (st.halted, st.closed) = (halted, closed);
            let dit = chat.inner.suite(&mut st, &inst("a1"), &plantee(true), 0);
            assert_eq!(dit, suite, "{halted} {arrete} {closed}");
        }
    }

    #[tokio::test]
    async fn the_first_model_is_tried_again_only_after_a_delay_if_there_is_one() {
        let dir = tempfile::tempdir().unwrap();
        let (chat, id, _) = super::super::tests::chat_in(dir.path(), vec![]);
        for (delai, revient) in [(0, false), (30, true)] {
            let regle = chat.inner.store.update_project(&id, |p| {
                p.overrides.model_fallback = Some(vec![s("codex", Some("b"))]);
                p.overrides.fallback_return = Some(delai);
            });
            regle.unwrap();
            let mut st = chat.inner.state.lock().unwrap();
            st.agents.insert("a1".into(), Runtime::new());
            let suite = chat.inner.suite(&mut st, &inst("a1"), &plantee(false), 0);
            assert_eq!(suite, Some(false));
            let en_secours = st.agents[&inst("a1")].secours.as_ref().unwrap();
            assert_eq!(en_secours.jusqua.is_some(), revient, "{delai}");
        }
    }

    #[tokio::test]
    async fn an_agent_goes_back_to_its_model_after_the_delay_or_once_it_changed() {
        let dir = tempfile::tempdir().unwrap();
        let (chat, id, _) = super::super::tests::chat_in(dir.path(), vec![]);
        let agent = chat.inner.store.project(&id).unwrap().agents[0].clone();
        let (sien, autre) = (Secours::de(&agent), s("codex", Some("b")));
        let la = OffsetDateTime::now_utc();
        let (passe, futur) = (la - time::Duration::HOUR, la + time::Duration::HOUR);
        let mut st = chat.inner.state.lock().unwrap();
        for (premier, jusqua, reste) in [
            (&sien, None, true),
            (&sien, Some(futur), true),
            (&sien, Some(passe), false),
            (&s("pi", None), None, false),
        ] {
            let mut rt = Runtime::new();
            rt.secours = Some(EnSecours {
                modele: autre.clone(),
                premier: premier.clone(),
                jusqua,
                machine: false,
            });
            st.agents.insert("a1".into(), rt);
            let mut en_service = agent.clone();
            chat.inner.en_service(&mut st, &inst("a1"), &mut en_service);
            assert_eq!(st.agents[&inst("a1")].secours.is_some(), reste);
            assert_eq!(Secours::de(&en_service) == autre, reste);
        }
    }

    #[test]
    fn the_other_model_only_replaces_the_one_that_failed() {
        let agent = ProjectAgent::new("opencode", Default::default());
        let sur = |premier: Secours| {
            let secours = EnSecours {
                modele: s("codex", Some("b")),
                premier,
                jusqua: None,
                machine: false,
            };
            Secours::de(&EnSecours::sur(Some(&secours), &agent))
        };
        assert_eq!(sur(Secours::de(&agent)), s("codex", Some("b")));
        // Son modèle a changé depuis : c'est le nouveau qui sert.
        assert_eq!(sur(s("pi", None)), Secours::de(&agent));
        assert_eq!(EnSecours::sur(None, &agent), agent);
    }

    #[test]
    fn words_for_the_human() {
        assert_eq!(nom(&s("codex", None)), "Codex");
        assert_eq!(nom(&s("codex", Some("gpt"))), "gpt (Codex)");
        assert_eq!(nom(&s("inconnu", Some("x"))), "x (inconnu)");
        assert_eq!(
            [45, 60, 90, 125].map(duree),
            ["45 min", "1 h", "1 h 30", "2 h 05"]
        );
        assert_eq!(
            ["a", "a. ", "a !", "a…"].map(phrase),
            ["a.", "a.", "a !", "a…"]
        );
    }

    #[test]
    fn a_broken_turn_tells_what_it_had_done() {
        let agent = ProjectAgent::new("opencode", Default::default());
        let panne = |m: Option<ChatMessage>| match Panne::session(
            &agent,
            SessionError::Exited(" (boum)".into()),
            m,
        ) {
            Fin::Panne(p) => p,
            Fin::Arret(_) => panic!("une panne"),
        };
        assert_eq!(panne(None).a_reprendre(), None);
        assert!(panne(None).texte.contains("n'a pas pu démarrer"));
        let mut m = super::super::new_message(&Actor::system(), "fil", " ", MessageStatus::Error);
        assert_eq!(panne(Some(m.clone())).a_reprendre(), None);
        m.text = "é".repeat(MAX_REPRIS + 1);
        let p = panne(Some(m.clone()));
        assert!(p.plantage && p.texte.contains("a rencontré une erreur"));
        let dit = p.a_reprendre().unwrap();
        assert!(dit.contains("(le harness s'est arrêté (boum))"), "{dit}");
        assert_eq!(
            dit.rsplit(" : ").next().unwrap().chars().count(),
            MAX_REPRIS
        );
        assert!(!dit.contains("Actions"));
        m.text.clear();
        m.activities.push(binome_core::protocol::Activity::tool(
            "1",
            "Écrit a.txt",
            binome_core::protocol::ToolStatus::Completed,
        ));
        let dit = panne(Some(m)).a_reprendre().unwrap();
        assert!(
            dit.ends_with("Actions déjà lancées :\n- Écrit a.txt"),
            "{dit}"
        );
    }

    #[test]
    fn only_a_stopped_or_silent_harness_is_a_crash() {
        let agent = ProjectAgent::new("opencode", Default::default());
        let plante = |e| match Panne::session(&agent, e, None) {
            Fin::Panne(p) => (p.plantage, p.etat),
            Fin::Arret(_) => panic!("une panne"),
        };
        assert_eq!(plante(SessionError::Timeout(3)), (true, AgentState::Error));
        assert_eq!(
            plante(SessionError::Spawn(std::io::Error::other("x"))),
            (true, AgentState::Error)
        );
        assert_eq!(
            plante(SessionError::Rejected("limite".into())),
            (false, AgentState::Error)
        );
        assert_eq!(
            plante(SessionError::NeedsAuth("x".into())),
            (false, AgentState::NeedsAuth)
        );
    }
}
