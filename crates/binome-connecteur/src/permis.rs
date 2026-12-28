//! Ce qu'un bout laisse faire à l'autre, décidé chez lui et vérifié chez lui.

use std::collections::{BTreeSet, HashMap};
use std::num::NonZeroU64;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::RefusFlux;

/// Rien n'est permis par défaut. L'autre bout le reçoit, pour savoir quoi
/// demander ; il ne peut pas le changer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Permis {
    /// Les genres de flux que l'autre bout peut ouvrir ici.
    pub genres: BTreeSet<String>,
    /// Octets par seconde, au plus, pour chaque flux et dans chaque sens.
    pub debit: Option<NonZeroU64>,
}

impl Permis {
    pub fn pour<const N: usize>(genres: [&str; N]) -> Self {
        Self {
            genres: genres.map(String::from).into(),
            debit: None,
        }
    }
}

/// Applique un [`Permis`] qui peut changer en route.
#[derive(Debug, Default)]
pub(crate) struct Porte {
    permis: watch::Sender<Permis>,
    /// Un jeton par genre déjà ouvert, pour couper ses flux.
    jetons: Mutex<HashMap<String, CancellationToken>>,
}

impl Porte {
    pub fn nouvelle(permis: Permis) -> Self {
        Self {
            permis: watch::Sender::new(permis),
            jetons: Mutex::default(),
        }
    }

    /// Suit les changements, pour les annoncer à l'autre bout.
    pub fn suivre(&self) -> watch::Receiver<Permis> {
        self.permis.subscribe()
    }

    /// Retirer un genre coupe aussi les flux de ce genre déjà ouverts.
    pub fn changer(&self, permis: Permis) {
        let mut jetons = self.jetons.lock().unwrap();
        jetons.retain(|genre, jeton| {
            let garde = permis.genres.contains(genre);
            if !garde {
                jeton.cancel();
            }
            garde
        });
        self.permis.send_replace(permis);
    }

    /// Le jeton rendu s'annule si le permis est retiré.
    pub fn admettre(&self, genre: &str) -> Result<CancellationToken, RefusFlux> {
        let mut jetons = self.jetons.lock().unwrap();
        if !self.permis.borrow().genres.contains(genre) {
            return Err(RefusFlux::NonPermis);
        }
        Ok(jetons.entry(genre.to_owned()).or_default().child_token())
    }

    pub fn debit(&self) -> Option<NonZeroU64> {
        self.permis.borrow().debit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rien_n_est_permis_par_defaut() {
        let porte = Porte::default();
        assert_eq!(porte.admettre("fichier").err(), Some(RefusFlux::NonPermis));
        assert_eq!(
            serde_json::from_str::<Permis>("{}").unwrap(),
            Permis::default()
        );
    }

    #[test]
    fn retirer_un_genre_coupe_les_siens_seulement() {
        let porte = Porte::nouvelle(Permis::pour(["a", "b"]));
        let (a, b) = (porte.admettre("a").unwrap(), porte.admettre("b").unwrap());
        porte.changer(Permis::pour(["b"]));
        assert!(a.is_cancelled());
        assert!(!b.is_cancelled());
        assert!(porte.admettre("a").is_err());
        assert_eq!(*porte.suivre().borrow(), Permis::pour(["b"]));
        // Permis de nouveau : les flux neufs passent.
        porte.changer(Permis::pour(["a", "b"]));
        assert!(!porte.admettre("a").unwrap().is_cancelled());
    }
}
