//! Se présenter : la machine dit qui elle est, le serveur dit oui ou non.
//! Rien d'autre ne s'ouvre avant.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::timeout;
use yamux::Mode;

use crate::connecteur::Inscription;
use crate::invitation::Code;
use crate::permis::Porte;
use crate::{Delais, Erreur, Lien, Moyens, Permis, Refus, Result, message, tls};

/// Change quand les deux bouts ne se comprendraient plus.
pub const VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
pub struct Bonjour {
    pub version: u32,
    #[serde(default)]
    pub nom: String,
    /// Personne n'est devant cette machine. Ne compte qu'à l'inscription.
    #[serde(default)]
    pub worker: bool,
    /// Pour s'inscrire, la première fois.
    #[serde(default)]
    pub code: Option<Code>,
    /// Ce que le serveur peut ouvrir sur la machine.
    #[serde(default)]
    pub permis: Permis,
    #[serde(default)]
    pub moyens: Moyens,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Accord {
    /// L'identifiant de la machine.
    pub machine: String,
    /// Ce que la machine peut ouvrir au serveur.
    pub permis: Permis,
}

/// Côté machine. Rend son identifiant et le lien.
pub async fn se_presenter<S>(
    prise: S,
    moi: &Inscription,
    moyens: Moyens,
    porte: Arc<Porte>,
    delais: Delais,
) -> Result<(String, Lien)>
where
    S: AsyncRead + AsyncWrite + Send + Unpin + 'static,
{
    let parler = async {
        let mut flux = tls::appeler(prise, &moi.identite, moi.serveur).await?;
        let mut annonce = porte.suivre();
        let bonjour = Bonjour {
            version: VERSION,
            nom: moi.nom.clone(),
            worker: moi.worker,
            code: moi.code.clone(),
            permis: annonce.borrow_and_update().clone(),
            moyens,
        };
        message::ecrire(&mut flux, &bonjour).await?;
        let accord = message::lire::<Result<Accord, Refus>, _>(&mut flux).await??;
        let lien = Lien::nouveau(flux, Mode::Client, porte, annonce, accord.permis, delais);
        Ok((accord.machine, lien))
    };
    timeout(delais.reponse, parler)
        .await
        .map_err(|_| Erreur::Delai)?
}
