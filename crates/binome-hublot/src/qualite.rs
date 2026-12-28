//! La qualité de l'image (`docs/hublot.md`, § 3) : réglée à la main, ou suivie
//! d'après ce que la page dit avoir reçu.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

/// Au-delà, les images envoyées et pas encore dessinées sont un retard.
const RETARD_MS: u64 = 400;
/// Au-delà, on n'envoie plus rien.
const RETARD_MAX_MS: u64 = 2_000;
/// Le débit baisse au plus une fois par…
const ENTRE_BAISSES_MS: u64 = 1_000;
/// Il monte après ce temps sans retard.
const AVANT_HAUSSE_MS: u64 = 3_000;

const IMAGES: u32 = 30;
const DEBIT: u32 = 6_000;
const DEBIT_MIN: u32 = 150;
const DEBIT_MAX: u32 = 20_000;
const NETTETE: u32 = 25;

/// Ce que la page demande.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase", from = "QualiteLue")]
pub enum Qualite {
    Auto,
    Manuelle {
        /// Images par seconde, 1 à 60.
        images: u32,
        /// Plafond en kbit/s, 100 à 50 000 ; 0 : aucun.
        debit: u32,
        /// De 10, la meilleure, à 45, la moins bonne.
        nettete: u32,
    },
}

/// La qualité telle qu'elle est écrite, avant de la borner.
#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
enum QualiteLue {
    Auto,
    Manuelle {
        images: u32,
        debit: u32,
        nettete: u32,
    },
}

impl From<QualiteLue> for Qualite {
    fn from(lue: QualiteLue) -> Self {
        match lue {
            QualiteLue::Auto => Self::Auto,
            QualiteLue::Manuelle {
                images,
                debit,
                nettete,
            } => Self::Manuelle {
                images,
                debit,
                nettete,
            }
            .bornee(),
        }
    }
}

impl Qualite {
    /// La même, chaque valeur ramenée dans ses bornes.
    fn bornee(self) -> Self {
        match self {
            Self::Auto => Self::Auto,
            Self::Manuelle {
                images,
                debit,
                nettete,
            } => Self::Manuelle {
                images: images.clamp(1, 60),
                debit: match debit {
                    0 => 0,
                    _ => debit.clamp(100, 50_000),
                },
                nettete: nettete.clamp(10, 45),
            },
        }
    }
}

/// Ce que l'encodeur doit faire maintenant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Consigne {
    /// Images par seconde, au plus.
    pub images: u32,
    /// Plafond en kbit/s ; 0 : aucun.
    pub debit: u32,
    pub nettete: u32,
    /// Ne rien envoyer : la page a trop de retard.
    pub suspendu: bool,
    /// Repartir d'une image clé. Vrai une seule fois, à la reprise.
    pub cle: bool,
}

/// Une image envoyée et pas encore dessinée.
#[derive(Debug)]
struct EnVol {
    numero: u32,
    envoyee: u64,
}

/// Suit la page et règle l'encodeur. À refaire à chaque `regarder`.
///
/// Une image en vol est retrouvée par son numéro exact, dans l'ordre d'envoi :
/// le tour du compteur ne change rien, un `recu` absent est rattrapé par le
/// suivant, et un `recu` en double ou d'une image jamais envoyée est ignoré.
#[derive(Debug)]
pub struct Regulateur {
    qualite: Qualite,
    debit: u32,
    en_vol: VecDeque<EnVol>,
    derniere_baisse: Option<u64>,
    /// Le moment sans retard en cours : son début, et les octets partis depuis.
    bien_depuis: u64,
    bien_octets: u64,
    suspendu: bool,
    cle: bool,
}

/// Des octets en tant de millisecondes, en kbit/s.
fn kbits(octets: u64, ms: u64) -> Option<u64> {
    octets.saturating_mul(8).checked_div(ms)
}

impl Regulateur {
    pub fn new(qualite: Qualite, maintenant: u64) -> Self {
        Self {
            qualite: qualite.bornee(),
            debit: DEBIT,
            en_vol: VecDeque::new(),
            derniere_baisse: None,
            bien_depuis: maintenant,
            bien_octets: 0,
            suspendu: false,
            cle: false,
        }
    }

