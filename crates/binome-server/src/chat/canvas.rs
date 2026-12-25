//! Les outils MCP du canevas : lire l'arbre des canevas et leur contenu,
//! ajouter une note, modifier ou supprimer un élément, créer un sous-canevas.
//!
//! Toute modification passe par `Room::edit` au nom de l'agent : elle est
//! journalisée, diffusée en direct à tous les onglets et attribuée. Les règles
//! sont décrites dans `docs/canevas-et-sous-agents.md`.

use std::collections::HashSet;

use binome_core::loro::LoroDoc;
use binome_core::ops::{self, ElementInfo};
use binome_core::protocol::ApprovalKind;
use binome_core::schema::{self, kind};
use serde_json::Value;

use crate::mcp::{num_arg, opt_text_arg, text_arg};
use crate::room::Room;

/// Taille par défaut d'une note.
const NOTE_WIDTH: f64 = 220.0;
const NOTE_HEIGHT: f64 = 140.0;
/// Taille minimale d'un élément, dans chaque sens.
const MIN_SIZE: f64 = 20.0;
/// Espace laissé entre le contenu et un élément placé automatiquement.
const GAP: f64 = 40.0;
/// Largeur d'une rangée d'éléments placés automatiquement : au-delà, on passe
/// à la ligne.
const RANGEE: f64 = 1600.0;

/// Exécute l'outil de canevas `name`. `None` si ce n'est pas un outil de
/// canevas.
pub(crate) fn call(
    room: &Room,
    agent_id: &str,
    name: &str,
    args: &Value,
) -> Option<Result<String, String>> {
    Some(match name {
        "lister_canevas" => caller(room, agent_id).map(|_| room.read(describe_tree)),
        "lire_canevas" => opt_text_arg(args, "canevas").and_then(|canvas| {
            caller(room, agent_id)?;
            room.read(|doc| describe_canvas(doc, canvas))
        }),
        "ajouter_note" => add_note(room, agent_id, args),
        "modifier_element" => modify(room, agent_id, args),
        "creer_sous_canevas" => add_subcanvas(room, agent_id, args),
        _ => return None,
    })
}

/// L'acteur qui appelle, s'il fait encore partie du projet.
fn caller(room: &Room, agent_id: &str) -> Result<binome_core::Actor, String> {
    room.chat().caller(agent_id).map(|(_, actor)| actor)
}

fn add_note(room: &Room, agent_id: &str, args: &Value) -> Result<String, String> {
    let text = text_arg(args, "texte")?;
    let canvas = opt_text_arg(args, "canevas")?;
    let (x, y) = (num_arg(args, "x")?, num_arg(args, "y")?);
    let (w, h) = (num_arg(args, "largeur")?, num_arg(args, "hauteur")?);
    check_size(w)?;
    check_size(h)?;
    let (w, h) = (w.unwrap_or(NOTE_WIDTH), h.unwrap_or(NOTE_HEIGHT));
    let actor = caller(room, agent_id)?;
    let (canvas, canvas_name, x, y) = room.read(|doc| {
        let canvas = resolve_canvas(doc, canvas)?;
        let (x, y) = place(doc, &canvas, x, y, (w, h));
        let name = ops::canvas_name(doc, &canvas).unwrap_or_default();
        Ok::<_, String>((canvas, name, x, y))
    })?;
    let id = room
        .edit(&actor, "note ajoutée", |doc| {
            ops::create_element(doc, &canvas, kind::NOTE, x, y, w, h, text)
        })
        .map_err(|e| format!("Ajout impossible : {e}"))?;
    Ok(format!(
        "Note {id} ajoutée sur « {canvas_name} » en ({}, {}).{}",
        whole(x),
        whole(y),
        room.read(|doc| avertir_recouvrement(doc, &id))
    ))
}

