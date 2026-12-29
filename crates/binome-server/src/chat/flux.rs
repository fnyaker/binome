//! Ce que la conversation fait pour les flux (voir `docs/flux.md`) : donner
//! une étape à un agent et attendre sa réponse, créer un agent jetable, poser
//! une question à un modèle sans outils, et laisser un flux juger la fin d'un
//! tour.

use std::collections::HashMap;
use std::sync::Arc;

use binome_agents::{Event, HANDSHAKE_TIMEOUT, Session, SessionConfig, StopReason};
use binome_core::protocol::{Activity, AgentState, ApprovalKind, ChatMessage, MessageStatus};
use binome_core::{Actor, ActorKind};
use binome_langue::{dire, texte, tr};
use binome_store::heritage::{ApprovalMode, Overrides};
use binome_store::{AuditKind, ProjectAgent};
use tokio::sync::{mpsc, oneshot};

use super::agents::{free_name, name_taken};
use super::serveurs::Externes;
use super::{
    CONTAINER_WORKDIR, Chat, Inner, Instance, Launch, MAIN_CHANNEL, Place, ailleurs, new_message,
    split_first_channel,
};
use crate::room::Room;

/// Un agent arrêté avant d'avoir répondu.
pub(crate) const ARRETE: &str = texte!("L'agent a été arrêté.");
/// L'auteur de ce qu'écrit un flux, et le créateur d'un agent jetable.
pub(crate) const PREFIXE: &str = "flux:";
/// Ce qui suit chaque consigne : la réponse passe telle quelle à la suite.
const SUITE: &str = texte!(
    "\n\n(Ta réponse est donnée telle quelle à l'étape suivante du flux : finis par le résultat seul.)"
);

/// Une réponse qu'un flux attend.
pub(crate) struct Attente {
    pub(super) agent: Instance,
    pub(super) execution: String,
    /// Reçoit l'id du message que l'agent commence à écrire.
    pub(super) commence: Box<dyn Fn(&str) + Send + Sync>,
    pub(super) fin: oneshot::Sender<Result<ChatMessage, String>>,
}

/// Un agent remis au travail par un flux de fin de tour.
pub(super) struct Renvoi {
    /// Le message qui le lui dit.
    message: String,
    fois: u32,
    /// À qui sa réponse devait revenir.
    demandeurs: Vec<Instance>,
    /// Ce qu'on lui avait demandé au départ.
    demande: String,
    /// Pour régler un conflit : une fois seulement par demande.
    conflit: bool,
}

impl Renvoi {
    /// L'humain a corrigé l'agent en route : `correction` continue la demande
    /// de `batch`, et celle d'un renvoi `avant` elle.
    pub(super) fn corrige(
        correction: String,
        batch: &[ChatMessage],
        mut demandeurs: Vec<Instance>,
        avant: Option<Renvoi>,
    ) -> Self {
        let avant = avant.filter(|r| batch.iter().any(|m| m.id == r.message));
        let textes: Vec<&str> = batch.iter().map(|m| m.text.as_str()).collect();
        let (fois, demande, conflit) = match avant {
            Some(r) => {
                demandeurs.extend(r.demandeurs);
                (r.fois, r.demande, r.conflit)
            }
            None => (0, textes.join("\n\n"), false),
        };
        Self {
            message: correction,
            fois,
            demandeurs,
            demande,
            conflit,
        }
    }
}

/// Qui parle quand un flux écrit.
pub(crate) fn acteur(flux: &str, nom: &str) -> Actor {
    Actor {
        id: format!("{PREFIXE}{flux}"),
        name: tr!("Flux « {nom} »"),
        kind: ActorKind::System,
    }
}

pub(crate) fn est_jetable(agent: &ProjectAgent) -> bool {
    agent
        .spawned_by
        .as_deref()
        .is_some_and(|s| s.starts_with(PREFIXE))
}

