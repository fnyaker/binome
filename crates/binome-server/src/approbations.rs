//! Les accords retenus (« la première fois », puis seul) : les voir et les
//! oublier (`docs/securite.md` § 2).

use axum::Json;
use axum::extract::{Path, State};
use binome_langue::tr;
use binome_store::{Accord, Oubli};
use serde::Serialize;

use crate::{ApiError, AppState};

/// Un accord, avec le nom de l'agent qui en profite.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Vu {
    #[serde(flatten)]
    accord: Accord,
    /// Absent : l'agent n'est plus dans le projet.
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_name: Option<String>,
}

/// `GET /api/projects/{id}/approbations` : le plus récent d'abord.
pub(crate) async fn lister(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<Vu>>, ApiError> {
    let project = s.store().project(&id)?;
    let accords = s.store().journal(&id)?.accords()?;
    let vus = accords.into_iter().map(|accord| Vu {
        agent_name: project
            .agents
            .iter()
            .find(|a| a.id == accord.agent_id)
            .map(|a| a.name.clone()),
        accord,
    });
    Ok(Json(vus.collect()))
}

/// `DELETE /api/projects/{id}/approbations` : oublie ceux que le corps
/// désigne (`{}` : tous), et rend ceux qui restent.
pub(crate) async fn oublier(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(oubli): Json<Oubli>,
) -> Result<Json<Vec<Vu>>, ApiError> {
    if s.store().project(&id)?.read_only {
        return Err(ApiError::Conflict(
            tr!("ce projet est ouvert en lecture seule").into(),
        ));
    }
    s.store().journal(&id)?.oublier_accords(&oubli)?;
    lister(State(s), Path(id)).await
}
