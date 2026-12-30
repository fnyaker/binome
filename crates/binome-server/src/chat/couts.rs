//! Ce que les agents dépensent (voir `docs/couts.md`) : chaque tour est
//! compté ; un budget atteint met l'agent en pause, et un abonnement presque
//! épuisé est gardé pour les échanges avec l'humain.

use std::sync::Arc;
use std::time::Duration;

use binome_agents::Limite;
use binome_core::ActorKind;
use binome_core::protocol::{ChatMessage, Pause, ServerMsg};
use binome_langue::tr;
use binome_store::conso::{Budget, Conso, Ligne, Periode, Plafond, Portee, Somme, Tour};
use binome_store::{ProjectAgent, ProjectInfo, Settings};
use serde::Serialize;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::pannes::{EnSecours, duree};
use super::{Active, Chat, Inner, Instance, State, contexte};

/// Une limite dont on ne sait pas quand elle repart : la plus courte des
/// fenêtres connues.
const SANS_DATE: time::Duration = time::Duration::hours(5);

/// Ce qu'un frein laisse passer, et ce qui attend. En mode économie,
/// l'humain passe toujours.
pub(super) fn trier(
    messages: Vec<ChatMessage>,
    frein: Option<Pause>,
) -> (Vec<ChatMessage>, Vec<ChatMessage>) {
    match frein {
        None => (messages, Vec::new()),
        Some(Pause::Economy) => messages
            .into_iter()
            .partition(|m| m.author_kind == ActorKind::Human),
        Some(Pause::Human | Pause::Budget) => (Vec::new(), messages),
    }
}

/// Un nombre à la française : « 1 200 ».
pub(super) fn nombre(n: u64) -> String {
    let chiffres = n.to_string();
    let mut dit = String::new();
    for (i, c) in chiffres.chars().enumerate() {
        if i > 0 && (chiffres.len() - i).is_multiple_of(3) {
            dit.push('\u{a0}');
        }
        dit.push(c);
    }
    dit
}

/// Des millionièmes de dollar : « 1 200,50 $ ».
pub(super) fn dollars(millioniemes: u64) -> String {
    let cents = millioniemes / 10_000;
    format!("{},{:02}\u{a0}$", nombre(cents / 100), cents % 100)
}

fn depense(p: Plafond) -> String {
    match p {
        Plafond::Cout(n, max) => tr!("{} sur {}", dollars(n), dollars(max * 10_000)),
        Plafond::Jetons(n, max) => tr!("{} jetons sur {}", nombre(n), nombre(max)),
        Plafond::Duree(n, max) => {
            let d = |m: u64| duree(u32::try_from(m).unwrap_or(u32::MAX));
            tr!("{} de travail sur {}", d(n), d(max))
        }
    }
}

fn sur(p: Periode) -> &'static str {
    match p {
        Periode::Day => tr!("en 24 heures"),
        Periode::Week => tr!("en 7 jours"),
        Periode::Month => tr!("en 30 jours"),
        Periode::Total => tr!("depuis le début"),
    }
}

/// Ce que le fil dit quand un budget est atteint.
fn annonce_budget(portee: Portee, budget: &Budget, plafond: Plafond, agent: &str) -> String {
    let combien = format!("{} {}", depense(plafond), sur(budget.period));
    match portee {
        Portee::Agent(..) => tr!(
            "« {agent} » a atteint son budget : {combien}. Il attend. « Reprendre » remet le compteur à zéro ; le budget se change dans les réglages du projet, « Comportement »."
        ),
        Portee::Projet(_) => tr!(
            "Le projet a atteint son budget : {combien}. « {agent} » attend. « Reprendre » remet le compteur à zéro ; le budget se change dans les réglages du projet, « Comportement »."
        ),
        Portee::Application => tr!(
            "Binome a atteint son budget : {combien}. « {agent} » attend. « Reprendre » remet le compteur à zéro ; le budget se change dans les Réglages, « Coûts »."
        ),
    }
}

/// L'abonnement d'un harness, au-delà du seuil d'économie.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Tendu {
    utilise: f64,
    jusqua: OffsetDateTime,
}