/// Les messages du prochain tour : un message attendu par un flux est traité
/// seul, les autres d'un même canal ensemble.
pub(super) fn lot(
    mut pending: Vec<ChatMessage>,
    attentes: &HashMap<String, Attente>,
) -> (Vec<ChatMessage>, Vec<ChatMessage>) {
    if pending
        .first()
        .is_some_and(|m| attentes.contains_key(&m.id))
    {
        let reste = pending.split_off(1);
        return (pending, reste);
    }
    let premier = pending.iter().position(|m| attentes.contains_key(&m.id));
    let mut apres = pending.split_off(premier.unwrap_or(pending.len()));
    let (batch, mut reste) = split_first_channel(pending);
    reste.append(&mut apres);
    (batch, reste)
}

/// Ce que l'agent dit après son dernier outil : ses commentaires en route ne
/// sont pas son résultat.
pub(crate) fn conclusion(m: &ChatMessage) -> String {
    let fin = m
        .activities
        .iter()
        .filter_map(|a| match a {
            Activity::Tool { at, .. } => Some(*at),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    let unites: Vec<u16> = m.text.encode_utf16().collect();
    let apres = String::from_utf16_lossy(unites.get(fin..).unwrap_or_default());
    match apres.trim() {
        "" => m.text.trim().to_string(),
        t => t.to_string(),
    }
}

/// Un modèle à interroger sans outils.
pub(crate) struct ModeleSeul<'a> {
    pub(crate) serveur: &'a str,
    pub(crate) harness: &'a str,
    pub(crate) modele: &'a str,
    pub(crate) effort: &'a str,
}

/// Au nom de qui un agent est sollicité, et où on le suit.
pub(crate) struct Etape {
    pub(crate) de: Actor,
    pub(crate) canal: String,
    pub(crate) execution: String,
}

fn rempli(t: &str) -> Option<String> {
    Some(t.trim().to_string()).filter(|t| !t.is_empty())
}

impl Chat {
    /// Ce qui ne doit jamais s'afficher.
    pub(crate) fn masque(&self) -> Arc<binome_store::coffre::Masque> {
        self.inner.masque()
    }

    /// Un agent vient d'écrire un flux : doit-il attendre l'accord de l'humain ?
    pub(crate) fn flux_a_valider(&self, agent_id: &str, nom: &str) -> bool {
        let inner = &self.inner;
        let mode = inner.approval_mode(agent_id, ApprovalKind::Flow);
        let accorde = inner.granted(agent_id, ApprovalKind::Flow, mode);
        let issue = if accorde {
            tr!("automatique")
        } else {
            tr!("demandée")
        };
        let titre = tr!("Flux « {nom} »");
        let sorte = super::securite::kind_label(ApprovalKind::Flow);
        inner.audit(agent_id, AuditKind::Approval, &titre, sorte, issue);
        !accorde
    }

    /// L'humain a validé le flux de cet agent.
    pub(crate) fn flux_valide(&self, agent_id: &str, nom: &str) {
        let inner = &self.inner;
        if inner.approval_mode(agent_id, ApprovalKind::Flow) == ApprovalMode::First {
            inner.remember(agent_id, ApprovalKind::Flow);
        }
        let titre = tr!("Flux « {nom} »");
        let sorte = super::securite::kind_label(ApprovalKind::Flow);
        inner.audit(
            agent_id,
            AuditKind::Approval,
            &titre,
            sorte,
            tr!("accordée"),
        );
    }

    /// Un flux écrit dans le fil ou un canal ; personne ne le reçoit.
    pub(crate) fn dire_du_flux(&self, flux: (&str, &str), canal: &str, texte: &str) {
        let inner = &self.inner;
        let st = inner.state.lock().unwrap();
        if !st.closed {
            let canal = inner.canal_ou_fil(canal);
            let de = acteur(flux.0, flux.1);
            inner.publish(&mut new_message(&de, &canal, texte, MessageStatus::Done));
        }
    }

    /// Un message de l'humain que personne ne reçoit : une commande.
    pub(crate) fn noter_commande(&self, de: &Actor, canal: &str, texte: &str) {
        let inner = &self.inner;
        let st = inner.state.lock().unwrap();
        if !st.closed && inner.channel_exists(canal) {
            inner.publish(&mut new_message(de, canal, texte, MessageStatus::Done));
        }
    }

    /// La salle, une fois créée : les flux de fin de tour en ont besoin.
    pub(crate) fn relier(&self, salle: std::sync::Weak<Room>) {
        let _ = self.inner.salle.set(salle);
    }

    /// Un message de l'humain relance tout après un arrêt d'urgence ; lancer
    /// un flux à la main aussi.
    pub(crate) fn reprendre(&self) {
        self.inner.state.lock().unwrap().halted = false;
    }

    /// L'exécution que sert le tour en cours de l'agent.
    pub(crate) fn sert(&self, qui: &Instance) -> Option<String> {
        self.inner
            .state
            .lock()
            .unwrap()
            .agents
            .get(qui)?
            .sert
            .clone()
    }

    /// L'agent travaille-t-il pour un flux, dans un de ses fils ?
    pub(crate) fn sert_un_flux(&self, agent_id: &str) -> bool {
        let st = self.inner.state.lock().unwrap();
        st.agents
            .iter()
            .any(|(qui, rt)| qui.agent() == agent_id && rt.sert.is_some())
    }

    /// Le canal où l'on suit ces agents.
    fn canal_nomme(&self, nom: &str, agent_id: &str) -> Result<String, String> {
        // Le verrou d'état : deux étapes parallèles n'en ouvrent pas deux.
        let _st = self.inner.state.lock().unwrap();
        if let Some(c) = self.inner.find_channel(nom) {
            return Ok(c.id);
        }
        self.inner
            .open_channel(
                &super::Origine {
                    par: agent_id,
                    parent: None,
                },
                Some(nom),
                &[agent_id.to_string()],
                Default::default(),
            )
            .map(|c| c.id)
    }

    /// L'agent, dans le fil de ce nom.
    pub(crate) fn instance_nommee(&self, nom: &str, agent: &str) -> Result<Instance, String> {
        Ok(Instance::new(agent, &self.canal_nomme(nom, agent)?))
    }

    /// Donne `texte` à l'agent et attend sa réponse. `commence` reçoit l'id du
    /// message qu'il écrit, pour le suivre en direct.
    pub(crate) async fn demander_pour_flux(
        &self,
        flux: (&str, &str),
        execution: &str,
        agent_id: &str,
        texte: &str,
        commence: Box<dyn Fn(&str) + Send + Sync>,
    ) -> Result<ChatMessage, String> {
        let etape = Etape {
            de: acteur(flux.0, flux.1),
            canal: tr!("Flux · {}", flux.1),
            execution: execution.to_string(),
        };
        self.demander(
            etape,
            agent_id,
            &format!("{texte}{}", dire(SUITE)),
            commence,
        )
        .await
    }

    /// Comme [`Chat::demander_pour_flux`], au nom de `etape`.
    pub(crate) async fn demander(
        &self,
        etape: Etape,
        agent_id: &str,
        texte: &str,
        commence: Box<dyn Fn(&str) + Send + Sync>,
    ) -> Result<ChatMessage, String> {
        let execution = etape.execution;
        let qui = self.instance_nommee(&etape.canal, agent_id)?;
        let mut message = new_message(&etape.de, qui.fil(), texte, MessageStatus::Done);
        let (fin, reponse) = oneshot::channel();
        let id = message.id.clone();
        {
            let mut st = self.inner.state.lock().unwrap();
            if st.closed {
                return Err(tr!("Le projet est fermé.").into());
            }
            self.inner.publish(&mut message);
            let attente = Attente {
                agent: qui.clone(),
                execution: execution.clone(),
                commence,
                fin,
            };
            st.attentes.insert(id.clone(), attente);
            self.inner.enqueue(&mut st, &qui, message);
        }
        let _oubli = Oubli {
            inner: Arc::clone(&self.inner),
            message: id,
            agent: qui,
            execution,
        };
        reponse.await.unwrap_or_else(|_| Err(dire(ARRETE).into()))
    }

    /// Ajoute au projet un agent le temps d'une étape ; il part avec l'objet
    /// rendu.
    pub(crate) fn creer_jetable(
        &self,
        execution: &str,
        nom: &str,
        base: Option<&ProjectAgent>,
        choix: (&str, &str, &str),
        reglages: Overrides,
    ) -> Result<Jetable, String> {
        let (harness, modele, effort) = choix;
        let (harness, copie) = match (rempli(harness), base) {
            (Some(h), Some(b)) => (h.clone(), Some(b).filter(|b| b.harness == h)),
            (Some(h), None) => (h, None),
            (None, Some(b)) => (b.harness.clone(), Some(b)),
            (None, None) => return Err(tr!("L'étape n'a ni agent ni programme.").into()),
        };
        let mut agent = ProjectAgent {
            id: binome_core::new_id(),
            name: String::new(),
            harness,
            model: rempli(modele).or_else(|| copie?.model.clone()),
            effort: rempli(effort).or_else(|| copie?.effort.clone()),
            machine: copie.and_then(|b| b.machine.clone()),
            role: base.and_then(|b| b.role.clone()),
            max_instances: None,
            efforts: None,
            options: copie.map(|b| b.options.clone()).unwrap_or_default(),
            spawned_by: Some(format!("{PREFIXE}{execution}")),
            based_on: base.map(|b| b.id.clone()),
            folders: base.and_then(|b| b.folders.clone()),
            mcp: base.and_then(|b| b.mcp.clone()),
            overrides: reglages,
        };
        let info = self
            .inner
            .store
            .update_project(&self.inner.project_id, |p| {
                agent.name = if name_taken(&p.agents, nom) {
                    free_name(&p.agents, nom)
                } else {
                    nom.to_string()
                };
                p.agents.push(agent.clone());
            })
            .map_err(|e| tr!("Agent jetable impossible à créer : {e}"))?;
        self.inner.emit_agents(&info.agents);
        Ok(Jetable {
            inner: Arc::clone(&self.inner),
            id: agent.id,
        })
    }

    /// Les agents jetables qu'un arrêt de Binome a laissés dans le projet. Un
    /// sous-agent d'avant les fils devient un agent comme les autres.
    pub(crate) fn retirer_les_jetables(&self) {
        let reste = self
            .project()
            .is_some_and(|p| p.agents.iter().any(ProjectAgent::de_passage));
        if reste {
            let _ = self
                .inner
                .store
                .update_project(&self.inner.project_id, |p| {
                    p.agents.retain(|a| !est_jetable(a));
                    for a in &mut p.agents {
                        a.spawned_by = None;
                        a.based_on = None;
                    }
                });
        }
    }

    /// Une question à un modèle, sans outil, sans mémoire et sans rien du
    /// projet : un serveur local répond directement, un harness dans une
    /// session nue, depuis un dossier vide.
    pub(crate) async fn demander_au_modele(
        &self,
        qui: ModeleSeul<'_>,
        consigne: &str,
        texte: &str,
    ) -> Result<String, String> {
        if !qui.serveur.trim().is_empty() {
            let decouverte = self.inner.agents.snapshot().await;
            let serveur = decouverte
                .local_servers
                .iter()
                .find(|s| s.id == qui.serveur.trim())
                .ok_or_else(|| tr!("Le serveur de modèles « {} » ne répond pas.", qui.serveur))?;
            return binome_agents::local::demander(serveur, qui.modele, consigne, texte)
                .await
                .map_err(|e| tr!("Le modèle « {} » n'a pas répondu : {e}.", qui.modele));
        }
        let inner = &self.inner;
        let project = self.project().ok_or(tr!("Projet illisible."))?;
        let agent = ProjectAgent {
            id: binome_core::new_id(),
            name: tr!("Modèle").into(),
            harness: qui.harness.trim().to_string(),
            model: rempli(qui.modele),
            effort: rempli(qui.effort),
            machine: None,
            role: None,
            max_instances: None,
            efforts: None,
            options: Default::default(),
            spawned_by: None,
            based_on: None,
            folders: Some(Vec::new()),
            mcp: Some(Vec::new()),
            overrides: Default::default(),
        };
        let qui = Instance::principale(&agent.id);
        let resolu = inner.resolve_agent(&qui, project, agent.clone()).await?;
        let vide = match &resolu.launch {
            Launch::Container(plan) if plan.effective.project_container => {
                // Là où le conteneur du projet le voit.
                let a_part = crate::rust::dossier(&inner.store, &inner.project_id);
                std::fs::create_dir_all(&a_part).and_then(|()| tempfile::tempdir_in(a_part))
            }
            _ => tempfile::tempdir(),
        };
        let vide = vide.map_err(|e| tr!("Dossier temporaire : {e}"))?;
        let echec = |e: binome_agents::SessionError| tr!("Le modèle n'a pas pu démarrer : {e}");
        let (command, agent_cwd, cleanup, _ouvert) = match resolu.launch {
            Launch::Pc(command) => (command, None, None, None),
            Launch::Container(mut plan) => {
                let raison = tr!("un modèle sans projet tourne sur le serveur");
                plan.machine = ailleurs::au_serveur(&plan.machine, raison)?;
                let place = Place {
                    workdir: vide.path().to_path_buf(),
                    folders: Vec::new(),
                    lecture: false,
                    copie: None,
                    partage: None,
                    retires: Vec::new(),
                };
                let l = inner
                    .container_launch(&qui, &agent, &plan, &place, &[], &Externes::default())
                    .await
                    .map_err(echec)?;
                (
                    l.commande,
                    Some(CONTAINER_WORKDIR.into()),
                    Some(l.retirer),
                    // À garder tant qu'il tourne.
                    Some((l.gate, l.suivi, l.place, l.chez)),
                )
            }
        };
        let session = Session::start(SessionConfig {
            command,
            cwd: vide.path().to_path_buf(),
            agent_cwd,
            cleanup,
            model: agent.model,
            effort: agent.effort,
            options: agent.options,
            mcp_servers: Vec::new(),
            timeout: HANDSHAKE_TIMEOUT,
        })
        .await
        .map_err(echec)?;
        let (tx, mut evenements) = mpsc::unbounded_channel();
        let blocs: Vec<String> = [consigne, texte]
            .iter()
            .filter(|t| !t.trim().is_empty())
            .map(|t| t.to_string())
            .collect();
        let demande = session.prompt(&blocs, tx);
        tokio::pin!(demande);
        let mut recu = String::new();
        let mut lire = |e: Event| {
            // Il n'a pas d'outils : une demande laissée sans réponse est refusée.
            if let Event::Text(t) = e {
                recu.push_str(&t);
            }
        };
        let fin = loop {
            tokio::select! {
                Some(e) = evenements.recv() => lire(e),
                fin = &mut demande => break fin,
            }
        };
        while let Ok(e) = evenements.try_recv() {
            lire(e);
        }
        match fin {
            Ok(StopReason::Cancelled) => Err(dire(ARRETE).into()),
            Ok(_) => Ok(inner.masque().mask(recu.trim())),
            Err(e) => Err(tr!("Le modèle n'a pas répondu : {e}")),
        }
    }
}

/// Un agent jetable du projet ; lâché, il s'arrête et disparaît.
pub(crate) struct Jetable {
    inner: Arc<Inner>,
    pub(crate) id: String,
}

impl Drop for Jetable {
    fn drop(&mut self) {
        let mut st = self.inner.state.lock().unwrap();
        for qui in st.instances_de(&self.id) {
            self.inner.stop_runtime(&mut st, &qui);
        }
        let projet = self
            .inner
            .store
            .update_project(&self.inner.project_id, |p| {
                p.agents.retain(|a| a.id != self.id)
            });
        if let Ok(p) = projet {
            self.inner.emit_agents(&p.agents);
        }
        drop(st);
        self.inner.lit_le_web.lock().unwrap().remove(&self.id);
        self.inner.trier_copies();
    }
}

/// Un flux qui n'attend plus : la demande quitte la file de l'agent, ou son
/// tour est interrompu.
struct Oubli {
    inner: Arc<Inner>,
    message: String,
    agent: Instance,
    execution: String,
}

impl Drop for Oubli {
    fn drop(&mut self) {
        let mut st = self.inner.state.lock().unwrap();
        let attendait = st.attentes.remove(&self.message).is_some();
        let Some(rt) = st.agents.get_mut(&self.agent) else {
            return;
        };
        rt.pending.retain(|m| m.id != self.message);
        let en_plein_tour = !attendait && rt.sert.as_deref() == Some(&self.execution);
        let session = rt.session.clone().filter(|_| en_plein_tour);
        if let (Some(active), Ok(moteur)) = (session, tokio::runtime::Handle::try_current()) {
            moteur.spawn(async move { active.session.cancel().await });
        }
    }
}

impl super::State {
    /// L'agent peut-il encore travailler, ou l'a-t-on arrêté entre-temps ?
    fn peut_reprendre(&self, qui: &Instance) -> bool {
        !self.closed && !self.halted && self.agents.contains_key(qui)
    }
}

impl Inner {
    /// Les flux de fin de tour jugent la réponse d'un agent. Rend à qui elle
    /// revient ; `None` : elle est refusée, et l'agent est déjà remis au
    /// travail avec la raison.
    pub(super) async fn fin_de_tour(
        self: &Arc<Self>,
        qui: &Instance,
        agent: &ProjectAgent,
        batch: &[ChatMessage],
        done: &ChatMessage,
        demandeurs: Vec<Instance>,
        conflits: &[String],
    ) -> Option<Vec<Instance>> {
        let Some(salle) = self.salle.get().and_then(std::sync::Weak::upgrade) else {
            return Some(demandeurs);
        };
        // Une réponse à un renvoi continue la même demande.
        let avant = {
            let mut st = self.state.lock().unwrap();
            let renvoi = st.agents.get_mut(qui).and_then(|rt| rt.renvoi.take());
            renvoi.filter(|r| batch.iter().any(|m| m.id == r.message))
        };
        let mut demandeurs = demandeurs;
        let (fois, demande, deja) = match avant {
            Some(r) => {
                demandeurs.extend(r.demandeurs);
                (r.fois, r.demande, r.conflit)
            }
            None => {
                let textes: Vec<&str> = batch.iter().map(|m| m.text.as_str()).collect();
                (0, textes.join("\n\n"), false)
            }
        };
        if !conflits.is_empty() {
            let mut st = self.state.lock().unwrap();
            if deja || !st.peut_reprendre(qui) {
                drop(st);
                let dit = binome_langue::tr!(
                    "Le travail de « {} » n'est pas encore entré dans le projet : il reste un conflit à régler dans son dossier.",
                    agent.name.trim()
                );
                self.dire_dans(qui.fil(), &dit);
                return Some(demandeurs);
            }
            let renvoi = Renvoi {
                message: String::new(),
                fois,
                demandeurs,
                demande,
                conflit: true,
            };
            self.renvoyer(
                &mut st,
                qui,
                agent,
                &Actor::system(),
                &conflits.join("\n"),
                renvoi,
            );
            return None;
        }
        let dire = |detail: String| {
            let mut st = self.state.lock().unwrap();
            self.set_state(&mut st, qui, AgentState::Thinking, Some(detail));
        };
        let Some(refus) = salle.juger_la_fin(agent, &demande, done, fois, dire).await else {
            return Some(demandeurs);
        };
        let mut st = self.state.lock().unwrap();
        // Arrêté pendant la relecture : il ne repart pas.
        if !st.peut_reprendre(qui) {
            return Some(demandeurs);
        }
        let renvoi = Renvoi {
            message: String::new(),
            fois: fois + 1,
            demandeurs,
            demande,
            conflit: false,
        };
        let qui_parle = acteur(&refus.flux, &refus.nom);
        self.renvoyer(&mut st, qui, agent, &qui_parle, &refus.texte, renvoi);
        None
    }

    /// Remet un agent au travail sur la même demande, avec ce message.
    fn renvoyer(
        self: &Arc<Self>,
        st: &mut super::State,
        qui: &Instance,
        agent: &ProjectAgent,
        par: &Actor,
        texte: &str,
        renvoi: Renvoi,
    ) {
        let texte = format!("@{} {texte}", agent.name);
        let fil = self.canal_ou_fil(qui.fil());
        let mut message = new_message(par, &fil, &texte, MessageStatus::Done);
        self.publish(&mut message);
        if let Some(rt) = st.agents.get_mut(qui) {
            rt.renvoi = Some(Renvoi {
                message: message.id.clone(),
                ..renvoi
            });
        }
        self.enqueue(st, qui, message);
    }

    /// Un avis de Binome dans le canal où l'on parle.
    pub(super) fn canal_ou_fil(&self, canal: &str) -> String {
        if self.channel_exists(canal) {
            canal.into()
        } else {
            MAIN_CHANNEL.into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::inst;

    fn m(id: &str, canal: &str) -> ChatMessage {
        let mut m = new_message(&Actor::system(), canal, id, MessageStatus::Done);
        m.id = id.into();
        m
    }

    fn ids(l: &[ChatMessage]) -> String {
        l.iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn a_second_correction_continues_the_first_request() {
        let qui = |r: &Renvoi| r.demandeurs.clone();
        let un = Renvoi::corrige("c1".into(), &[m("d", "fil")], vec![inst("b")], None);
        assert_eq!((un.message.as_str(), un.demande.as_str()), ("c1", "d"));
        let deux = Renvoi::corrige("c2".into(), &[m("c1", "fil")], vec![inst("c")], Some(un));
        assert_eq!((deux.message.as_str(), deux.demande.as_str()), ("c2", "d"));
        assert_eq!(qui(&deux), [inst("c"), inst("b")]);
        // Un renvoi qui n'est pas de ce tour n'y ajoute rien.
        let autre = Renvoi::corrige("c3".into(), &[m("x", "fil")], vec![], Some(deux));
        assert_eq!(autre.demande, "x");
        assert_eq!(qui(&autre), []);
    }

    #[test]
    fn a_message_a_flow_waits_for_is_handled_alone_and_in_order() {
        let attente = || Attente {
            agent: "a".into(),
            execution: "e".into(),
            commence: Box::new(|_| {}),
            fin: oneshot::channel().0,
        };
        let attentes = HashMap::from([("f".to_string(), attente())]);
        let tour = |l: Vec<ChatMessage>| {
            let (lot, reste) = lot(l, &attentes);
            (ids(&lot), ids(&reste))
        };
        assert_eq!(
            tour(vec![m("f", "x"), m("1", "x")]),
            ("f".into(), "1".into())
        );
        assert_eq!(
            tour(vec![
                m("1", "x"),
                m("2", "y"),
                m("3", "x"),
                m("f", "x"),
                m("4", "x")
            ]),
            ("1 3".into(), "2 f 4".into())
        );
        assert_eq!(tour(vec![m("1", "x")]), ("1".into(), "".into()));
        assert_eq!(tour(vec![]), ("".into(), "".into()));
    }

    #[test]
    fn an_agent_goes_back_to_work_only_if_nothing_stopped_it() {
        let etat = |closed, halted| super::super::State {
            closed,
            halted,
            agents: HashMap::from([("a".into(), super::super::Runtime::new())]),
            ..Default::default()
        };
        assert!(etat(false, false).peut_reprendre(&inst("a")));
        assert!(
            !etat(false, false).peut_reprendre(&inst("b")),
            "retiré du projet"
        );
        assert!(!etat(true, false).peut_reprendre(&inst("a")));
        assert!(!etat(false, true).peut_reprendre(&inst("a")));
    }

    #[test]
    fn the_result_is_what_follows_the_last_tool() {
        let outil = |at: usize| -> Activity {
            serde_json::from_value(serde_json::json!({
                "kind": "tool", "id": at.to_string(), "title": "x", "status": "completed", "at": at }))
            .unwrap()
        };
        let mut r = m("r", "x");
        r.text = "Je regarde é.\n\nVoilà : 3 ".into();
        assert_eq!(conclusion(&r), "Je regarde é.\n\nVoilà : 3");
        r.activities = vec![outil(13), outil(2)];
        assert_eq!(conclusion(&r), "Voilà : 3");
        // Rien après l'outil : tout ce qu'il a dit.
        r.activities = vec![outil(99)];
        assert_eq!(conclusion(&r), "Je regarde é.\n\nVoilà : 3");
    }
}