    /// Une image vient de partir. Plusieurs bandes peuvent porter le même
    /// numéro.
    pub fn envoyee(&mut self, numero: u32, octets: usize, maintenant: u64) {
        // À la main, rien ne suit la page : rien à retenir.
        if self.qualite == Qualite::Auto {
            self.en_vol.push_back(EnVol {
                numero,
                envoyee: maintenant,
            });
            self.bien_octets = self.bien_octets.saturating_add(octets as u64);
        }
    }

    /// La page a dessiné l'image `numero` ; `octets` lui sont arrivés en `ms`.
    ///
    /// Le retard qui fait baisser le débit se juge ici, une fois l'image soldée :
    /// c'est le seul moment où l'on sait ce qui arrive vraiment, et l'attente du
    /// `recu` lui-même (250 ms) n'y compte pas.
    pub fn recu(&mut self, numero: u32, octets: u64, ms: u64, maintenant: u64) {
        let Some(rang) = self.en_vol.iter().rposition(|i| i.numero == numero) else {
            return;
        };
        // `ms` compte aussi le temps où l'écran ne bougeait pas : rien n'a pu
        // arriver avant que la plus vieille image en vol ne parte.
        let arrive = kbits(octets, ms.min(self.retard(maintenant)));
        self.en_vol.drain(..=rang);

        if self.suspendu && self.en_vol.is_empty() {
            self.reprendre(maintenant);
        } else if self.retard(maintenant) > RETARD_MS {
            self.baisser(arrive, maintenant);
        } else {
            self.monter(maintenant);
        }
    }

    /// La page demande une image clé : elle n'a pas su décoder, et ce qui est en
    /// vol ne sera peut-être jamais dessiné. Sans cet oubli, une suspension
    /// attendrait pour toujours.
    pub fn cle_demandee(&mut self, maintenant: u64) {
        self.en_vol.clear();
        if self.suspendu {
            self.reprendre(maintenant);
        }
    }

    pub fn consigne(&mut self, maintenant: u64) -> Consigne {
        if let Qualite::Manuelle {
            images,
            debit,
            nettete,
        } = self.qualite
        {
            return Consigne {
                images,
                debit,
                nettete,
                suspendu: false,
                cle: false,
            };
        }
        self.suspendu |= self.retard(maintenant) > RETARD_MAX_MS;
        Consigne {
            images: match self.debit {
                ..500 => 8,
                500..1_500 => 15,
                _ => IMAGES,
            },
            debit: self.debit,
            nettete: NETTETE,
            suspendu: self.suspendu,
            cle: std::mem::take(&mut self.cle),
        }
    }

    /// L'âge de la plus vieille image en vol.
    fn retard(&self, maintenant: u64) -> u64 {
        self.en_vol
            .front()
            .map_or(0, |i| maintenant.saturating_sub(i.envoyee))
    }

    fn reprendre(&mut self, maintenant: u64) {
        self.suspendu = false;
        self.cle = true;
        self.repartir(maintenant);
    }

    /// Recommence à compter le temps où tout va bien.
    fn repartir(&mut self, maintenant: u64) {
        self.bien_depuis = maintenant;
        self.bien_octets = 0;
    }

    fn baisser(&mut self, arrive: Option<u64>, maintenant: u64) {
        self.repartir(maintenant);
        let trop_tot = self
            .derniere_baisse
            .is_some_and(|t| maintenant.saturating_sub(t) < ENTRE_BAISSES_MS);
        if let (Some(arrive), false) = (arrive, trop_tot) {
            let cible = u32::try_from(arrive.saturating_mul(7) / 10).unwrap_or(u32::MAX);
            // Une vieille file qui se vide vite ne fait pas monter le débit.
            self.debit = cible.clamp(DEBIT_MIN, self.debit);
            self.derniere_baisse = Some(maintenant);
        }
    }

    fn monter(&mut self, maintenant: u64) {
        let duree = maintenant.saturating_sub(self.bien_depuis);
        if duree < AVANT_HAUSSE_MS {
            return;
        }
        let sert = kbits(self.bien_octets, duree).unwrap_or(0);
        if sert.saturating_mul(2) > u64::from(self.debit) {
            self.debit = (self.debit * 115 / 100).min(DEBIT_MAX);
        }
        self.repartir(maintenant);
    }
}
