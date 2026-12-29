//! Les méthodes : des manières de faire, écrites une fois et signalées aux
//! agents au moment où elles servent (docs/methodes.md).

pub(crate) mod api;
mod fiche;
pub(crate) mod outils;
mod source;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use binome_connaissances::classement::{Candidat, classer};
use binome_connaissances::sens::Vecteur;
use binome_core::protocol::ServerMsg;
use binome_langue::tr;
use binome_store::settings::KnowledgeModel;

use crate::connaissances::sens::{Modele, MoteurSens, Tenu};
use crate::connaissances::verrou;
use crate::room::{ENGINE_CONN, Room};
use fiche::{Fiche, Rigueur};
use source::{Genre, Lue, Servie, Source};

/// L'index du début de session, en caractères.
const MAX_INDEX: usize = 6000;
/// Une description dans l'index, en caractères.
const MAX_LIGNE: usize = 300;
/// Les noms cités avec une demande.
const CITEES: usize = 5;
/// Le début des mots d'une méthode, pour son sens.
const MOTS_DU_SENS: usize = 15;
/// La demande, telle qu'on la compare, en caractères.
const MAX_DEMANDE: usize = 2000;

/// Une méthode, et ce qu'elle est pour ce projet.
pub(crate) struct Entree {
    pub(crate) genre: Genre,
    pub(crate) lue: Lue,
    /// Une source plus proche a le même nom, prête à servir.
    pub(crate) remplacee: bool,
    pub(crate) coupee: bool,
    pub(crate) servie: Option<Servie>,
}

impl Entree {
    /// Peut-elle servir, tout bien considéré ?
    fn fiche(&self) -> Option<&Fiche> {
        let sert = self.lue.connue && !self.remplacee && !self.coupee;
        self.lue.fiche.as_ref().ok().filter(|_| sert)
    }

    fn a_relire(&self) -> bool {
        self.lue.fiche.is_ok() && !self.lue.connue
    }
}

/// Ce qu'une session d'agent a déjà reçu.
#[derive(Default)]
struct Seance {
    /// Les méthodes dont elle a lu la description.
    presentees: HashSet<String>,
    /// Celles dont elle a lu le texte, et son empreinte.
    lues: HashMap<String, String>,
    /// Celles qu'un outil lui a déjà proposées.
    proposees: HashSet<String>,
}

/// Les méthodes d'un projet ouvert.
pub(crate) struct Methodes {
    sens: Arc<MoteurSens>,
    /// Le sens de chaque méthode, par le texte dont il est tiré.
    vecteurs: Mutex<HashMap<String, Vecteur>>,
    seances: Mutex<HashMap<String, Seance>>,
}

/// Le texte dont on tire le sens d'une méthode : sa description et ses mots les
/// plus parlants.
fn texte_du_sens(f: &Fiche) -> String {
    let n = f.mots.len().min(MOTS_DU_SENS);
    format!(
        "{}. {}",
        f.description.trim_end_matches('.'),
        f.mots[..n].join(", ")
    )
}

impl Methodes {
    pub(crate) fn new(sens: Arc<MoteurSens>) -> Self {
        Self {
            sens,
            vecteurs: Mutex::default(),
            seances: Mutex::default(),
        }
    }

    /// Quelqu'un regarde le projet : le modèle de sens se charge à côté, et
    /// reste tant que dure ce qu'on rend.
    pub(crate) fn ouvrir(&self, room: &Arc<Room>) -> Tenu {
        let room = Arc::downgrade(room);
        tokio::task::spawn_blocking(move || {
            let Some(room) = room.upgrade().filter(|r| !r.is_closed()) else {
                return;
            };
            let donnees = room.chat().effective_project().is_some_and(|e| e.methods);
            if donnees {
                let entrees = entrees(&room);
                let fiches: Vec<&Fiche> = entrees.iter().filter_map(Entree::fiche).collect();
                room.methodes.classer(&room, "", &fiches);
            }
        });
        self.sens.tenir()
    }