fn modify(room: &Room, agent_id: &str, args: &Value) -> Result<String, String> {
    let id = text_arg(args, "id")?;
    let text = opt_text_arg(args, "texte")?;
    let (x, y) = (num_arg(args, "x")?, num_arg(args, "y")?);
    let (w, h) = (num_arg(args, "largeur")?, num_arg(args, "hauteur")?);
    if text.is_none() && x.is_none() && y.is_none() && w.is_none() && h.is_none() {
        return Err("Rien à modifier : donne texte, x, y, largeur ou hauteur.".into());
    }
    check_size(w)?;
    check_size(h)?;
    let actor = caller(room, agent_id)?;
    let info = element_or_error(room, id)?;
    room.edit(&actor, "élément modifié", |doc| {
        if let Some(text) = text {
            ops::set_element_text(doc, id, text)?;
        }
        if x.is_some() || y.is_some() {
            ops::move_element(doc, id, x.unwrap_or(info.x), y.unwrap_or(info.y))?;
        }
        if w.is_some() || h.is_some() {
            ops::resize_element(doc, id, w.unwrap_or(info.w), h.unwrap_or(info.h))?;
        }
        Ok(())
    })
    .map_err(|e| format!("Modification impossible : {e}"))?;
    if x.or(y).or(w).or(h).is_none() {
        return Ok(format!("Élément {id} modifié."));
    }
    let e = element_or_error(room, id)?;
    Ok(format!(
        "Élément {id} modifié : il est en ({}, {}), {}×{}.{}",
        whole(e.x),
        whole(e.y),
        whole(e.w),
        whole(e.h),
        room.read(|doc| avertir_recouvrement(doc, id))
    ))
}

/// `supprimer_element` : attend l'accord de l'humain selon le mode
/// d'approbation des suppressions (voir `docs/securite.md`).
pub(crate) async fn delete(room: &Room, agent_id: &str, args: &Value) -> Result<String, String> {
    let id = text_arg(args, "id")?;
    let actor = caller(room, agent_id)?;
    let element = element_or_error(room, id)?;
    room.chat()
        .approve(agent_id, ApprovalKind::Delete, &deletion_title(&element))
        .await?;
    room.edit(&actor, "élément supprimé", |doc| {
        ops::delete_element(doc, id)
    })
    .map_err(|e| format!("Suppression impossible : {e}"))?;
    Ok(format!("Élément {id} supprimé."))
}

/// Le titre de la demande de suppression d'un élément.
fn deletion_title(e: &ElementInfo) -> String {
    format!("Supprimer {}", designation(e))
}

/// Un élément tel qu'une demande le nomme : « la note « texte » (id) ».
pub(crate) fn designation(e: &ElementInfo) -> String {
    let what = match e.kind.as_str() {
        kind::PORTAL => "le portail",
        kind::CARTE => "la carte",
        _ => "la note",
    };
    let line = e.text.replace("\r\n", "\n").replace('\n', " / ");
    let short: String = line.chars().take(TITLE_LENGTH).collect();
    let more = if line.chars().count() > TITLE_LENGTH {
        "…"
    } else {
        ""
    };
    format!("{what} « {short}{more} » ({})", e.id)
}

/// Longueur du texte d'un élément dans le titre d'une demande.
const TITLE_LENGTH: usize = 60;

fn add_subcanvas(room: &Room, agent_id: &str, args: &Value) -> Result<String, String> {
    let name = text_arg(args, "nom")?.trim();
    if name.is_empty() {
        return Err("Le nom du sous-canevas est vide.".into());
    }
    let parent = opt_text_arg(args, "parent")?;
    let (x, y) = (num_arg(args, "x")?, num_arg(args, "y")?);
    let actor = caller(room, agent_id)?;
    let (parent, parent_name, x, y) = room.read(|doc| {
        let parent = resolve_canvas(doc, parent)?;
        let (x, y) = place(doc, &parent, x, y, ops::PORTAIL);
        let name = ops::canvas_name(doc, &parent).unwrap_or_default();
        Ok::<_, String>((parent, name, x, y))
    })?;
    let (canvas, portal) = room
        .edit(&actor, "sous-canevas créé", |doc| {
            ops::create_subcanvas(doc, &parent, name, x, y)
        })
        .map_err(|e| format!("Création impossible : {e}"))?;
    Ok(format!(
        "Sous-canevas « {name} » créé (id {canvas}), portail {portal} sur « {parent_name} » en ({}, {}).{}",
        whole(x),
        whole(y),
        room.read(|doc| avertir_recouvrement(doc, &portal))
    ))
}

