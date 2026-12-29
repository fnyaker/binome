//! Le bus d'événements des cartes côté moteur (voir `docs/cartes.md`, § 12) :
//! la publication par une carte (`binome.emettre`) ou par un agent
//! (`publier_evenement`), son routage par le WebSocket, la dernière valeur
//! d'un sujet (gardée dans le journal du projet) et les outils MCP
//! `publier_evenement`, `lire_evenements`, `lister_sujets`, `guide_echanges`
//! et `appeler_carte` (voir `docs/echanges.md`). Le calcul
//! (portées, routage, schémas, débit) est dans `binome_core::bus`.

use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use binome_core::bus::{self, Bus, Evenement, Portee, Source};
use binome_core::cartes::Carte;
use binome_core::loro::LoroDoc;
use binome_core::ops;
use binome_core::protocol::ServerMsg;
use binome_langue::{tr, trn};
use binome_store::Journal;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::chat::canvas::resolve_canvas;
use crate::chat::flux::PREFIXE;
use crate::mcp::{opt_text_arg, text_arg};
use crate::room::{ENGINE_CONN, Room};

/// Longueur d'une donnée citée dans les réponses aux agents.
const COURT: usize = 500;
/// `lire_evenements` : 20 événements par défaut, 100 au plus.
const LIRE_DEFAUT: usize = 20;
const LIRE_MAX: u64 = 100;
/// Une carte relit au plus tant d'événements passés d'un sujet.
const PASSES_MAX: usize = 1000;
/// Le délai d'une question, en millisecondes : par défaut, et ses bornes.
const DELAI_DEFAUT: u64 = 10_000;
const DELAI_BORNES: std::ops::RangeInclusive<u64> = 100..=60_000;

/// Un refus du bus ; sa sorte donne le statut HTTP de la route d'une carte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Refus {
    /// Sujet, portée ou donnée invalides (400).
    Invalide(String),
    /// Le manifeste ne déclare pas le sujet (403).
    Interdit(String),
    /// Trop d'événements (429).
    Debit(String),
    /// Personne n'a répondu à la question à temps (504).
    SansReponse(String),
    /// La carte interrogée a répondu par une erreur (502).
    Echec(String),
}

impl Refus {
    pub(crate) fn texte(self) -> String {
        match self {
            Refus::Invalide(t)
            | Refus::Interdit(t)
            | Refus::Debit(t)
            | Refus::SansReponse(t)
            | Refus::Echec(t) => t,
        }
    }
}

/// Qui publie : une carte, ou un agent (son id et son nom).
pub(crate) enum Auteur<'a> {
    Carte(&'a Carte),
    Agent {
        id: &'a str,
        nom: &'a str,
    },
    /// Une étape « Publier » d'un flux.
    Flux {
        id: &'a str,
        nom: &'a str,
    },
}

/// Les questions posées qui attendent leur réponse, par horodatage.
#[derive(Default)]
pub(crate) struct Questions(Mutex<HashMap<u64, Question>>);

struct Question {
    sujet: String,
    reponse: oneshot::Sender<Result<Value, String>>,
}

/// Retire la question quand on cesse de l'attendre, répondue ou non.
struct Attente<'a>(&'a Questions, u64);

impl Drop for Attente<'_> {
    fn drop(&mut self) {
        self.0.0.lock().unwrap().remove(&self.1);
    }
}

/// Maintenant, en millisecondes depuis 1970.
fn maintenant_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Le bus d'un projet qui s'ouvre : les dernières valeurs du journal.
pub(crate) fn charger(journal: &Journal) -> Bus {
    let dernieres = journal.bus_dernieres().unwrap_or_default();
    Bus::charger(
        dernieres
            .iter()
            .filter_map(|j| serde_json::from_str::<Evenement>(j).ok()),
    )
}

/// Une donnée en JSON sur une ligne, coupée à 500 caractères (`…`).
pub(crate) fn court(v: &Value) -> String {
    let texte = v.to_string();
    match texte.char_indices().nth(COURT) {
        Some((at, _)) => format!("{}…", &texte[..at]),
        None => texte,
    }
}

/// Où va un événement, en mots : « projet » ou « canevas « Nom » ».
pub(crate) fn portee_en_mots(doc: &LoroDoc, e: &Evenement) -> String {
    match &e.canevas {
        None => tr!("projet").into(),
        Some(id) => tr!(
            "canevas « {} »",
            ops::canvas_name(doc, id).unwrap_or_else(|_| id.clone())
        ),
    }
}