/// La limite qui se renouvelle la dernière parmi celles au-delà de `seuil`
/// (en %), à l'instant `la`. `lues` : quand le harness les a annoncées.
fn tendu(
    limites: &[Limite],
    lues: OffsetDateTime,
    seuil: u32,
    la: OffsetDateTime,
) -> Option<Tendu> {
    if seuil == 0 {
        return None;
    }
    limites
        .iter()
        .filter_map(|l| {
            let utilise = l.utilise.or(l.epuisee.then_some(100.0))?;
            let jusqua = l
                .renouvelle
                .as_deref()
                .and_then(|t| OffsetDateTime::parse(t, &Rfc3339).ok())
                .unwrap_or(lues + SANS_DATE);
            (utilise >= f64::from(seuil) && jusqua > la).then_some(Tendu { utilise, jusqua })
        })
        .max_by_key(|t| t.jusqua)
}

/// Le budget d'un niveau, et ce qui y compte.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EtatBudget {
    /// `application`, `projet`, ou l'id d'un agent.
    portee: String,
    budget: Budget,
    somme: Somme,
    atteint: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LimitesDe {
    harness: String,
    /// Quand le harness les a annoncées (RFC 3339).
    le: String,
    limites: Vec<Limite>,
}

/// Ce que montre la carte.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Couts {
    lignes: Vec<Ligne>,
    projet: Somme,
    application: Somme,
    budgets: Vec<EtatBudget>,
    limites: Vec<LimitesDe>,
}

/// Les budgets qui s'appliquent à un agent : le sien, celui du projet, celui
/// de Binome.
fn budgets<'a>(
    settings: &Settings,
    project: &'a ProjectInfo,
    agent: &'a ProjectAgent,
) -> Vec<(Portee<'a>, Budget)> {
    [
        (
            Portee::Agent(&project.id, &agent.id),
            agent.overrides.budget.unwrap_or_default(),
        ),
        (
            Portee::Projet(&project.id),
            project.overrides.budget.unwrap_or_default(),
        ),
        (Portee::Application, settings.budget),
    ]
    .into_iter()
    .filter(|(_, b)| !b.est_vide())
    .collect()
}

fn lire_limites(conso: &Conso) -> binome_store::Result<Vec<(String, OffsetDateTime, Vec<Limite>)>> {
    Ok(conso
        .limites()?
        .into_iter()
        .filter_map(|(h, le, json)| Some((h, le, serde_json::from_str(&json).ok()?)))
        .collect())
}

/// Le nom d'un harness, tel que l'humain le lit.
fn harness(id: &str) -> String {
    binome_agents::catalog::agent(id).map_or(id.into(), |h| h.name.to_string())
}

impl Inner {
    /// Compte un tour que l'agent vient de finir ; `chars` : la longueur du
    /// texte échangé, pour estimer les jetons d'un harness qui n'en dit rien.
    pub(super) fn compter(
        self: &Arc<Self>,
        agent: &ProjectAgent,
        active: &Active,
        chars: usize,
        temps: Duration,
    ) {
        if let Err(e) = self.essayer_de_compter(agent, active, chars, temps) {
            // pas-un-texte : journal technique.
            Self::log_store_error("dépense non comptée", &e);
        }
        self.emit(&ServerMsg::Costs);
    }

    fn essayer_de_compter(
        self: &Arc<Self>,
        agent: &ProjectAgent,
        active: &Active,
        chars: usize,
        temps: Duration,
    ) -> binome_store::Result<()> {
        let conso = self.store.conso()?;
        let la = OffsetDateTime::now_utc();
        if let Some(limites) = active.session.prendre_limites() {
            conso.garder_limites(&agent.harness, &serde_json::to_string(&limites)?, la)?;
        }
        let project = self.store.project(&self.project_id)?;
        let d = active.session.prendre_depense();
        let jetons = d.jetons.unwrap_or(binome_agents::Jetons {
            entree: contexte::estimate(chars),
            ..Default::default()
        });
        conso.ajouter(
            &Tour {
                projet: project.id.clone(),
                projet_nom: project.name.clone(),
                agent: agent.id.clone(),
                agent_nom: agent.name.clone(),
                harness: agent.harness.clone(),
                modele: active
                    .session
                    .model()
                    .or(agent.model.clone())
                    .unwrap_or_default(),
                entree: jetons.entree,
                sortie: jetons.sortie,
                cache: jetons.cache,
                cache_ecrit: jetons.cache_ecrit,
                estime: d.jetons.is_none(),
                cout: d.cout,
                duree_ms: u64::try_from(temps.as_millis()).unwrap_or(u64::MAX),
            },
            la,
        )?;
        let seuil = u64::from(self.store.settings()?.cost_alert) * 10_000;
        let total = conso.somme(Portee::Application, None)?.cout;
        let avant = total.saturating_sub(d.cout.unwrap_or(0));
        // Un seuil de zéro n'est jamais franchi : pas d'alerte.
        if avant < seuil && total >= seuil {
            self.post_system(
                &mut self.state.lock().unwrap(),
                &tr!(
                    "Tes agents ont dépensé {} en tout. Avec un abonnement, c'est l'équivalent au prix de l'API, pas une facture. La carte « Équipe » montre le détail, et les Réglages, « Coûts », fixent un budget.",
                    dollars(total)
                ),
            );
        }
        Ok(())
    }

