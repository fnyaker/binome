//! Opérations typées sur le document d'un projet.
//!
//! Elles ne valident pas : c'est à l'appelant de faire `doc.commit()` (ou de
//! passer par `Room::edit` côté serveur, qui s'en charge et diffuse le
//! changement).

use binome_langue::{tr, trn};
use loro::{LoroDoc, LoroMap, LoroText, LoroValue, ValueOrContainer};

use crate::places::Boite;
use crate::schema::{self, kind};
use crate::{CoreError, Result, cadres, new_id};

/// Prépare un document vide : métadonnées et canevas principal.
pub fn init_project(doc: &LoroDoc, name: &str) -> Result<()> {
    let meta = doc.get_map(schema::META);
    meta.insert("name", name)?;
    meta.insert("schema", schema::SCHEMA_VERSION)?;
    let root = doc
        .get_map(schema::CANVASES)
        .insert_container(schema::ROOT_CANVAS, LoroMap::new())?;
    root.insert("name", tr!("Canevas principal"))?;
    root.insert("parent", LoroValue::Null)?;
    // Crée les conteneurs racines pour qu'ils existent dans l'instantané.
    doc.get_map(schema::SECTIONS);
    doc.get_map(schema::DOCUMENTS);
    doc.get_map(schema::ELEMENTS);
    Ok(())
}

pub fn project_name(doc: &LoroDoc) -> Option<String> {
    string_of(&doc.get_map(schema::META), "name")
}

pub fn create_section(doc: &LoroDoc, name: &str, order: f64) -> Result<String> {
    let id = new_id();
    let s = doc
        .get_map(schema::SECTIONS)
        .insert_container(&id, LoroMap::new())?;
    s.insert("name", name)?;
    s.insert("order", order)?;
    Ok(id)
}

pub fn create_document(doc: &LoroDoc, section: &str, title: &str, body: &str) -> Result<String> {
    let id = new_id();
    let d = doc
        .get_map(schema::DOCUMENTS)
        .insert_container(&id, LoroMap::new())?;
    d.insert("title", title)?;
    d.insert("section", section)?;
    d.insert("order", 0.0)?;
    let text = d.insert_container("body", LoroText::new())?;
    text.insert(0, body)?;
    Ok(id)
}

/// La taille d'une tuile-portail.
pub const PORTAIL: (f64, f64) = (200.0, 120.0);

/// Crée un sous-canevas et la tuile-portail qui y mène depuis `parent`.
/// Renvoie `(id du canevas, id du portail)`.
pub fn create_subcanvas(
    doc: &LoroDoc,
    parent: &str,
    name: &str,
    x: f64,
    y: f64,
) -> Result<(String, String)> {
    ensure_canvas(doc, parent)?;
    let canvas_id = new_id();
    let c = doc
        .get_map(schema::CANVASES)
        .insert_container(&canvas_id, LoroMap::new())?;
    c.insert("name", name)?;
    c.insert("parent", parent)?;
    let portal = create_element(doc, parent, kind::PORTAL, x, y, PORTAIL.0, PORTAIL.1, name)?;
    element(doc, &portal)?.insert("target", canvas_id.as_str())?;
    Ok((canvas_id, portal))
}

#[allow(clippy::too_many_arguments)]
pub fn create_element(
    doc: &LoroDoc,
    canvas: &str,
    kind: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    text: &str,
) -> Result<String> {
    ensure_canvas(doc, canvas)?;
    let id = new_id();
    let e = doc
        .get_map(schema::ELEMENTS)
        .insert_container(&id, LoroMap::new())?;
    e.insert("canvas", canvas)?;
    e.insert("kind", kind)?;
    e.insert("x", x)?;
    e.insert("y", y)?;
    e.insert("w", w)?;
    e.insert("h", h)?;
    let t = e.insert_container("text", LoroText::new())?;
    t.insert(0, text)?;
    // Posé dans un cadre, il en fait partie.
    cadres::rejoindre(doc, &id)?;
    Ok(id)
}

pub fn create_note(doc: &LoroDoc, canvas: &str, x: f64, y: f64, text: &str) -> Result<String> {
    create_element(doc, canvas, kind::NOTE, x, y, 220.0, 140.0, text)
}

