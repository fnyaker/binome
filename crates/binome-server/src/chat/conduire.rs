//! Conduire un agent (`docs/conduire.md`) : le corriger pendant qu'il
//! travaille, lui demander un plan avant qu'il ne change rien, et repartir
//! d'un ancien message dans un nouveau fil.

use std::sync::Arc;

use binome_agents::PermissionRequest;
use binome_core::protocol::{ApprovalKind, ChatMessage, ChunkKind, MessageStatus};
use binome_core::{Actor, ActorKind};
use binome_langue::{dire, texte, tr};
use binome_store::AuditKind;
use binome_store::fil::Endroit;

use super::flux::Renvoi;
use super::{Active, Chat, Inner, Instance, Origine, State, roles, securite};

/// Comment l'humain envoie un message.
#[derive(Debug, Clone, Copy, Default)]
pub struct Facon {
    /// Ceux qui travaillent s'interrompent pour le lire.
    pub presse: bool,
    /// L'agent propose un plan et ne change rien.
    pub plan: bool,
}

/// Où en est un agent que l'humain conduit.
#[derive(Default)]
pub(super) struct Conduite {
    /// La correction pour laquelle son tour s'interrompt.
    correction: Option<String>,
    /// Son tour précédent s'est interrompu pour ça : le lui dire.
    interrompu: bool,
    /// Le tour en cours est un plan.
    plan: bool,
    /// Il a rendu son plan : le tour est fini, même interrompu par le harness.
    rendu: bool,
}

impl Conduite {
    pub(super) fn en_plan(&self) -> bool {
        self.plan
    }
}

/// Messages recopiés dans un fil qui repart d'un ancien message.
const REPRIS: usize = 50;
/// Longueur du début de message qui nomme ce fil.
const NOM: usize = 40;

const INTERROMPU: &str = texte!(
    "L'humain t'a interrompu pour ce qui suit. Tiens-en compte, puis reprends ton travail là où il en est."
);
const PLAN: &str = texte!(
    "Mode plan : ne change rien, ni fichier, ni carte, ni Git, même par une commande, et ne confie rien à un autre agent. Lis et cherche ce qu'il te faut, puis réponds par un plan court : ce que tu feras et dans quel ordre, ce qui change, les risques, et tes questions s'il y en a. L'humain te dira de le réaliser."
);
const PLAN_FINI: &str = texte!("Le mode plan est fini : tu peux de nouveau changer le projet.");
/// La réponse à un outil refusé.
pub(crate) const PLAN_REFUS: &str = texte!(
    "Tu es en mode plan : ne change rien pour l'instant, écris dans ton plan ce que tu feras."
);

/// Ce qu'un rôle en lecture seule peut faire, mais pas un plan : laisser une
/// trace, agir dans une page, mettre un autre au travail.
const HORS_PLAN: [&str; 5] = [
    "ajouter_note",
    "agir_page",
    "ecrire",
    "ouvrir_fil",
    "fermer_fil",
];

/// Un outil de Binome permis pendant un plan. Un flux ouvert aux agents peut
/// tout changer.
fn permis(outil: &str) -> bool {
    roles::permis(outil) && !HORS_PLAN.contains(&outil) && !outil.starts_with("flux_")
}

/// Le message qui décide de la façon du tour : le dernier de l'humain.
fn dernier_mot(batch: &[ChatMessage]) -> Option<&ChatMessage> {
    let humain = |m: &&ChatMessage| m.author_kind == ActorKind::Human;
    batch.iter().rev().find(humain).or(batch.last())
}

/// Le nom d'un fil qui repart de ce message.
fn nom_de_reprise(texte: &str) -> String {
    let ligne = texte.lines().map(str::trim).find(|l| !l.is_empty());
    let debut: String = ligne
        .unwrap_or(tr!("un message"))
        .chars()
        .take(NOM)
        .collect();
    tr!("Reprise : {}", debut.trim_end())
}

impl State {
    fn conduite(&mut self, qui: &Instance) -> Option<&mut Conduite> {
        self.agents.get_mut(qui).map(|rt| &mut rt.conduite)
    }
}

impl Inner {
    /// Interrompt les agents qui viennent de recevoir `message` pendant leur
    /// tour : ils reprennent avec lui. Une étape de flux va à son terme.
    pub(super) fn corriger(&self, st: &mut State, message: &str) {
        for rt in st.agents.values_mut() {
            let recu = rt.pending.iter().any(|m| m.id == message);
            if rt.running && recu && rt.sert.is_none() {
                rt.conduite.correction = Some(message.to_string());
            }
        }
        self.arrets.notify_waiters();
    }

