//! Un flux : des octets dans les deux sens, comme une connexion à part.
//!
//! Chaque envoi part avec sa longueur, et la fin est un envoi vide. Une fin
//! voulue ne se confond donc jamais avec une coupure : lire jusqu'au bout sans
//! erreur veut dire que tout est arrivé.

use std::future::Future;
use std::io;
use std::num::NonZeroU64;
use std::pin::Pin;
use std::task::{Context, Poll, ready};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::OwnedSemaphorePermit;
use tokio_util::compat::Compat;
use tokio_util::sync::{CancellationToken, WaitForCancellationFutureOwned};

use crate::debit::Debit;

pub(crate) type Brut = Compat<yamux::Stream>;

/// Avec les deux octets de longueur, remplit une trame de yamux.
const LOT: usize = 16 * 1024 - 2;

/// Fermer l'écriture (`shutdown`) dit à l'autre bout que tout est envoyé.
/// Lâcher le flux sans le faire est, pour lui, une coupure.
#[derive(Debug)]
pub struct Flux {
    brut: Brut,
    /// Le permis retiré ; le lien qui se ferme.
    coupures: [Pin<Box<WaitForCancellationFutureOwned>>; 2],
    debits: Option<(Debit, Debit)>,
    longueur: [u8; 2],
    longueur_lue: usize,
    a_lire: usize,
    fini: bool,
    sortie: Vec<u8>,
    partis: usize,
    ferme: bool,
    _place: Option<OwnedSemaphorePermit>,
}

fn coupe() -> io::Error {
    io::Error::new(io::ErrorKind::UnexpectedEof, "le flux est coupé")
}

impl Flux {
    /// `coupures` : le premier s'annule si ce bout ne permet plus ce genre de
    /// flux, le second quand il ferme le lien.
    pub(crate) fn nouveau(
        brut: Brut,
        coupures: [CancellationToken; 2],
        debit: Option<NonZeroU64>,
        place: Option<OwnedSemaphorePermit>,
    ) -> Self {
        let mut flux = Self {
            brut,
            coupures: coupures.map(|c| Box::pin(c.cancelled_owned())),
            debits: None,
            longueur: [0; 2],
            longueur_lue: 0,
            a_lire: 0,
            fini: false,
            sortie: Vec::new(),
            partis: 0,
            ferme: false,
            _place: place,
        };
        if let Some(d) = debit {
            flux.limiter(d);
        }
        flux
    }

    /// Limite ce flux, dans chaque sens, en octets par seconde.
    pub fn limiter(&mut self, par_seconde: NonZeroU64) {
        self.debits = Some((Debit::nouveau(par_seconde), Debit::nouveau(par_seconde)));
    }

    fn verifier(&mut self, cx: &mut Context<'_>) -> io::Result<()> {
        let [permis, lien] = &mut self.coupures;
        if permis.as_mut().poll(cx).is_ready() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "ce genre de flux n'est plus permis",
            ));
        }
        if lien.as_mut().poll(cx).is_ready() {
            return Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                "la connexion se ferme",
            ));
        }
        Ok(())
    }

    /// Lit la longueur du prochain envoi ; zéro est la fin.
    fn poll_longueur(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        while self.longueur_lue < 2 {
            let mut b = ReadBuf::new(&mut self.longueur[self.longueur_lue..]);
            ready!(Pin::new(&mut self.brut).poll_read(cx, &mut b))?;
            match b.filled().len() {
                0 => return Poll::Ready(Err(coupe())),
                n => self.longueur_lue += n,
            }
        }
        self.longueur_lue = 0;
        self.a_lire = u16::from_be_bytes(self.longueur).into();
        self.fini = self.a_lire == 0;
        Poll::Ready(Ok(()))
    }

    /// Fait partir ce qui a déjà été accepté.
    fn poll_pousser(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        while self.partis < self.sortie.len() {
            let reste = &self.sortie[self.partis..];
            self.partis += ready!(Pin::new(&mut self.brut).poll_write(cx, reste))?;
        }
        Poll::Ready(Ok(()))
    }

    fn charger(&mut self, octets: &[u8]) {
        self.sortie.clear();
        self.partis = 0;
        self.sortie.extend((octets.len() as u16).to_be_bytes());
        self.sortie.extend(octets);
    }
}

impl AsyncRead for Flux {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let moi = &mut *self;
        moi.verifier(cx)?;
        if buf.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        if !moi.fini && moi.a_lire == 0 {
            ready!(moi.poll_longueur(cx))?;
        }
        if moi.fini {
            return Poll::Ready(Ok(()));
        }
        let mut max = moi.a_lire;
        if let Some((d, _)) = &mut moi.debits {
            max = max.min(ready!(d.poll_place(cx)));
        }
        let max = max.min(buf.remaining());
        let mut part = ReadBuf::new(buf.initialize_unfilled_to(max));
        ready!(Pin::new(&mut moi.brut).poll_read(cx, &mut part))?;
        let n = part.filled().len();
        if n == 0 {
            return Poll::Ready(Err(coupe()));
        }
        buf.advance(n);
        moi.a_lire -= n;
        if let Some((d, _)) = &mut moi.debits {
            d.passe(n);
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Flux {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        octets: &[u8],
    ) -> Poll<io::Result<usize>> {
        let moi = &mut *self;
        moi.verifier(cx)?;
        if moi.ferme {
            return Poll::Ready(Err(io::ErrorKind::BrokenPipe.into()));
        }
        // Un envoi vide voudrait dire « fini ».
        if octets.is_empty() {
            return Poll::Ready(Ok(0));
        }
        ready!(moi.poll_pousser(cx))?;
        let mut n = octets.len().min(LOT);
        if let Some((_, d)) = &mut moi.debits {
            n = n.min(ready!(d.poll_place(cx)));
            d.passe(n);
        }
        moi.charger(&octets[..n]);
        if let Poll::Ready(r) = moi.poll_pousser(cx) {
            r?;
        }
        Poll::Ready(Ok(n))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        ready!(self.poll_pousser(cx))?;
        Pin::new(&mut self.brut).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        ready!(self.poll_pousser(cx))?;
        if !self.ferme {
            self.ferme = true;
            self.charger(&[]);
            ready!(self.poll_pousser(cx))?;
        }
        Pin::new(&mut self.brut).poll_shutdown(cx)
    }
}
