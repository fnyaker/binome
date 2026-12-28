//! Le côté page d'un tunnel : `GET …/tunnels?nom=…`, un WebSocket par tunnel
//! ouvert. Une trame binaire est un message. Une trame de texte est du JSON :
//!
//! - du moteur : `{"mode":"complet"}` d'abord, puis `{"ouvert":true}` quand
//!   quelqu'un est en face et `{"ouvert":false}` quand il n'y a plus personne ;
//! - dans les deux sens : `{"lus":n}`, n messages de plus sont lus. C'est ce qui
//!   retient l'émetteur : un navigateur prend tout ce qu'on lui envoie, même si
//!   la carte ne suit pas.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::Extension;
use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse, Response};
use binome_core::cartes::Mode;
use binome_hublot::trames::LONGUEUR_MAX;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{Notify, OwnedSemaphorePermit, mpsc};
use tokio::time::Instant;

use super::bouts::{Arrivee, Boite, PLACE, cout};
use super::{Cote, Inscription, Qui};
use crate::AppState;
use crate::acces::Associe;
use crate::bus::Refus as RefusDuBus;
use crate::cartes::api::{Refus, refus_du_bus, salle_et_carte};
use crate::security::refus_jeton;

/// Une page qui ne lit plus (onglet gelé, téléphone en veille) ne fait pas
/// attendre les autres plus longtemps ; elle se reliera à son réveil.
const PATIENCE: Duration = Duration::from_secs(15);
/// Un réseau lent n'est pas une page gelée : on compte ce débit, par seconde.
const DEBIT_MIN: usize = 32 * 1024;
/// Les messages directs en route vers une page, au plus. Un seul la laisserait
/// attendre un aller-retour entre deux.
const DIRECTS: usize = 2;
/// Ce qu'une page peut avoir envoyé sans que ce soit relayé. La nôtre s'arrête
/// bien avant ; une autre est coupée.
const RETARD_MAX: usize = LONGUEUR_MAX + 2 * PLACE;

#[derive(Deserialize)]
pub(crate) struct Demande {
    #[serde(default)]
    nom: String,
}

pub(crate) async fn ouvrir(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    appareil: Option<Extension<Associe>>,
    Query(q): Query<Demande>,
    ws: WebSocketUpgrade,
) -> Result<Response, Refus> {
    let (room, c) = salle_et_carte(&s, &projet, &carte)?;
    let Some(tunnel) = c.manifeste.tunnel(&q.nom) else {
        let refus = RefusDuBus::Interdit(format!(
            "La carte n'a pas de tunnel « {} » : ajoute-le à manifeste.tunnels.",
            q.nom
        ));
        return Err(refus_du_bus(&room, &carte, &c, refus));
    };
    let Some(coupee) = s.acces().coupure(appareil.map(|Extension(a)| a)) else {
        return Ok(refus_jeton().into_response());
    };
    let qui = Qui::new(&c, tunnel, Cote::Page);
    Ok(ws
        .max_message_size(LONGUEUR_MAX)
        .max_frame_size(LONGUEUR_MAX)
        .on_upgrade(move |socket| async move {
            // Une page reliée se sert de son back-end. S'il ne peut pas partir,
            // son état le dit déjà.
            let _usage = room.reveiller_backend(&qui.carte);
            let mode = qui.mode;
            if let Some((bout, boite)) = room.ouvrir_bout(qui) {
                tokio::select! {
                    () = coupee => {}
                    () = suivre(socket, bout, boite, mode) => {}
                }
            }
        }))
}

/// Un message envoyé que la page n'a pas encore lu.
struct EnRoute {
    octets: usize,
    direct: bool,
    /// Sa place dans la boîte, rendue quand il est lu.
    _place: Option<OwnedSemaphorePermit>,
}

/// Ce qui est en route vers une page.
struct Route {
    messages: Mutex<(VecDeque<EnRoute>, Instant)>,
    avance: Notify,
}

impl Route {
    fn new() -> Route {
        Route {
            messages: Mutex::new((VecDeque::new(), Instant::now())),
            avance: Notify::new(),
        }
    }

    fn part(&self, octets: usize, place: Option<OwnedSemaphorePermit>) {
        let mut m = self.messages.lock().unwrap();
        if m.0.is_empty() {
            m.1 = Instant::now();
        }
        m.0.push_back(EnRoute {
            octets,
            direct: place.is_none(),
            _place: place,
        });
    }

    fn lus(&self, n: usize) {
        let mut m = self.messages.lock().unwrap();
        let n = n.min(m.0.len());
        m.0.drain(..n);
        m.1 = Instant::now();
        self.avance.notify_one();
    }

    /// Attend qu'un message direct puisse partir.
    async fn place_directe(&self) {
        while self
            .messages
            .lock()
            .unwrap()
            .0
            .iter()
            .filter(|m| m.direct)
            .count()
            >= DIRECTS
        {
            self.avance.notified().await;
        }
    }

