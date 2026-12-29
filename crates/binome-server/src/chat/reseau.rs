//! Le réseau filtré d'une session d'agent : la décision pour chaque domaine
//! (règle de l'agent, accords de l'humain, mode d'approbation « accès réseau
//! nouveau »), la carte « Autoriser ce domaine » et le journal d'audit. Le
//! proxy lui-même est dans [`crate::reseau`].

use std::collections::HashSet;
use std::sync::{Arc, Mutex, Weak};

use binome_core::protocol::{
    ApprovalKind, Permission, PermissionKind, PermissionOption, ServerMsg,
};
use binome_langue::{texte, tr};
use binome_store::AuditKind;
use binome_store::heritage::ApprovalMode;
use binome_store::reseau::{Rules, Verdict, covers};

use super::{Inner, PendingPermission};
use crate::reseau::Policy;

/// L'option qui autorise le domaine.
pub(super) const ALLOW_DOMAIN: &str = "autoriser-domaine";
/// L'option qui le laisse bloqué.
const KEEP_BLOCKED: &str = "laisser-bloque";

/// La phrase de la consigne d'un agent dont le conteneur est filtré.
pub(super) const FILTERED_TEXT: &str = texte!(
    " Le réseau du conteneur est filtré par Binome : un domaine refusé répond 403 Forbidden, et l'humain peut l'autoriser depuis le fil ; réessaie alors."
);

/// Les choix de la carte d'un domaine refusé.
fn options() -> Vec<PermissionOption> {
    vec![
        PermissionOption {
            option_id: ALLOW_DOMAIN.into(),
            name: tr!("Autoriser ce domaine").into(),
            kind: PermissionKind::AllowAlways,
        },
        PermissionOption {
            option_id: KEEP_BLOCKED.into(),
            name: tr!("Laisser bloqué").into(),
            kind: PermissionKind::RejectOnce,
        },
    ]
}

/// Ce qu'une session a appris : les domaines accordés et refusés par
/// l'humain, ceux qui ont une carte ouverte, et ce qui est déjà au journal
/// d'audit (une fois par domaine et par résultat).
#[derive(Default)]
pub(crate) struct NetSession {
    granted: Mutex<HashSet<String>>,
    refused: Mutex<HashSet<String>>,
    asked: Mutex<HashSet<String>>,
    logged: Mutex<HashSet<(String, String)>>,
}

impl NetSession {
    /// L'humain a ouvert `host` : lui et ses sous-domaines.
    pub(super) fn accorder(&self, host: &str) {
        self.refused.lock().unwrap().remove(host);
        self.granted.lock().unwrap().insert(host.to_string());
    }

    pub(super) fn couvre(&self, host: &str) -> bool {
        self.granted.lock().unwrap().iter().any(|g| covers(g, host))
    }

    pub(super) fn est_refuse(&self, host: &str) -> bool {
        self.refused.lock().unwrap().contains(host)
    }
}

/// La politique du proxy d'une session : l'agent, son harness, et le projet
/// (par un lien faible : la session appartient au projet).
pub(super) struct NetworkPolicy {
    pub(super) inner: Weak<Inner>,
    pub(super) qui: super::Instance,
    pub(super) harness: String,
    pub(super) session: Arc<NetSession>,
    /// Les hôtes des serveurs MCP que l'humain a donnés à l'agent.
    pub(super) mcp_hosts: Vec<String>,
}

impl Policy for NetworkPolicy {
    fn decide(&self, host: &str, port: u16) -> Result<(), String> {
        match self.inner.upgrade() {
            Some(inner) => inner.network_decision(self, host, port),
            None => Err(tr!("le projet est fermé").into()),
        }
    }
}

/// Pourquoi la règle refuse un domaine.
pub(super) fn reason(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Blocked => tr!("ce domaine est dans la liste noire"),
        _ => tr!("ce domaine n'est dans aucune liste cochée"),
    }
}

impl Inner {
    /// Le domaine `host` est-il joignable par l'agent de `policy` ?
    fn network_decision(
        self: &Arc<Self>,
        policy: &NetworkPolicy,
        host: &str,
        port: u16,
    ) -> Result<(), String> {
        let project = self
            .store
            .project(&self.project_id)
            .map_err(|e| tr!("projet illisible : {e}"))?;
        // Une recette lancée par l'humain suit les réglages du projet.
        let agent = project.agents.iter().find(|a| a.id == policy.qui.agent());
        if agent.is_none() && policy.qui.agent() != super::recettes::RECETTES {
            return Err(tr!("l'agent n'est plus dans le projet").into());
        }
        let effective = self.effective(&project, agent.map(|a| &a.overrides));
        let verdict = Rules::of(&effective, &policy.harness).verdict(host);
        let mode = effective.approval(ApprovalKind::Network);
        let session = &policy.session;
        let allowed = match verdict {
            Verdict::Allowed => Some(tr!("autorisé")),
            _ if session.granted.lock().unwrap().contains(host) => {
                Some(tr!("autorisé par l'humain"))
            }
            _ if mode == ApprovalMode::First
                && self
                    .journal
                    .lock()
                    .unwrap()
                    .is_domain_granted(&policy.qui, host)
                    .unwrap_or(false) =>
            {
                Some(tr!("autorisé par l'humain (retenu)"))
            }
            Verdict::NotListed if policy.mcp_hosts.iter().any(|h| h == host) => {
                Some(tr!("autorisé (serveur MCP)"))
            }
            Verdict::NotListed if self.web_ouvert(policy.qui.agent(), host) => {
                Some(tr!("autorisé (recherche)"))
            }
            Verdict::NotListed if mode == ApprovalMode::Auto => Some(tr!("autorisé (automatique)")),
            _ => None,
        };
        self.noter_reseau(policy, host, &format!("{host}:{port}"), allowed, verdict);
        if allowed.is_some() {
            return Ok(());
        }
        let title = tr!("Accès réseau refusé : {host}");
        self.offer_domain(policy, host, title, mode == ApprovalMode::First);
        Err(reason(verdict).into())
    }

