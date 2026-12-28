//! Une exécution de flux : ce qu'on en garde (l'état, l'entrée et la sortie de
//! chaque étape), et la boucle qui fait avancer ses étapes.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use binome_flux::condition;
use binome_flux::gabarit::{self, ENTREE, PRECEDENT};
use binome_flux::marche::{ENCORE, FINI, Marche, Part};
use binome_flux::modele::{ERREUR, SORTIE};
use binome_flux::{Flux, Noeud, Sorte};
use binome_langue::tr;
use binome_store::coffre::Masque;
use futures_util::future::BoxFuture;
use futures_util::stream::{FuturesUnordered, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::sync::{oneshot, watch};

use super::etapes;
use super::rejouer::{Avancee, Geste, Rejeu, Rejoue};
use crate::room::Room;

/// Une valeur gardée dans l'historique ne dépasse pas 64 Kio.
const VALEUR_MAX: usize = 65_536;
/// Ni l'entrée d'un flux 1 Mio : elle sert à le rejouer.
const ENTREE_MAX: usize = 1_048_576;
/// Les derniers passages gardés pour une étape répétée.
const PASSAGES_MAX: usize = 30;
/// Longueur du résultat montré dans les listes.
const APERCU: usize = 300;
/// Où l'essai d'une étape range l'exemple de ce qui la précède.
pub(super) const EXEMPLE: &str = " exemple";
/// Tours d'une boucle quand rien ne le dit.
const TOURS: u64 = 10;
const TOURS_MAX: u64 = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Etat {
    /// D'autres flux occupent toutes les places.
    Attente,
    EnCours,
    Reussie,
    /// Finie par un résultat qui refuse.
    Refusee,
    Echouee,
    Arretee,
    /// Binome s'est arrêté pendant qu'elle tournait.
    Interrompue,
}

impl Etat {
    pub(crate) fn finie(self) -> bool {
        !matches!(self, Etat::Attente | Etat::EnCours)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum EtatEtape {
    EnCours,
    /// Elle attend l'humain.
    Humain,
    /// Prête : elle partira quand l'humain le dira.
    Pause,
    Finie,
    Echouee,
    Arretee,
}

/// Une fois où l'étape s'est exécutée.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Passage {
    pub(crate) debut: String,
    /// En secondes, une fois finie.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) duree: Option<f64>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub(crate) entree: Value,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub(crate) sortie: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) erreur: Option<String>,
    /// La sortie de l'étape qui a été prise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) branche: Option<String>,
    /// Le message où l'agent répond, pour le lire en direct.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) message: Option<String>,
    /// Elle n'a pas été refaite : c'est ce qu'elle avait donné.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) repris: bool,
    /// La sortie gardée n'est pas la vraie : coupée, ou un secret masqué.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) infidele: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Etape {
    pub(crate) etat: EtatEtape,
    pub(crate) fois: u32,
    pub(crate) passages: Vec<Passage>,
}

/// Ce qui a lancé l'exécution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Origine {
    /// `main`, `agent`, `carte`, `flux`, `essai`, ou un genre de déclencheur.
    pub(crate) genre: String,
    /// Qui, pour l'humain : un agent, une carte, un autre flux.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) nom: String,
    /// Où rendre le résultat d'une commande tapée dans la conversation.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) canal: String,
}

impl Origine {
    pub(crate) fn de(genre: &str, nom: &str) -> Origine {
        Origine {
            genre: genre.into(),
            nom: nom.into(),
            canal: String::new(),
        }
    }
}

/// Ce qu'une étape demande à l'humain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Demande {
    pub(crate) etape: String,
    pub(crate) titre: String,
    /// `saisie` ou `validation`.
    pub(crate) genre: String,
    pub(crate) texte: String,
    #[serde(default)]
    pub(crate) champs: Value,
    /// La recette que l'humain regarde pour répondre.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) apercu: String,
    pub(crate) debut: String,
}

/// Tout ce qu'on garde d'une exécution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Recit {
    pub(crate) id: String,
    pub(crate) flux: String,
    pub(crate) nom: String,
    pub(crate) etat: Etat,
    pub(crate) debut: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) duree: Option<f64>,
    pub(crate) origine: Origine,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) parent: Option<String>,
    /// L'exécution qu'elle rejoue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) rejoue: Option<Rejoue>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub(crate) entree: Value,
    /// L'entrée gardée n'est pas la vraie : on ne peut pas la rejouer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) entree_infidele: bool,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub(crate) sortie: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) erreur: Option<String>,
    /// Le flux tel qu'il était.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub(crate) definition: Value,
    pub(crate) etapes: BTreeMap<String, Etape>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) demandes: Vec<Demande>,
}

