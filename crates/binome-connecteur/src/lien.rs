//! Une connexion établie entre une machine et le serveur, avec ses flux.
//!
//! Un flux de contrôle, ouvert par la machine, porte les signes de vie, les
//! changements de permis et l'adieu. yamux porte les autres, chacun avec sa
//! fenêtre : un flux que personne ne lit ne bloque pas les autres.

use std::future::{Future, pending, poll_fn};
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::sync::{Semaphore, mpsc, oneshot, watch};
use tokio::time::{Instant, interval, sleep, sleep_until, timeout};
use tokio_util::compat::{FuturesAsyncReadCompatExt, TokioAsyncReadCompatExt};
use tokio_util::io::InspectReader;
use tokio_util::sync::CancellationToken;
use yamux::{Connection, Mode};

use crate::flux::{Brut, Coupure};
use crate::permis::Porte;
use crate::{Delais, Erreur, Flux, Permis, RefusFlux, Result, message};

/// Autant de flux ouverts d'ici à la fois ; au-delà, [`Lien::ouvrir`] attend.
/// yamux coupe la connexion à 512, les deux sens ensemble.
const FLUX_MAX: usize = 200;
/// La mémoire que l'autre bout peut faire occuper, tous flux ensemble.
const FENETRE_MAX: usize = 256 * 1024 * 1024;
/// Le temps laissé à un adieu pour partir.
const GRACE: Duration = Duration::from_secs(2);

/// Ce que demande celui qui ouvre un flux.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entete {
    /// Ce que [`Permis::genres`] autorise ou non.
    pub genre: String,
    /// Propre au genre.
    #[serde(default)]
    pub details: serde_json::Value,
}

/// Un flux ouvert par l'autre bout, déjà permis ici.
#[derive(Debug)]
pub struct Entrant {
    pub entete: Entete,
    pub flux: Flux,
}

/// Pourquoi un bout ferme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Adieu {
    /// Il s'arrête, ou redémarre.
    Arret,
    /// La même machine s'est connectée ailleurs.
    Remplacee,
    /// La machine a été retirée.
    Revoquee,
}

/// Comment un lien s'est terminé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fin {
    /// Par ici.
    Fermee,
    /// Par l'autre bout, qui l'a dit.
    Adieu(Adieu),
    /// Le réseau a lâché.
    Coupee,
    /// Plus aucun signe de vie.
    Silence,
}

/// Le premier message de tout flux.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Ouverture {
    Controle,
    Flux(Entete),
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Controle {
    Vie,
    Permis(Permis),
    Adieu(Adieu),
}

type Demandes = mpsc::Sender<oneshot::Sender<yamux::Stream>>;

async fn flux_brut(demandes: &Demandes) -> Result<Brut> {
    let (tx, rx) = oneshot::channel();
    demandes.send(tx).await.map_err(|_| Erreur::Coupee)?;
    Ok(rx.await.map_err(|_| Erreur::Coupee)?.compat())
}

#[derive(Debug)]
struct Interne {
    demandes: Demandes,
    entrants: tokio::sync::Mutex<mpsc::Receiver<Entrant>>,
    porte: Arc<Porte>,
    places: Arc<Semaphore>,
    adieu: mpsc::UnboundedSender<Adieu>,
    distant: watch::Receiver<Permis>,
    fin: watch::Receiver<Option<Fin>>,
    /// Quelqu'un ici a dit adieu.
    presse: CancellationToken,
    /// Le lien n'existe plus.
    coupure: CancellationToken,
    abandon: CancellationToken,
    delais: Delais,
}

impl Drop for Interne {
    fn drop(&mut self) {
        self.abandon.cancel();
    }
}

/// Se copie sans rien ouvrir de plus. Lâcher la dernière copie coupe tout, les
/// flux compris.
#[derive(Debug, Clone)]
pub struct Lien(Arc<Interne>);

