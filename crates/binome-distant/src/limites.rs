//! Ce que l'humain du PC laisse prendre, et ce qui est déjà pris.

use std::sync::{Arc, Mutex};

use binome_connecteur::Moyens;
use binome_langue::tr;
use binome_maitre::sous::SousConteneur;

/// Ce que ce PC offre, tous conteneurs confondus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limites {
    pub moyens: Moyens,
    /// L'humain a choisi moins que tout le PC : un moteur qui ne sait pas
    /// limiter ses conteneurs ne convient pas.
    pub strictes: bool,
}

/// La part d'un conteneur, en millièmes de cœur et en Mo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Part {
    millicoeurs: u64,
    memoire_mo: u64,
}

/// `1.5` cœur.
fn millicoeurs(texte: &str) -> Option<u64> {
    let n: f64 = texte.parse().ok()?;
    (n > 0.0 && n < 1e6).then(|| (n * 1000.0).ceil() as u64)
}

/// `512m`, `2g`… en Mo.
fn memoire_mo(texte: &str) -> Option<u64> {
    const MO: u64 = 1024 * 1024;
    let (nombre, unite) = match texte.char_indices().last()? {
        (_, c) if c.is_ascii_digit() => (texte, 1),
        (fin, c) => {
            let unite = match c.to_ascii_lowercase() {
                'b' => 1,
                'k' => 1024,
                'm' => MO,
                'g' => 1024 * MO,
                _ => return None,
            };
            (&texte[..fin], unite)
        }
    };
    let octets = nombre.parse::<u64>().ok()?.checked_mul(unite)?;
    (octets > 0).then(|| octets.div_ceil(MO))
}

impl Part {
    /// Un conteneur sans limite pourrait tout prendre : il n'est pas accepté.
    fn de(sous: &SousConteneur) -> Result<Self, String> {
        let lire = |t: &Option<String>, lire: fn(&str) -> Option<u64>| t.as_deref().and_then(lire);
        match (
            lire(&sous.cpus, millicoeurs),
            lire(&sous.memoire, memoire_mo),
        ) {
            (Some(millicoeurs), Some(memoire_mo)) => Ok(Part {
                millicoeurs,
                memoire_mo,
            }),
            _ => Err(tr!(
                "Ce PC n'accepte qu'un conteneur dont les cœurs et la mémoire sont limités."
            )
            .into()),
        }
    }
}

/// Les places du PC. Le serveur a les siennes ; celles-ci ne lui font pas
/// confiance.
#[derive(Debug)]
pub(crate) struct Places {
    offre: Moyens,
    pris: Mutex<Part>,
}

/// Rendue quand elle disparaît.
#[derive(Debug)]
pub(crate) struct Place(Arc<Places>, Part);

impl Places {
    pub fn nouvelles(offre: Moyens) -> Arc<Self> {
        Arc::new(Places {
            offre,
            pris: Mutex::default(),
        })
    }

    pub fn prendre(self: &Arc<Self>, sous: &SousConteneur) -> Result<Place, String> {
        let part = Part::de(sous)?;
        let mut pris = self.pris.lock().unwrap();
        let apres = Part {
            millicoeurs: pris.millicoeurs + part.millicoeurs,
            memoire_mo: pris.memoire_mo + part.memoire_mo,
        };
        let Moyens { coeurs, memoire_mo } = self.offre;
        if apres.millicoeurs > u64::from(coeurs) * 1000 || apres.memoire_mo > memoire_mo {
            return Err(tr!(
                "Ce PC offre {coeurs} cœurs et {memoire_mo} Mo : ce conteneur n'y tient pas avec ceux qui tournent déjà."
            ));
        }
        *pris = apres;
        Ok(Place(self.clone(), part))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut pris = self.0.pris.lock().unwrap();
        pris.millicoeurs -= self.1.millicoeurs;
        pris.memoire_mo -= self.1.memoire_mo;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sous(cpus: &str, memoire: &str) -> SousConteneur {
        SousConteneur {
            cpus: Some(cpus.into()),
            memoire: Some(memoire.into()),
            ..SousConteneur::nouveau("a", "img:1")
        }
    }

    #[test]
    fn les_unites_du_moteur_se_lisent() {
        for (texte, mo) in [
            ("512m", 512),
            ("2g", 2048),
            ("2G", 2048),
            ("1k", 1),
            ("1048576", 1),
            ("1048577b", 2),
        ] {
            assert_eq!(memoire_mo(texte), Some(mo), "{texte}");
        }
        for faux in ["", "m", "0m", "-1m", "1.5g", "2t", "99999999999999g", "é"] {
            assert_eq!(memoire_mo(faux), None, "{faux}");
        }
        assert_eq!(millicoeurs("1.5"), Some(1500));
        assert_eq!(millicoeurs("0.0001"), Some(1));
        for faux in ["", "0", "-1", "NaN", "inf", "1000000", "x"] {
            assert_eq!(millicoeurs(faux), None, "{faux}");
        }
    }

    #[test]
    fn on_ne_prend_jamais_plus_que_l_offre() {
        let places = Places::nouvelles(Moyens {
            coeurs: 2,
            memoire_mo: 1000,
        });
        let sans = SousConteneur::nouveau("a", "img:1");
        assert!(places.prendre(&sans).unwrap_err().contains("limités"));
        let mut une = sous("1", "1m");
        une.memoire = None;
        assert!(places.prendre(&une).is_err());

        let a = places.prendre(&sous("1.5", "400m")).unwrap();
        assert!(
            places
                .prendre(&sous("0.6", "1m"))
                .unwrap_err()
                .contains("2 cœurs et 1000 Mo")
        );
        assert!(places.prendre(&sous("0.1", "601m")).is_err());
        let b = places.prendre(&sous("0.5", "600m")).unwrap();
        assert!(places.prendre(&sous("0.001", "1m")).is_err());
        drop(a);
        let reste = Part {
            millicoeurs: 500,
            memoire_mo: 600,
        };
        assert_eq!(*places.pris.lock().unwrap(), reste);
        assert!(places.prendre(&sous("1.6", "1m")).is_err());
        let c = places.prendre(&sous("1.5", "400m")).unwrap();
        drop((b, c));
        assert_eq!(*places.pris.lock().unwrap(), Part::default());
    }
}
