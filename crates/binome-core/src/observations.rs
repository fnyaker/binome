//! Les observations : un agent demande à être prévenu quand l'humain a fini
//! de modifier un élément ou un canevas. Elles sont rangées dans le document
//! du projet (`observations`), donc synchronisées et visibles de tous ; les
//! règles sont dans `docs/notifier.md`.

use loro::{LoroDoc, LoroMap, LoroValue, ValueOrContainer};

use crate::schema;
use crate::{CoreError, Result};

/// Ce que fait une observation quand elle se déclenche.
pub const NOTIFY: &str = "notifier";
pub const THREAD: &str = "fil";
/// Le nom de [`THREAD`] avant les fils.
const SOUS_AGENT: &str = "sous_agent";

/// Une observation telle qu'elle est rangée dans le document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    pub id: String,
    /// L'agent qui observe (son id, suivi de son fil hors du principal) et son
    /// nom au moment de la demande.
    pub agent: String,
    pub agent_name: String,
    /// L'élément observé, le canevas, ou le sujet du bus des cartes (un seul
    /// des trois).
    pub element: Option<String>,
    pub canvas: Option<String>,
    pub sujet: Option<String>,
    /// [`NOTIFY`] ou [`THREAD`].
    pub action: String,
    /// La consigne donnée avec les changements.
    pub instruction: Option<String>,
    /// L'agent qui travaille dans le fil ouvert (`fil`).
    pub base: Option<String>,
    /// Le calme à attendre, en millisecondes ; absent : le réglage.
    pub delay_ms: Option<u64>,
}

/// Range (ou remplace) une observation dans le document.
pub fn put(doc: &LoroDoc, o: &Observation) -> Result<()> {
    let m = doc
        .get_map(schema::OBSERVATIONS)
        .insert_container(&o.id, LoroMap::new())?;
    m.insert("agent", o.agent.as_str())?;
    m.insert("agentName", o.agent_name.as_str())?;
    m.insert("action", o.action.as_str())?;
    for (key, value) in [
        ("element", &o.element),
        ("canvas", &o.canvas),
        ("sujet", &o.sujet),
        ("instruction", &o.instruction),
        ("base", &o.base),
    ] {
        if let Some(v) = value {
            m.insert(key, v.as_str())?;
        }
    }
    if let Some(ms) = o.delay_ms {
        m.insert("delayMs", ms as i64)?;
    }
    Ok(())
}

/// La table des observations, si le document en a une : `get_map` la
/// créerait, et le document du moteur ne serait plus celui des navigateurs.
fn existing(doc: &LoroDoc) -> Option<LoroMap> {
    match doc.get_value() {
        LoroValue::Map(root) if root.contains_key(schema::OBSERVATIONS) => {
            Some(doc.get_map(schema::OBSERVATIONS))
        }
        _ => None,
    }
}

/// Retire une observation ; une observation absente est une erreur.
pub fn remove(doc: &LoroDoc, id: &str) -> Result<()> {
    let Some(map) = existing(doc).filter(|m| m.get(id).is_some()) else {
        return Err(CoreError::NotFound(id.to_string()));
    };
    map.delete(id)?;
    Ok(())
}

