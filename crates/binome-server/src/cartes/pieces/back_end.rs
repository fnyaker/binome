//! Les documents pour le back-end d'une carte : la socket `documents.sock` de sa
//! prise (`docs/back-end.md` § 2 et 5). Une connexion par échange : une ligne
//! JSON, puis des octets.

use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::Semaphore;
use tokio::task::{JoinHandle, JoinSet};

use super::SILENCE;
use crate::cartes::api::Refus;
use crate::cartes::prise::Prise;
use crate::room::Room;

const SOCKET: &str = "documents.sock";
/// Au plus autant d'échanges à la fois pour un conteneur ; les autres attendent.
const ECHANGES: usize = 16;
/// La ligne qui demande.
const MAX_LIGNE: u64 = 64 * 1024;
const MORCEAU: usize = 64 * 1024;

/// La socket ouverte ; la lâcher coupe tous ses échanges et l'efface.
#[allow(dead_code)] // tenue par le lancement du conteneur
pub(crate) struct Garde {
    tache: JoinHandle<()>,
    chemin: PathBuf,
}

impl Drop for Garde {
    fn drop(&mut self) {
        self.tache.abort();
        let _ = std::fs::remove_file(&self.chemin);
    }
}

/// Ce que demande une connexion.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
enum Demande {
    Deposer {
        #[serde(default)]
        nom: String,
        #[serde(default, rename = "type")]
        sorte: String,
        taille: u64,
    },
    Lire {
        document: String,
    },
}

/// Écoute dans la prise d'un back-end qui démarre, jusqu'à ce que la garde soit
/// lâchée. Il ne voit que les documents de son projet.
#[allow(dead_code)] // appelée par le lancement du conteneur
pub(crate) fn servir(prise: &Prise) -> io::Result<Garde> {
    let chemin = prise.dossier.join(SOCKET);
    let ecoute = UnixListener::bind(&chemin)?;
    // Le programme du conteneur peut avoir un autre compte ; le dossier, lui,
    // n'est monté que chez lui.
    std::fs::set_permissions(&chemin, std::fs::Permissions::from_mode(0o666))?;
    let tache = tokio::spawn(ecouter(ecoute, Arc::downgrade(&prise.room)));
    Ok(Garde { tache, chemin })
}

async fn ecouter(ecoute: UnixListener, room: Weak<Room>) {
    let places = Arc::new(Semaphore::new(ECHANGES));
    // Lâché avec la tâche : ses échanges s'arrêtent avec elle.
    let mut echanges = JoinSet::new();
    loop {
        let Ok(place) = Arc::clone(&places).acquire_owned().await else {
            return;
        };
        while echanges.try_join_next().is_some() {}
        let Ok((flux, _)) = ecoute.accept().await else {
            // Plus de descripteurs, le plus souvent : un instant, et on reprend.
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let Some(room) = room.upgrade() else {
            return;
        };
        echanges.spawn(async move {
            let _place = place;
            // Un conteneur parti au milieu n'a personne à prévenir.
            let _ = echanger(&room, flux).await;
        });
    }
}

async fn dire(flux: &mut BufReader<UnixStream>, v: &impl Serialize) -> io::Result<()> {
    let mut ligne = serde_json::to_vec(v)?;
    ligne.push(b'\n');
    a_temps(flux.write_all(&ligne)).await
}

async fn refuser(flux: &mut BufReader<UnixStream>, texte: &str) -> io::Result<()> {
    dire(flux, &json!({ "erreur": texte })).await
}

/// Une attente qui n'avance plus s'arrête.
async fn a_temps<T>(f: impl Future<Output = io::Result<T>>) -> io::Result<T> {
    tokio::time::timeout(SILENCE, f).await?
}

async fn echanger(room: &Room, flux: UnixStream) -> io::Result<()> {
    let mut flux = BufReader::new(flux);
    let mut ligne = Vec::new();
    a_temps((&mut flux).take(MAX_LIGNE).read_until(b'\n', &mut ligne)).await?;
    match serde_json::from_slice(&ligne) {
        Err(e) => refuser(&mut flux, &format!("Demande illisible : {e}.")).await,
        Ok(Demande::Lire { document }) => lire(room, flux, &document).await,
        Ok(Demande::Deposer { nom, sorte, taille }) => {
            deposer(room, flux, (&nom, &sorte), taille).await
        }
    }
}

async fn deposer(
    room: &Room,
    mut flux: BufReader<UnixStream>,
    quoi: (&str, &str),
    taille: u64,
) -> io::Result<()> {
    let mut octets = (&mut flux).take(taille);
    let recu = {
        let morceaux = futures_util::stream::unfold(&mut octets, |o| async move {
            let mut tampon = vec![0; MORCEAU];
            match o.read(&mut tampon).await {
                Ok(0) => None,
                Ok(n) => {
                    tampon.truncate(n);
                    Some((Ok(tampon), o))
                }
                Err(e) => Some((Err(e), o)),
            }
        });
        let mut morceaux = std::pin::pin!(morceaux);
        room.deposer_piece(quoi, Some(taille), &mut morceaux).await
    };
    match recu {
        Ok(reference) => dire(&mut flux, &reference).await,
        Err(Refus(_, texte)) => {
            // Il écrit encore : ce qui reste est lu sans être gardé, sinon il
            // verrait une connexion coupée au lieu du refus.
            let mut perdu = vec![0; MORCEAU];
            while a_temps(octets.read(&mut perdu)).await? > 0 {}
            refuser(&mut flux, &texte).await
        }
    }
}

async fn lire(room: &Room, mut flux: BufReader<UnixStream>, document: &str) -> io::Result<()> {
    let (f, taille) = match room.rangement().ouvrir(document) {
        Ok(o) => o,
        Err(Refus(_, texte)) => return refuser(&mut flux, &texte).await,
    };
    let dite = json!({ "document": document, "taille": taille });
    dire(&mut flux, &dite).await?;
    let mut f = tokio::fs::File::from_std(f);
    let mut tampon = vec![0; MORCEAU];
    loop {
        let n = f.read(&mut tampon).await?;
        if n == 0 {
            return Ok(());
        }
        a_temps(flux.write_all(&tampon[..n])).await?;
    }
}

#[cfg(test)]
mod tests;
