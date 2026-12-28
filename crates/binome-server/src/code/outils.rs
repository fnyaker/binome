//! Les outils MCP de la carte Code : `fichiers_modifies_par_humain`,
//! `propositions`, `repondre_proposition`, `reserver_fichier` et
//! `liberer_fichier`.

use std::sync::Arc;

use binome_langue::tr;
use binome_store::versions::{EtatProposition, Genre, Note};
use serde_json::{Value, json};

use super::propositions::Decision;
use super::{Code, reserves};
use crate::mcp::{num_arg, opt_text_arg, text_arg};

/// Au plus autant de fichiers dans une liste donnée à un agent.
const MAX_LISTE: usize = 50;
/// La raison d'une réservation, en caractères.
const MAX_RAISON: usize = 120;

pub(crate) fn tool_list() -> Vec<Value> {
    vec![
        json!({
            "name": "fichiers_modifies_par_humain",
            "description": tr!("Les fichiers que l'humain a changés depuis ton tour précédent : relis-les avant d'y écrire, et garde ce qu'il a fait."),
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "propositions",
            "description": tr!("Les changements que l'humain te propose et qui attendent ta réponse."),
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "repondre_proposition",
            "description": tr!("Réponds à un changement que l'humain te propose. « appliquer » : Binome l'écrit dans le fichier, fusionné avec ce qui a changé depuis (ne l'écris pas toi-même). « refuser » : rien n'est écrit ; dis pourquoi dans « message »."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "number", "description": tr!("Le numéro de la proposition.") },
                    "decision": { "type": "string", "enum": ["appliquer", "refuser"] },
                    "message": { "type": "string", "description": tr!("Un mot à l'humain.") }
                },
                "required": ["id", "decision"]
            }
        }),
        json!({
            "name": "reserver_fichier",
            "description": tr!("Dis aux autres agents que tu travailles sur ces fichiers ou dossiers (un dossier vaut pour tout ce qu'il contient). Refusé si un autre agent en tient déjà un. Rien n'est verrouillé, mais celui qui y écrit quand même est signalé. Réserve avant un travail qui dure, et libère dès que tu as fini."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "chemins": { "type": "array", "items": { "type": "string" }, "minItems": 1, "description": tr!("Relatifs au projet : src/a.rs, docs/.") },
                    "pourquoi": { "type": "string", "description": tr!("Ce que tu y fais, en quelques mots.") }
                },
                "required": ["chemins"]
            }
        }),
        json!({
            "name": "liberer_fichier",
            "description": tr!("Rends aux autres agents ce que tu avais réservé. Sans « chemins » : tout."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "chemins": { "type": "array", "items": { "type": "string" } }
                }
            }
        }),
    ]
}

/// Une liste de fichiers changés, une ligne chacun.
fn liste(notes: &[Note]) -> String {
    let mut lignes: Vec<String> = notes
        .iter()
        .take(MAX_LISTE)
        .map(|n| {
            let genre = match n.genre {
                Genre::Cree => tr!("créé"),
                Genre::Modifie => tr!("modifié"),
                Genre::Supprime => tr!("supprimé"),
            };
            let dehors = if n.dehors {
                tr!(", hors de Binome")
            } else {
                ""
            };
            format!("- {} ({genre}{dehors})", n.chemin)
        })
        .collect();
    if notes.len() > MAX_LISTE {
        lignes.push(tr!("- … et {} autres", notes.len() - MAX_LISTE));
    }
    lignes.join("\n")
}

/// Ce qu'un agent lit au début de son tour ; `None` : rien n'a changé.
pub(crate) fn avis(notes: &[Note]) -> Option<String> {
    (!notes.is_empty()).then(|| {
        tr!(
            "[Binome] Fichiers changés par l'humain depuis ton dernier tour (relis-les avant d'y toucher) :\n{}",
            liste(notes)
        )
    })
}

impl Code {
    /// Ce que l'humain a changé depuis le dernier tour de l'agent, qui en
    /// commence un.
    pub(crate) fn nouveautes(&self, agent: &str) -> Vec<Note> {
        self.avec(|h| Ok(h.nouveautes(agent)?)).unwrap_or_default()
    }
}

