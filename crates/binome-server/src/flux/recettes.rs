//! Une étape « Script » faite de recettes du projet (voir `docs/apercu.md`) :
//! elles tournent comme si l'humain les lançait, l'une après l'autre.

use std::sync::Arc;
use std::time::Duration;

use binome_core::recettes::DEPLOYER;
use binome_flux::{Noeud, recettes};
use binome_langue::tr;
use serde_json::{Value, json};

use super::etapes::{derouler, questionner};
use crate::recettes::services::Plan;
use crate::recettes::{Etat, Execution, rapport};
use crate::room::Room;

/// L'étape a son propre délai : celui-ci n'est qu'un plafond.
const ATTENTE: Duration = Duration::from_secs(86_400);

/// Une recette que l'étape abandonne s'arrête ; un serveur qui répond reste.
struct Garde(Arc<Execution>);

impl Drop for Garde {
    fn drop(&mut self) {
        if matches!(self.0.etat(), Etat::Preparation | Etat::EnCours) {
            self.0.arreter();
        }
    }
}

/// Ce que l'humain doit avoir lu avant qu'un flux touche aux services de
/// `nom` : leurs images se fabriquent avec le réseau du PC. `None` : la recette
/// n'en a pas.
async fn accepter(
    room: &Arc<Room>,
    e: &Arc<super::execution::Execution>,
    n: &Noeud,
    nom: &str,
) -> Result<Option<Plan>, String> {
    if nom == DEPLOYER {
        return Err(recettes::pas_deployer());
    }
    let r = room.recettes()?.unwrap_or_default();
    let Some(recette) = r.recettes.get(nom).filter(|r| r.est_compose()) else {
        return Ok(None);
    };
    let plan = room.plan_services(recette, None)?;
    // Une étape « Images » qui n'a rien à fabriquer ne demande rien.
    let inutile = n.texte("langage") == recettes::IMAGE && fabriques(&plan).is_empty();
    let empreinte = plan.empreinte();
    if inutile
        || e.acceptes.lock().unwrap().contains(&empreinte)
        || room.services_acceptes(nom, recette, None)
    {
        return Ok(Some(plan));
    }
    let texte = tr!("Lancer « {nom} » ?\n\n{}", plan.detail());
    let reponse = questionner(room, e, n, texte).await?;
    e.etape_part(&n.id);
    room.annoncer_flux(e);
    if reponse.get("accepte") != Some(&json!(true)) {
        let pourquoi = reponse.get("commentaire").and_then(Value::as_str);
        let pourquoi = pourquoi.map(str::trim).filter(|t| !t.is_empty());
        let suite = pourquoi.map_or(".".into(), |t| format!(" : {t}"));
        return Err(tr!("Tu as refusé de lancer « {nom} »{suite}"));
    }
    // Le fichier a pu changer pendant que l'humain lisait.
    let relu = room.recettes()?.unwrap_or_default();
    let pareil = relu.recettes.get(nom) == Some(recette)
        && room.plan_services(recette, None)?.empreinte() == empreinte;
    if !pareil {
        return Err(tr!(
            "{} a changé entre-temps : relance le flux.",
            recette.compose
        ));
    }
    e.acceptes.lock().unwrap().insert(empreinte);
    Ok(Some(plan))
}

/// Les services dont l'image se fabrique ici.
fn fabriques(plan: &Plan) -> Vec<&str> {
    let siens = plan.compose.services.iter().filter(|s| s.fabrique);
    siens.map(|s| s.nom.as_str()).collect()
}

/// Étape « Images des services » : les fabrique, sans rien lancer.
pub(super) async fn images(
    room: &Arc<Room>,
    e: &Arc<super::execution::Execution>,
    n: &Noeud,
) -> Result<Value, String> {
    let nom = room.recette_services(recettes::une(n.texte("code"))?.as_deref())?;
    let plan = accepter(room, e, n, &nom).await?;
    let plan = plan.ok_or(tr!(
        "Les recettes ont changé entre-temps : relance le flux."
    ))?;
    let images = fabriques(&plan);
    if !images.is_empty() {
        let l = room.preparer_images(&nom, &plan).await?;
        derouler(tr!("La fabrication"), &l, String::new()).await?;
    }
    Ok(json!({ "recette": nom, "images": images }))
}

/// Étape « Services » : les lance, et rend leur adresse et leur état.
pub(super) async fn services(
    room: &Arc<Room>,
    e: &Arc<super::execution::Execution>,
    n: &Noeud,
) -> Result<Value, String> {
    let nom = room.recette_services(recettes::une(n.texte("code"))?.as_deref())?;
    accepter(room, e, n, &nom).await?;
    let lances = une(room, &nom).await?;
    if lances.etat() != Etat::Prete {
        return Err(rapport(&lances));
    }
    let services = room.etat_services(&nom).await;
    let port = services
        .iter()
        .flat_map(|s| s["ports"].as_array().into_iter().flatten())
        .find_map(|p| p["pc"].as_u64());
    let adresse = port.map_or(String::new(), |p| format!("http://127.0.0.1:{p}"));
    Ok(json!({ "recette": nom, "adresse": adresse, "services": services }))
}

pub(super) async fn lancer(
    room: &Arc<Room>,
    e: &Arc<super::execution::Execution>,
    n: &Noeud,
) -> Result<Value, String> {
    let voulues = recettes::lire(n.texte("code"))?;
    if room.recettes()?.is_none() {
        // Rien de connu dans le projet : une recette facultative manque alors,
        // une autre le dira.
        let _ = room.ecrire_recettes_proposees();
    }
    let mut dits = Vec::new();
    for v in &voulues {
        // Relu à chaque fois : la recette d'avant a pu changer le fichier.
        let la = room
            .recettes()?
            .is_some_and(|r| r.recettes.contains_key(&v.nom));
        if v.facultative && !la {
            continue;
        }
        accepter(room, e, n, &v.nom).await?;
        let lancee = une(room, &v.nom).await?;
        let texte = rapport(&lancee);
        if !matches!(lancee.etat(), Etat::Reussie | Etat::Prete) {
            return Err(texte);
        }
        dits.push(texte);
    }
    if dits.is_empty() {
        let noms: Vec<&str> = voulues.iter().map(|v| v.nom.as_str()).collect();
        dits.push(tr!(
            "Le projet n'a aucune de ces recettes : {}.",
            noms.join(", ")
        ));
    }
    Ok(dits.join("\n\n").into())
}

/// Lance la recette et attend qu'elle finisse, ou que son serveur réponde.
async fn une(room: &Room, nom: &str) -> Result<Arc<Execution>, String> {
    let e = room.lancer_recette(nom, None)?;
    let _garde = Garde(Arc::clone(&e));
    e.attendre(ATTENTE).await;
    // Un fichier changé pendant qu'elle démarrait : la suivante l'a remplacée.
    match room.derniere_execution(nom).filter(|d| d.id != e.id) {
        Some(d) => {
            let _garde = Garde(Arc::clone(&d));
            d.attendre(ATTENTE).await;
            Ok(d)
        }
        None => Ok(e),
    }
}
