//! Les droits réglés par agent (`docs/securite.md` § 2) : les familles
//! d'outils de Binome qu'on lui retire, et les commandes interdites ou
//! toujours soumises à l'accord de l'humain.

use std::sync::Arc;

use binome_agents::session::PermissionRequest;
use binome_core::protocol::{ApprovalKind, PermissionKind, PermissionOption};
use binome_langue::tr;
use binome_store::heritage::{BrowserAccess, Effective};
use binome_store::permissions::{Famille, Regle};
use binome_store::{AuditKind, ProjectAgent, ProjectInfo};

use super::{Active, Chat, Inner, State, securite};

/// Les outils de chaque famille. Ceux qui n'y sont pas restent toujours :
/// parler, savoir où l'on est, rendre sa tâche. Les options
/// de projet ont déjà leur réglage.
const OUTILS: [(Famille, &[&str]); 7] = [
    (
        Famille::Canevas,
        &[
            "lister_canevas",
            "lire_canevas",
            "ajouter_note",
            "modifier_element",
            "supprimer_element",
            "creer_sous_canevas",
            "supprimer_canevas",
            "creer_cadre",
            "modifier_cadre",
            "ranger",
            "observer_element",
            "ne_plus_observer",
            "lister_observations",
            "dessiner_croquis",
        ],
    ),
    (
        Famille::Cartes,
        &[
            "creer_carte",
            "modifier_carte",
            "lire_carte",
            "essayer_carte",
            "erreurs_carte",
            "historique_carte",
            "revenir_carte",
            "backend_carte",
            "lister_modeles",
            "lire_modele",
            "enregistrer_modele",
            "guide_echanges",
            "guide_theme",
            "appeler_carte",
            "publier_evenement",
            "lire_evenements",
            "lister_sujets",
            "lire_document",
            "deposer_document",
            "voir_bureau",
            "agir_bureau",
            "lancer_bureau",
        ],
    ),
    (
        Famille::Fichiers,
        &[
            "fichiers_modifies_par_humain",
            "propositions",
            "repondre_proposition",
            "montrer_fichier",
            "annotations",
            "repondre_annotation",
            "reserver_fichier",
            "liberer_fichier",
            "diagnostics",
            "creer_image",
            "retoucher_image",
            "retoucher_par_modele",
            "suivre_image",
        ],
    ),
    (
        Famille::Recettes,
        &[
            "lister_recettes",
            "lancer_recette",
            "lire_journal",
            "arreter_recette",
            "deployer",
            "remettre_donnees",
            "capturer_apercu",
            "demander_avis",
            "tester_version",
            "noter_bug",
        ],
    ),
    (
        Famille::Flux,
        &[
            "lister_flux",
            "lire_flux",
            "lancer_flux",
            "etat_execution",
            "arreter_execution",
            "creer_flux",
            "modifier_flux",
        ],
    ),
    (Famille::Git, &["commiter", "pousser", "recuperer"]),
    (
        Famille::Connaissances,
        &[
            "chercher",
            "lire_source",
            "retenir",
            "oublier",
            "chercher_methode",
            "lire_methode",
            "ecrire_methode",
            "retirer_methode",
        ],
    ),
];

/// Les outils du navigateur, que règle l'accès au navigateur.
const NAVIGATEUR: [&str; 5] = [
    "ouvrir_page",
    "lire_page",
    "agir_page",
    "voir_page",
    "fermer_navigateur",
];

/// La famille d'un outil de Binome ; `None` : il reste toujours.
fn famille(outil: &str) -> Option<Famille> {
    // Un flux ouvert aux agents a son outil.
    if outil.starts_with("flux_") {
        return Some(Famille::Flux);
    }
    OUTILS
        .iter()
        .find(|(_, outils)| outils.contains(&outil))
        .map(|(f, _)| *f)
}

/// Ce que ces réglages retirent à un agent, dit comme dans les réglages.
pub(super) fn retires(e: &Effective) -> Vec<&'static str> {
    let mut noms: Vec<&str> = Famille::TOUTES
        .into_iter()
        .filter(|f| e.tools_off.contains(f))
        .map(Famille::nom)
        .collect();
    if e.browser == BrowserAccess::Off {
        noms.push("Navigateur");
    }
    noms
}

/// La réponse à un outil retiré.
fn refus(nom: &str) -> String {
    tr!(
        "L'humain t'a retiré cet outil (famille « {nom} »). Fais sans, ou dis-lui pourquoi il te le faut : ça se règle dans tes réglages."
    )
}

