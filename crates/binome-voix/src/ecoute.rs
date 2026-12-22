//! Le micro ouvert : repérer les phrases dans un son qui arrive au fil de
//! l'eau (conversation continue, voir `docs/conversation-vocale.md`).
//!
//! C'est un premier tri, léger, par l'énergie : la transcription revérifie
//! chaque phrase avec son propre détecteur, et jette le bruit pris pour une
//! voix. Mieux vaut donc une phrase de trop qu'une phrase perdue.

use std::collections::VecDeque;

use crate::parole::level_db;

/// Durée d'une trame, en ms : l'horloge de l'écoute.
pub const TRAME_MS: u64 = 30;
/// Sous ce niveau, c'est du silence (dB pleine échelle).
const PLANCHER_DB: f64 = -50.0;
/// Le bruit de fond : le dixième centile des 4 dernières secondes. Entre les
/// syllabes, une voix y laisse assez de creux.
const MEMOIRE: usize = 133;
/// Trames à entendre avant de se prononcer.
const CALIBRAGE: usize = 10;
/// La parole commence quand 5 des 8 dernières trames passent le seuil.
const FENETRE: usize = 8;
const ASSEZ: usize = 5;
/// Le seuil de fin est plus bas : une fin de phrase tombe.
const HYSTERESIS_DB: f64 = 4.0;
/// Ce silence finit une phrase (elle part à la transcription).
const SILENCE_MS: u64 = 480;
/// Son gardé avant le début repéré : une consonne douce ouvre la phrase.
const AVANT_MS: u64 = 450;
/// Une phrase plus longue est coupée ; la suite en est une autre.
const PHRASE_MAX_MS: u64 = 30_000;

/// Combien de dB au-dessus du bruit de fond pour être de la voix.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sensibilite {
    /// Rue, vent : il faut parler franchement.
    Faible,
    #[default]
    Normale,
    /// Pièce calme, voix basse.
    Forte,
}

impl Sensibilite {
    fn marge(self) -> f64 {
        match self {
            Self::Faible => 16.0,
            Self::Normale => 11.0,
            Self::Forte => 7.0,
        }
    }
}

fn depasse(niveau: f64, seuil: f64) -> bool {
    niveau > seuil
}

/// Ce que l'écoute repère.
#[derive(Debug, Clone, PartialEq)]
pub enum Entendu {
    Debut,
    /// Une phrase, à la fréquence du micro ; `fin` : quand la voix s'est tue.
    Phrase {
        son: Vec<i16>,
        fin: u64,
    },
}

/// L'écoute d'un micro. Son temps est celui du son reçu, en ms.
pub struct Ecoute {
    par_trame: usize,
    marge: f64,
    reste: Vec<i16>,
    /// Trames reçues.
    trames: u64,
    niveaux: VecDeque<f64>,
    voisees: VecDeque<bool>,
    /// Le son gardé : ce qui précède une phrase, puis la phrase.
    son: VecDeque<i16>,
    /// Pendant une phrase : sa première trame, et la dernière avec de la voix.
    phrase: Option<(u64, u64)>,
}

impl Ecoute {
    pub fn new(frequence: u32, sensibilite: Sensibilite) -> Self {
        Self {
            par_trame: (frequence as usize * TRAME_MS as usize / 1000).max(1),
            marge: sensibilite.marge(),
            reste: Vec::new(),
            trames: 0,
            niveaux: VecDeque::new(),
            voisees: VecDeque::new(),
            son: VecDeque::new(),
            phrase: None,
        }
    }

    /// Le temps écoulé.
    pub fn maintenant(&self) -> u64 {
        self.trames * TRAME_MS
    }

    pub fn parle(&self) -> bool {
        self.phrase.is_some()
    }

    /// Reçoit du son et rend ce qui s'y repère.
    pub fn recevoir(&mut self, son: &[i16]) -> Vec<Entendu> {
        self.reste.extend_from_slice(son);
        let reste = std::mem::take(&mut self.reste);
        let mut trames = reste.chunks_exact(self.par_trame);
        let mut entendu = Vec::new();
        for t in &mut trames {
            entendu.extend(self.trame(t));
        }
        self.reste = trames.remainder().to_vec();
        entendu
    }