    /// Finit quand l'humain corrige cet agent.
    pub(super) async fn attendre_une_correction(&self, qui: &Instance) {
        loop {
            let suivant = self.arrets.notified();
            if self
                .state
                .lock()
                .unwrap()
                .conduite(qui)
                .is_some_and(|c| c.correction.is_some())
            {
                return;
            }
            suivant.await;
        }
    }

    /// Un tour commence avec ces messages : est-ce un plan ? Le dernier mot de
    /// l'humain l'emporte.
    pub(super) fn conduire(&self, st: &mut State, qui: &Instance, batch: &[ChatMessage]) {
        let plan = dernier_mot(batch).is_some_and(|m| st.plans.contains(&m.id));
        if let Some(c) = st.conduite(qui) {
            c.correction = None;
            c.plan = plan;
            c.rendu = false;
        }
    }

    /// Le tour s'est arrêté : si c'est pour une correction, la réponse suivante
    /// reviendra aussi à ceux qui attendaient celle-ci.
    pub(super) fn apres_un_arret(
        &self,
        qui: &Instance,
        batch: &[ChatMessage],
        demandeurs: Vec<Instance>,
    ) {
        let mut st = self.state.lock().unwrap();
        let Some(rt) = st.agents.get_mut(qui) else {
            return;
        };
        let Some(correction) = rt.conduite.correction.take() else {
            return;
        };
        rt.conduite.interrompu = true;
        rt.renvoi = Some(Renvoi::corrige(
            correction,
            batch,
            demandeurs,
            rt.renvoi.take(),
        ));
    }

    /// Ce qu'il faut dire à un agent que l'humain a interrompu, une fois.
    pub(super) fn dire_l_interruption(&self, qui: &Instance) -> Option<String> {
        let mut st = self.state.lock().unwrap();
        let interrompu = std::mem::take(&mut st.conduite(qui)?.interrompu);
        interrompu.then(|| dire(INTERROMPU).into())
    }

    pub(super) fn en_plan(&self, qui: &Instance) -> bool {
        self.state
            .lock()
            .unwrap()
            .conduite(qui)
            .is_some_and(|c| c.plan)
    }

    /// Le tour en cours a-t-il rendu un plan ?
    pub(super) fn plan_rendu(&self, qui: &Instance) -> bool {
        self.state
            .lock()
            .unwrap()
            .conduite(qui)
            .is_some_and(|c| c.rendu)
    }

    /// Met la session dans le mode de ce tour ; rend ce qu'il faut en dire à
    /// l'agent.
    pub(super) async fn passer_en_plan(&self, qui: &Instance, active: &Active) -> Option<String> {
        let plan = self.en_plan(qui);
        // Un harness sans mode plan suit la consigne.
        active.session.planifier(plan).await;
        let avant = std::mem::replace(&mut *active.en_plan.lock().unwrap(), plan);
        match (avant, plan) {
            (_, true) => Some(dire(PLAN).into()),
            (true, false) => Some(dire(PLAN_FINI).into()),
            (false, false) => None,
        }
    }

    /// Répond pour l'humain à ce que le harness demande pendant un plan :
    /// quitter ce mode rend le plan, écrire est refusé. Le reste, une commande
    /// par exemple, peut ne faire que lire : à lui d'en juger.
    pub(super) fn juger_le_plan(
        self: &Arc<Self>,
        st: &mut State,
        qui: &Instance,
        message_id: &str,
        request: PermissionRequest,
    ) -> Option<PermissionRequest> {
        match request.category.as_deref() {
            Some("switch_mode") => {
                let plan = request.detail.unwrap_or_default();
                // Certains l'ont déjà écrit dans leur réponse.
                let deja = st
                    .in_flight
                    .get(message_id)
                    .map(|m| m.text.clone())
                    .unwrap_or_default();
                if !deja.contains(plan.trim()) {
                    let saut = if deja.trim().is_empty() { "" } else { "\n\n" };
                    self.append(st, message_id, ChunkKind::Text, format!("{saut}{plan}"));
                }
                if let Some(c) = st.conduite(qui) {
                    c.rendu = true;
                }
            }
            Some("edit" | "delete" | "move") => self.audit(
                qui,
                AuditKind::Approval,
                &self.masque().mask(&request.title),
                securite::kind_label(ApprovalKind::Permission),
                tr!("refusée : mode plan"),
            ),
            _ => return Some(request),
        }
        let refus = super::permissions::refuser(&request.options);
        let _ = request.reply.send(refus);
        None
    }
}

impl Chat {
    pub(crate) fn prepare_un_plan(&self, qui: &Instance) -> bool {
        self.inner.en_plan(qui)
    }

