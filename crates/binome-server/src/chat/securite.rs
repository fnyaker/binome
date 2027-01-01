//! Sécurité de la conversation : approbations, arrêt d'urgence, projet
//! archivé. Les règles sont décrites dans `docs/securite.md`.

use binome_langue::{dire, texte, tr};
use std::time::Duration;

use binome_agents::Agents;
use binome_agents::container;
use binome_core::protocol::{
    AgentState, ApprovalKind, Permission, PermissionKind, PermissionOption, ServerMsg,
};
use binome_store::heritage::{ApprovalMode, Effective, Overrides, default_agent_guidance};
use binome_store::{AuditKind, ProjectAgent, ProjectInfo};

use super::{Chat, Inner, Instance, PendingPermission, State};

/// Délai de réponse de l'humain à une approbation de Binome : le pont MCP
/// abandonne une requête à 120 secondes.
pub(crate) const APPROVAL_TIMEOUT: Duration = Duration::from_secs(100);

/// L'option qui accorde une demande de Binome.
const ALLOW: &str = "autoriser";
/// L'option qui la refuse.
const REFUSE: &str = "refuser";

pub(crate) const HALTED_TEXT: &str = texte!(
    "Arrêt d'urgence : agents et conteneurs arrêtés. Rien ne repart seul : écris un message pour relancer."
);
pub(crate) const ARCHIVING_TEXT: &str = texte!("Projet archivé : les agents sont arrêtés.");
pub(crate) const ARCHIVED_TEXT: &str = texte!(
    "Ce projet est archivé : les agents ne travaillent pas. Désarchive-le dans les réglages du projet pour les relancer."
);
pub(crate) const ARCHIVED_TOOL_TEXT: &str =
    texte!("Le projet est archivé : il est en lecture seule pour les agents.");

/// Ce que lit l'agent quand l'humain refuse `titre`, et rien d'autre ne le dit
/// ainsi : une demande annulée ou sans réponse n'est pas un refus.
pub(crate) fn refuse(titre: &str) -> String {
    tr!("L'humain a refusé : {titre}.")
}

/// Les outils MCP qui écrivent : refusés dans un projet archivé.
pub(crate) const WRITE_TOOLS: [&str; 53] = [
    "deposer_document",
    "retenir",
    "oublier",
    "ecrire",
    "observer_element",
    "ne_plus_observer",
    "ouvrir_fil",
    "ajouter_note",
    "modifier_element",
    "supprimer_element",
    "creer_sous_canevas",
    "supprimer_canevas",
    "creer_cadre",
    "modifier_cadre",
    "ranger",
    "fermer_fil",
    "creer_carte",
    "modifier_carte",
    "essayer_carte",
    "revenir_carte",
    "backend_carte",
    "enregistrer_modele",
    "publier_evenement",
    "appeler_carte",
    "lancer_recette",
    "deployer",
    "remettre_donnees",
    "demander_avis",
    "tester_version",
    "noter_bug",
    "ouvrir_page",
    "agir_page",
    "agir_bureau",
    "lancer_bureau",
    "repondre_proposition",
    "montrer_fichier",
    "repondre_annotation",
    "dessiner_croquis",
    "creer_image",
    "retoucher_image",
    "retoucher_par_modele",
    "commiter",
    "pousser",
    "recuperer",
    "mettre_a_jour_copie",
    "rendre_copie",
    "partager",
    "creer_flux",
    "modifier_flux",
    "lancer_flux",
    "appliquer_option",
    "ecrire_methode",
    "retirer_methode",
];

/// L'option qu'une approbation automatique choisit pour le harness : la
/// première `allow_once`, sinon la première `allow_always`.
pub(crate) fn allow_option(options: &[PermissionOption]) -> Option<String> {
    [PermissionKind::AllowOnce, PermissionKind::AllowAlways]
        .iter()
        .find_map(|kind| options.iter().find(|o| o.kind == *kind))
        .map(|o| o.option_id.clone())
}