    /// La page ne lit plus depuis trop longtemps.
    fn bloquee(&self) -> bool {
        let m = self.messages.lock().unwrap();
        let octets: usize = m.0.iter().map(|m| m.octets).sum();
        let delai = PATIENCE + Duration::from_secs((octets / DEBIT_MIN) as u64);
        !m.0.is_empty() && m.1.elapsed() > delai
    }
}

/// Relie une page jusqu'à ce qu'un des deux s'en aille. Lire la page n'attend
/// jamais rien : elle y dit aussi ce qu'elle a lu, ce que l'envoi attend.
async fn suivre(socket: WebSocket, bout: Inscription, boite: Boite, mode: Mode) {
    let (ecriture, lecture) = socket.split();
    let route = Route::new();
    let retard = AtomicUsize::new(0);
    let (a_relayer, relayes) = mpsc::unbounded_channel();
    let (accuser, accuses) = mpsc::unbounded_channel();
    tokio::select! {
        () = lire(lecture, &route, &retard, a_relayer) => {}
        () = relayer(relayes, &bout, &retard, accuser) => {}
        _ = ecrire(ecriture, boite, mode, &route, accuses) => {}
        () = surveiller(&route) => {}
    }
}

async fn lire(
    mut lecture: SplitStream<WebSocket>,
    route: &Route,
    retard: &AtomicUsize,
    a_relayer: mpsc::UnboundedSender<Bytes>,
) {
    while let Some(Ok(m)) = lecture.next().await {
        match m {
            Message::Binary(b) => {
                let avant = retard.fetch_add(cout(&b).max(b.len()), Ordering::AcqRel);
                if avant > RETARD_MAX || a_relayer.send(b).is_err() {
                    return;
                }
            }
            Message::Text(t) => {
                let lus = serde_json::from_str::<Value>(&t).ok();
                if let Some(n) = lus.and_then(|v| v["lus"].as_u64()) {
                    route.lus(n as usize);
                }
            }
            _ => {}
        }
    }
}

async fn relayer(
    mut relayes: mpsc::UnboundedReceiver<Bytes>,
    bout: &Inscription,
    retard: &AtomicUsize,
    accuser: mpsc::UnboundedSender<()>,
) {
    while let Some(m) = relayes.recv().await {
        let n = cout(&m).max(m.len());
        if !bout.diffuser(m).await {
            return;
        }
        retard.fetch_sub(n, Ordering::AcqRel);
        let _ = accuser.send(());
    }
}

async fn ecrire(
    mut page: SplitSink<WebSocket, Message>,
    mut boite: Boite,
    mode: Mode,
    route: &Route,
    mut accuses: mpsc::UnboundedReceiver<()>,
) -> Result<(), axum::Error> {
    let texte = |v: Value| Message::Text(v.to_string().into());
    page.send(texte(json!({ "mode": mode.nom() }))).await?;
    loop {
        tokio::select! {
            Some(()) = accuses.recv() => {
                let mut n = 1;
                while accuses.try_recv().is_ok() {
                    n += 1;
                }
                page.send(texte(json!({ "lus": n }))).await?;
            }
            a = boite.suivante() => match a {
                None => return Ok(()),
                Some(Arrivee::Ouvert(o)) => page.send(texte(json!({ "ouvert": o }))).await?,
                Some(Arrivee::Message(m, place)) => {
                    route.part(m.len(), Some(place));
                    page.send(Message::Binary(m)).await?;
                }
                Some(Arrivee::Direct) => {
                    route.place_directe().await;
                    if let Some(m) = boite.dernier() {
                        route.part(m.len(), None);
                        page.send(Message::Binary(m)).await?;
                    }
                }
            },
        }
    }
}

/// Finit quand la page ne lit plus.
async fn surveiller(route: &Route) {
    while !route.bloquee() {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_page_that_stops_reading_is_let_go() {
        let r = Route::new();
        let passer = |s: u64| tokio::time::advance(Duration::from_secs(s));
        passer(1000).await;
        assert!(!r.bloquee(), "rien n'est en route");
        r.part(10, None);
        passer(15).await;
        assert!(!r.bloquee());
        passer(1).await;
        assert!(r.bloquee());
        // Lire remet la patience à neuf, une page honnête ou pas.
        r.part(DEBIT_MIN * 10, None);
        r.lus(1);
        passer(25).await;
        assert!(!r.bloquee(), "dix secondes de plus pour les octets");
        // Un départ de plus ne prolonge pas l'attente.
        r.part(1, None);
        passer(1).await;
        assert!(r.bloquee());
        r.lus(50);
        assert!(!r.bloquee());
        // Une page bloquée est quittée d'elle-même.
        r.part(1, None);
        let debut = Instant::now();
        surveiller(&r).await;
        assert_eq!(debut.elapsed().as_secs(), 16);
    }
}
