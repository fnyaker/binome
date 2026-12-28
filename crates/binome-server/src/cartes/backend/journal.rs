//! Ce qu'écrit un back-end : les dernières lignes, bornées.

use std::collections::VecDeque;

/// Au plus 400 lignes et 64 Kio par carte.
const LIGNES_MAX: usize = 400;
const OCTETS_MAX: usize = 65_536;
/// Une ligne plus longue (4 Kio) est coupée.
const LIGNE_MAX: usize = 4_096;

#[derive(Default)]
pub(super) struct Journal {
    lignes: VecDeque<String>,
    octets: usize,
}

impl Journal {
    pub(super) fn ajouter(&mut self, ligne: &str) {
        let fin = ligne.floor_char_boundary(LIGNE_MAX);
        let mut ligne = ligne[..fin].to_string() + if fin < ligne.len() { "…" } else { "" };
        ligne.shrink_to_fit();
        self.octets += ligne.len();
        self.lignes.push_back(ligne);
        while self.lignes.len() > LIGNES_MAX || self.octets > OCTETS_MAX {
            let vieille = self.lignes.pop_front().unwrap_or_default();
            self.octets -= vieille.len();
        }
    }

    pub(super) fn texte(&self) -> String {
        self.lignes.iter().map(|l| format!("{l}\n")).collect()
    }

    /// Ses `n` dernières lignes.
    pub(super) fn fin(&self, n: usize) -> String {
        let debut = self.lignes.len().saturating_sub(n);
        let lignes: Vec<&str> = self.lignes.range(debut..).map(String::as_str).collect();
        lignes.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_journal_keeps_its_last_lines() {
        let mut j = Journal::default();
        assert_eq!((j.texte(), j.fin(3)), (String::new(), String::new()));
        for i in 0..=LIGNES_MAX {
            j.ajouter(&i.to_string());
        }
        assert_eq!(j.lignes.len(), LIGNES_MAX);
        assert!(j.texte().starts_with("1\n2\n") && j.texte().ends_with("400\n"));
        assert_eq!(j.fin(2), "399\n400");
    }

    #[test]
    fn a_long_line_is_cut_and_the_whole_stays_small() {
        let mut j = Journal::default();
        j.ajouter(&"a".repeat(LIGNE_MAX));
        assert_eq!(j.texte().len(), LIGNE_MAX + 1);
        j.ajouter(&("a".repeat(LIGNE_MAX - 1) + "é"));
        assert!(j.fin(1).ends_with("a…"));
        for _ in 0..100 {
            j.ajouter(&"b".repeat(LIGNE_MAX));
        }
        assert_eq!(j.lignes.len(), OCTETS_MAX / LIGNE_MAX);
        assert_eq!(j.octets, OCTETS_MAX);
    }
}
