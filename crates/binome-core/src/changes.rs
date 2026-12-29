//! Ce que l'humain a changé dans le canevas depuis un point de l'historique
//! Loro, et comment le dire à un agent (bouton « Notifier l'agent »,
//! observations). Les règles sont décrites dans `docs/notifier.md`.
//!
//! Un changement est **de l'humain** quand il vient d'un pair Loro qui n'est
//! pas le moteur : toutes les modifications des agents et du système passent
//! par le document du moteur (`Room::edit`), celles de l'humain arrivent de
//! son navigateur. L'appelant dit quels pairs sont ceux du moteur.

use std::collections::{BTreeMap, BTreeSet};

use binome_langue::tr;
use loro::{
    ContainerID, Frontiers, IdSpan, Index, LoroDoc, PeerID, VersionVector,
    json::{JsonOpContent, MapOp},
};

use crate::ops::{self, ElementInfo};
use crate::schema::{self, kind};
use crate::{CoreError, Result};

/// Longueur maximale d'un texte cité (avant, après), en caractères.
pub const TEXT_LIMIT: usize = 500;

/// Ce que l'humain a fait à un élément, d'après ses opérations.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Touch {
    /// L'humain a posé l'élément dans `elements`.
    pub created: bool,
    /// L'humain l'a retiré de `elements`.
    pub deleted: bool,
    /// Les champs qu'il a écrits (`x`, `y`, `w`, `h`, `canvas`, `text`…).
    pub fields: BTreeSet<String>,
}

/// Les éléments touchés par l'humain entre deux versions : pour chaque pair
/// qui n'est pas le moteur, ses opérations de `from` à `to`.
pub fn touched(
    doc: &LoroDoc,
    from: &VersionVector,
    to: &VersionVector,
    engine: &dyn Fn(PeerID) -> bool,
) -> BTreeMap<String, Touch> {
    let mut out: BTreeMap<String, Touch> = BTreeMap::new();
    for (&peer, &end) in to.iter() {
        if engine(peer) {
            continue;
        }
        let start = from.get(&peer).copied().unwrap_or(0);
        if end <= start {
            continue;
        }
        for change in doc.export_json_in_id_span(IdSpan::new(peer, start, end)) {
            for op in change.ops {
                // Une modification qui chevauche le début n'est comptée qu'à
                // partir de `start`.
                if op.counter < start {
                    continue;
                }
                record(doc, &op.container, &op.content, &mut out);
            }
        }
    }
    out
}

/// La table `racine` du document a-t-elle changé entre deux versions, elle ou
/// ce qu'elle contient ?
pub fn racine_touchee(
    doc: &LoroDoc,
    from: &VersionVector,
    to: &VersionVector,
    racine: &str,
) -> bool {
    let est =
        |c: &ContainerID| matches!(c, ContainerID::Root { name, .. } if name.as_str() == racine);
    let dedans = |c: &ContainerID| {
        let chemin = doc.get_path_to_container(c);
        est(c) || chemin.is_some_and(|p| p.first().is_some_and(|(c, _)| est(c)))
    };
    to.iter().any(|(&peer, &end)| {
        let start = from.get(&peer).copied().unwrap_or(0).min(end);
        start != end
            && doc
                .export_json_in_id_span(IdSpan::new(peer, start, end))
                .iter()
                .flat_map(|change| &change.ops)
                .any(|op| op.counter >= start && dedans(&op.container))
    })
}

/// Range une opération : sur `elements` (ajout, suppression), sur la carte
/// d'un élément (un champ) ou sur un de ses textes.
fn record(
    doc: &LoroDoc,
    container: &ContainerID,
    content: &JsonOpContent,
    out: &mut BTreeMap<String, Touch>,
) {
    if is_elements(container) {
        if let JsonOpContent::Map(op) = content {
            match op {
                MapOp::Insert { key, .. } => out.entry(key.clone()).or_default().created = true,
                MapOp::Delete { key } => out.entry(key.clone()).or_default().deleted = true,
            }
        }
        return;
    }
    // Le chemin va de la racine au conteneur : (elements, …), (élément, id),
    // puis (texte, champ) pour un texte de l'élément.
    let Some(path) = doc.get_path_to_container(container) else {
        return;
    };
    let Some((root, _)) = path.first() else {
        return;
    };
    if !is_elements(root) {
        return;
    }
    let Some((_, Index::Key(id))) = path.get(1) else {
        return;
    };
    let field = match (path.get(2), content) {
        (Some((_, Index::Key(field))), _) => field.to_string(),
        (None, JsonOpContent::Map(MapOp::Insert { key, .. } | MapOp::Delete { key })) => {
            key.clone()
        }
        _ => return,
    };
    out.entry(id.to_string()).or_default().fields.insert(field);
}

