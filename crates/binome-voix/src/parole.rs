//! Détection de la parole (activité vocale) et découpage en morceaux.
//!
//! Avant de transcrire, on garde la parole : un modèle à qui l'on donne du
//! silence invente du texte. Deux détecteurs : Silero VAD quand il est
//! installé (voir `transcription`), sinon l'énergie de chaque trame.

/// Une plage d'échantillons (à 16 kHz), `start` compris, `end` exclu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub start: usize,
    pub end: usize,
}

impl Segment {
    pub fn len(&self) -> usize {
        self.end - self.start
    }

    pub fn is_empty(&self) -> bool {
        self.end <= self.start
    }
}

/// Ce qui repère la parole dans un audio mono à 16 kHz.
pub trait SpeechDetector: Send {
    fn segments(&mut self, audio: &[f32]) -> Result<Vec<Segment>, String>;
}

/// Durée d'une trame.
const FRAME_MS: usize = 30;
/// Seuil au-dessus du bruit de fond.
const MARGIN_DB: f64 = 12.0;
/// Le seuil reste au moins à 6 dB sous la trame la plus forte : un
/// enregistrement où l'on parle tout le temps n'a pas de « bruit de fond ».
const PEAK_DB: f64 = 6.0;
/// Seuil minimal : en dessous, c'est du silence.
const FLOOR_DB: f64 = -50.0;
/// Durée minimale de parole.
const MIN_SPEECH_MS: usize = 250;
/// Un silence plus court est comblé.
const MIN_SILENCE_MS: usize = 300;
/// Marge gardée de chaque côté.
const PAD_MS: usize = 200;

/// Échantillons par milliseconde, à 16 kHz.
const PER_MS: usize = 16;

/// Échantillons à 16 kHz pour `ms` millisecondes.
const fn samples(ms: usize) -> usize {
    ms * PER_MS
}

/// Trames pour `ms` millisecondes, arrondi au-dessus.
const fn frames(ms: usize) -> usize {
    ms.div_ceil(FRAME_MS)
}

/// Détection par l'énergie des trames.
#[derive(Debug, Default, Clone, Copy)]
pub struct EnergyDetector;

/// Énergie d'une trame, en dB pleine échelle.
fn level_db(frame: &[f32]) -> f64 {
    let power = frame.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / frame.len() as f64;
    10.0 * (power + 1e-24).log10()
}

/// Une trame est de la parole si elle passe strictement le seuil.
fn is_speech(level: f64, threshold: f64) -> bool {
    level > threshold
}

impl SpeechDetector for EnergyDetector {
    fn segments(&mut self, audio: &[f32]) -> Result<Vec<Segment>, String> {
        let frame = samples(FRAME_MS);
        let levels: Vec<f64> = audio.chunks(frame).map(level_db).collect();
        let mut sorted = levels.clone();
        sorted.sort_by(f64::total_cmp);
        let (Some(&noise), Some(&peak)) = (sorted.get(sorted.len() / 10), sorted.last()) else {
            return Ok(Vec::new());
        };
        let threshold = (noise + MARGIN_DB).min(peak - PEAK_DB).max(FLOOR_DB);

        // Suites de trames de parole, en comblant les silences courts.
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for (i, _) in levels
            .iter()
            .enumerate()
            .filter(|(_, l)| is_speech(**l, threshold))
        {
            match runs.last_mut() {
                Some(run) if i - run.1 < frames(MIN_SILENCE_MS) => run.1 = i + 1,
                _ => runs.push((i, i + 1)),
            }
        }

        let mut out: Vec<Segment> = Vec::new();
        let pad = samples(PAD_MS);
        for (a, b) in runs
            .into_iter()
            .filter(|(a, b)| b - a >= frames(MIN_SPEECH_MS))
        {
            let start = (a * frame).saturating_sub(pad);
            let end = (b * frame + pad).min(audio.len());
            match out.last_mut() {
                // Les marges de deux segments se touchent : on les réunit.
                Some(last) if start <= last.end => last.end = end,
                _ => out.push(Segment { start, end }),
            }
        }
        Ok(out)
    }
}