/// « aucune carte ne le reçoit », « 1 carte le reçoit », « 2 cartes le reçoivent ».
fn recues(n: usize) -> String {
    match n {
        0 => tr!("aucune carte ne le reçoit").into(),
        n => trn!(n, "{n} carte le reçoit", "{n} cartes le reçoivent"),
    }
}

impl Room {
    /// Publie un événement : vérifie le sujet, le manifeste, la portée, le
    /// débit et les schémas, puis le range (dernière valeur, historique,
    /// journal), l'envoie par le WebSocket avec les cartes qui le reçoivent
    /// et réarme les observations de son sujet. Rend l'événement et le
    /// nombre de cartes qui le reçoivent.
    pub(crate) fn publier(
        &self,
        auteur: Auteur,
        sujet: &str,
        donnees: Value,
        portee: Option<&str>,
    ) -> Result<(Evenement, usize), Refus> {
        self.publier_ou_demander(auteur, sujet, donnees, portee, None)
    }

    /// Pose une question aux cartes qui écoutent `sujet` et attend la première
    /// réponse, `delai` millisecondes au plus.
    pub(crate) async fn appeler(
        &self,
        auteur: Auteur<'_>,
        sujet: &str,
        donnees: Value,
        portee: Option<&str>,
        delai: Option<u64>,
    ) -> Result<Value, Refus> {
        let delai = delai.unwrap_or(DELAI_DEFAUT);
        if !DELAI_BORNES.contains(&delai) {
            return Err(Refus::Invalide(
                tr!("Le délai d'une question va de 100 à 60000 millisecondes.").into(),
            ));
        }
        let (tx, rx) = oneshot::channel();
        let (e, _) = self.publier_ou_demander(auteur, sujet, donnees, portee, Some(tx))?;
        let _attente = Attente(&self.questions, e.horodatage);
        match tokio::time::timeout(Duration::from_millis(delai), rx).await {
            Ok(Ok(Ok(v))) => Ok(v),
            Ok(Ok(Err(erreur))) => Err(Refus::Echec(erreur)),
            _ => Err(Refus::SansReponse(tr!(
                "Pas de réponse à « {} » après {} s : la carte qui y répond (binome.repondre) doit être affichée dans Binome.",
                e.sujet,
                delai as f64 / 1000.0
            ))),
        }
    }

    /// La réponse d'une carte à la question `appel`. `false` : une autre a
    /// déjà répondu, ou personne n'attend plus.
    pub(crate) fn repondre(
        &self,
        c: &Carte,
        appel: u64,
        reponse: Result<Value, String>,
    ) -> Result<bool, Refus> {
        let mut questions = self.questions.0.lock().unwrap();
        let Some(q) = questions.get(&appel) else {
            return Ok(false);
        };
        if !c.manifeste.ecoute_sujet(&q.sujet) {
            return Err(Refus::Interdit(tr!(
                "La carte n'écoute pas « {} » : ajoute-le à manifeste.ecoute.",
                q.sujet
            )));
        }
        let q = questions.remove(&appel);
        Ok(q.is_some_and(|q| q.reponse.send(reponse).is_ok()))
    }

