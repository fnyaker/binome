//! `GET /ws/hublot/{projet}/{carte}` : une carte Hublot affichée
//! (`docs/hublot.md`, § 6).

use std::sync::Arc;

use axum::Extension;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use binome_langue::tr;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::json;

use super::{Entree, Poste, poids};
use crate::acces::Associe;
use crate::room::Room;
use crate::security::refus_jeton;
use crate::{ApiError, AppState};

/// Un texte collé peut être long, pas plus.
const MESSAGE_MAX: usize = 1_048_576;
const NOM_MAX: usize = 80;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum DeLaPage {
    Main { prendre: bool, nom: String },
}

pub(crate) async fn ouvrir(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    appareil: Option<Extension<Associe>>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let room = s.room(&projet)?;
    let poste = match room.poste(&carte) {
        Ok(p) => p,
        Err(e) => return Ok((StatusCode::NOT_FOUND, e).into_response()),
    };
    let Some(coupee) = s.acces().coupure(appareil.map(|Extension(a)| a)) else {
        return Ok(refus_jeton());
    };
    Ok(ws
        .max_message_size(MESSAGE_MAX)
        .on_upgrade(move |socket| async move {
            let visite = Visite::nouvelle(room, poste);
            tokio::select! {
                () = coupee => {}
                () = visite.suivre(socket) => {}
            }
        }))
}

/// Une page affichée ; lâchée, elle rend la main et ne regarde plus.
struct Visite {
    room: Arc<Room>,
    poste: Arc<Poste>,
    entree: tokio::sync::Mutex<Entree>,
    page: u64,
}

impl Drop for Visite {
    fn drop(&mut self) {
        self.poste.partir(&self.room, self.page);
    }
}

impl Visite {
    fn nouvelle(room: Arc<Room>, poste: Arc<Poste>) -> Visite {
        let entree = poste.arriver(&room);
        Visite {
            page: entree.page,
            entree: tokio::sync::Mutex::new(entree),
            room,
            poste,
        }
    }

    /// Une page qui lit lentement ne retarde pas ses propres gestes.
    async fn suivre(&self, socket: WebSocket) {
        let (mut vers, mut de) = socket.split();
        let ecrire = async {
            let mut entree = self.entree.lock().await;
            while let Some(m) = entree.suivante().await {
                let n = poids(&m);
                if vers.send(m).await.is_err() {
                    return;
                }
                entree.partie(n);
            }
        };
        let lire = async {
            while let Some(Ok(m)) = de.next().await {
                match m {
                    Message::Binary(octets) => {
                        self.poste.de_la_page(&self.room, self.page, &octets);
                    }
                    Message::Text(t) => {
                        if let Ok(m) = serde_json::from_str(&t) {
                            self.faire(m);
                        }
                    }
                    _ => {}
                }
            }
        };
        tokio::select! {
            () = ecrire => {}
            () = lire => {}
        }
    }

    fn faire(&self, DeLaPage::Main { prendre, nom }: DeLaPage) {
        if prendre && self.room.fige() {
            return self.poste.refuser(
                self.page,
                tr!("Le projet est archivé : son bureau ne se touche plus."),
            );
        }
        let nom: String = nom.chars().take(NOM_MAX).collect();
        self.poste.main(&self.room, self.page, prendre, &nom);
    }
}

impl Poste {
    fn refuser(&self, page: u64, texte: &str) {
        if let Some(p) = self.dedans.lock().unwrap().pages.get(&page) {
            let m = json!({ "type": "erreur", "texte": texte });
            p.envoyer(Message::Text(m.to_string().into()));
        }
    }
}
