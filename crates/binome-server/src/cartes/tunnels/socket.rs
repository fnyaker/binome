//! Le côté back-end d'un tunnel : une socket Unix que le moteur écoute dans le
//! dossier de la prise, et où le conteneur se connecte.

use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use binome_core::cartes;
use binome_hublot::trames::{Decoupeur, encadrer};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{UnixListener, UnixStream};
use tokio::task::JoinHandle;

use super::bouts::{Arrivee, Boite};
use super::{Cote, Inscription, Qui};
use crate::cartes::prise::Prise;
use crate::cartes::{Erreur, api};
use crate::room::Room;

/// Une lecture de la socket, au plus.
const LECTURE: usize = 64 * 1024;
/// Après une connexion ratée, pour ne pas tourner en rond.
const REPRISE: Duration = Duration::from_millis(100);

/// Les sockets des tunnels d'un back-end ; lâchée, elle les ferme.
#[allow(dead_code)] // gardée par le lancement du conteneur
pub(crate) struct Garde {
    ecoutes: Vec<(PathBuf, JoinHandle<()>)>,
}

impl Drop for Garde {
    fn drop(&mut self) {
        for (socket, ecoute) in &self.ecoutes {
            ecoute.abort();
            let _ = std::fs::remove_file(socket);
        }
    }
}

/// Écoute les tunnels du manifeste dans le dossier de la prise. À appeler avant
/// de lancer le conteneur, dans le moteur asynchrone.
#[allow(dead_code)] // appelée par le lancement du conteneur
pub(crate) fn servir(prise: &Prise) -> io::Result<Garde> {
    let mut garde = Garde {
        ecoutes: Vec::new(),
    };
    for tunnel in &prise.manifeste.tunnels {
        let socket = prise.dossier.join(tunnel.socket());
        let ecoute = UnixListener::bind(&socket)?;
        let (room, carte, nom) = (prise.room.clone(), prise.carte.clone(), tunnel.nom.clone());
        let tache = tokio::spawn(accueillir(ecoute, room, carte, nom));
        garde.ecoutes.push((socket.clone(), tache));
        // Le programme du conteneur n'a pas l'utilisateur du moteur. Le dossier
        // qui contient celui de la prise, lui, n'est ouvert qu'au moteur.
        std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o666))?;
    }
    Ok(garde)
}

/// Une connexion à la fois : celles qui arrivent pendant ce temps sont fermées.
async fn accueillir(ecoute: UnixListener, room: Arc<Room>, carte: String, nom: String) {
    loop {
        let Ok((flux, _)) = ecoute.accept().await else {
            tokio::time::sleep(REPRISE).await;
            continue;
        };
        tokio::select! {
            () = suivre(flux, &room, &carte, &nom) => {}
            () = refuser(&ecoute) => {}
        }
    }
}

async fn refuser(ecoute: &UnixListener) {
    loop {
        if ecoute.accept().await.is_err() {
            tokio::time::sleep(REPRISE).await;
        }
    }
}

/// Relie une connexion tant que la carte déclare ce tunnel : son manifeste a pu
/// changer depuis le lancement du conteneur.
async fn suivre(flux: UnixStream, room: &Arc<Room>, carte: &str, nom: &str) {
    let Ok(c) = room.read(|doc| cartes::lire(doc, carte)) else {
        return;
    };
    let qui = c
        .manifeste
        .tunnel(nom)
        .map(|t| Qui::new(&c, t, Cote::BackEnd));
    let Some((bout, boite)) = qui.and_then(|q| room.ouvrir_bout(q)) else {
        return;
    };
    let (lecture, ecriture) = flux.into_split();
    let faute = tokio::select! {
        r = lire(lecture, &bout) => r.err(),
        _ = ecrire(ecriture, boite) => None,
    };
    if let Some(faute) = faute {
        let message = format!("Le tunnel « {nom} » s'est fermé, son back-end a envoyé un {faute}.");
        let erreur = Erreur::nouvelle(&message, Some("bus"), None, None, None);
        api::signaler(room, carte, &c, erreur);
    }
}

/// Lit jusqu'à la fin de la connexion ; l'erreur dit la faute du back-end.
async fn lire(mut lecture: OwnedReadHalf, bout: &Inscription) -> Result<(), String> {
    let mut messages = Decoupeur::new();
    let mut tampon = vec![0; LECTURE];
    loop {
        let n = lecture.read(&mut tampon).await.unwrap_or(0);
        if n == 0 {
            return Ok(());
        }
        messages.ajouter(&tampon[..n]);
        while let Some(m) = messages.suivant()? {
            if !bout.diffuser(m.into()).await {
                return Ok(());
            }
        }
    }
}

async fn ecrire(mut ecriture: OwnedWriteHalf, mut boite: Boite) -> io::Result<()> {
    while let Some(a) = boite.suivante().await {
        match a {
            // La connexion est le tunnel : rien d'autre ne s'y dit.
            Arrivee::Ouvert(_) => {}
            Arrivee::Message(m, _place) => ecriture.write_all(&encadrer(&m)).await?,
            Arrivee::Direct => {
                if let Some(m) = boite.dernier() {
                    ecriture.write_all(&encadrer(&m)).await?;
                }
            }
        }
    }
    Ok(())
}