/// La catégorie d'une approbation, en mots (comme sur la carte).
pub(crate) fn kind_label(kind: ApprovalKind) -> &'static str {
    match kind {
        ApprovalKind::Permission => tr!("Autorisation du harness"),
        ApprovalKind::Delete => tr!("Suppression"),
        ApprovalKind::Commit => tr!("Commit Git"),
        ApprovalKind::Push => tr!("Push Git"),
        ApprovalKind::Pull => tr!("Récupération Git"),
        ApprovalKind::Network => tr!("Accès réseau nouveau"),
        ApprovalKind::Flow => tr!("Flux créé par un agent"),
        ApprovalKind::Card => tr!("Écriture d'une carte"),
        ApprovalKind::Merge => tr!("Travail d'un agent à reprendre"),
        ApprovalKind::Backend => tr!("Droits du back-end d'une carte"),
        ApprovalKind::Image => tr!("Image demandée à un service"),
        ApprovalKind::ProjectOptions => tr!("Option de projet"),
        ApprovalKind::ProjectMethod => tr!("Méthode du projet"),
        ApprovalKind::SharedMethod => tr!("Méthode de tous les projets"),
    }
}

/// Les choix d'une demande de Binome.
fn binome_options() -> Vec<PermissionOption> {
    vec![
        PermissionOption {
            option_id: ALLOW.into(),
            name: "Autoriser".into(),
            kind: PermissionKind::AllowOnce,
        },
        PermissionOption {
            option_id: REFUSE.into(),
            name: "Refuser".into(),
            kind: PermissionKind::RejectOnce,
        },
    ]
}

impl Inner {
    /// Les réglages effectifs du projet, ou d'un de ses agents.
    pub(super) fn effective(&self, project: &ProjectInfo, agent: Option<&Overrides>) -> Effective {
        self.store
            .settings()
            .unwrap_or_default()
            .effective(&project.overrides, agent)
    }

    /// La façon de travailler donnée à un agent.
    pub(super) fn consigne_de(&self, agent: &ProjectAgent) -> String {
        let travail = match self.store.project(&self.project_id) {
            Ok(p) => {
                let e = self.effective(&p, Some(&agent.overrides));
                let mut texte = e.agent_guidance;
                // L'agent d'un flux ne répond pas à quelqu'un qui apprend.
                let apprendre = if agent.de_passage() {
                    String::new()
                } else {
                    e.apprentissage.consigne()
                };
                let ajouts = [
                    if e.preview_first {
                        dire(MONTRER_TOT)
                    } else {
                        ""
                    },
                    apprendre.as_str(),
                ];
                for ajout in ajouts.into_iter().filter(|a| !a.is_empty()) {
                    texte = format!("{}\n\n{ajout}", texte.trim_end());
                }
                texte
            }
            Err(_) => default_agent_guidance().to_string(),
        };
        self.avec_limites(agent, self.avec_role(agent, travail))
    }

    /// Le mode d'approbation d'une catégorie pour un agent du projet.
    pub(super) fn approval_mode(&self, agent_id: &str, kind: ApprovalKind) -> ApprovalMode {
        let Ok(project) = self.store.project(&self.project_id) else {
            return ApprovalMode::Ask;
        };
        let agent = project.agents.iter().find(|a| a.id == agent_id);
        self.effective(&project, agent.map(|a| &a.overrides))
            .approval(kind)
    }

    /// L'action passe-t-elle sans demander ?
    pub(super) fn granted(&self, agent_id: &str, kind: ApprovalKind, mode: ApprovalMode) -> bool {
        match mode {
            ApprovalMode::Auto => true,
            ApprovalMode::Ask => false,
            ApprovalMode::First => self
                .journal
                .lock()
                .unwrap()
                .is_approved(agent_id, kind)
                .unwrap_or(false),
        }
    }

    /// Retient un accord donné en mode « la première fois ».
    pub(super) fn remember(&self, agent_id: &str, kind: ApprovalKind) {
        if let Err(e) = self
            .journal
            .lock()
            .unwrap()
            .remember_approval(agent_id, kind)
        {
            // pas-un-texte : journal technique.
            Self::log_store_error("approbation non retenue", &e);
        }
    }