impl Recit {
    /// Ce que l'interface suit en direct : tout, sauf les valeurs.
    pub(crate) fn resume(&self) -> Value {
        let mut r = self.clone();
        r.entree = Value::Null;
        r.definition = Value::Null;
        r.sortie = match std::mem::take(&mut r.sortie) {
            Value::Null => Value::Null,
            v => gabarit::en_texte(&v)
                .chars()
                .take(APERCU)
                .collect::<String>()
                .into(),
        };
        for e in r.etapes.values_mut() {
            e.passages.drain(..e.passages.len().saturating_sub(1));
            for p in &mut e.passages {
                p.entree = Value::Null;
                p.sortie = Value::Null;
            }
        }
        json!(r)
    }

    /// Des étapes attendent l'humain, et aucune autre ne tourne.
    fn suspendu(&self) -> bool {
        let mut attend = false;
        for e in self.etapes.values() {
            match e.etat {
                EtatEtape::EnCours => return false,
                EtatEtape::Humain | EtatEtape::Pause => attend = true,
                EtatEtape::Finie | EtatEtape::Echouee | EtatEtape::Arretee => {}
            }
        }
        attend
    }

    /// Ferme l'exécution et ce qui y tournait encore.
    pub(crate) fn fermer(&mut self, etat: Etat, duree: Option<f64>) {
        self.etat = etat;
        self.duree = duree;
        self.demandes.clear();
        for e in self.etapes.values_mut() {
            if matches!(e.etat, EtatEtape::EnCours | EtatEtape::Humain) {
                e.etat = EtatEtape::Arretee;
            }
        }
        // Celle qui attendait n'est pas partie : ce passage n'a pas eu lieu.
        self.etapes.retain(|_, e| {
            if e.etat == EtatEtape::Pause {
                e.passages.pop();
                e.fois -= 1;
                e.etat = EtatEtape::Finie;
            }
            e.fois > 0
        });
    }
}

/// La valeur, sans aucun secret.
fn masquer(v: &Value, masque: &Masque) -> Value {
    match v {
        Value::String(t) => masque.mask(t).into(),
        Value::Array(l) => l.iter().map(|v| masquer(v, masque)).collect(),
        Value::Object(o) => o
            .iter()
            .map(|(c, v)| (c.clone(), masquer(v, masque)))
            .collect(),
        _ => v.clone(),
    }
}

/// Une valeur telle qu'on la garde : sans secret, et pas trop longue.
pub(super) fn a_garder(v: &Value, masque: &Masque) -> Value {
    borner(masquer(v, masque), VALEUR_MAX)
}

fn borner(v: Value, max: usize) -> Value {
    if v.to_string().len() <= max {
        return v;
    }
    let texte = gabarit::en_texte(&v);
    let fin = texte.floor_char_boundary(max);
    tr!(
        "{}\n… (coupé : {} octets en tout)",
        &texte[..fin],
        texte.len()
    )
    .into()
}

pub(crate) struct Execution {
    pub(crate) id: String,
    pub(crate) flux: String,
    pub(crate) nom: String,
    pub(crate) origine: Origine,
    /// Combien de flux l'ont appelée, l'un dans l'autre.
    pub(crate) profondeur: u32,
    /// L'humain a ouvert le web à ses chercheurs, pour cette fois.
    pub(super) web: bool,
    /// L'agent qui attend le résultat sans pouvoir rien faire d'autre.
    pub(crate) bloque: Option<String>,
    /// Elle ne prend pas de place : quelqu'un l'attend déjà.
    pub(crate) hors_file: bool,
    /// Rangée à part : l'essai d'une étape.
    pub(crate) essai: bool,
    pub(super) contexte: Map<String, Value>,
    pub(super) definition: Flux,
    debut: Instant,
    recit: Mutex<Recit>,
    /// Le résultat entier, pour qui l'attend (l'historique coupe le sien).
    resultat: Mutex<Value>,
    etat: watch::Sender<Etat>,
    arret: watch::Sender<bool>,
    reponses: Mutex<HashMap<String, oneshot::Sender<Value>>>,
    pub(super) rejeu: Option<Rejeu>,
    /// S'arrêter avant chaque étape ?
    pas: AtomicBool,
    /// Les étapes prêtes qui attendent l'humain.
    pauses: Mutex<BTreeMap<String, oneshot::Sender<()>>>,
    /// Les services que l'humain y a acceptés, par l'empreinte de leur plan.
    pub(super) acceptes: Mutex<BTreeSet<u64>>,
}

