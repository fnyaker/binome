//! Les cadres et le rangement du canevas (voir `docs/reperes.md` § 2 et 3) :
//! les outils `creer_cadre`, `modifier_cadre` et `ranger`, et la route par
//! laquelle l'humain range. Les règles sont dans `binome_core::cadres`.

use axum::Json;
use axum::extract::{Path, State};
use binome_core::cadres::{self, Quoi};
use binome_core::protocol::Version;
use binome_core::schema::kind;
use binome_core::{Actor, CoreError, ops};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::chat::canvas::{avertir_recouvrement, element_or_error, resolve_canvas, whole};
use crate::chat::securite::ARCHIVED_TOOL_TEXT;
use crate::mcp::{opt_text_arg, text_arg};
use crate::modeles::humain;
use crate::room::Room;
use crate::{ApiError, AppState};

/// Au plus autant d'éléments nommés dans un appel.
const MAX_IDS: usize = 500;

/// Les outils des cadres, tels que les agents les lisent.
pub(crate) fn tool_list() -> Vec<Value> {
    let canevas = json!({ "type": "string", "description": "Le canevas : son id ou son nom ; le canevas principal par défaut." });
    let ids = |description: &str| json!({ "type": "array", "items": { "type": "string" }, "description": description });
    vec![
        json!({
            "name": "creer_cadre",
            "description": "Crée un cadre titré autour d'éléments d'un même canevas, pour les grouper : il les entoure sans les déplacer. Sans élément, un cadre vide à la première place libre. Un cadre n'en contient pas d'autre.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "titre": { "type": "string", "description": "Le titre du cadre." },
                    "elements": ids("Les ids des éléments à grouper (voir lire_canevas)."),
                    "canevas": canevas
                },
                "required": ["titre"]
            }
        }),
        json!({
            "name": "modifier_cadre",
            "description": "Change un cadre : son titre, le plier (il ne montre plus que son titre ; ses cartes continuent de marcher) ou le déplier, y ajouter des éléments du même canevas (il s'agrandit pour les tenir), en retirer. modifier_element le déplace avec son contenu ; supprimer_element l'efface et garde ses éléments.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "L'id du cadre." },
                    "titre": { "type": "string", "description": "Son nouveau titre." },
                    "plie": { "type": "boolean", "description": "Vrai : plié ; faux : déplié." },
                    "ajouter": ids("Les ids des éléments à y mettre."),
                    "retirer": ids("Les ids des éléments à en sortir ; ils ne bougent pas.")
                },
                "required": ["id"]
            }
        }),
        json!({
            "name": "ranger",
            "description": "Aligne des éléments en rangées, dans l'ordre de lecture, sans changer leur taille ni couvrir les autres. Donne un cadre, des éléments ou un canevas ; rien : le canevas principal. Ce qui est dans un cadre y reste. Ne range le travail de l'humain que s'il le demande.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "cadre": { "type": "string", "description": "L'id d'un cadre : son contenu se range et il se serre autour." },
                    "elements": ids("Les ids des éléments à ranger."),
                    "canevas": canevas
                }
            }
        }),
    ]
}

/// Exécute l'outil `name` ; `None` si ce n'est pas un outil des cadres.
pub(crate) fn call(
    room: &Room,
    agent_id: &str,
    name: &str,
    args: &Value,
) -> Option<Result<String, String>> {
    let f = match name {
        "creer_cadre" => creer,
        "modifier_cadre" => modifier,
        "ranger" => ranger,
        _ => return None,
    };
    Some(
        room.chat()
            .caller(agent_id)
            .and_then(|(_, acteur)| f(room, &acteur, args)),
    )
}