/// Ce que la consigne dit de ces limites.
fn consigne(e: &Effective) -> String {
    let mut texte = String::new();
    let retires = retires(e);
    if !retires.is_empty() {
        texte.push_str(&tr!(
            "\n\nL'humain t'a retiré ces outils de Binome : {}. Fais sans.",
            retires.join(", ")
        ));
    }
    if !e.command_block.is_empty() {
        texte.push_str(&tr!(
            "\n\nCommandes que l'humain t'interdit : {}. Ne cherche pas à faire la même chose autrement.",
            e.command_block.join(", ")
        ));
    }
    texte
}

/// Les choix d'une commande toujours soumise à l'accord : une réponse
/// « toujours » ferait taire les demandes suivantes.
fn sans_toujours(options: Vec<PermissionOption>) -> Vec<PermissionOption> {
    if !options.iter().any(|o| o.kind == PermissionKind::AllowOnce) {
        return options;
    }
    let garde = |o: &PermissionOption| o.kind != PermissionKind::AllowAlways;
    options.into_iter().filter(garde).collect()
}

/// L'option qui refuse une commande interdite.
pub(super) fn refuser(options: &[PermissionOption]) -> Option<String> {
    [PermissionKind::RejectOnce, PermissionKind::RejectAlways]
        .iter()
        .find_map(|kind| options.iter().find(|o| o.kind == *kind))
        .map(|o| o.option_id.clone())
}

/// Une demande du harness, une fois les règles de commandes appliquées.
pub(super) struct Demande {
    pub(super) request: PermissionRequest,
    /// L'humain doit répondre, même si la catégorie est automatique.
    pub(super) toujours: bool,
    /// Ce que la carte montre sous le titre.
    pub(super) detail: String,
}

impl Inner {
    fn droits(&self, agent_id: &str) -> Option<Effective> {
        let project = self.store.project(&self.project_id).ok()?;
        let agent = project.agents.iter().find(|a| a.id == agent_id);
        Some(self.effective(&project, agent.map(|a| &a.overrides)))
    }

    pub(super) fn outils_retires(
        &self,
        project: &ProjectInfo,
        agent: &ProjectAgent,
    ) -> Vec<&'static str> {
        retires(&self.effective(project, Some(&agent.overrides)))
    }

    /// La consigne de travail, avec ce qui est retiré à l'agent.
    pub(super) fn avec_limites(&self, agent: &ProjectAgent, travail: String) -> String {
        match self.store.project(&self.project_id) {
            Ok(p) => travail + &consigne(&self.effective(&p, Some(&agent.overrides))),
            Err(_) => travail,
        }
    }

    /// Applique les règles de commandes à une demande du harness. `None` : la
    /// commande est interdite, la réponse est partie.
    pub(super) fn juger(
        self: &Arc<Self>,
        st: &mut State,
        agent_id: &str,
        request: PermissionRequest,
        active: &Active,
    ) -> Option<Demande> {
        let mut request = request;
        let Some(brute) = request.command.take() else {
            return Some(Demande {
                request,
                toujours: false,
                detail: String::new(),
            });
        };
        let regle = match self.droits(agent_id) {
            Some(e) => e.regle(&brute),
            // Réglages illisibles : on demande.
            None => Regle::Demandee(tr!("réglages illisibles").into()),
        };
        let commande = self.masque().mask(&brute);
        // Le titre est souvent la commande elle-même.
        let mut detail = if request.title.contains(&brute) {
            String::new()
        } else {
            commande.clone()
        };
        let toujours = match regle {
            Regle::Libre => false,
            Regle::Demandee(motif) => {
                if !detail.is_empty() {
                    detail.push_str("\n\n");
                }
                detail.push_str(&tr!(
                    "Commande toujours soumise à ton accord (« {motif} »)."
                ));
                request.options = sans_toujours(request.options);
                true
            }
            Regle::Interdite(motif) => {
                let _ = request.reply.send(refuser(&request.options));
                self.audit(
                    agent_id,
                    AuditKind::Approval,
                    &commande,
                    &tr!(
                        "{} : commande interdite (« {motif} »)",
                        securite::kind_label(ApprovalKind::Permission)
                    ),
                    tr!("refusée d'office"),
                );
                if active.interdites.lock().unwrap().insert(motif.clone()) {
                    let nom = self.nom_agent(agent_id);
                    self.post_system(st, &tr!(
                        "« {nom} » voulait lancer une commande interdite (« {motif} ») : elle est refusée. Pour la permettre, change ses réglages, « Commandes interdites »."
                    ));
                }
                return None;
            }
        };
        Some(Demande {
            request,
            toujours,
            detail,
        })
    }

    pub(super) fn nom_agent(&self, agent_id: &str) -> String {
        self.store
            .project(&self.project_id)
            .ok()
            .and_then(|p| p.agents.into_iter().find(|a| a.id == agent_id))
            .map_or_else(|| agent_id.to_string(), |a| a.name)
    }
}