    /// Ce qui retient l'agent avant son prochain tour : la pause de l'humain,
    /// un budget atteint, ou le mode économie. L'annonce quand cela change.
    pub(super) fn freiner(self: &Arc<Self>, st: &mut State, qui: &Instance) -> Option<Pause> {
        let project = self.store.project(&self.project_id).ok()?;
        let actuel = self.pause(&project, qui);
        let rt = st.agents.get(qui);
        // Un modèle de secours a son propre abonnement.
        let agent = &EnSecours::sur(
            rt.and_then(|rt| rt.secours.as_ref()),
            project.agents.iter().find(|a| a.id == qui.agent())?,
        );
        let attend =
            rt.is_some_and(|rt| rt.pending.iter().any(|m| m.author_kind != ActorKind::Human));
        if actuel == Some(Pause::Human) {
            return actuel;
        }
        match self.frein(&project, agent, actuel, attend) {
            Ok((voulu, dit)) => {
                if voulu != actuel
                    && let Err(e) = self.poser_pause(st, qui, voulu)
                {
                    tracing::warn!("pause non enregistrée : {e}");
                }
                if let Some(dit) = dit {
                    self.post_system(st, &dit);
                }
                voulu
            }
            Err(e) => {
                Self::log_store_error("budget illisible", &e);
                actuel
            }
        }
    }

    /// La pause que demandent les budgets et l'abonnement, et ce qu'il faut
    /// en dire. `attend` : quelqu'un d'autre que l'humain attend l'agent.
    fn frein(
        self: &Arc<Self>,
        project: &ProjectInfo,
        agent: &ProjectAgent,
        actuel: Option<Pause>,
        attend: bool,
    ) -> binome_store::Result<(Option<Pause>, Option<String>)> {
        let settings = self.store.settings()?;
        let effectif = settings.effective(&project.overrides, Some(&agent.overrides));
        let budgets = budgets(&settings, project, agent);
        if budgets.is_empty() && effectif.economy_at == 0 {
            return Ok((None, None));
        }
        let conso = self.store.conso()?;
        let la = OffsetDateTime::now_utc();
        for (portee, budget) in &budgets {
            let somme = conso.du_budget(*portee, budget, la)?;
            if let Some(plafond) = budget.atteint(&somme) {
                let dit = annonce_budget(*portee, budget, plafond, &agent.name);
                return Ok((
                    Some(Pause::Budget),
                    (actuel != Some(Pause::Budget)).then_some(dit),
                ));
            }
        }
        let suspendue = conso.economie_suspendue(&project.id, &agent.id)?;
        let tendu = lire_limites(&conso)?
            .into_iter()
            .find(|(h, _, _)| *h == agent.harness)
            .and_then(|(_, lues, l)| tendu(&l, lues, effectif.economy_at, la))
            // L'humain a dit de continuer jusqu'à ce renouvellement. Les
            // annonces le décalent parfois d'une fraction de seconde.
            .filter(|t| suspendue.is_none_or(|s| s < t.jusqua - time::Duration::seconds(1)));
        Ok(match tendu {
            Some(_) if actuel == Some(Pause::Economy) => (actuel, None),
            // Rien n'attend : pas la peine d'en parler.
            Some(_) if !attend => (None, None),
            Some(t) => {
                self.attendre_le_renouvellement(&agent.id, t.jusqua - la);
                let minutes = (t.jusqua - la).whole_seconds().unsigned_abs().div_ceil(60);
                let dit = tr!(
                    "Mode économie : l'abonnement qu'utilise « {} » est à {} %. Il te répond toujours ; ce que les autres agents lui demandent attend le renouvellement, dans {}.",
                    agent.name,
                    t.utilise.floor(),
                    duree(u32::try_from(minutes).unwrap_or(u32::MAX))
                );
                (Some(Pause::Economy), Some(dit))
            }
            None if actuel == Some(Pause::Economy) && !effectif.economy_resume => (actuel, None),
            None => (None, None),
        })
    }