impl Lien {
    /// `annonce` suit le permis de `porte` depuis ce qui a été dit à l'autre
    /// bout ; `distant` est le sien.
    pub(crate) fn nouveau<S>(
        prise: S,
        mode: Mode,
        porte: Arc<Porte>,
        annonce: watch::Receiver<Permis>,
        distant: Permis,
        delais: Delais,
    ) -> Self
    where
        S: AsyncRead + AsyncWrite + Send + Unpin + 'static,
    {
        let (demandes, demandes_rx) = mpsc::channel(16);
        let (entrants_tx, entrants) = mpsc::channel(16);
        let (adieu, adieux) = mpsc::unbounded_channel();
        let (distant_tx, distant) = watch::channel(distant);
        let (fin_tx, fin) = watch::channel(None);
        let abandon = CancellationToken::new();
        let presse = CancellationToken::new();

        let vu = Arc::new(Mutex::new(Instant::now()));
        let noter = vu.clone();
        let prise = InspectReader::new(prise, move |octets: &[u8]| {
            if !octets.is_empty() {
                *noter.lock().unwrap() = Instant::now();
            }
        });
        let mut reglages = yamux::Config::default();
        reglages.set_max_connection_receive_window(Some(FENETRE_MAX));
        let connexion = Connection::new(prise.compat(), reglages, mode);

        let (controle_tx, controle_rx) = mpsc::channel(1);
        let accueil = Guichet {
            porte: porte.clone(),
            controle: controle_tx,
            entrants: entrants_tx,
            coupure: CancellationToken::new(),
            presse: presse.clone(),
            delai: delais.reponse,
        };
        let coupure = accueil.coupure.clone();
        let rompu = coupure.clone();
        let pilote = Pilote {
            mode,
            demandes: demandes.clone(),
            controle: controle_rx,
            adieux,
            annonce,
            distant: distant_tx,
            vu,
            delais,
        };
        let (presse_ici, abandonne) = (presse.clone(), abandon.clone());
        tokio::spawn(async move {
            let presse = presse_ici.clone();
            let arret = async {
                tokio::select! {
                    // Même lâché ensuite, le lien laisse partir son adieu.
                    biased;
                    () = presse.cancelled() => sleep(GRACE).await,
                    () = abandonne.cancelled() => {}
                }
            };
            let fin = match vivre(connexion, demandes_rx, accueil, pilote, arret).await {
                Fin::Coupee | Fin::Silence if presse_ici.is_cancelled() => Fin::Fermee,
                fin => fin,
            };
            coupure.cancel();
            fin_tx.send_replace(Some(fin));
        });
        Self(Arc::new(Interne {
            demandes,
            entrants: tokio::sync::Mutex::new(entrants),
            porte,
            places: Arc::new(Semaphore::new(FLUX_MAX)),
            adieu,
            distant,
            fin,
            presse,
            coupure: rompu,
            abandon,
            delais,
        }))
    }

    /// Ouvre un flux chez l'autre bout, s'il le permet.
    pub async fn ouvrir(&self, entete: Entete) -> Result<Flux> {
        let places = self.0.places.clone();
        let place = tokio::select! {
            p = places.acquire_owned() => p.map_err(|_| Erreur::Coupee)?,
            _ = self.fin() => return Err(Erreur::Coupee),
        };
        let demander = async {
            let mut brut = flux_brut(&self.0.demandes).await?;
            message::ecrire(&mut brut, &Ouverture::Flux(entete)).await?;
            message::lire::<Result<(), RefusFlux>, _>(&mut brut).await??;
            Ok(brut)
        };
        let brut = timeout(self.0.delais.reponse, demander)
            .await
            .map_err(|_| Erreur::Delai)?
            .map_err(|e| match e {
                Erreur::Io(_) => Erreur::Coupee,
                e => e,
            })?;
        let coupures = [
            Box::pin(pending()) as Coupure,
            Box::pin(self.0.presse.clone().cancelled_owned()),
        ];
        let debit = self.0.porte.debit();
        let fin = Box::pin(self.0.coupure.clone().cancelled_owned());
        Ok(Flux::nouveau(brut, coupures, fin, debit, Some(place)))
    }