/// L'élément `id`, ou l'erreur que l'agent lit.
pub(crate) fn element_or_error(room: &Room, id: &str) -> Result<ElementInfo, String> {
    room.read(|doc| ops::element_info(doc, id)).map_err(|_| {
        format!("Élément introuvable : « {id} ». Utilise lire_canevas pour voir les ids.")
    })
}

/// Un nombre sans décimale : les positions et tailles sont arrondies.
pub(crate) fn whole(n: f64) -> String {
    format!("{}", n.round() as i64)
}

/// Une largeur ou une hauteur donnée doit faire au moins [`MIN_SIZE`].
pub(crate) fn check_size(size: Option<f64>) -> Result<(), String> {
    match size {
        Some(s) if s < MIN_SIZE => Err(format!(
            "La largeur et la hauteur doivent faire au moins {MIN_SIZE} pixels."
        )),
        _ => Ok(()),
    }
}

/// Le canevas désigné par son id ou son nom (casse et espaces de bord
/// ignorés) ; `root`, `principal` et « Canevas principal » désignent le
/// canevas principal, comme l'absence de désignation.
pub(crate) fn resolve_canvas(doc: &LoroDoc, reference: Option<&str>) -> Result<String, String> {
    let wanted = reference.map_or("", str::trim);
    if wanted.is_empty() {
        return Ok(schema::ROOT_CANVAS.into());
    }
    let canvases = ops::canvases(doc);
    if let Some((id, _, _)) = canvases.iter().find(|(id, _, _)| id == wanted) {
        return Ok(id.clone());
    }
    let lower = wanted.to_lowercase();
    if ["root", "principal", "canevas principal"].contains(&lower.as_str()) {
        return Ok(schema::ROOT_CANVAS.into());
    }
    canvases
        .into_iter()
        .find(|(_, name, _)| name.trim().to_lowercase() == lower)
        .map(|(id, _, _)| id)
        .ok_or_else(|| {
            format!(
                "Canevas introuvable : « {wanted} ». Utilise lister_canevas pour voir les canevas."
            )
        })
}

/// Les éléments d'un canevas dans l'ordre de lecture : y, puis x.
fn elements_in_reading_order(doc: &LoroDoc, canvas: &str) -> Vec<ElementInfo> {
    let mut infos: Vec<ElementInfo> = ops::elements_of(doc, canvas)
        .iter()
        .filter_map(|id| ops::element_info(doc, id).ok())
        .collect();
    infos.sort_by(|a, b| {
        a.y.total_cmp(&b.y)
            .then(a.x.total_cmp(&b.x))
            .then_with(|| a.id.cmp(&b.id))
    });
    infos
}