fn is_elements(container: &ContainerID) -> bool {
    matches!(container, ContainerID::Root { name, .. } if name.as_str() == schema::ELEMENTS)
}

/// Un élément changé par l'humain : avant et après (absent s'il n'existait
/// pas), et ce qui a changé quand il existe des deux côtés.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub id: String,
    pub before: Option<ElementInfo>,
    pub after: Option<ElementInfo>,
    pub moved: bool,
    pub resized: bool,
    pub text: bool,
    /// L'élément a changé de canevas.
    pub canvas: bool,
    /// L'humain l'a mis dans un cadre, ou l'en a sorti.
    pub frame: bool,
    /// Le nom du canevas où il est (où il était s'il est supprimé).
    pub canvas_name: String,
    /// Le nom du canevas qu'il a quitté, s'il a changé de canevas.
    pub from_canvas_name: Option<String>,
}

/// Ajout, suppression ou modification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Removed,
    Modified,
}

impl Change {
    pub fn kind(&self) -> ChangeKind {
        match (&self.before, &self.after) {
            (None, _) => ChangeKind::Added,
            (Some(_), None) => ChangeKind::Removed,
            (Some(_), Some(_)) => ChangeKind::Modified,
        }
    }

    /// L'état le plus récent connu de l'élément.
    pub fn latest(&self) -> &ElementInfo {
        self.after
            .as_ref()
            .or(self.before.as_ref())
            .expect("un changement a un avant ou un après")
    }

    /// Le canevas où l'élément est (ou était).
    pub fn canvas_id(&self) -> &str {
        &self.latest().canvas
    }
}

/// Les changements de l'humain dans le canevas depuis la version `since`.
/// Un élément ajouté puis supprimé entre-temps n'apparaît pas ; une
/// suppression ne compte que si l'humain l'a faite ; une modification ne
/// garde que les champs que l'humain a écrits et qui ont changé.
pub fn human_changes(
    doc: &LoroDoc,
    since: &Frontiers,
    engine: &dyn Fn(PeerID) -> bool,
) -> Result<Vec<Change>> {
    let from = doc
        .frontiers_to_vv(since)
        .ok_or_else(|| CoreError::NotFound(tr!("version de l'historique").into()))?;
    let to = doc.oplog_vv();
    let touches = touched(doc, &from, &to, engine);
    if touches.is_empty() {
        return Ok(Vec::new());
    }
    let old = doc.fork_at(since)?;
    let mut changes = Vec::new();
    for (id, touch) in touches {
        let before = ops::element_info(&old, &id).ok();
        let after = ops::element_info(doc, &id).ok();
        let change = match (before, after) {
            (None, None) => continue,
            (Some(before), None) => {
                if !touch.deleted {
                    continue;
                }
                let canvas_name = canvas_label(&old, &before.canvas);
                Change {
                    id,
                    before: Some(before),
                    after: None,
                    moved: false,
                    resized: false,
                    text: false,
                    canvas: false,
                    frame: false,
                    canvas_name,
                    from_canvas_name: None,
                }
            }
            (None, Some(after)) => Change {
                id,
                canvas_name: canvas_label(doc, &after.canvas),
                before: None,
                after: Some(after),
                moved: false,
                resized: false,
                text: false,
                canvas: false,
                frame: false,
                from_canvas_name: None,
            },
            (Some(before), Some(after)) => {
                let wrote = |fields: &[&str]| fields.iter().any(|f| touch.fields.contains(*f));
                let moved = wrote(&["x", "y"]) && (before.x != after.x || before.y != after.y);
                let resized = wrote(&["w", "h"]) && (before.w != after.w || before.h != after.h);
                let text = wrote(&["text"]) && before.text != after.text;
                let canvas = wrote(&["canvas"]) && before.canvas != after.canvas;
                // Un cadre effacé rend son contenu sans qu'on y touche.
                let frame = wrote(&["cadre"]) && before.cadre != after.cadre;
                if !(moved || resized || text || canvas || frame) {
                    continue;
                }
                Change {
                    id,
                    canvas_name: canvas_label(doc, &after.canvas),
                    from_canvas_name: canvas.then(|| canvas_label(&old, &before.canvas)),
                    before: Some(before),
                    after: Some(after),
                    moved,
                    resized,
                    text,
                    canvas,
                    frame,
                }
            }
        };
        changes.push(change);
    }
    changes.sort_by(|a, b| order_key(a).partial_cmp(&order_key(b)).expect("pas de NaN"));
    Ok(changes)
}