/// Les observations du document, triées par id. Une entrée illisible (sans
/// agent ni action) est ignorée.
pub fn list(doc: &LoroDoc) -> Vec<Observation> {
    let mut out = Vec::new();
    let Some(map) = existing(doc) else {
        return out;
    };
    map.for_each(|id, v| {
        if let ValueOrContainer::Container(c) = v
            && let Ok(m) = c.into_map()
            && let Some(o) = read(id, &m)
        {
            out.push(o);
        }
    });
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// L'observation `id`, si elle existe.
pub fn get(doc: &LoroDoc, id: &str) -> Option<Observation> {
    list(doc).into_iter().find(|o| o.id == id)
}

fn read(id: &str, m: &LoroMap) -> Option<Observation> {
    Some(Observation {
        id: id.to_string(),
        agent: text(m, "agent")?,
        agent_name: text(m, "agentName").unwrap_or_default(),
        element: text(m, "element"),
        canvas: text(m, "canvas"),
        sujet: text(m, "sujet"),
        action: text(m, "action").map(|a| match a.as_str() {
            SOUS_AGENT => THREAD.into(),
            _ => a,
        })?,
        instruction: text(m, "instruction"),
        base: text(m, "base"),
        delay_ms: match m.get("delayMs") {
            Some(ValueOrContainer::Value(LoroValue::I64(n))) => u64::try_from(n).ok(),
            Some(ValueOrContainer::Value(LoroValue::Double(n))) if n >= 0.0 => Some(n as u64),
            _ => None,
        },
    })
}

fn text(m: &LoroMap, key: &str) -> Option<String> {
    match m.get(key) {
        Some(ValueOrContainer::Value(LoroValue::String(s))) => Some(s.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use loro::ExportMode;

    fn sample(id: &str) -> Observation {
        Observation {
            id: id.into(),
            agent: "a1".into(),
            agent_name: "Assistant".into(),
            element: Some("n1".into()),
            canvas: None,
            sujet: None,
            action: NOTIFY.into(),
            instruction: Some("Relis".into()),
            base: None,
            delay_ms: Some(1500),
        }
    }

    #[test]
    fn an_observation_from_before_the_threads_opens_one() {
        let doc = LoroDoc::new();
        let mut o = sample("o1");
        o.action = SOUS_AGENT.into();
        put(&doc, &o).unwrap();
        assert_eq!(get(&doc, "o1").unwrap().action, THREAD);
    }

    #[test]
    fn reading_the_observations_leaves_a_document_without_any_untouched() {
        // Lire ne crée pas la racine : le document du moteur reste égal à
        // celui des navigateurs tant que personne n'observe rien.
        let doc = LoroDoc::new();
        assert!(list(&doc).is_empty());
        assert_eq!(get(&doc, "o1"), None);
        assert!(remove(&doc, "o1").is_err());
        let LoroValue::Map(root) = doc.get_deep_value() else {
            panic!("la racine est une table")
        };
        assert!(!root.contains_key(schema::OBSERVATIONS), "{root:?}");
    }

    #[test]
    fn observations_are_kept_in_the_document_and_travel_with_it() {
        let doc = LoroDoc::new();
        put(&doc, &sample("o2")).unwrap();
        let canvas = Observation {
            element: None,
            canvas: Some("root".into()),
            action: THREAD.into(),
            instruction: None,
            base: Some("Relecteur".into()),
            delay_ms: None,
            ..sample("o1")
        };
        put(&doc, &canvas).unwrap();
        let sujet = Observation {
            element: None,
            sujet: Some("projet/brochage".into()),
            ..sample("o3")
        };
        put(&doc, &sujet).unwrap();
        doc.commit();
        let copy = LoroDoc::new();
        copy.import(&doc.export(ExportMode::Snapshot).unwrap())
            .unwrap();
        assert_eq!(list(&copy), [canvas, sample("o2"), sujet]);
        assert_eq!(get(&copy, "o2"), Some(sample("o2")));
        assert_eq!(get(&copy, "o4"), None);
    }

    #[test]
    fn an_observation_is_replaced_or_removed() {
        let doc = LoroDoc::new();
        put(&doc, &sample("o1")).unwrap();
        let again = Observation {
            delay_ms: None,
            instruction: None,
            ..sample("o1")
        };
        put(&doc, &again).unwrap();
        assert_eq!(list(&doc), [again]);
        remove(&doc, "o1").unwrap();
        assert!(list(&doc).is_empty());
        assert!(remove(&doc, "o1").is_err());
    }

    #[test]
    fn unreadable_entries_are_skipped_and_delays_are_read_as_numbers() {
        let doc = LoroDoc::new();
        let map = doc.get_map(schema::OBSERVATIONS);
        map.insert("vide", 3).unwrap();
        let m = map.insert_container("sans-action", LoroMap::new()).unwrap();
        m.insert("agent", "a1").unwrap();
        let m = map.insert_container("sans-agent", LoroMap::new()).unwrap();
        m.insert("action", NOTIFY).unwrap();
        let m = map.insert_container("decimal", LoroMap::new()).unwrap();
        m.insert("agent", "a1").unwrap();
        m.insert("action", NOTIFY).unwrap();
        m.insert("delayMs", 250.0).unwrap();
        let m = map.insert_container("negatif", LoroMap::new()).unwrap();
        m.insert("agent", "a1").unwrap();
        m.insert("action", NOTIFY).unwrap();
        m.insert("delayMs", -3).unwrap();
        m.insert("agentName", 4).unwrap();
        let ids: Vec<_> = list(&doc).into_iter().map(|o| (o.id, o.delay_ms)).collect();
        assert_eq!(
            ids,
            [("decimal".into(), Some(250)), ("negatif".into(), None)]
        );
        assert_eq!(get(&doc, "negatif").unwrap().agent_name, "");
        let m = map
            .insert_container("negatif-decimal", LoroMap::new())
            .unwrap();
        m.insert("agent", "a1").unwrap();
        m.insert("action", NOTIFY).unwrap();
        m.insert("delayMs", -0.5).unwrap();
        assert_eq!(get(&doc, "negatif-decimal").unwrap().delay_ms, None);
    }
}
