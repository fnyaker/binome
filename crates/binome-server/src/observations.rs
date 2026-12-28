//! Observer un élément : les outils MCP `observer_element`,
//! `ne_plus_observer` et `lister_observations`, et le déclenchement d'une
//! observation quand l'humain a fini de modifier ce qu'elle regarde.
//!
//! Une observation est rangée dans le document du projet (synchronisée,
//! visible sur l'élément, retirable par l'humain). Chaque modification de
//! l'humain qui la touche réarme son minuteur : elle se déclenche après son
//! délai sans nouvelle modification. Les règles sont dans `docs/notifier.md`.

use std::collections::HashSet;
use std::time::Duration;

use binome_core::bus::{self, Evenement};
use binome_core::changes::{self, Change};
use binome_core::loro::{LoroDoc, VersionVector};
use binome_core::observations::{self, NOTIFY, Observation, SUBAGENT};
use binome_core::schema::kind;
use binome_core::{Actor, ops};
use serde_json::Value;

use crate::chat::Instance;
use crate::chat::canvas::{element_or_error, resolve_canvas};
use crate::chat::subagents::SousAgent;
use crate::mcp::{num_arg, opt_text_arg, text_arg};
use crate::notifier::REREAD;
use crate::room::Room;

/// Bornes de l'argument `delai`, en secondes.
const MIN_DELAY_S: f64 = 0.1;
const MAX_DELAY_S: f64 = 3600.0;
/// Longueur du texte d'un élément dans `lister_observations`.
const SHORT: usize = 60;

/// La clé du point et du minuteur d'une observation.
fn key(id: &str) -> String {
    format!("observation:{id}")
}

/// Exécute l'outil d'observation `name` ; `None` si ce n'en est pas un.
pub(crate) fn call(
    room: &Room,
    qui: &Instance,
    name: &str,
    args: &Value,
) -> Option<Result<String, String>> {
    Some(match name {
        "observer_element" => observe(room, qui, args),
        "ne_plus_observer" => text_arg(args, "id").and_then(|id| unobserve(room, qui, id)),
        "lister_observations" => list(room, qui),
        _ => return None,
    })
}

/// Un texte facultatif : absent, nul ou blanc → `None`.
fn opt_filled<'a>(args: &'a Value, key: &str) -> Result<Option<&'a str>, String> {
    Ok(opt_text_arg(args, key)?
        .map(str::trim)
        .filter(|t| !t.is_empty()))
}

