//! Où va le navigateur d'un agent (voir `docs/navigateur.md`) : le réglage
//! `browser`, les règles du réseau, et l'accord de l'humain. Un site que
//! l'agent ouvre se demande par une carte ; ce qu'une page charge d'ailleurs
//! est refusé en silence, et listé pour l'humain.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use binome_core::protocol::ApprovalKind;
use binome_langue::{texte, tr};
use binome_store::heritage::{ApprovalMode, BrowserAccess};
use binome_store::reseau::{NetworkMode, Rules, Verdict};

use tokio::sync::watch;

use super::reseau::{NetworkPolicy, reason};
use super::{Chat, Inner};
use crate::reseau::{Policy, est_du_reseau_local, est_le_pc};

/// Ce qu'un outil attend l'accord de l'humain (le pont MCP abandonne à 120 s).
const ATTENTE: Duration = Duration::from_secs(90);
const REGARD: Duration = Duration::from_millis(200);
/// Une page hostile ne remplit pas la mémoire.
const DOMAINES_MAX: usize = 1000;
pub(crate) const COUPE: &str =
    texte!("Le navigateur est coupé dans les réglages (« Navigateur des agents »).");

/// Ajoute `cle`, sauf si l'ensemble est plein ; `true` : elle est nouvelle.
pub(crate) fn retenir(ensemble: &mut BTreeSet<String>, cle: String) -> bool {
    ensemble.len() < DOMAINES_MAX && ensemble.insert(cle)
}

/// La politique du proxy d'un navigateur.
pub(crate) struct PolitiqueNavigateur {
    net: NetworkPolicy,
    /// Les ports de Binome, jamais joignables ; les aperçus sont sur `cartes`.
    moteur: u16,
    cartes: Option<u16>,
    /// Ce qui a été refusé, page ou non, et ne l'a pas été depuis levé.
    bloques: Mutex<BTreeSet<String>>,
    /// Signale un domaine de plus dans `bloques`.
    pub(crate) change: watch::Sender<()>,
}

/// Le nom sous lequel un hôte se permet : un port du PC à la fois ; `www.`
/// ne compte pas.
pub(crate) fn cle(host: &str, port: u16) -> String {
    if est_le_pc(host) {
        return format!("localhost:{port}");
    }
    host.strip_prefix("www.").unwrap_or(host).to_string()
}

/// Un domaine et ceux qui le contiennent, sans l'extension seule.
fn parents(host: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(host), |h| {
        h.split_once('.')
            .map(|(_, r)| r)
            .filter(|r| r.contains('.'))
    })
}

impl Policy for PolitiqueNavigateur {
    fn decide(&self, host: &str, port: u16) -> Result<(), String> {
        let r = self.juger(host, port);
        if r.is_err() {
            let mut bloques = self.bloques.lock().unwrap();
            if retenir(&mut bloques, cle(host, port)) {
                self.change.send_replace(());
            }
        }
        r
    }
}

impl PolitiqueNavigateur {
    fn juger(&self, host: &str, port: u16) -> Result<(), String> {
        if host.ends_with(".localhost") {
            // Seul un aperçu (son billet est tiré au hasard) s'y trouve.
            let apercu = crate::recettes::apercu::billet_de(host).is_some();
            return if apercu && Some(port) == self.cartes {
                Ok(())
            } else {
                Err(tr!("ce n'est pas un aperçu de Binome").into())
            };
        }
        if est_le_pc(host) && (port == self.moteur || Some(port) == self.cartes) {
            return Err(tr!("c'est Binome lui-même").into());
        }
        let inner = self.net.inner.upgrade().ok_or(tr!("le projet est fermé"))?;
        inner.navigateur_permis(&self.net, host, port)
    }

    /// Dit où l'agent se trouve : sur un site du PC, ou ailleurs.
    pub(crate) fn page_montree(&self, sur_le_pc: bool) {
        let Some(inner) = self.net.inner.upgrade() else {
            return;
        };
        let mut agents = inner.navigue_sur_le_pc.lock().unwrap();
        if sur_le_pc {
            agents.insert(self.net.agent_id.clone());
        } else {
            agents.remove(&self.net.agent_id);
        }
    }

