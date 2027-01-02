//! Connexion WebSocket d'un client à un projet.

use binome_langue::tr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Extension, Path, Query, State};
use axum::response::Response;
use binome_core::Actor;
use binome_core::protocol::{ClientMsg, Frame, Peer, ServerMsg, StopScope};
use futures_util::stream::SplitSink;
use futures_util::{SinkExt, StreamExt};
use tokio::sync::broadcast::error::RecvError;

use crate::acces::Associe;
use crate::chat::Facon;
use crate::recettes::avis::Reponse;
use crate::room::{ConnId, Outgoing, Room};
use crate::security::refus_jeton;
use crate::{ApiError, AppState};

static NEXT_CONN: AtomicU64 = AtomicU64::new(1);

#[derive(serde::Deserialize)]
pub struct Demande {
    /// Le billet d'un essai de carte (voir `navigateur::essai`).
    essai: Option<String>,
}

pub async fn upgrade(
    State(state): State<AppState>,
    Path(id): Path<String>,
    appareil: Option<Extension<Associe>>,
    Query(q): Query<Demande>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let room = state.room(&id)?;
    let Some(coupee) = state.acces().coupure(appareil.map(|Extension(a)| a)) else {
        return Ok(refus_jeton());
    };
    // La page où un agent essaie une carte agit en son nom.
    let essayeur = match q.essai {
        Some(billet) => match room.essais.agent(&billet) {
            Some(agent) => Some(agent),
            None => return Ok(refus_jeton()),
        },
        None => None,
    };
    Ok(ws
        .max_message_size(64 * 1024 * 1024)
        .on_upgrade(move |socket| async move {
            if let Err(e) = session(socket, room, state, essayeur, coupee).await {
                tracing::debug!("connexion fermée : {e:#}");
            }
        }))
}