    /// Écrit au journal d'audit ce qui a été décidé pour `host`, une fois par
    /// session et par résultat.
    pub(super) fn noter_reseau(
        &self,
        policy: &NetworkPolicy,
        host: &str,
        target: &str,
        allowed: Option<&str>,
        verdict: Verdict,
    ) {
        let outcome = allowed.unwrap_or(tr!("refusé"));
        let detail = if allowed.is_some() {
            ""
        } else {
            reason(verdict)
        };
        let nouveau = (host.to_string(), outcome.to_string());
        if policy.session.logged.lock().unwrap().insert(nouveau) {
            self.audit(&policy.qui, AuditKind::Network, target, detail, outcome);
        }
    }

    /// Propose à l'humain d'autoriser le domaine, une fois par session (pas
    /// s'il l'a déjà laissé bloqué, ni si une carte l'attend déjà).
    pub(super) fn offer_domain(
        self: &Arc<Self>,
        policy: &NetworkPolicy,
        host: &str,
        title: String,
        remember: bool,
    ) {
        let session = Arc::clone(&policy.session);
        if session.refused.lock().unwrap().contains(host)
            || !session.asked.lock().unwrap().insert(host.to_string())
        {
            return;
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        {
            let mut st = self.state.lock().unwrap();
            if st.closed {
                return;
            }
            let message_id = st
                .in_flight
                .values()
                .find(|m| super::Instance::auteur(m).as_ref() == Some(&policy.qui))
                .map(|m| m.id.clone())
                .unwrap_or_default();
            let info = Permission {
                request_id: binome_core::new_id(),
                agent_id: policy.qui.to_string(),
                thread: policy.qui.fil().to_string(),
                message_id,
                title: title.clone(),
                detail: String::new(),
                options: options(),
                kind: ApprovalKind::Network,
                remember,
            };
            self.emit(&ServerMsg::Permission(info.clone()));
            st.permissions.push(PendingPermission {
                info,
                reply: Some(tx),
            });
        }
        self.audit(
            &policy.qui,
            AuditKind::Approval,
            &title,
            super::securite::kind_label(ApprovalKind::Network),
            tr!("demandée"),
        );
        let (inner, agent, host) = (
            Arc::downgrade(self),
            policy.qui.to_string(),
            host.to_string(),
        );
        tokio::spawn(async move {
            let answer = rx.await;
            session.asked.lock().unwrap().remove(&host);
            match answer {
                Ok(Some(choice)) if choice == ALLOW_DOMAIN => {
                    // Retenu, l'accord n'est qu'au journal : oublié là, il ne
                    // vaut plus rien, même pour cette session.
                    if let (true, Some(inner)) = (remember, inner.upgrade()) {
                        match inner.journal.lock().unwrap().grant_domain(&agent, &host) {
                            Ok(()) => return,
                            // pas-un-texte : journal technique.
                            Err(e) => Inner::log_store_error("domaine non retenu", &e),
                        }
                    }
                    session.granted.lock().unwrap().insert(host);
                }
                Ok(_) => {
                    session.refused.lock().unwrap().insert(host);
                }
                // Carte retirée (agent arrêté, projet fermé) : rien n'est décidé.
                Err(_) => {}
            }
        });
    }
}

/// Le port d'une adresse `http://hôte:port/…`, s'il est écrit.
pub(super) fn url_port(url: &str) -> Option<u16> {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split('/').next()?;
    authority.rsplit_once(':')?.1.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_port_of_a_local_model_is_read_from_its_address() {
        assert_eq!(url_port("http://127.0.0.1:11434/v1"), Some(11434));
        assert_eq!(url_port("http://127.0.0.1:8080"), Some(8080));
        assert_eq!(url_port("127.0.0.1:1234/v1"), Some(1234));
        assert_eq!(url_port("http://localhost/v1"), None);
        assert_eq!(url_port("http://h:x/v1"), None);
    }

    #[test]
    fn a_domain_card_offers_to_allow_it_or_leave_it_blocked() {
        let o = options();
        assert_eq!(o[0].option_id, ALLOW_DOMAIN);
        assert_eq!(o[0].name, "Autoriser ce domaine");
        assert!(!o[0].kind.is_reject());
        assert_eq!(o[1].name, "Laisser bloqué");
        assert!(o[1].kind.is_reject());
        assert_eq!(
            reason(Verdict::Blocked),
            "ce domaine est dans la liste noire"
        );
        assert_eq!(
            reason(Verdict::NotListed),
            "ce domaine n'est dans aucune liste cochée"
        );
    }
}
