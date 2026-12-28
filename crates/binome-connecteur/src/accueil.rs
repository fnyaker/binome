//! Côté serveur : inscrit les machines, les reconnaît, garde leurs liens.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::sync::{Semaphore, watch};
use tokio::task::spawn_blocking;
use tokio::time::timeout;
use yamux::Mode;

use crate::permis::Porte;
use crate::poignee::{Accord, Bonjour, VERSION};
use crate::{
    Adieu, Adresse, Delais, Erreur, Identite, Invitation, Lien, Machine, Permis, Refus, Registre,
    Result, message, tls,
};

/// Machines qui se présentent en même temps. Au-delà, elles réessaieront.
const POIGNEES_MAX: usize = 32;

type Vivants = HashMap<String, (u64, Lien)>;

#[derive(Debug)]
pub struct Accueil {
    identite: Identite,
    registre: Arc<Registre>,
    porte: Arc<Porte>,
    delais: Delais,
    poignees: Semaphore,
    numero: AtomicU64,
    vivants: watch::Sender<Vivants>,
}

impl Accueil {
    /// `permis` : ce que toute machine inscrite peut ouvrir au serveur.
    pub fn nouveau(
        identite: Identite,
        registre: Registre,
        permis: Permis,
        delais: Delais,
    ) -> Arc<Self> {
        Arc::new(Self {
            identite,
            registre: Arc::new(registre),
            porte: Arc::new(Porte::nouvelle(permis)),
            delais,
            poignees: Semaphore::new(POIGNEES_MAX),
            numero: AtomicU64::new(0),
            vivants: watch::Sender::default(),
        })
    }

    /// Une invitation pour une seule machine, bonne pendant `duree`.
    pub fn inviter(&self, adresse: Adresse, duree: Duration) -> Result<Invitation> {
        Ok(Invitation {
            adresse,
            serveur: self.identite.empreinte(),
            code: self.registre.code(duree)?,
        })
    }

    pub fn machines(&self) -> Vec<Machine> {
        self.registre.machines()
    }

    /// Le lien d'une machine, si elle est là.
    pub fn lien(&self, id: &str) -> Option<Lien> {
        self.vivants.borrow().get(id).map(|(_, l)| l.clone())
    }

    /// Attend que la machine soit là.
    pub async fn attendre(&self, id: &str) -> Lien {
        let mut vivants = self.vivants.subscribe();
        let la = vivants.wait_for(|v| v.contains_key(id)).await;
        la.expect("l'accueil garde l'autre bout")[id].1.clone()
    }

    /// Prévient quand une machine arrive ou part.
    pub fn suivre(&self) -> impl Future<Output = ()> + Send + use<> {
        let mut vivants = self.vivants.subscribe();
        async move {
            let _ = vivants.changed().await;
        }
    }

    /// Change ce que les machines peuvent ouvrir au serveur.
    pub fn permettre(&self, permis: Permis) {
        self.porte.changer(permis);
    }

    /// Reçoit une machine qui appelle, et l'ajoute aux présentes.
    pub async fn recevoir<S>(self: &Arc<Self>, prise: S) -> Result<(Machine, Lien)>
    where
        S: AsyncRead + AsyncWrite + Send + Unpin + 'static,
    {
        let _place = self
            .poignees
            .try_acquire()
            .map_err(|_| Refus::Indisponible)?;
        let (machine, lien) = timeout(self.delais.reponse, self.saluer(prise))
            .await
            .map_err(|_| Erreur::Delai)??;
        self.installer(&machine, &lien)?;
        Ok((machine, lien))
    }

    async fn saluer<S>(&self, prise: S) -> Result<(Machine, Lien)>
    where
        S: AsyncRead + AsyncWrite + Send + Unpin + 'static,
    {
        let (empreinte, mut flux) = tls::repondre(prise, &self.identite).await?;
        let Bonjour {
            version,
            nom,
            worker,
            code,
            permis,
            moyens,
        } = message::lire(&mut flux).await?;
        let avis = if version == VERSION {
            let registre = self.registre.clone();
            spawn_blocking(move || {
                registre.presenter(empreinte, (&nom, worker), code.as_ref(), moyens)
            })
            .await
            .unwrap_or(Err(Refus::Indisponible))
        } else {
            Err(Refus::Version)
        };
        let mut annonce = self.porte.suivre();
        let reponse = avis.as_ref().map_err(|r| *r).map(|m| Accord {
            machine: m.id.clone(),
            permis: annonce.borrow_and_update().clone(),
        });
        message::ecrire(&mut flux, &reponse).await?;
        let machine = match avis {
            Ok(m) => m,
            Err(refus) => {
                let _ = flux.shutdown().await;
                return Err(refus.into());
            }
        };
        let porte = self.porte.clone();
        let lien = Lien::nouveau(flux, Mode::Server, porte, annonce, permis, self.delais);
        Ok((machine, lien))
    }

