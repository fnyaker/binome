//! L'API des flux pour l'interface (voir `docs/flux.md`). Dessiner un flux
//! passe par le document partagé ; ici : lancer, essayer, suivre, valider.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use binome_core::Actor;
use binome_core::cartes::Carte;
use binome_core::modeles::livree;
use binome_flux::{Flux, verifier};
use binome_langue::tr;
use serde::Deserialize;
use serde_json::{Value, json};

use super::execution::{Execution, Recit};
use super::{Lancement, Origine, Quoi};
use crate::cartes::api::{Refus, salle_et_carte};
use crate::room::Room;
use crate::{ApiError, AppState};

fn refus(texte: String) -> Refus {
    Refus(StatusCode::CONFLICT, texte)
}

#[derive(Deserialize)]
pub(crate) struct Donnees {
    #[serde(default)]
    entree: Value,
    /// Pas à pas.
    #[serde(default)]
    pas: bool,
}

/// `POST …/flux/{flux}/lancer` `{ entree, pas? }`
pub(crate) async fn lancer(
    State(s): State<AppState>,
    Path((projet, flux)): Path<(String, String)>,
    Json(d): Json<Donnees>,
) -> Result<Json<Value>, Refus> {
    let room = s.room_prete(&projet).await?;
    let l = Lancement {
        pas: d.pas,
        ..Lancement::de(Origine::de("main", ""))
    };
    let e = room
        .lancer_flux(Quoi::Reference(&flux), d.entree, l)
        .map_err(refus)?;
    Ok(Json(json!({ "execution": e.id })))
}

#[derive(Deserialize)]
pub(crate) struct DeCarte {
    nom: String,
    #[serde(default)]
    entree: Value,
    /// Les chercheurs lisent le web sans demander chaque site. Seule la carte
    /// Recherche, que l'interface dessine, l'envoie : le pont d'une carte ne le
    /// connaît pas.
    #[serde(default)]
    web: bool,
}

/// `POST …/cartes/{carte}/flux` `{ nom, entree, web? }` : `binome.flux.lancer`,
/// pour un flux que le manifeste de la carte nomme.
pub(crate) async fn lancer_de_carte(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Json(d): Json<DeCarte>,
) -> Result<Json<Value>, Refus> {
    let (room, c) = salle_et_carte(&s, &projet, &carte)?;
    let e = lancer_pour(&room, &c, d)?;
    Ok(Json(json!({ "execution": e.id })))
}

/// Le flux que demande une carte, ou son back-end.
pub(crate) fn lancer_pour(room: &Room, c: &Carte, d: DeCarte) -> Result<Arc<Execution>, Refus> {
    if !c.manifeste.peut_lancer(&d.nom) {
        let texte = tr!(
            "La carte n'a pas le droit de lancer « {} » : ajoute-le à manifeste.flux.",
            d.nom
        );
        return Err(Refus(StatusCode::FORBIDDEN, texte));
    }
    let l = Lancement {
        web: d.web && c.manifeste.recherche,
        ..Lancement::de(Origine::de("carte", c.element.text.trim()))
    };
    // Une carte livrée marche sans qu'on ajoute d'abord son flux au projet ;
    // celui du projet, que l'humain a pu régler, passe devant.
    let livre = match room.fiche_flux(&d.nom) {
        Err(_) if room.read(|doc| livree(doc, c)) => room.flux_livre(&d.nom),
        _ => None,
    };
    // Ajouté au projet dans une autre langue, il y porte son nom traduit.
    let livre = livre.map(|f| room.fiche_flux(&f.flux.nom).unwrap_or(f));
    let quoi = livre.map_or(Quoi::Reference(&d.nom), |f| Quoi::Fiche(Box::new(f)));
    room.lancer_flux(quoi, d.entree, l).map_err(refus)
}

