//! Refaire le document d'un projet venu d'un fichier (voir `docs/partage.md`).
//!
//! Le fichier n'est pas sûr : rien n'y est repris tel quel. Un document neuf
//! est écrit objet par objet, avec les seuls champs connus, chacun vérifié. Ce
//! qui ne va pas est laissé de côté et dit. Les accords (le réseau d'une
//! carte), les observations et l'historique ne passent jamais.

use std::collections::{HashMap, HashSet};

use binome_langue::tr;
use loro::{LoroDoc, LoroMap, LoroText, LoroValue};
use serde_json::{Map, Value};

use crate::cartes::{Champ, Manifest};
use crate::modeles::{self, Modele};
use crate::projets::Recu;
use crate::schema::{self, ROOT_CANVAS, kind};
use crate::{Result, memoire};

pub const MAX_CANEVAS: usize = 2_000;
pub const MAX_ELEMENTS: usize = 20_000;
pub const MAX_DOCUMENTS: usize = 5_000;
pub const MAX_SIGNETS: usize = 500;
/// Le code d'une carte (HTML, CSS et JS), en octets.
const MAX_CODE: usize = 4 << 20;
/// Un nom, un titre court.
const MAX_NOM: usize = 200;
/// Au-delà, un élément serait introuvable sur le canevas.
const LOIN: f64 = 1_000_000.0;
const GRAND: f64 = 20_000.0;

/// Ce que l'import a fait.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bilan {
    pub elements: usize,
    pub cartes: usize,
    /// Les cartes qui demandent des sites : leur accord est à redonner.
    pub reseau: usize,
    pub canevas: usize,
    pub documents: usize,
    pub modeles: usize,
    /// Ce qui a été laissé de côté, et pourquoi.
    pub ecarts: Vec<String>,
}

/// Un id écrit par Binome : jamais un chemin, ni une clé démesurée.
fn id_sur(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn court(v: &Value) -> String {
    v.as_str()
        .unwrap_or_default()
        .chars()
        .take(MAX_NOM)
        .collect()
}

fn nombre(v: &Value, defaut: f64, min: f64, max: f64) -> f64 {
    v.as_f64().unwrap_or(defaut).clamp(min, max)
}

/// Les objets rangés sous `cle`, `max` au plus ; ceux de trop, ou dont l'id ne
/// va pas, sont dits.
fn objets<'a>(
    source: &'a Value,
    cle: &str,
    (max, quoi): (usize, &str),
    ecarts: &mut Vec<String>,
) -> Vec<(&'a str, &'a Map<String, Value>)> {
    let Some(tous) = source[cle].as_object() else {
        return Vec::new();
    };
    let mut bons: Vec<_> = tous
        .iter()
        .filter(|(id, _)| id_sur(id))
        .filter_map(|(id, v)| Some((id.as_str(), v.as_object()?)))
        .collect();
    let mauvais = tous.len() - bons.len();
    if mauvais > 0 {
        ecarts.push(tr!("Illisibles : {mauvais} ({quoi})"));
    }
    if bons.len() > max {
        ecarts.push(tr!(
            "En trop : {} ({quoi}, {max} au plus)",
            bons.len() - max
        ));
        bons.truncate(max);
    }
    bons
}

fn champ<'a>(o: &'a Map<String, Value>, cle: &str) -> &'a Value {
    o.get(cle).unwrap_or(&Value::Null)
}

fn poser_texte(m: &LoroMap, cle: &str, texte: &str) -> Result<()> {
    m.insert_container(cle, LoroText::new())?.insert(0, texte)?;
    Ok(())
}

/// Les canevas reliés au principal, du haut vers le bas : un parent perdu ou
/// un cercle ferait tourner l'interface en rond.
fn relies<'a>(tous: &[(&'a str, &'a Map<String, Value>)]) -> Vec<(&'a str, &'a str)> {
    let mut enfants: HashMap<&str, Vec<&str>> = HashMap::new();
    for (id, c) in tous.iter().filter(|(id, _)| *id != ROOT_CANVAS) {
        if let Some(parent) = champ(c, "parent").as_str() {
            enfants.entry(parent).or_default().push(id);
        }
    }
    let mut out = Vec::new();
    let mut file = vec![ROOT_CANVAS];
    // Chaque liste d'enfants n'est prise qu'une fois : la visite finit.
    while let Some(parent) = file.pop() {
        for id in enfants.remove(parent).unwrap_or_default() {
            out.push((id, parent));
            file.push(id);
        }
    }
    out
}

