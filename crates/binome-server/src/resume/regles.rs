//! Les phrases du résumé, à partir des faits.

use binome_langue::tr;
use std::collections::BTreeSet;
use std::sync::Arc;

use binome_core::protocol::{AgentState, ApprovalKind, Pause};
use binome_flux::doc::Fiche;
use binome_store::apercus::{EtatTests, VersionMontree};
use binome_store::bilan::{Ecritures, Fini};
use binome_store::coffre::Masque;
use binome_store::conso;
use binome_store::versions::{Sorte, Version};
use serde::Serialize;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::chat::resume::{EnAttente, EtatAgent};
use crate::code::copies::Copie;
use crate::flux::execution::{Etat, Recit};

/// Un nom plus long est coupé.
const MAX_NOM: usize = 80;

/// Où mène une ligne.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "t", content = "id", rename_all = "lowercase")]
pub(crate) enum Lieu {
    Message(String),
    Agent(String),
    Flux(String),
    Carte(String),
    /// La recette dont l'aperçu attend.
    Apercu(String),
    Code(String),
    /// Un réglage de l'application.
    Reglage(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Ligne {
    /// La même chose garde la même clé : elle n'est neuve qu'une fois.
    pub(crate) cle: String,
    pub(crate) texte: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) quand: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) ou: Option<Lieu>,
}

pub(crate) struct CarteVue {
    pub(crate) id: String,
    pub(crate) titre: String,
    /// Elle attend l'accord du réseau.
    pub(crate) reseau: bool,
    pub(crate) erreurs: usize,
}

/// Ce que Binome sait du projet : maintenant, et depuis `depuis`.
pub(crate) struct Faits {
    /// Les secrets du coffre, s'ils se sont glissés dans un nom.
    pub(crate) masque: Arc<Masque>,
    pub(crate) depuis: OffsetDateTime,
    pub(crate) demandes: Vec<EnAttente>,
    pub(crate) agents: Vec<EtatAgent>,
    pub(crate) finis: Vec<Fini>,
    pub(crate) ecritures: Vec<Ecritures>,
    /// De la plus récente à la plus ancienne.
    pub(crate) montrees: Vec<VersionMontree>,
    /// De la plus récente à la plus ancienne.
    pub(crate) recits: Vec<Recit>,
    pub(crate) fiches: Vec<Fiche>,
    pub(crate) cartes: Vec<CarteVue>,
    /// Celles d'après `depuis`.
    pub(crate) versions: Vec<Version>,
    pub(crate) copies: Vec<Copie>,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Stats {
    /// Réponses des agents.
    pub(crate) reponses: usize,
    /// Messages des humains.
    pub(crate) messages: usize,
    pub(crate) versions: usize,
    pub(crate) fichiers: usize,
    pub(crate) plus: u32,
    pub(crate) moins: u32,
    pub(crate) flux: usize,
    /// Le plus actif d'abord.
    pub(crate) agents: Vec<conso::Ligne>,
}

fn lire(quand: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(quand, &Rfc3339).ok()
}

/// Une date illisible n'est pas une nouvelle.
pub(crate) fn apres(quand: &str, depuis: OffsetDateTime) -> bool {
    lire(quand).is_some_and(|q| q > depuis)
}

/// Un nom sur une ligne, pas trop long.
fn nom(texte: &str) -> String {
    let net = texte.split_whitespace().collect::<Vec<_>>().join(" ");
    if net.is_empty() {
        return "sans nom".into();
    }
    match net.char_indices().nth(MAX_NOM) {
        Some((i, _)) => format!("{}…", &net[..i]),
        None => net,
    }
}

impl Faits {
    /// Un nom tel qu'il se montre. Masqué d'abord : coupé, un secret ne se
    /// reconnaîtrait plus, et son début resterait lisible.
    pub(crate) fn nom(&self, texte: &str) -> String {
        nom(&self.masque.mask(texte))
    }
}

/// « 1 fichier », « 3 fichiers ».
fn compte(n: usize, mot: &str) -> String {
    let pluriel = if n > 1 { "s" } else { "" };
    format!("{n} {mot}{pluriel}")
}

/// Rien pour une fois, sinon « 3 fois ».
fn fois(n: usize) -> String {
    match n {
        0 | 1 => String::new(),
        n => format!(" {n} fois"),
    }
}

fn ligne(cle: String, texte: String, quand: Option<&str>, ou: Lieu) -> Ligne {
    Ligne {
        cle,
        texte,
        quand: quand.map(str::to_string),
        ou: Some(ou),
    }
}

/// La dernière version montrée de chaque recette.
fn dernieres(f: &Faits) -> impl Iterator<Item = &VersionMontree> {
    let mut vues = BTreeSet::new();
    f.montrees
        .iter()
        .filter(move |v| vues.insert(v.recette.clone()))
}

fn sujet(genre: ApprovalKind) -> &'static str {
    match genre {
        ApprovalKind::Permission => "attend ton autorisation",
        ApprovalKind::Delete => "demande à supprimer un élément",
        ApprovalKind::Commit => "demande à faire un commit",
        ApprovalKind::Push => "demande à pousser le code",
        ApprovalKind::Pull => "demande à récupérer le code",
        ApprovalKind::Network => "demande un accès au réseau",
        ApprovalKind::Flow => "demande ton accord pour un flux",
        ApprovalKind::Card => "demande ton accord pour une carte",
        ApprovalKind::Merge => "demande à remettre son travail au projet",
        ApprovalKind::Backend => "demande des droits pour une carte",
        ApprovalKind::Image => "demande une image à un service",
        ApprovalKind::ProjectOptions => "demande à ajouter une option au projet",
        ApprovalKind::ProjectMethod => tr!("demande à changer une méthode du projet"),
        ApprovalKind::SharedMethod => tr!("demande à changer une méthode de tous les projets"),
    }
}