    fn publier_ou_demander(
        &self,
        auteur: Auteur,
        sujet: &str,
        donnees: Value,
        portee: Option<&str>,
        question: Option<oneshot::Sender<Result<Value, String>>>,
    ) -> Result<(Evenement, usize), Refus> {
        let sujet = bus::verifier_sujet(sujet).map_err(Refus::Invalide)?;
        let (de, nom_portee, canevas, reglage) = match auteur {
            Auteur::Carte(c) => {
                if !c.manifeste.publie_sujet(&sujet) {
                    return Err(Refus::Interdit(tr!(
                        "La carte n'a pas le droit de publier « {sujet} » : ajoute-le à manifeste.publie."
                    )));
                }
                let portee = Portee::de_carte(portee, &sujet);
                let canevas = match &portee {
                    Portee::Canevas => Some(c.element.canvas.clone()),
                    Portee::Projet => None,
                    Portee::Id(id) => {
                        if self.read(|d| ops::canvas_name(d, id)).is_err() {
                            return Err(Refus::Invalide(tr!("Canevas introuvable : « {id} ».")));
                        }
                        Some(id.clone())
                    }
                };
                let de = Source {
                    id: format!("carte:{}", c.element.id),
                    nom: tr!("carte « {} »", c.element.text.trim()),
                };
                (de, portee.nom().to_string(), canevas, c.createur.clone())
            }
            Auteur::Agent { id, nom } | Auteur::Flux { id, nom } => {
                // Il n'a pas de canevas : tout le projet par défaut.
                let portee = portee.map(str::trim).filter(|p| !p.is_empty());
                let canevas = match portee.map(|p| Portee::lire(Some(p))) {
                    None | Some(Portee::Projet) => None,
                    Some(Portee::Canevas) => {
                        let qui = if id.starts_with(PREFIXE) {
                            tr!("Un flux")
                        } else {
                            tr!("Un agent")
                        };
                        return Err(Refus::Invalide(tr!(
                            "{qui} n'a pas de canevas : donne la portée projet, ou l'id ou le nom d'un canevas."
                        )));
                    }
                    Some(Portee::Id(r)) => Some(
                        self.read(|d| resolve_canvas(d, Some(&r)))
                            .map_err(Refus::Invalide)?,
                    ),
                };
                let de = Source {
                    id: id.to_string(),
                    nom: nom.trim().to_string(),
                };
                let nom_portee = canevas.clone().unwrap_or_else(|| "projet".into());
                (de, nom_portee, canevas, Some(id.to_string()))
            }
        };
        let max = self.chat().bus_rate(reglage.as_deref());
        let t = maintenant_ms();
        if !self.bus.lock().unwrap().permis(&de.id, t, max) {
            return Err(Refus::Debit(tr!(
                "Trop d'événements : {max} par seconde au plus."
            )));
        }
        let cartes = self.read(bus::cartes_du_projet);
        let publieur = de
            .id
            .strip_prefix("carte:")
            .and_then(|id| cartes.iter().find(|c| c.element.id == id));
        bus::verifier_donnees(&cartes, &sujet, canevas.as_deref(), publieur, &donnees)
            .map_err(Refus::Invalide)?;
        let mut destinataires: Vec<String> =
            bus::destinataires(&cartes, &sujet, canevas.as_deref())
                .iter()
                .map(|c| c.element.id.clone())
                .collect();
        let appel = question.is_some();
        if appel {
            // Une carte ne se répond pas à elle-même.
            destinataires.retain(|id| publieur.is_none_or(|p| &p.element.id != id));
            if destinataires.is_empty() {
                return Err(Refus::SansReponse(tr!(
                    "Aucune carte ne répond à « {sujet} » : il en faut une qui l'écoute (manifeste.ecoute) et y répond (binome.repondre)."
                )));
            }
        }
        let evenement = {
            let mut b = self.bus.lock().unwrap();
            let e = Evenement {
                sujet,
                donnees,
                de,
                portee: nom_portee,
                canevas,
                horodatage: b.horodatage(t),
                appel,
            };
            b.ranger(e.clone());
            e
        };
        if let Some(reponse) = question {
            // Avant l'envoi : une réponse immédiate trouve la question.
            let q = Question {
                sujet: evenement.sujet.clone(),
                reponse,
            };
            let mut questions = self.questions.0.lock().unwrap();
            questions.insert(evenement.horodatage, q);
        } else {
            self.garder_derniere(&evenement);
        }
        let n = destinataires.len();
        let pour = destinataires.clone();
        self.broadcast_json(
            ENGINE_CONN,
            &ServerMsg::Bus {
                evenement: evenement.clone(),
                cartes: destinataires,
            },
        );
        self.evenement_pour_backends(&evenement, &cartes, &pour);
        self.sujet_publie(&evenement.sujet);
        self.evenement_pour_flux(&evenement);
        Ok((evenement, n))
    }

    /// Écrit la dernière valeur d'un sujet dans le journal du projet.
    fn garder_derniere(&self, evenement: &Evenement) {
        let enregistre = serde_json::to_string(evenement)
            .map_err(|e| e.to_string())
            .and_then(|j| {
                self.journal()
                    .bus_ecrire_derniere(&evenement.sujet, evenement.canevas.as_deref(), &j)
                    .map_err(|e| e.to_string())
            });
        if let Err(e) = enregistre {
            tracing::warn!("dernière valeur du bus non enregistrée : {e}");
        }
    }