pub(super) struct Depart {
    pub(super) flux: String,
    pub(super) definition: Flux,
    pub(super) contexte: Map<String, Value>,
    pub(super) origine: Origine,
    pub(super) parent: Option<String>,
    pub(super) profondeur: u32,
    pub(super) bloque: Option<String>,
    pub(super) hors_file: bool,
    pub(super) essai: bool,
    pub(super) rejeu: Option<Rejeu>,
    pub(super) pas: bool,
    pub(super) web: bool,
}

impl Execution {
    pub(super) fn nouvelle(d: Depart, masque: &Masque) -> Arc<Execution> {
        let id = binome_core::new_id();
        let vraie = d.contexte.get(ENTREE).unwrap_or(&Value::Null);
        let entree = borner(masquer(vraie, masque), ENTREE_MAX);
        let recit = Recit {
            id: id.clone(),
            flux: d.flux.clone(),
            nom: d.definition.nom.clone(),
            etat: Etat::Attente,
            debut: crate::chat::now_rfc3339(),
            duree: None,
            origine: d.origine.clone(),
            parent: d.parent,
            rejoue: d.rejeu.as_ref().map(|r| r.de.clone()),
            entree_infidele: entree != *vraie,
            entree,
            sortie: Value::Null,
            erreur: None,
            definition: masquer(&d.definition.interne(), masque),
            etapes: d
                .rejeu
                .as_ref()
                .map_or_else(BTreeMap::new, Rejeu::etapes_gardees),
            demandes: Vec::new(),
        };
        Arc::new(Execution {
            id,
            flux: d.flux,
            nom: d.definition.nom.clone(),
            origine: d.origine,
            profondeur: d.profondeur,
            web: d.web,
            bloque: d.bloque,
            hors_file: d.hors_file,
            essai: d.essai,
            contexte: d.contexte,
            definition: d.definition,
            debut: Instant::now(),
            recit: Mutex::new(recit),
            resultat: Mutex::default(),
            etat: watch::Sender::new(Etat::Attente),
            arret: watch::Sender::new(false),
            reponses: Mutex::default(),
            rejeu: d.rejeu,
            pas: AtomicBool::new(d.pas),
            pauses: Mutex::default(),
            acceptes: Mutex::default(),
        })
    }

    pub(crate) fn etat(&self) -> Etat {
        *self.etat.borrow()
    }

    pub(crate) fn recit(&self) -> Recit {
        self.recit.lock().unwrap().clone()
    }

    pub(crate) fn arreter(&self) {
        self.arret.send_replace(true);
    }

    pub(super) async fn arretee(&self) {
        let _ = self.arret.subscribe().wait_for(|a| *a).await;
    }

    /// Attend la fin, au plus `delai` ; `false` si elle tourne encore.
    pub(crate) async fn attendre(&self, delai: Option<Duration>) -> bool {
        let mut etat = self.etat.subscribe();
        let fin = etat.wait_for(|e| e.finie());
        match delai {
            Some(d) => tokio::time::timeout(d, fin).await.is_ok(),
            None => fin.await.is_ok(),
        }
    }

    pub(super) fn commencer(&self) {
        self.recit.lock().unwrap().etat = Etat::EnCours;
        self.etat.send_replace(Etat::EnCours);
    }

    /// Ce qu'elle a donné.
    pub(crate) fn sortie(&self) -> Value {
        self.resultat.lock().unwrap().clone()
    }

    pub(super) fn finir(&self, fin: Fin, masque: &Masque) {
        *self.resultat.lock().unwrap() = masquer(&fin.sortie, masque);
        {
            let mut r = self.recit.lock().unwrap();
            r.sortie = a_garder(&fin.sortie, masque);
            r.erreur = fin.erreur.map(|e| masque.mask(&e));
            r.fermer(fin.etat, Some(self.debut.elapsed().as_secs_f64()));
        }
        self.etat.send_replace(fin.etat);
    }

    /// Tout ce qui tourne attend l'humain : le temps ne compte pas, et la
    /// place est à prendre.
    pub(super) fn suspendue(&self) -> bool {
        self.recit.lock().unwrap().suspendu()
    }

    /// L'étape est prête ; elle partira quand l'humain le dira.
    fn etape_attend(&self, id: &str) -> oneshot::Receiver<()> {
        let (tx, rx) = oneshot::channel();
        self.passage(id, |e, _| e.etat = EtatEtape::Pause);
        self.pauses.lock().unwrap().insert(id.to_string(), tx);
        rx
    }