/// Ce qui attend l'humain maintenant.
pub(crate) fn attentes(f: &Faits) -> Vec<Ligne> {
    let mut l = Vec::new();
    for d in &f.demandes {
        let texte = format!("{} {}.", f.nom(&d.agent), sujet(d.genre));
        let ou = Lieu::Message(d.message.clone());
        l.push(ligne(format!("demande:{}", d.id), texte, None, ou));
    }
    for v in dernieres(f) {
        let (ou, qui) = (Lieu::Apercu(v.recette.clone()), f.nom(&v.nom));
        if v.avis.is_none() {
            let texte = format!("{qui} attend ton avis sur ce qu'il te montre.");
            let quand = Some(v.quand.as_str());
            l.push(ligne(format!("avis:{}", v.id), texte, quand, ou.clone()));
        }
        if v.reculs_a_voir() {
            let texte = format!("Des tests ont disparu du travail de {qui} : à accepter ou non.");
            let quand = Some(v.quand.as_str());
            l.push(ligne(format!("reculs:{}", v.id), texte, quand, ou));
        }
    }
    for r in f.recits.iter().filter(|r| !r.etat.finie()) {
        for d in &r.demandes {
            l.push(ligne(
                format!("question:{}:{}:{}", r.id, d.etape, d.debut),
                format!("Le flux « {} » attend ta réponse.", f.nom(&r.nom)),
                Some(&d.debut),
                Lieu::Flux(r.flux.clone()),
            ));
        }
    }
    for x in f.fiches.iter().filter(|x| x.a_valider) {
        l.push(ligne(
            format!("relecture:{}", x.id),
            format!("Le flux « {} » attend ta relecture.", f.nom(&x.flux.nom)),
            None,
            Lieu::Flux(x.id.clone()),
        ));
    }
    for c in f.cartes.iter().filter(|c| c.reseau) {
        l.push(ligne(
            format!("reseau:{}", c.id),
            format!("La carte « {} » demande le réseau.", f.nom(&c.titre)),
            None,
            Lieu::Carte(c.id.clone()),
        ));
    }
    for a in &f.agents {
        let (id, qui) = (&a.id, f.nom(&a.nom));
        let ou = || Lieu::Agent(id.clone());
        if a.etat == AgentState::NeedsAuth {
            let texte = format!("{qui} a besoin que tu te connectes à son compte.");
            l.push(ligne(format!("connexion:{id}"), texte, None, ou()));
        }
        match a.pause {
            Some(Pause::Budget) => {
                let texte = format!("{qui} est en pause : son budget est atteint.");
                l.push(ligne(format!("budget:{id}"), texte, None, ou()));
            }
            Some(Pause::Economy) => {
                let texte = format!("{qui} est en pause : son abonnement approche de sa limite.");
                l.push(ligne(format!("economie:{id}"), texte, None, ou()));
            }
            // L'humain l'a voulu.
            Some(Pause::Human) | None => {}
        }
    }
    for c in f.copies.iter().filter(|c| !c.fichiers.is_empty()) {
        let n = compte(c.fichiers.len(), "fichier");
        l.push(ligne(
            format!("copie:{}:{}", c.id, c.sceau),
            format!(
                "Le travail de {} attend d'être repris ({n}).",
                f.nom(&c.nom)
            ),
            Some(&c.quand),
            Lieu::Code(c.id.clone()),
        ));
    }
    l
}