    /// Ce qu'une carte voit d'un sujet qu'elle écoute : sa dernière valeur,
    /// et ses `nombre` derniers événements. Ce que son schéma refuse ne lui
    /// est pas donné.
    pub(crate) fn sujet_pour(
        &self,
        c: &Carte,
        sujet: &str,
        nombre: usize,
    ) -> Result<(Option<Evenement>, Vec<Evenement>), Refus> {
        let sujet = bus::verifier_sujet(sujet).map_err(Refus::Invalide)?;
        let Some(declare) = c.manifeste.ecoute.iter().find(|s| s.nom == sujet) else {
            return Err(Refus::Interdit(tr!(
                "La carte n'écoute pas « {sujet} » : ajoute-le à manifeste.ecoute."
            )));
        };
        let bus = self.bus.lock().unwrap();
        let derniere = bus.derniere(&sujet, &c.element.canvas).cloned();
        let passes = bus.passes(&sujet, &c.element.canvas, nombre.min(PASSES_MAX));
        let passes: Vec<Evenement> = passes.into_iter().cloned().collect();
        drop(bus);
        let schema = declare.schema.as_ref().and_then(|s| bus::compiler(s).ok());
        let convient =
            |e: &Evenement| -> bool { schema.as_ref().is_none_or(|s| s.is_valid(&e.donnees)) };
        Ok((
            derniere.filter(convient),
            passes.into_iter().filter(convient).collect(),
        ))
    }

    /// La dernière valeur d'un sujet pour la carte `carte` (voir
    /// [`Room::sujet_pour`]) ; une erreur en texte.
    pub fn bus_derniere(&self, carte: &str, sujet: &str) -> Result<Option<Evenement>, String> {
        let c = self
            .read(|d| binome_core::cartes::lire(d, carte))
            .map_err(|_| tr!("Carte introuvable : « {carte} »."))?;
        self.sujet_pour(&c, sujet, 0)
            .map(|(derniere, _)| derniere)
            .map_err(Refus::texte)
    }

    /// Le dernier horodatage donné par le bus du projet (0 : aucun).
    pub fn bus_horloge(&self) -> u64 {
        self.bus.lock().unwrap().horloge()
    }
}

/// Les outils du bus, avec le schéma de leurs arguments.
pub(crate) fn tool_list() -> Vec<Value> {
    let sujet = json!({ "type": "string", "description": tr!("Le sujet (projet/brochage, curseur…), sans espace.") });
    vec![
        json!({
            "name": "guide_echanges",
            "description": tr!("À lire avant d'écrire des cartes qui communiquent : la façon standard d'échanger en temps réel entre cartes (canal partagé, événements, question et réponse), les types de données, et les sujets déjà utilisés dans le projet."),
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "publier_evenement",
            "description": tr!("Publie un événement sur le bus des cartes : les cartes qui écoutent ce sujet (manifeste.ecoute) le reçoivent, et il devient la dernière valeur du sujet. La donnée doit respecter les schémas que les cartes déclarent pour ce sujet."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "sujet": sujet,
                    "donnees": { "description": tr!("La donnée (toute valeur JSON, 64 Kio au plus).") },
                    "portee": { "type": "string", "description": tr!("projet (par défaut : tous les canevas), ou l'id ou le nom d'un canevas.") }
                },
                "required": ["sujet"]
            }
        }),
        json!({
            "name": "lire_evenements",
            "description": tr!("Les derniers événements du bus des cartes, le plus ancien d'abord : horodatage, sujet, portée, auteur et donnée."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "sujet": sujet,
                    "depuis": { "type": "integer", "description": tr!("Seulement ceux publiés après cet horodatage (millisecondes).") },
                    "nombre": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
                }
            }
        }),
        json!({
            "name": "lister_sujets",
            "description": tr!("Les sujets du bus des cartes : les cartes qui les publient et les écoutent (avec leur type), et leur dernière valeur."),
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "appeler_carte",
            "description": tr!("Pose une question aux cartes qui répondent à un sujet (binome.repondre) et rend la première réponse. La carte doit être affichée chez l'humain."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "sujet": sujet,
                    "donnees": { "description": tr!("La question (toute valeur JSON).") },
                    "portee": { "type": "string", "description": tr!("projet (par défaut), ou l'id ou le nom d'un canevas.") },
                    "delai": { "type": "integer", "minimum": 100, "maximum": 60000, "default": 10000, "description": tr!("Le temps d'attente, en millisecondes.") }
                },
                "required": ["sujet"]
            }
        }),
    ]
}

