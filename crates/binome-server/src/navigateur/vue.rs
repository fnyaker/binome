//! La carte Navigateur : l'image de la page en direct, et les gestes de
//! l'humain quand il prend la main. Un WebSocket par carte. Voir
//! `docs/navigateur.md`.

use std::sync::Arc;

use axum::Extension;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::response::Response;
use binome_core::Actor;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::watch;

use super::page;
use super::session::Session;
use crate::acces::Associe;
use crate::room::Room;
use crate::security::refus_jeton;
use crate::{ApiError, AppState};

#[derive(Debug, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum DuClient {
    /// Montre le navigateur de cet agent.
    Voir {
        agent: String,
    },
    /// Prend la main, ou la rend.
    Main {
        prendre: bool,
        nom: String,
    },
    /// Va à une adresse ; ouvre le navigateur de l'agent s'il ne l'est pas.
    Aller {
        agent: String,
        adresse: String,
    },
    Retour,
    Avancer,
    Recharger,
    Onglet {
        id: String,
    },
    FermerOnglet {
        id: String,
    },
    Taille {
        nom: String,
    },
    /// Permet à ce navigateur de joindre ces domaines, puis recharge.
    Autoriser {
        domaines: Vec<String>,
    },
    /// La réponse au dialogue de la page.
    Repondre {
        accepter: bool,
    },
    /// Ferme le navigateur.
    Fermer,
    Souris {
        genre: Genre,
        x: f64,
        y: f64,
        #[serde(default)]
        clics: u32,
        #[serde(default)]
        dx: f64,
        #[serde(default)]
        dy: f64,
    },
    Touche {
        nom: String,
    },
    Texte {
        texte: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Genre {
    Bouge,
    Appuie,
    Relache,
    Roule,
}

impl DuClient {
    /// Ce geste agit-il dans la page ? Il faut alors avoir la main.
    fn demande_la_main(&self) -> bool {
        use DuClient::*;
        matches!(
            self,
            Retour
                | Avancer
                | Recharger
                | Onglet { .. }
                | FermerOnglet { .. }
                | Taille { .. }
                | Repondre { .. }
                | Souris { .. }
                | Touche { .. }
                | Texte { .. }
        )
    }
}

pub(crate) async fn ouvrir(
    State(state): State<AppState>,
    Path(id): Path<String>,
    appareil: Option<Extension<Associe>>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let room = state.room(&id)?;
    let Some(coupee) = state.acces().coupure(appareil.map(|Extension(a)| a)) else {
        return Ok(refus_jeton());
    };
    Ok(ws
        .max_message_size(1024 * 1024)
        .on_upgrade(move |socket| async move {
            let mut carte = Carte {
                socket,
                room,
                state,
                voulu: None,
                regard: None,
            };
            tokio::select! {
                () = coupee => {}
                _ = carte.suivre() => {}
            }
        }))
}

/// Une carte qui regarde un navigateur ; la dernière qui part le laisse à
/// l'agent.
struct Regard {
    session: Arc<Session>,
    room: Arc<Room>,
    change: watch::Receiver<()>,
    image: watch::Receiver<Option<axum::body::Bytes>>,
}

impl Regard {
    fn nouveau(session: Arc<Session>, room: Arc<Room>) -> Self {
        let mut image = session.image.subscribe();
        // La dernière image connue part tout de suite.
        image.mark_changed();
        let change = session.change.subscribe();
        session.regarder();
        Self {
            session,
            room,
            change,
            image,
        }
    }
}

impl Drop for Regard {
    fn drop(&mut self) {
        if self.session.ne_plus_regarder() && self.session.humain_a_la_main() {
            rendre(&self.room, &self.session, "L'humain");
        }
    }
}

/// Rend la main à l'agent, et le prévient s'il l'attendait.
fn rendre(room: &Room, session: &Session, nom: &str) {
    if session.donner_la_main(false) {
        room.chat().deliver(
            &Actor::system(),
            &format!(
                "{nom} t'a rendu la main sur le navigateur : relis la page (lire_page) et continue."
            ),
            std::slice::from_ref(&session.agent),
        );
    }
}

struct Carte {
    socket: WebSocket,
    room: Arc<Room>,
    state: AppState,
    /// L'agent choisi dans la carte ; aucun : le dernier navigateur ouvert.
    voulu: Option<String>,
    regard: Option<Regard>,
}

/// Attend le prochain changement ; jamais, sans navigateur à regarder.
async fn change<T>(r: Option<&mut watch::Receiver<T>>) {
    if let Some(r) = r
        && r.changed().await.is_ok()
    {
        return;
    }
    std::future::pending().await
}

impl Carte {
    /// Regarde le navigateur voulu, s'il est ouvert.
    fn choisir(&mut self) {
        let sessions = self.room.navigateurs.toutes();
        let voulu = self.voulu.as_ref();
        let session = match voulu {
            Some(a) => sessions.iter().find(|s| &s.agent == a),
            None => sessions.last(),
        };
        let meme = match (&self.regard, session) {
            (Some(r), Some(s)) => Arc::ptr_eq(&r.session, s),
            (None, None) => true,
            _ => false,
        };
        if !meme {
            let session = session.cloned();
            self.regard = session.map(|s| Regard::nouveau(s, Arc::clone(&self.room)));
        }
    }

    async fn dire(&mut self, v: Value) -> Result<(), axum::Error> {
        self.socket.send(Message::Text(v.to_string().into())).await
    }

    async fn dire_etat(&mut self) -> Result<(), axum::Error> {
        let ouverts: Vec<String> = self
            .room
            .navigateurs
            .toutes()
            .iter()
            .map(|s| s.agent.clone())
            .collect();
        let vu = self.regard.as_ref().map(|r| r.session.json());
        self.dire(json!({ "type": "etat", "ouverts": ouverts, "vu": vu }))
            .await
    }

    async fn suivre(&mut self) -> Result<(), axum::Error> {
        let mut liste = self.room.navigateurs.change.subscribe();
        self.choisir();
        self.dire_etat().await?;
        loop {
            let (vu, image) = match &mut self.regard {
                Some(r) => (Some(&mut r.change), Some(&mut r.image)),
                None => (None, None),
            };
            tokio::select! {
                m = self.socket.recv() => {
                    let Some(Ok(m)) = m else { return Ok(()) };
                    let Message::Text(t) = m else { continue };
                    let Ok(d) = serde_json::from_str::<DuClient>(&t) else { continue };
                    if let Err(texte) = self.faire(d).await {
                        self.dire(json!({ "type": "erreur", "texte": texte })).await?;
                    }
                }
                _ = liste.changed() => {
                    self.choisir();
                    self.dire_etat().await?;
                }
                () = change(vu) => self.dire_etat().await?,
                () = change(image) => {
                    let image = self
                        .regard
                        .as_mut()
                        .and_then(|r| r.image.borrow_and_update().clone());
                    if let Some(image) = image {
                        self.socket.send(Message::Binary(image)).await?;
                    }
                }
            }
        }
    }

    async fn faire(&mut self, d: DuClient) -> Result<(), String> {
        match d {
            DuClient::Voir { agent } => {
                self.voulu = Some(agent);
                self.choisir();
                return self.dire_etat().await.map_err(|e| e.to_string());
            }
            DuClient::Aller { agent, adresse } => return self.aller(&agent, &adresse).await,
            _ => {}
        }
        let Some(regard) = &self.regard else {
            return Err("Aucun navigateur n'est ouvert.".into());
        };
        let s = &regard.session;
        if d.demande_la_main() && !s.humain_a_la_main() {
            return Err("Prends d'abord la main.".into());
        }
        match d {
            DuClient::Main { prendre: true, .. } => {
                s.donner_la_main(true);
            }
            DuClient::Main { nom, .. } => rendre(&self.room, s, &nom),
            DuClient::Retour => s.historique(-1).await?,
            DuClient::Avancer => s.historique(1).await?,
            DuClient::Recharger => s.recharger().await?,
            DuClient::Onglet { id } => {
                s.montrer(&id);
            }
            DuClient::FermerOnglet { id } => s.fermer_onglet(&id),
            DuClient::Taille { nom } => s.regler_taille(page::taille(&nom)?),
            DuClient::Autoriser { domaines } => {
                s.politique.autoriser(domaines.iter().map(String::as_str));
                s.recharger().await?;
            }
            DuClient::Repondre { accepter } => s.repondre(accepter),
            DuClient::Fermer => s.fermer(),
            DuClient::Souris {
                genre,
                x,
                y,
                clics,
                dx,
                dy,
            } => {
                let (sorte, bouton) = match genre {
                    Genre::Bouge => ("mouseMoved", "none"),
                    Genre::Appuie => ("mousePressed", "left"),
                    Genre::Relache => ("mouseReleased", "left"),
                    Genre::Roule => ("mouseWheel", "none"),
                };
                s.poster(
                    "Input.dispatchMouseEvent",
                    json!({ "type": sorte, "x": x, "y": y, "button": bouton,
                            "clickCount": clics, "deltaX": dx, "deltaY": dy }),
                );
            }
            DuClient::Touche { nom } => {
                for e in page::touche(&nom)? {
                    s.poster("Input.dispatchKeyEvent", e);
                }
            }
            DuClient::Texte { texte } => s.poster("Input.insertText", json!({ "text": texte })),
            DuClient::Voir { .. } | DuClient::Aller { .. } => {}
        }
        Ok(())
    }

    /// L'humain va lui-même quelque part : c'est son accord pour ce site, et
    /// il prend la main.
    async fn aller(&mut self, agent: &str, adresse: &str) -> Result<(), String> {
        let u = page::adresse(adresse)?;
        let session = self.room.navigateur(&self.state, agent).await?;
        self.voulu = Some(agent.to_string());
        self.choisir();
        session.donner_la_main(true);
        let hote = u.host_str().unwrap_or_default().trim_matches(['[', ']']);
        let port = u.port_or_known_default().unwrap_or(443);
        session.politique.autoriser_hote(hote, port);
        session.poster("Page.navigate", json!({ "url": u.as_str() }));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gestures_in_the_page_need_the_hand() {
        let lire = |v: Value| serde_json::from_value::<DuClient>(v).unwrap();
        for geste in [
            json!({ "type": "retour" }),
            json!({ "type": "avancer" }),
            json!({ "type": "recharger" }),
            json!({ "type": "onglet", "id": "x" }),
            json!({ "type": "fermerOnglet", "id": "x" }),
            json!({ "type": "taille", "nom": "pc" }),
            json!({ "type": "repondre", "accepter": true }),
            json!({ "type": "souris", "genre": "appuie", "x": 1, "y": 2, "clics": 1 }),
            json!({ "type": "touche", "nom": "a" }),
            json!({ "type": "texte", "texte": "a" }),
        ] {
            assert!(lire(geste.clone()).demande_la_main(), "{geste}");
        }
        for libre in [
            json!({ "type": "voir", "agent": "a" }),
            json!({ "type": "main", "prendre": true, "nom": "Ada" }),
            json!({ "type": "aller", "agent": "a", "adresse": "x.fr" }),
            json!({ "type": "autoriser", "domaines": ["x.fr"] }),
            json!({ "type": "fermer" }),
        ] {
            assert!(!lire(libre.clone()).demande_la_main(), "{libre}");
        }
    }
}
