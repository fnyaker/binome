//! Les tâches d'un kanban : le moteur voit chaque arrivée dans une colonne,
//! d'où qu'elle vienne (l'humain, un agent), et applique la règle de la
//! colonne (voir `docs/modeles.md`, § 4).
//!
//! Contrat : le paramètre `colonnes` est une liste de `{ id, nom, regle,
//! agent }`, et chaque clé d'état `tache:<id>` vaut `{ titre, detail?,
//! colonne, ordre }`. Toute carte d'un modèle qui le suit a ces règles.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

const CLE: &str = "tache:";

/// La colonne de chaque tâche, par clé d'état.
pub type Taches = BTreeMap<String, String>;

/// Les tâches de l'état d'une carte.
pub fn taches(etat: &Map<String, Value>) -> Taches {
    etat.iter()
        .filter(|(c, _)| c.starts_with(CLE))
        .filter_map(|(c, v)| Some((c.clone(), v["colonne"].as_str()?.to_string())))
        .collect()
}

/// Une tâche arrive dans une colonne qui réveille un agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrivee {
    pub tache: String,
    pub titre: String,
    pub detail: String,
    pub colonne: String,
    /// Le nom de l'agent ; vide : le créateur de la carte, sinon le premier.
    pub agent: String,
}

/// Les tâches qui ont changé de colonne depuis `avant`, pour les colonnes
/// dont la règle réveille un agent.
pub fn arrivees(
    parametres: &Map<String, Value>,
    avant: &Taches,
    etat: &Map<String, Value>,
) -> Vec<Arrivee> {
    let vide = Vec::new();
    let colonnes = parametres
        .get("colonnes")
        .and_then(Value::as_array)
        .unwrap_or(&vide);
    taches(etat)
        .into_iter()
        .filter(|(cle, colonne)| avant.get(cle) != Some(colonne))
        .filter_map(|(cle, colonne)| {
            let c = colonnes
                .iter()
                .find(|c| c["id"] == *colonne && c["regle"] == "agent")?;
            let texte = |v: &Value| v.as_str().unwrap_or_default().trim().to_string();
            Some(Arrivee {
                titre: texte(&etat[&cle]["titre"]),
                detail: texte(&etat[&cle]["detail"]),
                colonne: texte(&c["nom"]),
                agent: texte(&c["agent"]),
                tache: cle,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn objet(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn only_an_arrival_in_a_column_with_a_rule_counts() {
        let p = objet(json!({ "colonnes": [
            { "id": "idees", "nom": "Idées", "regle": "rien", "agent": "" },
            { "id": "agent", "nom": "À faire", "regle": "agent", "agent": "Critique" }
        ] }));
        let etat = objet(json!({
            "tache:a": { "titre": " A ", "detail": "d", "colonne": "agent" },
            "tache:b": { "titre": "B", "colonne": "idees" },
            "tache:c": { "titre": "C", "colonne": "agent" },
            "tache:d": { "titre": "D", "colonne": "disparue" },
            "tache:e": 3,
            "autre": { "colonne": "agent" }
        }));
        let t = taches(&etat);
        assert_eq!(
            t.keys().collect::<Vec<_>>(),
            ["tache:a", "tache:b", "tache:c", "tache:d"]
        );
        let avant: Taches = [("tache:a", "idees"), ("tache:c", "agent")]
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .into();
        assert_eq!(
            arrivees(&p, &avant, &etat),
            [Arrivee {
                tache: "tache:a".into(),
                titre: "A".into(),
                detail: "d".into(),
                colonne: "À faire".into(),
                agent: "Critique".into(),
            }]
        );
        assert_eq!(
            arrivees(&p, &Taches::new(), &etat).len(),
            2,
            "une tâche neuve arrive aussi"
        );
        assert!(arrivees(&p, &t, &etat).is_empty());
        assert!(arrivees(&Map::new(), &avant, &etat).is_empty());
    }
}