fn apres_duree(debut: OffsetDateTime, secondes: f64) -> Option<OffsetDateTime> {
    debut.checked_add(time::Duration::checked_seconds_f64(secondes)?)
}

/// Quand une exécution a fini.
fn fin(r: &Recit) -> Option<OffsetDateTime> {
    apres_duree(lire(&r.debut)?, r.duree?)
}

/// Les vraies exécutions finies depuis, par flux : la plus récente et combien.
fn flux_finis(f: &Faits, etats: &[Etat]) -> Vec<(Recit, usize)> {
    let mut par_flux: Vec<(Recit, usize)> = Vec::new();
    let finis = f.recits.iter().filter(|r| {
        // Interrompue par l'arrêt de Binome, elle n'a pas de durée.
        let quand = fin(r).or_else(|| lire(&r.debut));
        etats.contains(&r.etat)
            && r.origine.genre != "essai"
            // Le flux qui l'a lancée le dit déjà.
            && r.parent.is_none()
            && quand.is_some_and(|q| q > f.depuis)
    });
    for r in finis {
        match par_flux.iter_mut().find(|(x, _)| x.flux == r.flux) {
            Some((_, n)) => *n += 1,
            None => par_flux.push((r.clone(), 1)),
        }
    }
    par_flux
}

/// Les messages d'agents, par auteur : le dernier et combien.
fn par_auteur(f: &Faits, erreur: bool) -> Vec<(&Fini, usize)> {
    let mut tous: Vec<(&Fini, usize)> = Vec::new();
    let siens = f.finis.iter().rev();
    for m in siens.filter(|m| m.genre == "agent" && m.erreur == erreur) {
        match tous.iter_mut().find(|(x, _)| x.auteur == m.auteur) {
            Some((_, n)) => *n += 1,
            None => tous.push((m, 1)),
        }
    }
    tous
}

/// Ce qui a échoué depuis, et ce qui est encore en panne.
pub(crate) fn echecs(f: &Faits) -> Vec<Ligne> {
    let mut l = Vec::new();
    let pannes = par_auteur(f, true);
    for (m, n) in &pannes {
        l.push(ligne(
            format!("erreur:{}", m.id),
            format!("{} s'est arrêté{} sur une erreur.", f.nom(&m.nom), fois(*n)),
            Some(&m.quand),
            Lieu::Message(m.id.clone()),
        ));
    }
    let deja = |id: &str| pannes.iter().any(|(m, _)| m.auteur == id);
    let en_panne = f.agents.iter().filter(|a| a.etat == AgentState::Error);
    for a in en_panne.filter(|a| !deja(&a.id)) {
        l.push(ligne(
            format!("panne:{}", a.id),
            format!(
                "{} ne peut pas travailler : voir son erreur.",
                f.nom(&a.nom)
            ),
            None,
            Lieu::Agent(a.id.clone()),
        ));
    }
    for (r, n) in flux_finis(f, &[Etat::Echouee, Etat::Interrompue]) {
        l.push(ligne(
            format!("flux:{}", r.id),
            format!("Le flux « {} » a échoué{}.", f.nom(&r.nom), fois(n)),
            Some(&r.debut),
            Lieu::Flux(r.flux.clone()),
        ));
    }
    for v in dernieres(f).filter(|v| v.tests.etat == EtatTests::Echoues) {
        // Les tests partent quand la version est montrée, ou après l'avis.
        let depart = [Some(&v.quand), v.avis.as_ref().map(|a| &a.quand)];
        let depart = depart.into_iter().flatten().filter_map(|q| lire(q)).max();
        let fini = depart.and_then(|d| apres_duree(d, v.tests.duree.unwrap_or_default()));
        if fini.is_some_and(|q| q > f.depuis) {
            l.push(ligne(
                format!("tests:{}", v.id),
                format!("Les tests du travail de {} ont échoué.", f.nom(&v.nom)),
                Some(&v.quand),
                Lieu::Apercu(v.recette.clone()),
            ));
        }
    }
    for c in f.cartes.iter().filter(|c| c.erreurs > 0) {
        let n = compte(c.erreurs, "erreur");
        l.push(ligne(
            format!("carte:{}", c.id),
            format!("La carte « {} » a {n}.", f.nom(&c.titre)),
            None,
            Lieu::Carte(c.id.clone()),
        ));
    }
    l
}