/// Où poser un élément de taille `(w, h)` : `x` et `y` donnés sont gardés tels
/// quels ; ce qui manque est la première place libre, en ordre de lecture,
/// dans des rangées de [`RANGEE`] pixels qui partent du coin du contenu. Seul
/// un `x` et un `y` donnés ensemble peuvent recouvrir un élément (voir
/// [`avertir_recouvrement`]). Un canevas vide donne (0, 0).
pub(crate) fn place(
    doc: &LoroDoc,
    canvas: &str,
    x: Option<f64>,
    y: Option<f64>,
    (w, h): (f64, f64),
) -> (f64, f64) {
    let la = elements_in_reading_order(doc, canvas);
    let bord = |f: fn(&ElementInfo) -> f64| la.iter().map(f).reduce(f64::min).unwrap_or(0.0);
    let (gauche, haut) = (bord(|e| e.x), bord(|e| e.y));
    // Une place collée au contenu commence à son coin, à droite d'un élément
    // ou sous lui.
    let candidats = |donne: Option<f64>, debut: f64, fin: fn(&ElementInfo) -> f64| {
        let mut l = donne.map_or_else(
            || {
                let apres = la.iter().map(|e| fin(e) + GAP);
                std::iter::once(debut).chain(apres).collect()
            },
            |v| vec![v],
        );
        l.sort_by(f64::total_cmp);
        l.dedup();
        l
    };
    let xs = candidats(x, gauche, |e| e.x + e.w);
    let ys = candidats(y, haut, |e| e.y + e.h);
    let tient = |cx: f64| x.is_some() || y.is_some() || cx == gauche || cx + w <= gauche + RANGEE;
    let libre = |cx: f64, cy: f64| {
        la.iter()
            .all(|e| !se_touchent((cx, cy, w, h), (e.x, e.y, e.w, e.h), GAP))
    };
    ys.iter()
        .flat_map(|&cy| xs.iter().map(move |&cx| (cx, cy)))
        .find(|&(cx, cy)| tient(cx) && libre(cx, cy))
        // Une place donnée en entier est gardée, même occupée.
        .unwrap_or((xs[0], ys[0]))
}

/// Deux boîtes `(x, y, l, h)` sont à moins de `ecart` l'une de l'autre.
fn se_touchent(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64), ecart: f64) -> bool {
    a.0 < b.0 + b.2 + ecart
        && b.0 < a.0 + a.2 + ecart
        && a.1 < b.1 + b.3 + ecart
        && b.1 < a.1 + a.3 + ecart
}

/// Ce qu'un élément recouvre, dit à l'agent qui vient de le poser ; vide s'il
/// ne recouvre rien.
pub(crate) fn avertir_recouvrement(doc: &LoroDoc, id: &str) -> String {
    let Ok(e) = ops::element_info(doc, id) else {
        return String::new();
    };
    let boite = |e: &ElementInfo| (e.x, e.y, e.w, e.h);
    let dessous: Vec<String> = elements_in_reading_order(doc, &e.canvas)
        .iter()
        .filter(|a| a.id != e.id && se_touchent(boite(&e), boite(a), 0.0))
        .map(designation)
        .collect();
    if dessous.is_empty() {
        return String::new();
    }
    let reste = match dessous.len().saturating_sub(RECOUVERTS) {
        0 => String::new(),
        n => format!(" et {n} de plus"),
    };
    format!(
        " Attention : il recouvre {}{reste}. Déplace-le avec modifier_element.",
        dessous[..dessous.len().min(RECOUVERTS)].join(", ")
    )
}

/// Combien d'éléments recouverts sont nommés.
const RECOUVERTS: usize = 3;

fn count_label(n: usize) -> String {
    match n {
        0 | 1 => format!("{n} élément"),
        _ => format!("{n} éléments"),
    }
}

/// L'arbre des canevas, une ligne par canevas.
fn describe_tree(doc: &LoroDoc) -> String {
    let canvases = ops::canvases(doc);
    let mut lines = Vec::new();
    let mut seen = HashSet::new();
    // Les racines : sans parent, ou dont le parent n'existe pas.
    let is_root = |parent: &Option<String>| {
        parent
            .as_ref()
            .is_none_or(|p| !canvases.iter().any(|(id, _, _)| id == p))
    };
    let roots: Vec<_> = canvases.iter().filter(|(_, _, p)| is_root(p)).collect();
    for (id, _, _) in sorted_by_name(roots) {
        tree_lines(doc, &canvases, id, 0, &mut seen, &mut lines);
    }
    lines.join("\n")
}

/// Les canevas triés par nom (sans tenir compte de la casse), puis par id.
fn sorted_by_name(
    mut list: Vec<&(String, String, Option<String>)>,
) -> Vec<&(String, String, Option<String>)> {
    list.sort_by_key(|(id, name, _)| (name.to_lowercase(), id.clone()));
    list
}

