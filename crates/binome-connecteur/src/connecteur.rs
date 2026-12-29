//! Côté machine : garde le lien avec le serveur, et le refait quand il tombe.

use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, watch};
use tokio::time::{Instant, sleep, timeout};
use tokio_util::sync::CancellationToken;

use crate::invitation::Code;
use crate::permis::Porte;
use crate::{
    Adieu, Adresse, Delais, Empreinte, Erreur, Fin, Identite, Invitation, Lien, Moyens, Permis,
    Refus, Result, Route, poignee, prive,
};

/// Ce que la machine garde sur son disque pour retrouver le serveur : sa clé
/// privée s'y trouve.
#[derive(Debug, Clone)]
pub struct Inscription {
    pub adresse: Adresse,
    pub serveur: Empreinte,
    pub nom: String,
    /// Une machine sans personne devant.
    pub worker: bool,
    pub(crate) identite: Identite,
    /// Tant que le serveur n'a pas dit oui.
    pub(crate) code: Option<Code>,
}

#[derive(Serialize, Deserialize)]
struct Garde {
    adresse: Adresse,
    serveur: Empreinte,
    nom: String,
    #[serde(default)]
    worker: bool,
    pem: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    code: Option<Code>,
}

impl Inscription {
    /// Une clé neuve à chaque invitation. `nom` : celui proposé au serveur.
    pub fn nouvelle(invitation: Invitation, nom: &str) -> Result<Self> {
        Ok(Self {
            adresse: invitation.adresse,
            serveur: invitation.serveur,
            nom: nom.into(),
            worker: false,
            identite: Identite::nouvelle()?,
            code: Some(invitation.code),
        })
    }

    /// Une invitation neuve du même serveur : `elle` revient avec sa clé, à la
    /// nouvelle adresse. `None` : un autre serveur, ou elle n'est jamais entrée.
    pub fn retrouvee(&self, elle: &Self) -> Option<Self> {
        (elle.confirmee() && elle.serveur == self.serveur).then(|| Self {
            adresse: self.adresse.clone(),
            ..elle.clone()
        })
    }

    /// Le serveur a déjà accepté cette machine.
    pub fn confirmee(&self) -> bool {
        self.code.is_none()
    }

    pub fn garder(&self, chemin: &Path) -> io::Result<()> {
        let garde = Garde {
            adresse: self.adresse.clone(),
            serveur: self.serveur,
            nom: self.nom.clone(),
            worker: self.worker,
            pem: self.identite.pem().into(),
            code: self.code.clone(),
        };
        prive::ecrire(chemin, &serde_json::to_vec_pretty(&garde)?)
    }

    pub fn lire(chemin: &Path) -> Result<Self> {
        let g: Garde = serde_json::from_slice(&std::fs::read(chemin)?)
            .map_err(|e| Erreur::Message(e.to_string()))?;
        Ok(Self {
            adresse: g.adresse,
            serveur: g.serveur,
            nom: g.nom,
            worker: g.worker,
            identite: Identite::depuis_pem(g.pem)?,
            code: g.code,
        })
    }
}

/// Pourquoi le connecteur n'essaie plus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arret {
    /// On le lui a demandé ici.
    Demande,
    /// Le serveur ne veut pas de cette machine.
    Refus(Refus),
    /// Un autre connecteur a pris sa place avec la même clé. S'obstiner ferait
    /// se couper l'un l'autre sans fin.
    Remplacee,
}

#[derive(Debug, Clone)]
pub enum Etat {
    /// Appelle le serveur.
    Appel,
    Relie(Lien),
    /// A échoué, ou a été coupé, et réessaiera.
    Attente(Arc<Erreur>),
    Arrete(Arret),
}

/// Lâcher le connecteur l'arrête, sans adieu.
#[derive(Debug)]
pub struct Connecteur {
    etat: watch::Receiver<Etat>,
    porte: Arc<Porte>,
    arret: CancellationToken,
    reveil: Arc<Notify>,
}

impl Drop for Connecteur {
    fn drop(&mut self) {
        self.arret.cancel();
    }
}