/// Exécute l'outil du bus `name` ; `None` si ce n'en est pas un.
pub(crate) fn call(
    room: &Room,
    agent_id: &str,
    name: &str,
    args: &Value,
) -> Option<Result<String, String>> {
    Some(match name {
        "guide_echanges" => guide(room, agent_id),
        "publier_evenement" => publier(room, agent_id, args),
        "lire_evenements" => lire(room, agent_id, args),
        "lister_sujets" => lister(room, agent_id),
        _ => return None,
    })
}

fn guide(room: &Room, agent_id: &str) -> Result<String, String> {
    Ok(tr!(
        "{}\n\nSujets de ce projet :\n{}",
        bus::guide(),
        lister(room, agent_id)?
    ))
}

/// `appeler_carte` : à part de [`call`], car il attend.
pub(crate) async fn appeler_carte(
    room: &Room,
    agent_id: &str,
    args: &Value,
) -> Result<String, String> {
    let (_, actor) = room.chat().caller(agent_id)?;
    let sujet = text_arg(args, "sujet")?;
    let portee = opt_text_arg(args, "portee")?;
    let delai = match args.get("delai") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_u64().ok_or(tr!(
            "Argument « delai » invalide (des millisecondes, entier, attendu)."
        ))?),
    };
    let donnees = args.get("donnees").cloned().unwrap_or(Value::Null);
    let auteur = Auteur::Agent {
        id: agent_id,
        nom: &actor.name,
    };
    let reponse = room
        .appeler(auteur, sujet, donnees, portee, delai)
        .await
        .map_err(Refus::texte)?;
    Ok(tr!("Réponse : {reponse}"))
}

fn publier(room: &Room, agent_id: &str, args: &Value) -> Result<String, String> {
    let (_, actor) = room.chat().caller(agent_id)?;
    let sujet = text_arg(args, "sujet")?;
    let portee = opt_text_arg(args, "portee")?;
    let donnees = args.get("donnees").cloned().unwrap_or(Value::Null);
    let auteur = Auteur::Agent {
        id: agent_id,
        nom: &actor.name,
    };
    let (e, n) = room
        .publier(auteur, sujet, donnees, portee)
        .map_err(Refus::texte)?;
    Ok(tr!(
        "Événement « {} » publié ({}, horodatage {}) : {}.",
        e.sujet,
        room.read(|d| portee_en_mots(d, &e)),
        e.horodatage,
        recues(n)
    ))
}

fn lire(room: &Room, agent_id: &str, args: &Value) -> Result<String, String> {
    room.chat().caller(agent_id)?;
    let sujet = opt_text_arg(args, "sujet")?
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let depuis = match args.get("depuis") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_u64().ok_or(tr!(
            "Argument « depuis » invalide (un horodatage en millisecondes, entier, attendu)."
        ))?),
    };
    let nombre = match args.get("nombre") {
        None | Some(Value::Null) => LIRE_DEFAUT,
        Some(v) => v
            .as_u64()
            .filter(|n| (1..=LIRE_MAX).contains(n))
            .ok_or(tr!("Argument « nombre » invalide : de 1 à 100."))? as usize,
    };
    Ok(decrire_evenements(room, sujet, depuis, nombre))
}

/// Les événements d'après `depuis`, comme les rend `lire_evenements`.
pub(crate) fn depuis(room: &Room, depuis: Option<u64>, nombre: usize) -> String {
    decrire_evenements(room, None, depuis, nombre)
}

fn decrire_evenements(
    room: &Room,
    sujet: Option<&str>,
    depuis: Option<u64>,
    nombre: usize,
) -> String {
    let liste: Vec<Evenement> = room
        .bus
        .lock()
        .unwrap()
        .lire(sujet, depuis, nombre)
        .into_iter()
        .cloned()
        .collect();
    if liste.is_empty() {
        return tr!("(aucun événement)").into();
    }
    let lignes: Vec<String> = room.read(|d| {
        liste
            .iter()
            .map(|e| {
                tr!(
                    "- {} · {} · {} · de {} : {}",
                    e.horodatage,
                    e.sujet,
                    portee_en_mots(d, e),
                    e.de.nom,
                    court(&e.donnees)
                )
            })
            .collect()
    });
    lignes.join("\n")
}

/// Une carte dans `lister_sujets` : « carte « Titre » (id, type table) », ou
/// « avec schéma » pour un schéma à elle.
fn carte_en_mots(c: &Carte, sujet: &bus::Sujet) -> String {
    let avec = match (sujet.type_echange(), &sujet.schema) {
        (Some(t), _) => tr!(", type {t}"),
        (None, Some(_)) => tr!(", avec schéma").into(),
        (None, None) => String::new(),
    };
    tr!(
        "carte « {} » ({}{avec})",
        c.element.text.trim(),
        c.element.id
    )
}