fn observe(room: &Room, qui: &Instance, args: &Value) -> Result<String, String> {
    let element = opt_filled(args, "id")?;
    let canvas = opt_filled(args, "canevas")?;
    let sujet = opt_filled(args, "sujet")?;
    let donnes = [element, canvas, sujet]
        .iter()
        .filter(|x| x.is_some())
        .count();
    if donnes != 1 {
        return Err("Donne id (un élément), canevas ou sujet : un seul des trois.".into());
    }
    let action = text_arg(args, "action")?.trim();
    if action != NOTIFY && action != SUBAGENT {
        return Err(format!(
            "Action inconnue : « {action} ». Choisis notifier ou sous_agent."
        ));
    }
    let delay_ms = match num_arg(args, "delai")? {
        None => None,
        Some(s) if (MIN_DELAY_S..=MAX_DELAY_S).contains(&s) => Some((s * 1000.0).round() as u64),
        Some(_) => {
            return Err("Argument « delai » invalide : entre 0,1 et 3600 secondes.".into());
        }
    };
    let instruction = opt_filled(args, "consigne")?;
    let base = opt_filled(args, "base")?;
    let (_, actor) = room.chat().caller(qui)?;
    // Ce qu'on observe doit exister (un sujet, lui, peut ne pas encore avoir
    // été publié).
    let (element, canvas, sujet) = match (element, canvas, sujet) {
        (Some(id), _, _) => {
            element_or_error(room, id)?;
            (Some(id.to_string()), None, None)
        }
        (None, None, Some(s)) => (None, None, Some(bus::verifier_sujet(s)?)),
        (None, reference, _) => (
            None,
            Some(room.read(|d| resolve_canvas(d, reference))?),
            None,
        ),
    };
    let base = if action == SUBAGENT {
        let base =
            base.ok_or("Donne base : le nom d'un agent dupliquable (voir lister_agents).")?;
        Some(room.chat().check_spawn(qui, base)?)
    } else {
        None
    };
    let existing = room.read(observations::list).into_iter().find(|o| {
        o.agent == qui.cle() && o.element == element && o.canvas == canvas && o.sujet == sujet
    });
    let observation = Observation {
        id: existing
            .as_ref()
            .map_or_else(binome_core::new_id, |o| o.id.clone()),
        agent: qui.cle(),
        agent_name: actor.name.trim().to_string(),
        element,
        canvas,
        sujet,
        action: action.to_string(),
        instruction: instruction.map(String::from),
        base: base.clone(),
        delay_ms,
    };
    let now = room
        .edit(&actor, "observation ajoutée", |doc| {
            observations::put(doc, &observation)?;
            Ok(doc.oplog_frontiers())
        })
        .map_err(|e| format!("Observation impossible : {e}"))?;
    if existing.is_none() {
        match observation.sujet {
            // Un sujet compte ses événements à partir de maintenant.
            Some(_) => room.set_bus_point(&key(&observation.id), room.bus_horloge()),
            None => room.set_point(&key(&observation.id), &now),
        }
    }
    let target = room.read(|d| target_label(d, &observation));
    let what = match &base {
        Some(base) => format!("un sous-agent copie de « {base} » sera créé"),
        None => "tu recevras un message".into(),
    };
    let quand = match observation.sujet {
        Some(_) => "il sera publié",
        None => "l'humain aura fini ses modifications",
    };
    Ok(format!(
        "Tu observes {target} (observation {}) : {what} quand {quand} (délai : {}).",
        observation.id,
        delay_label(room, &observation)
    ))
}

/// Le délai d'une observation en mots : le sien, ou « réglage » et sa valeur.
fn delay_label(room: &Room, o: &Observation) -> String {
    match o.delay_ms {
        Some(ms) => seconds(ms),
        None => format!(
            "réglage, {}",
            seconds(u64::from(
                room.chat().observation_delay(&Instance::de_cle(&o.agent))
            ))
        ),
    }
}

/// Des millisecondes en secondes, à la française : `0,4 s`, `2 s`.
fn seconds(ms: u64) -> String {
    format!("{} s", (ms as f64 / 1000.0).to_string().replace('.', ","))
}

/// Ce qu'observe une observation, en mots : « la note X », « le portail X »,
/// « le canevas « Nom » (id X) » ; « l'élément X » s'il n'existe plus.
fn target_label(doc: &LoroDoc, o: &Observation) -> String {
    if let Some(sujet) = &o.sujet {
        return format!("le sujet « {sujet} »");
    }
    if let Some(id) = &o.element {
        return match ops::element_info(doc, id) {
            Ok(e) if e.kind == kind::PORTAL => format!("le portail {id}"),
            Ok(e) if e.kind == kind::CADRE => format!("le cadre {id}"),
            Ok(_) => format!("la note {id}"),
            Err(_) => format!("l'élément {id}"),
        };
    }
    let id = o.canvas.as_deref().unwrap_or_default();
    let name = ops::canvas_name(doc, id).unwrap_or_else(|_| id.to_string());
    format!("le canevas « {name} » (id {id})")
}

fn unobserve(room: &Room, qui: &Instance, reference: &str) -> Result<String, String> {
    let (_, actor) = room.chat().caller(qui)?;
    let reference = reference.trim();
    let all = room.read(observations::list);
    let found = all.iter().find(|o| o.id == reference).or_else(|| {
        all.iter().find(|o| {
            o.agent == qui.cle()
                && [&o.element, &o.canvas, &o.sujet]
                    .iter()
                    .any(|x| x.as_deref() == Some(reference))
        })
    });
    let Some(o) = found else {
        return Err(format!(
            "Observation introuvable : « {reference} ». Utilise lister_observations pour voir les tiennes."
        ));
    };
    if o.agent != qui.cle() {
        return Err(format!(
            "L'observation {} est celle de {} : tu ne peux retirer que les tiennes.",
            o.id,
            agent_name(room, o)
        ));
    }
    room.edit(&actor, "observation retirée", |doc| {
        observations::remove(doc, &o.id)
    })
    .map_err(|e| format!("Retrait impossible : {e}"))?;
    room.forget_observation(&o.id);
    Ok(format!("Observation {} retirée.", o.id))
}

