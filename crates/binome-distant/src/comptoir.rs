//! Au serveur : fait d'un conteneur lancé ailleurs une commande lancée ici.

use std::collections::{BTreeSet, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use binome_connecteur::{Entete, Entrant, Erreur, Flux, Lien, RefusFlux};
use binome_langue::tr;
use binome_maitre::Commande;
use binome_maitre::gestion::Depart;
use binome_maitre::sous::SousConteneur;
use futures_util::future::BoxFuture;
use serde_json::json;
use tokio::io::{AsyncWriteExt, copy, copy_bidirectional, sink};
use tokio::net::{UnixListener, UnixStream};
use tokio::time::timeout;
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::{CONTENEUR, DOSSIER, Foyer, Image, OFFRE, Offre, SOCKET, Trame, Travail};

/// Pour que le PC retire un conteneur qu'on arrête.
const RETIRER: Duration = Duration::from_secs(60);

/// Les sockets d'un conteneur qui tourne ailleurs.
#[derive(Clone)]
struct Prise {
    machine: String,
    projet: String,
    dossier: PathBuf,
    noms: BTreeSet<String>,
    fin: CancellationToken,
}

pub struct Comptoir {
    /// Le programme et ses premiers arguments, qui mènent à
    /// [`crate::passer`] ; la socket et les noms des secrets suivent.
    passer: Vec<String>,
    /// De même pour [`crate::arreter`] ; la socket suit.
    arreter: Vec<String>,
    programme: PathBuf,
    prises: Arc<Mutex<HashMap<String, Prise>>>,
}

/// Un projet sur une machine. Le lâcher arrête tout ce qu'il a lancé.
pub struct Distant {
    comptoir: Arc<Comptoir>,
    lien: Lien,
    machine: String,
    projet: String,
    fin: CancellationToken,
    _garde: DropGuard,
}

/// Les conteneurs d'un projet, figés.
pub struct Gel {
    _flux: Flux,
}

/// Retire les sockets d'un conteneur fini.
struct Retrait(Arc<Mutex<HashMap<String, Prise>>>, String);

impl Drop for Retrait {
    fn drop(&mut self) {
        if let Some(p) = self.0.lock().unwrap().remove(&self.1) {
            p.fin.cancel();
        }
    }
}

impl Comptoir {
    /// `programme passer… <socket> <secrets…>` appelle [`crate::passer`], et
    /// `programme arreter… <socket>` appelle [`crate::arreter`].
    pub fn nouveau(programme: PathBuf, passer: &[&str], arreter: &[&str]) -> Arc<Self> {
        let mots = |m: &[&str]| m.iter().map(|m| m.to_string()).collect();
        Arc::new(Comptoir {
            passer: mots(passer),
            arreter: mots(arreter),
            programme,
            prises: Arc::default(),
        })
    }

    /// `machine` : celle qui est au bout de `lien`.
    pub fn chez(self: &Arc<Self>, machine: &str, lien: Lien, projet: &str) -> Distant {
        let fin = CancellationToken::new();
        Distant {
            comptoir: self.clone(),
            lien,
            machine: machine.into(),
            projet: projet.into(),
            fin: fin.clone(),
            _garde: fin.drop_guard(),
        }
    }

    fn commande(&self, avant: &[String], socket: &Path, apres: Vec<String>) -> Commande {
        let mut args = avant.to_vec();
        args.push(socket.display().to_string());
        args.extend(apres);
        Commande {
            program: self.programme.clone(),
            args,
            env: vec![],
        }
    }

    /// La socket que demande une machine, si un conteneur qu'elle fait tourner y
    /// a droit.
    fn trouver(&self, machine: &str, entete: &Entete) -> Option<(PathBuf, CancellationToken)> {
        let dit = |champ: &str| entete.details[champ].as_str();
        if entete.genre != SOCKET {
            return None;
        }
        let prises = self.prises.lock().unwrap();
        let p = prises.get(dit("conteneur")?)?;
        let nom = dit("socket")?;
        let a_droit = p.machine == machine && Some(&*p.projet) == dit("projet");
        (a_droit && p.noms.contains(nom)).then(|| (p.dossier.join(nom), p.fin.clone()))
    }

    /// Reste-t-il un conteneur lancé sur cette machine ?
    pub fn occupe(&self, machine: &str) -> bool {
        let prises = self.prises.lock().unwrap();
        prises.values().any(|p| p.machine == machine)
    }

    /// Les conteneurs lancés ou prêts à l'être, toutes machines confondues.
    pub fn conteneurs(&self) -> Vec<String> {
        self.prises.lock().unwrap().keys().cloned().collect()
    }

    /// Relie un flux ouvert par `machine` à la socket qu'il demande.
    pub async fn recevoir(&self, machine: &str, entrant: Entrant) {
        let Some((socket, fin)) = self.trouver(machine, &entrant.entete) else {
            return tracing::warn!(machine, "socket refusée à une machine");
        };
        let mut flux = entrant.flux;
        let relayer = async {
            let mut ici = UnixStream::connect(&socket).await?;
            copy_bidirectional(&mut flux, &mut ici).await
        };
        if let Some(Err(e)) = fin.run_until_cancelled(relayer).await {
            tracing::debug!(machine, "socket d'un conteneur : {e}");
        }
    }
}

fn refus(e: Erreur) -> String {
    match e {
        Erreur::Flux(RefusFlux::NonPermis) => {
            tr!("Ce PC n'accepte pas de conteneur de ce projet : c'est son réglage.").into()
        }
        e => tr!("Le PC n'a pas répondu : {e}"),
    }
}

async fn ouvrir(lien: &Lien, genre: &str, projet: &str) -> Result<Flux, String> {
    let entete = Entete {
        genre: genre.into(),
        details: json!({ "projet": projet }),
    };
    lien.ouvrir(entete).await.map_err(refus)
}

/// Ce qu'accepte la machine au bout de `lien`. `Err` : le lien a lâché.
pub async fn offre(lien: &Lien) -> Result<Offre, Erreur> {
    let entete = Entete {
        genre: OFFRE.into(),
        details: json!({}),
    };
    let lue = match lien.ouvrir(entete).await {
        Ok(mut flux) => Trame::lire(&mut flux).await?,
        // Son humain n'offre rien.
        Err(Erreur::Flux(RefusFlux::NonPermis)) => None,
        Err(e) => return Err(e),
    };
    Ok(match lue {
        Some(Trame::Offre(o)) => o,
        _ => Offre {
            projets: Some(BTreeSet::new()),
        },
    })
}

/// Ouvre un flux et y met la demande.
async fn demander(lien: &Lien, projet: &str, demande: Trame) -> Result<Flux, String> {
    let mut flux = ouvrir(lien, CONTENEUR, projet).await?;
    let ecrite = demande.ecrire(&mut flux).await;
    ecrite.map_err(|e| tr!("La demande n'est pas arrivée au PC : {e}"))?;
    Ok(flux)
}

impl Distant {
    /// Un flux vers le miroir du projet, pour un échange de `binome-miroir`.
    pub async fn dossier(&self) -> Result<Flux, String> {
        ouvrir(&self.lien, DOSSIER, &self.projet).await
    }

    /// S'assure que l'image est sur le PC, qui la fabrique au besoin.
    pub async fn apporter(&self, image: Image, dire: impl Fn(&str)) -> Result<(), String> {
        self.faire(Trame::Image(image), dire).await
    }

    /// Range sur le PC la configuration d'un harness.
    pub async fn ranger(&self, foyer: Foyer) -> Result<(), String> {
        self.faire(Trame::Foyer(foyer), |_| {}).await
    }

    /// Fige sur le PC tous les conteneurs du projet, jusqu'à ce que le [`Gel`]
    /// soit lâché ou le lien coupé.
    pub async fn geler(&self) -> Result<Gel, String> {
        let mut flux = demander(&self.lien, &self.projet, Trame::Gel).await?;
        match Trame::lire(&mut flux).await {
            Ok(Some(Trame::Gel)) => Ok(Gel { _flux: flux }),
            Ok(Some(Trame::Refus(raison))) => Err(raison),
            _ => Err(tr!("La liaison avec le PC a été coupée.").into()),
        }
    }

    /// Arrête tout ce qu'il a lancé, et ne lance plus rien.
    pub fn arreter(&self) {
        self.fin.cancel();
    }

    /// Lui reste-t-il un conteneur là-bas, même en train de s'arrêter ?
    pub fn occupe(&self) -> bool {
        let prises = self.comptoir.prises.lock().unwrap();
        prises
            .values()
            .any(|p| p.machine == self.machine && p.projet == self.projet)
    }

    /// Arrêté, ou le lien coupé : ce PC n'y reviendra que par un autre lien.
    pub fn parti(&self) -> bool {
        self.fin.is_cancelled() || self.lien.fini().is_some()
    }

    /// Demande quelque chose qui réussit ou non.
    async fn faire(&self, demande: Trame, dire: impl Fn(&str)) -> Result<(), String> {
        let mut flux = demander(&self.lien, &self.projet, demande).await?;
        loop {
            match Trame::lire(&mut flux).await {
                Ok(Some(Trame::Etape(t))) => dire(&t),
                Ok(Some(Trame::Fin(0))) => return Ok(()),
                Ok(Some(Trame::Refus(raison))) => return Err(raison),
                _ => return Err(tr!("La liaison avec le PC a été coupée.").into()),
            }
        }
    }

    /// Prépare un conteneur, dont l'image est déjà là. Il part quand la commande
    /// rendue se lance, une seule fois ; les secrets que `sous` nomme sont pris
    /// dans l'environnement de cette commande, et `sous.sockets` est ignoré.
    ///
    /// `sockets` : un dossier d'ici, et les sockets que le conteneur y joint. Un
    /// agent ne doit pas pouvoir écrire dans ce dossier.
    pub fn lancer(
        &self,
        sous: SousConteneur,
        sockets: Option<(&Path, &[String])>,
    ) -> io::Result<Depart> {
        let dossier = tempfile::Builder::new().prefix("binome-").tempdir()?;
        let socket = dossier.path().join("s");
        let ecoute = UnixListener::bind(&socket)?;
        let secrets = sous.env.iter().filter(|v| !v.contains('=')).cloned();
        let c = &self.comptoir;
        let depart = Depart {
            commande: c.commande(&c.passer, &socket, secrets.collect()),
            retirer: c.commande(&c.arreter, &socket, vec![]),
        };

        let id = uuid::Uuid::new_v4().to_string();
        let fin = self.fin.child_token();
        let (dossier_des_sockets, noms) = sockets.unwrap_or((Path::new(""), &[]));
        let prise = Prise {
            machine: self.machine.clone(),
            projet: self.projet.clone(),
            dossier: dossier_des_sockets.into(),
            noms: noms.iter().cloned().collect(),
            fin: fin.clone(),
        };
        c.prises.lock().unwrap().insert(id.clone(), prise);
        let retrait = Retrait(c.prises.clone(), id.clone());
        let travail = Travail {
            id,
            sous,
            secrets: Default::default(),
            sockets: noms.to_vec(),
        };
        let (lien, projet) = (self.lien.clone(), self.projet.clone());
        tokio::spawn(async move {
            let _retrait = retrait;
            let _dossier = dossier;
            tenir(ecoute, &lien, &projet, travail, &fin).await;
        });
        Ok(depart)
    }
}

/// Répond aux commandes de [`Distant::lancer`], jusqu'à la fin du conteneur. Un
/// conteneur qu'on arrête compte encore tant que le PC ne l'a pas retiré.
async fn tenir(
    ecoute: UnixListener,
    lien: &Lien,
    projet: &str,
    travail: Travail,
    fin: &CancellationToken,
) {
    let mut travail = Some(travail);
    let mut conteneur: BoxFuture<()> = Box::pin(std::future::pending());
    loop {
        let mut ici = tokio::select! {
            () = &mut conteneur => return,
            () = fin.cancelled() => break,
            r = ecoute.accept() => match r {
                Ok((ici, _)) => ici,
                Err(e) => return tracing::warn!("commande d'un conteneur : {e}"),
            },
        };
        match Trame::lire(&mut ici).await {
            Ok(Some(Trame::Secrets(secrets))) => {
                // Une deuxième fois : la commande apprend que c'est fini.
                if let Some(mut travail) = travail.take() {
                    // Comme un moteur, qui passe sous silence une variable absente.
                    let connu = |v: &String| v.contains('=') || secrets.0.contains_key(v);
                    travail.sous.env.retain(connu);
                    travail.secrets = secrets;
                    conteneur = Box::pin(relayer(ici, lien, projet, travail, fin));
                }
            }
            // `ici` se ferme en sortant : c'est la réponse.
            Ok(Some(Trame::Arret)) => {
                fin.cancel();
                break;
            }
            _ => {}
        }
    }
    drop(ecoute);
    if travail.is_none() {
        conteneur.await;
    }
}

async fn relayer(
    mut ici: UnixStream,
    lien: &Lien,
    projet: &str,
    travail: Travail,
    fin: &CancellationToken,
) {
    let mut flux = match demander(lien, projet, Trame::Travail(Box::new(travail))).await {
        Ok(flux) => flux,
        Err(raison) => {
            let _ = Trame::Refus(raison).ecrire(&mut ici).await;
            return;
        }
    };
    let relais = copy_bidirectional(&mut ici, &mut flux);
    if fin.run_until_cancelled(relais).await.is_some() {
        return;
    }
    drop(ici);
    // Le PC le retire, puis ferme.
    let retirer = async {
        flux.shutdown().await?;
        copy(&mut flux, &mut sink()).await
    };
    let _ = timeout(RETIRER, retirer).await;
}