fn tree_lines(
    doc: &LoroDoc,
    canvases: &[(String, String, Option<String>)],
    id: &str,
    depth: usize,
    seen: &mut HashSet<String>,
    lines: &mut Vec<String>,
) {
    if !seen.insert(id.to_string()) {
        return;
    }
    let name = canvases
        .iter()
        .find(|(c, _, _)| c == id)
        .map_or("", |(_, name, _)| name.as_str());
    lines.push(format!(
        "{}- {name} (id {id}) : {}",
        "  ".repeat(depth),
        count_label(ops::elements_of(doc, id).len())
    ));
    let children = canvases
        .iter()
        .filter(|(_, _, parent)| parent.as_deref() == Some(id))
        .collect();
    for (child, _, _) in sorted_by_name(children) {
        tree_lines(doc, canvases, child, depth + 1, seen, lines);
    }
}

/// Le contenu d'un canevas : son en-tête, puis une ligne par élément.
fn describe_canvas(doc: &LoroDoc, reference: Option<&str>) -> Result<String, String> {
    let id = resolve_canvas(doc, reference)?;
    let name = ops::canvas_name(doc, &id).map_err(|e| e.to_string())?;
    let mut text = format!("Canevas « {name} » (id {id})");
    if let Ok(Some(parent)) = ops::canvas_parent(doc, &id) {
        let parent_name = ops::canvas_name(doc, &parent).unwrap_or_default();
        text.push_str(&format!(", dans « {parent_name} »"));
    }
    let elements = elements_in_reading_order(doc, &id);
    if elements.is_empty() {
        text.push_str("\n(canevas vide)");
    }
    for e in elements {
        text.push('\n');
        text.push_str(&describe_element(doc, &e));
    }
    Ok(text)
}

