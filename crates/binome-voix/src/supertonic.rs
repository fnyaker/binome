//! Ce que Supertonic demande avant son calcul : un texte préparé caractère par
//! caractère (pas de phonèmes, donc pas d'espeak), le style d'une voix, la
//! taille du son. Le calcul lui-même est dans [`crate::moteurs`].

use std::path::Path;

use binome_langue::tr;
use serde::Deserialize;
use unicode_normalization::UnicodeNormalization;

use crate::nombres::en_lettres;

/// Les langues qu'il connaît.
const LANGUES: &[&str] = &[
    "ar", "bg", "cs", "da", "de", "el", "en", "es", "et", "fi", "fr", "hi", "hr", "hu", "id", "it",
    "ja", "ko", "lt", "lv", "nl", "pl", "pt", "ro", "ru", "sk", "sl", "sv", "tr", "uk", "vi",
];

/// La balise d'une langue ; `na` (« je ne sais pas ») pour `auto` et les
/// langues qu'il ne connaît pas.
fn balise(langue: &str) -> &str {
    if LANGUES.contains(&langue) {
        langue
    } else {
        "na"
    }
}

/// Des mots courants du français, et qu'une phrase anglaise n'a pas.
const MOTS: &[&str] = &[
    "les", "une", "est", "sont", "je", "tu", "et", "pas", "dans", "avec", "pour", "sur", "du",
    "aux", "le", "ce", "cette", "qui",
];

/// La phrase est sans doute en français : un mot courant, une élision, un
/// accent. `auto` suffit au modèle pour le reste.
pub(crate) fn francais(texte: &str) -> bool {
    let bas = texte.to_lowercase().replace('’', "'");
    // Ce que l'espagnol, l'allemand ou le portugais ont et pas lui.
    if bas.contains(['ñ', '¿', '¡', 'ã', 'õ', 'ß', 'ä', 'ö', 'ó', 'í', 'á']) {
        return false;
    }
    bas.contains(['é', 'è', 'ê', 'à', 'ç', 'ù', 'œ'])
        || bas
            .split(|c: char| !c.is_alphanumeric())
            .any(|m| MOTS.contains(&m))
}

/// Le texte tel que le modèle l'a appris : signes ramenés à ceux qu'il lit,
/// ponctuation collée, une ponctuation à la fin, entre deux balises de langue.
pub fn preparer(texte: &str, langue: &str) -> String {
    let langue = match langue {
        "auto" if francais(texte) => "fr",
        l => l,
    };
    let mut texte = match langue {
        "fr" => en_lettres(texte),
        _ => texte.to_string(),
    };
    // « oui » s'écrit "oui", sans les espaces du français.
    for espace in [' ', '\u{a0}', '\u{202f}'] {
        texte = texte
            .replace(&format!("«{espace}"), "\"")
            .replace(&format!("{espace}»"), "\"");
    }
    let mut brut = String::new();
    for c in texte.chars() {
        match c {
            '\u{2010}'..='\u{2015}' => brut.push('-'),
            '‘' | '’' | '´' | '`' => brut.push('\''),
            '«' | '»' | '“' | '”' | '„' => brut.push('"'),
            // Une balise du texte ne doit pas se confondre avec les nôtres.
            '<' | '>' | '_' | '[' | ']' | '{' | '}' | '|' | '\\' | '/' | '#' | '*' | '~' | '^'
            | '→' | '←' => brut.push(' '),
            c => brut.push(c),
        }
    }
    let mut propre = String::new();
    for mot in brut.split_whitespace() {
        // Le français met une espace avant « ! », pas le modèle.
        let colle = matches!(mot.chars().next(), Some(',' | '.' | '!' | '?' | ';' | ':'));
        if !propre.is_empty() && !colle {
            propre.push(' ');
        }
        propre.push_str(mot);
    }
    if !propre.ends_with(['.', '!', '?', ';', ':', ',', '"', '\'', ')', '…']) {
        propre.push('.');
    }
    let l = balise(langue);
    format!("<{l}>{}</{l}>", propre.nfkd().collect::<String>())
}

