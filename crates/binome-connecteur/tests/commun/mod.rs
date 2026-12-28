//! Un serveur et un PC dans le même processus, reliés par un fil que le test
//! peut couper ou geler.
#![allow(dead_code)]

use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use binome_connecteur::*;
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};
use tokio_util::sync::CancellationToken;

/// Ce qu'offre le PC.
pub const MOYENS: Moyens = Moyens {
    coeurs: 8,
    memoire_mo: 16_384,
};
pub const DIX_MINUTES: Duration = Duration::from_secs(600);

/// Un essai bloqué échoue au lieu d'attendre toujours. À part du moteur
/// asynchrone, qu'une boucle sans fin occuperait tout entier.
pub fn surveiller() {
    static UNE_FOIS: std::sync::Once = std::sync::Once::new();
    UNE_FOIS.call_once(|| {
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(60));
            eprintln!("un essai est bloqué");
            std::process::exit(101);
        });
    });
}

/// Le réseau entre les deux bouts.
#[derive(Clone)]
pub struct Reseau {
    accueil: Arc<Mutex<Arc<Accueil>>>,
    coupure: Arc<Mutex<CancellationToken>>,
    pub gele: Arc<AtomicBool>,
    pub absent: Arc<AtomicBool>,
    pub appels: Arc<AtomicU64>,
    /// Octets partis du PC.
    pub montes: Arc<AtomicU64>,
    /// Coupe dès qu'autant d'octets sont partis du PC ; le prochain à la fin.
    pub paliers: Arc<Mutex<Vec<u64>>>,
}

impl Reseau {
    pub fn nouveau(accueil: Arc<Accueil>) -> Self {
        Self {
            accueil: Arc::new(Mutex::new(accueil)),
            coupure: Arc::default(),
            gele: Arc::default(),
            absent: Arc::default(),
            appels: Arc::default(),
            montes: Arc::default(),
            paliers: Arc::default(),
        }
    }

    pub fn couper(&self) {
        std::mem::take(&mut *self.coupure.lock().unwrap()).cancel();
    }

    /// Un autre serveur répond désormais à la même adresse.
    pub fn changer(&self, accueil: Arc<Accueil>) {
        *self.accueil.lock().unwrap() = accueil;
    }
}

impl Route for Reseau {
    fn joindre<'a>(&'a self, _: &'a Adresse) -> BoxFuture<'a, io::Result<Box<dyn Prise>>> {
        async move {
            self.appels.fetch_add(1, Ordering::Relaxed);
            if self.absent.load(Ordering::Relaxed) {
                return Err(io::ErrorKind::ConnectionRefused.into());
            }
            let (pc, a) = duplex(64 * 1024);
            let (b, serveur) = duplex(64 * 1024);
            let coupure = self.coupure.lock().unwrap().clone();
            let moi = self.clone();
            tokio::spawn(async move {
                let (mut al, mut ae) = tokio::io::split(a);
                let (mut bl, mut be) = tokio::io::split(b);
                let passer = async |l: &mut (dyn tokio::io::AsyncRead + Send + Unpin),
                                    e: &mut (dyn tokio::io::AsyncWrite + Send + Unpin),
                                    compte: Option<&AtomicU64>| {
                    let mut t = vec![0; 16 * 1024];
                    while let Ok(n @ 1..) = l.read(&mut t).await {
                        if moi.gele.load(Ordering::Relaxed) {
                            std::future::pending::<()>().await;
                        }
                        if let Some(c) = compte {
                            let total = c.fetch_add(n as u64, Ordering::Relaxed) + n as u64;
                            let atteint = |p: &mut u64| *p <= total;
                            if moi.paliers.lock().unwrap().pop_if(atteint).is_some() {
                                moi.couper();
                            }
                        }
                        if e.write_all(&t[..n]).await.is_err() {
                            break;
                        }
                    }
                    let _ = e.shutdown().await;
                };
                tokio::select! {
                    _ = async { tokio::join!(
                        passer(&mut al, &mut be, Some(&moi.montes)),
                        passer(&mut bl, &mut ae, None),
                    ) } => {}
                    () = coupure.cancelled() => {}
                }
            });
            let accueil = self.accueil.lock().unwrap().clone();
            tokio::spawn(async move { accueil.recevoir(serveur).await.map(|_| ()) });
            Ok(Box::new(pc) as Box<dyn Prise>)
        }
        .boxed()
    }
}

pub struct Monde {
    pub dossier: tempfile::TempDir,
    pub accueil: Arc<Accueil>,
    pub reseau: Reseau,
}

pub fn adresse() -> Adresse {
    "https://binome.exemple.net".parse().unwrap()
}

impl Monde {
    /// `permis` : ce que le PC peut ouvrir au serveur.
    pub fn nouveau(permis: Permis) -> Self {
        surveiller();
        let dossier = tempfile::tempdir().unwrap();
        let accueil = Self::serveur(dossier.path(), permis);
        Self {
            reseau: Reseau::nouveau(accueil.clone()),
            accueil,
            dossier,
        }
    }

    pub fn serveur(dossier: &std::path::Path, permis: Permis) -> Arc<Accueil> {
        Accueil::nouveau(
            Identite::du_fichier(&dossier.join("serveur.pem")).unwrap(),
            Registre::ouvrir(dossier.join("machines.json")).unwrap(),
            permis,
            Delais::default(),
        )
    }

    /// Écrit l'inscription d'un PC neuf, avec une vraie invitation.
    pub fn inscription(&self, nom: &str) -> PathBuf {
        let invitation = self.accueil.inviter(adresse(), DIX_MINUTES).unwrap();
        let copiee: Invitation = invitation.to_string().parse().unwrap();
        let chemin = self.dossier.path().join(format!("{nom}.json"));
        let i = Inscription::nouvelle(copiee, nom).unwrap();
        i.garder(&chemin).unwrap();
        chemin
    }

    pub fn lancer(&self, chemin: PathBuf, permis: Permis) -> Connecteur {
        Connecteur::lancer(
            chemin,
            self.reseau.clone(),
            MOYENS,
            permis,
            Delais::default(),
        )
        .unwrap()
    }

    /// Un PC inscrit et relié : son connecteur, son lien, celui du serveur.
    pub async fn relier(&self, permis: Permis) -> (Connecteur, Lien, Lien) {
        let c = self.lancer(self.inscription("PC"), permis);
        let pc = c.relie().await.unwrap();
        let serveur = self.accueil.attendre(&self.id()).await;
        (c, pc, serveur)
    }

    pub fn id(&self) -> String {
        self.accueil.machines()[0].id.clone()
    }
}

pub fn entete(genre: &str) -> Entete {
    Entete {
        genre: genre.into(),
        details: serde_json::json!({ "cle": 1 }),
    }
}

pub async fn arret(c: &Connecteur) -> Arret {
    let mut etat = c.etat();
    let e = etat.wait_for(|e| matches!(e, Etat::Arrete(_))).await;
    match &*e.unwrap() {
        Etat::Arrete(a) => *a,
        _ => unreachable!(),
    }
}

/// Tout ce que l'autre bout envoie, jusqu'à sa fin voulue.
pub async fn tout(flux: &mut Flux) -> io::Result<Vec<u8>> {
    let mut v = Vec::new();
    flux.read_to_end(&mut v).await?;
    Ok(v)
}

/// Un contenu qui ne se répète pas d'un bloc à l'autre.
pub fn contenu(taille: usize) -> Vec<u8> {
    (0..taille as u64)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect()
}