    /// L'agent prépare un plan : cet outil lui est-il refusé ?
    pub(crate) fn refuse_en_plan(&self, qui: &Instance, outil: &str) -> bool {
        !permis(outil) && self.prepare_un_plan(qui)
    }

    /// Ouvre un fil qui reprend la conversation à ce message, avec les mêmes
    /// agents : ce qui s'est dit jusque-là y est recopié, sans réveiller
    /// personne. Un message de l'humain n'y est pas : il le réécrit.
    pub(crate) fn repartir_du_message(&self, actor: &Actor, id: &str) -> Result<(), String> {
        let inner = &self.inner;
        let st = inner.state.lock().unwrap();
        if st.closed {
            return Ok(());
        }
        let page = inner
            .journal
            .lock()
            .unwrap()
            .page_du_fil(Endroit::Autour(id), REPRIS)
            .map_err(|e| e.to_string())?;
        let rang = page.messages.iter().position(|m| m.id == id);
        let (Some(rang), Some(project)) = (rang, self.project()) else {
            return Err(tr!("Ce message n'existe plus.").into());
        };
        let point = &page.messages[rang];
        let humain = point.author_kind == ActorKind::Human;
        let source = inner.find_channel(&page.canal);
        let (membres, reglages, d_ou) = match &source {
            Some(c) => (c.members.clone(), c.settings.clone(), c.name.clone()),
            None => {
                let auteur = project.agents.iter().find(|a| a.id == point.author_id);
                let qui = match auteur {
                    Some(a) => vec![a.id.clone()],
                    None => super::recipients(&project.agents, point)
                        .iter()
                        .map(|i| i.agent().to_string())
                        .collect(),
                };
                let defaut = project.agents.first().map(|a| a.id.clone());
                let qui = if qui.is_empty() {
                    defaut.into_iter().collect()
                } else {
                    qui
                };
                (qui, Default::default(), tr!("Fil principal").to_string())
            }
        };
        let origine = Origine {
            par: &actor.id,
            parent: None,
        };
        let fil = inner.open_channel(
            &origine,
            Some(&nom_de_reprise(&point.text)),
            &membres,
            reglages,
        )?;
        let fin = if humain { rang } else { rang + 1 };
        let copies: Vec<&ChatMessage> = page.messages[..fin]
            .iter()
            .filter(|m| m.author_kind != ActorKind::System && m.status != MessageStatus::Streaming)
            .collect();
        if copies.is_empty() {
            return Ok(());
        }
        let plus = if page.avant {
            tr!(" Ce qui précède y est resté.")
        } else {
            ""
        };
        for m in copies {
            let mut copie = ChatMessage {
                id: binome_core::new_id(),
                channel: fil.id.clone(),
                thread: None,
                ..m.clone()
            };
            inner.publish(&mut copie);
        }
        inner.avis_canal(
            &fil.id,
            &tr!(
                "Repris de « {d_ou} ». Seule la conversation repart d'ici : les fichiers restent comme ils sont.{plus}"
            ),
        );
        drop(st);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{MAIN_CHANNEL, new_message};

    #[test]
    fn a_plan_reads_but_neither_changes_nor_delegates() {
        for outil in ["lire_canevas", "chercher", "ouvrir_page", "lister_agents"] {
            assert!(permis(outil), "{outil}");
        }
        for outil in ["creer_carte", "commiter", "ouvrir_fil", "flux_x"] {
            assert!(!permis(outil), "{outil}");
        }
    }

    #[test]
    fn the_last_word_of_the_human_decides_how_a_turn_goes() {
        let m = |kind, texte: &str| {
            let acteur = Actor {
                kind,
                ..Actor::system()
            };
            new_message(&acteur, MAIN_CHANNEL, texte, MessageStatus::Done)
        };
        let (h, a) = (ActorKind::Human, ActorKind::Agent);
        let melange = [m(h, "1"), m(h, "2"), m(a, "3"), m(a, "4")];
        assert_eq!(dernier_mot(&melange).unwrap().text, "2");
        assert_eq!(dernier_mot(&melange[2..]).unwrap().text, "4");
        assert!(dernier_mot(&[]).is_none());
    }

    #[test]
    fn a_restarted_thread_is_named_after_its_message() {
        assert_eq!(nom_de_reprise("\n  Le bras \nsuite"), "Reprise : Le bras");
        assert_eq!(nom_de_reprise(" \n"), "Reprise : un message");
        let long = "é".repeat(NOM + 1);
        assert_eq!(
            nom_de_reprise(&long),
            format!("Reprise : {}", "é".repeat(NOM))
        );
    }
}