/// Regroupe des segments en morceaux d'au plus `max` échantillons ; un segment
/// plus long est coupé.
pub fn chunks(segments: &[Segment], max: usize) -> Vec<Segment> {
    let mut out: Vec<Segment> = Vec::new();
    for s in segments {
        if let Some(last) = out.last_mut()
            && s.end - last.start <= max
        {
            last.end = s.end;
            continue;
        }
        let mut start = s.start;
        while s.end - start > max {
            out.push(Segment {
                start,
                end: start + max,
            });
            start += max;
        }
        out.push(Segment { start, end: s.end });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::RATE;
    use crate::audio::tests::sine;

    /// `parts` : (secondes, amplitude) mis bout à bout ; 0 pour du silence.
    fn audio(parts: &[(f64, f32)]) -> Vec<f32> {
        parts
            .iter()
            .flat_map(|&(s, a)| sine(220.0, RATE, s, a))
            .collect()
    }

    fn secs(s: Segment) -> (f64, f64) {
        (s.start as f64 / 16_000.0, s.end as f64 / 16_000.0)
    }

    fn close(got: (f64, f64), want: (f64, f64)) -> bool {
        (got.0 - want.0).abs() < 0.04 && (got.1 - want.1).abs() < 0.04
    }

    #[test]
    fn the_level_of_a_frame_is_in_decibels() {
        assert!((level_db(&[1.0; 480]) - 0.0).abs() < 1e-9);
        assert!((level_db(&[0.1; 480]) + 20.0).abs() < 1e-6);
        assert!((level_db(&[-0.01; 480]) + 40.0).abs() < 1e-6);
        assert!(level_db(&[0.0; 480]) < -100.0);
    }

    #[test]
    fn speech_is_found_with_its_margins() {
        let a = audio(&[(1.0, 0.0), (1.0, 0.3), (1.0, 0.0)]);
        let s = EnergyDetector.segments(&a).unwrap();
        assert_eq!(s.len(), 1, "{s:?}");
        assert!(close(secs(s[0]), (0.8, 2.2)), "{:?}", secs(s[0]));
        // Au début et à la fin, la marge s'arrête au bord.
        let a = audio(&[(1.0, 0.3), (0.5, 0.0)]);
        let s = EnergyDetector.segments(&a).unwrap();
        assert_eq!(s[0].start, 0);
        let a = audio(&[(0.5, 0.0), (1.0, 0.3)]);
        let s = EnergyDetector.segments(&a).unwrap();
        assert_eq!(s[0].end, a.len());
    }

    #[test]
    fn silence_and_short_noises_are_not_speech() {
        assert!(
            EnergyDetector
                .segments(&audio(&[(2.0, 0.0)]))
                .unwrap()
                .is_empty()
        );
        assert!(EnergyDetector.segments(&[]).unwrap().is_empty());
        assert!(EnergyDetector.segments(&[0.5; 100]).unwrap().is_empty());
        // Sous −50 dBFS : du silence, même seul.
        assert!(
            EnergyDetector
                .segments(&audio(&[(1.0, 0.002)]))
                .unwrap()
                .is_empty()
        );
        // Un claquement de 150 ms n'est pas de la parole ; 300 ms, si.
        let click = audio(&[(1.0, 0.0), (0.15, 0.5), (1.0, 0.0)]);
        assert!(EnergyDetector.segments(&click).unwrap().is_empty());
        let word = audio(&[(1.0, 0.0), (0.3, 0.5), (1.0, 0.0)]);
        assert_eq!(EnergyDetector.segments(&word).unwrap().len(), 1);
    }

    #[test]
    fn short_pauses_are_bridged_long_ones_split() {
        let a = audio(&[(1.0, 0.0), (1.0, 0.3), (0.2, 0.0), (1.0, 0.3), (1.0, 0.0)]);
        let s = EnergyDetector.segments(&a).unwrap();
        assert_eq!(s.len(), 1, "{s:?}");
        assert!(close(secs(s[0]), (0.8, 3.4)), "{:?}", secs(s[0]));
        let a = audio(&[(1.0, 0.0), (1.0, 0.3), (1.5, 0.0), (1.0, 0.3), (1.0, 0.0)]);
        let s = EnergyDetector.segments(&a).unwrap();
        assert_eq!(s.len(), 2, "{s:?}");
        assert!(close(secs(s[0]), (0.8, 2.2)), "{:?}", secs(s[0]));
        assert!(close(secs(s[1]), (3.3, 4.7)), "{:?}", secs(s[1]));
        // Une pause de 600 ms sépare les mots, mais leurs marges se touchent : un seul segment.
        let a = audio(&[(1.0, 0.0), (1.0, 0.3), (0.35, 0.0), (1.0, 0.3), (1.0, 0.0)]);
        assert_eq!(EnergyDetector.segments(&a).unwrap().len(), 1);
    }

    #[test]
    fn the_threshold_follows_the_background_noise() {
        // Bruit de fond à −23 dBFS, parole à −3 dBFS.
        let a = audio(&[(1.0, 0.1), (1.0, 1.0), (1.0, 0.1)]);
        let s = EnergyDetector.segments(&a).unwrap();
        assert_eq!(s.len(), 1);
        assert!(close(secs(s[0]), (0.8, 2.2)), "{:?}", secs(s[0]));
        // Seulement de la parole : tout est gardé.
        let a = audio(&[(2.0, 0.3)]);
        assert_eq!(
            EnergyDetector.segments(&a).unwrap(),
            [Segment {
                start: 0,
                end: a.len()
            }]
        );
        // Parole plus faible de 10 dB que le reste, sur du silence : elle compte aussi.
        let a = audio(&[(1.0, 0.0), (1.0, 0.1), (1.0, 0.3), (1.0, 0.0)]);
        let s = EnergyDetector.segments(&a).unwrap();
        assert!(close(secs(s[0]), (0.8, 3.2)), "{:?}", secs(s[0]));
    }

    /// Des trames entières : (nombre de trames, valeur constante).
    fn frames_of(parts: &[(usize, f32)]) -> Vec<f32> {
        parts
            .iter()
            .flat_map(|&(n, v)| vec![v; n * samples(FRAME_MS)])
            .collect()
    }

    #[test]
    fn the_background_noise_is_the_tenth_percentile() {
        // 5 % de silence, du bruit à −20 dBFS, de la parole à 0 dBFS : le bruit
        // de fond est celui du dixième centile, pas le silence.
        let pad = samples(PAD_MS);
        let f = samples(FRAME_MS);
        let a = frames_of(&[(5, 0.0), (45, 0.1), (20, 1.0), (30, 0.1)]);
        assert_eq!(
            EnergyDetector.segments(&a).unwrap(),
            [Segment {
                start: 50 * f - pad,
                end: 70 * f + pad
            }]
        );
    }

    #[test]
    fn a_frame_at_the_threshold_is_not_speech() {
        assert!(is_speech(-49.0, -50.0));
        assert!(!is_speech(-50.0, -50.0));
        assert!(!is_speech(-51.0, -50.0));
    }

    #[test]
    fn segments_end_exactly_on_their_frames() {
        let pad = samples(PAD_MS);
        let f = samples(FRAME_MS);
        let a = frames_of(&[(20, 0.0), (10, 0.3), (20, 0.0)]);
        assert_eq!(
            EnergyDetector.segments(&a).unwrap(),
            [Segment {
                start: 20 * f - pad,
                end: 30 * f + pad
            }]
        );
        // Une trame, puis 9 trames de silence (moins de 300 ms) : comblé.
        let a = frames_of(&[(20, 0.0), (1, 0.3), (9, 0.0), (8, 0.3), (20, 0.0)]);
        assert_eq!(
            EnergyDetector.segments(&a).unwrap(),
            [Segment {
                start: 20 * f - pad,
                end: 38 * f + pad
            }]
        );
        // 10 trames de silence (300 ms) : deux suites trop courtes, rien.
        let a = frames_of(&[(20, 0.0), (5, 0.3), (10, 0.0), (5, 0.3), (20, 0.0)]);
        assert!(EnergyDetector.segments(&a).unwrap().is_empty());
        let a = frames_of(&[(20, 0.0), (5, 0.3), (9, 0.0), (5, 0.3), (20, 0.0)]);
        assert_eq!(EnergyDetector.segments(&a).unwrap().len(), 1);
    }

    #[test]
    fn segments_are_grouped_into_chunks() {
        assert_eq!(
            chunks(
                &[
                    Segment { start: 20, end: 24 },
                    Segment { start: 25, end: 29 }
                ],
                10
            ),
            [Segment { start: 20, end: 29 }]
        );
        let seg = |a, b| Segment { start: a, end: b };
        assert!(chunks(&[], 10).is_empty());
        // Un multiple exact de `max` : pas de morceau vide à la fin.
        assert_eq!(chunks(&[seg(0, 20)], 10), [seg(0, 10), seg(10, 20)]);
        assert_eq!(chunks(&[seg(0, 4), seg(5, 9)], 10), [seg(0, 9)]);
        assert_eq!(chunks(&[seg(0, 4), seg(5, 10)], 10), [seg(0, 10)]);
        assert_eq!(
            chunks(&[seg(0, 4), seg(5, 11)], 10),
            [seg(0, 4), seg(5, 11)]
        );
        assert_eq!(
            chunks(&[seg(2, 25)], 10),
            [seg(2, 12), seg(12, 22), seg(22, 25)]
        );
        assert_eq!(
            chunks(&[seg(0, 3), seg(4, 30)], 10),
            [seg(0, 3), seg(4, 14), seg(14, 24), seg(24, 30)]
        );
        assert_eq!(seg(3, 7).len(), 4);
        assert!(seg(3, 3).is_empty());
        assert!(!seg(3, 4).is_empty());
        assert_eq!(samples(1000), RATE as usize);
        assert_eq!((samples(30), frames(250), frames(300)), (480, 9, 10));
    }
}
