//! Les textes en dur du moteur (docs/langues.md) : les repérer, les mettre dans
//! `tr!`, et tenir les catalogues à jour. Partagé par `examples/textes.rs`, la
//! ligne de commande, et `tests/catalogues.rs`, le contrôle.

// Le contrôle n'ajoute rien.
#[cfg_attr(test, allow(dead_code))]
pub mod catalogue;
pub mod cles;
pub mod constantes;
#[cfg(test)]
mod essais;
/// La lecture d'une clé est celle des macros.
#[path = "../../binome-langue-macro/src/format.rs"]
#[allow(dead_code)]
mod format;
mod importer;
mod mots;
pub mod reperer;
