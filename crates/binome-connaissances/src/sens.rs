//! Le sens d'un texte : un vecteur, comparé à un autre par produit scalaire.

/// La taille d'un vecteur.
pub const DIMENSIONS: usize = 384;

/// Un vecteur unitaire, chaque nombre sur 8 bits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vecteur(Vec<i8>);

impl Vecteur {
    /// `None` : pas la bonne taille, ou nul.
    pub fn de(v: &[f32]) -> Option<Vecteur> {
        let norme = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        if v.len() != DIMENSIONS || !norme.is_finite() || norme == 0.0 {
            return None;
        }
        Some(Vecteur(
            v.iter()
                .map(|x| (x / norme * 127.0).round() as i8)
                .collect(),
        ))
    }

    pub(crate) fn octets(&self) -> Vec<u8> {
        self.0.iter().map(|x| *x as u8).collect()
    }

    /// Leur proximité, de -1 à 1.
    pub fn cosinus(&self, autre: &Vecteur) -> f32 {
        self.proche(&autre.octets())
    }

    /// Sa proximité avec un vecteur rangé, de -1 à 1.
    pub(crate) fn proche(&self, octets: &[u8]) -> f32 {
        let s: i32 = self
            .0
            .iter()
            .zip(octets)
            .map(|(a, b)| i32::from(*a) * i32::from(*b as i8))
            .sum();
        s as f32 / (127.0 * 127.0)
    }
}

/// Ce qui calcule le sens ; plusieurs fils s'en servent à la fois.
pub trait Sens: Send + Sync {
    /// Le vecteur d'un passage, ou d'une question.
    fn vecteur(&self, texte: &str) -> Result<Vecteur, String>;
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Un vecteur dans une direction, un peu dans une autre.
    pub(crate) fn vers(i: usize, j: usize, part: f32) -> Vecteur {
        let mut v = vec![0.0; DIMENSIONS];
        v[i] = 1.0 - part;
        v[j] += part;
        Vecteur::de(&v).unwrap()
    }

    #[test]
    fn vectors_compare_by_direction() {
        let a = vers(0, 1, 0.0);
        assert!((a.proche(&a.octets()) - 1.0).abs() < 1e-6);
        assert_eq!(a.proche(&vers(1, 0, 0.0).octets()), 0.0);
        assert!((a.cosinus(&vers(0, 1, 0.5)) - 0.707).abs() < 0.01);
        let mut v = vec![0.0; DIMENSIONS];
        v[0] = -9.0;
        assert!((a.proche(&Vecteur::de(&v).unwrap().octets()) + 1.0).abs() < 1e-6);
        assert!((a.proche(&vers(0, 1, 0.5).octets()) - 0.707).abs() < 0.01);
        assert_eq!(Vecteur::de(&vec![0.0; DIMENSIONS]), None);
        assert_eq!(Vecteur::de(&[1.0]), None);
        assert_eq!(Vecteur::de(&vec![f32::NAN; DIMENSIONS]), None);
    }
}