/// Remplit un document neuf (déjà passé par [`crate::ops::init_project`]) avec
/// celui du fichier. `agents` : le nouvel id de chaque agent du fichier.
/// Les flux sont à `binome-flux`.
pub fn reconstruire(
    doc: &LoroDoc,
    source: &Value,
    agents: &HashMap<String, String>,
) -> Result<Bilan> {
    let mut b = Bilan::default();

    let sections = objets(
        source,
        "sections",
        (MAX_DOCUMENTS, "sections"),
        &mut b.ecarts,
    );
    for (id, s) in &sections {
        let m = doc
            .get_map(schema::SECTIONS)
            .insert_container(id, LoroMap::new())?;
        m.insert("name", court(champ(s, "name")))?;
        m.insert("order", nombre(champ(s, "order"), 0.0, -LOIN, LOIN))?;
    }
    for (id, d) in objets(
        source,
        "documents",
        (MAX_DOCUMENTS, "documents"),
        &mut b.ecarts,
    ) {
        let section = champ(d, "section").as_str().unwrap_or_default();
        if !sections.iter().any(|(s, _)| *s == section) {
            b.ecarts.push(tr!(
                "Document « {} » : sa section manque",
                court(champ(d, "title"))
            ));
            continue;
        }
        let m = doc
            .get_map(schema::DOCUMENTS)
            .insert_container(id, LoroMap::new())?;
        m.insert("title", court(champ(d, "title")))?;
        m.insert("section", section)?;
        m.insert("order", nombre(champ(d, "order"), 0.0, -LOIN, LOIN))?;
        poser_texte(&m, "body", champ(d, "body").as_str().unwrap_or_default())?;
        b.documents += 1;
    }

    let canevas = objets(source, "canvases", (MAX_CANEVAS, "canevas"), &mut b.ecarts);
    let gardes = relies(&canevas);
    let perdus = canevas.iter().filter(|(id, _)| *id != ROOT_CANVAS).count() - gardes.len();
    if perdus > 0 {
        b.ecarts
            .push(tr!("Canevas sans lien avec le principal : {perdus}"));
    }
    let noms: HashMap<&str, String> = canevas
        .iter()
        .map(|(id, c)| (*id, court(champ(c, "name"))))
        .collect();
    let table = doc.get_map(schema::CANVASES);
    for (id, parent) in &gardes {
        let m = table.insert_container(id, LoroMap::new())?;
        m.insert("name", noms[id].as_str())?;
        m.insert("parent", *parent)?;
        b.canevas += 1;
    }
    let connus: HashSet<&str> = gardes
        .iter()
        .map(|(id, _)| *id)
        .chain([ROOT_CANVAS])
        .collect();

    let elements = objets(
        source,
        "elements",
        (MAX_ELEMENTS, tr!("éléments")),
        &mut b.ecarts,
    );
    // Un cadre et ce qu'il contient sont sur le même canevas.
    let cadres: HashMap<&str, &str> = elements
        .iter()
        .filter(|(_, e)| champ(e, "kind") == kind::CADRE)
        .filter_map(|(id, e)| Some((*id, champ(e, "canvas").as_str()?)))
        .collect();
    for (id, e) in &elements {
        match element(doc, id, e, &connus, &cadres, agents) {
            Ok(carte) => {
                b.elements += 1;
                if let Some(m) = carte {
                    b.cartes += 1;
                    b.reseau += usize::from(!m.reseau.is_empty());
                }
            }
            Err(Refus::Dit(pourquoi)) => {
                let titre: String = court(champ(e, "text")).chars().take(60).collect();
                b.ecarts.push(tr!("Élément « {titre} » : {pourquoi}"));
            }
            Err(Refus::Panne(e)) => return Err(e),
        }
    }

    for (id, m) in objets(
        source,
        "modeles",
        (MAX_CANEVAS, tr!("modèles")),
        &mut b.ecarts,
    ) {
        match Modele::lire(&Value::Object(m.clone())) {
            Ok(m) => {
                modeles::enregistrer(doc, &m)?;
                b.modeles += 1;
            }
            Err(e) => b.ecarts.push(tr!("Modèle « {id} » : {e}")),
        }
    }
    if let Ok(recu) = serde_json::from_value::<Recu>(source[schema::MODELE_DE_PROJET].clone()) {
        crate::projets::ecrire_recu(doc, &recu)?;
    }
    for (_, n) in objets(
        source,
        "memoire",
        (memoire::MAX_NOTES, "notes"),
        &mut b.ecarts,
    ) {
        let texte = |cle| champ(n, cle).as_str().unwrap_or_default();
        let note = memoire::Note {
            id: None,
            titre: texte("titre"),
            texte: texte("texte"),
            epingle: Some(champ(n, "epingle") == &Value::Bool(true)),
            auteur: &court(champ(n, "auteur")),
            quand: &court(champ(n, "quand")),
        };
        if let Err(e) = memoire::retenir(doc, &note, false) {
            b.ecarts.push(tr!("Mémoire : {e}"));
        }
    }
    let signets = objets(source, "signets", (MAX_SIGNETS, "vues"), &mut b.ecarts);
    for (id, s) in signets {
        let canevas = champ(s, "canevas").as_str().unwrap_or_default();
        if !connus.contains(canevas) {
            continue;
        }
        let m = doc
            .get_map("signets")
            .insert_container(id, LoroMap::new())?;
        m.insert("nom", court(champ(s, "nom")))?;
        m.insert("canevas", canevas)?;
        for (cle, min, max) in [
            ("x", -LOIN, LOIN),
            ("y", -LOIN, LOIN),
            ("w", 1.0, LOIN),
            ("h", 1.0, LOIN),
            ("ordre", -LOIN, LOIN),
        ] {
            m.insert(cle, nombre(champ(s, cle), min.max(0.0), min, max))?;
        }
    }
    Ok(b)
}