/// Ordre de lecture : canevas principal d'abord, puis par nom de canevas ;
/// dans un canevas, y, puis x, puis id.
fn order_key(c: &Change) -> (bool, String, String, f64, f64, String) {
    let e = c.latest();
    (
        e.canvas != schema::ROOT_CANVAS,
        c.canvas_name.to_lowercase(),
        e.canvas.clone(),
        finite(e.y),
        finite(e.x),
        c.id.clone(),
    )
}

/// Un nombre comparable : `NaN` compte pour zéro.
fn finite(n: f64) -> f64 {
    if n.is_nan() { 0.0 } else { n }
}

/// Le nom d'un canevas, ou son id s'il n'existe pas.
fn canvas_label(doc: &LoroDoc, id: &str) -> String {
    ops::canvas_name(doc, id).unwrap_or_else(|_| id.to_string())
}

/// Les changements en texte, groupés par canevas : une ligne par élément,
/// suivie pour un texte modifié de l'avant et de l'après (tronqués à
/// [`TEXT_LIMIT`] caractères).
pub fn describe(changes: &[Change]) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut current: Option<&str> = None;
    for c in changes {
        let canvas = c.canvas_id();
        if current != Some(canvas) {
            if current.is_some() {
                lines.push(String::new());
            }
            lines.push(tr!("Canevas « {} » (id {canvas}) :", c.canvas_name));
            current = Some(canvas);
        }
        lines.push(line(c));
    }
    lines.join("\n")
}

/// La ligne d'un élément changé : une phrase par genre, une note est féminine.
fn line(c: &Change) -> String {
    let e = c.latest();
    let id = &c.id;
    match (&c.before, &c.after) {
        (None, Some(a)) => {
            let (ou, taille, texte) = (point(a), size(a), quote(&a.text));
            match e.kind.as_str() {
                kind::PORTAL => tr!("- portail {id} ajouté en {ou}, {taille} : {texte}"),
                kind::CADRE => tr!("- cadre {id} ajouté en {ou}, {taille} : {texte}"),
                _ => tr!("- note {id} ajoutée en {ou}, {taille} : {texte}"),
            }
        }
        (Some(b), None) => {
            let texte = quote(&b.text);
            match e.kind.as_str() {
                kind::PORTAL => tr!("- portail {id} supprimé : {texte}"),
                kind::CADRE => tr!("- cadre {id} supprimé : {texte}"),
                _ => tr!("- note {id} supprimée : {texte}"),
            }
        }
        (Some(b), Some(a)) => {
            let quoi = what_changed(c, b, a).join(", ");
            let ligne = match e.kind.as_str() {
                kind::PORTAL => tr!("- portail {id} : {quoi}"),
                kind::CADRE => tr!("- cadre {id} : {quoi}"),
                _ => tr!("- note {id} : {quoi}"),
            };
            if !c.text {
                return ligne;
            }
            let (avant, apres) = (quote(&b.text), quote(&a.text));
            tr!("{ligne}\n  avant : {avant}\n  après : {apres}")
        }
        (None, None) => unreachable!("un changement a un avant ou un après"),
    }
}

/// Ce qui a changé d'un élément resté là, accordé à son genre.
fn what_changed(c: &Change, b: &ElementInfo, a: &ElementInfo) -> Vec<String> {
    let note = a.kind != kind::PORTAL && a.kind != kind::CADRE;
    let mut parts = Vec::new();
    if c.canvas {
        let nom = c.from_canvas_name.as_deref().unwrap_or_default();
        parts.push(if note {
            tr!("venue du canevas « {nom} »")
        } else {
            tr!("venu du canevas « {nom} »")
        });
    }
    if c.moved {
        let (de, vers) = (point(b), point(a));
        parts.push(if note {
            tr!("déplacée de {de} à {vers}")
        } else {
            tr!("déplacé de {de} à {vers}")
        });
    }
    if c.resized {
        let (de, vers) = (size(b), size(a));
        parts.push(if note {
            tr!("redimensionnée de {de} à {vers}")
        } else {
            tr!("redimensionné de {de} à {vers}")
        });
    }
    if c.frame {
        parts.push(match (&a.cadre, note) {
            (Some(id), true) => tr!("mise dans le cadre {id}"),
            (Some(id), false) => tr!("mis dans le cadre {id}"),
            (None, true) => tr!("sortie de son cadre").into(),
            (None, false) => tr!("sorti de son cadre").into(),
        });
    }
    if c.text {
        parts.push(if note {
            tr!("texte modifié").into()
        } else {
            tr!("titre modifié").into()
        });
    }
    parts
}