/// Les numéros des caractères ; ceux que le modèle ignore sont sautés.
pub fn indices(texte: &str, table: &[i64]) -> Vec<i64> {
    texte
        .chars()
        .filter_map(|c| table.get(c as usize).copied())
        .filter(|n| *n >= 0)
        .collect()
}

/// `tts.json`, ce qui nous en sert.
#[derive(Debug, Deserialize)]
pub struct Config {
    ae: Ae,
    ttl: Ttl,
}

#[derive(Debug, Deserialize)]
struct Ae {
    sample_rate: u32,
    base_chunk_size: usize,
}

#[derive(Debug, Deserialize)]
struct Ttl {
    chunk_compress_factor: usize,
    latent_dim: usize,
}

/// Durée maximale d'une phrase, en secondes : une durée folle du modèle ne
/// remplit pas la mémoire.
const DUREE_MAX: f32 = 60.0;

impl Config {
    pub fn frequence(&self) -> u32 {
        self.ae.sample_rate
    }

    /// Échantillons d'un son de `secondes`.
    pub fn longueur(&self, secondes: f32) -> usize {
        (secondes.clamp(0.1, DUREE_MAX) * self.ae.sample_rate as f32) as usize
    }

    /// Canaux et trames du son que le modèle débruite.
    pub fn latent(&self, longueur: usize) -> [usize; 2] {
        let trame = self.ae.base_chunk_size * self.ttl.chunk_compress_factor;
        [
            self.ttl.latent_dim * self.ttl.chunk_compress_factor,
            longueur.div_ceil(trame),
        ]
    }
}

pub fn lire_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let texte = std::fs::read(path).map_err(|e| format!("{} : {e}", path.display()))?;
    serde_json::from_slice(&texte).map_err(|e| format!("{} : {e}", path.display()))
}

/// Une partie du style d'une voix : sa forme et ses valeurs.
pub type Partie = (Vec<usize>, Vec<f32>);

#[derive(Deserialize)]
struct Composant {
    data: Vec<Vec<Vec<f32>>>,
    dims: Vec<usize>,
}

#[derive(Deserialize)]
struct Style {
    style_ttl: Composant,
    style_dp: Composant,
}

/// Le style de la voix `f1`… `m5` : pour le texte, puis pour la durée.
pub fn style(dossier: &Path, voix: &str) -> Result<(Partie, Partie), String> {
    let nom = format!("{}.json", voix.to_uppercase());
    let s: Style = lire_json(&dossier.join(&nom))?;
    let plat = |c: Composant| {
        let valeurs: Vec<f32> = c.data.into_iter().flatten().flatten().collect();
        if valeurs.len() != c.dims.iter().product::<usize>() {
            return Err(tr!(
                "voix {nom} abîmée : supprime le modèle et réinstalle-le"
            ));
        }
        Ok((c.dims, valeurs))
    };
    Ok((plat(s.style_ttl)?, plat(s.style_dp)?))
}

