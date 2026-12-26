//! Les tâches d'un kanban : le moteur voit chaque arrivée dans une colonne,
//! d'où qu'elle vienne (l'humain, un agent), et applique la règle de la
//! colonne (voir `docs/modeles.md`, § 4).
//!
//! Contrat : le paramètre `colonnes` est une liste de `{ id, nom, regle,
//! agent }`, et chaque clé d'état `tache:<id>` vaut `{ titre, detail?,
//! colonne, ordre }`. Toute carte d'un modèle qui le suit a ces règles.
//!
//! Une colonne de règle `file` donne ses tâches aux agents libres (voir
//! `docs/file-de-taches.md`). Le moteur note qui tient la tâche dans `prise` :
//! elle ne vaut que dans la colonne où elle a été écrite, donc déplacer la
//! tâche la reprend à son agent.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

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
    let colonnes = colonnes(parametres);
    taches(etat)
        .into_iter()
        .filter(|(cle, colonne)| avant.get(cle) != Some(colonne))
        .filter_map(|(cle, colonne)| {
            let c = colonnes
                .iter()
                .find(|c| c["id"] == *colonne && c["regle"] == "agent")?;
            // Le moteur l'y a rangée pour l'agent qui la tient.
            if prise(&etat[&cle]).is_some() {
                return None;
            }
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

fn colonnes(parametres: &Map<String, Value>) -> &[Value] {
    parametres
        .get("colonnes")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn texte(v: &Value) -> String {
    v.as_str().unwrap_or_default().trim().to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Statut {
    /// L'agent y travaille.
    Encours,
    /// Son tour a fini sans qu'il la rende : il la garde.
    Attente,
    /// Il ne peut pas la faire ; il est libre.
    Bloquee,
    /// Finie, et aucune colonne ne suit.
    Faite,
}

/// L'agent qui tient une tâche.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prise {
    /// L'id de l'agent, et son nom pour la carte.
    pub agent: String,
    pub nom: String,
    /// La colonne où elle vaut.
    pub colonne: String,
    pub statut: Statut,
}

impl Prise {
    /// L'agent a-t-il encore cette tâche en main ?
    pub fn tenue(&self) -> bool {
        matches!(self.statut, Statut::Encours | Statut::Attente)
    }
}

/// La prise d'une tâche, si elle vaut encore.
pub fn prise(tache: &Value) -> Option<Prise> {
    Prise::deserialize(&tache["prise"])
        .ok()
        .filter(|p| tache["colonne"] == *p.colonne)
}

/// Une tâche qui attend un agent libre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Demande {
    pub tache: String,
    pub titre: String,
    pub detail: String,
    /// Le nom de la colonne.
    pub colonne: String,
    /// Le rôle voulu : celui de la tâche, sinon de la colonne ; vide : tous.
    pub role: String,
    /// Qui a rendu la tâche en dernier, et ce qu'il en a dit.
    pub avant: Option<(String, String)>,
}

/// Les tâches qui attendent un agent, dans l'ordre où les donner : colonne
/// par colonne, de haut en bas.
pub fn a_donner(parametres: &Map<String, Value>, etat: &Map<String, Value>) -> Vec<Demande> {
    let mut out = Vec::new();
    for c in colonnes(parametres).iter().filter(|c| c["regle"] == "file") {
        let mut ici: Vec<(&String, &Value)> = etat
            .iter()
            .filter(|(cle, t)| cle.starts_with(CLE) && t["colonne"].is_string())
            .filter(|(_, t)| t["colonne"] == c["id"] && prise(t).is_none())
            .collect();
        ici.sort_by(|(a, x), (b, y)| rang(x).total_cmp(&rang(y)).then(a.cmp(b)));
        out.extend(ici.into_iter().map(|(cle, t)| {
            let role = Some(texte(&t["role"])).filter(|r| !r.is_empty());
            let dit = &t["resultat"];
            Demande {
                tache: cle.clone(),
                titre: texte(&t["titre"]),
                detail: texte(&t["detail"]),
                colonne: texte(&c["nom"]),
                role: role.unwrap_or_else(|| texte(&c["role"])),
                avant: dit
                    .is_object()
                    .then(|| (texte(&dit["nom"]), texte(&dit["texte"]))),
            }
        }));
    }
    out
}

fn rang(tache: &Value) -> f64 {
    tache["ordre"].as_f64().unwrap_or_default()
}

/// L'id de la colonne qui suit, et si elle est une file.
fn suivante(parametres: &Map<String, Value>, colonne: &Value) -> Option<(String, bool)> {
    let colonnes = colonnes(parametres);
    let ici = colonnes.iter().position(|c| c["id"] == *colonne)?;
    let c = colonnes.get(ici + 1)?;
    Some((c["id"].as_str()?.to_string(), c["regle"] == "file"))
}

/// Range la tâche en bas d'une colonne.
fn ranger(etat: &Map<String, Value>, tache: &mut Value, colonne: &str) {
    let bas = etat
        .iter()
        .filter(|(cle, t)| cle.starts_with(CLE) && t["colonne"] == colonne)
        .map(|(_, t)| rang(t))
        .fold(0.0, f64::max);
    tache["colonne"] = json!(colonne);
    tache["ordre"] = json!(bas + 1.0);
}

/// La tâche, une fois donnée à un agent : elle passe à la colonne suivante,
/// sauf si c'est une autre file.
pub fn prendre(
    parametres: &Map<String, Value>,
    etat: &Map<String, Value>,
    cle: &str,
    agent: (&str, &str),
) -> Option<Value> {
    let mut t = etat.get(cle)?.clone();
    if let Some((colonne, false)) = suivante(parametres, &t["colonne"]) {
        ranger(etat, &mut t, &colonne);
    }
    t["prise"] = json!(Prise {
        agent: agent.0.into(),
        nom: agent.1.into(),
        colonne: texte(&t["colonne"]),
        statut: Statut::Encours,
    });
    Some(t)
}

/// La tâche, une fois rendue par l'agent qui la tient : finie, elle passe à
/// la colonne suivante ; bloquée, elle reste où elle est.
pub fn rendre(
    parametres: &Map<String, Value>,
    etat: &Map<String, Value>,
    cle: &str,
    resultat: &str,
    bloquee: bool,
) -> Option<Value> {
    let mut t = etat.get(cle)?.clone();
    let p = prise(&t)?;
    t["resultat"] = json!({ "nom": p.nom, "texte": resultat });
    match suivante(parametres, &t["colonne"]) {
        Some((colonne, _)) if !bloquee => {
            ranger(etat, &mut t, &colonne);
            t.as_object_mut()?.remove("prise");
        }
        _ => {
            t["prise"]["statut"] = json!(if bloquee {
                Statut::Bloquee
            } else {
                Statut::Faite
            })
        }
    }
    Some(t)
}

/// Une carte a-t-elle une file, ou des tâches dans les mains d'un agent ?
pub fn a_une_file(parametres: &Map<String, Value>, etat: &Map<String, Value>) -> bool {
    colonnes(parametres).iter().any(|c| c["regle"] == "file")
        || etat.values().any(|t| !t["prise"].is_null())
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

    fn chaine() -> Map<String, Value> {
        objet(json!({ "colonnes": [
            { "id": "faire", "nom": "À faire", "regle": "file", "role": "" },
            { "id": "cours", "nom": "En cours", "regle": "agent" },
            { "id": "relire", "nom": "À relire", "regle": "file", "role": " Relecteur " },
            { "id": "fini", "nom": "Fini", "regle": "rien" }
        ] }))
    }

    #[test]
    fn tasks_wait_in_order_with_their_role_and_what_was_said() {
        let etat = objet(json!({
            "tache:r": { "titre": "R", "colonne": "relire", "ordre": -5,
                "resultat": { "nom": "Codeur", "texte": " fait " } },
            "tache:b": { "titre": " B ", "detail": " d ", "colonne": "faire", "ordre": 2.5 },
            "tache:c": { "titre": "C", "colonne": "faire", "ordre": 2.5, "role": "Testeur" },
            "tache:a": { "titre": "A", "colonne": "faire", "ordre": 1 },
            "tache:tenue": { "titre": "T", "colonne": "faire", "ordre": 0,
                "prise": { "agent": "a1", "nom": "X", "colonne": "faire", "statut": "bloquee" } },
            "tache:revenue": { "titre": "V", "colonne": "faire", "ordre": 9,
                "prise": { "agent": "a1", "nom": "X", "colonne": "cours", "statut": "encours" } },
            "tache:finie": { "titre": "F", "colonne": "fini" },
            "tache:rien": 3,
            "autre": { "titre": "Z", "colonne": "faire" }
        }));
        let recues = a_donner(&chaine(), &etat);
        let vues: Vec<(&str, &str)> = recues
            .iter()
            .map(|d| (d.titre.as_str(), d.role.as_str()))
            .collect();
        assert_eq!(
            vues,
            [
                ("A", ""),
                ("B", ""),
                ("C", "Testeur"),
                ("V", ""),
                ("R", "Relecteur")
            ]
        );
        assert_eq!(
            recues[1],
            Demande {
                tache: "tache:b".into(),
                titre: "B".into(),
                detail: "d".into(),
                colonne: "À faire".into(),
                role: String::new(),
                avant: None,
            }
        );
        assert_eq!(recues[4].avant, Some(("Codeur".into(), "fait".into())));
        assert!(a_donner(&Map::new(), &etat).is_empty());
    }

    #[test]
    fn a_taken_task_moves_on_and_a_finished_one_too() {
        let p = chaine();
        let mut etat = objet(json!({
            "tache:a": { "titre": "A", "colonne": "faire", "ordre": 7 },
            "tache:b": { "titre": "B", "colonne": "cours", "ordre": 3 },
            "tache:z": { "titre": "Z", "colonne": "relire", "ordre": 8 },
            "autre": { "colonne": "cours", "ordre": 90 }
        }));
        let avant = taches(&etat);
        let t = prendre(&p, &etat, "tache:a", ("a1", "Léa")).unwrap();
        assert_eq!(
            t,
            json!({ "titre": "A", "colonne": "cours", "ordre": 4.0,
                "prise": { "agent": "a1", "nom": "Léa", "colonne": "cours", "statut": "encours" } })
        );
        assert!(prise(&t).unwrap().tenue());
        etat.insert("tache:a".into(), t);
        assert!(
            arrivees(&p, &avant, &etat).is_empty(),
            "la colonne ne réveille pas un agent de plus"
        );
        assert!(a_donner(&p, &etat).iter().all(|d| d.titre != "A"));

        let bloquee = rendre(&p, &etat, "tache:a", "pas d'accès", true).unwrap();
        assert_eq!(bloquee["colonne"], "cours");
        assert_eq!(
            bloquee["resultat"],
            json!({ "nom": "Léa", "texte": "pas d'accès" })
        );
        let b = prise(&bloquee).unwrap();
        assert_eq!((b.statut, b.tenue()), (Statut::Bloquee, false));

        let finie = rendre(&p, &etat, "tache:a", "fait", false).unwrap();
        assert_eq!(
            finie,
            json!({ "titre": "A", "colonne": "relire", "ordre": 9.0,
                "resultat": { "nom": "Léa", "texte": "fait" } })
        );
        assert_eq!(
            rendre(&p, &etat, "tache:b", "x", false),
            None,
            "personne ne la tient"
        );
        assert_eq!(prendre(&p, &etat, "tache:x", ("a1", "Léa")), None);
    }

    #[test]
    fn a_queue_with_nothing_after_it_keeps_its_tasks() {
        let p = objet(json!({ "colonnes": [
            { "id": "x", "nom": "X", "regle": "file" },
            { "id": "y", "nom": "Y", "regle": "file" }
        ] }));
        let mut etat = objet(json!({ "tache:a": { "colonne": "x", "ordre": 1 } }));
        let t = prendre(&p, &etat, "tache:a", ("a1", "Léa")).unwrap();
        assert_eq!(
            (&t["colonne"], &t["ordre"]),
            (&json!("x"), &json!(1)),
            "pas dans l'autre file"
        );
        etat.insert("tache:a".into(), t);
        let t = rendre(&p, &etat, "tache:a", "", false).unwrap();
        assert_eq!((&t["colonne"], &t["prise"]), (&json!("y"), &Value::Null));
        etat.insert("tache:a".into(), t);
        let t = prendre(&p, &etat, "tache:a", ("a2", "Max")).unwrap();
        etat.insert("tache:a".into(), t);
        let t = rendre(&p, &etat, "tache:a", "", false).unwrap();
        assert_eq!(prise(&t).unwrap().statut, Statut::Faite);
        assert!(!prise(&t).unwrap().tenue());
        etat.insert("tache:a".into(), t);
        assert!(
            a_donner(&p, &etat).is_empty(),
            "elle n'est pas redonnée sans fin"
        );
    }

    #[test]
    fn a_board_has_a_queue_or_a_task_in_hand() {
        let sans = objet(json!({ "colonnes": [{ "id": "a", "regle": "agent" }] }));
        let vide = Map::new();
        assert!(a_une_file(&chaine(), &vide));
        assert!(!a_une_file(
            &sans,
            &objet(json!({ "tache:a": { "colonne": "a" } }))
        ));
        assert!(a_une_file(
            &sans,
            &objet(json!({ "tache:a": { "prise": {} } }))
        ));
    }
}