enum Refus {
    Dit(String),
    Panne(crate::CoreError),
}

impl<E: Into<crate::CoreError>> From<E> for Refus {
    fn from(e: E) -> Self {
        Refus::Panne(e.into())
    }
}

/// Écrit un élément ; rend le manifeste si c'est une carte. Un refus n'a rien
/// écrit.
fn element(
    doc: &LoroDoc,
    id: &str,
    e: &Map<String, Value>,
    canevas: &HashSet<&str>,
    cadres: &HashMap<&str, &str>,
    agents: &HashMap<String, String>,
) -> std::result::Result<Option<Manifest>, Refus> {
    let dit = |t: &str| Err(Refus::Dit(t.into()));
    let sur = champ(e, "canvas").as_str().unwrap_or_default();
    if !canevas.contains(sur) {
        return dit(tr!("son canevas manque"));
    }
    let sorte = champ(e, "kind").as_str().unwrap_or_default();
    if ![kind::NOTE, kind::PORTAL, kind::CARTE, kind::CADRE].contains(&sorte) {
        return dit("genre inconnu");
    }
    let cible = champ(e, "target").as_str().unwrap_or_default();
    if sorte == kind::PORTAL && !canevas.contains(cible) {
        return dit(tr!("il mène à un canevas qui manque"));
    }
    let manifeste = match sorte {
        kind::CARTE => Some(Manifest::lire(champ(e, "manifeste")).map_err(Refus::Dit)?),
        _ => None,
    };
    let code = |c: Champ| champ(e, c.nom()).as_str().unwrap_or_default();
    if Champ::TOUS.iter().map(|c| code(*c).len()).sum::<usize>() > MAX_CODE {
        return dit(tr!("son code dépasse 4 Mio"));
    }

    let m = doc
        .get_map(schema::ELEMENTS)
        .insert_container(id, LoroMap::new())?;
    m.insert("canvas", sur)?;
    m.insert("kind", sorte)?;
    for (cle, defaut, min, max) in [
        ("x", 0.0, -LOIN, LOIN),
        ("y", 0.0, -LOIN, LOIN),
        ("w", 220.0, 1.0, GRAND),
        ("h", 140.0, 1.0, GRAND),
    ] {
        m.insert(cle, nombre(champ(e, cle), defaut, min, max))?;
    }
    if let Some(z) = champ(e, "z").as_f64() {
        m.insert("z", z.clamp(-LOIN, LOIN))?;
    }
    poser_texte(&m, "text", champ(e, "text").as_str().unwrap_or_default())?;
    if sorte == kind::PORTAL {
        m.insert("target", cible)?;
    }
    if sorte == kind::CADRE && champ(e, "plie") == &Value::Bool(true) {
        m.insert("plie", true)?;
    }
    if sorte != kind::CADRE
        && let Some(cadre) = champ(e, "cadre").as_str()
        && cadres.get(cadre) == Some(&sur)
    {
        m.insert("cadre", cadre)?;
    }
    let Some(manifeste) = manifeste else {
        return Ok(None);
    };
    for c in Champ::TOUS {
        if c.facultatif() && code(c).is_empty() {
            continue;
        }
        poser_texte(&m, c.nom(), code(c))?;
    }
    m.insert("manifeste", valeur(&manifeste.json()))?;
    let etat = m.insert_container("etat", LoroMap::new())?;
    for (cle, v) in champ(e, "etat").as_object().into_iter().flatten() {
        if !v.is_null() {
            etat.insert(cle, valeur(v))?;
        }
    }
    if let Some(agent) = champ(e, "createur").as_str().and_then(|a| agents.get(a)) {
        m.insert("createur", agent.as_str())?;
    }
    // Ni `reseauAccorde`, ni `backendAccorde`, ni leurs refus, ni `fichiersConfies` : l'humain d'ici redonne ses accords.
    for cle in ["couleursPropres", "modele", "parametres"] {
        let v = champ(e, cle);
        let attendu = match cle {
            "couleursPropres" => v.is_array(),
            _ => v.is_object(),
        };
        if attendu {
            m.insert(cle, valeur(v))?;
        }
    }
    Ok(Some(manifeste))
}