fn describe_element(doc: &LoroDoc, e: &ElementInfo) -> String {
    let place = format!(
        "{} en ({}, {}), {}×{}",
        e.id,
        whole(e.x),
        whole(e.y),
        whole(e.w),
        whole(e.h)
    );
    if e.kind == kind::PORTAL {
        let target = e
            .target
            .as_deref()
            .and_then(|t| Some((t, ops::canvas_name(doc, t).ok()?)));
        return match target {
            Some((id, name)) => format!("- portail {place} → sous-canevas « {name} » (id {id})"),
            None => format!("- portail {place} → sous-canevas introuvable"),
        };
    }
    let text = e.text.replace("\r\n", "\n").replace('\n', " / ");
    format!("- {} {place} : {text}", e.kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_core::loro::LoroDoc;
    use binome_core::ops;
    use binome_core::schema::{self, ROOT_CANVAS};

    fn project() -> LoroDoc {
        let doc = LoroDoc::new();
        ops::init_project(&doc, "p").unwrap();
        doc
    }

    #[test]
    fn a_canvas_is_designated_by_id_name_or_alias() {
        let doc = project();
        let (sub, _) = ops::create_subcanvas(&doc, ROOT_CANVAS, "Détails", 0.0, 0.0).unwrap();
        let find = |r: Option<&str>| resolve_canvas(&doc, r);
        assert_eq!(find(None).unwrap(), "root");
        assert_eq!(find(Some("")).unwrap(), "root");
        assert_eq!(find(Some("  ")).unwrap(), "root");
        assert_eq!(find(Some("root")).unwrap(), "root");
        assert_eq!(find(Some("Principal")).unwrap(), "root");
        assert_eq!(find(Some(" canevas PRINCIPAL ")).unwrap(), "root");
        assert_eq!(find(Some(&sub)).unwrap(), sub);
        assert_eq!(find(Some(" détails ")).unwrap(), sub);
        assert_eq!(find(Some("DÉTAILS")).unwrap(), sub);
        assert_eq!(
            find(Some("Absent")).unwrap_err(),
            "Canevas introuvable : « Absent ». Utilise lister_canevas pour voir les canevas."
        );
    }

    #[test]
    fn numbers_are_rounded_to_the_integer() {
        assert_eq!(whole(0.0), "0");
        assert_eq!(whole(12.4), "12");
        assert_eq!(whole(12.5), "13");
        assert_eq!(whole(-0.4), "0");
        assert_eq!(whole(-7.6), "-8");
    }

    #[test]
    fn the_tree_is_indented_by_two_spaces_with_children_sorted_by_name() {
        let doc = project();
        ops::create_note(&doc, ROOT_CANVAS, 0.0, 0.0, "a").unwrap();
        let (zed, _) = ops::create_subcanvas(&doc, ROOT_CANVAS, "Zèbre", 0.0, 0.0).unwrap();
        let (alpha, _) = ops::create_subcanvas(&doc, ROOT_CANVAS, "alpha", 0.0, 0.0).unwrap();
        let (deep, _) = ops::create_subcanvas(&doc, &alpha, "Profond", 0.0, 0.0).unwrap();
        ops::create_note(&doc, &deep, 0.0, 0.0, "x").unwrap();
        ops::create_note(&doc, &deep, 0.0, 0.0, "y").unwrap();
        assert_eq!(
            describe_tree(&doc),
            format!(
                "- Canevas principal (id root) : 3 éléments\n  - alpha (id {alpha}) : 1 élément\n    - Profond (id {deep}) : 2 éléments\n  - Zèbre (id {zed}) : 0 élément"
            )
        );
    }

    #[test]
    fn a_canvas_whose_parent_is_gone_is_listed_at_the_top() {
        let doc = project();
        let (alone, _) = ops::create_subcanvas(&doc, ROOT_CANVAS, "Seul", 0.0, 0.0).unwrap();
        let (child, _) = ops::create_subcanvas(&doc, &alone, "Enfant", 0.0, 0.0).unwrap();
        // Le parent de « Seul » disparaît (document édité ailleurs).
        let canvases = doc.get_map(schema::CANVASES);
        let orphan = canvases.get(&alone).unwrap().into_container().unwrap();
        orphan
            .into_map()
            .unwrap()
            .insert("parent", "disparu")
            .unwrap();
        assert_eq!(
            describe_tree(&doc),
            format!(
                "- Canevas principal (id root) : 1 élément\n- Seul (id {alone}) : 1 élément\n  - Enfant (id {child}) : 0 élément"
            )
        );
    }

    #[test]
    fn a_canvas_is_read_with_its_elements_in_reading_order() {
        let doc = project();
        let late =
            ops::create_note(&doc, ROOT_CANVAS, 10.0, 100.0, "en bas\nsur\r\ndeux lignes").unwrap();
        let right = ops::create_note(&doc, ROOT_CANVAS, 300.4, 5.0, "à droite").unwrap();
        let left = ops::create_note(&doc, ROOT_CANVAS, 0.0, 5.0, "à gauche").unwrap();
        let (sub, portal) = ops::create_subcanvas(&doc, ROOT_CANVAS, "Détails", 50.0, 5.0).unwrap();
        ops::create_note(&doc, &sub, 1.0, 2.0, "dedans").unwrap();
        assert_eq!(
            describe_canvas(&doc, None).unwrap(),
            format!(
                "Canevas « Canevas principal » (id root)\n\
                 - note {left} en (0, 5), 220×140 : à gauche\n\
                 - portail {portal} en (50, 5), 200×120 → sous-canevas « Détails » (id {sub})\n\
                 - note {right} en (300, 5), 220×140 : à droite\n\
                 - note {late} en (10, 100), 220×140 : en bas / sur / deux lignes"
            )
        );
        let text = describe_canvas(&doc, Some("détails")).unwrap();
        assert!(
            text.starts_with(&format!(
                "Canevas « Détails » (id {sub}), dans « Canevas principal »\n- note "
            )),
            "{text}"
        );
        assert!(text.ends_with("en (1, 2), 220×140 : dedans"), "{text}");
        assert!(describe_canvas(&doc, Some("nulle part")).is_err());
    }

    #[test]
    fn an_empty_canvas_says_so() {
        let doc = project();
        assert_eq!(
            describe_canvas(&doc, None).unwrap(),
            "Canevas « Canevas principal » (id root)\n(canevas vide)"
        );
    }

    #[test]
    fn a_portal_without_a_target_is_still_readable() {
        let doc = project();
        let id =
            ops::create_element(&doc, ROOT_CANVAS, "portal", 0.0, 0.0, 200.0, 120.0, "x").unwrap();
        let text = describe_canvas(&doc, None).unwrap();
        assert!(
            text.ends_with(&format!(
                "- portail {id} en (0, 0), 200×120 → sous-canevas introuvable"
            )),
            "{text}"
        );
    }

    const TAILLE: (f64, f64) = (100.0, 50.0);

    fn poser(doc: &LoroDoc, canvas: &str, (x, y, w, h): (f64, f64, f64, f64)) -> String {
        ops::create_element(doc, canvas, "note", x, y, w, h, "n").unwrap()
    }

    #[test]
    fn a_free_spot_is_the_first_one_in_reading_order() {
        let doc = project();
        let libre = |x, y| place(&doc, ROOT_CANVAS, x, y, TAILLE);
        assert_eq!(libre(None, None), (0.0, 0.0));
        poser(&doc, ROOT_CANVAS, (10.0, 20.0, 100.0, 50.0));
        // À droite, à 40 pixels.
        assert_eq!(libre(None, None), (150.0, 20.0));
        // Un trou trop étroit ne sert pas ; assez large, si.
        poser(&doc, ROOT_CANVAS, (289.0, 20.0, 100.0, 50.0));
        assert_eq!(libre(None, None), (429.0, 20.0));
        assert_eq!(
            place(&doc, ROOT_CANVAS, None, None, (99.0, 50.0)),
            (150.0, 20.0)
        );
        // Un x ou un y donné seul est gardé, et ne recouvre rien.
        assert_eq!(libre(Some(-5.0), None), (-5.0, 110.0));
        assert_eq!(libre(None, Some(30.0)), (429.0, 30.0));
        // Sous le contenu, le bord gauche est libre.
        assert_eq!(libre(None, Some(500.0)), (10.0, 500.0));
        // Donnés tous les deux, ils sont gardés, même occupés.
        assert_eq!(libre(Some(11.0), Some(21.0)), (11.0, 21.0));
        // Un autre canevas ne compte pas.
        let (sub, _) = ops::create_subcanvas(&doc, ROOT_CANVAS, "S", 0.0, 0.0).unwrap();
        assert_eq!(place(&doc, &sub, None, None, TAILLE), (0.0, 0.0));
        assert_eq!(place(&doc, &sub, Some(9.0), None, TAILLE), (9.0, 0.0));
    }

    #[test]
    fn a_full_row_goes_on_below() {
        let doc = project();
        let note = (NOTE_WIDTH, NOTE_HEIGHT);
        for _ in 0..8 {
            let (x, y) = place(&doc, ROOT_CANVAS, None, None, note);
            poser(&doc, ROOT_CANVAS, (x, y, note.0, note.1));
        }
        let mut places: Vec<_> = elements_in_reading_order(&doc, ROOT_CANVAS)
            .iter()
            .map(|e| (e.x, e.y))
            .collect();
        // Six par rangée : la sixième finit à 1520, la septième dépasserait 1600.
        assert_eq!(
            places.split_off(5),
            [(1300.0, 0.0), (0.0, 180.0), (260.0, 180.0)]
        );
        // Un élément plus large qu'une rangée va au début de la suivante.
        assert_eq!(
            place(&doc, ROOT_CANVAS, None, None, (2000.0, 10.0)),
            (0.0, 360.0)
        );
        // Une rangée se remplit jusqu'à son bord, compris.
        assert_eq!(
            place(&doc, ROOT_CANVAS, None, None, (1080.0, 10.0)),
            (520.0, 180.0)
        );
        // Une hauteur donnée n'a pas de bord droit.
        assert_eq!(
            place(&doc, ROOT_CANVAS, None, Some(0.0), note),
            (1560.0, 0.0)
        );
    }

    #[test]
    fn boxes_touch_when_closer_than_the_gap() {
        let a = (0.0, 0.0, 10.0, 10.0);
        for (b, attendu) in [
            ((9.0, 9.0, 5.0, 5.0), true),
            ((10.0, 0.0, 5.0, 5.0), false),
            ((-5.0, 0.0, 5.0, 5.0), false),
            ((0.0, 10.0, 5.0, 5.0), false),
            ((0.0, -5.0, 5.0, 5.0), false),
        ] {
            assert_eq!(se_touchent(a, b, 0.0), attendu, "{b:?}");
            assert_eq!(se_touchent(b, a, 0.0), attendu, "{b:?}");
            assert!(se_touchent(a, b, 1.0), "{b:?}");
        }
    }

    #[test]
    fn an_agent_learns_what_it_covers() {
        let doc = project();
        let id = poser(&doc, ROOT_CANVAS, (0.0, 0.0, 100.0, 100.0));
        let dit = || avertir_recouvrement(&doc, &id);
        poser(&doc, ROOT_CANVAS, (100.0, 0.0, 100.0, 100.0));
        assert_eq!(dit(), "");
        assert_eq!(avertir_recouvrement(&doc, "absent"), "");
        let un = poser(&doc, ROOT_CANVAS, (1.0, 1.0, 10.0, 10.0));
        assert_eq!(
            dit(),
            format!(
                " Attention : il recouvre la note « n » ({un}). Déplace-le avec modifier_element."
            )
        );
        for i in 2..5 {
            poser(&doc, ROOT_CANVAS, (1.0, f64::from(i), 10.0, 10.0));
        }
        assert!(dit().contains(") et 1 de plus. Déplace"), "{}", dit());
        assert_eq!(dit().matches("la note").count(), 3);
    }

    fn element(kind: &str, text: &str) -> ElementInfo {
        ElementInfo {
            id: "e1".into(),
            canvas: ROOT_CANVAS.into(),
            kind: kind.into(),
            x: 0.0,
            y: 0.0,
            w: 20.0,
            h: 20.0,
            text: text.into(),
            target: None,
        }
    }

    #[test]
    fn a_deletion_names_the_element_on_one_short_line() {
        assert_eq!(
            deletion_title(&element(kind::NOTE, "deux\r\nlignes\nici")),
            "Supprimer la note « deux / lignes / ici » (e1)"
        );
        assert_eq!(
            deletion_title(&element(kind::PORTAL, "Détails")),
            "Supprimer le portail « Détails » (e1)"
        );
        assert_eq!(
            deletion_title(&element(kind::CARTE, "Météo")),
            "Supprimer la carte « Météo » (e1)"
        );
        assert_eq!(
            designation(&element(kind::CARTE, "Météo")),
            "la carte « Météo » (e1)"
        );
        let sixty = "é".repeat(60);
        assert_eq!(
            deletion_title(&element(kind::NOTE, &sixty)),
            format!("Supprimer la note « {sixty} » (e1)")
        );
        assert_eq!(
            deletion_title(&element(kind::NOTE, &format!("{sixty}x"))),
            format!("Supprimer la note « {sixty}… » (e1)")
        );
    }

    #[test]
    fn sizes_are_at_least_twenty() {
        assert_eq!(check_size(None), Ok(()));
        assert_eq!(check_size(Some(20.0)), Ok(()));
        assert_eq!(check_size(Some(500.0)), Ok(()));
        assert!(check_size(Some(19.9)).is_err());
        assert!(check_size(Some(-5.0)).is_err());
    }
}
