//! Les routes du back-end d'une carte, pour l'interface et le pont.

use axum::Json;
use axum::extract::{Path, State};
use binome_langue::tr;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::cartes::api::{Refus, refus_du_bus, salle_et_carte};
use crate::room::Room;

fn dire(room: &Room, carte: &str) -> Value {
    json!({
        "etat": room.etat_backend(carte),
        "journal": room.backends.journal(carte),
    })
}

/// `GET …/backend` : où il en est (`null` sans back-end) et son journal.
pub(crate) async fn etat(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
) -> Result<Json<Value>, Refus> {
    let (room, _) = salle_et_carte(&s, &projet, &carte)?;
    Ok(Json(dire(&room, &carte)))
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Quoi {
    /// La carte est affichée : redit tant qu'elle l'est.
    Vue,
    Relancer,
    Arreter,
}

#[derive(Deserialize)]
pub(crate) struct Geste {
    geste: Quoi,
}

/// `POST …/backend` `{ geste }`. Relancer oublie les refus : l'humain est
/// interrogé à nouveau.
pub(crate) async fn geste(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Json(g): Json<Geste>,
) -> Result<Json<Value>, Refus> {
    let (room, _) = salle_et_carte(&s, &projet, &carte)?;
    match g.geste {
        Quoi::Vue => room.backend_vu(&carte),
        Quoi::Arreter => room.suspendre_backend(&carte).await,
        Quoi::Relancer => {
            let _ = room.edit(
                &binome_core::Actor::system(),
                tr!("droits du back-end"),
                |doc| binome_core::cartes::ecrire_valeur(doc, &carte, "backendRefuse", None),
            );
            room.redemarrer_backend(&carte)
                .await
                .map_err(|t| Refus(axum::http::StatusCode::CONFLICT, t))?;
        }
    }
    Ok(Json(dire(&room, &carte)))
}

#[derive(Deserialize)]
pub(crate) struct Appel {
    #[serde(default)]
    nom: String,
    #[serde(default)]
    donnees: Value,
    delai: Option<u64>,
}

/// `POST …/backend/appeler` : `binome.backend.appeler(nom, donnees, options)`.
/// Rend `{ donnees }`.
pub(crate) async fn appeler(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Json(a): Json<Appel>,
) -> Result<Json<Value>, Refus> {
    let (room, c) = salle_et_carte(&s, &projet, &carte)?;
    let reponse = room
        .appeler_backend(&carte, &a.nom, a.donnees, a.delai, super::PATIENCE)
        .await
        .map_err(|r| refus_du_bus(&room, &carte, &c, r))?;
    Ok(Json(json!({ "donnees": reponse })))
}
