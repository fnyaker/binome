//! La limite de débit d'un flux, dans un sens.

use std::future::Future;
use std::num::NonZeroU64;
use std::pin::Pin;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use tokio::time::{Instant, Sleep, sleep_until};

/// Le retard qui se rattrape : sans lui, l'imprécision du réveil ferait perdre
/// du débit.
const RATTRAPAGE: Duration = Duration::from_millis(100);

#[derive(Debug)]
pub struct Debit {
    par_seconde: NonZeroU64,
    /// Rien ne passe avant.
    libre: Instant,
    sommeil: Pin<Box<Sleep>>,
}

impl Debit {
    pub fn nouveau(par_seconde: NonZeroU64) -> Self {
        let libre = Instant::now();
        Self {
            par_seconde,
            libre,
            sommeil: Box::pin(sleep_until(libre)),
        }
    }

    /// Attend que quelque chose puisse passer ; dit combien, au plus.
    pub fn poll_place(&mut self, cx: &mut Context<'_>) -> Poll<usize> {
        if Instant::now() < self.libre {
            if self.sommeil.deadline() != self.libre {
                self.sommeil.as_mut().reset(self.libre);
            }
            ready!(self.sommeil.as_mut().poll(cx));
        }
        // Un vingtième de seconde à la fois : l'envoi reste régulier.
        let lot = (self.par_seconde.get() / 20).max(1);
        Poll::Ready(usize::try_from(lot).unwrap_or(usize::MAX))
    }

    pub fn passe(&mut self, octets: usize) {
        let nanos = octets as u128 * 1_000_000_000 / u128::from(self.par_seconde.get());
        let duree = Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX));
        let depart = match Instant::now().checked_sub(RATTRAPAGE) {
            Some(plancher) => self.libre.max(plancher),
            None => self.libre,
        };
        self.libre = depart + duree;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::poll_fn;

    async fn passer(d: &mut Debit, mut octets: usize) -> Duration {
        let debut = Instant::now();
        while octets > 0 {
            let n = poll_fn(|cx| d.poll_place(cx)).await.min(octets);
            d.passe(n);
            octets -= n;
        }
        debut.elapsed()
    }

    fn debit(n: u64) -> Debit {
        Debit::nouveau(NonZeroU64::new(n).unwrap())
    }

    #[tokio::test(start_paused = true)]
    async fn tient_le_debit() {
        // 40 000 octets à 10 000 par seconde, le dernier lot part tout de suite.
        let duree = passer(&mut debit(10_000), 40_000).await.as_millis();
        assert!((3_850..=4_000).contains(&duree), "{duree} ms");
        // Moins de 20 octets par seconde : un par un.
        let duree = passer(&mut debit(5), 10).await.as_millis();
        assert!((1_700..=2_000).contains(&duree), "{duree} ms");
    }

    #[tokio::test(start_paused = true)]
    async fn le_silence_ne_donne_pas_de_credit() {
        let mut d = debit(10_000);
        passer(&mut d, 10_000).await;
        tokio::time::sleep(Duration::from_secs(60)).await;
        let duree = passer(&mut d, 10_000).await.as_millis();
        assert!((800..=1_000).contains(&duree), "{duree} ms");
    }
}