pub fn move_element(doc: &LoroDoc, id: &str, x: f64, y: f64) -> Result<()> {
    let e = element(doc, id)?;
    e.insert("x", x)?;
    e.insert("y", y)?;
    Ok(())
}

/// Le texte d'un élément (note, titre de portail).
pub fn element_text(doc: &LoroDoc, id: &str) -> Result<LoroText> {
    match element(doc, id)?.get("text") {
        Some(ValueOrContainer::Container(c)) => c
            .into_text()
            .map_err(|_| CoreError::NotFound(tr!("texte de {id}"))),
        _ => Err(CoreError::NotFound(tr!("texte de {id}"))),
    }
}

/// Remplace tout le texte d'un élément (note, titre de portail).
pub fn set_element_text(doc: &LoroDoc, id: &str, text: &str) -> Result<()> {
    let t = element_text(doc, id)?;
    t.delete(0, t.len_unicode())?;
    t.insert(0, text)?;
    Ok(())
}

/// Change la taille d'un élément, sans toucher à sa position.
pub fn resize_element(doc: &LoroDoc, id: &str, w: f64, h: f64) -> Result<()> {
    let e = element(doc, id)?;
    e.insert("w", w)?;
    e.insert("h", h)?;
    Ok(())
}

/// Le nom d'un canevas.
pub fn canvas_name(doc: &LoroDoc, id: &str) -> Result<String> {
    let c = child_map(&doc.get_map(schema::CANVASES), id)?;
    Ok(string_of(&c, "name").unwrap_or_default())
}

/// Le canevas parent d'un canevas (`None` pour le canevas principal).
pub fn canvas_parent(doc: &LoroDoc, id: &str) -> Result<Option<String>> {
    let c = child_map(&doc.get_map(schema::CANVASES), id)?;
    Ok(string_of(&c, "parent"))
}

/// Tous les canevas : `(id, nom, parent)`, triés par identifiant.
pub fn canvases(doc: &LoroDoc) -> Vec<(String, String, Option<String>)> {
    let mut out = Vec::new();
    doc.get_map(schema::CANVASES).for_each(|key, v| {
        if let ValueOrContainer::Container(c) = v
            && let Ok(m) = c.into_map()
        {
            out.push((
                key.to_string(),
                string_of(&m, "name").unwrap_or_default(),
                string_of(&m, "parent"),
            ));
        }
    });
    out.sort();
    out
}

/// Ce qu'un élément contient, lu d'un coup.
#[derive(Debug, Clone, PartialEq)]
pub struct ElementInfo {
    pub id: String,
    pub canvas: String,
    pub kind: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub text: String,
    /// Le canevas qu'ouvre un portail.
    pub target: Option<String>,
    /// Le cadre où il est (voir [`crate::cadres`]).
    pub cadre: Option<String>,
    /// Un cadre qui ne montre que son titre.
    pub plie: bool,
}

impl ElementInfo {
    pub fn boite(&self) -> Boite {
        (self.x, self.y, self.w, self.h)
    }
}

pub fn element_info(doc: &LoroDoc, id: &str) -> Result<ElementInfo> {
    let e = element(doc, id)?;
    Ok(ElementInfo {
        id: id.to_string(),
        canvas: string_of(&e, "canvas").unwrap_or_default(),
        kind: string_of(&e, "kind").unwrap_or_default(),
        x: number_of(&e, "x"),
        y: number_of(&e, "y"),
        w: number_of(&e, "w"),
        h: number_of(&e, "h"),
        text: element_text(doc, id)?.to_string(),
        target: string_of(&e, "target"),
        cadre: cadres::cadre_de(doc, &e),
        plie: cadres::est_plie(&e),
    })
}

/// Supprime un élément. Un portail ne supprime pas son canevas : il reste
/// accessible et pourra être rattaché ailleurs.
pub fn delete_element(doc: &LoroDoc, id: &str) -> Result<()> {
    doc.get_map(schema::ELEMENTS).delete(id)?;
    Ok(())
}

