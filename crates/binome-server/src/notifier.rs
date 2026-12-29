//! Le bouton « Notifier l'agent » et le compteur des changements en attente.
//!
//! Binome garde, pour chaque agent, le point de l'historique Loro où il a
//! été notifié pour la dernière fois (table `notify_points` du journal). Le
//! bouton envoie à l'agent les changements de l'humain depuis ce point, puis
//! l'avance. Les règles sont décrites dans `docs/notifier.md`.

use std::collections::BTreeMap;
use std::time::Duration;

use binome_core::Actor;
use binome_core::changes::{self, Change};
use binome_core::loro::Frontiers;
use binome_core::protocol::ServerMsg;
use binome_langue::{dire, texte, tr};

use crate::room::{ENGINE_CONN, Room};

/// Le compteur se recalcule une fois l'humain calmé, pas à chaque frappe.
const PENDING_DELAY: Duration = Duration::from_millis(300);
/// La clé du minuteur du compteur (les observations ont `observation:<id>`).
const PENDING_KEY: &str = "compteur";

/// La clé du point d'un agent.
pub(crate) fn agent_key(agent_id: &str) -> String {
    format!("agent:{agent_id}")
}

/// La notification du bouton, telle que l'agent la lit.
pub(crate) fn notify_text(agent_name: &str, changes: &[Change]) -> String {
    tr!(
        "@{} Changements du canevas depuis ta dernière notification :\n\n{}\n\n{REREAD}",
        agent_name.trim(),
        changes::describe(changes),
        REREAD = dire(REREAD)
    )
}

/// La fin de chaque notification.
pub(crate) const REREAD: &str = texte!("Relis le canevas avec lire_canevas pour le détail.");

impl Room {
    /// Le pair Loro est-il celui du moteur (agents, système) ?
    fn engine_set(&self) -> std::collections::HashSet<u64> {
        self.engine_peers.lock().unwrap().clone()
    }

    /// Les changements de l'humain depuis le point `key`, et la version
    /// actuelle. Sans point, ou avec un point que le document ne connaît pas
    /// (instantané plus ancien que le journal), le point devient maintenant et
    /// il n'y a aucun changement.
    pub(crate) fn changes_since(&self, key: &str) -> (Vec<Change>, Frontiers) {
        let point = self
            .journal()
            .notify_point(key)
            .ok()
            .flatten()
            .and_then(|bytes| Frontiers::decode(&bytes).ok());
        let engine = self.engine_set();
        let (changes, now) = self.read(|doc| {
            let now = doc.oplog_frontiers();
            let changes = point.and_then(|since| {
                changes::human_changes(doc, &since, &|peer| engine.contains(&peer)).ok()
            });
            (changes, now)
        });
        match changes {
            Some(changes) => (changes, now),
            None => {
                self.set_point(key, &now);
                (Vec::new(), now)
            }
        }
    }

    /// Avance le point `key` à la version `at`.
    pub(crate) fn set_point(&self, key: &str, at: &Frontiers) {
        if let Err(e) = self.journal().set_notify_point(key, &at.encode()) {
            tracing::warn!("point de notification non enregistré : {e}");
        }
    }

    /// Oublie le point `key` (observation retirée).
    pub(crate) fn forget_point(&self, key: &str) {
        let _ = self.journal().forget_notify_point(key);
    }

    /// Le nombre de changements en attente pour chaque agent du projet.
    pub fn pending_counts(&self) -> BTreeMap<String, usize> {
        self.chat()
            .project()
            .map(|p| p.agents)
            .unwrap_or_default()
            .iter()
            .map(|a| (a.id.clone(), self.changes_since(&agent_key(&a.id)).0.len()))
            .collect()
    }

    /// Le message `pending` à envoyer aux clients.
    pub(crate) fn pending_msg(&self) -> ServerMsg {
        ServerMsg::Pending {
            counts: self.pending_counts(),
        }
    }

    /// Recalcule le compteur une fois le document calme et le diffuse.
    pub(crate) fn schedule_pending(&self) {
        let me = self.me.clone();
        self.calme.rearm(PENDING_KEY, PENDING_DELAY, move || {
            if let Some(room) = me.upgrade() {
                room.broadcast_json(ENGINE_CONN, &room.pending_msg());
            }
        });
    }

    /// Le bouton « Notifier l'agent » : l'agent par défaut (le premier du
    /// projet), l'agent `agent_id`, ou tous (`all`). Chaque agent reçoit ce
    /// qu'il n'a pas vu depuis sa dernière notification ; un agent sans
    /// changement en attente ne reçoit rien. Le point avance une fois le
    /// message publié.
    pub fn notify(&self, actor: &Actor, agent_id: Option<&str>, all: bool) {
        let Some(project) = self.chat().project() else {
            return;
        };
        let targets: Vec<_> = match (all, agent_id) {
            (true, _) => project.agents.iter().collect(),
            (false, Some(id)) => project.agents.iter().filter(|a| a.id == id).collect(),
            (false, None) => project.agents.first().into_iter().collect(),
        };
        for agent in targets {
            let key = agent_key(&agent.id);
            let (changes, now) = self.changes_since(&key);
            if changes.is_empty() {
                continue;
            }
            let text = notify_text(&agent.name, &changes);
            if self.chat().deliver(
                actor,
                &text,
                &[crate::chat::Instance::principale(&agent.id)],
            ) {
                self.set_point(&key, &now);
            }
        }
        self.broadcast_json(ENGINE_CONN, &self.pending_msg());
    }
}