/// Le nom actuel de l'agent qui observe, ou celui de la demande.
fn agent_name(room: &Room, o: &Observation) -> String {
    room.chat()
        .project()
        .and_then(|p| {
            p.agents
                .into_iter()
                .find(|a| a.id == Instance::de_cle(&o.agent).agent())
        })
        .map_or_else(|| o.agent_name.clone(), |a| a.name.trim().to_string())
}

fn list(room: &Room, qui: &Instance) -> Result<String, String> {
    room.chat().caller(qui)?;
    let all = room.read(observations::list);
    if all.is_empty() {
        return Ok("(aucune observation)".into());
    }
    let lines: Vec<String> = all
        .iter()
        .map(|o| {
            let (target, text) = room.read(|d| {
                let text = o
                    .element
                    .as_ref()
                    .and_then(|id| ops::element_info(d, id).ok())
                    .map(|e| format!(" {}", short(&e.text)));
                (target_label(d, o), text.unwrap_or_default())
            });
            let me = if o.agent == qui.cle() { " (toi)" } else { "" };
            let action = match (&o.base, o.action.as_str()) {
                (Some(base), SUBAGENT) => format!("sous-agent copie de « {base} »"),
                _ => NOTIFY.to_string(),
            };
            let mut line = format!(
                "- {} : {target}{text}, par {}{me} → {action}, délai {}",
                o.id,
                agent_name(room, o),
                delay_label(room, o)
            );
            if let Some(instruction) = &o.instruction {
                line.push_str(&format!(", consigne : {}", short(instruction)));
            }
            line
        })
        .collect();
    Ok(lines.join("\n"))
}

/// Un texte court sur une ligne, entre guillemets.
fn short(text: &str) -> String {
    let line = text.replace("\r\n", "\n").replace('\n', " / ");
    let cut: String = line.chars().take(SHORT).collect();
    let more = if line.chars().count() > SHORT {
        "…"
    } else {
        ""
    };
    format!("« {cut}{more} »")
}

/// Le changement concerne-t-il ce qu'observe l'observation ?
fn concerns(o: &Observation, c: &Change) -> bool {
    if let Some(id) = &o.element {
        return &c.id == id;
    }
    let canvas = o.canvas.as_deref();
    [&c.before, &c.after]
        .into_iter()
        .flatten()
        .any(|e| Some(e.canvas.as_str()) == canvas)
}

impl Room {
    /// L'humain vient de modifier le document (de `before` à `after`) : les
    /// observations qui regardent un élément touché, ou son canevas, attendent
    /// à nouveau le calme.
    pub(crate) fn human_edited(&self, before: &VersionVector, after: &VersionVector) {
        let engine = self.engine_peers.lock().unwrap().clone();
        let found = self.read(|doc| {
            let touched = changes::touched(doc, before, after, &|p| engine.contains(&p));
            if touched.is_empty() {
                return None;
            }
            let mut canvases = HashSet::new();
            // Un élément supprimé ou qui change de canevas : on ne sait pas
            // d'où il vient sans relire l'historique ; les observations de
            // canevas se réarment, le calcul au déclenchement tranchera.
            let mut unknown = false;
            for (id, touch) in &touched {
                match ops::element_info(doc, id) {
                    Ok(e) => {
                        canvases.insert(e.canvas);
                    }
                    Err(_) => unknown = true,
                }
                unknown |= touch.fields.contains("canvas");
            }
            Some((touched, canvases, unknown, observations::list(doc)))
        });
        let Some((touched, canvases, unknown, all)) = found else {
            return;
        };
        for o in all {
            let hit = match (&o.element, &o.canvas) {
                (Some(id), _) => touched.contains_key(id),
                (None, Some(canvas)) => unknown || canvases.contains(canvas),
                (None, None) => false,
            };
            if hit {
                self.arm(&o);
            }
        }
    }