    /// L'humain a fini : rend la phrase en cours sans attendre le silence.
    pub fn finir(&mut self) -> Option<Entendu> {
        let (_, voix) = self.phrase.take()?;
        Some(self.phrase_finie(voix))
    }

    fn phrase_finie(&mut self, voix: u64) -> Entendu {
        self.voisees.clear();
        Entendu::Phrase {
            son: std::mem::take(&mut self.son).into(),
            fin: voix * TRAME_MS,
        }
    }

    /// Le bruit de fond.
    fn bruit(&self) -> f64 {
        let mut tries: Vec<f64> = self.niveaux.iter().copied().collect();
        tries.sort_by(f64::total_cmp);
        tries[tries.len() / 10]
    }

    fn trame(&mut self, t: &[i16]) -> Option<Entendu> {
        let flottants: Vec<f32> = t.iter().map(|&v| f32::from(v) / 32_768.0).collect();
        let niveau = level_db(&flottants);
        self.trames += 1;
        self.son.extend(t);
        self.niveaux.push_back(niveau);
        if self.niveaux.len() > MEMOIRE {
            self.niveaux.pop_front();
        }
        let seuil = (self.bruit() + self.marge).max(PLANCHER_DB);
        let Some((debut, voix)) = self.phrase else {
            self.voisees.push_back(depasse(niveau, seuil));
            if self.voisees.len() > FENETRE {
                self.voisees.pop_front();
            }
            let assez = self.voisees.iter().filter(|v| **v).count() >= ASSEZ;
            if assez && self.niveaux.len() > CALIBRAGE {
                self.phrase = Some((self.trames, self.trames));
                return Some(Entendu::Debut);
            }
            let garde = (AVANT_MS / TRAME_MS) as usize * self.par_trame;
            let trop = self.son.len().saturating_sub(garde);
            self.son.drain(..trop);
            return None;
        };
        let voix = if depasse(niveau, seuil - HYSTERESIS_DB) {
            self.trames
        } else {
            voix
        };
        self.phrase = Some((debut, voix));
        let muet = (self.trames - voix) * TRAME_MS >= SILENCE_MS;
        let longue = (self.trames - debut) * TRAME_MS >= PHRASE_MAX_MS;
        if !muet && !longue {
            return None;
        }
        self.phrase = None;
        Some(self.phrase_finie(voix))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const F: u32 = 16_000;

    /// Un hasard reproductible, entre -1 et 1.
    struct Des(u32);
    impl Des {
        fn tirer(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            f64::from(self.0) / f64::from(u32::MAX) * 2.0 - 1.0
        }
    }

    /// Une « voix » : des syllabes de 170 ms séparées de creux de 60 ms.
    fn voix(ms: usize, force: f64) -> Vec<f64> {
        (0..ms * 16)
            .map(|i| {
                let t = i as f64 / f64::from(F);
                let syllabe = (t % 0.23) / 0.17;
                let enveloppe = if syllabe < 1.0 {
                    (syllabe * std::f64::consts::PI).sin()
                } else {
                    0.0
                };
                let porteuse = [140.0, 280.0, 700.0]
                    .iter()
                    .map(|f| (t * f * std::f64::consts::TAU).sin())
                    .sum::<f64>()
                    / 3.0;
                force * enveloppe * porteuse
            })
            .collect()
    }

    fn silence(ms: usize) -> Vec<f64> {
        vec![0.0; ms * 16]
    }

    /// Ajoute un bruit de fond de force `force` à `son`.
    fn avec_bruit(son: &[f64], force: impl Fn(f64) -> f64) -> Vec<i16> {
        let mut des = Des(7);
        let mut lisse = 0.0;
        son.iter()
            .enumerate()
            .map(|(i, v)| {
                // Un bruit grave, comme le vent ou la rue.
                lisse = 0.7 * lisse + 0.3 * des.tirer();
                let t = i as f64 / f64::from(F);
                ((v + lisse * force(t)).clamp(-1.0, 1.0) * 32_767.0) as i16
            })
            .collect()
    }

    /// Les phrases entendues : `(durée du son, fin de la voix)`, en ms.
    fn ecouter(son: &[i16], s: Sensibilite) -> Vec<(usize, u64)> {
        let mut e = Ecoute::new(F, s);
        let mut phrases = Vec::new();
        // Par paquets qui ne tombent pas sur les trames.
        for paquet in son.chunks(701) {
            for x in e.recevoir(paquet) {
                if let Entendu::Phrase { son, fin } = x {
                    phrases.push((son.len() / 16, fin));
                }
            }
        }
        phrases
    }

    fn deux_phrases() -> Vec<f64> {
        [
            silence(1500),
            voix(1840, 0.3),
            silence(1200),
            voix(1150, 0.3),
            silence(1500),
        ]
        .concat()
    }

    fn autour(a: u64, b: u64, ecart: u64) -> bool {
        a.abs_diff(b) <= ecart
    }

    /// `n` trames d'un niveau exact, en dB.
    fn trames(n: usize, db: f64) -> Vec<i16> {
        let a = (32_768.0 * 10f64.powf(db / 20.0)).round() as i16;
        vec![a; n * 480]
    }

    #[test]
    fn l_ecoute_ne_garde_que_ses_dernieres_secondes() {
        let mut e = Ecoute::new(F, Sensibilite::Normale);
        assert_eq!(e.recevoir(&trames(200, -40.0)), []);
        assert_eq!(e.niveaux.len(), MEMOIRE);
        assert_eq!(e.voisees.len(), FENETRE);
        assert_eq!(e.son.len(), 480 * 15);
    }

    #[test]
    fn le_plancher_ecarte_les_bruits_infimes() {
        assert!(depasse(1.0, 0.9) && !depasse(1.0, 1.0));
        let debuts = |db| {
            let son = [trames(20, -90.0), trames(20, db)].concat();
            Ecoute::new(F, Sensibilite::Forte).recevoir(&son).len()
        };
        assert_eq!(debuts(-55.0), 0);
        assert_eq!(debuts(-45.0), 1);
    }

    #[test]
    fn rien_ne_commence_avant_d_avoir_entendu_le_fond() {
        let mut e = Ecoute::new(F, Sensibilite::Normale);
        assert_eq!(
            e.recevoir(&[trames(5, -60.0), trames(5, -10.0)].concat()),
            []
        );
        assert_eq!(e.recevoir(&trames(1, -10.0)), [Entendu::Debut]);
    }

    #[test]
    fn une_fin_de_phrase_qui_baisse_n_est_pas_coupee() {
        // Le fond à -40 dB : une voix commence à -29 dB et dure jusqu'à -33.
        let mut e = Ecoute::new(F, Sensibilite::Normale);
        let debut = [trames(60, -40.0), trames(10, -20.0), trames(30, -31.0)].concat();
        assert_eq!(e.recevoir(&debut), [Entendu::Debut]);
        let fini = e.recevoir(&trames(20, -40.0));
        assert!(
            matches!(&fini[..], [Entendu::Phrase { fin: 3000, .. }]),
            "fin à la centième trame"
        );
    }

    #[test]
    fn deux_phrases_dans_le_silence() {
        let p = ecouter(&avec_bruit(&deux_phrases(), |_| 0.0), Sensibilite::Normale);
        assert_eq!(p.len(), 2, "{p:?}");
        assert!(autour(p[0].1, 1500 + 1800, 120), "{p:?}");
        assert!(autour(p[1].1, 1500 + 1840 + 1200 + 1100, 120), "{p:?}");
        // Le son garde ce qui précède, et le silence qui l'a finie.
        assert!((1840 + 300..1840 + 1000).contains(&p[0].0), "{p:?}");
    }

    #[test]
    fn le_seuil_suit_le_bruit_de_fond() {
        // Un vent qui monte et descend, une rue régulière, un souffle.
        let vent = |t: f64| 0.04 + 0.015 * (t * 1.3).sin();
        for (nom, bruit) in [
            ("vent", Box::new(vent) as Box<dyn Fn(f64) -> f64>),
            ("rue", Box::new(|_| 0.06)),
            ("souffle", Box::new(|_| 0.01)),
        ] {
            let seul = ecouter(&avec_bruit(&silence(12_000), &bruit), Sensibilite::Normale);
            assert!(seul.is_empty(), "{nom} seul : {seul:?}");
            let p = ecouter(&avec_bruit(&deux_phrases(), &bruit), Sensibilite::Normale);
            assert_eq!(p.len(), 2, "{nom} : {p:?}");
        }
    }

    #[test]
    fn une_rafale_declenche_peu() {
        // L'énergie seule la prend pour une voix : la transcription l'écarte.
        let rafales = |t: f64| 0.05 + 0.045 * (t * 1.3).sin();
        let p = ecouter(&avec_bruit(&silence(30_000), rafales), Sensibilite::Normale);
        assert!((1..=7).contains(&p.len()), "une par rafale au plus : {p:?}");
    }

    #[test]
    fn un_bruit_qui_s_installe_ne_declenche_qu_une_fois() {
        let bruit = |t: f64| if t > 2.0 { 0.1 } else { 0.001 };
        let p = ecouter(&avec_bruit(&silence(15_000), bruit), Sensibilite::Normale);
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(p[0].0 < 6_000, "vite reconnu comme du fond : {p:?}");
    }

    #[test]
    fn la_sensibilite_regle_ce_qui_compte_pour_une_voix() {
        let basse = [silence(1500), voix(1500, 0.06), silence(1000)].concat();
        let son = avec_bruit(&basse, |_| 0.02);
        assert_eq!(ecouter(&son, Sensibilite::Forte).len(), 1);
        assert_eq!(ecouter(&son, Sensibilite::Faible).len(), 0);
        assert!(Sensibilite::Faible.marge() > Sensibilite::Normale.marge());
        assert!(Sensibilite::Normale.marge() > Sensibilite::Forte.marge());
    }

    #[test]
    fn un_claquement_n_est_pas_une_phrase() {
        let son = [silence(1500), voix(90, 0.8), silence(1500)].concat();
        let p = ecouter(&avec_bruit(&son, |_| 0.001), Sensibilite::Normale);
        assert!(p.is_empty(), "{p:?}");
    }

    #[test]
    fn une_phrase_sans_fin_est_coupee_a_trente_secondes() {
        let son = [silence(1000), voix(40_000, 0.3), silence(1000)].concat();
        let p = ecouter(&avec_bruit(&son, |_| 0.001), Sensibilite::Normale);
        assert_eq!(p.len(), 2, "{p:?}");
        assert!((30_000..31_000).contains(&p[0].0), "{p:?}");
        assert!((9_000..12_000).contains(&p[1].0), "{p:?}");
    }

    #[test]
    fn finir_rend_la_phrase_en_cours() {
        let mut e = Ecoute::new(F, Sensibilite::Normale);
        assert_eq!(e.finir(), None);
        assert_eq!(e.maintenant(), 0);
        let son = avec_bruit(&[silence(990), voix(1000, 0.3)].concat(), |_| 0.0);
        let vu = e.recevoir(&son);
        assert_eq!(vu, [Entendu::Debut]);
        assert!(e.parle());
        assert_eq!(e.maintenant(), 1980, "la trame incomplète attend");
        let Some(Entendu::Phrase { son, fin }) = e.finir() else {
            panic!("une phrase en cours");
        };
        assert!(!e.parle());
        assert!(autour(fin, 1950, 90), "{fin}");
        // 450 ms avant le début repéré, puis tout.
        assert!((1000 * 16..1700 * 16).contains(&son.len()), "{}", son.len());
        assert_eq!(e.finir(), None);
    }

    #[test]
    fn la_frequence_du_micro_change_la_trame_pas_le_temps() {
        let mut e = Ecoute::new(48_000, Sensibilite::Normale);
        e.recevoir(&vec![0; 48_000]);
        assert_eq!(e.maintenant(), 990);
        // Le silence ne s'accumule pas.
        assert_eq!(e.son.len(), 450 * 48);
        assert!(e.niveaux.len() <= MEMOIRE);
    }
}