    /// Les plus proches d'une demande d'abord ; sans modèle de sens, celles
    /// qui en partagent les mots.
    fn classer(&self, room: &Room, demande: &str, fiches: &[&Fiche]) -> Vec<usize> {
        let demande: String = demande.chars().take(MAX_DEMANDE).collect();
        let avec_sens = room
            .chat()
            .effective_project()
            .is_some_and(|e| e.knowledge_model == KnowledgeModel::Auto);
        let (mut question, mut vecteurs) = (None, vec![None; fiches.len()]);
        if avec_sens && let Modele::Pret(chemin) = self.sens.modele() {
            let sens = |texte: &str| {
                let v = self.sens.question(&chemin, texte);
                v.inspect_err(|e| tracing::warn!("sens d'une méthode : {e}"))
                    .ok()
            };
            question = (!demande.is_empty()).then(|| sens(&demande)).flatten();
            if question.is_some() || demande.is_empty() {
                vecteurs = fiches.iter().map(|f| self.vecteur(f, sens)).collect();
            }
        }
        let candidats: Vec<Candidat> = fiches
            .iter()
            .zip(&vecteurs)
            .map(|(f, v)| Candidat {
                mots: &f.mots,
                vecteur: v.as_ref(),
            })
            .collect();
        classer(&demande, question.as_ref(), &candidats)
    }

    fn vecteur(&self, f: &Fiche, sens: impl Fn(&str) -> Option<Vecteur>) -> Option<Vecteur> {
        let texte = texte_du_sens(f);
        if let Some(v) = verrou(&self.vecteurs).get(&texte) {
            return Some(v.clone());
        }
        let v = sens(&texte)?;
        verrou(&self.vecteurs).insert(texte, v.clone());
        Some(v)
    }

    fn etat_du_sens(&self, auto: bool) -> &'static str {
        match self.sens.modele() {
            _ if !auto => "eteint",
            Modele::Absent => "absent",
            Modele::Installation => "installation",
            Modele::Pret(_) => "pret",
        }
    }
}

/// Les sources du projet, de la plus proche à la plus lointaine.
fn sources(room: &Room) -> Vec<Source> {
    let store = room.chat().store();
    let projet = room
        .racines_de(None)
        .ok()
        .zip(store.suivi_methodes(&room.id).ok())
        .map(|(r, suivi)| Source::projet(r.travail(), suivi));
    projet
        .into_iter()
        .chain([Source::commune(store.methodes_communes()), Source::livree()])
        .collect()
}

fn source(room: &Room, genre: Genre) -> Result<Source, String> {
    let mut toutes = sources(room).into_iter();
    toutes
        .find(|s| s.genre == genre)
        .ok_or_else(|| tr!("Le dossier de travail du projet ne se lit pas.").into())
}

/// Toutes les méthodes : par source, puis par nom.
fn entrees(room: &Room) -> Vec<Entree> {
    let sources = sources(room);
    let suivi = sources
        .iter()
        .find(|s| s.genre == Genre::Projet)
        .map(Source::suivi)
        .unwrap_or_default();
    let mut pretes: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for s in &sources {
        for lue in s.toutes() {
            let prete = lue.connue && lue.fiche.is_ok();
            let remplacee = pretes.contains(&lue.nom);
            if prete {
                pretes.insert(lue.nom.clone());
            }
            out.push(Entree {
                genre: s.genre,
                remplacee,
                coupee: suivi.coupees.contains(&lue.nom),
                servie: suivi
                    .servies
                    .get(&lue.nom)
                    .filter(|_| prete && !remplacee)
                    .cloned(),
                lue,
            });
        }
    }
    out
}

/// Une méthode a changé : les cartes ouvertes la relisent.
pub(crate) fn annoncer(room: &Room) {
    room.broadcast_json(ENGINE_CONN, &ServerMsg::Methodes);
}