    /// Un événement de ce sujet vient d'être publié : ses observations
    /// attendent à nouveau le calme.
    pub(crate) fn sujet_publie(&self, sujet: &str) {
        for o in self.read(observations::list) {
            if o.sujet.as_deref() == Some(sujet) {
                self.arm(&o);
            }
        }
    }

    /// Le point d'une observation de sujet : l'horodatage du dernier
    /// événement qu'elle a envoyé (0 : aucun).
    fn bus_point(&self, key: &str) -> u64 {
        self.journal()
            .notify_point(key)
            .ok()
            .flatten()
            .and_then(|b| <[u8; 8]>::try_from(b.as_slice()).ok())
            .map_or(0, u64::from_be_bytes)
    }

    pub(crate) fn set_bus_point(&self, key: &str, horodatage: u64) {
        if let Err(e) = self
            .journal()
            .set_notify_point(key, &horodatage.to_be_bytes())
        {
            tracing::warn!("point d'observation non enregistré : {e}");
        }
    }

    /// Le sujet a été publié puis le calme est revenu : l'observation envoie
    /// le nombre d'événements depuis son dernier déclenchement et le dernier.
    fn fire_topic(&self, o: &Observation, sujet: &str) {
        let id = o.id.as_str();
        let point = self.bus_point(&key(id));
        let recus: Vec<Evenement> = self
            .bus
            .lock()
            .unwrap()
            .lire(Some(sujet), Some(point), usize::MAX)
            .into_iter()
            .cloned()
            .collect();
        let Some(dernier) = recus.last() else {
            return;
        };
        let chat = self.chat();
        let observer = agent_name(self, o);
        let combien = match recus.len() {
            1 => "un événement".to_string(),
            n => format!("{n} événements"),
        };
        let resume = format!(
            "Le dernier, de {} ({}, horodatage {}) :\n{}",
            dernier.de.nom,
            self.read(|d| crate::bus::portee_en_mots(d, dernier)),
            dernier.horodatage,
            crate::bus::court(&dernier.donnees)
        );
        let relire = format!("Lis-les avec lire_evenements (sujet « {sujet} », depuis {point}).");
        let fin = dernier.horodatage;
        match (o.action.as_str(), &o.base) {
            (SUBAGENT, Some(base)) => {
                let mission = format!(
                    "{}\n\nLe sujet « {sujet} » a reçu {combien} (observation {id} de {observer}).\n\n{resume}\n\n{relire}\n\nRends compte à {observer} avec ecrire dans ce canal.",
                    o.instruction
                        .as_deref()
                        .unwrap_or("Regarde ces événements.")
                );
                self.spawn_for(o, base, &mission);
                self.set_bus_point(&key(id), fin);
            }
            _ => {
                let mut text = format!(
                    "@{observer} Observation {id} : le sujet « {sujet} » a reçu {combien}.\n\n{resume}\n\n"
                );
                if let Some(instruction) = &o.instruction {
                    text.push_str(&format!("Consigne : {instruction}\n\n"));
                }
                text.push_str(&relire);
                if chat.deliver(&Actor::system(), &text, &[Instance::de_cle(&o.agent)]) {
                    self.set_bus_point(&key(id), fin);
                }
            }
        }
    }

    /// Crée le sous-agent d'une observation, et le retient (un seul
    /// déclenchement en cours) ; un refus est dit dans le fil.
    fn spawn_for(&self, o: &Observation, base: &str, mission: &str) {
        let chat = self.chat();
        let observateur = Instance::de_cle(&o.agent);
        match chat.tool_spawn(
            &observateur,
            base,
            SousAgent {
                mission: Some(mission),
                ..Default::default()
            },
        ) {
            Ok(_) => {
                let sub = chat.project().and_then(|p| {
                    p.agents
                        .into_iter()
                        .rfind(|a| a.spawned_by.as_deref() == Some(observateur.agent()))
                });
                if let Some(sub) = sub {
                    self.spawned.lock().unwrap().insert(o.id.clone(), sub.id);
                }
            }
            Err(e) => chat.say_system(&format!(
                "L'observation {} de {} n'a pas pu créer de sous-agent : {e}",
                o.id,
                agent_name(self, o)
            )),
        }
    }