fn valeur(v: &Value) -> LoroValue {
    serde_json::from_value(v.clone()).unwrap_or(LoroValue::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops;
    use serde_json::json;

    fn refaire(source: Value) -> (Value, Bilan) {
        let doc = LoroDoc::new();
        ops::init_project(&doc, "p").unwrap();
        let agents = HashMap::from([("vieux".to_string(), "neuf".to_string())]);
        let b = reconstruire(&doc, &source, &agents).unwrap();
        doc.commit();
        (serde_json::to_value(doc.get_deep_value()).unwrap(), b)
    }

    fn carte(plus: Value) -> Value {
        let mut c = json!({ "canvas": "root", "kind": "carte", "x": 1.0, "y": 2.0, "w": 300.0,
            "h": 200.0, "text": "Météo", "html": "<p>x</p>", "css": "p{}", "js": "go()", "rust": "fn f() {}",
            "manifeste": { "reseau": ["https://a.fr"] }, "etat": { "ville": "Lyon", "rien": null },
            "createur": "vieux" });
        for (k, v) in plus.as_object().unwrap() {
            c[k] = v.clone();
        }
        c
    }

    #[test]
    fn a_project_comes_back_as_it_was() {
        let doc = LoroDoc::new();
        ops::init_project(&doc, "p").unwrap();
        let s = ops::create_section(&doc, "Notes", 2.0).unwrap();
        let d = ops::create_document(&doc, &s, "Plan", "# Un").unwrap();
        let (c, portail) = ops::create_subcanvas(&doc, "root", "Détail", 5.0, 6.0).unwrap();
        let n = ops::create_note(&doc, &c, 7.0, 8.0, "bonjour").unwrap();
        let cadre = crate::cadres::creer(&doc, &c, "Groupe", std::slice::from_ref(&n)).unwrap();
        doc.commit();
        let source = serde_json::to_value(doc.get_deep_value()).unwrap();
        let (v, b) = refaire(source.clone());
        assert_eq!(v["documents"][&d], source["documents"][&d]);
        assert_eq!(v["sections"], source["sections"]);
        assert_eq!(v["canvases"], source["canvases"]);
        assert_eq!(v["elements"], source["elements"]);
        assert_eq!(v["elements"][&n]["cadre"], cadre);
        assert_eq!(v["elements"][&portail]["target"], c);
        assert_eq!((b.elements, b.canevas, b.documents, b.cartes), (3, 1, 1, 0));
        assert_eq!(b.ecarts, Vec::<String>::new());
    }

    #[test]
    fn a_card_keeps_its_code_and_state_but_no_grant() {
        let (v, b) = refaire(json!({ "elements": { "c1": carte(json!({
            "reseauAccorde": ["https://a.fr"], "reseauRefuse": ["https://b.fr"],
            "backendAccorde": ["reseau"], "backendRefuse": ["toujours"], "backend": "import binome",
            "fichiersConfies": ["a.csv"],
            "couleursPropres": ["red"], "modele": { "id": "m" }, "parametres": 3,
            "inconnu": "x", "z": 4.0 })) } }));
        let c = &v["elements"]["c1"];
        assert_eq!(c["html"], "<p>x</p>");
        assert_eq!(c["js"], "go()");
        assert_eq!(c["rust"], "fn f() {}");
        assert_eq!(c["backend"], "import binome");
        assert_eq!(c["etat"], json!({ "ville": "Lyon" }));
        assert_eq!(c["createur"], "neuf");
        assert_eq!(c["manifeste"], json!({ "reseau": ["https://a.fr"] }));
        assert_eq!(c["couleursPropres"], json!(["red"]));
        assert_eq!(c["modele"], json!({ "id": "m" }));
        assert_eq!(c["z"], 4.0);
        for absent in [
            "reseauAccorde",
            "reseauRefuse",
            "backendAccorde",
            "backendRefuse",
            "fichiersConfies",
            "parametres",
            "inconnu",
        ] {
            assert!(c.get(absent).is_none(), "{absent}");
        }
        assert_eq!((b.cartes, b.reseau, b.elements), (1, 1, 1));
        let (v, b) = refaire(json!({ "elements": { "c1":
            carte(json!({ "manifeste": {}, "createur": "autre" })) } }));
        assert!(v["elements"]["c1"].get("createur").is_none());
        assert_eq!((b.cartes, b.reseau), (1, 0));
    }

    #[test]
    fn what_is_wrong_is_left_out_and_said() {
        let gros = "x".repeat(MAX_CODE);
        let (v, b) = refaire(json!({
            "canvases": { "root": { "name": "R", "parent": null },
                "a": { "name": "A", "parent": "b" }, "b": { "name": "B", "parent": "a" },
                "c": { "name": "C", "parent": "root", "cardNetwork": "all" } },
            "documents": { "d": { "title": "Seul", "section": "zz", "body": "x" } },
            "elements": {
                "../x": carte(json!({})),
                "e1": carte(json!({ "canvas": "a" })),
                "e2": carte(json!({ "kind": "virus" })),
                "e3": carte(json!({ "manifeste": { "reseau": ["pas un site"] } })),
                "e4": carte(json!({ "html": gros })),
                "e5": carte(json!({ "kind": "portal", "target": "a" })),
                "e6": carte(json!({ "html": &gros[1..], "css": "", "js": "a", "rust": "" })),
                "e7": 3
            },
            "modeles": { "m": { "nom": "" } },
            "memoire": { "n": { "titre": "", "texte": "x" } },
            "observations": { "o": { "agent": "vieux" } }
        }));
        let gardes: Vec<_> = v["elements"].as_object().unwrap().keys().collect();
        assert_eq!(gardes, ["e6"]);
        assert!(v["elements"]["e6"].get("rust").is_none());
        assert_eq!(v["canvases"].as_object().unwrap().len(), 2);
        assert_eq!(v["canvases"]["c"], json!({ "name": "C", "parent": "root" }));
        assert!(v.get("observations").is_none());
        let dits = b.ecarts.join("\n");
        for texte in [
            "Illisibles : 2 (éléments)",
            "Canevas sans lien avec le principal : 2",
            "« Seul » : sa section manque",
            "son canevas manque",
            "genre inconnu",
            "pas un site",
            "son code dépasse 4 Mio",
            "il mène à un canevas qui manque",
            "Modèle « m »",
            "Mémoire :",
        ] {
            assert!(dits.contains(texte), "{texte} : {dits}");
        }
    }

    #[test]
    fn numbers_and_names_stay_in_their_bounds() {
        let long = "n".repeat(MAX_NOM + 1);
        let (v, _) = refaire(json!({
            "sections": { "s": { "name": long, "order": 1e12 } },
            "elements": { "e": { "canvas": "root", "kind": "note", "x": -1e12, "y": 1e12,
                "w": 0, "h": 1e9, "text": long } },
            "signets": { "v": { "nom": "Vue", "canevas": "root", "x": -5.0, "y": -6.0, "w": 0,
                "h": 9.0, "ordre": -7.0 }, "perdu": { "nom": "x", "canevas": "zz" } }
        }));
        assert_eq!(v["sections"]["s"]["name"].as_str().unwrap().len(), MAX_NOM);
        assert_eq!(v["sections"]["s"]["order"], LOIN);
        let e = &v["elements"]["e"];
        assert_eq!((&e["x"], &e["y"]), (&json!(-LOIN), &json!(LOIN)));
        assert_eq!((&e["w"], &e["h"]), (&json!(1.0), &json!(GRAND)));
        assert_eq!(e["text"].as_str().unwrap().len(), MAX_NOM + 1);
        let vue = json!({ "nom": "Vue", "canevas": "root", "x": -5.0, "y": -6.0, "w": 1.0,
            "h": 9.0, "ordre": -7.0 });
        assert_eq!(v["signets"]["v"], vue);
        assert!(v["signets"].get("perdu").is_none());
    }

    #[test]
    fn a_frame_groups_only_its_own_canvas() {
        let cadre = json!({ "canvas": "root", "kind": "cadre", "plie": true, "text": "G",
            "cadre": "k", "x": 0, "y": 0, "w": 9, "h": 9 });
        let note = |canevas: &str, cadre: &str| json!({ "canvas": canevas, "kind": "note", "cadre": cadre, "text": "" });
        let (v, _) = refaire(json!({
            "canvases": { "c": { "name": "C", "parent": "root" } },
            "elements": { "k": cadre, "a": note("root", "k"), "b": note("c", "k"),
                "d": note("root", "a") }
        }));
        assert_eq!(v["elements"]["k"]["plie"], true);
        assert!(v["elements"]["k"].get("cadre").is_none());
        assert_eq!(v["elements"]["a"]["cadre"], "k");
        assert!(v["elements"]["b"].get("cadre").is_none());
        assert!(v["elements"]["d"].get("cadre").is_none());
    }

    #[test]
    fn templates_memory_and_too_many_objects() {
        let mut trop: Map<String, Value> = (0..MAX_SIGNETS)
            .map(|i| (format!("s{i}"), json!({ "nom": "x", "canevas": "root" })))
            .collect();
        let (_, juste) = refaire(json!({ "signets": trop.clone() }));
        assert_eq!(juste.ecarts, Vec::<String>::new());
        trop.insert("de-trop".into(), json!({ "canevas": "root" }));
        let (v, b) = refaire(json!({
            "modeles": { "meteo": { "id": "meteo", "nom": "Météo", "version": 2 },
                "sans-id": { "nom": "Mois", "version": 1 } },
            "modeleDeProjet": { "id": "dev", "nom": "Dev", "version": 3, "options": ["tests"] },
            "memoire": { "n": { "titre": "T", "texte": "x", "auteur": "Léa", "quand": "2026",
                "epingle": true } },
            "signets": trop
        }));
        assert_eq!(b.modeles, 1);
        assert_eq!(
            v["modeleDeProjet"],
            json!({ "id": "dev", "nom": "Dev", "version": 3, "options": ["tests"] })
        );
        let m = v["memoire"].as_object().unwrap().values().next().unwrap();
        assert_eq!(m["auteur"], "Léa");
        assert_eq!(m["epingle"], true);
        assert_eq!(v["signets"].as_object().unwrap().len(), MAX_SIGNETS);
        assert_eq!(b.ecarts.len(), 2);
        assert!(b.ecarts[0].contains("Modèle « sans-id »"));
        assert_eq!(
            b.ecarts[1],
            format!("En trop : 1 (vues, {MAX_SIGNETS} au plus)")
        );
    }
}
