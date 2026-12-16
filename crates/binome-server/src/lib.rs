//! Serveur local de Binome.
//!
//! - `GET  /api/health`                   — sans jeton, pour vérifier que le moteur tourne
//! - `GET  /api/projects`                 — liste des projets
//! - `POST /api/projects`                 — création `{ "name": "…" }`
//! - `GET  /api/projects/{id}/journal`    — dernières entrées du journal
//! - `GET  /ws/projects/{id}`             — synchronisation temps réel (voir `binome_core::protocol`)
//! - tout le reste                        — interface web embarquée
//!
//! Toutes les routes `/api` (sauf `health`) et `/ws` exigent le jeton de
//! session, en en-tête `x-binome-token` ou en paramètre `?token=`.

mod assets;
mod room;
mod security;
mod ws;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router, middleware};
use binome_store::{ProjectInfo, Store, StoreError};
use serde::Deserialize;
use tokio::net::TcpListener;

pub use room::Room;

/// État partagé par toutes les requêtes.
#[derive(Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

struct Inner {
    store: Store,
    token: String,
    rooms: Mutex<HashMap<String, Arc<Room>>>,
}

impl AppState {
    pub fn new(store: Store, token: impl Into<String>) -> Self {
        Self {
            inner: Arc::new(Inner {
                store,
                token: token.into(),
                rooms: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn store(&self) -> &Store {
        &self.inner.store
    }

    pub fn token(&self) -> &str {
        &self.inner.token
    }

    /// La salle d'un projet, chargée depuis le disque à la première demande.
    pub fn room(&self, id: &str) -> Result<Arc<Room>, ApiError> {
        let mut rooms = self.inner.rooms.lock().unwrap();
        if let Some(r) = rooms.get(id) {
            return Ok(r.clone());
        }
        let room =
            Room::load(&self.inner.store, id).map_err(|e| match e.downcast::<StoreError>() {
                Ok(StoreError::NotFound(id)) | Ok(StoreError::BadId(id)) => ApiError::NotFound(id),
                Ok(e) => ApiError::Internal(e.into()),
                Err(e) => ApiError::Internal(e),
            })?;
        rooms.insert(id.to_string(), room.clone());
        Ok(room)
    }

    /// Écrit sur disque les projets modifiés.
    pub fn flush_all(&self) {
        let rooms: Vec<_> = self.inner.rooms.lock().unwrap().values().cloned().collect();
        for room in rooms {
            if let Err(e) = room.flush(&self.inner.store) {
                tracing::error!(projet = %room.id, "sauvegarde impossible : {e:#}");
            }
        }
    }
}

pub fn router(state: AppState) -> Router {
    let protected = Router::new()
        .route("/api/projects", get(list_projects).post(create_project))
        .route("/api/projects/{id}/journal", get(journal))
        .route("/ws/projects/{id}", get(ws::upgrade))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            security::require_token,
        ));

    Router::new()
        .route("/api/health", get(|| async { "ok" }))
        .merge(protected)
        .fallback(assets::serve)
        .layer(middleware::from_fn(security::local_only))
        .with_state(state)
}

/// Jeton de session aléatoire (244 bits d'entropie).
pub fn random_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

/// Lance le serveur et la sauvegarde périodique, jusqu'à Ctrl+C.
pub async fn serve(listener: TcpListener, state: AppState) -> anyhow::Result<()> {
    let saver = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(1000));
        loop {
            tick.tick().await;
            let s = saver.clone();
            let _ = tokio::task::spawn_blocking(move || s.flush_all()).await;
        }
    });

    let app = router(state.clone()).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    state.flush_all();
    Ok(())
}

async fn list_projects(State(s): State<AppState>) -> Result<Json<Vec<ProjectInfo>>, ApiError> {
    Ok(Json(s.store().list_projects()?))
}

#[derive(Deserialize)]
struct NewProject {
    name: String,
}

async fn create_project(
    State(s): State<AppState>,
    Json(body): Json<NewProject>,
) -> Result<(StatusCode, Json<ProjectInfo>), ApiError> {
    let info = s.store().create_project(&body.name)?;
    tracing::info!(projet = %info.id, nom = %info.name, "projet créé");
    Ok((StatusCode::CREATED, Json(info)))
}

#[derive(Deserialize)]
struct Limit {
    limit: Option<usize>,
}

async fn journal(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<Limit>,
) -> Result<Json<Vec<binome_store::JournalEntry>>, ApiError> {
    s.store().project(&id)?;
    let entries = s
        .store()
        .journal(&id)?
        .recent(q.limit.unwrap_or(50).min(500))?;
    Ok(Json(entries))
}

#[derive(Debug)]
pub enum ApiError {
    NotFound(String),
    Internal(anyhow::Error),
}

impl From<StoreError> for ApiError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::NotFound(id) | StoreError::BadId(id) => ApiError::NotFound(id),
            e => ApiError::Internal(e.into()),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match self {
            ApiError::NotFound(id) => {
                (StatusCode::NOT_FOUND, format!("projet introuvable : {id}")).into_response()
            }
            ApiError::Internal(e) => {
                tracing::error!("{e:#}");
                (StatusCode::INTERNAL_SERVER_ERROR, "erreur interne").into_response()
            }
        }
    }
}