/// Un argument facultatif fait d'une liste d'ids.
fn ids_arg(args: &Value, cle: &str) -> Result<Vec<String>, String> {
    let invalide = || format!("Argument « {cle} » invalide (liste d'ids attendue).");
    match &args[cle] {
        Value::Null => Ok(Vec::new()),
        Value::Array(l) if l.len() > MAX_IDS => Err(format!(
            "Argument « {cle} » : {MAX_IDS} éléments au plus par appel."
        )),
        Value::Array(l) => l
            .iter()
            .map(|v| v.as_str().map(String::from).ok_or_else(invalide))
            .collect(),
        _ => Err(invalide()),
    }
}

/// Le même message d'erreur que les autres outils pour un id inconnu.
fn verifier_ids(room: &Room, ids: &[String]) -> Result<(), String> {
    ids.iter()
        .try_for_each(|id| element_or_error(room, id).map(|_| ()))
}

fn verifier_cadre(room: &Room, id: &str) -> Result<(), String> {
    match element_or_error(room, id)?.kind.as_str() {
        kind::CADRE => Ok(()),
        _ => Err(format!("L'élément {id} n'est pas un cadre.")),
    }
}

/// Ce qui a empêché d'écrire, en une phrase.
fn cause(e: anyhow::Error) -> String {
    match e.downcast::<CoreError>() {
        Ok(CoreError::Refus(texte)) => texte,
        Ok(e) => format!("Modification impossible : {e}"),
        Err(e) => format!("Modification impossible : {e}"),
    }
}

fn compter(n: usize) -> String {
    format!("{n} élément{}", if n > 1 { "s" } else { "" })
}

fn creer(room: &Room, acteur: &Actor, args: &Value) -> Result<String, String> {
    let titre = text_arg(args, "titre")?.trim();
    let elements = ids_arg(args, "elements")?;
    let voulu = opt_text_arg(args, "canevas")?;
    verifier_ids(room, &elements)?;
    let canevas = match (elements.first(), voulu) {
        // Le canevas des éléments, si l'agent n'en nomme pas un autre.
        (Some(id), None) => element_or_error(room, id)?.canvas,
        _ => room.read(|doc| resolve_canvas(doc, voulu))?,
    };
    let id = room
        .edit(acteur, "cadre ajouté", |doc| {
            cadres::creer(doc, &canevas, titre, &elements)
        })
        .map_err(cause)?;
    room.read(|doc| {
        let e = ops::element_info(doc, &id).map_err(|e| e.to_string())?;
        Ok(format!(
            "Cadre {id} créé sur « {} » avec {} : en ({}, {}), {}×{}.{}",
            ops::canvas_name(doc, &canevas).unwrap_or_default(),
            compter(cadres::contenu(doc, &id).len()),
            whole(e.x),
            whole(e.y),
            whole(e.w),
            whole(e.h),
            avertir_recouvrement(doc, &id)
        ))
    })
}

fn modifier(room: &Room, acteur: &Actor, args: &Value) -> Result<String, String> {
    let id = text_arg(args, "id")?;
    let titre = opt_text_arg(args, "titre")?;
    let plie = match &args["plie"] {
        Value::Null => None,
        Value::Bool(b) => Some(*b),
        _ => return Err("Argument « plie » invalide (vrai ou faux attendu).".into()),
    };
    let (ajoutes, retires) = (ids_arg(args, "ajouter")?, ids_arg(args, "retirer")?);
    if titre.is_none() && plie.is_none() && ajoutes.is_empty() && retires.is_empty() {
        return Err("Rien à modifier : donne titre, plie, ajouter ou retirer.".into());
    }
    verifier_cadre(room, id)?;
    verifier_ids(room, &ajoutes)?;
    verifier_ids(room, &retires)?;
    let dedans: Vec<String> = room.read(|d| {
        let l = cadres::contenu(d, id);
        l.into_iter().map(|e| e.id).collect()
    });
    if let Some(e) = retires.iter().find(|e| !dedans.contains(e)) {
        return Err(format!("L'élément {e} n'est pas dans ce cadre."));
    }
    room.edit(acteur, "cadre modifié", |doc| {
        // Ce qui peut être refusé d'abord : rien n'est alors écrit.
        cadres::ajouter(doc, id, &ajoutes)?;
        cadres::retirer(doc, &retires)?;
        if let Some(t) = titre {
            ops::set_element_text(doc, id, t.trim())?;
        }
        plie.map_or(Ok(()), |p| cadres::plier(doc, id, p))
    })
    .map_err(cause)?;
    room.read(|doc| {
        let e = ops::element_info(doc, id).map_err(|e| e.to_string())?;
        Ok(format!(
            "Cadre {id} modifié : « {} », {}{}, en ({}, {}), {}×{}.",
            e.text,
            compter(cadres::contenu(doc, id).len()),
            if e.plie { ", plié" } else { "" },
            whole(e.x),
            whole(e.y),
            whole(e.w),
            whole(e.h),
        ))
    })
}