    /// Le prochain flux ouvert par l'autre bout ; rien quand le lien est fini.
    pub async fn accepter(&self) -> Option<Entrant> {
        self.0.entrants.lock().await.recv().await
    }

    /// Ce que l'autre bout permet, à sa dernière annonce.
    pub fn permis_distant(&self) -> Permis {
        self.0.distant.borrow().clone()
    }

    /// Coupe tous les flux tout de suite, dit adieu, puis raccroche, au plus
    /// tard quelques secondes après.
    pub fn fermer(&self, raison: Adieu) {
        // Déjà fini : rien à dire.
        let _ = self.0.adieu.send(raison);
        self.0.presse.cancel();
    }

    /// Attend la fin du lien.
    pub fn fin(&self) -> impl Future<Output = Fin> + Send + use<> {
        let mut fin = self.0.fin.clone();
        async move {
            match fin.wait_for(Option::is_some).await {
                Ok(f) => f.expect("attendu"),
                Err(_) => Fin::Coupee,
            }
        }
    }

    pub fn fini(&self) -> Option<Fin> {
        *self.0.fin.borrow()
    }
}

/// Trie les flux ouverts par l'autre bout.
#[derive(Clone)]
struct Guichet {
    porte: Arc<Porte>,
    controle: mpsc::Sender<Brut>,
    entrants: mpsc::Sender<Entrant>,
    coupure: CancellationToken,
    presse: CancellationToken,
    delai: Duration,
}

impl Guichet {
    fn prendre(&self, brut: yamux::Stream) {
        let moi = self.clone();
        tokio::spawn(async move {
            let trier = moi.trier(brut.compat());
            if let Some(Err(e)) = moi.coupure.run_until_cancelled(trier).await {
                tracing::debug!("flux abandonné à l'ouverture : {e}");
            }
        });
    }

    async fn trier(&self, mut brut: Brut) -> Result<()> {
        let ouverture = timeout(self.delai, message::lire(&mut brut))
            .await
            .map_err(|_| Erreur::Delai)??;
        let entete = match ouverture {
            Ouverture::Controle => {
                let _ = self.controle.try_send(brut);
                return Ok(());
            }
            Ouverture::Flux(e) => e,
        };
        let avis = self.porte.admettre(&entete);
        let reponse = avis.as_ref().map(|_| ()).map_err(|r| *r);
        message::ecrire(&mut brut, &reponse).await?;
        let Ok(retrait) = avis else {
            return Ok(brut.shutdown().await?);
        };
        let coupures = [
            Box::pin(retrait) as Coupure,
            Box::pin(self.presse.clone().cancelled_owned()),
        ];
        let fin = Box::pin(self.coupure.clone().cancelled_owned());
        let flux = Flux::nouveau(brut, coupures, fin, self.porte.debit(), None);
        let _ = self.entrants.send(Entrant { entete, flux }).await;
        Ok(())
    }
}

/// Fait avancer yamux : rien ne bouge sans cela.
async fn conduire<S>(
    mut connexion: Connection<S>,
    mut demandes: mpsc::Receiver<oneshot::Sender<yamux::Stream>>,
    guichet: Guichet,
    clore: CancellationToken,
) where
    S: futures_util::AsyncRead + futures_util::AsyncWrite + Unpin,
{
    let mut attend: Option<oneshot::Sender<yamux::Stream>> = None;
    let mut fermeture = pin!(clore.cancelled());
    poll_fn(|cx| {
        loop {
            if fermeture.as_mut().poll(cx).is_ready() {
                return Poll::Ready(());
            }
            if attend.is_none()
                && let Poll::Ready(d) = demandes.poll_recv(cx)
            {
                attend = d;
            }
            if attend.is_some()
                && let Poll::Ready(neuf) = connexion.poll_new_outbound(cx)
            {
                if let (Some(d), Ok(flux)) = (attend.take(), neuf) {
                    let _ = d.send(flux);
                }
                continue;
            }
            match connexion.poll_next_inbound(cx) {
                Poll::Ready(Some(Ok(flux))) => guichet.prendre(flux),
                Poll::Ready(_) => return Poll::Ready(()),
                Poll::Pending => return Poll::Pending,
            }
        }
    })
    .await;
    // Vide ce qui attend encore de partir.
    let _ = poll_fn(|cx| connexion.poll_close(cx)).await;
}