    /// Arrête tous les agents du projet (tâches, processus, messages en
    /// cours, demandes, files) ; plus rien ne repart sans l'humain. Rend le
    /// nombre d'agents qui travaillaient ou avaient une session.
    pub(super) fn stop_everything(&self, st: &mut State) -> usize {
        let ids: Vec<Instance> = st.agents.keys().cloned().collect();
        let mut stopped = 0;
        for id in ids {
            let Some(rt) = st.agents.get(&id) else {
                continue;
            };
            if rt.running || rt.session.is_some() {
                stopped += 1;
            }
            let calm = rt.state == AgentState::Idle && rt.detail.is_none();
            self.stop_runtime(st, &id);
            if !calm {
                self.emit(&ServerMsg::AgentState {
                    agent_id: id.to_string(),
                    thread: id.fil().to_string(),
                    state: AgentState::Idle,
                    detail: None,
                });
            }
        }
        // Les demandes de Binome d'un agent qui ne tournait pas.
        for p in std::mem::take(&mut st.permissions) {
            self.emit(&ServerMsg::PermissionDone {
                request_id: p.info.request_id,
            });
        }
        st.halted = true;
        self.revoir_les_files();
        stopped
    }
}

/// Ce que la consigne ajoute quand le projet montre d'abord et teste ensuite
/// (voir `docs/apercu.md` § 6).
const MONTRER_TOT: &str = texte!(
    "Montre tôt. Quand ton travail se voit dans une application, fais-en d'abord une version avec le strict nécessaire : elle compile, elle démarre, un test rapide dit que l'essentiel marche. Regarde-la avec capturer_apercu, puis demande l'avis avec demander_avis avant d'écrire tous les tests. Binome se charge de lancer la recette « tester » en arrière-plan, et l'arrête si la version est rejetée. Rien n'est fini, ni bon à commiter, sans un avis favorable et des tests complets réussis. Si le projet demande d'écrire les tests avant le code, suis sa règle."
);

impl Chat {
    /// Cette sorte d'action de l'agent passe-t-elle sans demander ?
    pub(crate) fn accorde(&self, agent_id: &str, kind: ApprovalKind) -> bool {
        let mode = self.inner.approval_mode(agent_id, kind);
        self.inner.granted(agent_id, kind, mode)
    }

    /// Demande à l'humain d'approuver une action de l'agent, selon le mode de
    /// sa catégorie. `Err` : le texte à rendre à l'agent.
    pub(crate) async fn approve(
        &self,
        qui: &Instance,
        kind: ApprovalKind,
        title: &str,
    ) -> Result<(), String> {
        self.approve_detail(qui, kind, title, "").await
    }

    /// Comme [`Chat::approve`], avec ce que l'humain doit lire avant de
    /// répondre (`detail`, sur plusieurs lignes).
    pub(crate) async fn approve_detail(
        &self,
        qui: &Instance,
        kind: ApprovalKind,
        title: &str,
        detail: &str,
    ) -> Result<(), String> {
        let inner = &self.inner;
        let mode = inner.approval_mode(qui, kind);
        let label = kind_label(kind);
        if inner.granted(qui, kind, mode) {
            inner.audit(qui, AuditKind::Approval, title, label, "automatique");
            return Ok(());
        }
        inner.audit(qui, AuditKind::Approval, title, label, tr!("demandée"));
        let (tx, rx) = tokio::sync::oneshot::channel();
        let request_id = binome_core::new_id();
        {
            let mut st = inner.state.lock().unwrap();
            if st.closed {
                return Err(tr!("Le projet est fermé.").into());
            }
            // La carte va sous le message en cours de l'agent, s'il en a un.
            let message_id = st
                .in_flight
                .values()
                .find(|m| Instance::auteur(m).as_ref() == Some(qui))
                .map(|m| m.id.clone());
            let info = Permission {
                request_id: request_id.clone(),
                agent_id: qui.to_string(),
                thread: qui.fil().to_string(),
                message_id: message_id.clone().unwrap_or_default(),
                title: title.to_string(),
                detail: inner.masque().mask(detail),
                options: binome_options(),
                kind,
                remember: mode == ApprovalMode::First,
            };
            inner.emit(&ServerMsg::Permission(info.clone()));
            st.permissions.push(PendingPermission {
                info,
                reply: Some(tx),
            });
            if message_id.is_some() {
                inner.set_state(&mut st, qui, AgentState::Waiting, None);
            }
        }
        match tokio::time::timeout(inner.approval_timeout, rx).await {
            Ok(Ok(Some(choice))) if choice == ALLOW => Ok(()),
            Ok(Ok(_)) => Err(refuse(title)),
            Ok(Err(_)) => Err(tr!("La demande a été annulée : {title}.")),
            Err(_) => {
                let mut st = inner.state.lock().unwrap();
                st.permissions.retain(|p| p.info.request_id != request_id);
                inner.emit(&ServerMsg::PermissionDone { request_id });
                inner.resume_after_answer(&mut st, qui);
                drop(st);
                inner.audit(qui, AuditKind::Approval, title, label, tr!("sans réponse"));
                Err(tr!("L'humain n'a pas répondu à temps.").into())
            }
        }
    }