    /// Parmi ces domaines, ceux qui ont été refusés.
    pub(crate) fn bloques(&self, demandes: &BTreeSet<String>) -> Vec<String> {
        let bloques = self.bloques.lock().unwrap();
        bloques.intersection(demandes).cloned().collect()
    }

    /// L'humain ouvre ces domaines à ce navigateur.
    pub(crate) fn autoriser<'a>(&self, cles: impl IntoIterator<Item = &'a str>) {
        for c in cles {
            self.net.session.accorder(c);
            self.bloques.lock().unwrap().remove(c);
        }
    }

    /// L'humain va lui-même à cette adresse.
    pub(crate) fn autoriser_hote(&self, host: &str, port: u16) {
        self.autoriser([cle(host, port).as_str()]);
    }

    /// Attend que `host` soit permis : une carte le demande à l'humain.
    pub(crate) async fn demander(&self, host: &str, port: u16) -> Result<(), String> {
        let cle = cle(host, port);
        let fin = tokio::time::Instant::now() + ATTENTE;
        let mut proposee = false;
        loop {
            let Err(raison) = self.juger(host, port) else {
                return Ok(());
            };
            let inner = self
                .net
                .inner
                .upgrade()
                .ok_or(tr!("Le projet est fermé."))?;
            // Ni Binome ni un projet fermé ne se demandent.
            if !inner.navigateur_demandable(&self.net, &raison) {
                return Err(tr!("{cle} n'est pas joignable : {raison}."));
            }
            if self.net.session.est_refuse(&cle) {
                return Err(tr!("L'humain laisse {cle} bloqué : n'insiste pas."));
            }
            if !proposee {
                proposee = true;
                let titre = tr!("Ouvrir {cle} dans le navigateur");
                let retenir = inner.approval_mode(&self.net.agent_id, ApprovalKind::Network)
                    == ApprovalMode::First;
                inner.offer_domain(&self.net, &cle, titre, retenir);
            }
            if tokio::time::Instant::now() >= fin {
                return Err(tr!(
                    "L'humain n'a pas encore autorisé {cle} : la demande reste dans le fil, réessaie plus tard."
                ));
            }
            tokio::time::sleep(REGARD).await;
        }
    }
}

impl Inner {
    pub(super) fn navigue_sur_le_pc(&self, agent_id: &str) -> bool {
        self.navigue_sur_le_pc.lock().unwrap().contains(agent_id)
    }

    /// Le réglage « Navigateur des agents » de cet agent ; coupé s'il n'est
    /// plus dans le projet.
    fn acces_navigateur(&self, agent_id: &str) -> BrowserAccess {
        let Ok(project) = self.store.project(&self.project_id) else {
            return BrowserAccess::Off;
        };
        match project.agents.iter().find(|a| a.id == agent_id) {
            Some(a) if !project.archived => self.effective(&project, Some(&a.overrides)).browser,
            _ => BrowserAccess::Off,
        }
    }

    /// Ce refus peut-il se lever par une carte ?
    fn navigateur_demandable(&self, policy: &NetworkPolicy, raison: &str) -> bool {
        self.acces_navigateur(&policy.agent_id) != BrowserAccess::Off
            && [Verdict::NotListed, Verdict::Blocked]
                .into_iter()
                .any(|v| reason(v) == raison)
    }