impl Chat {
    /// Le refus d'un outil dont l'humain a retiré la famille à cet agent.
    pub(crate) fn outil_retire(&self, agent_id: &str, outil: &str) -> Option<String> {
        let famille = famille(outil)?;
        let droits = self.inner.droits(agent_id)?;
        droits
            .tools_off
            .contains(&famille)
            .then(|| refus(famille.nom()))
    }

    /// Ce qui dit si un outil est proposé à cet agent.
    pub(crate) fn propose(&self, agent_id: &str) -> impl Fn(&str) -> bool + use<> {
        let droits = self.inner.droits(agent_id);
        move |outil| {
            droits.as_ref().is_none_or(|e| {
                !famille(outil).is_some_and(|f| e.tools_off.contains(&f))
                    && !(e.browser == BrowserAccess::Off && NAVIGATEUR.contains(&outil))
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_store::Settings;
    use binome_store::heritage::Overrides;

    /// Un nouvel outil se range dans une famille, ou ici s'il reste toujours.
    #[test]
    fn every_tool_has_its_place() {
        let toujours = [
            "ecrire",
            "ouvrir_fil",
            "lire_fil",
            "relire_dictee",
            "lister_fils",
            "lister_agents",
            "lister_dossiers",
            "finir_tache",
            "etat_copie",
            "mettre_a_jour_copie",
            "rendre_copie",
            "partager",
            "lister_options",
            "appliquer_option",
            "fermer_fil",
        ];
        let mut ranges: Vec<&str> = OUTILS.iter().flat_map(|(_, o)| o.iter().copied()).collect();
        ranges.extend(NAVIGATEUR);
        ranges.extend(toujours);
        ranges.sort();
        let mut tous = crate::mcp::noms();
        tous.sort();
        assert_eq!(ranges, tous);
        assert_eq!(famille("flux_relecture"), Some(Famille::Flux));
        assert_eq!(famille("ecrire"), None);
        for f in Famille::TOUTES {
            assert!(OUTILS.iter().any(|(g, _)| *g == f), "{f:?}");
        }
    }

    #[test]
    fn the_instruction_names_what_is_taken_away() {
        let mut o = Overrides::default();
        let effective =
            |o: &Overrides| Settings::default().effective(&Overrides::default(), Some(o));
        assert_eq!(consigne(&effective(&o)), "");
        o.tools_off = Some(vec![Famille::Git, Famille::Canevas]);
        o.browser = Some(BrowserAccess::Off);
        o.command_block = Some(vec!["rm".into(), "docker *".into()]);
        assert_eq!(
            consigne(&effective(&o)),
            "\n\nL'humain t'a retiré ces outils de Binome : Canevas, Git, Navigateur. Fais sans.\n\nCommandes que l'humain t'interdit : rm, docker *. Ne cherche pas à faire la même chose autrement."
        );
    }

    #[test]
    fn a_forced_question_drops_always_and_a_refusal_prefers_once() {
        let o = |id: &str, kind| PermissionOption {
            option_id: id.into(),
            name: id.into(),
            kind,
        };
        let ids =
            |l: &[PermissionOption]| l.iter().map(|o| o.option_id.clone()).collect::<Vec<_>>();
        let toujours = o("toujours", PermissionKind::AllowAlways);
        let oui = o("oui", PermissionKind::AllowOnce);
        let jamais = o("jamais", PermissionKind::RejectAlways);
        let non = o("non", PermissionKind::RejectOnce);
        let tout = vec![toujours.clone(), oui, jamais.clone(), non];
        assert_eq!(refuser(&tout).as_deref(), Some("non"));
        assert_eq!(refuser(&tout[..3]).as_deref(), Some("jamais"));
        assert_eq!(refuser(&tout[..2]), None);
        assert_eq!(ids(&sans_toujours(tout)), ["oui", "jamais", "non"]);
        // Sans « une fois », il faut bien pouvoir accepter.
        let deux = vec![toujours, jamais];
        assert_eq!(ids(&sans_toujours(deux)), ["toujours", "jamais"]);
    }
}