/// Ce sous-canevas peut-il se supprimer ? Le canevas principal reste, et un
/// canevas qui contient quelque chose aussi.
pub fn check_empty_canvas(doc: &LoroDoc, id: &str) -> Result<()> {
    if canvas_parent(doc, id)?.is_none() {
        return Err(CoreError::Refus(
            tr!("le canevas principal ne se supprime pas").into(),
        ));
    }
    let enfants = canvases(doc)
        .iter()
        .filter(|(_, _, parent)| parent.as_deref() == Some(id))
        .count();
    match elements_of(doc, id).len() + enfants {
        0 => Ok(()),
        reste => Err(CoreError::Refus(trn!(
            reste,
            "il n'est pas vide, il reste {n} élément ou sous-canevas à retirer d'abord",
            "il n'est pas vide, il reste {n} éléments ou sous-canevas à retirer d'abord"
        ))),
    }
}

/// Supprime un sous-canevas vide, et les portails qui y mènent.
pub fn delete_empty_canvas(doc: &LoroDoc, id: &str) -> Result<()> {
    check_empty_canvas(doc, id)?;
    for portail in portals_to(doc, id) {
        delete_element(doc, &portail)?;
    }
    doc.get_map(schema::CANVASES).delete(id)?;
    Ok(())
}

/// Les portails qui mènent à un canevas.
pub fn portals_to(doc: &LoroDoc, canvas: &str) -> Vec<String> {
    let mut out = Vec::new();
    doc.get_map(schema::ELEMENTS).for_each(|key, v| {
        if let ValueOrContainer::Container(c) = v
            && let Ok(m) = c.into_map()
            && string_of(&m, "target").as_deref() == Some(canvas)
        {
            out.push(key.to_string());
        }
    });
    out.sort();
    out
}

/// Ce que Binome a noté sur un élément, hors de ce que l'humain y écrit.
pub fn marque(doc: &LoroDoc, id: &str, cle: &str) -> Option<String> {
    string_of(&element(doc, id).ok()?, cle)
}

pub fn marquer(doc: &LoroDoc, id: &str, cle: &str, valeur: &str) -> Result<()> {
    element(doc, id)?.insert(cle, valeur)?;
    Ok(())
}

/// Le titre et le texte d'un document, par son id ou son titre.
pub fn document(doc: &LoroDoc, reference: &str) -> Option<(String, String)> {
    let docs = doc.get_map(schema::DOCUMENTS);
    let lire = |d: &LoroMap| {
        let corps = match d.get("body") {
            Some(ValueOrContainer::Container(c)) => c.into_text().ok()?.to_string(),
            _ => String::new(),
        };
        Some((string_of(d, "title").unwrap_or_default(), corps))
    };
    if let Ok(d) = child_map(&docs, reference) {
        return lire(&d);
    }
    let voulu = reference.trim().to_lowercase();
    let mut trouve = None;
    docs.for_each(|_, v| {
        if let ValueOrContainer::Container(c) = v
            && let Ok(d) = c.into_map()
            && string_of(&d, "title").is_some_and(|t| t.trim().to_lowercase() == voulu)
        {
            trouve = trouve.take().or_else(|| lire(&d));
        }
    });
    trouve
}

/// Les ids de tous les documents, triés.
pub fn documents(doc: &LoroDoc) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    doc.get_map(schema::DOCUMENTS)
        .for_each(|id, _| out.push(id.to_string()));
    out.sort();
    out
}

/// Les éléments posés sur un canevas, sous forme d'identifiants.
pub fn elements_of(doc: &LoroDoc, canvas: &str) -> Vec<String> {
    let mut out = Vec::new();
    doc.get_map(schema::ELEMENTS).for_each(|key, v| {
        if let ValueOrContainer::Container(c) = v
            && let Ok(m) = c.into_map()
            && string_of(&m, "canvas").as_deref() == Some(canvas)
        {
            out.push(key.to_string());
        }
    });
    out
}

pub(crate) fn element(doc: &LoroDoc, id: &str) -> Result<LoroMap> {
    child_map(&doc.get_map(schema::ELEMENTS), id)
}

fn ensure_canvas(doc: &LoroDoc, id: &str) -> Result<()> {
    child_map(&doc.get_map(schema::CANVASES), id).map(|_| ())
}

