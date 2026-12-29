//! Les flux dans le document du projet : édités à plusieurs, en direct.
//!
//! ```text
//! flux : Map<id, Map { nom, description, actif, auteur?, auteurNom?, aValider?,
//!        noeuds: Map<id, Map { sorte, nom, x, y, params: Map }>,
//!        liens: Map<id, Map { de, sortie, vers }> }>
//! ```

use binome_core::loro::{Container, LoroDoc, LoroMap, LoroValue, ValueOrContainer};
use binome_core::{CoreError, Result, new_id};
use binome_langue::tr;
use serde_json::{Map, Value};

use crate::modele::{Flux, Lien, Noeud, Sorte};

pub const FLUX: &str = "flux";

/// Un flux du projet, avec ce que Binome en retient.
#[derive(Debug, Clone, PartialEq)]
pub struct Fiche {
    pub id: String,
    pub flux: Flux,
    /// Ses déclencheurs sont-ils allumés ?
    pub actif: bool,
    /// L'agent qui l'a écrit ; absent : l'humain.
    pub auteur: Option<String>,
    pub auteur_nom: String,
    /// Un agent l'a écrit ou changé : l'humain doit l'accepter avant qu'il parte.
    pub a_valider: bool,
}

/// La table des flux, si le document en a une (voir `observations`).
fn table(doc: &LoroDoc) -> Option<LoroMap> {
    match doc.get_value() {
        LoroValue::Map(m) if m.contains_key(FLUX) => Some(doc.get_map(FLUX)),
        _ => None,
    }
}

fn valeur(m: &LoroMap, cle: &str) -> Value {
    m.get(cle)
        .and_then(|v| serde_json::to_value(v.get_deep_value()).ok())
        .unwrap_or_default()
}

fn texte(m: &LoroMap, cle: &str) -> String {
    valeur(m, cle).as_str().unwrap_or_default().to_string()
}

fn carte(m: &LoroMap, cle: &str) -> Option<LoroMap> {
    match m.get(cle)? {
        ValueOrContainer::Container(Container::Map(m)) => Some(m),
        _ => None,
    }
}