    /// Au renouvellement, l'agent reprend, ou Binome demande.
    fn attendre_le_renouvellement(self: &Arc<Self>, agent_id: &str, dans: time::Duration) {
        let inner = Arc::downgrade(self);
        let agent_id = agent_id.to_string();
        let dans = dans.unsigned_abs() + Duration::from_millis(200);
        tokio::spawn(async move {
            tokio::time::sleep(dans).await;
            if let Some(inner) = inner.upgrade() {
                inner.renouveler(&agent_id);
            }
        });
    }

    fn renouveler(self: &Arc<Self>, agent_id: &str) {
        let mut st = self.state.lock().unwrap();
        if st.closed {
            return;
        }
        let Ok(project) = self.store.project(&self.project_id) else {
            return;
        };
        let Some(agent) = project.agents.iter().find(|a| a.id == agent_id) else {
            return;
        };
        if self.pause(&project, agent_id) != Some(Pause::Economy) {
            return;
        }
        let encore = {
            let qui = st.qui_attend(agent_id);
            self.freiner(&mut st, &qui)
        };
        let abonnement = harness(&agent.harness);
        match encore {
            None => {
                let texte = tr!(
                    "L'abonnement ({abonnement}) est renouvelé : « {} » reprend.",
                    agent.name
                );
                self.post_system(&mut st, &texte);
            }
            Some(Pause::Economy) => {
                let texte = tr!(
                    "L'abonnement ({abonnement}) est renouvelé. « {} » a du travail en attente : « Reprendre » le relance.",
                    agent.name
                );
                self.post_system(&mut st, &texte);
            }
            Some(_) => {}
        }
    }

    /// L'humain fait reprendre un agent : les budgets atteints repartent de
    /// zéro, et le mode économie l'oublie jusqu'au renouvellement.
    pub(super) fn lever_les_freins(self: &Arc<Self>, agent_id: &str) -> Result<(), String> {
        let lever = || -> binome_store::Result<()> {
            let project = self.store.project(&self.project_id)?;
            let Some(agent) = project.agents.iter().find(|a| a.id == agent_id) else {
                return Ok(());
            };
            let conso = self.store.conso()?;
            let la = OffsetDateTime::now_utc();
            match self.pause(&project, agent_id) {
                Some(Pause::Budget) => {
                    for (portee, budget) in budgets(&self.store.settings()?, &project, agent) {
                        if budget
                            .atteint(&conso.du_budget(portee, &budget, la)?)
                            .is_some()
                        {
                            conso.relancer(portee, la)?;
                        }
                    }
                    self.emit(&ServerMsg::Costs);
                }
                Some(Pause::Economy) => {
                    let jusqua = lire_limites(&conso)?
                        .into_iter()
                        .find(|(h, _, _)| *h == agent.harness)
                        .and_then(|(_, lues, l)| tendu(&l, lues, 1, la))
                        .map_or(la, |t| t.jusqua);
                    conso.suspendre_economie(&project.id, &agent.id, jusqua)?;
                }
                _ => {}
            }
            Ok(())
        };
        lever().map_err(|e| e.to_string())
    }
}

impl Chat {
    /// Un réglage a changé : les agents retenus par un budget ou par le mode
    /// économie le sont-ils encore ?
    pub(crate) fn revoir_les_freins(&self) {
        let inner = &self.inner;
        let Ok(project) = inner.store.project(&inner.project_id) else {
            return;
        };
        let mut st = inner.state.lock().unwrap();
        for (agent, pause) in &project.pauses {
            if *pause != Pause::Human {
                {
                    let qui = st.qui_attend(agent);
                    inner.freiner(&mut st, &qui)
                };
            }
        }
    }

    /// Tout ce qu'un agent a dépensé.
    pub(crate) fn depense_de(&self, agent_id: &str) -> Somme {
        let inner = &self.inner;
        let portee = Portee::Agent(&inner.project_id, agent_id);
        let lue = inner.store.conso().and_then(|c| c.somme(portee, None));
        lue.unwrap_or_default()
    }

