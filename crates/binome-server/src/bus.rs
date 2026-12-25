//! Le bus d'événements des cartes côté moteur (voir `docs/cartes.md`, § 12) :
//! la publication par une carte (`binome.emettre`) ou par un agent
//! (`publier_evenement`), son routage par le WebSocket, la dernière valeur
//! d'un sujet (gardée dans le journal du projet) et les outils MCP
//! `publier_evenement`, `lire_evenements` et `lister_sujets`. Le calcul
//! (portées, routage, schémas, débit) est dans `binome_core::bus`.

use std::collections::BTreeSet;
use std::time::{SystemTime, UNIX_EPOCH};

use binome_core::bus::{self, Bus, Evenement, Portee, Source};
use binome_core::cartes::Carte;
use binome_core::loro::LoroDoc;
use binome_core::ops;
use binome_core::protocol::ServerMsg;
use binome_store::Journal;
use serde_json::{Value, json};

use crate::chat::canvas::resolve_canvas;
use crate::chat::flux::PREFIXE;
use crate::mcp::{opt_text_arg, text_arg};
use crate::room::{ENGINE_CONN, Room};

/// Longueur d'une donnée citée dans les réponses aux agents.
const COURT: usize = 500;
/// `lire_evenements` : 20 événements par défaut, 100 au plus.
const LIRE_DEFAUT: usize = 20;
const LIRE_MAX: u64 = 100;

/// Un refus du bus ; sa sorte donne le statut HTTP de la route d'une carte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Refus {
    /// Sujet, portée ou donnée invalides (400).
    Invalide(String),
    /// Le manifeste ne déclare pas le sujet (403).
    Interdit(String),
    /// Trop d'événements (429).
    Debit(String),
}