/// Deux fois plus long à chaque échec, avec une moitié au hasard : après une
/// panne, les machines ne rappellent pas toutes au même instant.
fn attente(essai: u32, hasard: u8, delais: &Delais) -> Duration {
    let entier = delais
        .essai_min
        .saturating_mul(2_u32.saturating_pow(essai))
        .min(delais.essai_max);
    entier / 2 + entier / 2 * u32::from(hasard) / 255
}

struct Boucle {
    chemin: PathBuf,
    moi: Inscription,
    moyens: Moyens,
    route: Box<dyn Route>,
    porte: Arc<Porte>,
    delais: Delais,
    etat: watch::Sender<Etat>,
    arret: CancellationToken,
    reveil: Arc<Notify>,
}

impl Boucle {
    async fn appeler(&mut self) -> Result<Lien> {
        let prise = timeout(self.delais.reponse, self.route.joindre(&self.moi.adresse))
            .await
            .map_err(|_| Erreur::Delai)??;
        let (_, lien) = poignee::se_presenter(
            prise,
            &self.moi,
            self.moyens,
            self.porte.clone(),
            self.delais,
        )
        .await?;
        if self.moi.code.take().is_some() {
            // Sans gravité : une machine déjà inscrite entre malgré son code.
            if let Err(e) = self.moi.garder(&self.chemin) {
                tracing::warn!("inscription non mise à jour : {e}");
            }
        }
        Ok(lien)
    }

    /// Un appel, et le lien jusqu'à sa fin. Rend la raison de s'arrêter, ou
    /// l'erreur et si le lien avait tenu.
    async fn tour(&mut self) -> Result<Arret, (Erreur, bool)> {
        self.etat.send_replace(Etat::Appel);
        let arret = self.arret.clone();
        let lien = match arret.run_until_cancelled(self.appeler()).await {
            None => return Ok(Arret::Demande),
            Some(Ok(lien)) => lien,
            Some(Err(Erreur::Refus(r))) if r.definitif() => return Ok(Arret::Refus(r)),
            Some(Err(e)) => return Err((e, false)),
        };
        let debut = Instant::now();
        self.etat.send_replace(Etat::Relie(lien.clone()));
        let fin = tokio::select! {
            f = lien.fin() => f,
            () = arret.cancelled() => {
                lien.fermer(Adieu::Arret);
                lien.fin().await;
                return Ok(Arret::Demande);
            }
        };
        match fin {
            Fin::Adieu(Adieu::Revoquee) => Ok(Arret::Refus(Refus::Revoquee)),
            Fin::Adieu(Adieu::Remplacee) => Ok(Arret::Remplacee),
            Fin::Silence => Err((Erreur::Delai, true)),
            Fin::Adieu(Adieu::Arret) | Fin::Coupee | Fin::Fermee => {
                // Un serveur qui accepte puis coupe aussitôt ne doit pas être
                // rappelé en rafale.
                Err((Erreur::Coupee, debut.elapsed() >= self.delais.silence))
            }
        }
    }

    async fn tourner(mut self) {
        let mut essai = 0;
        let raison = loop {
            let (erreur, tenu) = match self.tour().await {
                Ok(raison) => break raison,
                Err(e) => e,
            };
            if tenu {
                essai = 0;
            }
            tracing::info!("serveur Binome non joint : {erreur}");
            self.etat.send_replace(Etat::Attente(Arc::new(erreur)));
            let hasard = uuid::Uuid::new_v4().as_bytes()[0];
            tokio::select! {
                () = sleep(attente(essai, hasard, &self.delais)) => {}
                () = self.reveil.notified() => {}
                () = self.arret.cancelled() => break Arret::Demande,
            }
            essai = essai.saturating_add(1);
        };
        self.etat.send_replace(Etat::Arrete(raison));
    }
}

