//! D'un flux asynchrone à un travail bloquant.

use tokio::io::{AsyncRead, AsyncWrite, ReadHalf, WriteHalf, copy_bidirectional};
use tokio_util::io::SyncIoBridge;

use crate::Erreur;

const TAMPON: usize = 64 << 10;

type Lire = SyncIoBridge<ReadHalf<tokio::io::DuplexStream>>;
type Ecrire = SyncIoBridge<WriteHalf<tokio::io::DuplexStream>>;

/// Mène un échange bloquant sur ce flux, puis ferme son écriture. Abandonner
/// l'appel coupe la liaison, et l'échange s'arrête avec elle.
pub async fn sur_un_flux<T: Send + 'static>(
    mut flux: impl AsyncRead + AsyncWrite + Unpin,
    travail: impl FnOnce(&mut Lire, &mut Ecrire) -> Result<T, Erreur> + Send + 'static,
) -> Result<T, Erreur> {
    let (mut dehors, dedans) = tokio::io::duplex(TAMPON);
    let (lire, ecrire) = tokio::io::split(dedans);
    let ici = tokio::runtime::Handle::current();
    let travail = tokio::task::spawn_blocking(move || {
        let mut lire = SyncIoBridge::new_with_handle(lire, ici.clone());
        let mut ecrire = SyncIoBridge::new_with_handle(ecrire, ici);
        travail(&mut lire, &mut ecrire)
    });
    // Le travail fini lâche son bout : la copie s'arrête après le dernier
    // octet.
    let copie = copy_bidirectional(&mut flux, &mut dehors).await;
    drop(dehors);
    let fait = travail
        .await
        .map_err(|e| Erreur::Flux(std::io::Error::other(e)))?;
    match (fait, copie) {
        (Err(Erreur::Flux(_)), Err(e)) => Err(e.into()),
        (fait, _) => fait,
    }
}