impl Refus {
    pub(crate) fn texte(self) -> String {
        match self {
            Refus::Invalide(t) | Refus::Interdit(t) | Refus::Debit(t) => t,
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
        None => "projet".into(),
        Some(id) => format!(
            "canevas « {} »",
            ops::canvas_name(doc, id).unwrap_or_else(|_| id.clone())
        ),
    }
}

/// « aucune carte ne le reçoit », « 1 carte le reçoit », « 2 cartes le reçoivent ».
fn recues(n: usize) -> String {
    match n {
        0 => "aucune carte ne le reçoit".into(),
        1 => "1 carte le reçoit".into(),
        n => format!("{n} cartes le reçoivent"),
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
        let sujet = bus::verifier_sujet(sujet).map_err(Refus::Invalide)?;
        let (de, nom_portee, canevas, reglage) = match auteur {
            Auteur::Carte(c) => {
                if !c.manifeste.publie_sujet(&sujet) {
                    return Err(Refus::Interdit(format!(
                        "La carte n'a pas le droit de publier « {sujet} » : ajoute-le à manifeste.publie."
                    )));
                }
                let portee = Portee::lire(portee);
                let canevas = match &portee {
                    Portee::Canevas => Some(c.element.canvas.clone()),
                    Portee::Projet => None,
                    Portee::Id(id) => {
                        if self.read(|d| ops::canvas_name(d, id)).is_err() {
                            return Err(Refus::Invalide(format!(
                                "Canevas introuvable : « {id} »."
                            )));
                        }
                        Some(id.clone())
                    }
                };
                let de = Source {
                    id: format!("carte:{}", c.element.id),
                    nom: format!("carte « {} »", c.element.text.trim()),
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
                            "Un flux"
                        } else {
                            "Un agent"
                        };
                        return Err(Refus::Invalide(format!(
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
            return Err(Refus::Debit(format!(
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
        let destinataires: Vec<String> = bus::destinataires(&cartes, &sujet, canevas.as_deref())
            .iter()
            .map(|c| c.element.id.clone())
            .collect();
        let evenement = {
            let mut b = self.bus.lock().unwrap();
            let e = Evenement {
                sujet,
                donnees,
                de,
                portee: nom_portee,
                canevas,
                horodatage: b.horodatage(t),
            };
            b.ranger(e.clone());
            e
        };
        let enregistre = serde_json::to_string(&evenement)
            .map_err(|e| e.to_string())
            .and_then(|j| {
                self.journal()
                    .bus_ecrire_derniere(&evenement.sujet, evenement.canevas.as_deref(), &j)
                    .map_err(|e| e.to_string())
            });
        if let Err(e) = enregistre {
            tracing::warn!("dernière valeur du bus non enregistrée : {e}");
        }
        let n = destinataires.len();
        self.broadcast_json(
            ENGINE_CONN,
            &ServerMsg::Bus {
                evenement: evenement.clone(),
                cartes: destinataires,
            },
        );
        self.sujet_publie(&evenement.sujet);
        self.evenement_pour_flux(&evenement);
        Ok((evenement, n))
    }

    /// La dernière valeur d'un sujet qu'une carte écoute, pour son canevas ;
    /// une valeur que son schéma refuse ne lui est pas donnée.
    pub(crate) fn derniere_pour(&self, c: &Carte, sujet: &str) -> Result<Option<Evenement>, Refus> {
        let sujet = bus::verifier_sujet(sujet).map_err(Refus::Invalide)?;
        let Some(declare) = c.manifeste.ecoute.iter().find(|s| s.nom == sujet) else {
            return Err(Refus::Interdit(format!(
                "La carte n'écoute pas « {sujet} » : ajoute-le à manifeste.ecoute."
            )));
        };
        let e = self
            .bus
            .lock()
            .unwrap()
            .derniere(&sujet, &c.element.canvas)
            .cloned();
        Ok(e.filter(|e| {
            declare
                .schema
                .as_ref()
                .is_none_or(|s| bus::valider(s, &e.donnees).is_ok())
        }))
    }

    /// La dernière valeur d'un sujet pour la carte `carte` (voir
    /// [`Room::derniere_pour`]) ; une erreur en texte.
    pub fn bus_derniere(&self, carte: &str, sujet: &str) -> Result<Option<Evenement>, String> {
        let c = self
            .read(|d| binome_core::cartes::lire(d, carte))
            .map_err(|_| format!("Carte introuvable : « {carte} »."))?;
        self.derniere_pour(&c, sujet).map_err(Refus::texte)
    }

    /// Le dernier horodatage donné par le bus du projet (0 : aucun).
    pub fn bus_horloge(&self) -> u64 {
        self.bus.lock().unwrap().horloge()
    }
}

/// Les outils du bus, avec le schéma de leurs arguments.
pub(crate) fn tool_list() -> Vec<Value> {
    let sujet = json!({ "type": "string", "description": "Le sujet (projet/brochage, curseur…), sans espace." });
    vec![
        json!({
            "name": "publier_evenement",
            "description": "Publie un événement sur le bus des cartes : les cartes qui écoutent ce sujet (manifeste.ecoute) le reçoivent, et il devient la dernière valeur du sujet. La donnée doit respecter les schémas que les cartes déclarent pour ce sujet.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "sujet": sujet,
                    "donnees": { "description": "La donnée (toute valeur JSON, 64 Kio au plus)." },
                    "portee": { "type": "string", "description": "projet (par défaut : tous les canevas), ou l'id ou le nom d'un canevas." }
                },
                "required": ["sujet"]
            }
        }),
        json!({
            "name": "lire_evenements",
            "description": "Les derniers événements du bus des cartes, le plus ancien d'abord : horodatage, sujet, portée, auteur et donnée.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "sujet": sujet,
                    "depuis": { "type": "integer", "description": "Seulement ceux publiés après cet horodatage (millisecondes)." },
                    "nombre": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
                }
            }
        }),
        json!({
            "name": "lister_sujets",
            "description": "Les sujets du bus des cartes : les cartes qui les publient et les écoutent (avec ou sans schéma), et leur dernière valeur.",
            "inputSchema": { "type": "object", "properties": {} }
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
        "publier_evenement" => publier(room, agent_id, args),
        "lire_evenements" => lire(room, agent_id, args),
        "lister_sujets" => lister(room, agent_id),
        _ => return None,
    })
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
    Ok(format!(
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
        Some(v) => Some(v.as_u64().ok_or(
            "Argument « depuis » invalide (un horodatage en millisecondes, entier, attendu).",
        )?),
    };
    let nombre = match args.get("nombre") {
        None | Some(Value::Null) => LIRE_DEFAUT,
        Some(v) => v
            .as_u64()
            .filter(|n| (1..=LIRE_MAX).contains(n))
            .ok_or("Argument « nombre » invalide : de 1 à 100.")? as usize,
    };
    let liste: Vec<Evenement> = room
        .bus
        .lock()
        .unwrap()
        .lire(sujet, depuis, nombre)
        .into_iter()
        .cloned()
        .collect();
    if liste.is_empty() {
        return Ok("(aucun événement)".into());
    }
    let lignes: Vec<String> = room.read(|d| {
        liste
            .iter()
            .map(|e| {
                format!(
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
    Ok(lignes.join("\n"))
}

/// Une carte dans `lister_sujets` : « carte « Titre » (id, avec schéma) ».
fn carte_en_mots(c: &Carte, schema: bool) -> String {
    let avec = if schema { ", avec schéma" } else { "" };
    format!(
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
        return Ok("(aucun sujet)".into());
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
                    .map(|s| carte_en_mots(c, s.schema.is_some()))
            })
            .collect()
    };
    let mut lignes = Vec::new();
    room.read(|d| {
        for sujet in &sujets {
            lignes.push(format!("- {sujet}"));
            for (publie, verbe) in [(true, "publié"), (false, "écouté")] {
                let liste = qui(sujet, publie);
                if !liste.is_empty() {
                    lignes.push(format!("  {verbe} par : {}", liste.join(", ")));
                }
            }
            for e in dernieres.iter().filter(|e| &e.sujet == sujet) {
                lignes.push(format!(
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
        };
        assert_eq!(portee_en_mots(&doc, &e), "projet");
        e.canevas = Some(sub);
        assert_eq!(portee_en_mots(&doc, &e), "canevas « Firmware »");
        e.canevas = Some("parti".into());
        assert_eq!(portee_en_mots(&doc, &e), "canevas « parti »");
    }
}