/// `POST …/flux/{flux}/valider` (l'humain qui valide)
pub(crate) async fn valider(
    State(s): State<AppState>,
    Path((projet, flux)): Path<(String, String)>,
    Json(humain): Json<Actor>,
) -> Result<StatusCode, Refus> {
    let room = s.room_prete(&projet).await?;
    room.valider_flux(&crate::ws::sanitize(humain), &flux)
        .map_err(refus)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST …/flux/{flux}/etapes/{etape}/essayer` `{ entree, precedent, etapes }`
pub(crate) async fn essayer(
    State(s): State<AppState>,
    Path((projet, flux, etape)): Path<(String, String, String)>,
    Json(valeurs): Json<Value>,
) -> Result<Json<Value>, Refus> {
    let room = s.room_prete(&projet).await?;
    let fiche = room.fiche_flux(&flux).map_err(refus)?;
    let e = room.essayer_etape(fiche, &etape, &valeurs).map_err(refus)?;
    Ok(Json(json!({ "execution": e.id })))
}

/// `POST …/flux/verifier` : ce qui ne va pas dans un flux, étape par étape, et
/// ses étapes rangées si on le demande.
pub(crate) async fn verifier(
    State(s): State<AppState>,
    Path(projet): Path<String>,
    Json(flux): Json<Value>,
) -> Result<Json<Value>, Refus> {
    let room = s.room_prete(&projet).await?;
    let mut flux = Flux::lire(&flux).map_err(|e| Refus(StatusCode::BAD_REQUEST, e))?;
    let problemes = verifier::verifier(&flux, &room.projet_flux());
    binome_flux::disposition::ranger(&mut flux);
    let places: serde_json::Map<String, Value> = flux
        .noeuds
        .iter()
        .map(|n| (n.id.clone(), json!([n.x, n.y])))
        .collect();
    Ok(Json(json!({ "problemes": problemes, "places": places })))
}

#[derive(Deserialize)]
pub(crate) struct Lesquelles {
    flux: Option<String>,
    limite: Option<u32>,
}

/// `GET …/flux/executions?flux=&limite=`
pub(crate) async fn executions(
    State(s): State<AppState>,
    Path(projet): Path<String>,
    Query(q): Query<Lesquelles>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let room = s.room_prete(&projet).await?;
    let recits = room.recits_flux(q.flux.as_deref(), q.limite.unwrap_or(50).min(1000));
    Ok(Json(recits.iter().map(Recit::resume).collect()))
}

/// `GET …/flux/executions/{execution}` : avec toutes ses valeurs.
pub(crate) async fn execution(
    State(s): State<AppState>,
    Path((projet, id)): Path<(String, String)>,
) -> Result<Json<Recit>, Refus> {
    let r = s.room_prete(&projet).await?.recit_flux(&id);
    r.map(Json).map_err(|e| Refus(StatusCode::NOT_FOUND, e))
}

/// `POST …/flux/executions/{execution}/arreter`
pub(crate) async fn arreter(
    State(s): State<AppState>,
    Path((projet, id)): Path<(String, String)>,
) -> Result<StatusCode, Refus> {
    // Déjà finie : c'est ce qu'on voulait.
    if let Some(e) = s.room_prete(&projet).await?.execution_flux(&id) {
        e.arreter();
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(crate) struct Reponse {
    etape: String,
    valeur: Value,
}

/// `POST …/flux/executions/{execution}/repondre` `{ etape, valeur }`
pub(crate) async fn repondre(
    State(s): State<AppState>,
    Path((projet, id)): Path<(String, String)>,
    Json(r): Json<Reponse>,
) -> Result<StatusCode, Refus> {
    let room: Arc<Room> = s.room_prete(&projet).await?;
    room.repondre_flux(&id, &r.etape, r.valeur).map_err(refus)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(crate) struct QuiEnvoie {
    agent: Option<String>,
}

/// `POST …/flux/avant-push?agent=` : les flux « avant l'envoi » acceptent-ils
/// ce code ?
pub(crate) async fn avant_push(
    State(s): State<AppState>,
    Path(projet): Path<String>,
    Query(q): Query<QuiEnvoie>,
    Json(push): Json<Value>,
) -> Result<Json<Value>, Refus> {
    let room = s.room_prete(&projet).await?;
    let avis = room.avant_push(q.agent.as_deref(), push).await;
    Ok(Json(
        json!({ "accepte": avis.is_ok(), "message": avis.err().unwrap_or_default() }),
    ))
}
