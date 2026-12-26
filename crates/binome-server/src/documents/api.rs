//! Les routes des documents (docs/fichier.md § 6), sous
//! `/api/projects/{id}/code/document`, jeton exigé.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};

use super::{Etat, demander};
use crate::AppState;
use crate::code::api::Rendu;
use crate::code::api_fichier::Demande;
use crate::code::service::servir;

async fn etat(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<Demande>,
) -> Rendu<Json<Etat>> {
    Ok(Json(demander(s.room(&id)?, q.voulu(), false).await?))
}

async fn preparer(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<Demande>,
) -> Rendu<Json<Etat>> {
    Ok(Json(demander(s.room(&id)?, q.voulu(), true).await?))
}

async fn pdf(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<Demande>,
    entetes: HeaderMap,
) -> Rendu<Response> {
    let room: Arc<_> = s.room(&id)?;
    let contenu = super::pdf(&room, &q.voulu()).await?;
    Ok(servir(contenu, &entetes, &q.service()))
}

pub(crate) fn routes() -> Router<AppState> {
    let route = |chemin: &str| format!("/api/projects/{{id}}/code/document{chemin}");
    Router::new()
        .route(&route(""), get(etat))
        .route(&route("/preparer"), post(preparer))
        .route(&route("/pdf"), get(pdf))
}
