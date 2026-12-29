//! Les sockets d'un conteneur du PC : chaque connexion y ouvre un flux vers la
//! socket du même nom, au serveur.

use std::io;
use std::sync::Arc;

use binome_connecteur::{Entete, Lien};
use binome_langue::tr;
use binome_maitre::nom_valable;
use serde_json::json;
use tempfile::TempDir;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::SOCKET;

/// Connexions ouvertes à la fois par un conteneur ; les suivantes attendent. Un
/// lien n'a que 200 flux pour toutes.
const CONNEXIONS: usize = 64;

/// Tout se ferme quand elles disparaissent.
pub(crate) struct Prises {
    pub dossier: TempDir,
    _ecoutes: JoinSet<()>,
    _connexions: DropGuard,
}

impl Prises {
    pub fn ouvrir(
        dossier: TempDir,
        lien: &Lien,
        projet: &str,
        conteneur: &str,
        noms: &[String],
    ) -> io::Result<Self> {
        let mut ecoutes = JoinSet::new();
        let fin = CancellationToken::new();
        let places = Arc::new(Semaphore::new(CONNEXIONS));
        for nom in noms {
            if !nom_valable(nom) {
                let dit = tr!("« {nom} » n'est pas un nom de socket");
                return Err(io::Error::new(io::ErrorKind::InvalidInput, dit));
            }
            let ecoute = UnixListener::bind(dossier.path().join(nom))?;
            let (lien, places, fin) = (lien.clone(), places.clone(), fin.clone());
            let details = json!({ "projet": projet, "conteneur": conteneur, "socket": nom });
            ecoutes.spawn(async move {
                loop {
                    let place = places.clone().acquire_owned().await;
                    let Ok((ici, _)) = ecoute.accept().await else {
                        return;
                    };
                    let (lien, details, fin) = (lien.clone(), details.clone(), fin.clone());
                    tokio::spawn(async move {
                        let _place = place;
                        fin.run_until_cancelled(relayer(ici, lien, details)).await;
                    });
                }
            });
        }
        Ok(Prises {
            dossier,
            _ecoutes: ecoutes,
            _connexions: fin.drop_guard(),
        })
    }
}

async fn relayer(mut ici: UnixStream, lien: Lien, details: serde_json::Value) {
    let genre = SOCKET.to_string();
    match lien.ouvrir(Entete { genre, details }).await {
        Ok(mut la_bas) => {
            let _ = tokio::io::copy_bidirectional(&mut ici, &mut la_bas).await;
        }
        Err(e) => tracing::warn!("socket d'un conteneur non reliée : {e}"),
    }
}
