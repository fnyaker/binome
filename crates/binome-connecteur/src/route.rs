//! Le chemin jusqu'au serveur. Le connecteur ne demande qu'un tuyau d'octets :
//! il chiffre et reconnaît l'autre bout lui-même.
//!
//! [`RouteWeb`] passe par l'adresse ordinaire de Binome, dans une connexion
//! WebSocket : un seul port, et ce qui laisse passer une page web la laisse
//! passer aussi.

use std::io;

use bytes::Bytes;
use futures_util::future::BoxFuture;
use futures_util::{FutureExt, Sink, SinkExt, Stream, StreamExt, future};
use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio_tungstenite::client_async_with_config;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_util::io::{CopyToBytes, SinkWriter, StreamReader};

use crate::{Adresse, tls};

/// Où le serveur attend les machines.
pub const CHEMIN: &str = "/api/machines/lien";
/// Un message WebSocket ne porte qu'un enregistrement TLS, bien plus petit.
const MESSAGE_MAX: usize = 1024 * 1024;

/// Un tuyau d'octets dans les deux sens.
pub trait Prise: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Prise for T {}

/// Comment joindre le serveur.
pub trait Route: Send + Sync + 'static {
    fn joindre<'a>(&'a self, serveur: &'a Adresse) -> BoxFuture<'a, io::Result<Box<dyn Prise>>>;
}

/// Un tuyau d'octets fait de messages, pour les deux bouts d'un WebSocket.
pub fn depuis_messages<L, E>(lecture: L, ecriture: E) -> impl Prise
where
    L: Stream<Item = io::Result<Bytes>> + Send + Unpin,
    E: Sink<Bytes, Error = io::Error> + Send + Unpin,
{
    tokio::io::join(
        StreamReader::new(lecture),
        SinkWriter::new(CopyToBytes::new(ecriture)),
    )
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RouteWeb;

async fn websocket<S: Prise + 'static>(tuyau: S, a: &Adresse) -> io::Result<Box<dyn Prise>> {
    let schema = if a.https { "wss" } else { "ws" };
    let url = format!("{schema}://{}:{}{CHEMIN}", a.hote, a.port);
    let config = WebSocketConfig::default()
        .max_message_size(Some(MESSAGE_MAX))
        .max_frame_size(Some(MESSAGE_MAX));
    let (ws, _) = client_async_with_config(url, tuyau, Some(config))
        .await
        .map_err(io::Error::other)?;
    let (ecriture, lecture) = ws.split();
    let lecture = lecture.filter_map(|m| {
        future::ready(match m {
            Ok(Message::Binary(octets)) => Some(Ok(octets)),
            Ok(_) => None,
            Err(e) => Some(Err(io::Error::other(e))),
        })
    });
    let ecriture = ecriture
        .with(|octets| future::ok(Message::Binary(octets)))
        .sink_map_err(|e: tokio_tungstenite::tungstenite::Error| io::Error::other(e));
    Ok(Box::new(depuis_messages(lecture, ecriture)))
}

impl Route for RouteWeb {
    fn joindre<'a>(&'a self, a: &'a Adresse) -> BoxFuture<'a, io::Result<Box<dyn Prise>>> {
        async move {
            let tcp = TcpStream::connect((a.hote_nu(), a.port)).await?;
            // Les signes de vie et les petits messages partent sans attendre.
            tcp.set_nodelay(true)?;
            if !a.https {
                return websocket(tcp, a).await;
            }
            let nom = ServerName::try_from(a.hote_nu().to_owned()).map_err(io::Error::other)?;
            let dehors = tls::du_dehors().map_err(io::Error::other)?;
            websocket(dehors.connect(nom, tcp).await?, a).await
        }
        .boxed()
    }
}
