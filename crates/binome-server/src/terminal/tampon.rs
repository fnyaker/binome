//! Ce qu'un terminal a écrit, à redonner à une page qui se recharge.

use std::collections::VecDeque;

/// Ce qu'on en garde : 1 Mio.
pub(super) const GARDE: usize = 1_048_576;
/// Ce qu'on en envoie d'un coup.
const MORCEAU: usize = 65_536;

/// La fin d'une sortie. Une place y est un nombre d'octets depuis le début.
#[derive(Default)]
pub(super) struct Tampon {
    octets: VecDeque<u8>,
    /// Ceux du début, oubliés.
    oublies: u64,
}

impl Tampon {
    pub(super) fn ajouter(&mut self, nouveaux: &[u8], garde: usize) {
        self.octets.extend(nouveaux);
        let trop = self.octets.len().saturating_sub(garde);
        self.octets.drain(..trop);
        self.oublies += trop as u64;
    }

    /// Ce qui suit la place `depuis`, avec la place où reprendre ; `None` :
    /// rien de neuf. Une place oubliée reprend au plus ancien.
    pub(super) fn suite(&self, depuis: u64) -> Option<(Vec<u8>, u64)> {
        let saut = usize::try_from(depuis.saturating_sub(self.oublies)).ok()?;
        let suite: Vec<u8> = self
            .octets
            .iter()
            .skip(saut)
            .take(MORCEAU)
            .copied()
            .collect();
        let place = depuis.max(self.oublies) + suite.len() as u64;
        (!suite.is_empty()).then_some((suite, place))
    }

    /// Ce qui était à cette place n'y est plus : il faut tout redessiner.
    pub(super) fn perdu(&self, depuis: u64) -> bool {
        depuis < self.oublies
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_catches_up_and_knows_what_it_lost() {
        let mut t = Tampon::default();
        assert_eq!(t.suite(0), None);
        t.ajouter(b"bonjour", 10);
        assert_eq!(t.suite(0), Some((b"bonjour".to_vec(), 7)));
        assert_eq!(t.suite(3), Some((b"jour".to_vec(), 7)));
        assert_eq!(t.suite(7), None);
        assert!(!t.perdu(0));
        t.ajouter(b" Ada", 10);
        assert!(t.perdu(0) && !t.perdu(1));
        assert_eq!(t.suite(0), Some((b"onjour Ada".to_vec(), 11)));
        assert_eq!(t.suite(8), Some((b"Ada".to_vec(), 11)));
        assert_eq!(t.suite(11), None);
    }

    #[test]
    fn a_long_output_leaves_in_pieces() {
        let mut t = Tampon::default();
        t.ajouter(&vec![b'a'; MORCEAU + 5], GARDE);
        let (premier, place) = t.suite(0).unwrap();
        assert_eq!((premier.len(), place), (MORCEAU, MORCEAU as u64));
        let (second, place) = t.suite(place).unwrap();
        assert_eq!((second.len(), place), (5, MORCEAU as u64 + 5));
        assert_eq!((GARDE, MORCEAU), (1 << 20, 1 << 16));
    }
}
