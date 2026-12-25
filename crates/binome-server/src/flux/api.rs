//! L'API des flux pour l'interface (voir `docs/flux.md`). Dessiner un flux
//! passe par le document partagé ; ici : lancer, essayer, suivre, valider.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use binome_core::Actor;
use binome_core::modeles::identifiant;
use binome_flux::{Flux, livres, verifier};
use serde::Deserialize;
use serde_json::{Value, json};

use super::execution::Recit;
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
}

/// `POST …/flux/{flux}/lancer` `{ entree }`
pub(crate) async fn lancer(
    State(s): State<AppState>,
    Path((projet, flux)): Path<(String, String)>,
    Json(d): Json<Donnees>,
) -> Result<Json<Value>, Refus> {
    let room = s.room_prete(&projet).await?;
    let l = Lancement::de(Origine::de("main", ""));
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
}

/// `POST …/cartes/{carte}/flux` `{ nom, entree }` : `binome.flux.lancer`,
/// pour un flux que le manifeste de la carte nomme.
pub(crate) async fn lancer_de_carte(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Json(d): Json<DeCarte>,
) -> Result<Json<Value>, Refus> {
    let (room, c) = salle_et_carte(&s, &projet, &carte)?;
    if !c.manifeste.peut_lancer(&d.nom) {
        let texte = format!(
            "La carte n'a pas le droit de lancer « {} » : ajoute-le à manifeste.flux.",
            d.nom
        );
        return Err(Refus(StatusCode::FORBIDDEN, texte));
    }
    let l = Lancement::de(Origine::de("carte", c.element.text.trim()));
    let e = room
        .lancer_flux(Quoi::Reference(&d.nom), d.entree, l)
        .map_err(refus)?;
    Ok(Json(json!({ "execution": e.id })))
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

/// `POST …/flux/executions/{execution}/relancer` : la même entrée, avec le
/// flux tel qu'il est maintenant.
pub(crate) async fn relancer(
    State(s): State<AppState>,
    Path((projet, id)): Path<(String, String)>,
) -> Result<Json<Value>, Refus> {
    let room = s.room_prete(&projet).await?;
    let r = room.recit_flux(&id).map_err(refus)?;
    let l = Lancement::de(Origine::de("main", ""));
    let e = room
        .lancer_flux(Quoi::Reference(&r.flux), r.entree, l)
        .map_err(refus)?;
    Ok(Json(json!({ "execution": e.id })))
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

/// `GET /api/flux/modeles` : ce qu'on peut copier dans un projet, les flux
/// livrés avec Binome et ceux gardés pour tous les projets.
pub(crate) async fn modeles(State(s): State<AppState>) -> Json<Value> {
    let livres: Vec<Value> = livres::livres()
        .into_iter()
        .map(|(id, f)| json!({ "id": id, "flux": f.interne() }))
        .collect();
    let communs: Vec<Value> = s
        .store()
        .flux_communs()
        .into_iter()
        .filter_map(|(id, texte)| {
            let f = Flux::lire(&serde_json::from_str(&texte).ok()?).ok()?;
            Some(json!({ "id": id, "flux": f.interne() }))
        })
        .collect();
    Json(json!({ "livres": livres, "communs": communs }))
}

/// `PUT /api/flux/modeles` : garde ce flux pour tous les projets.
pub(crate) async fn garder(
    State(s): State<AppState>,
    Json(flux): Json<Value>,
) -> Result<StatusCode, Refus> {
    let f = Flux::lire(&flux).map_err(|e| Refus(StatusCode::BAD_REQUEST, e))?;
    let texte = serde_json::to_string_pretty(&f.json()).unwrap_or_default();
    s.store()
        .garder_flux_commun(&f.slug(), Some(&texte))
        .map_err(|e| refus(e.to_string()))?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /api/flux/modeles/{id}`
pub(crate) async fn oublier(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, Refus> {
    s.store()
        .garder_flux_commun(&identifiant(&id), None)
        .map_err(|e| refus(e.to_string()))?;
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