    /// L'humain fait partir l'étape `voulue`, ou toutes celles qui attendent ;
    /// `tout` : plus aucune n'attendra. Rend celles qui partent.
    pub(super) fn avancer(&self, voulue: Option<&str>, tout: bool) -> BTreeSet<String> {
        if tout {
            self.pas.store(false, Ordering::SeqCst);
        }
        let mut pauses = self.pauses.lock().unwrap();
        let ids: Vec<String> = pauses
            .keys()
            .filter(|id| voulue.is_none_or(|v| v == id.as_str()))
            .cloned()
            .collect();
        ids.into_iter()
            .filter(|id| pauses.remove(id).is_some_and(|tx| tx.send(()).is_ok()))
            .collect()
    }

    pub(super) fn etape_part(&self, id: &str) {
        self.passage(id, |e, p| {
            e.etat = EtatEtape::EnCours;
            p.debut = crate::chat::now_rfc3339();
        });
    }

    /// L'étape rend ce qu'elle avait donné.
    fn etape_reprise(&self, id: &str) {
        self.passage(id, |_, p| p.repris = true);
    }

    fn etape_commence(&self, id: &str, entree: Value) {
        let mut r = self.recit.lock().unwrap();
        let e = r.etapes.entry(id.to_string()).or_insert_with(|| Etape {
            etat: EtatEtape::EnCours,
            fois: 0,
            passages: Vec::new(),
        });
        e.etat = EtatEtape::EnCours;
        e.fois += 1;
        if e.passages.len() == PASSAGES_MAX {
            e.passages.remove(0);
        }
        e.passages.push(Passage {
            debut: crate::chat::now_rfc3339(),
            duree: None,
            entree,
            sortie: Value::Null,
            erreur: None,
            branche: None,
            message: None,
            repris: false,
            infidele: false,
        });
    }

    fn passage(&self, id: &str, f: impl FnOnce(&mut Etape, &mut Passage)) {
        let mut r = self.recit.lock().unwrap();
        if let Some(e) = r.etapes.get_mut(id)
            && let Some(mut p) = e.passages.pop()
        {
            f(e, &mut p);
            e.passages.push(p);
        }
    }

    fn etape_finit(&self, id: &str, debut: Instant, issue: &Issue, masque: &Masque) {
        self.passage(id, |e, p| {
            p.duree = Some(debut.elapsed().as_secs_f64());
            match issue {
                Ok((branche, sortie)) => {
                    e.etat = EtatEtape::Finie;
                    p.branche = Some(branche.clone());
                    p.sortie = a_garder(sortie, masque);
                    p.infidele = p.sortie != *sortie;
                }
                Err(erreur) => {
                    e.etat = EtatEtape::Echouee;
                    p.erreur = Some(masque.mask(erreur));
                }
            }
        });
    }

    /// L'agent commence à répondre dans ce message.
    pub(super) fn repond_dans(&self, etape: &str, message: &str) {
        self.passage(etape, |_, p| p.message = Some(message.to_string()));
    }

    pub(super) fn demander(&self, d: Demande) -> oneshot::Receiver<Value> {
        let (tx, rx) = oneshot::channel();
        self.passage(&d.etape, |e, _| e.etat = EtatEtape::Humain);
        self.reponses.lock().unwrap().insert(d.etape.clone(), tx);
        self.recit.lock().unwrap().demandes.push(d);
        rx
    }

    /// La demande est close : répondue, ou plus d'actualité.
    pub(super) fn demande_close(&self, etape: &str) {
        self.reponses.lock().unwrap().remove(etape);
        self.recit
            .lock()
            .unwrap()
            .demandes
            .retain(|d| d.etape != etape);
    }

    pub(super) fn demande(&self, etape: &str) -> Option<Demande> {
        let r = self.recit.lock().unwrap();
        r.demandes.iter().find(|d| d.etape == etape).cloned()
    }

    /// La première réponse gagne.
    pub(super) fn repondre(&self, etape: &str, valeur: Value) -> bool {
        let attend = self.reponses.lock().unwrap().remove(etape);
        attend.is_some_and(|tx| tx.send(valeur).is_ok())
    }
}

/// La sortie prise par une étape et ce qu'elle donne, ou son échec.
pub(super) type Issue = Result<(String, Value), String>;

/// Comment finit une exécution.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Fin {
    pub(super) etat: Etat,
    pub(super) sortie: Value,
    pub(super) erreur: Option<String>,
}

impl Fin {
    pub(super) fn sans(etat: Etat, erreur: Option<String>) -> Fin {
        Fin {
            etat,
            sortie: Value::Null,
            erreur,
        }
    }
}

/// Où en est une boucle.
struct Tours {
    liste: Option<Vec<Value>>,
    total: u64,
    fait: u64,
    resultats: Vec<Value>,
}