pub(crate) fn child_map(parent: &LoroMap, id: &str) -> Result<LoroMap> {
    match parent.get(id) {
        Some(ValueOrContainer::Container(c)) => c
            .into_map()
            .map_err(|_| CoreError::NotFound(id.to_string())),
        _ => Err(CoreError::NotFound(id.to_string())),
    }
}

pub(crate) fn string_of(map: &LoroMap, key: &str) -> Option<String> {
    match map.get(key) {
        Some(ValueOrContainer::Value(LoroValue::String(s))) => Some(s.to_string()),
        _ => None,
    }
}

/// Un nombre du document (les clients peuvent l'écrire en entier ou en décimal).
pub(crate) fn number_of(map: &LoroMap, key: &str) -> f64 {
    match map.get(key) {
        Some(ValueOrContainer::Value(LoroValue::Double(n))) => n,
        Some(ValueOrContainer::Value(LoroValue::I64(n))) => n as f64,
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use loro::ExportMode;

    #[test]
    fn a_document_is_found_by_its_id_or_title_and_an_element_carries_marks() {
        let doc = LoroDoc::new();
        init_project(&doc, "P").unwrap();
        let s = create_section(&doc, "S", 0.0).unwrap();
        let d = create_document(&doc, &s, "Cahier des charges", "Tout").unwrap();
        let lu = Some(("Cahier des charges".to_string(), "Tout".to_string()));
        assert_eq!(document(&doc, &d), lu);
        assert_eq!(document(&doc, " cahier DES charges "), lu);
        assert_eq!(document(&doc, "Autre"), None);
        let n = create_note(&doc, schema::ROOT_CANVAS, 0.0, 0.0, "x").unwrap();
        assert_eq!(marque(&doc, &n, "flux"), None);
        marquer(&doc, &n, "flux", "a:b").unwrap();
        assert_eq!(marque(&doc, &n, "flux").as_deref(), Some("a:b"));
        assert!(marquer(&doc, "absent", "flux", "x").is_err());
    }

    #[test]
    fn project_round_trip() {
        let doc = LoroDoc::new();
        init_project(&doc, "Physique quantique").unwrap();
        let note = create_note(&doc, schema::ROOT_CANVAS, 10.0, 20.0, "Bonjour").unwrap();
        let (sub, portal) =
            create_subcanvas(&doc, schema::ROOT_CANVAS, "Détails", 300.0, 0.0).unwrap();
        create_note(&doc, &sub, 0.0, 0.0, "Dans le sous-canevas").unwrap();
        doc.commit();

        let copy = LoroDoc::new();
        copy.import(&doc.export(ExportMode::Snapshot).unwrap())
            .unwrap();
        assert_eq!(project_name(&copy).as_deref(), Some("Physique quantique"));
        let mut root = elements_of(&copy, schema::ROOT_CANVAS);
        root.sort();
        let mut expected = vec![note.clone(), portal];
        expected.sort();
        assert_eq!(root, expected);
        assert_eq!(elements_of(&copy, &sub).len(), 1);
        assert_eq!(element_text(&copy, &note).unwrap().to_string(), "Bonjour");
    }

    #[test]
    fn only_an_empty_subcanvas_is_deleted_with_every_door_to_it() {
        let doc = LoroDoc::new();
        init_project(&doc, "P").unwrap();
        let (sub, porte) = create_subcanvas(&doc, schema::ROOT_CANVAS, "Essais", 0.0, 0.0).unwrap();
        let (autre, _) = create_subcanvas(&doc, schema::ROOT_CANVAS, "Autre", 9.0, 0.0).unwrap();
        let note = create_note(&doc, &sub, 0.0, 0.0, "x").unwrap();
        let (dedans, _) = create_subcanvas(&doc, &sub, "Dedans", 0.0, 0.0).unwrap();
        assert_eq!(portals_to(&doc, &sub), vec![porte.clone()]);

        let refus = |id: &str| check_empty_canvas(&doc, id).unwrap_err().to_string();
        assert!(refus(schema::ROOT_CANVAS).contains("principal"));
        assert!(check_empty_canvas(&doc, "absent").is_err());
        // Une note, un portail et un sous-canevas.
        assert!(refus(&sub).contains("il reste 3 éléments"));
        assert!(delete_empty_canvas(&doc, &sub).is_err());
        delete_element(&doc, &note).unwrap();
        for p in portals_to(&doc, &dedans) {
            delete_element(&doc, &p).unwrap();
        }
        // Sans portail, le sous-canevas de dedans est toujours là.
        assert!(refus(&sub).contains("il reste 1 élément "));
        delete_empty_canvas(&doc, &dedans).unwrap();
        delete_empty_canvas(&doc, &sub).unwrap();
        assert!(!elements_of(&doc, schema::ROOT_CANVAS).contains(&porte));
        let ids: Vec<_> = canvases(&doc).into_iter().map(|(id, _, _)| id).collect();
        assert!(!ids.contains(&sub) && !ids.contains(&dedans) && ids.contains(&autre));
        assert_eq!(portals_to(&doc, &autre).len(), 1);
    }

    #[test]
    fn unknown_canvas_is_rejected() {
        let doc = LoroDoc::new();
        init_project(&doc, "p").unwrap();
        assert!(create_note(&doc, "absent", 0.0, 0.0, "").is_err());
    }

    #[test]
    fn concurrent_moves_converge() {
        let a = LoroDoc::new();
        init_project(&a, "p").unwrap();
        let id = create_note(&a, schema::ROOT_CANVAS, 0.0, 0.0, "x").unwrap();
        a.commit();
        let b = LoroDoc::new();
        b.import(&a.export(ExportMode::Snapshot).unwrap()).unwrap();

        move_element(&a, &id, 1.0, 1.0).unwrap();
        a.commit();
        move_element(&b, &id, 2.0, 2.0).unwrap();
        b.commit();
        a.import(&b.export(ExportMode::all_updates()).unwrap())
            .unwrap();
        b.import(&a.export(ExportMode::all_updates()).unwrap())
            .unwrap();
        assert_eq!(a.get_deep_value(), b.get_deep_value());
    }

    fn json(doc: &LoroDoc) -> serde_json::Value {
        serde_json::to_value(doc.get_deep_value()).unwrap()
    }

    #[test]
    fn sections_and_documents_are_stored_under_their_id() {
        let doc = LoroDoc::new();
        init_project(&doc, "p").unwrap();
        let s = create_section(&doc, "Sources", 2.0).unwrap();
        let d = create_document(&doc, &s, "Notes", "Premier jet").unwrap();
        let v = json(&doc);
        assert_eq!(v["sections"][&s]["name"], "Sources");
        assert_eq!(v["sections"][&s]["order"], 2.0);
        assert_eq!(v["documents"][&d]["title"], "Notes");
        assert_eq!(v["documents"][&d]["section"], s.as_str());
        assert_eq!(v["documents"][&d]["body"], "Premier jet");
    }

    #[test]
    fn move_and_delete_change_the_element() {
        let doc = LoroDoc::new();
        init_project(&doc, "p").unwrap();
        let id = create_note(&doc, schema::ROOT_CANVAS, 0.0, 0.0, "x").unwrap();
        move_element(&doc, &id, 12.0, 34.0).unwrap();
        let v = json(&doc);
        assert_eq!(v["elements"][&id]["x"], 12.0);
        assert_eq!(v["elements"][&id]["y"], 34.0);
        delete_element(&doc, &id).unwrap();
        assert!(elements_of(&doc, schema::ROOT_CANVAS).is_empty());
        assert!(move_element(&doc, &id, 1.0, 1.0).is_err());
    }

    #[test]
    fn the_text_of_an_element_is_replaced_entirely() {
        let doc = LoroDoc::new();
        init_project(&doc, "p").unwrap();
        let id = create_note(&doc, schema::ROOT_CANVAS, 0.0, 0.0, "ancien texte").unwrap();
        set_element_text(&doc, &id, "nouveau").unwrap();
        assert_eq!(element_text(&doc, &id).unwrap().to_string(), "nouveau");
        set_element_text(&doc, &id, "").unwrap();
        assert_eq!(element_text(&doc, &id).unwrap().to_string(), "");
        assert!(set_element_text(&doc, "absent", "x").is_err());
    }

    #[test]
    fn an_element_can_be_resized() {
        let doc = LoroDoc::new();
        init_project(&doc, "p").unwrap();
        let id = create_note(&doc, schema::ROOT_CANVAS, 1.0, 2.0, "x").unwrap();
        resize_element(&doc, &id, 300.0, 50.0).unwrap();
        let v = json(&doc);
        assert_eq!(v["elements"][&id]["w"], 300.0);
        assert_eq!(v["elements"][&id]["h"], 50.0);
        assert_eq!(v["elements"][&id]["x"], 1.0, "la position ne bouge pas");
        assert!(resize_element(&doc, "absent", 1.0, 1.0).is_err());
    }

    #[test]
    fn canvases_are_listed_with_their_name_and_parent() {
        let doc = LoroDoc::new();
        init_project(&doc, "p").unwrap();
        let (b, _) = create_subcanvas(&doc, schema::ROOT_CANVAS, "B", 0.0, 0.0).unwrap();
        let (a, _) = create_subcanvas(&doc, &b, "A", 0.0, 0.0).unwrap();
        assert_eq!(
            canvas_name(&doc, schema::ROOT_CANVAS).unwrap(),
            "Canevas principal"
        );
        assert_eq!(canvas_name(&doc, &b).unwrap(), "B");
        assert_eq!(canvas_parent(&doc, schema::ROOT_CANVAS).unwrap(), None);
        assert_eq!(canvas_parent(&doc, &b).unwrap().as_deref(), Some("root"));
        assert_eq!(
            canvas_parent(&doc, &a).unwrap().as_deref(),
            Some(b.as_str())
        );
        assert!(canvas_name(&doc, "absent").is_err());
        assert!(canvas_parent(&doc, "absent").is_err());
        let mut expected = vec![
            ("root".to_string(), "Canevas principal".to_string(), None),
            (b.clone(), "B".to_string(), Some("root".to_string())),
            (a.clone(), "A".to_string(), Some(b.clone())),
        ];
        expected.sort();
        assert_eq!(canvases(&doc), expected, "triés par identifiant");
    }

    #[test]
    fn element_info_describes_notes_and_portals() {
        let doc = LoroDoc::new();
        init_project(&doc, "p").unwrap();
        let note = create_element(
            &doc,
            schema::ROOT_CANVAS,
            kind::NOTE,
            1.5,
            -2.0,
            30.0,
            40.0,
            "salut\nle monde",
        )
        .unwrap();
        let info = element_info(&doc, &note).unwrap();
        assert_eq!(
            info,
            ElementInfo {
                id: note.clone(),
                canvas: "root".into(),
                kind: "note".into(),
                x: 1.5,
                y: -2.0,
                w: 30.0,
                h: 40.0,
                text: "salut\nle monde".into(),
                target: None,
                cadre: None,
                plie: false,
            }
        );
        let (sub, portal) =
            create_subcanvas(&doc, schema::ROOT_CANVAS, "Détails", 5.0, 6.0).unwrap();
        let info = element_info(&doc, &portal).unwrap();
        assert_eq!(info.kind, "portal");
        assert_eq!(info.target.as_deref(), Some(sub.as_str()));
        assert_eq!(info.text, "Détails");
        assert_eq!((info.w, info.h), (200.0, 120.0));
        assert!(element_info(&doc, "absent").is_err());
    }

    #[test]
    fn element_info_reads_integer_coordinates_too() {
        let doc = LoroDoc::new();
        init_project(&doc, "p").unwrap();
        let id = create_note(&doc, schema::ROOT_CANVAS, 0.0, 0.0, "x").unwrap();
        element(&doc, &id).unwrap().insert("x", 7_i64).unwrap();
        assert_eq!(element_info(&doc, &id).unwrap().x, 7.0);
    }

    #[test]
    fn every_document_is_listed() {
        let doc = LoroDoc::new();
        init_project(&doc, "p").unwrap();
        assert!(documents(&doc).is_empty());
        let s = create_section(&doc, "S", 0.0).unwrap();
        let mut ids: Vec<String> = (0..2)
            .map(|_| create_document(&doc, &s, "D", "c").unwrap())
            .collect();
        ids.sort();
        assert_eq!(documents(&doc), ids);
    }
}