    /// (Ré)arme le minuteur d'une observation.
    fn arm(&self, o: &Observation) {
        let ms = o.delay_ms.unwrap_or_else(|| {
            u64::from(self.chat().observation_delay(&Instance::de_cle(&o.agent)))
        });
        let me = self.me.clone();
        let id = o.id.clone();
        self.calme
            .rearm(&key(&o.id), Duration::from_millis(ms), move || {
                if let Some(room) = me.upgrade() {
                    room.fire(&id);
                }
            });
    }

    /// Une observation retirée : plus de minuteur, plus de point.
    pub(crate) fn forget_observation(&self, id: &str) {
        self.calme.cancel(&key(id));
        self.forget_point(&key(id));
        self.spawned.lock().unwrap().remove(id);
    }

    /// L'humain a fini : l'observation envoie les changements de ce qu'elle
    /// regarde depuis son dernier déclenchement. Un projet archivé ou arrêté
    /// d'urgence, ou un agent qui a quitté le projet, ne déclenche rien ; un
    /// déclenchement encore en cours (l'agent ou le sous-agent travaille)
    /// fait attendre à nouveau.
    fn fire(&self, id: &str) {
        let Some(o) = self.read(|d| observations::get(d, id)) else {
            self.forget_observation(id);
            return;
        };
        let chat = self.chat();
        if chat.is_archived() || chat.is_halted() {
            return;
        }
        // L'agent a quitté le projet : personne à prévenir.
        let present = chat.project().is_some_and(|p| {
            p.agents
                .iter()
                .any(|a| a.id == Instance::de_cle(&o.agent).agent())
        });
        if !present {
            return;
        }
        let busy = match o.action.as_str() {
            SUBAGENT => self
                .spawned
                .lock()
                .unwrap()
                .get(id)
                .is_some_and(|sub| chat.is_busy(sub)),
            _ => chat.est_occupee(&Instance::de_cle(&o.agent)),
        };
        if busy {
            self.arm(&o);
            return;
        }
        if let Some(sujet) = &o.sujet {
            self.fire_topic(&o, sujet);
            return;
        }
        let (all, now) = self.changes_since(&key(id));
        let changes: Vec<Change> = all.into_iter().filter(|c| concerns(&o, c)).collect();
        if changes.is_empty() {
            self.set_point(&key(id), &now);
            return;
        }
        let target = self.read(|d| target_label(d, &o));
        let observer = agent_name(self, &o);
        let described = changes::describe(&changes);
        match (o.action.as_str(), &o.base) {
            (SUBAGENT, Some(base)) => {
                let mission = format!(
                    "{}\n\nL'humain a fini de modifier {target} (observation {id} de {observer}) :\n\n{described}\n\nRends compte à {observer} avec ecrire dans ce canal.",
                    o.instruction
                        .as_deref()
                        .unwrap_or("Regarde ces changements de l'humain.")
                );
                self.spawn_for(&o, base, &mission);
                self.set_point(&key(id), &now);
            }
            _ => {
                let mut text = format!(
                    "@{observer} Observation {id} : l'humain a fini de modifier {target}.\n\n{described}\n\n"
                );
                if let Some(instruction) = &o.instruction {
                    text.push_str(&format!("Consigne : {instruction}\n\n"));
                }
                text.push_str(REREAD);
                if chat.deliver(&Actor::system(), &text, &[Instance::de_cle(&o.agent)]) {
                    self.set_point(&key(id), &now);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_read_in_seconds_the_french_way() {
        assert_eq!(seconds(1000), "1 s");
        assert_eq!(seconds(400), "0,4 s");
        assert_eq!(seconds(1500), "1,5 s");
        assert_eq!(seconds(250), "0,25 s");
    }

    #[test]
    fn short_texts_are_cut_at_sixty_characters() {
        let exact = "a".repeat(60);
        assert_eq!(short(&exact), format!("« {exact} »"));
        assert_eq!(short(&format!("{exact}b")), format!("« {exact}… »"));
        assert_eq!(short("a\r\nb\nc"), "« a / b / c »");
    }
}