/// Un texte cité sur une ligne : retours à la ligne en ` / `, tronqué à
/// [`TEXT_LIMIT`] caractères (`…` s'il est coupé).
fn quote(text: &str) -> String {
    let line = text.replace("\r\n", "\n").replace('\n', " / ");
    let short: String = line.chars().take(TEXT_LIMIT).collect();
    let more = if line.chars().count() > TEXT_LIMIT {
        "…"
    } else {
        ""
    };
    tr!("« {short}{more} »")
}

fn point(e: &ElementInfo) -> String {
    format!("({}, {})", whole(e.x), whole(e.y))
}

fn size(e: &ElementInfo) -> String {
    format!("{}×{}", whole(e.w), whole(e.h))
}

/// Un nombre sans décimale.
fn whole(n: f64) -> String {
    format!("{}", n.round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops;
    use loro::ExportMode;

    const ENGINE: PeerID = 1;
    const HUMAN: PeerID = 2;

    #[test]
    fn a_table_of_the_document_is_touched_with_what_it_contains() {
        let doc = LoroDoc::new();
        let m = doc
            .get_map("flux")
            .insert_container("a", loro::LoroMap::new())
            .unwrap();
        doc.commit();
        let avant = doc.oplog_vv();
        let touche = |de: &VersionVector, racine| racine_touchee(&doc, de, &doc.oplog_vv(), racine);
        assert!(touche(&VersionVector::default(), "flux"));
        assert!(!touche(&VersionVector::default(), "elements"));
        assert!(!touche(&avant, "flux"), "rien depuis");
        m.insert("nom", "F").unwrap();
        doc.commit();
        let apres = doc.oplog_vv();
        assert!(touche(&avant, "flux"));
        doc.get_map("elements").insert("x", 1).unwrap();
        doc.commit();
        assert!(!touche(&apres, "flux"));
        assert!(touche(&apres, "elements"));
        doc.get_map("flux").delete("a").unwrap();
        doc.commit();
        assert!(touche(&apres, "flux"));
    }

    fn engine(peer: PeerID) -> bool {
        peer == ENGINE
    }

    /// Le moteur (pair 1) et le navigateur de l'humain (pair 2), synchronisés.
    fn pair() -> (LoroDoc, LoroDoc) {
        let moteur = LoroDoc::new();
        moteur.set_peer_id(ENGINE).unwrap();
        ops::init_project(&moteur, "p").unwrap();
        moteur.commit();
        let humain = LoroDoc::new();
        humain.set_peer_id(HUMAN).unwrap();
        sync(&moteur, &humain);
        (moteur, humain)
    }

    /// Envoie à `to` ce qui lui manque de `from`.
    fn sync(from: &LoroDoc, to: &LoroDoc) {
        to.import(&from.export(ExportMode::updates(&to.oplog_vv())).unwrap())
            .unwrap();
    }

    fn note(doc: &LoroDoc, x: f64, text: &str) -> String {
        let id = ops::create_note(doc, schema::ROOT_CANVAS, x, 0.0, text).unwrap();
        doc.commit();
        id
    }

    #[test]
    fn only_what_the_human_changed_since_the_point_is_kept() {
        let (moteur, humain) = pair();
        // Avant le point : trois notes de l'agent.
        let a = note(&moteur, 0.0, "abc");
        let c = note(&moteur, 300.0, "à déplacer");
        let d = note(&moteur, 600.0, "à supprimer");
        let point = moteur.oplog_frontiers();
        sync(&moteur, &humain);

        // L'humain : il modifie le texte de A, ajoute B, déplace C, supprime D.
        ops::element_text(&humain, &a)
            .unwrap()
            .insert(3, "d")
            .unwrap();
        let b = ops::create_note(&humain, schema::ROOT_CANVAS, 10.0, 500.0, "neuve").unwrap();
        ops::move_element(&humain, &c, 320.0, 40.0).unwrap();
        ops::delete_element(&humain, &d).unwrap();
        humain.commit();
        // L'agent, en même temps : il déplace A et ajoute E.
        ops::move_element(&moteur, &a, 50.0, 50.0).unwrap();
        let e = note(&moteur, 900.0, "de l'agent");
        sync(&humain, &moteur);

        let changes = human_changes(&moteur, &point, &engine).unwrap();
        let ids: Vec<&str> = changes.iter().map(|c| c.id.as_str()).collect();
        assert!(!ids.contains(&e.as_str()), "{ids:?}");
        let find = |id: &str| changes.iter().find(|c| c.id == id).unwrap();
        // A : le texte seulement (c'est l'agent qui l'a déplacé).
        let ca = find(&a);
        assert_eq!(ca.kind(), ChangeKind::Modified);
        assert!(ca.text && !ca.moved && !ca.resized && !ca.canvas);
        assert_eq!(find(&b).kind(), ChangeKind::Added);
        let cc = find(&c);
        assert!(cc.moved && !cc.text);
        assert_eq!(find(&d).kind(), ChangeKind::Removed);
        assert_eq!(changes.len(), 4);
        // Ordre de lecture : y puis x (D à y = 0, C à 40, A à 50, B à 500).
        assert_eq!(ids, [d.as_str(), c.as_str(), a.as_str(), b.as_str()]);

        assert_eq!(
            describe(&changes),
            format!(
                "Canevas « Canevas principal » (id root) :\n\
                 - note {d} supprimée : « à supprimer »\n\
                 - note {c} : déplacée de (300, 0) à (320, 40)\n\
                 - note {a} : texte modifié\n  avant : « abc »\n  après : « abcd »\n\
                 - note {b} ajoutée en (10, 500), 220×140 : « neuve »"
            )
        );
    }

    #[test]
    fn nothing_changed_means_no_change_and_the_agent_alone_counts_for_nothing() {
        let (moteur, humain) = pair();
        let a = note(&moteur, 0.0, "x");
        let point = moteur.oplog_frontiers();
        assert!(human_changes(&moteur, &point, &engine).unwrap().is_empty());
        ops::set_element_text(&moteur, &a, "y").unwrap();
        moteur.commit();
        assert!(human_changes(&moteur, &point, &engine).unwrap().is_empty());
        // Un pair qui n'est pas le moteur compte, lui.
        sync(&moteur, &humain);
        ops::set_element_text(&humain, &a, "z").unwrap();
        humain.commit();
        sync(&humain, &moteur);
        assert_eq!(human_changes(&moteur, &point, &engine).unwrap().len(), 1);
        assert!(
            human_changes(&moteur, &point, &|_| true)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_note_added_then_removed_or_put_back_as_it_was_is_not_a_change() {
        let (moteur, humain) = pair();
        let a = note(&moteur, 0.0, "x");
        let point = moteur.oplog_frontiers();
        sync(&moteur, &humain);
        let b = note(&humain, 0.0, "éphémère");
        ops::delete_element(&humain, &b).unwrap();
        ops::move_element(&humain, &a, 5.0, 5.0).unwrap();
        humain.commit();
        ops::move_element(&humain, &a, 0.0, 0.0).unwrap();
        humain.commit();
        sync(&humain, &moteur);
        assert!(human_changes(&moteur, &point, &engine).unwrap().is_empty());
    }

    #[test]
    fn a_removal_by_the_agent_is_not_reported_even_if_the_human_edited_first() {
        let (moteur, humain) = pair();
        let a = note(&moteur, 0.0, "x");
        let point = moteur.oplog_frontiers();
        sync(&moteur, &humain);
        ops::set_element_text(&humain, &a, "y").unwrap();
        humain.commit();
        sync(&humain, &moteur);
        ops::delete_element(&moteur, &a).unwrap();
        moteur.commit();
        assert!(human_changes(&moteur, &point, &engine).unwrap().is_empty());
    }

    #[test]
    fn a_note_of_the_agent_that_the_human_edits_reads_as_added_with_its_text() {
        let (moteur, humain) = pair();
        let point = moteur.oplog_frontiers();
        let a = note(&moteur, 0.0, "de l'agent");
        sync(&moteur, &humain);
        ops::element_text(&humain, &a)
            .unwrap()
            .insert(0, "> ")
            .unwrap();
        humain.commit();
        sync(&humain, &moteur);
        let changes = human_changes(&moteur, &point, &engine).unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].kind(), ChangeKind::Added);
        assert!(describe(&changes).ends_with(": « > de l'agent »"));
    }

    #[test]
    fn resizing_changing_canvas_and_a_portal_title_are_described() {
        let (moteur, humain) = pair();
        let (sub, portal) =
            ops::create_subcanvas(&moteur, schema::ROOT_CANVAS, "Détails", 0.0, 300.0).unwrap();
        let a = note(&moteur, 0.0, "x");
        let point = moteur.oplog_frontiers();
        sync(&moteur, &humain);
        ops::resize_element(&humain, &a, 300.0, 200.0).unwrap();
        ops::set_element_text(&humain, &portal, "Plus de détails").unwrap();
        humain.commit();
        sync(&humain, &moteur);
        let changes = human_changes(&moteur, &point, &engine).unwrap();
        assert_eq!(
            describe(&changes),
            format!(
                "Canevas « Canevas principal » (id root) :\n\
                 - note {a} : redimensionnée de 220×140 à 300×200\n\
                 - portail {portal} : titre modifié\n  avant : « Détails »\n  après : « Plus de détails »"
            )
        );

        // Passer dans le sous-canevas, et un portail qu'on bouge.
        let point = moteur.oplog_frontiers();
        sync(&moteur, &humain);
        humain
            .get_map(schema::ELEMENTS)
            .get(&a)
            .unwrap()
            .into_container()
            .unwrap()
            .into_map()
            .unwrap()
            .insert("canvas", sub.as_str())
            .unwrap();
        ops::move_element(&humain, &portal, 10.0, 310.0).unwrap();
        ops::delete_element(&humain, &portal).unwrap();
        let b = ops::create_subcanvas(&humain, &sub, "Encore", 1.0, 2.0)
            .unwrap()
            .1;
        humain.commit();
        sync(&humain, &moteur);
        let changes = human_changes(&moteur, &point, &engine).unwrap();
        assert_eq!(
            describe(&changes),
            format!(
                "Canevas « Canevas principal » (id root) :\n\
                 - portail {portal} supprimé : « Plus de détails »\n\
                 \n\
                 Canevas « Détails » (id {sub}) :\n\
                 - note {a} : venue du canevas « Canevas principal »\n\
                 - portail {b} ajouté en (1, 2), 200×120 : « Encore »"
            )
        );
    }

    #[test]
    fn what_the_agent_changed_is_not_credited_to_the_human() {
        // L'agent redimensionne, réécrit et range la note ailleurs ; l'humain
        // ne fait que la déplacer : seul ce que l'humain a écrit compte.
        let (moteur, humain) = pair();
        let (sub, _) =
            ops::create_subcanvas(&moteur, schema::ROOT_CANVAS, "Ailleurs", 0.0, 300.0).unwrap();
        let a = note(&moteur, 0.0, "x");
        let point = moteur.oplog_frontiers();
        ops::resize_element(&moteur, &a, 300.0, 140.0).unwrap();
        ops::set_element_text(&moteur, &a, "réécrit par l'agent").unwrap();
        moteur
            .get_map(schema::ELEMENTS)
            .get(&a)
            .unwrap()
            .into_container()
            .unwrap()
            .into_map()
            .unwrap()
            .insert("canvas", sub.as_str())
            .unwrap();
        moteur.commit();
        sync(&moteur, &humain);
        ops::move_element(&humain, &a, 5.0, 0.0).unwrap();
        humain.commit();
        sync(&humain, &moteur);
        let changes = human_changes(&moteur, &point, &engine).unwrap();
        assert_eq!(
            describe(&changes),
            format!(
                "Canevas « Ailleurs » (id {sub}) :\n\
                 - note {a} : déplacée de (0, 0) à (5, 0)"
            )
        );

        // L'humain ne change que la hauteur ; ce qu'il remet comme avant
        // n'est pas un changement.
        let point = moteur.oplog_frontiers();
        sync(&moteur, &humain);
        ops::move_element(&humain, &a, 9.0, 0.0).unwrap();
        ops::move_element(&humain, &a, 5.0, 0.0).unwrap();
        ops::resize_element(&humain, &a, 300.0, 250.0).unwrap();
        humain.commit();
        sync(&humain, &moteur);
        let changes = human_changes(&moteur, &point, &engine).unwrap();
        assert_eq!(
            describe(&changes),
            format!(
                "Canevas « Ailleurs » (id {sub}) :\n\
                 - note {a} : redimensionnée de 300×140 à 300×250"
            )
        );
    }

    #[test]
    fn changes_are_read_from_top_to_bottom_whatever_their_ids() {
        // Les ids sont tirés au hasard : la note au plus grand id est mise en
        // haut, pour que l'ordre par id et l'ordre de lecture diffèrent.
        let (moteur, humain) = pair();
        let point = moteur.oplog_frontiers();
        sync(&moteur, &humain);
        let a = note(&humain, 0.0, "a");
        let b = note(&humain, 0.0, "b");
        let (haut, bas) = if a > b { (a, b) } else { (b, a) };
        ops::move_element(&humain, &bas, 0.0, 100.0).unwrap();
        humain.commit();
        sync(&humain, &moteur);
        let changes = human_changes(&moteur, &point, &engine).unwrap();
        let ids: Vec<_> = changes.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, [haut.as_str(), bas.as_str()]);
    }

    #[test]
    fn a_moved_portal_and_several_changes_of_one_note_share_its_line() {
        let (moteur, humain) = pair();
        let (_, portal) =
            ops::create_subcanvas(&moteur, schema::ROOT_CANVAS, "S", 0.0, 0.0).unwrap();
        let a = note(&moteur, 400.0, "x");
        let point = moteur.oplog_frontiers();
        sync(&moteur, &humain);
        ops::move_element(&humain, &portal, 0.0, 10.0).unwrap();
        ops::resize_element(&humain, &portal, 250.0, 120.0).unwrap();
        ops::move_element(&humain, &a, 400.4, 0.0).unwrap();
        ops::set_element_text(&humain, &a, "ligne 1\nligne 2").unwrap();
        humain.commit();
        sync(&humain, &moteur);
        let changes = human_changes(&moteur, &point, &engine).unwrap();
        assert_eq!(
            describe(&changes),
            format!(
                "Canevas « Canevas principal » (id root) :\n\
                 - note {a} : déplacée de (400, 0) à (400, 0), texte modifié\n  avant : « x »\n  après : « ligne 1 / ligne 2 »\n\
                 - portail {portal} : déplacé de (0, 0) à (0, 10), redimensionné de 200×120 à 250×120"
            )
        );
    }

    #[test]
    fn what_the_human_does_with_frames_is_told() {
        let (moteur, humain) = pair();
        let a = note(&moteur, 0.0, "a");
        let b = note(&moteur, 1000.0, "b");
        let c = note(&moteur, 2000.0, "c");
        let f = crate::cadres::creer(&moteur, schema::ROOT_CANVAS, "F", &[b.clone(), c.clone()])
            .unwrap();
        moteur.commit();
        let point = moteur.oplog_frontiers();
        sync(&moteur, &humain);
        ops::set_element_text(&humain, &f, "G").unwrap();
        crate::cadres::ajouter(&humain, &f, std::slice::from_ref(&a)).unwrap();
        crate::cadres::retirer(&humain, std::slice::from_ref(&b)).unwrap();
        ops::resize_element(&humain, &f, 1300.0, 400.0).unwrap();
        humain.commit();
        sync(&humain, &moteur);
        let changes = human_changes(&moteur, &point, &engine).unwrap();
        assert_eq!(
            describe(&changes),
            format!(
                "Canevas « Canevas principal » (id root) :\n\
                 - cadre {f} : redimensionné de 1268×232 à 1300×400, titre modifié\n  avant : « F »\n  après : « G »\n\
                 - note {b} : sortie de son cadre\n\
                 - note {a} : déplacée de (0, 0) à (1000, 164), mise dans le cadre {f}"
            )
        );
        // Effacé, il rend son contenu : seule sa suppression est un changement,
        // et une note bougée entre-temps n'est que déplacée.
        let point = moteur.oplog_frontiers();
        ops::move_element(&humain, &c, 2000.0, 9.0).unwrap();
        ops::delete_element(&humain, &f).unwrap();
        humain.commit();
        sync(&humain, &moteur);
        let changes = human_changes(&moteur, &point, &engine).unwrap();
        assert_eq!(
            describe(&changes),
            format!(
                "Canevas « Canevas principal » (id root) :\n\
                 - cadre {f} supprimé : « G »\n\
                 - note {c} : déplacée de (2000, 0) à (2000, 9)"
            )
        );
        let point = moteur.oplog_frontiers();
        let g = ops::create_element(
            &humain,
            schema::ROOT_CANVAS,
            kind::CADRE,
            1.0,
            2.0,
            300.0,
            200.0,
            "H",
        )
        .unwrap();
        humain.commit();
        sync(&humain, &moteur);
        let changes = human_changes(&moteur, &point, &engine).unwrap();
        let ligne = format!("- cadre {g} ajouté en (1, 2), 300×200 : « H »");
        assert!(describe(&changes).ends_with(&ligne), "{changes:?}");
    }

    #[test]
    fn long_texts_are_cut_at_five_hundred_characters() {
        assert_eq!(TEXT_LIMIT, 500);
        let exact = "a".repeat(500);
        assert_eq!(quote(&exact), format!("« {exact} »"));
        let long = format!("{exact}b");
        assert_eq!(quote(&long), format!("« {exact}… »"));
        assert_eq!(quote("a\r\nb"), "« a / b »");
    }

    #[test]
    fn a_version_unknown_to_the_document_is_an_error() {
        let (moteur, _) = pair();
        let other = LoroDoc::new();
        other.set_peer_id(9).unwrap();
        ops::init_project(&other, "q").unwrap();
        other.commit();
        assert!(human_changes(&moteur, &other.oplog_frontiers(), &engine).is_err());
    }

    #[test]
    fn touches_name_the_fields_the_human_wrote() {
        let (moteur, humain) = pair();
        let a = note(&moteur, 0.0, "x");
        sync(&moteur, &humain);
        let from = moteur.oplog_vv();
        ops::move_element(&humain, &a, 1.0, 2.0).unwrap();
        ops::element_text(&humain, &a)
            .unwrap()
            .insert(0, "y")
            .unwrap();
        let b = note(&humain, 0.0, "b");
        let c = ops::create_note(&moteur, schema::ROOT_CANVAS, 0.0, 0.0, "c").unwrap();
        moteur.commit();
        sync(&moteur, &humain);
        let from_c = moteur.oplog_vv();
        ops::delete_element(&humain, &c).unwrap();
        // Hors du canevas : ni section, ni document ne comptent.
        ops::create_section(&humain, "S", 1.0).unwrap();
        humain.commit();
        sync(&humain, &moteur);
        let t = touched(&moteur, &from, &moteur.oplog_vv(), &engine);
        let fields = |s: &[&str]| s.iter().map(|f| f.to_string()).collect::<BTreeSet<_>>();
        assert_eq!(
            t[&a],
            Touch {
                created: false,
                deleted: false,
                fields: fields(&["text", "x", "y"])
            }
        );
        assert!(t[&b].created && !t[&b].deleted);
        assert!(t[&b].fields.contains("kind"));
        // Supprimé : plus de chemin vers ses champs, mais la suppression compte.
        assert_eq!(
            touched(&moteur, &from_c, &moteur.oplog_vv(), &engine)[&c],
            Touch {
                created: false,
                deleted: true,
                fields: BTreeSet::new()
            }
        );
        assert_eq!(t.len(), 3);
        // Depuis la version d'arrivée : rien.
        assert!(touched(&moteur, &moteur.oplog_vv(), &moteur.oplog_vv(), &engine).is_empty());
    }

    #[test]
    fn only_operations_after_the_start_count_even_inside_one_change() {
        let (moteur, humain) = pair();
        let a = note(&moteur, 0.0, "x");
        sync(&moteur, &humain);
        ops::move_element(&humain, &a, 1.0, 0.0).unwrap();
        humain.commit();
        sync(&humain, &moteur);
        let from = moteur.oplog_vv();
        ops::resize_element(&humain, &a, 30.0, 30.0).unwrap();
        humain.commit();
        sync(&humain, &moteur);
        // Les deux modifications de l'humain peuvent fusionner : seule la
        // seconde est après `from`.
        let t = touched(&moteur, &from, &moteur.oplog_vv(), &engine);
        assert_eq!(t[&a].fields.iter().collect::<Vec<_>>(), ["h", "w"]);
    }
}