/// Du bruit gaussien, toujours le même : une phrase relue sonne pareil.
#[mutants::skip] // un autre bruit donne une autre lecture, tout aussi juste
pub fn bruit(n: usize) -> Vec<f32> {
    let mut graine = 0x9E37_79B9_7F4A_7C15_u64;
    let mut hasard = || {
        graine ^= graine << 13;
        graine ^= graine >> 7;
        graine ^= graine << 17;
        ((graine >> 11) as f64 / (1u64 << 53) as f64).max(1e-12)
    };
    (0..n)
        .map(|_| {
            let (a, b) = (hasard(), hasard());
            ((-2.0 * a.ln()).sqrt() * (std::f64::consts::TAU * b).cos()) as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_texte_est_ramene_a_ce_que_le_modele_lit() {
        assert_eq!(
            preparer("Prêt — «\u{a0}oui » !  C’est src/a_b", "fr"),
            format!("<fr>{}</fr>", "Pre\u{302}t - \"oui\"! C'est src a b.")
        );
        for fin in [".", "!", "?", ";", ":", ",", ")", "…"] {
            let t = preparer(&format!("Oui{fin}"), "fr");
            assert!(!t.contains(&format!("{fin}.<")), "{t}");
        }
        assert_eq!(preparer("<fr>x</fr>", "en"), "<en>fr x fr.</en>");
        assert_eq!(preparer("a", "auto"), "<na>a.</na>");
        assert_eq!(preparer("a", "zh"), "<na>a.</na>");
    }

    #[test]
    fn auto_reconnait_le_francais_et_ecrit_ses_nombres() {
        assert_eq!(
            preparer("Les 12 tests.", "auto"),
            "<fr>Les douze tests.</fr>"
        );
        for francais in ["Déjà 3", "Ça va", "C’est ici", "Je", "Tout EST là"] {
            assert!(preparer(francais, "auto").starts_with("<fr>"), "{francais}");
        }
        for autre in ["The 12 tests", "All done", "Está en el año", "Es ist für ß"] {
            assert!(preparer(autre, "auto").starts_with("<na>"), "{autre}");
        }
        assert_eq!(preparer("The 12 tests", "auto"), "<na>The 12 tests.</na>");
        // La langue choisie passe avant.
        assert_eq!(preparer("Les 12", "en"), "<en>Les 12.</en>");
    }

    #[test]
    fn un_caractere_inconnu_est_saute() {
        let mut table = vec![-1i64; 200];
        table['a' as usize] = 7;
        table['b' as usize] = 0;
        assert_eq!(indices("abc\u{4e00}a", &table), [7, 0, 7]);
    }

    fn config() -> Config {
        serde_json::from_value(serde_json::json!({
            "ae": { "sample_rate": 1000, "base_chunk_size": 10, "autre": 1 },
            "ttl": { "chunk_compress_factor": 6, "latent_dim": 24 }
        }))
        .unwrap()
    }

    #[test]
    fn la_duree_donne_la_taille_du_son() {
        let c = config();
        assert_eq!(c.frequence(), 1000);
        assert_eq!(c.longueur(1.5), 1500);
        assert_eq!(c.longueur(0.0), 100);
        assert_eq!(c.longueur(1e9), 60_000);
        assert_eq!(c.latent(120), [144, 2]);
        assert_eq!(c.latent(121), [144, 3]);
    }

    #[test]
    fn le_style_d_une_voix_se_lit_ou_dit_pourquoi_non() {
        let d = tempfile::tempdir().unwrap();
        let ecrire = |dims: [usize; 3]| {
            let c = serde_json::json!({ "data": [[[1.0, 2.0], [3.0, 4.0]]], "dims": dims, "type": "f" });
            let s = serde_json::json!({ "style_ttl": c, "style_dp": c });
            std::fs::write(d.path().join("F1.json"), s.to_string()).unwrap();
        };
        ecrire([1, 2, 2]);
        let (texte, duree) = style(d.path(), "f1").unwrap();
        assert_eq!(texte, (vec![1, 2, 2], vec![1.0, 2.0, 3.0, 4.0]));
        assert_eq!(duree, texte);
        ecrire([1, 2, 3]);
        assert!(style(d.path(), "f1").unwrap_err().contains("abîmée"));
        assert!(style(d.path(), "m9").unwrap_err().contains("M9.json"));
        std::fs::write(d.path().join("M9.json"), "{").unwrap();
        assert!(style(d.path(), "m9").unwrap_err().contains("M9.json"));
    }

    #[test]
    fn le_bruit_est_centre_et_reproductible() {
        let b = bruit(20_000);
        let moyenne = b.iter().sum::<f32>() / b.len() as f32;
        let variance = b.iter().map(|x| x * x).sum::<f32>() / b.len() as f32;
        assert!(moyenne.abs() < 0.05, "{moyenne}");
        assert!((variance - 1.0).abs() < 0.05, "{variance}");
        assert_eq!(b, bruit(20_000));
    }
}
