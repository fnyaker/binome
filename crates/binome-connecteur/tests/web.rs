//! Le vrai chemin : un serveur axum, en HTTP puis derrière un HTTPS au
//! certificat fait maison.

mod commun;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::extract::ws::{Message, WebSocketUpgrade};
use axum::routing::any;
use binome_connecteur::*;
use commun::*;
use futures_util::{SinkExt, StreamExt, future};
use serde_json::json;
use tokio::net::{TcpListener, TcpStream};

/// Ce que fera le serveur de Binome.
async fn servir(accueil: Arc<Accueil>) -> SocketAddr {
    let route = any(async move |ws: WebSocketUpgrade| {
        ws.on_upgrade(async move |ws| {
            let (ecriture, lecture) = ws.split();
            let lecture = lecture.filter_map(|m| {
                future::ready(match m {
                    Ok(Message::Binary(o)) => Some(Ok(o)),
                    Ok(_) => None,
                    Err(e) => Some(Err(std::io::Error::other(e))),
                })
            });
            let ecriture = ecriture
                .with(|o| future::ok::<_, axum::Error>(Message::Binary(o)))
                .sink_map_err(std::io::Error::other);
            let _ = accueil.recevoir(depuis_messages(lecture, ecriture)).await;
        })
    });
    let ecoute = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ici = ecoute.local_addr().unwrap();
    let app = Router::new().route(CHEMIN, route);
    tokio::spawn(async move { axum::serve(ecoute, app).await });
    ici
}

/// Un relais HTTPS devant lui, comme en mode certificat.
async fn relais_https(vers: SocketAddr) -> SocketAddr {
    let cle = rcgen::generate_simple_self_signed(["localhost".into()]).unwrap();
    let fournisseur = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(fournisseur)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![cle.cert.der().clone()],
            rustls::pki_types::PrivateKeyDer::Pkcs8(cle.key_pair.serialize_der().into()),
        )
        .unwrap();
    let tls = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let ecoute = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ici = ecoute.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((s, _)) = ecoute.accept().await {
            let tls = tls.clone();
            tokio::spawn(async move {
                let mut dedans = tls.accept(s).await.unwrap();
                let mut dehors = TcpStream::connect(vers).await.unwrap();
                let _ = tokio::io::copy_bidirectional(&mut dedans, &mut dehors).await;
            });
        }
    });
    ici
}

#[tokio::test]
async fn par_le_web() {
    let m = Monde::nouveau(Permis::pour([FICHIER]));
    let http = servir(m.accueil.clone()).await;
    let https = relais_https(http).await;
    let reception = Reception::nouvelle(m.dossier.path().join("recus"), u64::MAX).unwrap();
    for (i, adresse) in [
        format!("http://127.0.0.1:{}", http.port()),
        format!("https://localhost:{}", https.port()),
    ]
    .into_iter()
    .enumerate()
    {
        let invitation = m
            .accueil
            .inviter(adresse.parse().unwrap(), DIX_MINUTES)
            .unwrap();
        let chemin = m.dossier.path().join(format!("pc{i}"));
        Inscription::nouvelle(invitation, "PC")
            .unwrap()
            .garder(&chemin)
            .unwrap();
        let c = Connecteur::lancer(
            chemin,
            RouteWeb,
            MOYENS,
            Permis::pour(["a"]),
            Delais::default(),
        )
        .unwrap();
        let pc = c.relie().await.expect(&adresse);
        let serveur = m.accueil.attendre(&m.accueil.machines()[i].id).await;
        assert!(serveur.ouvrir(entete("a")).await.is_ok());

        let source = m.dossier.path().join("source");
        std::fs::write(&source, contenu((3 << 20) + i)).unwrap();
        let a = Annonce::du_fichier(&source, "s", json!(null))
            .await
            .unwrap();
        let (parti, recu) = tokio::join!(envoyer(&pc, &source, &a), async {
            reception.recevoir(serveur.accepter().await.unwrap()).await
        });
        parti.unwrap();
        assert!(std::fs::read(recu.unwrap().chemin).unwrap() == contenu((3 << 20) + i));

        c.arreter().await;
        assert_eq!(serveur.fin().await, Fin::Adieu(Adieu::Arret));
    }
}

#[tokio::test]
async fn personne_au_bout_du_fil() {
    let ecoute = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = ecoute.local_addr().unwrap().port();
    drop(ecoute);
    for schema in ["http", "https"] {
        let a: Adresse = format!("{schema}://127.0.0.1:{port}").parse().unwrap();
        assert!(RouteWeb.joindre(&a).await.is_err());
    }
    // Un serveur web qui n'est pas Binome.
    let ecoute = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = ecoute.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(ecoute, Router::new()).await });
    let a: Adresse = format!("http://127.0.0.1:{port}").parse().unwrap();
    assert!(RouteWeb.joindre(&a).await.is_err());
}
