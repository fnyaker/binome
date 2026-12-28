//! Préparation de l'audio : le navigateur envoie un WAV à sa fréquence (souvent
//! 48 kHz), les moteurs veulent du PCM mono à 16 kHz.

use std::io::Cursor;

use binome_langue::tr;

/// Un WAV mono, 16 bits.
pub fn encoder_wav(frequence: u32, son: &[i16]) -> Vec<u8> {
    let taille = 2 * son.len() as u32;
    let mut b = Vec::with_capacity(44 + taille as usize);
    b.extend(b"RIFF");
    b.extend((36 + taille).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(frequence.to_le_bytes());
    b.extend((frequence * 2).to_le_bytes());
    b.extend(2u16.to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend(taille.to_le_bytes());
    b.extend(son.iter().flat_map(|v| v.to_le_bytes()));
    b
}

/// Fréquence des moteurs de transcription.
pub const RATE: u32 = 16_000;

/// Durée maximale d'un enregistrement, en secondes.
pub const MAX_SECONDS: u32 = 600;

/// Demi-largeur du filtre de rééchantillonnage, en échantillons de sortie.
const HALF_TAPS: f64 = 16.0;

/// Part de la bande passante gardée sous la fréquence de Nyquist de sortie.
const PASSBAND: f64 = 0.95;

#[derive(Debug, Clone, PartialEq)]
pub struct Audio {
    pub rate: u32,
    pub channels: u16,
    /// Échantillons entrelacés, entre -1 et 1.
    pub samples: Vec<f32>,
}

impl Audio {
    /// Durée en secondes.
    pub fn duration(&self) -> f64 {
        self.samples.len() as f64 / self.channels as f64 / self.rate as f64
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioError {
    /// Pas un WAV lisible.
    Unreadable(String),
    /// Plus long que [`MAX_SECONDS`].
    TooLong,
}

impl std::fmt::Display for AudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AudioError::Unreadable(e) => write!(f, "{}", tr!("audio illisible : {e}")),
            AudioError::TooLong => write!(
                f,
                "{}",
                tr!("enregistrement trop long ({MAX_SECONDS} s au plus)")
            ),
        }
    }
}

/// Lit un WAV PCM (entiers de 8 à 32 bits, ou flottants 32 bits).
pub fn decode_wav(bytes: &[u8]) -> Result<Audio, AudioError> {
    let unreadable = |e: hound::Error| AudioError::Unreadable(e.to_string());
    let reader = hound::WavReader::new(Cursor::new(bytes)).map_err(unreadable)?;
    let spec = reader.spec();
    if reader.duration() > MAX_SECONDS * spec.sample_rate {
        return Err(AudioError::TooLong);
    }
    let samples = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .into_samples::<f32>()
            .collect::<Result<Vec<_>, _>>()
            .map_err(unreadable)?,
        hound::SampleFormat::Int => {
            let scale = (1u64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .into_samples::<i32>()
                .map(|s| s.map(|v| v as f32 / scale))
                .collect::<Result<Vec<_>, _>>()
                .map_err(unreadable)?
        }
    };
    Ok(Audio {
        rate: spec.sample_rate,
        channels: spec.channels,
        samples,
    })
}

/// La moyenne des canaux.
pub fn to_mono(audio: &Audio) -> Vec<f32> {
    let n = audio.channels as usize;
    audio
        .samples
        .chunks(n)
        .map(|frame| frame.iter().sum::<f32>() / n as f32)
        .collect()
}

/// Rééchantillonne `input` de `from` à `to` Hz : sinus cardinal fenêtré
/// (Hann), coupé sous la plus basse des deux fréquences de Nyquist.
pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to {
        return input.to_vec();
    }
    let ratio = to as f64 / from as f64;
    // En entiers, arrondi au plus proche.
    let len = ((input.len() as u64 * to as u64 + from as u64 / 2) / from as u64) as usize;
    // Coupure, en fraction de la fréquence d'échantillonnage d'entrée.
    let cutoff = ratio.min(1.0) * PASSBAND;
    // Demi-largeur du filtre, en échantillons d'entrée.
    let half = HALF_TAPS / ratio.min(1.0);
    let last = input.len() as isize - 1;
    (0..len)
        .map(|n| {
            let t = n as f64 / ratio;
            let (mut acc, mut norm) = (0.0, 0.0);
            for k in window(t, half, last) {
                let x = t - k as f64;
                let w = sinc(cutoff * x) * hann(x / half);
                acc += input[k as usize] as f64 * w;
                norm += w;
            }
            // Normaliser par la somme des poids garde un signal constant
            // constant, jusqu'aux bords.
            (acc / norm) as f32
        })
        .collect()
}

/// Les échantillons d'entrée sous la fenêtre de demi-largeur `half` centrée
/// en `t`, sans sortir de `0..=last`.
fn window(t: f64, half: f64, last: isize) -> std::ops::RangeInclusive<isize> {
    let first = ((t - half).ceil() as isize).max(0);
    let end = ((t + half).floor() as isize).min(last);
    first..=end
}