fn lister(room: &Room, agent_id: &str) -> Result<String, String> {
    room.chat().caller(agent_id)?;
    let cartes = room.read(bus::cartes_du_projet);
    let dernieres: Vec<Evenement> = room.bus.lock().unwrap().dernieres().cloned().collect();
    let mut sujets = BTreeSet::new();
    for c in &cartes {
        for s in c.manifeste.publie.iter().chain(&c.manifeste.ecoute) {
            sujets.insert(s.nom.clone());
        }
    }
    sujets.extend(dernieres.iter().map(|e| e.sujet.clone()));
    if sujets.is_empty() {
        return Ok(tr!("(aucun sujet)").into());
    }
    let qui = |sujet: &str, publie: bool| -> Vec<String> {
        cartes
            .iter()
            .filter_map(|c| {
                let liste = if publie {
                    &c.manifeste.publie
                } else {
                    &c.manifeste.ecoute
                };
                liste
                    .iter()
                    .find(|s| s.nom == sujet)
                    .map(|s| carte_en_mots(c, s))
            })
            .collect()
    };
    let mut lignes = Vec::new();
    room.read(|d| {
        for sujet in &sujets {
            lignes.push(format!("- {sujet}"));
            let (publient, ecoutent) = (qui(sujet, true), qui(sujet, false));
            if !publient.is_empty() {
                lignes.push(tr!("  publié par : {}", publient.join(", ")));
            }
            if !ecoutent.is_empty() {
                lignes.push(tr!("  écouté par : {}", ecoutent.join(", ")));
            }
            for e in dernieres.iter().filter(|e| &e.sujet == sujet) {
                lignes.push(tr!(
                    "  dernière valeur ({}, horodatage {}, de {}) : {}",
                    portee_en_mots(d, e),
                    e.horodatage,
                    e.de.nom,
                    court(&e.donnees)
                ));
            }
        }
    });
    Ok(lignes.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_no_one_waits_for_is_forgotten() {
        let questions = Questions::default();
        let (reponse, _suite) = oneshot::channel();
        let q = Question {
            sujet: "projet/x".into(),
            reponse,
        };
        questions.0.lock().unwrap().insert(7, q);
        let attente = Attente(&questions, 7);
        assert_eq!(questions.0.lock().unwrap().len(), 1);
        drop(attente);
        assert!(questions.0.lock().unwrap().is_empty());
    }

    #[test]
    fn data_is_cut_at_five_hundred_characters() {
        assert_eq!(court(&json!({ "a": 1 })), "{\"a\":1}");
        let exact = "a".repeat(498);
        assert_eq!(
            court(&json!(exact)),
            format!("\"{exact}\""),
            "500 avec les guillemets"
        );
        let plus = "a".repeat(499);
        assert_eq!(court(&json!(plus)), format!("\"{plus}…"));
    }

    #[test]
    fn the_number_of_cards_is_said_in_words() {
        assert_eq!(recues(0), "aucune carte ne le reçoit");
        assert_eq!(recues(1), "1 carte le reçoit");
        assert_eq!(recues(3), "3 cartes le reçoivent");
    }

    #[test]
    fn a_refusal_gives_its_text() {
        for r in [
            Refus::Invalide("a".into()),
            Refus::Interdit("a".into()),
            Refus::Debit("a".into()),
        ] {
            assert_eq!(r.texte(), "a");
        }
    }

    #[test]
    fn the_scope_is_said_in_words() {
        let doc = LoroDoc::new();
        ops::init_project(&doc, "p").unwrap();
        let (sub, _) = ops::create_subcanvas(&doc, "root", "Firmware", 0.0, 0.0).unwrap();
        let mut e = Evenement {
            sujet: "s".into(),
            donnees: Value::Null,
            de: Source {
                id: "a1".into(),
                nom: "A".into(),
            },
            portee: "projet".into(),
            canevas: None,
            horodatage: 1,
            appel: false,
        };
        assert_eq!(portee_en_mots(&doc, &e), "projet");
        e.canevas = Some(sub);
        assert_eq!(portee_en_mots(&doc, &e), "canevas « Firmware »");
        e.canevas = Some("parti".into());
        assert_eq!(portee_en_mots(&doc, &e), "canevas « parti »");
    }
}