/// L'agent a lu le texte de cette méthode.
fn lue_par(room: &Room, agent: &str, l: &Lue) {
    verrou(&room.methodes.seances)
        .entry(agent.into())
        .or_default()
        .lues
        .insert(l.nom.clone(), l.empreinte.clone());
    let (nom, qui) = (l.nom.clone(), room.chat().agent_name(agent));
    let noter = |s: Source| {
        s.suivre(|suivi| {
            let fois = suivi.servies.get(&nom).map_or(0, |s| s.fois);
            let servie = Servie {
                fois: fois.saturating_add(1),
                quand: crate::chat::now_rfc3339(),
                agent: qui,
            };
            suivi.servies.insert(nom, servie);
        })
        .map_err(source::Erreur::texte)
    };
    if let Err(e) = source(room, Genre::Projet).and_then(noter) {
        tracing::warn!("lecture d'une méthode non comptée : {e}");
    }
    annoncer(room);
}

fn donnees(room: &Room, agent: &str) -> bool {
    room.chat()
        .effective_agent(agent)
        .is_some_and(|e| e.methods)
}

fn courte(description: &str) -> String {
    let net = description.split_whitespace().collect::<Vec<_>>().join(" ");
    match net.char_indices().nth(MAX_LIGNE) {
        Some((i, _)) => format!("{}…", &net[..i]),
        None => net,
    }
}

/// Le texte d'une méthode, tel que l'agent le reçoit.
fn montrer(room: &Room, e: &Entree, f: &Fiche) -> String {
    let mut out = tr!("Méthode « {} » : {}\n\n{}", f.nom, f.description, f.texte);
    if !e.lue.fichiers.is_empty() {
        out += &tr!("\n\nSes fichiers : {}.", e.lue.fichiers.join(", "));
        out += match e.genre {
            Genre::Projet => {
                tr!(" Ils sont dans .agents/skills/, sous son nom, depuis le dossier du projet.")
            }
            _ => tr!(" Lis-en un avec lire_methode, fichier."),
        };
    }
    room.chat().masque().mask(&out)
}

/// Ce que la consigne du début de session ajoute : l'index. La session est
/// neuve, ou vient d'être compactée : ce qu'elle avait lu est oublié.
pub(crate) fn index(room: &Room, agent: &str, outils: bool) -> String {
    let mut seance = Seance::default();
    let mut out = String::new();
    if outils && donnees(room, agent) {
        let entrees = entrees(room);
        let mut tues = 0;
        for f in entrees.iter().filter_map(Entree::fiche) {
            let ligne = format!("\n- {} : {}", f.nom, courte(&f.description));
            if out.chars().count() + ligne.chars().count() > MAX_INDEX {
                tues += 1;
                continue;
            }
            out += &ligne;
            seance.presentees.insert(f.nom.clone());
        }
        if tues > 0 {
            out += &tr!("\n(Et {tues} de plus : chercher_methode.)");
        }
        if !out.is_empty() {
            out = tr!(
                "\nLes méthodes, des manières de faire à suivre ici. Quand l'une correspond à ce qu'on te demande, lis-la avec lire_methode avant de t'y mettre ; ce que dit l'humain passe avant elle.{out}"
            );
        }
        let attendent = entrees.iter().filter(|e| e.a_relire()).count();
        if attendent > 0 {
            out += &tr!(
                "\n({attendent} de plus, écrites hors de Binome, attendent que l'humain les relise dans la carte Méthodes.)"
            );
        }
    }
    verrou(&room.methodes.seances).insert(agent.into(), seance);
    room.chat().masque().mask(&out)
}