    /// Ce que les agents ont dépensé sur cette période, leurs budgets et les
    /// limites de leurs abonnements.
    pub(crate) fn couts(&self, periode: Periode) -> binome_store::Result<Couts> {
        let inner = &self.inner;
        let project = inner.store.project(&inner.project_id)?;
        let settings = inner.store.settings()?;
        let conso = inner.store.conso()?;
        let la = OffsetDateTime::now_utc();
        let depuis = periode.debut(la);
        let mut tous = vec![
            (
                "projet".to_string(),
                Portee::Projet(&project.id),
                project.overrides.budget.unwrap_or_default(),
            ),
            (
                "application".to_string(),
                Portee::Application,
                settings.budget,
            ),
        ];
        for a in &project.agents {
            let budget = a.overrides.budget.unwrap_or_default();
            tous.push((a.id.clone(), Portee::Agent(&project.id, &a.id), budget));
        }
        let budgets = tous
            .into_iter()
            .filter(|(_, _, b)| !b.est_vide())
            .map(|(portee, p, budget)| {
                let somme = conso.du_budget(p, &budget, la)?;
                Ok(EtatBudget {
                    portee,
                    atteint: budget.atteint(&somme).is_some(),
                    somme,
                    budget,
                })
            })
            .collect::<binome_store::Result<_>>()?;
        Ok(Couts {
            lignes: conso.lignes(Portee::Projet(&project.id), depuis)?,
            projet: conso.somme(Portee::Projet(&project.id), depuis)?,
            application: conso.somme(Portee::Application, depuis)?,
            budgets,
            limites: lire_limites(&conso)?
                .into_iter()
                .map(|(harness, le, limites)| LimitesDe {
                    harness,
                    le: le.format(&Rfc3339).unwrap_or_default(),
                    limites,
                })
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_core::Actor;
    use binome_core::protocol::MessageStatus;
    use time::macros::datetime;

    const LA: OffsetDateTime = datetime!(2026-12-26 10:00 UTC);

    fn limite(utilise: Option<f64>, renouvelle: Option<&str>) -> Limite {
        Limite {
            id: "plan/x".into(),
            nom: None,
            reserve: None,
            utilise,
            renouvelle: renouvelle.map(String::from),
            fenetre: None,
            epuisee: false,
        }
    }

    #[tokio::test]
    async fn an_agent_already_waiting_for_the_renewal_is_not_told_again() {
        let dir = tempfile::tempdir().unwrap();
        let (chat, id, _) = super::super::tests::chat_in(dir.path(), vec![]);
        let inner = &chat.inner;
        let regle = inner.store.update_project(&id, |p| {
            p.overrides.economy_at = Some(80);
        });
        let project = regle.unwrap();
        let agent = &project.agents[0];
        let plein = serde_json::to_string(&[limite(Some(90.0), None)]).unwrap();
        let conso = inner.store.conso().unwrap();
        conso
            .garder_limites(&agent.harness, &plein, OffsetDateTime::now_utc())
            .unwrap();
        drop(conso);
        let frein = |actuel, attend| inner.frein(&project, agent, actuel, attend).unwrap();
        let (pause, dit) = frein(None, true);
        assert_eq!(pause, Some(Pause::Economy));
        assert!(dit.unwrap().starts_with("Mode économie"));
        assert_eq!(frein(None, false), (None, None));
        for attend in [true, false] {
            let encore = frein(Some(Pause::Economy), attend);
            assert_eq!(encore, (Some(Pause::Economy), None));
        }
    }

    #[tokio::test]
    async fn the_human_s_go_ahead_holds_until_the_same_renewal() {
        let dir = tempfile::tempdir().unwrap();
        let (chat, id, _) = super::super::tests::chat_in(dir.path(), vec![]);
        let inner = &chat.inner;
        let regle = inner.store.update_project(&id, |p| {
            p.overrides.economy_at = Some(80);
        });
        let project = regle.unwrap();
        let agent = &project.agents[0];
        let jusqua = datetime!(2100-01-01 10:00 UTC);
        let plein = limite(Some(90.0), Some("2100-01-01T10:00:00Z"));
        let plein = serde_json::to_string(&[plein]).unwrap();
        let conso = inner.store.conso().unwrap();
        conso.garder_limites(&agent.harness, &plein, LA).unwrap();
        // À une seconde près, c'est le même renouvellement.
        for (secondes, pause) in [(0, None), (1, None), (2, Some(Pause::Economy))] {
            let dit = jusqua - time::Duration::seconds(secondes);
            conso.suspendre_economie(&id, &agent.id, dit).unwrap();
            let (freine, _) = inner.frein(&project, agent, None, true).unwrap();
            assert_eq!(freine, pause, "{secondes}");
        }
    }

    #[test]
    fn money_and_tokens_are_written_in_french() {
        let sans = |s: String| s.replace('\u{a0}', " ");
        let n = [0, 999, 1000, 1_234_567].map(nombre).map(sans);
        assert_eq!(n, ["0", "999", "1 000", "1 234 567"]);
        let d = [9_999, 50_000, 1_200_500_000].map(dollars).map(sans);
        assert_eq!(d, ["0,00 $", "0,05 $", "1 200,50 $"]);
        assert_eq!(
            sans(depense(Plafond::Duree(125, 120))),
            "2 h 05 de travail sur 2 h"
        );
        let periodes = [Periode::Day, Periode::Week, Periode::Month, Periode::Total].map(sur);
        assert_eq!(
            periodes,
            [
                "en 24 heures",
                "en 7 jours",
                "en 30 jours",
                "depuis le début"
            ]
        );
        let b = Budget {
            period: Periode::Week,
            ..Budget::default()
        };
        let dit = |p| annonce_budget(p, &b, Plafond::Jetons(2, 1), "A");
        assert!(dit(Portee::Agent("p", "a")).starts_with("« A » a atteint"));
        assert!(dit(Portee::Projet("p")).starts_with("Le projet a atteint"));
        let app = dit(Portee::Application);
        assert!(app.starts_with("Binome a atteint son budget : 2 jetons sur 1 en 7 jours."));
        assert!(app.ends_with("dans les Réglages, « Coûts »."));
    }

    #[test]
    fn a_subscription_is_tight_above_the_chosen_share_until_it_is_renewed() {
        let bientot = "2026-12-26T11:00:00Z";
        let tard = "2026-12-28T00:00:00.5Z";
        let t = |l: &[Limite], seuil| tendu(l, LA - time::Duration::hours(1), seuil, LA);
        assert_eq!(t(&[limite(Some(90.0), Some(bientot))], 0), None, "éteint");
        assert_eq!(t(&[limite(Some(79.9), Some(bientot))], 80), None);
        assert_eq!(t(&[limite(None, Some(bientot))], 80), None);
        let juste = t(&[limite(Some(80.0), Some(bientot))], 80).unwrap();
        assert_eq!(juste.jusqua, datetime!(2026-12-26 11:00 UTC));
        // Celle qui se renouvelle le plus tard retient l'agent.
        let deux = [
            limite(Some(100.0), Some(tard)),
            limite(Some(85.0), Some(bientot)),
        ];
        assert_eq!(t(&deux, 80).unwrap().utilise, 100.0);
        // Déjà renouvelée : ce qu'on en savait ne vaut plus rien.
        assert_eq!(
            t(&[limite(Some(99.0), Some("2026-12-26T10:00:00Z"))], 80),
            None
        );
        // Sans date, cinq heures après l'annonce.
        let sans = t(&[limite(Some(99.0), None)], 80).unwrap();
        assert_eq!(sans.jusqua, datetime!(2026-12-26 14:00 UTC));
        let epuisee = Limite {
            epuisee: true,
            ..limite(None, Some(bientot))
        };
        assert_eq!(t(&[epuisee], 80).unwrap().utilise, 100.0);
    }

    #[test]
    fn a_brake_lets_only_the_human_through_when_saving() {
        let m = |humain| {
            let actor = Actor {
                kind: if humain {
                    ActorKind::Human
                } else {
                    ActorKind::Agent
                },
                ..Actor::system()
            };
            super::super::new_message(&actor, "fil", "x", MessageStatus::Done)
        };
        let tri = |frein| {
            let (a, b) = trier(vec![m(false), m(true), m(false)], frein);
            (a.len(), b.len())
        };
        assert_eq!(tri(None), (3, 0));
        assert_eq!(tri(Some(Pause::Economy)), (1, 2));
        assert_eq!(tri(Some(Pause::Budget)), (0, 3));
        assert_eq!(tri(Some(Pause::Human)), (0, 3));
    }
}