impl Tours {
    fn commencer(n: &Noeud, contexte: &Map<String, Value>) -> Result<Tours, String> {
        let vide = |v: &Value| v.as_str().is_some_and(|t| t.trim().is_empty());
        let donnee = n.params.get("liste").filter(|v| !v.is_null() && !vide(v));
        let liste = match donnee {
            None => None,
            Some(v) => match gabarit::remplir_tout(v, contexte)? {
                Value::Array(l) => Some(l),
                // Une liste écrite en texte : un élément par ligne.
                Value::String(t) => Some(match serde_json::from_str(&t) {
                    Ok(Value::Array(l)) => l,
                    _ => t
                        .lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .map(Value::from)
                        .collect(),
                }),
                autre => return Err(tr!("« liste » n'est pas une liste : {autre}")),
            },
        };
        let defaut = liste.as_ref().map_or(TOURS, |l| l.len() as u64);
        let max = n.entier("tours", defaut.min(TOURS_MAX), 1..=TOURS_MAX);
        Ok(Tours {
            total: liste.as_ref().map_or(max, |l| max.min(l.len() as u64)),
            liste,
            fait: 0,
            resultats: Vec::new(),
        })
    }

    /// Ce que donne la boucle au début d'un tour.
    fn tour(&self, precedent: &Value) -> Value {
        let mut v = json!({ "tour": self.fait, "total": self.total, "precedent": precedent });
        if let Some(l) = &self.liste {
            v["element"] = l
                .get(self.fait.saturating_sub(1) as usize)
                .cloned()
                .unwrap_or_default();
        }
        v
    }

    fn fini(self, arret: &str) -> (String, Value) {
        let v = json!({ "tours": self.fait, "resultats": self.resultats, "arret": arret });
        (FINI.into(), v)
    }
}

/// Le déroulement d'une exécution, étape après étape.
struct Deroule<'a> {
    room: &'a Arc<Room>,
    e: &'a Arc<Execution>,
    masque: Arc<Masque>,
    marche: Marche,
    contexte: Map<String, Value>,
    boucles: HashMap<String, Tours>,
    derniere: Value,
    avancee: Avancee,
}

/// Une étape finie, et depuis quand elle tournait.
type Finie = (String, Instant, Issue);

pub(super) async fn derouler(room: &Arc<Room>, e: &Arc<Execution>) -> Fin {
    let mut d = Deroule {
        room,
        e,
        masque: room.chat().masque(),
        marche: match &e.rejeu {
            Some(r) => r.marche(e.definition.clone()),
            None => Marche::nouvelle(e.definition.clone()),
        },
        contexte: e.contexte.clone(),
        boucles: HashMap::new(),
        derniere: Value::Null,
        avancee: Avancee::default(),
    };
    if let Some(r) = &e.rejeu {
        d.contexte.extend(r.contexte(&e.definition));
    }
    let exemple = d.contexte.remove(EXEMPLE);
    let entree = exemple.unwrap_or_else(|| d.contexte.get(ENTREE).cloned().unwrap_or_default());
    if let Some(depart) = e.definition.depart() {
        d.retenir(depart, SORTIE, entree);
    }
    let mut cours: FuturesUnordered<BoxFuture<'static, Finie>> = FuturesUnordered::new();
    loop {
        loop {
            let parts = d.marche.partir();
            if parts.is_empty() {
                break;
            }
            for p in parts {
                match d.lancer(&p, &mut cours) {
                    Ok(None) => {}
                    Ok(Some(fin)) | Err(fin) => return fin,
                }
            }
        }
        // Rangée avant d'attendre : après une coupure, on sait où elle en était.
        room.ranger_flux(e);
        room.annoncer_flux(e);
        let Some((id, debut, issue)) = cours.next().await else {
            break;
        };
        if let Err(fin) = d.finir(&id, debut, issue) {
            return fin;
        }
    }
    Fin {
        etat: Etat::Reussie,
        sortie: d.derniere,
        erreur: None,
    }
}

