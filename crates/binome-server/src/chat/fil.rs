//! Remonter le fil au-delà des derniers messages (docs/conversation.md) :
//! l'interface demande une page autour d'un message, avant, après, ou la fin
//! d'un canal.

use axum::extract::{Path, Query, State};
use axum::routing::get;
use axum::{Json, Router};
use binome_langue::tr;
use binome_store::fil::{Endroit, Page};
use serde::Deserialize;

use super::Chat;
use crate::{ApiError, AppState};

/// Messages d'une page ; autour d'un message, la moitié de chaque côté.
const PAR_PAGE: usize = 50;

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/api/projects/{id}/fil", get(lire))
}

/// Un seul des quatre.
#[derive(Deserialize)]
struct Demande {
    autour: Option<String>,
    avant: Option<String>,
    apres: Option<String>,
    canal: Option<String>,
}

async fn lire(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(d): Query<Demande>,
) -> Result<Json<Page>, ApiError> {
    let (ou, nombre) = match (&d.autour, &d.avant, &d.apres, &d.canal) {
        (Some(m), None, None, None) => (Endroit::Autour(m), PAR_PAGE / 2),
        (None, Some(m), None, None) => (Endroit::Avant(m), PAR_PAGE),
        (None, None, Some(m), None) => (Endroit::Apres(m), PAR_PAGE),
        (None, None, None, Some(c)) => (Endroit::Fin(c), PAR_PAGE),
        _ => {
            return Err(ApiError::BadRequest(
                tr!("Il faut un seul de « autour », « avant », « apres » ou « canal ».").into(),
            ));
        }
    };
    Ok(Json(s.room(&id)?.chat().page_du_fil(ou, nombre)?))
}

impl Chat {
    /// Un message en train de s'écrire se lit tel qu'il est, pas tel qu'il
    /// commençait.
    fn page_du_fil(&self, ou: Endroit, nombre: usize) -> binome_store::Result<Page> {
        let st = self.inner.state.lock().unwrap();
        let mut page = self.inner.journal.lock().unwrap().page_du_fil(ou, nombre)?;
        for m in &mut page.messages {
            if let Some(vif) = st.in_flight.get(&m.id) {
                m.clone_from(vif);
            }
        }
        Ok(page)
    }
}