    fn navigateur_permis(
        &self,
        policy: &NetworkPolicy,
        host: &str,
        port: u16,
    ) -> Result<(), String> {
        let cle = &cle(host, port);
        let agent_id = &policy.agent_id;
        let acces = self.acces_navigateur(agent_id);
        if acces == BrowserAccess::Off {
            return Err(tr!("le navigateur est coupé dans les réglages").into());
        }
        let project = self
            .store
            .project(&self.project_id)
            .map_err(|e| tr!("projet illisible : {e}"))?;
        let agent = project.agents.iter().find(|a| &a.id == agent_id);
        let effective = self.effective(&project, agent.map(|a| &a.overrides));
        let mode = effective.approval(ApprovalKind::Network);
        let pc = est_le_pc(host);
        let verdict = match Rules::of(&effective, &policy.harness).verdict(host) {
            // Un port du PC n'est dans aucune liste : il se demande toujours,
            // sauf si le réseau du PC est ouvert à l'agent.
            Verdict::Allowed if pc && effective.network != NetworkMode::Unlimited => {
                Verdict::NotListed
            }
            v => v,
        };
        let retenu = |c: &str| {
            self.journal
                .lock()
                .unwrap()
                .is_domain_granted(agent_id, c)
                .unwrap_or(false)
        };
        let permis = match verdict {
            Verdict::Allowed => Some(tr!("autorisé")),
            _ if policy.session.couvre(cle) => Some(tr!("autorisé par l'humain")),
            _ if mode == ApprovalMode::First && parents(cle).any(retenu) => {
                Some(tr!("autorisé par l'humain (retenu)"))
            }
            Verdict::NotListed if pc || est_du_reseau_local(host) => None,
            Verdict::NotListed if acces == BrowserAccess::Open => {
                Some(tr!("autorisé (navigateur ouvert)"))
            }
            Verdict::NotListed if self.web_ouvert(agent_id, host) => {
                Some(tr!("autorisé (recherche)"))
            }
            Verdict::NotListed if mode == ApprovalMode::Auto => Some(tr!("autorisé (automatique)")),
            _ => None,
        };
        let cible = if pc {
            cle.to_string()
        } else {
            format!("{host}:{port}")
        };
        self.noter_reseau(policy, host, &cible, permis, verdict);
        permis.map(|_| ()).ok_or_else(|| reason(verdict).into())
    }
}

impl Chat {
    /// La politique d'un navigateur neuf pour cet agent.
    pub(crate) fn politique_navigateur(
        &self,
        agent_id: &str,
        moteur: u16,
        cartes: Option<u16>,
    ) -> Arc<PolitiqueNavigateur> {
        Arc::new(PolitiqueNavigateur {
            net: NetworkPolicy {
                inner: Arc::downgrade(&self.inner),
                agent_id: agent_id.to_string(),
                harness: String::new(),
                session: Arc::default(),
                mcp_hosts: Vec::new(),
            },
            moteur,
            cartes,
            bloques: Mutex::default(),
            change: watch::Sender::default(),
        })
    }

    /// L'agent a-t-il droit à un navigateur, maintenant ?
    pub(crate) fn navigateur_ouvert(&self, agent_id: &str) -> bool {
        self.inner.acces_navigateur(agent_id) != BrowserAccess::Off
    }

    /// `texte` sans la valeur des secrets du coffre.
    pub(crate) fn masquer(&self, texte: &str) -> String {
        self.inner.masque().mask(texte)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_is_named_once_and_a_port_of_the_pc_alone() {
        assert_eq!(cle("www.exemple.fr", 443), "exemple.fr");
        assert_eq!(cle("a.exemple.fr", 80), "a.exemple.fr");
        assert_eq!(cle("127.0.0.1", 5173), "localhost:5173");
        assert_eq!(cle("localhost", 80), "localhost:80");
        let p = |h| parents(h).collect::<Vec<_>>();
        assert_eq!(p("a.b.fr"), ["a.b.fr", "b.fr"]);
        assert_eq!(p("localhost:80"), ["localhost:80"]);
    }

    #[test]
    fn a_hostile_page_cannot_fill_the_memory() {
        let mut e = BTreeSet::new();
        assert!((0..DOMAINES_MAX).all(|i| retenir(&mut e, format!("{i}.fr"))));
        assert!(!retenir(&mut e, "encore.fr".into()));
        assert_eq!(e.len(), DOMAINES_MAX);
        let mut e = BTreeSet::new();
        assert!(retenir(&mut e, "a.fr".into()));
        assert!(!retenir(&mut e, "a.fr".into()));
    }
}