impl Deroule<'_> {
    fn retenir(&mut self, n: &Noeud, cle: &str, v: Value) {
        // Une étape n'a qu'une issue : réussie, elle efface son échec d'avant.
        self.contexte.insert(n.slug(), json!({ cle: v }));
    }

    /// Ce que donnent les étapes qui mènent à `p`.
    fn precedent(&self, p: &Part) -> Value {
        let flux = self.marche.flux();
        let valeurs: Vec<(String, Value)> = self
            .marche
            .sources(&p.id, p.retour.is_some())
            .into_iter()
            .filter_map(|id| {
                let slug = flux.noeud(id)?.slug();
                let issue = self.contexte.get(&slug)?;
                let v = issue.get(SORTIE).or_else(|| issue.get(ERREUR))?.clone();
                Some((slug, v))
            })
            .collect();
        match <[_; 1]>::try_from(valeurs) {
            Ok([(_, v)]) => v,
            Err(plusieurs) => Value::Object(plusieurs.into_iter().collect()),
        }
    }

    /// Fait partir une étape. Celles qui ne font que diriger finissent
    /// aussitôt ; un résultat termine le flux.
    fn lancer(
        &mut self,
        p: &Part,
        cours: &mut FuturesUnordered<BoxFuture<'static, Finie>>,
    ) -> Result<Option<Fin>, Fin> {
        let Some(n) = self.marche.flux().noeud(&p.id).cloned() else {
            return Ok(None);
        };
        let debut = Instant::now();
        let precedent = self.precedent(p);
        let mut contexte = self.contexte.clone();
        contexte.insert(PRECEDENT.into(), precedent.clone());
        let issue: Issue = match n.sorte {
            Sorte::Condition => {
                self.e.etape_commence(&n.id, self.garder(&precedent));
                tests(&n, &contexte).map(|oui| {
                    let branche = if oui { "oui" } else { "non" };
                    (branche.to_string(), precedent)
                })
            }
            Sorte::Reunir | Sorte::Depart => {
                self.e.etape_commence(&n.id, self.garder(&precedent));
                Ok((SORTIE.into(), precedent))
            }
            Sorte::Boucle => {
                self.e.etape_commence(&n.id, self.garder(&precedent));
                self.boucler(&n, p.retour, precedent, &mut contexte)
            }
            _ => {
                let mut rendu = n.clone();
                let mut faute = None;
                for (cle, v) in rendu.params.iter_mut().filter(|(c, _)| *c != "code") {
                    match gabarit::remplir_tout(v, &contexte) {
                        Ok(r) => *v = r,
                        Err(e) => faute = Some(format!("{cle} : {e}")),
                    }
                }
                let montre = Value::Object(rendu.params.clone());
                self.e.etape_commence(&n.id, self.garder(&montre));
                match faute {
                    Some(f) => Err(f),
                    None if n.sorte == Sorte::Resultat => {
                        let sortie = rendu.params.remove("valeur").unwrap_or(precedent);
                        let refus = rendu.case("refus");
                        let issue = Ok((SORTIE.to_string(), sortie.clone()));
                        self.e.etape_finit(&n.id, debut, &issue, &self.masque);
                        let etat = if refus { Etat::Refusee } else { Etat::Reussie };
                        return Ok(Some(Fin {
                            etat,
                            sortie,
                            erreur: None,
                        }));
                    }
                    None => {
                        let (room, e) = (Arc::clone(self.room), Arc::clone(self.e));
                        let geste = self
                            .avancee
                            .geste(e.rejeu.as_ref(), &n, &self.garder(&montre));
                        let pause = match geste {
                            Geste::Rendre(issue) => {
                                e.etape_reprise(&n.id);
                                return self.finir(&p.id, debut, issue).map(|()| None);
                            }
                            Geste::Demander => true,
                            // Une question attend déjà l'humain.
                            Geste::Executer => {
                                let question = matches!(n.sorte, Sorte::Saisie | Sorte::Validation);
                                !question && e.pas.load(Ordering::SeqCst)
                            }
                        };
                        let feu = pause.then(|| e.etape_attend(&n.id));
                        cours.push(Box::pin(async move {
                            let mut debut = debut;
                            if let Some(feu) = feu {
                                // Une place se libère pendant qu'on attend.
                                room.flux.appeler_les_suivants();
                                if feu.await.is_err() {
                                    return (rendu.id, debut, Err(tr!("Retirée.").into()));
                                }
                                debut = Instant::now();
                                e.etape_part(&rendu.id);
                                room.annoncer_flux(&e);
                            }
                            let issue = etapes::executer(&room, &e, &rendu, contexte).await;
                            (rendu.id, debut, issue)
                        }));
                        return Ok(None);
                    }
                }
            }
        };
        self.finir(&p.id, debut, issue).map(|()| None)
    }

    fn garder(&self, v: &Value) -> Value {
        a_garder(v, &self.masque)
    }

    fn boucler(
        &mut self,
        n: &Noeud,
        retour: Option<bool>,
        precedent: Value,
        contexte: &mut Map<String, Value>,
    ) -> Issue {
        let mut t = match (retour, self.boucles.remove(&n.id)) {
            (Some(revenu), Some(mut t)) => {
                if !revenu {
                    return Ok(t.fini("sortie"));
                }
                t.resultats.push(precedent.clone());
                // Le test voit la boucle telle qu'elle est après ce tour.
                contexte.insert(n.slug(), json!({ SORTIE: t.tour(&precedent) }));
                if !n.liste("tests").is_empty() && tests(n, contexte)? {
                    return Ok(t.fini("test"));
                }
                t
            }
            _ => Tours::commencer(n, contexte)?,
        };
        if t.fait >= t.total {
            return Ok(t.fini("tours"));
        }
        t.fait += 1;
        let sortie = t.tour(&precedent);
        self.boucles.insert(n.id.clone(), t);
        Ok((ENCORE.into(), sortie))
    }

    fn finir(&mut self, id: &str, debut: Instant, issue: Issue) -> Result<(), Fin> {
        self.e.etape_finit(id, debut, &issue, &self.masque);
        let Some(n) = self.marche.flux().noeud(id).cloned() else {
            return Ok(());
        };
        let donnee = issue.as_ref().map_or(Value::Null, |(_, s)| self.garder(s));
        self.avancee.finie(self.e.rejeu.as_ref(), id, &donnee);
        match issue {
            Ok((branche, sortie)) => {
                self.derniere = sortie.clone();
                self.retenir(&n, SORTIE, sortie);
                self.marche.finir(id, &branche);
                Ok(())
            }
            Err(erreur) => {
                let prevu = self.marche.flux().partants(id).any(|l| l.sortie == ERREUR);
                if !prevu {
                    let texte = format!("« {} » : {erreur}", n.nom);
                    return Err(Fin::sans(Etat::Echouee, Some(texte)));
                }
                self.retenir(&n, ERREUR, erreur.into());
                self.marche.finir(id, ERREUR);
                Ok(())
            }
        }
    }
}

