//! La commande que Binome lance au serveur à la place du conteneur : elle
//! relaie son entrée, sa sortie et son code de fin.

use std::io;
use std::path::Path;

use binome_langue::tr;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::sync::Semaphore;

use crate::trame::{FENETRE, LOT, Secrets, Trame};

/// Le code rendu quand le conteneur n'a pas tourné jusqu'au bout. C'est celui
/// des moteurs de conteneurs pour leurs propres échecs.
pub const ECHEC: i32 = 125;

/// Relaie jusqu'à la fin du conteneur ; rend le code à donner. Le lancer, c'est
/// lancer le conteneur ; le tuer l'arrête.
pub async fn passer(
    socket: &Path,
    secrets: Secrets,
    entree: impl AsyncRead + Unpin,
    mut sortie: impl AsyncWrite + Unpin,
    mut erreurs: impl AsyncWrite + Unpin,
) -> i32 {
    let fin = relayer(socket, secrets, entree, &mut sortie, &mut erreurs).await;
    let (code, raison) = match fin {
        Ok(Ok(code)) => return code,
        Ok(Err(refus)) => (ECHEC, refus),
        Err(_) => (ECHEC, tr!("La liaison avec le PC a été coupée.").into()),
    };
    let _ = erreurs.write_all(format!("{raison}\n").as_bytes()).await;
    let _ = erreurs.flush().await;
    code
}

/// Arrête le conteneur lancé par [`passer`]. Il est peut-être déjà fini.
pub async fn arreter(socket: &Path) {
    if let Ok(mut s) = UnixStream::connect(socket).await {
        let _ = Trame::Arret.ecrire(&mut s).await;
        // La fin de la socket dit que c'est pris en compte.
        let _ = s.read(&mut [0]).await;
    }
}

async fn relayer(
    socket: &Path,
    secrets: Secrets,
    entree: impl AsyncRead + Unpin,
    sortie: &mut (impl AsyncWrite + Unpin),
    erreurs: &mut (impl AsyncWrite + Unpin),
) -> io::Result<Result<i32, String>> {
    let (mut lecture, mut ecriture) = UnixStream::connect(socket).await?.into_split();
    Trame::Secrets(secrets).ecrire(&mut ecriture).await?;
    let place = Semaphore::new(FENETRE);
    let nourrir = async {
        nourrir(entree, &mut ecriture, &place).await?;
        // La socket reste ouverte : la fermer arrêterait le conteneur.
        std::future::pending::<io::Result<Result<i32, String>>>().await
    };
    let suivre = async {
        loop {
            match Trame::lire(&mut lecture).await? {
                Some(Trame::Place(n)) => place.add_permits(n as usize),
                Some(Trame::Sortie(o)) => {
                    sortie.write_all(&o).await?;
                    sortie.flush().await?;
                }
                Some(Trame::Erreurs(o)) => {
                    erreurs.write_all(&o).await?;
                    erreurs.flush().await?;
                }
                Some(Trame::Etape(t)) => {
                    erreurs.write_all(format!("{t}\n").as_bytes()).await?;
                    erreurs.flush().await?;
                }
                Some(Trame::Fin(code)) => return Ok(Ok(code)),
                Some(Trame::Refus(raison)) => return Ok(Err(raison)),
                _ => return Err(io::ErrorKind::UnexpectedEof.into()),
            }
        }
    };
    tokio::select! {
        fin = suivre => fin,
        fin = nourrir => fin,
    }
}

/// Envoie l'entrée, jamais plus que ce que l'autre bout peut garder.
async fn nourrir(
    mut entree: impl AsyncRead + Unpin,
    vers: &mut (impl AsyncWrite + Unpin),
    place: &Semaphore,
) -> io::Result<()> {
    let mut lot = vec![0; LOT];
    loop {
        // Une entrée illisible est une entrée finie.
        let n = entree.read(&mut lot).await.unwrap_or(0);
        if n == 0 {
            return Trame::FinEntree.ecrire(vers).await;
        }
        let permis = place.acquire_many(n as u32).await;
        permis.expect("jamais fermé").forget();
        Trame::Entree(lot[..n].to_vec()).ecrire(vers).await?;
    }
}