/// Ce qu'on dit avec une demande : les méthodes qui s'en approchent le plus,
/// moins celles que la session connaît déjà.
pub(crate) async fn signaler(
    room: &Arc<Room>,
    agent: &str,
    messages: impl Iterator<Item = &str>,
) -> Option<String> {
    // À qui l'on parle ne dit pas de quoi : « @Critique » n'est pas « critique ».
    let mots = messages.flat_map(str::split_whitespace);
    let mots: Vec<&str> = mots.filter(|m| !m.starts_with('@')).collect();
    let demande = mots.join(" ");
    let (room, agent) = (Arc::clone(room), agent.to_string());
    let fait = tokio::task::spawn_blocking(move || proches(&room, &agent, &demande));
    fait.await.ok().flatten()
}

fn proches(room: &Room, agent: &str, demande: &str) -> Option<String> {
    if !donnees(room, agent) || demande.is_empty() {
        return None;
    }
    let entrees = entrees(room);
    let sert: Vec<(&Lue, &Fiche)> = entrees
        .iter()
        .filter_map(|e| Some((&e.lue, e.fiche()?)))
        .collect();
    let fiches: Vec<&Fiche> = sert.iter().map(|(_, f)| *f).collect();
    // Les citer presque toutes n'aiderait pas à choisir.
    let combien = CITEES.min(fiches.len().div_ceil(2));
    let ordre = room.methodes.classer(room, demande, &fiches);
    let mut seances = verrou(&room.methodes.seances);
    let seance = seances.entry(agent.into()).or_default();
    let citees: Vec<String> = ordre
        .into_iter()
        .take(combien)
        .map(|i| sert[i])
        .filter(|(l, _)| seance.lues.get(&l.nom) != Some(&l.empreinte))
        .map(|(_, f)| {
            if seance.presentees.insert(f.nom.clone()) {
                format!("{} ({})", f.nom, courte(&f.description))
            } else {
                f.nom.clone()
            }
        })
        .collect();
    drop(seances);
    (!citees.is_empty()).then(|| {
        room.chat().masque().mask(&tr!(
            "Méthodes les plus proches de cette demande : {}. Lis avec lire_methode celle qui s'applique vraiment, s'il y en a une.",
            citees.join(" ; ")
        ))
    })
}

/// Ce qui suit la réponse d'un outil que l'agent vient de réussir.
pub(crate) async fn apres_outil(room: &Room, agent: &str, outil: &str) -> Option<String> {
    let room: Arc<Room> = room.me.upgrade()?;
    let (agent, outil) = (agent.to_string(), outil.to_string());
    let fait = tokio::task::spawn_blocking(move || rappels(&room, &agent, &outil));
    fait.await.ok().flatten()
}

fn rappels(room: &Room, agent: &str, outil: &str) -> Option<String> {
    if !donnees(room, agent) {
        return None;
    }
    let mut out = Vec::new();
    for e in entrees(room) {
        let Some(f) = e.fiche().filter(|f| f.outils.iter().any(|o| o == outil)) else {
            continue;
        };
        let connue = |lues: &HashMap<String, String>| lues.get(&f.nom) == Some(&e.lue.empreinte);
        let deja = verrou(&room.methodes.seances)
            .get(agent)
            .is_some_and(|s| connue(&s.lues));
        if deja {
            continue;
        }
        match f.rigueur {
            Rigueur::Rappeler => {
                lue_par(room, agent, &e.lue);
                out.push(montrer(room, &e, f));
            }
            Rigueur::Proposer => {
                let mut seances = verrou(&room.methodes.seances);
                let seance = seances.entry(agent.into()).or_default();
                if seance.proposees.insert(f.nom.clone()) {
                    out.push(room.chat().masque().mask(&tr!(
                        "Une méthode va avec cet outil : {} ({}). Lis-la avec lire_methode si elle s'applique.",
                        f.nom,
                        courte(&f.description)
                    )));
                }
            }
        }
    }
    (!out.is_empty()).then(|| out.join("\n\n"))
}

#[cfg(test)]
mod tests;