/// Le code changé par quelqu'un.
#[derive(Default)]
struct Travail {
    versions: usize,
    fichiers: BTreeSet<String>,
    plus: u32,
    moins: u32,
}

impl Travail {
    fn ajouter(&mut self, v: &Version) {
        self.versions += 1;
        for c in &v.fichiers {
            self.fichiers.insert(c.chemin.clone());
            self.plus += c.plus;
            self.moins += c.moins;
        }
    }
}

/// Ce que les autres ont fait depuis ; `moi` et `mon_nom` : qui demande.
pub(crate) fn changements(f: &Faits, moi: &str, mon_nom: &str) -> Vec<Ligne> {
    let mut l = Vec::new();
    for (m, n) in par_auteur(f, false) {
        l.push(ligne(
            format!("reponse:{}", m.id),
            format!("{} a répondu{}.", f.nom(&m.nom), fois(n)),
            Some(&m.quand),
            Lieu::Message(m.id.clone()),
        ));
    }
    let mut code: Vec<(&Version, Travail)> = Vec::new();
    for v in &f.versions {
        if v.auteur.sorte == Sorte::Humain && v.auteur.nom == mon_nom {
            continue;
        }
        if let Some((_, t)) = code.iter_mut().find(|(x, _)| x.auteur == v.auteur) {
            t.ajouter(v);
        } else {
            let mut t = Travail::default();
            t.ajouter(v);
            code.push((v, t));
        }
    }
    for (v, t) in code {
        let n = compte(t.fichiers.len(), "fichier");
        let texte = match v.auteur.sorte {
            Sorte::Dehors => format!("{n} du code changé hors de Binome"),
            Sorte::Agent if v.auteur.id.is_none() => {
                format!("Plusieurs agents ont changé {n} du code")
            }
            Sorte::Agent | Sorte::Humain => {
                format!("{} a changé {n} du code", f.nom(&v.auteur.nom))
            }
        };
        l.push(ligne(
            format!("code:{}", v.id),
            format!("{texte} (+{} −{}).", t.plus, t.moins),
            Some(&v.quand),
            Lieu::Code(v.id.to_string()),
        ));
    }
    for e in &f.ecritures {
        // Les retouches de Binome lui-même n'apprennent rien.
        // Un onglet rouvert a un autre id : le nom dit que c'est la même personne.
        let de_moi = e.auteur == moi || (e.genre == "human" && e.nom == mon_nom);
        if e.genre == "system" || de_moi {
            continue;
        }
        l.push(Ligne {
            cle: format!("canevas:{}", e.auteur),
            texte: format!(
                "{} a changé le canevas ({}).",
                f.nom(&e.nom),
                compte(e.nombre as usize, "geste")
            ),
            quand: None,
            ou: None,
        });
    }
    for (r, n) in flux_finis(f, &[Etat::Reussie, Etat::Refusee]) {
        l.push(ligne(
            format!("flux:{}", r.id),
            format!("Le flux « {} » a tourné{}.", f.nom(&r.nom), fois(n)),
            Some(&r.debut),
            Lieu::Flux(r.flux.clone()),
        ));
    }
    l
}

/// Les chiffres de la période ; `depenses` : ce que les agents ont coûté.
pub(crate) fn stats(f: &Faits, depenses: &[conso::Ligne]) -> Stats {
    let de = |genre: &str| f.finis.iter().filter(|m| m.genre == genre).count();
    let mut t = Travail::default();
    f.versions.iter().for_each(|v| t.ajouter(v));
    let finis = [
        Etat::Reussie,
        Etat::Refusee,
        Etat::Echouee,
        Etat::Interrompue,
    ];
    Stats {
        reponses: de("agent"),
        messages: de("human"),
        versions: t.versions,
        fichiers: t.fichiers.len(),
        plus: t.plus,
        moins: t.moins,
        flux: flux_finis(f, &finis).iter().map(|(_, n)| n).sum(),
        agents: depenses.to_vec(),
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