/// Les cartes rangées sous `cle`, par id.
fn enfants(m: &LoroMap, cle: &str) -> Vec<(String, LoroMap)> {
    let mut out = Vec::new();
    if let Some(m) = carte(m, cle) {
        m.for_each(|id, v| {
            if let ValueOrContainer::Container(Container::Map(c)) = v {
                out.push((id.to_string(), c));
            }
        });
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn lire_un(id: &str, m: &LoroMap) -> Fiche {
    let mut noeuds: Vec<Noeud> = enfants(m, "noeuds")
        .into_iter()
        .filter_map(|(id, n)| {
            Some(Noeud {
                id,
                sorte: Sorte::depuis(&texte(&n, "sorte"))?,
                nom: texte(&n, "nom"),
                x: valeur(&n, "x").as_f64().unwrap_or_default(),
                y: valeur(&n, "y").as_f64().unwrap_or_default(),
                params: valeur(&n, "params")
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
            })
        })
        .collect();
    // Dans l'ordre où on les lit à l'écran.
    noeuds.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let connu = |id: &str| noeuds.iter().any(|n| n.id == id);
    // Une étape retirée pendant qu'un autre la reliait laisse un lien sans bout.
    let liens = enfants(m, "liens")
        .into_iter()
        .map(|(id, l)| Lien {
            id,
            de: texte(&l, "de"),
            sortie: texte(&l, "sortie"),
            vers: texte(&l, "vers"),
        })
        .filter(|l| connu(&l.de) && connu(&l.vers))
        .collect();
    Fiche {
        id: id.to_string(),
        flux: Flux {
            nom: texte(m, "nom"),
            description: texte(m, "description"),
            noeuds,
            liens,
        },
        actif: valeur(m, "actif") != Value::Bool(false),
        auteur: Some(texte(m, "auteur")).filter(|a| !a.is_empty()),
        auteur_nom: texte(m, "auteurNom"),
        a_valider: valeur(m, "aValider") == Value::Bool(true),
    }
}

/// Les flux du projet, par nom.
pub fn lister(doc: &LoroDoc) -> Vec<Fiche> {
    let mut out = Vec::new();
    if let Some(t) = table(doc) {
        t.for_each(|id, v| {
            if let ValueOrContainer::Container(Container::Map(m)) = v {
                out.push(lire_un(id, &m));
            }
        });
    }
    out.sort_by(|a, b| {
        let cle = |f: &Fiche| (f.flux.nom.to_lowercase(), f.id.clone());
        cle(a).cmp(&cle(b))
    });
    out
}

/// Le flux de cet id, ou de ce nom.
pub fn trouver(doc: &LoroDoc, reference: &str) -> Option<Fiche> {
    let mut tous = lister(doc);
    let slug = binome_core::modeles::identifiant(reference);
    let i = tous
        .iter()
        .position(|f| f.id == reference)
        .or_else(|| tous.iter().position(|f| f.flux.slug() == slug))?;
    Some(tous.swap_remove(i))
}

fn existant(doc: &LoroDoc, id: &str) -> Result<LoroMap> {
    table(doc)
        .and_then(|t| carte(&t, id))
        .ok_or_else(|| CoreError::NotFound(tr!("flux {id}")))
}

/// Écrit une valeur seulement si elle change : l'autre garde ses gestes.
fn poser(m: &LoroMap, cle: &str, v: &Value) -> Result<()> {
    if valeur(m, cle) != *v {
        m.insert(cle, LoroValue::from(v.clone()))?;
    }
    Ok(())
}

fn sous_carte(m: &LoroMap, cle: &str) -> Result<LoroMap> {
    match carte(m, cle) {
        Some(c) => Ok(c),
        None => Ok(m.insert_container(cle, LoroMap::new())?),
    }
}

fn ecrire_params(m: &LoroMap, voulus: &Map<String, Value>) -> Result<()> {
    let params = sous_carte(m, "params")?;
    for cle in valeur(m, "params")
        .as_object()
        .into_iter()
        .flat_map(Map::keys)
    {
        if !voulus.contains_key(cle) {
            params.delete(cle)?;
        }
    }
    for (cle, v) in voulus {
        poser(&params, cle, v)?;
    }
    Ok(())
}

/// Range un flux neuf ; rend son id.
pub fn creer(doc: &LoroDoc, flux: &Flux) -> Result<String> {
    let id = new_id();
    creer_sous(doc, &id, flux)?;
    Ok(id)
}

/// Range un flux neuf sous cet id (import d'un projet).
pub fn creer_sous(doc: &LoroDoc, id: &str, flux: &Flux) -> Result<()> {
    doc.get_map(FLUX).insert_container(id, LoroMap::new())?;
    remplacer(doc, id, flux)
}

/// Fait du flux `id` ce que dit `flux`, en ne touchant qu'à ce qui change.
/// Une étape se reconnaît à son id, sinon à son nom : elle garde sa place
/// dans les exécutions en cours.
pub fn remplacer(doc: &LoroDoc, id: &str, flux: &Flux) -> Result<()> {
    let m = existant(doc, id)?;
    let avant = lire_un(id, &m).flux;
    poser(&m, "nom", &flux.nom.clone().into())?;
    poser(&m, "description", &flux.description.clone().into())?;
    let garde = |n: &Noeud| -> String {
        avant
            .noeud(&n.id)
            .or_else(|| avant.nomme(&n.nom).filter(|a| a.sorte == n.sorte))
            .map_or_else(|| n.id.clone(), |a| a.id.clone())
    };
    let ids: Vec<(String, String)> = flux
        .noeuds
        .iter()
        .map(|n| (n.id.clone(), garde(n)))
        .collect();
    let nouveau = |vieux: &str| {
        ids.iter()
            .find(|(v, _)| v == vieux)
            .map(|(_, n)| n.as_str())
    };

    let noeuds = sous_carte(&m, "noeuds")?;
    for a in &avant.noeuds {
        if !ids.iter().any(|(_, n)| *n == a.id) {
            noeuds.delete(&a.id)?;
        }
    }
    for (n, (_, id)) in flux.noeuds.iter().zip(&ids) {
        let c = sous_carte(&noeuds, id)?;
        poser(&c, "sorte", &n.sorte.nom().into())?;
        poser(&c, "nom", &n.nom.clone().into())?;
        poser(&c, "x", &n.x.into())?;
        poser(&c, "y", &n.y.into())?;
        ecrire_params(&c, &n.params)?;
    }

    let liens = sous_carte(&m, "liens")?;
    let voulus: Vec<Lien> = flux
        .liens
        .iter()
        .filter_map(|l| {
            Some(Lien {
                id: l.id.clone(),
                de: nouveau(&l.de)?.to_string(),
                sortie: l.sortie.clone(),
                vers: nouveau(&l.vers)?.to_string(),
            })
        })
        .collect();
    let pareil = |a: &Lien, b: &Lien| (&a.de, &a.sortie, &a.vers) == (&b.de, &b.sortie, &b.vers);
    for (id, _) in enfants(&m, "liens") {
        let reste = avant
            .liens
            .iter()
            .any(|a| a.id == id && voulus.iter().any(|v| pareil(a, v)));
        if !reste {
            liens.delete(&id)?;
        }
    }
    for l in voulus {
        if !avant.liens.iter().any(|a| pareil(a, &l)) {
            let c = liens.insert_container(&l.id, LoroMap::new())?;
            c.insert("de", l.de)?;
            c.insert("sortie", l.sortie)?;
            c.insert("vers", l.vers)?;
        }
    }
    Ok(())
}

/// Allume ou éteint ses déclencheurs.
pub fn activer(doc: &LoroDoc, id: &str, actif: bool) -> Result<()> {
    poser(&existant(doc, id)?, "actif", &actif.into())
}

/// Qui l'a écrit, et s'il attend l'accord de l'humain.
pub fn signer(
    doc: &LoroDoc,
    id: &str,
    auteur: Option<(&str, &str)>,
    a_valider: bool,
) -> Result<()> {
    let m = existant(doc, id)?;
    if let Some((agent, nom)) = auteur {
        poser(&m, "auteur", &agent.into())?;
        poser(&m, "auteurNom", &nom.into())?;
    }
    poser(&m, "aValider", &a_valider.into())
}

pub fn supprimer(doc: &LoroDoc, id: &str) -> Result<()> {
    existant(doc, id)?;
    doc.get_map(FLUX).delete(id)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn flux(v: Value) -> Flux {
        Flux::lire(&v).unwrap()
    }

    fn relecture() -> Value {
        json!({ "nom": "Relecture", "description": "Relit",
            "noeuds": [
                { "nom": "Départ", "sorte": "depart", "x": 0.0, "y": 0.0, "params": {} },
                { "nom": "Juge", "sorte": "agent", "x": 300.0, "y": 0.0,
                  "params": { "consigne": "Juge", "essais": 2, "champs": [{ "nom": "ok" }] } },
                { "nom": "Fin", "sorte": "resultat", "x": 600.0, "y": 5.0, "params": { "valeur": "x" } }
            ],
            "liens": [
                { "de": "Départ", "sortie": "sortie", "vers": "Juge" },
                { "de": "Juge", "sortie": "sortie", "vers": "Fin" }
            ] })
    }

    /// Les liens n'ont pas d'ordre dans le document.
    fn range(mut v: Value) -> Value {
        v["liens"]
            .as_array_mut()
            .unwrap()
            .sort_by_key(Value::to_string);
        v
    }

    #[test]
    fn a_document_without_flows_stays_as_it_is() {
        let doc = LoroDoc::new();
        assert_eq!(lister(&doc), []);
        assert_eq!(trouver(&doc, "x"), None);
        assert!(supprimer(&doc, "x").is_err() && remplacer(&doc, "x", &Flux::default()).is_err());
        assert_eq!(doc.get_deep_value(), LoroDoc::new().get_deep_value());
    }

    #[test]
    fn a_flow_is_written_and_read_back() {
        let doc = LoroDoc::new();
        let id = creer(&doc, &flux(relecture())).unwrap();
        creer(&doc, &flux(json!({ "nom": "autre" }))).unwrap();
        let tous = lister(&doc);
        assert_eq!(
            tous.iter().map(|f| f.flux.nom.as_str()).collect::<Vec<_>>(),
            ["autre", "Relecture"]
        );
        let f = trouver(&doc, "RELECTURE").unwrap();
        assert_eq!(f, trouver(&doc, &id).unwrap());
        assert_eq!(range(f.flux.json()), range(relecture()));
        assert!(f.actif && !f.a_valider && f.auteur.is_none());
        supprimer(&doc, &id).unwrap();
        assert_eq!(lister(&doc).len(), 1);
    }

    #[test]
    fn an_author_and_a_waiting_approval_are_kept() {
        let doc = LoroDoc::new();
        let id = creer(&doc, &flux(relecture())).unwrap();
        signer(&doc, &id, Some(("a1", "Critique")), true).unwrap();
        let f = trouver(&doc, &id).unwrap();
        assert_eq!(
            (f.auteur.as_deref(), f.auteur_nom.as_str(), f.a_valider),
            (Some("a1"), "Critique", true)
        );
        signer(&doc, &id, None, false).unwrap();
        let f = trouver(&doc, &id).unwrap();
        assert_eq!((f.auteur.as_deref(), f.a_valider), (Some("a1"), false));
        for actif in [false, true] {
            activer(&doc, &id, actif).unwrap();
            assert_eq!(trouver(&doc, &id).unwrap().actif, actif);
        }
    }

    #[test]
    fn a_new_version_touches_only_what_changes() {
        let doc = LoroDoc::new();
        let id = creer(&doc, &flux(relecture())).unwrap();
        doc.commit();
        let ids = |nom: &str| {
            trouver(&doc, &id)
                .unwrap()
                .flux
                .nomme(nom)
                .map(|n| n.id.clone())
        };
        let (juge, fin) = (ids("Juge"), ids("Fin"));
        let liens = |f: &Fiche| f.flux.liens.clone();
        let avant = trouver(&doc, &id).unwrap();

        // La même chose, venue d'un agent (sans ids) : rien n'est écrit.
        let v = doc.oplog_vv();
        remplacer(&doc, &id, &flux(relecture())).unwrap();
        doc.commit();
        assert_eq!(doc.oplog_vv(), v);

        let mut autre = relecture();
        autre["description"] = json!("Relit mieux");
        autre["noeuds"][1]["params"] = json!({ "consigne": "Juge bien", "champs": [] });
        // Du même nom, mais d'une autre sorte : une autre étape.
        autre["noeuds"][2] = json!({ "nom": "Fin", "sorte": "publier", "x": 9.0, "y": 9.0, "params": { "sujet": "s" } });
        autre["noeuds"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "nom": "Note", "sorte": "afficher", "x": 1.0, "y": 1.0, "params": {} }));
        autre["liens"][1] = json!({ "de": "Juge", "sortie": "erreur", "vers": "Note" });
        remplacer(&doc, &id, &flux(autre.clone())).unwrap();
        let apres = trouver(&doc, &id).unwrap();
        let mut relu = range(apres.flux.json());
        relu["noeuds"]
            .as_array_mut()
            .unwrap()
            .sort_by_key(|n| n["nom"].to_string());
        let mut voulu = range(autre);
        voulu["noeuds"]
            .as_array_mut()
            .unwrap()
            .sort_by_key(|n| n["nom"].to_string());
        assert_eq!(relu, voulu);
        assert_eq!(ids("Juge"), juge);
        assert_ne!(ids("Fin"), fin);
        let garde = liens(&avant)
            .iter()
            .filter(|l| liens(&apres).contains(l))
            .count();
        assert_eq!(garde, 1, "le lien inchangé reste le même");
    }

    #[test]
    fn a_link_that_goes_elsewhere_leaves_its_place() {
        let doc = LoroDoc::new();
        let id = creer(&doc, &flux(relecture())).unwrap();
        let mut autre = relecture();
        autre["liens"][1]["sortie"] = json!("erreur");
        remplacer(&doc, &id, &flux(autre.clone())).unwrap();
        let f = trouver(&doc, &id).unwrap();
        assert_eq!(range(f.flux.json())["liens"], range(autre)["liens"]);
    }

    #[test]
    fn a_link_without_both_ends_is_not_read() {
        let doc = LoroDoc::new();
        let id = creer(&doc, &flux(relecture())).unwrap();
        let juge = trouver(&doc, &id)
            .unwrap()
            .flux
            .nomme("Juge")
            .unwrap()
            .id
            .clone();
        let m = existant(&doc, &id).unwrap();
        carte(&m, "noeuds").unwrap().delete(&juge).unwrap();
        let n = carte(&m, "noeuds")
            .unwrap()
            .insert_container("x", LoroMap::new())
            .unwrap();
        n.insert("sorte", "du futur").unwrap();
        let f = trouver(&doc, &id).unwrap().flux;
        assert_eq!((f.noeuds.len(), f.liens.len()), (2, 0));
        // Une étape inconnue reste dans le document, et ses vieux liens partent.
        remplacer(&doc, &id, &f).unwrap();
        assert!(carte(&carte(&m, "noeuds").unwrap(), "x").is_some());
        assert!(enfants(&m, "liens").is_empty());
    }
}