/// Ce qu'une demande désigne : `cadre`, `elements` ou `canevas`, un seul.
struct Demande {
    cadre: Option<String>,
    elements: Option<Vec<String>>,
    canevas: Option<String>,
}

/// Range, en une seule écriture ; rend ce qui a bougé et les versions autour.
fn faire(
    room: &Room,
    acteur: &Actor,
    d: &Demande,
) -> Result<(Vec<String>, Vec<Version>, Vec<Version>), String> {
    let donnes = [d.cadre.is_some(), d.elements.is_some(), d.canevas.is_some()];
    if donnes.iter().filter(|d| **d).count() > 1 {
        return Err("Donne un cadre, des éléments ou un canevas, un seul des trois.".into());
    }
    let canevas;
    let quoi = if let Some(id) = &d.cadre {
        verifier_cadre(room, id)?;
        Quoi::Cadre(id)
    } else if let Some(ids) = &d.elements {
        verifier_ids(room, ids)?;
        Quoi::Elements(ids)
    } else {
        canevas = room.read(|doc| resolve_canvas(doc, d.canevas.as_deref()))?;
        Quoi::Canevas(&canevas)
    };
    room.edit_entre(acteur, "rangement", |doc| cadres::ranger(doc, quoi))
        .map_err(cause)
}

fn ranger(room: &Room, acteur: &Actor, args: &Value) -> Result<String, String> {
    let texte = |cle: &str| opt_text_arg(args, cle).map(|t| t.map(String::from));
    let d = Demande {
        cadre: texte("cadre")?,
        elements: match args["elements"] {
            Value::Null => None,
            _ => Some(ids_arg(args, "elements")?),
        },
        canevas: texte("canevas")?,
    };
    let (bouges, ..) = faire(room, acteur, &d)?;
    Ok(match bouges.len() {
        0 => "Tout est déjà rangé.".into(),
        1 => "Rangé : 1 élément déplacé.".into(),
        n => format!("Rangé : {n} éléments déplacés."),
    })
}

#[derive(Deserialize)]
pub(crate) struct DemandeRanger {
    cadre: Option<String>,
    elements: Option<Vec<String>>,
    canevas: Option<String>,
}

/// `POST /api/projects/{id}/ranger { cadre? | elements? | canevas? }` : l'humain
/// range ; rend `{ elements, avant, apres }`, de quoi l'annuler d'un geste.
pub(crate) async fn ranger_humain(
    State(s): State<AppState>,
    Path(projet): Path<String>,
    Json(d): Json<DemandeRanger>,
) -> Result<Json<Value>, ApiError> {
    let room = s.room(&projet)?;
    if room.lecture_seule() || room.chat().is_archived() {
        return Err(ApiError::Forbidden(ARCHIVED_TOOL_TEXT.into()));
    }
    let d = Demande {
        cadre: d.cadre,
        elements: d.elements,
        canevas: d.canevas,
    };
    let (elements, avant, apres) = faire(&room, &humain(), &d).map_err(ApiError::BadRequest)?;
    Ok(Json(
        json!({ "elements": elements, "avant": avant, "apres": apres }),
    ))
}