/// Tient le flux de contrôle.
struct Pilote {
    mode: Mode,
    demandes: Demandes,
    controle: mpsc::Receiver<Brut>,
    adieux: mpsc::UnboundedReceiver<Adieu>,
    annonce: watch::Receiver<Permis>,
    distant: watch::Sender<Permis>,
    vu: Arc<Mutex<Instant>>,
    delais: Delais,
}

impl Pilote {
    async fn ouvrir(&mut self) -> Result<Brut> {
        match self.mode {
            Mode::Server => self.controle.recv().await.ok_or(Erreur::Coupee),
            Mode::Client => {
                let mut brut = flux_brut(&self.demandes).await?;
                message::ecrire(&mut brut, &Ouverture::Controle).await?;
                Ok(brut)
            }
        }
    }

    async fn piloter(mut self) -> Fin {
        let brut = match timeout(self.delais.reponse, self.ouvrir()).await {
            Ok(Ok(b)) => b,
            Ok(Err(_)) => return Fin::Coupee,
            Err(_) => return Fin::Silence,
        };
        let Self {
            mut adieux,
            mut annonce,
            distant,
            vu,
            delais,
            demandes: _demandes,
            controle: _controle,
            ..
        } = self;
        let (mut lecture, mut ecriture) = tokio::io::split(brut);
        let ecouter = async {
            loop {
                match message::lire(&mut lecture).await {
                    Ok(Controle::Vie) => {}
                    Ok(Controle::Permis(p)) => {
                        distant.send_replace(p);
                    }
                    Ok(Controle::Adieu(a)) => return Fin::Adieu(a),
                    Err(_) => return Fin::Coupee,
                }
            }
        };
        let parler = async {
            let mut battement = interval(delais.battement);
            loop {
                let dit = tokio::select! {
                    Some(a) = adieux.recv() => Controle::Adieu(a),
                    Ok(()) = annonce.changed() => {
                        Controle::Permis(annonce.borrow_and_update().clone())
                    }
                    _ = battement.tick() => Controle::Vie,
                };
                let ecrit = message::ecrire(&mut ecriture, &dit).await;
                if ecrit.is_err() {
                    return Fin::Coupee;
                }
                if matches!(dit, Controle::Adieu(_)) {
                    // C'est à l'autre bout de raccrocher : couper d'ici
                    // pourrait faire perdre l'adieu en route.
                    return pending().await;
                }
            }
        };
        let veiller = async {
            loop {
                let limite = *vu.lock().unwrap() + delais.silence;
                if Instant::now() >= limite {
                    return Fin::Silence;
                }
                sleep_until(limite).await;
            }
        };
        // Dans cet ordre : un adieu déjà arrivé passe avant une coupure.
        tokio::select! {
            biased;
            f = ecouter => f,
            f = parler => f,
            f = veiller => f,
        }
    }
}

async fn vivre<S>(
    connexion: Connection<S>,
    demandes: mpsc::Receiver<oneshot::Sender<yamux::Stream>>,
    guichet: Guichet,
    pilote: Pilote,
    arret: impl Future<Output = ()>,
) -> Fin
where
    S: futures_util::AsyncRead + futures_util::AsyncWrite + Unpin,
{
    let clore = CancellationToken::new();
    let mut moteur = Box::pin(conduire(connexion, demandes, guichet, clore.clone()));
    let mut pilotage = pin!(pilote.piloter());
    let fin = tokio::select! {
        f = &mut pilotage => f,
        () = &mut moteur => {
            // L'adieu a pu arriver juste avant la coupure.
            return timeout(GRACE, pilotage).await.unwrap_or(Fin::Coupee);
        }
        () = arret => Fin::Fermee,
    };
    if matches!(fin, Fin::Fermee | Fin::Adieu(_)) {
        clore.cancel();
        let _ = timeout(GRACE, moteur).await;
    }
    fin
}