/// L'argument `chemins`, comme le projet nomme ses fichiers.
fn chemins(args: &Value) -> Result<Vec<String>, String> {
    let liste = match &args["chemins"] {
        Value::Null => return Ok(Vec::new()),
        Value::Array(l) => l,
        _ => return Err(tr!("« chemins » est une liste.").into()),
    };
    let bruts: Option<Vec<&str>> = liste.iter().map(Value::as_str).collect();
    reserves::chemins(&bruts.ok_or(tr!("« chemins » est une liste de textes."))?)
}

fn repondre(
    code: &Code,
    (agent, nom): (&str, &str),
    outil: &str,
    args: &Value,
) -> Result<String, String> {
    match outil {
        "reserver_fichier" => {
            let chemins = chemins(args)?;
            if chemins.is_empty() {
                return Err(tr!("Argument manquant : chemins.").into());
            }
            let pourquoi = opt_text_arg(args, "pourquoi")?.unwrap_or_default();
            let pourquoi: String = pourquoi.trim().chars().take(MAX_RAISON).collect();
            code.reserver((agent, nom), &chemins, &pourquoi)?;
            Ok(tr!("Réservé : {}.", chemins.join(", ")))
        }
        "liberer_fichier" => {
            let chemins = chemins(args)?;
            Ok(match code.liberer(agent, &chemins).as_slice() {
                [] => tr!("Tu n'avais rien réservé de tel.").into(),
                rendus => tr!("Libéré : {}.", rendus.join(", ")),
            })
        }
        "fichiers_modifies_par_humain" => {
            let notes = code
                .avec(|h| Ok(h.relire_nouveautes(agent)?))
                .map_err(|e| e.texte())?;
            Ok(match notes.as_slice() {
                [] => tr!("L'humain n'a changé aucun fichier depuis ton tour précédent.").into(),
                n => liste(n),
            })
        }
        "propositions" => {
            let toutes = code.propositions().map_err(|e| e.texte())?;
            let lignes: Vec<String> = toutes
                .iter()
                .filter(|p| p.agent == agent && p.etat == EtatProposition::Attente)
                .map(|p| {
                    let d = super::fusion::difference(
                        p.base.as_deref().unwrap_or_default(),
                        &p.texte,
                        2000,
                    );
                    format!(
                        "n° {} : {} (+{} −{}) {}\n{d}",
                        p.id, p.chemin, p.plus, p.moins, p.commentaire
                    )
                })
                .collect();
            Ok(if lignes.is_empty() {
                tr!("Aucune proposition n'attend ta réponse.").into()
            } else {
                lignes.join("\n\n")
            })
        }
        _ => {
            let id = num_arg(args, "id")?.ok_or(tr!("Argument manquant : id."))?;
            let decision = match text_arg(args, "decision")? {
                "appliquer" => Decision::Appliquer,
                "refuser" => Decision::Refuser,
                _ => return Err(tr!("« decision » vaut appliquer ou refuser.").into()),
            };
            let mot = opt_text_arg(args, "message")?.unwrap_or_default();
            let p = code
                .repondre(agent, id as i64, decision, mot)
                .map_err(|e| e.texte())?;
            Ok(match decision {
                Decision::Appliquer => tr!(
                    "Proposition n° {} appliquée : « {} » est à jour, relis-le avant d'y toucher.",
                    p.id,
                    p.chemin
                ),
                Decision::Refuser => tr!("Proposition n° {} refusée.", p.id),
            })
        }
    }
}

/// Répond à l'outil `nom` s'il est d'ici.
pub(crate) async fn call(
    code: &Arc<Code>,
    (agent, nom): (&str, &str),
    outil: &str,
    args: &Value,
) -> Option<Result<String, String>> {
    if !tool_list().iter().any(|t| t["name"] == outil) {
        return None;
    }
    let (code, args) = (Arc::clone(code), args.clone());
    let (agent, nom, outil) = (agent.to_string(), nom.to_string(), outil.to_string());
    let tache = tokio::task::spawn_blocking(move || repondre(&code, (&agent, &nom), &outil, &args));
    Some(tache.await.unwrap_or_else(|e| Err(e.to_string())))
}

#[cfg(test)]
mod tests;
