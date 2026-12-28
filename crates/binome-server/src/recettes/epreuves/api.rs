//! Les versions montrées pour l'interface (voir `docs/apercu.md` § 8). Leur
//! état arrive par le WebSocket.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use binome_langue::{dire, tr};
use binome_store::qualite::Qualite;
use serde::Deserialize;

use super::ARRETES;
use crate::cartes::api::Refus;
use crate::recettes::outils;
use crate::{ApiError, AppState};

/// `GET …/apercus/{version}/image`.
pub(crate) async fn image(
    State(s): State<AppState>,
    Path((projet, version)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    let chemin = s.store().image_montree(&projet, &version)?;
    let png = std::fs::read(chemin).map_err(binome_store::StoreError::from)?;
    // Une version ne change plus d'image.
    let garde = "private, max-age=86400";
    Ok((
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, garde),
        ],
        png,
    ))
}

/// `POST …/apercus/{version}/tester` : l'humain lance, ou relance, ses tests.
pub(crate) async fn tester(
    State(s): State<AppState>,
    Path((projet, version)): Path<(String, String)>,
) -> Result<StatusCode, Refus> {
    let room = s.room(&projet)?;
    let refus = |t: String| Refus(StatusCode::CONFLICT, t);
    // La copie se prend sur le code d'aujourd'hui.
    if room.epreuves(|t| t.versions().first().map(|v| v.id.clone())) != Some(version.clone()) {
        return Err(refus(
            tr!("Seule la dernière version montrée se teste : le code des autres a changé.").into(),
        ));
    }
    room.lancer_epreuve(&version, None, false)
        .map_err(|e| refus(tr!("Les tests ne partent pas : {e}")))?;
    Ok(StatusCode::ACCEPTED)
}

/// `POST …/apercus/tests/arreter`.
pub(crate) async fn arreter(
    State(s): State<AppState>,
    Path(projet): Path<String>,
) -> Result<StatusCode, Refus> {
    s.room(&projet)?.couper_epreuve(dire(ARRETES));
    Ok(StatusCode::NO_CONTENT)
}

/// `POST …/apercus/{version}/accepter` : l'humain a vu les tests retirés ou
/// changés.
pub(crate) async fn accepter(
    State(s): State<AppState>,
    Path((projet, version)): Path<(String, String)>,
) -> Result<StatusCode, Refus> {
    if s.room(&projet)?.accepter_reculs(&version) {
        return Ok(StatusCode::NO_CONTENT);
    }
    let texte = tr!("Il n'y a plus rien à accepter dans cette version.").into();
    Err(Refus(StatusCode::CONFLICT, texte))
}

/// `POST …/apercus/{version}/eprouver` : glisse de petits défauts dans la
/// copie, pour voir si les tests les attrapent.
pub(crate) async fn eprouver(
    State(s): State<AppState>,
    Path((projet, version)): Path<(String, String)>,
) -> Result<StatusCode, Refus> {
    s.room(&projet)?
        .eprouver(&version)
        .map_err(|e| Refus(StatusCode::CONFLICT, e))?;
    Ok(StatusCode::ACCEPTED)
}

/// `GET /api/projects/{id}/qualite` : les tests du projet dans le temps.
pub(crate) async fn qualite(
    State(s): State<AppState>,
    Path(projet): Path<String>,
) -> Result<Json<Qualite>, ApiError> {
    s.store().project(&projet)?;
    Ok(Json(s.store().qualite(&projet)))
}

#[derive(Deserialize)]
pub(crate) struct JournalQuery {
    filtre: Option<String>,
}

/// `GET …/apercus/{version}/journal` : la fin du journal de ses tests, tant que
/// d'autres ne sont pas partis.
pub(crate) async fn journal(
    State(s): State<AppState>,
    Path((projet, version)): Path<(String, String)>,
    Query(q): Query<JournalQuery>,
) -> Result<String, Refus> {
    let room = s.room(&projet)?;
    let e = room.epreuves(|t| {
        let siens = t.derniers.as_ref().filter(|(v, _)| *v == version);
        siens.map(|(_, e)| std::sync::Arc::clone(e))
    });
    let e = e.ok_or_else(|| {
        Refus(
            StatusCode::NOT_FOUND,
            tr!("Le journal de ces tests n'est plus gardé.").into(),
        )
    })?;
    Ok(outils::extrait(&e.journal(), q.filtre.as_deref(), 2000))
}