async fn session(
    socket: WebSocket,
    room: Arc<Room>,
    state: AppState,
    essayeur: Option<Actor>,
    coupee: impl Future<Output = ()>,
) -> anyhow::Result<()> {
    tokio::pin!(coupee);
    let (mut tx, mut rx) = socket.split();

    // 1. Le client se présente.
    let hello = tokio::select! {
        () = &mut coupee => return Ok(()),
        m = tokio::time::timeout(Duration::from_secs(10), rx.next()) => m,
    };
    let mut actor = match hello {
        Ok(Some(Ok(Message::Text(t)))) => match serde_json::from_str::<ClientMsg>(&t)? {
            ClientMsg::Hello { actor } => essayeur.clone().unwrap_or_else(|| sanitize(actor)),
            _ => anyhow::bail!("{}", tr!("le premier message doit être hello")),
        },
        _ => anyhow::bail!("{}", tr!("pas de hello")),
    };
    let conn: ConnId = NEXT_CONN.fetch_add(1, Ordering::Relaxed);

    // 2. On s'abonne avant d'envoyer l'instantané : aucun changement ne peut
    //    se perdre entre les deux (Loro ignore les doublons). L'historique de
    //    la conversation est pris au même instant que l'abonnement, car ses
    //    morceaux, eux, ne supportent pas les doublons.
    room.chat().ensure_masque().await;
    let (mut events, history) = room.chat().subscribe();
    send_json(
        &mut tx,
        &ServerMsg::Welcome {
            peers: room.peers(),
            read_only: room.lecture_seule(),
        },
    )
    .await?;
    send_json(&mut tx, &history).await?;
    send_json(&mut tx, &room.pending_msg()).await?;
    if let Some(captures) = room.captures_msg() {
        send_json(&mut tx, &captures).await?;
    }
    if let Some(recettes) = room.recettes_msg() {
        send_json(&mut tx, &recettes).await?;
    }
    if let Some(montrees) = room.montrees_msg() {
        send_json(&mut tx, &montrees).await?;
    }
    if let Some(flux) = room.flux_msg() {
        send_json(&mut tx, &flux).await?;
    }
    tx.send(Message::Binary(
        Frame::Snapshot(room.snapshot()?).encode().into(),
    ))
    .await?;
    // Une page d'essai n'est pas quelqu'un de plus devant le canevas.
    let _tenu = essayeur.is_none().then(|| room.methodes.ouvrir(&room));
    if essayeur.is_none() {
        room.set_peer(
            conn,
            Peer {
                actor: actor.clone(),
                state: serde_json::Value::Null,
            },
        );
    }
    tracing::info!(projet = %room.id, acteur = %actor.name, "connexion");

    // 3. Boucle : messages du client d'un côté, diffusion de la salle de l'autre.
    //    La page fermée ne reçoit plus rien, mais ce qu'elle a envoyé avant de
    //    partir reste à lire : s'arrêter au premier envoi refusé le perdrait.
    let mut partie = false;
    let result = async {
        loop {
            tokio::select! {
                () = &mut coupee => break,
                incoming = rx.next() => {
                    let Some(msg) = incoming else { break };
                    match msg? {
                        Message::Binary(b) => match Frame::decode(&b)? {
                            Frame::Update(u) => {
                                room.apply_remote(conn, &actor, &u)?;
                                partie = partie || send_json(&mut tx, &ServerMsg::Recu).await.is_err();
                            }
                            Frame::Snapshot(_) => anyhow::bail!("{}", tr!("un client n'envoie pas d'instantané")),
                        },
                        Message::Text(t) => match serde_json::from_str::<ClientMsg>(&t)? {
                            ClientMsg::Presence { state } => {
                                room.set_peer(conn, Peer { actor: actor.clone(), state });
                            }
                            // Elle change de nom sans se reconnecter.
                            ClientMsg::Hello { actor: a } if essayeur.is_none() => {
                                actor.name = sanitize(a).name;
                                room.renommer(conn, &actor.name);
                            }
                            ClientMsg::Hello { .. } => {}
                            ClientMsg::Say { channel, text, context, images, now, plan } => {
                                if !room.commande_flux(&actor, &channel, &text) {
                                    let facon = Facon { presse: now, plan };
                                    room.chat().say_avec(&actor, &channel, &text, context, images, facon);
                                }
                            }
                            ClientMsg::Fork { message } => {
                                if let Err(e) = room.chat().repartir_du_message(&actor, &message) {
                                    tracing::debug!("reprise impossible : {e}");
                                }
                            }
                            ClientMsg::OpenChannel { name, members, settings } => {
                                room.chat().open_channel(&actor, name.as_deref(), &members, settings);
                            }
                            ClientMsg::CloseChannel { channel, closed } => {
                                room.chat().close_channel(&channel, closed);
                            }
                            ClientMsg::Stop { agent_id, thread } => {
                                room.arreter_les_relectures(agent_id.as_deref());
                                room.chat().stop(agent_id.as_deref(), thread.as_deref()).await;
                            }
                            ClientMsg::Permit { request_id, option_id } => {
                                room.chat().permit(&actor.name, &request_id, option_id);
                            }
                            ClientMsg::Notify { agent_id, all } => {
                                room.notify(&actor, agent_id.as_deref(), all);
                            }
                            ClientMsg::Avis { recette, choix, texte, images, variante, bug } => {
                                room.donner_avis(&actor, &recette, Reponse { choix, variante: variante.as_deref(), bug }, &texte, images).await;
                            }
                            ClientMsg::EmergencyStop { scope } => {
                                let project = match scope {
                                    StopScope::Project => Some(room.id.as_str()),
                                    StopScope::App => None,
                                };
                                state.emergency_stop(project).await;
                            }
                        },
                        Message::Close(_) => break,
                        _ => {}
                    }
                }
                event = events.recv(), if !partie => {
                    match diffuser(&mut tx, &room, conn, event).await {
                        Ok(true) => {}
                        Ok(false) => break,
                        Err(e) if e.is::<axum::Error>() => partie = true,
                        Err(e) => return Err(e),
                    }
                }
            }
        }
        anyhow::Ok(())
    }
    .await;

    room.remove_peer(conn);
    tracing::info!(projet = %room.id, acteur = %actor.name, "déconnexion");
    result
}

/// Dit à la page ce qui vient d'arriver dans la salle ; `false` : c'est fini.
async fn diffuser(
    tx: &mut SplitSink<WebSocket, Message>,
    room: &Room,
    conn: ConnId,
    event: Result<Outgoing, RecvError>,
) -> anyhow::Result<bool> {
    match event {
        Ok(out) if out.from != conn => {
            let fin = matches!(out.msg, Message::Close(_));
            tx.send(out.msg).await?;
            return Ok(!fin);
        }
        Ok(_) => {}
        // Le client a pris du retard : on lui renvoie l'état complet.
        Err(RecvError::Lagged(_)) => {
            tx.send(Message::Binary(
                Frame::Snapshot(room.snapshot()?).encode().into(),
            ))
            .await?;
            send_json(tx, &room.chat().history()).await?;
            if let Some(captures) = room.captures_msg() {
                send_json(tx, &captures).await?;
            }
            if let Some(recettes) = room.recettes_msg() {
                send_json(tx, &recettes).await?;
            }
            if let Some(montrees) = room.montrees_msg() {
                send_json(tx, &montrees).await?;
            }
            if let Some(flux) = room.flux_msg() {
                send_json(tx, &flux).await?;
            }
        }
        Err(RecvError::Closed) => return Ok(false),
    }
    Ok(true)
}

/// Un navigateur ne peut pas se déclarer agent ou système.
pub(crate) use crate::acteur::assainir as sanitize;

async fn send_json<S>(tx: &mut S, msg: &ServerMsg) -> anyhow::Result<()>
where
    S: SinkExt<Message> + Unpin,
    S::Error: std::error::Error + Send + Sync + 'static,
{
    tx.send(Message::Text(serde_json::to_string(msg)?.into()))
        .await?;
    Ok(())
}
