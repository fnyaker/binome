//! Relie une machine (le PC de l'humain, un worker) au serveur Binome : le
//! transport seulement, voir `docs/connecteur.md`.
//!
//! La machine appelle le serveur, jamais l'inverse. Elle s'inscrit une fois
//! avec un code ([`Invitation`]), puis se présente avec sa propre clé
//! ([`Identite`]). Un [`Lien`] porte plusieurs [`Flux`] ; chaque bout ne laisse
//! ouvrir chez lui que ce que dit son [`Permis`].

mod accueil;
mod connecteur;
mod debit;
mod empreinte;
mod erreur;
mod fichiers;
mod flux;
mod identite;
mod invitation;
mod lien;
mod message;
mod permis;
mod poignee;
mod prive;
mod registre;
mod route;
#[cfg(test)]
#[path = "../tests/commun/surveiller.rs"]
mod surveiller;
mod tls;

pub use accueil::Accueil;
pub use connecteur::{Arret, Connecteur, Etat, Inscription};
pub use empreinte::Empreinte;
pub use erreur::{Erreur, Refus, RefusFichier, RefusFlux, Result};
pub use fichiers::{Annonce, FICHIER, Reception, Recu, envoyer, envoyer_jusqu_au_bout};
pub use flux::Flux;
pub use identite::Identite;
pub use invitation::{Adresse, Invitation};
pub use lien::{Adieu, Entete, Entrant, Fin, Lien};
pub use permis::{Conditions, Permis};
pub use registre::{Machine, Moyens, Registre};
pub use route::{CHEMIN, Prise, Route, RouteWeb, depuis_messages};

use std::time::Duration;

/// Les délais d'un lien. Les deux bouts prennent les mêmes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Delais {
    /// Entre deux signes de vie.
    pub battement: Duration,
    /// Sans rien recevoir pendant ce temps, l'autre bout est perdu.
    pub silence: Duration,
    /// Pour joindre, se présenter, ou ouvrir un flux.
    pub reponse: Duration,
    /// Avant le deuxième essai ; double ensuite à chaque échec.
    pub essai_min: Duration,
    pub essai_max: Duration,
}

impl Default for Delais {
    fn default() -> Self {
        Self {
            battement: Duration::from_secs(15),
            silence: Duration::from_secs(45),
            reponse: Duration::from_secs(10),
            essai_min: Duration::from_secs(1),
            essai_max: Duration::from_secs(60),
        }
    }
}
