//! Opérations typées sur le document d'un projet.
//!
//! Elles ne valident pas : c'est à l'appelant de faire `doc.commit()` (ou de
//! passer par `Room::edit` côté serveur, qui s'en charge et diffuse le
//! changement).

use loro::{LoroDoc, LoroMap, LoroText, LoroValue, ValueOrContainer};

use crate::schema::{self, kind};
use crate::{CoreError, Result, new_id};

/// Prépare un document vide : métadonnées et canevas principal.
pub fn init_project(doc: &LoroDoc, name: &str) -> Result<()> {
    let meta = doc.get_map(schema::META);
    meta.insert("name", name)?;
    meta.insert("schema", schema::SCHEMA_VERSION)?;
    let root = doc
        .get_map(schema::CANVASES)
        .insert_container(schema::ROOT_CANVAS, LoroMap::new())?;
    root.insert("name", "Canevas principal")?;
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
    let portal = create_element(doc, parent, kind::PORTAL, x, y, 200.0, 120.0, name)?;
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
            .map_err(|_| CoreError::NotFound(format!("texte de {id}"))),
        _ => Err(CoreError::NotFound(format!("texte de {id}"))),
    }
}

/// Supprime un élément. Un portail ne supprime pas son canevas : il reste
/// accessible et pourra être rattaché ailleurs.
pub fn delete_element(doc: &LoroDoc, id: &str) -> Result<()> {
    doc.get_map(schema::ELEMENTS).delete(id)?;
    Ok(())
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

fn element(doc: &LoroDoc, id: &str) -> Result<LoroMap> {
    child_map(&doc.get_map(schema::ELEMENTS), id)
}

fn ensure_canvas(doc: &LoroDoc, id: &str) -> Result<()> {
    child_map(&doc.get_map(schema::CANVASES), id).map(|_| ())
}

fn child_map(parent: &LoroMap, id: &str) -> Result<LoroMap> {
    match parent.get(id) {
        Some(ValueOrContainer::Container(c)) => c
            .into_map()
            .map_err(|_| CoreError::NotFound(id.to_string())),
        _ => Err(CoreError::NotFound(id.to_string())),
    }
}

fn string_of(map: &LoroMap, key: &str) -> Option<String> {
    match map.get(key) {
        Some(ValueOrContainer::Value(LoroValue::String(s))) => Some(s.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use loro::ExportMode;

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
}
