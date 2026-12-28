//! Ce qu'un bout laisse faire à l'autre, décidé chez lui et vérifié chez lui.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::num::NonZeroU64;

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::{Entete, RefusFlux};

/// Pour des champs des détails, les valeurs acceptées. Sans condition, tout
/// passe ; un champ absent, ou qui n'est pas un texte, ne passe pas.
pub type Conditions = BTreeMap<String, BTreeSet<String>>;

/// Rien n'est permis par défaut. L'autre bout le reçoit, pour savoir quoi
/// demander ; il ne peut pas le changer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Permis {
    /// Les genres de flux que l'autre bout peut ouvrir ici, et à quelles
    /// conditions : `{"conteneur": {"projet": ["…"]}}` n'accepte que les
    /// conteneurs de ce projet.
    pub genres: BTreeMap<String, Conditions>,
    /// Octets par seconde, au plus, pour chaque flux et dans chaque sens.
    pub debit: Option<NonZeroU64>,
}

impl Permis {
    /// Ces genres, sans condition.
    pub fn pour<const N: usize>(genres: [&str; N]) -> Self {
        Self {
            genres: genres.map(|g| (g.into(), Conditions::new())).into(),
            debit: None,
        }
    }

    pub fn admet(&self, demande: &Entete) -> bool {
        self.genres.get(&demande.genre).is_some_and(|conditions| {
            conditions.iter().all(|(champ, valeurs)| {
                let dit = demande.details.get(champ).and_then(|v| v.as_str());
                dit.is_some_and(|v| valeurs.contains(v))
            })
        })
    }
}

/// Applique un [`Permis`] qui peut changer en route.
#[derive(Debug, Default)]
pub(crate) struct Porte(watch::Sender<Permis>);

impl Porte {
    pub fn nouvelle(permis: Permis) -> Self {
        Self(watch::Sender::new(permis))
    }

    /// Suit les changements, pour les annoncer à l'autre bout.
    pub fn suivre(&self) -> watch::Receiver<Permis> {
        self.0.subscribe()
    }

    pub fn changer(&self, permis: Permis) {
        self.0.send_replace(permis);
    }

    /// Rend de quoi attendre que cette demande ne soit plus permise.
    pub fn admettre(
        &self,
        demande: &Entete,
    ) -> Result<impl Future<Output = ()> + Send + use<>, RefusFlux> {
        let mut permis = self.0.subscribe();
        if !permis.borrow().admet(demande) {
            return Err(RefusFlux::NonPermis);
        }
        let demande = demande.clone();
        Ok(async move {
            // Si la porte disparaît, plus rien n'est permis.
            let _ = permis.wait_for(|p| !p.admet(&demande)).await;
        })
    }

    pub fn debit(&self) -> Option<NonZeroU64> {
        self.0.borrow().debit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::FutureExt;
    use serde_json::json;

    fn demande(genre: &str, details: serde_json::Value) -> Entete {
        Entete {
            genre: genre.into(),
            details,
        }
    }

    #[test]
    fn rien_n_est_permis_par_defaut() {
        let vide: Permis = serde_json::from_str("{}").unwrap();
        assert_eq!(vide, Permis::default());
        assert!(!vide.admet(&demande("fichier", json!(null))));
        let refus = Porte::default().admettre(&demande("fichier", json!(null)));
        assert_eq!(refus.err(), Some(RefusFlux::NonPermis));
    }

    #[test]
    fn les_details_comptent() {
        let permis: Permis = serde_json::from_value(json!({
            "genres": {
                "fichier": {},
                "conteneur": { "projet": ["p1", "p2"], "genre": ["fil"] },
            }
        }))
        .unwrap();
        let admet = |genre, details| permis.admet(&demande(genre, details));
        assert!(admet("fichier", json!(null)));
        assert!(admet(
            "conteneur",
            json!({"projet": "p2", "genre": "fil", "x": 1})
        ));
        for refuse in [
            json!({"projet": "p3", "genre": "fil"}),
            json!({"projet": "p1", "genre": "bureau"}),
            json!({"projet": "p1"}),
            json!({"projet": ["p1"], "genre": "fil"}),
            json!(null),
        ] {
            assert!(!admet("conteneur", refuse.clone()), "{refuse}");
        }
        assert!(!admet("autre", json!({"projet": "p1", "genre": "fil"})));
    }

    #[test]
    fn retirer_ne_coupe_que_ce_qui_n_est_plus_permis() {
        let porte = Porte::nouvelle(Permis::pour(["a", "b"]));
        let sur = |projet: &str| demande("a", json!({ "projet": projet }));
        let mut p1 = Box::pin(porte.admettre(&sur("p1")).unwrap());
        let mut p2 = Box::pin(porte.admettre(&sur("p2")).unwrap());
        let mut b = Box::pin(porte.admettre(&demande("b", json!(null))).unwrap());
        assert!((&mut p1).now_or_never().is_none());

        let seul_p1 = Conditions::from([("projet".into(), ["p1".to_string()].into())]);
        porte.changer(Permis {
            genres: [("a".into(), seul_p1), ("b".into(), Conditions::new())].into(),
            debit: None,
        });
        assert!((&mut p1).now_or_never().is_none());
        assert!((&mut p2).now_or_never().is_some());
        porte.changer(Permis::pour(["b"]));
        assert!((&mut p1).now_or_never().is_some());
        assert!((&mut b).now_or_never().is_none());
        // Permis de nouveau : les flux neufs passent.
        porte.changer(Permis::pour(["a"]));
        assert!(porte.admettre(&sur("p2")).is_ok());
    }
}