fn sinc(x: f64) -> f64 {
    if x == 0.0 {
        1.0
    } else {
        let px = std::f64::consts::PI * x;
        px.sin() / px
    }
}

/// Fenêtre de Hann sur [-1, 1].
fn hann(u: f64) -> f64 {
    0.5 * (1.0 + (std::f64::consts::PI * u).cos())
}

/// Un WAV prêt pour les moteurs : mono, 16 kHz.
pub fn prepare(bytes: &[u8]) -> Result<Vec<f32>, AudioError> {
    let audio = decode_wav(bytes)?;
    Ok(resample(&to_mono(&audio), audio.rate, RATE))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Un WAV en mémoire.
    pub(crate) fn wav(
        rate: u32,
        channels: u16,
        bits: u16,
        float: bool,
        samples: &[f32],
    ) -> Vec<u8> {
        let spec = hound::WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: bits,
            sample_format: if float {
                hound::SampleFormat::Float
            } else {
                hound::SampleFormat::Int
            },
        };
        let mut out = Cursor::new(Vec::new());
        let mut w = hound::WavWriter::new(&mut out, spec).unwrap();
        for &s in samples {
            if float {
                w.write_sample(s).unwrap();
            } else {
                let max = (1i64 << (bits - 1)) as f32 - 1.0;
                w.write_sample((s * max).round() as i32).unwrap();
            }
        }
        w.finalize().unwrap();
        out.into_inner()
    }

    pub(crate) fn sine(freq: f64, rate: u32, seconds: f64, amp: f32) -> Vec<f32> {
        let n = (rate as f64 * seconds) as usize;
        (0..n)
            .map(|i| {
                amp * (2.0 * std::f64::consts::PI * freq * i as f64 / rate as f64).sin() as f32
            })
            .collect()
    }

    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }

    /// Amplitude de la composante à `freq` (projection sur sinus et cosinus).
    fn component(x: &[f32], freq: f64, rate: u32) -> f64 {
        let (mut s, mut c) = (0.0, 0.0);
        for (i, &v) in x.iter().enumerate() {
            let a = 2.0 * std::f64::consts::PI * freq * i as f64 / rate as f64;
            s += v as f64 * a.sin();
            c += v as f64 * a.cos();
        }
        2.0 * (s * s + c * c).sqrt() / x.len() as f64
    }

    #[test]
    fn un_wav_ecrit_se_relit() {
        let son = [0i16, 16_384, -32_768, 1];
        let b = encoder_wav(48_000, &son);
        assert_eq!(b.len(), 52);
        assert_eq!(b[4..8], 44u32.to_le_bytes(), "taille du RIFF");
        assert_eq!(b[28..32], 96_000u32.to_le_bytes(), "octets par seconde");
        let relu = decode_wav(&b).unwrap();
        assert_eq!(relu.rate, 48_000);
        assert_eq!(to_mono(&relu)[..3], [0.0, 0.5, -1.0]);
        assert_eq!(to_mono(&relu).len(), 4);
    }

    #[test]
    fn reads_every_pcm_depth_and_floats() {
        let samples = [0.0, 0.5, -0.5, 0.25];
        for bits in [8, 16, 24, 32] {
            let a = decode_wav(&wav(8000, 1, bits, false, &samples)).unwrap();
            assert_eq!((a.rate, a.channels), (8000, 1));
            for (got, want) in a.samples.iter().zip(samples) {
                assert!(
                    (got - want).abs() < 0.01,
                    "{bits} bits : {got} au lieu de {want}"
                );
            }
        }
        let a = decode_wav(&wav(44_100, 2, 32, true, &samples)).unwrap();
        assert_eq!(a.samples, samples);
        assert_eq!((a.rate, a.channels), (44_100, 2));
        assert_eq!(a.duration(), 2.0 / 44_100.0);
        // Un entier 16 bits vaut bien sa fraction de 32768.
        let a = decode_wav(&wav(8000, 1, 16, false, &[1.0])).unwrap();
        assert!((a.samples[0] - 32767.0 / 32768.0).abs() < 1e-6);
    }

    #[test]
    fn refuses_what_is_not_a_short_wav() {
        assert!(matches!(
            decode_wav(b"pas un wav"),
            Err(AudioError::Unreadable(_))
        ));
        assert!(matches!(decode_wav(&[]), Err(AudioError::Unreadable(_))));
        let long = vec![0.0; (MAX_SECONDS as usize + 1) * 100];
        assert_eq!(
            decode_wav(&wav(100, 1, 8, false, &long)),
            Err(AudioError::TooLong)
        );
        let ok = vec![0.0; MAX_SECONDS as usize * 100];
        assert!(decode_wav(&wav(100, 1, 8, false, &ok)).is_ok());
        // En stéréo, la durée compte les trames, pas les échantillons.
        assert!(decode_wav(&wav(100, 2, 8, false, &[0.0; 1_000 * 2])).is_ok());
        assert_eq!(
            AudioError::TooLong.to_string(),
            "enregistrement trop long (600 s au plus)"
        );
        assert!(
            AudioError::Unreadable("x".into())
                .to_string()
                .starts_with("audio illisible")
        );
    }

    #[test]
    fn channels_are_averaged() {
        let a = Audio {
            rate: 8000,
            channels: 2,
            samples: vec![1.0, 0.0, 0.5, 0.5, -1.0, 0.0],
        };
        assert_eq!(to_mono(&a), [0.5, 0.5, -0.5]);
        let mono = Audio {
            channels: 1,
            ..a.clone()
        };
        assert_eq!(to_mono(&mono), a.samples);
        let three = Audio {
            channels: 3,
            samples: vec![0.3, 0.6, 0.9],
            ..a
        };
        assert!((to_mono(&three)[0] - 0.6).abs() < 1e-6);
    }

    #[test]
    fn resampling_keeps_the_length_and_the_content() {
        let x = sine(1000.0, 48_000, 0.1, 0.5);
        assert_eq!(resample(&x, 48_000, 48_000), x);
        assert!(resample(&[], 48_000, 16_000).is_empty());

        let y = resample(&x, 48_000, 16_000);
        assert_eq!(y.len(), 1600);
        let mid = &y[100..1500];
        assert!((component(mid, 1000.0, 16_000) - 0.5).abs() < 0.01);
        assert!((rms(mid) - 0.5 / 2f64.sqrt()).abs() < 0.01);

        // Vers le haut aussi : 8 kHz → 16 kHz.
        let x = sine(1000.0, 8000, 0.1, 0.5);
        let y = resample(&x, 8000, 16_000);
        assert_eq!(y.len(), 1600);
        assert!((component(&y[100..1500], 1000.0, 16_000) - 0.5).abs() < 0.01);
        // 44,1 kHz : la longueur est arrondie.
        assert_eq!(resample(&vec![0.0; 441], 44_100, 16_000).len(), 160);
        assert_eq!(resample(&vec![0.0; 449], 44_100, 16_000).len(), 163);
        assert_eq!(resample(&vec![0.0; 447], 44_100, 16_000).len(), 162);
    }

    #[test]
    fn the_window_covers_the_filter_and_stays_inside() {
        assert_eq!(window(10.0, 3.0, 100), 7..=13);
        assert_eq!(window(10.5, 3.0, 100), 8..=13);
        assert_eq!(window(1.0, 3.0, 100), 0..=4);
        assert_eq!(window(99.0, 3.0, 100), 96..=100);
    }

    #[test]
    fn resampling_removes_what_cannot_be_kept() {
        // 12 kHz n'existe pas à 16 kHz (Nyquist : 8 kHz) : filtré, pas replié à 4 kHz.
        let x = sine(12_000.0, 48_000, 0.1, 0.5);
        let y = resample(&x, 48_000, 16_000);
        assert!(rms(&y[100..1500]) < 0.001, "{}", rms(&y[100..1500]));
        // Juste au-dessus de 8 kHz aussi : la bande passante (95 % de Nyquist),
        // la fenêtre de Hann et la largeur du filtre coupent net.
        for (freq, max) in [(8500.0, 0.01), (9000.0, 0.001)] {
            let y = resample(&sine(freq, 48_000, 0.1, 0.5), 48_000, 16_000);
            assert!(
                rms(&y[100..1500]) < max,
                "{freq} Hz : {}",
                rms(&y[100..1500])
            );
        }
        let x = sine(10_000.0, 48_000, 0.1, 0.5);
        let y = resample(&x, 48_000, 16_000);
        assert!(rms(&y[100..1500]) < 0.001, "{}", rms(&y[100..1500]));
        // 7 kHz passe encore.
        let x = sine(7000.0, 48_000, 0.1, 0.5);
        let y = resample(&x, 48_000, 16_000);
        assert!(component(&y[100..1500], 7000.0, 16_000) > 0.45);
    }

    #[test]
    fn a_constant_stays_constant_up_to_the_edges() {
        let y = resample(&[0.25; 4800], 48_000, 16_000);
        assert!(y.iter().all(|v| (v - 0.25).abs() < 1e-4), "{:?}", &y[..4]);
        let y = resample(&[0.25; 100], 8000, 16_000);
        assert!(y.iter().all(|v| (v - 0.25).abs() < 1e-4));
    }

    #[test]
    fn a_wav_is_prepared_for_the_engines() {
        let stereo: Vec<f32> = sine(440.0, 48_000, 0.25, 0.4)
            .into_iter()
            .flat_map(|v| [v, v])
            .collect();
        let y = prepare(&wav(48_000, 2, 16, false, &stereo)).unwrap();
        assert_eq!(y.len(), 4000);
        assert!((component(&y[200..3800], 440.0, 16_000) - 0.4).abs() < 0.01);
        assert!(prepare(b"x").is_err());
    }
}
