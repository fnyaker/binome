//! Les connaissances d'un projet (docs/connaissances.md) : découper des textes
//! en passages, les ranger dans un index, et retrouver ceux qui répondent à
//! une question, par les mots et par le sens. Rien ici ne sait d'où vient un
//! texte ni qui le demande : le serveur donne les sources et les portées.

pub mod classement;
pub mod decoupe;
pub mod extrait;
#[cfg(feature = "granite")]
pub mod granite;
pub mod index;
pub mod mots;
pub mod sens;