fn tests(n: &Noeud, contexte: &Map<String, Value>) -> Result<bool, String> {
    let tests = condition::lire(n.liste("tests"))?;
    condition::passe(&tests, n.case("un_seul"), contexte)
}

/// Le temps qui reste à une exécution ; il ne passe pas pendant qu'elle
/// attend l'humain.
pub(super) struct Budget {
    reste: Duration,
}

impl Budget {
    pub(super) fn de(reste: Duration) -> Budget {
        Budget { reste }
    }

    /// `true` quand il n'en reste plus.
    pub(super) fn passe(&mut self, ecoule: Duration, suspendue: bool) -> bool {
        if !suspendue {
            self.reste = self.reste.saturating_sub(ecoule);
        }
        self.reste.is_zero()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boucle(params: Value) -> Noeud {
        Noeud {
            id: "b".into(),
            sorte: Sorte::Boucle,
            nom: "B".into(),
            x: 0.0,
            y: 0.0,
            params: params.as_object().unwrap().clone(),
        }
    }

    #[test]
    fn a_loop_counts_its_turns_or_its_list() {
        let ctx = json!({ "entree": { "l": ["a", "b", "c"], "t": "x\n\n y " } });
        let ctx = ctx.as_object().unwrap();
        let t = |p: Value| Tours::commencer(&boucle(p), ctx).map(|t| (t.total, t.liste));
        assert_eq!(t(json!({})), Ok((10, None)));
        assert_eq!(t(json!({ "tours": 3, "liste": " " })), Ok((3, None)));
        let abc = vec![json!("a"), json!("b"), json!("c")];
        assert_eq!(
            t(json!({ "liste": "{{ entree.l }}" })),
            Ok((3, Some(abc.clone())))
        );
        assert_eq!(
            t(json!({ "liste": "{{ entree.l }}", "tours": 2 })),
            Ok((2, Some(abc.clone())))
        );
        assert_eq!(
            t(json!({ "liste": "{{ entree.l }}", "tours": 9 })),
            Ok((3, Some(abc)))
        );
        let xy = vec![json!("x"), json!("y")];
        assert_eq!(t(json!({ "liste": "{{ entree.t }}" })), Ok((2, Some(xy))));
        assert_eq!(
            t(json!({ "liste": "[1, 2]" })),
            Ok((2, Some(vec![json!(1), json!(2)])))
        );
        assert_eq!(
            t(json!({ "liste": "{{ entree }}" }))
                .unwrap_err()
                .split(':')
                .next(),
            Some("« liste » n'est pas une liste ")
        );
    }

    #[test]
    fn a_value_is_kept_without_secrets_and_cut() {
        let masque = Masque::new(vec![("CLE".to_string(), "tres-secret".to_string())]);
        let v = a_garder(&json!({ "a": ["x tres-secret", 3], "b": null }), &masque);
        let texte = v.to_string();
        assert!(!texte.contains("tres-secret"), "{texte}");
        assert_eq!(v["a"][1], 3);
        let juste = json!("a".repeat(VALEUR_MAX - 2));
        assert_eq!(a_garder(&juste, &masque), juste);
        let long = a_garder(&json!("é".repeat(VALEUR_MAX)), &masque);
        let long = long.as_str().unwrap();
        assert!(long.ends_with(&format!("(coupé : {} octets en tout)", 2 * VALEUR_MAX)));
        assert!(long.len() < VALEUR_MAX + 60);
    }

    #[test]
    fn a_run_is_suspended_when_only_the_human_can_move_it() {
        let suspendu = |etats: &[&str]| {
            let etapes: Map<String, Value> = etats
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    let etape = json!({ "etat": e, "fois": 1, "passages": [] });
                    (i.to_string(), etape)
                })
                .collect();
            let r: Recit = serde_json::from_value(json!({
                "id": "e", "flux": "f", "nom": "F", "etat": "en-cours", "debut": "d",
                "origine": { "genre": "main" }, "entree": {}, "definition": {},
                "etapes": etapes,
            }))
            .unwrap();
            r.suspendu()
        };
        for oui in [
            &["humain"][..],
            &["pause"],
            &["finie", "pause", "echouee"],
            &["humain", "pause"],
        ] {
            assert!(suspendu(oui), "{oui:?}");
        }
        for non in [
            &[][..],
            &["finie"],
            &["en-cours"],
            &["pause", "en-cours"],
            &["en-cours", "humain"],
        ] {
            assert!(!suspendu(non), "{non:?}");
        }
    }

    #[test]
    fn what_was_ready_but_never_left_is_not_told() {
        let etape = |etat: &str, fois: u32| {
            let p = json!({ "debut": "d" });
            json!({ "etat": etat, "fois": fois, "passages": vec![p; fois as usize] })
        };
        let mut r: Recit = serde_json::from_value(json!({
            "id": "e", "flux": "f", "nom": "F", "etat": "en-cours", "debut": "d",
            "origine": { "genre": "main" },
            "etapes": { "a": etape("pause", 1), "b": etape("pause", 3), "c": etape("finie", 1) },
        }))
        .unwrap();
        r.fermer(Etat::Arretee, None);
        assert_eq!(r.etapes.keys().collect::<Vec<_>>(), ["b", "c"]);
        let b = &r.etapes["b"];
        assert_eq!((b.fois, b.passages.len(), b.etat), (2, 2, EtatEtape::Finie));
    }

    #[test]
    fn waiting_for_the_human_does_not_use_time() {
        let mut b = Budget::de(Duration::from_secs(10));
        assert!(!b.passe(Duration::from_secs(9), false));
        assert!(!b.passe(Duration::from_secs(60), true));
        assert!(b.passe(Duration::from_secs(1), false));
    }

    #[test]
    fn the_live_summary_has_no_values_and_closing_stops_what_runs() {
        let passage = |sortie: &str| json!({ "debut": "d", "entree": { "x": 1 }, "sortie": sortie, "message": "m" });
        let mut r: Recit = serde_json::from_value(json!({
            "id": "e", "flux": "f", "nom": "F", "etat": "en-cours", "debut": "d",
            "origine": { "genre": "main" }, "entree": { "secret": 1 }, "definition": { "nom": "F" },
            "sortie": "é".repeat(400),
            "etapes": {
                "a": { "etat": "finie", "fois": 2, "passages": [passage("1"), passage("2")] },
                "b": { "etat": "humain", "fois": 1, "passages": [passage("3")] },
                "c": { "etat": "en-cours", "fois": 1, "passages": [] } },
            "demandes": [{ "etape": "b", "titre": "B", "genre": "saisie", "texte": "?", "debut": "d" }]
        }))
        .unwrap();
        let v = r.resume();
        assert!(v.get("entree").is_none() && v.get("definition").is_none());
        assert_eq!(v["sortie"].as_str().unwrap().chars().count(), APERCU);
        assert_eq!(
            v["etapes"]["a"]["passages"],
            json!([{ "debut": "d", "message": "m" }])
        );
        assert_eq!(v["etapes"]["a"]["fois"], 2);
        assert_eq!(v["demandes"][0]["etape"], "b");
        r.fermer(Etat::Arretee, Some(1.5));
        let etats: Vec<EtatEtape> = r.etapes.values().map(|e| e.etat).collect();
        assert_eq!(
            etats,
            [EtatEtape::Finie, EtatEtape::Arretee, EtatEtape::Arretee]
        );
        assert!(r.demandes.is_empty());
        assert_eq!((r.etat, r.duree), (Etat::Arretee, Some(1.5)));
    }
}