impl Connecteur {
    /// Lit l'[`Inscription`] gardée dans `chemin` et appelle le serveur, sans
    /// fin. `moyens` : ce que cette machine offre. `permis` : ce que le serveur peut ouvrir sur cette machine.
    pub fn lancer(
        chemin: PathBuf,
        route: impl Route,
        moyens: Moyens,
        permis: Permis,
        delais: Delais,
    ) -> Result<Self> {
        let moi = Inscription::lire(&chemin)?;
        let porte = Arc::new(Porte::nouvelle(permis));
        let (etat_tx, etat) = watch::channel(Etat::Appel);
        let (arret, reveil) = (CancellationToken::new(), Arc::new(Notify::new()));
        let boucle = Boucle {
            chemin,
            moi,
            moyens,
            route: Box::new(route),
            porte: porte.clone(),
            delais,
            etat: etat_tx,
            arret: arret.clone(),
            reveil: reveil.clone(),
        };
        tokio::spawn(boucle.tourner());
        Ok(Self {
            etat,
            porte,
            arret,
            reveil,
        })
    }

    /// Où en est la connexion, à suivre.
    pub fn etat(&self) -> watch::Receiver<Etat> {
        self.etat.clone()
    }

    /// Attend un lien vivant ; rien si le connecteur est arrêté.
    pub fn relie(&self) -> impl Future<Output = Option<Lien>> + Send + use<> {
        let mut etat = self.etat.clone();
        async move {
            let vu = etat
                .wait_for(|e| match e {
                    Etat::Relie(l) => l.fini().is_none(),
                    Etat::Arrete(_) => true,
                    Etat::Appel | Etat::Attente(_) => false,
                })
                .await;
            match vu.as_deref() {
                Ok(Etat::Relie(l)) => Some(l.clone()),
                _ => None,
            }
        }
    }

    /// Change ce que le serveur peut ouvrir ici, tout de suite : ce qui n'est
    /// plus permis est coupé.
    pub fn permettre(&self, permis: Permis) {
        self.porte.changer(permis);
    }

    /// N'attend pas la fin du délai, par exemple quand le réseau revient.
    pub fn reessayer(&self) {
        self.reveil.notify_one();
    }

    /// Dit adieu au serveur et s'arrête.
    pub async fn arreter(&self) {
        self.arret.cancel();
        let mut etat = self.etat.clone();
        let _ = etat.wait_for(|e| matches!(e, Etat::Arrete(_))).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_attente_double_jusqu_au_plafond() {
        let d = Delais::default();
        let ms = |essai, hasard| attente(essai, hasard, &d).as_millis();
        assert_eq!((ms(0, 0), ms(0, 255)), (500, 1_000));
        assert_eq!((ms(3, 0), ms(3, 255)), (4_000, 8_000));
        assert_eq!((ms(6, 0), ms(6, 255)), (30_000, 60_000));
        assert_eq!(ms(u32::MAX, 255), 60_000);
    }

    #[test]
    fn l_inscription_se_garde() {
        let d = tempfile::tempdir().unwrap();
        let chemin = d.path().join("machine.json");
        let mut i = Inscription::nouvelle(
            Invitation {
                adresse: "https://a.b".parse().unwrap(),
                serveur: Empreinte::de(b"s"),
                code: Code([3; 16]),
            },
            "PC",
        )
        .unwrap();
        assert!(!i.confirmee() && !i.worker);
        i.worker = true;
        i.garder(&chemin).unwrap();
        let mut relue = Inscription::lire(&chemin).unwrap();
        assert_eq!(relue.adresse, i.adresse);
        assert_eq!(relue.serveur, i.serveur);
        assert_eq!(relue.nom, "PC");
        assert_eq!(relue.identite.empreinte(), i.identite.empreinte());
        assert_eq!(relue.code, i.code);
        relue.code = None;
        relue.garder(&chemin).unwrap();
        let lue = Inscription::lire(&chemin).unwrap();
        assert!(lue.confirmee() && lue.worker);

        // Une invitation neuve garde la clé, sauf si elle vient d'ailleurs.
        i.adresse = "https://c.d".parse().unwrap();
        let elle = i.retrouvee(&lue).unwrap();
        assert_eq!(elle.adresse, i.adresse);
        assert_eq!(elle.identite.empreinte(), lue.identite.empreinte());
        assert!(elle.confirmee());
        assert!(lue.retrouvee(&i).is_none());
        i.serveur = Empreinte::de(b"autre");
        assert!(i.retrouvee(&lue).is_none());
        assert!(!std::fs::read_to_string(&chemin).unwrap().contains("code"));
    }
}