    /// Une seule connexion par machine : la nouvelle remplace l'ancienne, que
    /// le serveur croit parfois encore là après une coupure.
    fn installer(self: &Arc<Self>, machine: &Machine, lien: &Lien) -> Result<()> {
        let numero = self.numero.fetch_add(1, Ordering::Relaxed);
        let mut active = false;
        self.vivants.send_if_modified(|v| {
            // Sous le même verrou que la révocation : elle a pu passer
            // pendant que la machine se présentait.
            active = self.registre.active(&machine.id);
            if active && let Some((_, vieux)) = v.insert(machine.id.clone(), (numero, lien.clone()))
            {
                vieux.fermer(Adieu::Remplacee);
            }
            active
        });
        if !active {
            lien.fermer(Adieu::Revoquee);
            return Err(Refus::Revoquee.into());
        }
        let (moi, id, fin) = (Arc::downgrade(self), machine.id.clone(), lien.fin());
        tokio::spawn(async move {
            fin.await;
            let Some(moi) = moi.upgrade() else { return };
            let parti = moi.vivants.send_if_modified(|v| {
                let le_sien = v.get(&id).is_some_and(|(n, _)| *n == numero);
                if le_sien {
                    v.remove(&id);
                }
                le_sien
            });
            if parti {
                let registre = moi.registre.clone();
                if let Ok(Err(e)) = spawn_blocking(move || registre.vue(&id)).await {
                    tracing::warn!("date de départ d'une machine non gardée : {e}");
                }
            }
        });
        Ok(())
    }

    /// Retire une machine et la coupe aussitôt. Faux si elle n'est pas inscrite.
    pub async fn revoquer(&self, id: &str) -> Result<bool> {
        let (registre, le_sien) = (self.registre.clone(), id.to_owned());
        let faite = spawn_blocking(move || registre.revoquer(&le_sien))
            .await
            .map_err(|e| Erreur::Io(e.into()))?;
        self.vivants.send_if_modified(|v| match v.remove(id) {
            Some((_, lien)) => {
                lien.fermer(Adieu::Revoquee);
                true
            }
            None => false,
        });
        Ok(faite?)
    }

    /// Le serveur s'arrête : les machines le sauront, et rappelleront.
    pub async fn fermer(&self) {
        let liens: Vec<Lien> = self
            .vivants
            .borrow()
            .values()
            .map(|(_, l)| l.clone())
            .collect();
        for l in &liens {
            l.fermer(Adieu::Arret);
        }
        for l in liens {
            l.fin().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Moyens;
    use tokio::io::duplex;

    /// Un connecteur trop vieux ou trop neuf l'apprend, et n'use pas son code.
    #[tokio::test]
    async fn une_autre_version_est_refusee() {
        let d = tempfile::tempdir().unwrap();
        let serveur = Accueil::nouveau(
            Identite::nouvelle().unwrap(),
            Registre::ouvrir(d.path().join("machines.json")).unwrap(),
            Permis::default(),
            Delais::default(),
        );
        let adresse: Adresse = "https://a.b".parse().unwrap();
        let invitation = serveur.inviter(adresse, Duration::from_secs(60)).unwrap();
        let moi = Identite::nouvelle().unwrap();
        let essayer = async |version| {
            let (ici, la_bas) = duplex(4096);
            let parler = async {
                let mut flux = tls::appeler(ici, &moi, invitation.serveur).await?;
                let bonjour = Bonjour {
                    version,
                    nom: "PC".into(),
                    worker: false,
                    code: Some(invitation.code.clone()),
                    permis: Permis::default(),
                    moyens: Moyens::default(),
                };
                message::ecrire(&mut flux, &bonjour).await?;
                message::lire::<Result<Accord, Refus>, _>(&mut flux).await
            };
            let (vu, _recu) = tokio::join!(parler, serveur.recevoir(la_bas));
            vu.unwrap().map(|a| a.machine)
        };
        assert_eq!(essayer(VERSION + 1).await, Err(Refus::Version));
        let id = essayer(VERSION).await.unwrap();
        assert_eq!(id, serveur.machines()[0].id);
    }
}