    /// Arrêt d'urgence du projet : tous ses agents. Les
    /// conteneurs sont retirés par [`sweep_containers`]. Rend le nombre
    /// d'agents arrêtés.
    pub fn emergency_stop(&self) -> usize {
        let inner = &self.inner;
        let mut st = inner.state.lock().unwrap();
        if st.closed {
            return 0;
        }
        let stopped = inner.stop_everything(&mut st);
        inner.post_system(&mut st, dire(HALTED_TEXT));
        stopped
    }

    /// Le projet vient d'être archivé : ses agents s'arrêtent.
    pub fn archive(&self) {
        let inner = &self.inner;
        let mut st = inner.state.lock().unwrap();
        if st.closed {
            return;
        }
        inner.stop_everything(&mut st);
        inner.post_system(&mut st, dire(ARCHIVING_TEXT));
    }

    /// Le projet est-il archivé ?
    pub(crate) fn is_archived(&self) -> bool {
        self.inner
            .store
            .project(&self.inner.project_id)
            .is_ok_and(|p| p.archived)
    }
}

impl Inner {
    /// Une demande vient d'être close : un agent qui l'attendait en plein tour
    /// se remet au travail.
    pub(super) fn resume_after_answer(&self, st: &mut State, qui: &Instance) {
        if st
            .agents
            .get(qui)
            .is_some_and(|rt| rt.state == AgentState::Waiting)
        {
            self.set_state(st, qui, AgentState::Thinking, None);
        }
    }
}

/// Retire de force les conteneurs de Binome d'un projet (`Some`) ou de toute
/// l'application, avec chaque moteur détecté. Rend le nombre retiré.
pub async fn sweep_containers(agents: &Agents, project: Option<&str>) -> usize {
    let mut removed = 0;
    for runtime in agents.snapshot().await.container_runtimes {
        match container::remove_labelled(&runtime, project).await {
            Ok(n) => removed += n,
            Err(e) => tracing::warn!("arrêt d'urgence : {e}"),
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn option(id: &str, kind: PermissionKind) -> PermissionOption {
        PermissionOption {
            option_id: id.into(),
            name: id.into(),
            kind,
        }
    }

    #[test]
    fn an_automatic_approval_prefers_allowing_once() {
        let options = [
            option("non", PermissionKind::RejectOnce),
            option("toujours", PermissionKind::AllowAlways),
            option("oui", PermissionKind::AllowOnce),
        ];
        assert_eq!(allow_option(&options).as_deref(), Some("oui"));
        assert_eq!(allow_option(&options[..2]).as_deref(), Some("toujours"));
        assert_eq!(allow_option(&options[..1]), None);
        assert_eq!(allow_option(&[]), None);
    }

    #[test]
    fn each_approval_kind_has_the_label_of_its_card() {
        let labels: Vec<&str> = ApprovalKind::ALL.into_iter().map(kind_label).collect();
        assert_eq!(kind_label(ApprovalKind::ProjectOptions), "Option de projet");
        assert_eq!(
            labels,
            [
                "Autorisation du harness",
                "Suppression",
                "Commit Git",
                "Push Git",
                "Récupération Git",
                "Accès réseau nouveau",
                "Flux créé par un agent",
                "Écriture d'une carte",
                "Travail d'un agent à reprendre",
                "Droits du back-end d'une carte",
                "Image demandée à un service"
            ]
        );
    }

    #[test]
    fn a_binome_request_offers_to_allow_or_refuse() {
        let options = binome_options();
        assert_eq!(allow_option(&options).as_deref(), Some(ALLOW));
        assert_eq!(options[1].option_id, REFUSE);
        assert!(options[1].kind.is_reject());
    }
}
