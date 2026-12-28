//! L'entretien de Binome sur ce PC (voir `docs/entretien.md`) : la place qu'il
//! prend, les versions plus récentes, son journal technique, ce qui
//! marche sans Internet. Rien ne s'efface ni ne s'installe sans un geste de l'humain.

pub(crate) mod internet;
pub(crate) mod journal;
pub(crate) mod maj;
pub(crate) mod place;

use axum::Router;
use axum::routing::{get, post, put};

use crate::AppState;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/journal-technique",
            get(journal::lire).delete(journal::vider),
        )
        .route("/api/journal-technique/export", get(journal::exporter))
        .route("/api/connexion", get(internet::lire))
        .route("/api/place", get(place::lire))
        .route("/api/place/nettoyer", post(place::nettoyer))
        .route("/api/mises-a-jour", get(maj::lire))
        .route("/api/mises-a-jour/verifier", post(maj::verifier))
        .route("/api/mises-a-jour/harness/{id}", put(maj::choisir))
}
