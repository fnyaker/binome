//! Le calcul de Hublot, sans écran ni réseau (voir `docs/hublot.md`).
//!
//! Rien ici ne lit l'heure : elle arrive en paramètre, en millisecondes, d'une
//! horloge qui n'a qu'à avancer.

pub mod clavier;
pub mod gestes;
pub mod messages;
pub mod partage;
pub mod qualite;
pub mod touches;
pub mod trames;

/// Le début d'un texte reçu, pour le citer dans une erreur sans le renvoyer en
/// entier.
fn extrait(texte: &str) -> String {
    let mut debut: String = texte.chars().take(40).collect();
    if debut.len() < texte.len() {
        debut.push('…');
    }
    debut
}
