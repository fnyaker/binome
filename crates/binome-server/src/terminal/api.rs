//! Les routes de la carte Terminal (voir `docs/terminal.md` § 4). Le jeton de
//! l'interface est exigé : ni un agent, ni une carte ne l'a. Un appareil
//! distant n'y entre que si l'humain le lui a permis.

use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Extension, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};

use super::session::{Geste, Phase, Session, Taille};
use super::{Lieu, Terminaux};
use crate::acces::{Associe, Coupure};
use crate::cartes::api::Refus;
use crate::security::refus_jeton;
use crate::{ApiError, AppState};

/// Un collage plus gros se refuse.
pub(crate) const FRAPPE_MAX: usize = 1_048_576;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/projects/{id}/terminal/{carte}",
            get(lieux).post(ouvrir).delete(fermer),
        )
        .route("/ws/projects/{id}/terminal/{carte}", get(joindre))
}

async fn lieux(
    State(s): State<AppState>,
    Path((id, _)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    Ok(Json(s.room(&id)?.lieux_des_terminaux().await))
}

#[derive(Deserialize)]
struct Ouverture {
    lieu: Lieu,
    #[serde(default)]
    accord: bool,
    #[serde(flatten)]
    taille: Taille,
}

async fn ouvrir(
    State(s): State<AppState>,
    Path((id, carte)): Path<(String, String)>,
    Json(o): Json<Ouverture>,
) -> Result<StatusCode, Refus> {
    let room = s.room(&id)?;
    room.ouvrir_terminal(&carte, o.lieu, o.accord, o.taille)
        .await
        .map_err(|e| Refus(StatusCode::CONFLICT, e))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Le ferme, et la carte propose d'en ouvrir un autre.
async fn fermer(
    State(s): State<AppState>,
    Path((id, carte)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    s.room(&id)?.terminaux.oublier(&carte);
    Ok(StatusCode::NO_CONTENT)
}

async fn joindre(
    State(s): State<AppState>,
    Path((id, carte)): Path<(String, String)>,
    appareil: Option<Extension<Associe>>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let room = s.room(&id)?;
    let appareil = appareil.map(|Extension(a)| a);
    // Abonnée avant de vérifier : un droit retiré entre-temps coupe aussi.
    let Some(coupure) = s.acces().coupure(appareil.clone()) else {
        return Ok(refus_jeton());
    };
    if !s.acces().permet_terminal(appareil.as_ref()) {
        return Ok(StatusCode::FORBIDDEN.into_response());
    }
    Ok(ws
        .max_message_size(FRAPPE_MAX)
        .on_upgrade(async move |socket| relayer(socket, &room.terminaux, &carte, coupure).await))
}

/// Relie une page au terminal rangé sous `cle` (une carte, un harness), celui
/// d'après compris, jusqu'à ce qu'elle parte ou perde son droit. Le terminal,
/// lui, continue.
pub(crate) async fn relayer(socket: WebSocket, terminaux: &Terminaux, cle: &str, coupure: Coupure) {
    let (mut tx, rx) = socket.split();
    tokio::select! {
        () = coupure => {}
        () = recevoir(rx, terminaux, cle) => {}
        _ = montrer(&mut tx, terminaux, cle) => {}
    }
    let _ = tx.send(Message::Close(None)).await;
}

async fn recevoir(mut rx: SplitStream<WebSocket>, terminaux: &Terminaux, cle: &str) {
    while let Some(Ok(m)) = rx.next().await {
        let geste = match m {
            Message::Binary(b) => Geste::Taper(b.to_vec()),
            Message::Text(t) => match serde_json::from_str(&t) {
                Ok(taille) => Geste::Tailler(taille),
                Err(_) => continue,
            },
            _ => continue,
        };
        if let Some(s) = terminaux.de(cle) {
            s.faire(geste).await;
        }
    }
}

type Sortie = SplitSink<WebSocket, Message>;

async fn dire(tx: &mut Sortie, v: Value) -> Result<(), axum::Error> {
    tx.send(Message::Text(v.to_string().into())).await
}

/// L'état du terminal, puis tout ce qu'il écrit. Entre `rejoue` et
/// `direct`, c'est du passé : la page n'y répond pas.
async fn montrer(tx: &mut Sortie, terminaux: &Terminaux, cle: &str) -> Result<(), axum::Error> {
    let mut change = terminaux.change.subscribe();
    loop {
        change.borrow_and_update();
        let session = terminaux.de(cle);
        // Lue avant de la dire : un changement entre-temps se dira aussi.
        let phase = session.as_ref().map(|s| s.etat.borrow().phase);
        let etat = session.as_ref().map(|s| s.json());
        dire(tx, json!({ "t": "etat", "terminal": etat })).await?;
        let Some((s, phase)) = session.zip(phase) else {
            if change.changed().await.is_err() {
                return Ok(());
            }
            continue;
        };
        tokio::select! {
            r = suivre(tx, &s, phase) => return r,
            () = remplacee(&mut change, terminaux, cle, &s) => {}
        }
    }
}

/// Attend qu'un autre terminal prenne la place, ou qu'il n'y en ait plus.
async fn remplacee(
    change: &mut tokio::sync::watch::Receiver<()>,
    terminaux: &Terminaux,
    cle: &str,
    s: &Arc<Session>,
) {
    let encore = || {
        let actuelle = terminaux.de(cle);
        actuelle.is_some_and(|a| Arc::ptr_eq(&a, s))
    };
    while change.changed().await.is_ok() && encore() {}
}

/// `phase` : celle que la page connaît.
async fn suivre(tx: &mut Sortie, s: &Session, mut phase: Phase) -> Result<(), axum::Error> {
    let mut etat = s.etat.subscribe();
    let mut place = 0;
    let mut rejoue = true;
    dire(tx, json!({ "t": "rejoue" })).await?;
    loop {
        let nouvelle = etat.borrow_and_update().phase;
        while let Some((octets, ensuite)) = s.suite(place) {
            // Trop de retard : ce qui manque est oublié, la page repart de zéro.
            if place + octets.len() as u64 != ensuite {
                rejoue = true;
                dire(tx, json!({ "t": "rejoue" })).await?;
            }
            place = ensuite;
            tx.send(Message::Binary(octets.into())).await?;
        }
        if rejoue {
            rejoue = false;
            dire(tx, json!({ "t": "direct" })).await?;
        }
        if nouvelle != phase {
            phase = nouvelle;
            dire(tx, json!({ "t": "etat", "terminal": s.json() })).await?;
        }
        if etat.changed().await.is_err() {
            return Ok(());
        }
    }
}
