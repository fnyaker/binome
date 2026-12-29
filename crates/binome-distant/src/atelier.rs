//! Sur le PC : lance les conteneurs que le serveur demande, dans les limites
//! choisies ici.

use std::collections::BTreeSet;
use std::io;
use std::path::PathBuf;
use std::process::{ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use binome_agents::container::{BUILD_TIMEOUT, ensure_image_within};
use binome_connecteur::{Entrant, Flux, Lien};
use binome_langue::tr;
use binome_maitre::gestion::{Bail, Confie, Depart, Maitres, Ouverture};
use binome_maitre::sous::{Source, SousConteneur, Vie};
use binome_maitre::{Commande, Moteur, nom_valable};
use futures_util::future::BoxFuture;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt, ReadHalf};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use crate::limites::Places;
use crate::prises::Prises;
use crate::trame::{FENETRE, LOT};
use crate::{Foyer, Image, Limites, Trame, Travail};

/// Pour la première trame d'un flux, et pour raccrocher.
const POLITESSE: Duration = Duration::from_secs(10);
/// Pour retirer un conteneur.
const RETIRER: Duration = Duration::from_secs(60);

/// Les dossiers d'un projet, prêts sur ce PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pret {
    pub projet: PathBuf,
    pub confies: Vec<Confie>,
}

/// Où sont, sur ce PC, les dossiers d'un projet.
pub trait Dossiers: Send + Sync {
    /// Les amène ici s'il le faut, avant de lancer un conteneur. `projet` est
    /// un nom valable ([`nom_valable`]).
    fn preparer<'a>(
        &'a self,
        lien: &'a Lien,
        projet: &'a str,
    ) -> BoxFuture<'a, Result<Pret, String>>;

    /// Range la configuration d'un harness, que ses conteneurs de ce projet
    /// montent comme le dossier confié `foyers/<harness>`.
    fn ranger(&self, projet: &str, foyer: &Foyer) -> Result<(), String>;
}

/// Un dossier vide par projet, gardé d'une fois à l'autre.
pub struct DossiersVides(pub PathBuf);

impl Dossiers for DossiersVides {
    fn preparer<'a>(&'a self, _: &'a Lien, projet: &'a str) -> BoxFuture<'a, Result<Pret, String>> {
        let dossier = self.0.join(projet);
        Box::pin(async move {
            let cree = tokio::fs::create_dir_all(&dossier).await;
            cree.map_err(|e| tr!("Dossier du projet sur ce PC : {e}"))?;
            Ok(Pret {
                projet: dossier,
                confies: vec![],
            })
        })
    }

    fn ranger(&self, _: &str, _: &Foyer) -> Result<(), String> {
        Err(tr!("Ce PC ne garde pas de configuration.").into())
    }
}

pub struct Atelier {
    moteur: Moteur,
    maitres: Arc<Maitres>,
    dossiers: Box<dyn Dossiers>,
    strictes: bool,
    places: Arc<Places>,
}

/// Ce que le serveur envoie après sa demande.
struct Suite {
    entrees: mpsc::UnboundedReceiver<Option<Vec<u8>>>,
    /// Les octets reçus que le programme n'a pas encore avalés.
    attente: Arc<AtomicUsize>,
}

impl Atelier {
    pub fn nouveau(
        moteur: Moteur,
        maitres: Arc<Maitres>,
        dossiers: Box<dyn Dossiers>,
        limites: Limites,
    ) -> Arc<Self> {
        Arc::new(Atelier {
            moteur,
            maitres,
            dossiers,
            strictes: limites.strictes,
            places: Places::nouvelles(limites.moyens),
        })
    }

    /// Répond à un flux [`crate::CONTENEUR`], jusqu'à la fin de son conteneur. Le
    /// flux coupé, le conteneur est retiré.
    pub async fn servir(&self, lien: &Lien, entrant: Entrant) {
        let projet = entrant.entete.details["projet"].as_str();
        let projet = projet.unwrap_or_default().to_owned();
        let (mut lecture, mut ecriture) = tokio::io::split(entrant.flux);
        let arret = CancellationToken::new();
        let (dire, mut a_dire) = mpsc::channel::<Trame>(8);
        let ecrire = async {
            while let Some(t) = a_dire.recv().await {
                if t.ecrire(&mut ecriture).await.is_err() {
                    arret.cancel();
                    a_dire.close();
                }
            }
            ecriture.shutdown().await
        };
        let travailler = async {
            let premiere = timeout(POLITESSE, Trame::lire(&mut lecture)).await;
            let Ok(Ok(Some(demande))) = premiere else {
                drop(dire);
                return;
            };
            let (recues, entrees) = mpsc::unbounded_channel();
            let suite = Suite {
                entrees,
                attente: Arc::default(),
            };
            let ecouter = ecouter(&mut lecture, recues, suite.attente.clone(), &arret);
            let faire = self.faire(lien, &projet, demande, &dire, suite, &arret);
            let fin = tokio::select! {
                fin = faire => fin,
                () = ecouter => unreachable!("écoute sans fin"),
            };
            let _ = dire.send(fin.map_or_else(Trame::Refus, Trame::Fin)).await;
            drop(dire);
            // Lâcher le flux trop tôt pourrait perdre la dernière trame.
            let finir = async { while let Ok(Some(_)) = Trame::lire(&mut lecture).await {} };
            let _ = timeout(POLITESSE, finir).await;
        };
        let _ = tokio::join!(ecrire, travailler);
    }

    /// Ferme les conteneurs de projet : le connecteur s'arrête.
    pub async fn fermer(&self) {
        self.maitres.fermer_tout().await;
    }

    async fn faire(
        &self,
        lien: &Lien,
        projet: &str,
        demande: Trame,
        dire: &mpsc::Sender<Trame>,
        suite: Suite,
        arret: &CancellationToken,
    ) -> Result<i32, String> {
        let etape = |t: &str| {
            // Une étape perdue se rattrape à la suivante.
            let _ = dire.try_send(Trame::Etape(t.into()));
        };
        match demande {
            Trame::Image(image) => {
                let apporter = self.apporter(lien, projet, &image, etape);
                let fait = arret.run_until_cancelled(apporter).await;
                fait.unwrap_or_else(|| Err(tr!("Arrêté.").into()))
                    .map(|()| 0)
            }
            Trame::Foyer(foyer) => {
                conteneur_du_projet(projet)?;
                if !nom_valable(&foyer.harness) {
                    return Err(tr!("« {} » n'est pas un harness.", foyer.harness));
                }
                self.dossiers.ranger(projet, &foyer).map(|()| 0)
            }
            Trame::Gel => {
                let id = conteneur_du_projet(projet)?;
                let fige = self.maitres.geler(&self.moteur, &id, true).await;
                if fige.is_ok() {
                    let _ = dire.send(Trame::Gel).await;
                    arret.cancelled().await;
                }
                // Même après un échec : une partie est peut-être figée.
                let reparti = self.maitres.geler(&self.moteur, &id, false).await;
                fige.and(reparti).map(|()| 0)
            }
            Trame::Travail(travail) => {
                let _place = self.places.prendre(&travail.sous)?;
                let preparer = self.preparer(lien, projet, *travail, etape);
                let Some(pret) = arret.run_until_cancelled(preparer).await else {
                    return Err(tr!("Arrêté.").into());
                };
                let (_bail, _prises, depart) = pret?;
                conduire(&depart, dire, suite, arret).await
            }
            _ => Err(tr!(
                "Demande inconnue : les deux Binome n'ont peut-être pas la même version."
            )
            .into()),
        }
    }

    /// Le conteneur du projet.
    async fn ouvrir(
        &self,
        lien: &Lien,
        projet: &str,
        etape: impl Fn(&str),
    ) -> Result<(Bail, Pret), String> {
        let id = conteneur_du_projet(projet)?;
        let pret = self.dossiers.preparer(lien, projet).await?;
        let ouverture = Ouverture {
            id,
            dossier: pret.projet.clone(),
            dossiers: pret.confies.clone(),
        };
        let bail = self.maitres.ouvrir(&self.moteur, ouverture, etape).await?;
        Ok((bail, pret))
    }

    async fn apporter(
        &self,
        lien: &Lien,
        projet: &str,
        image: &Image,
        etape: impl Fn(&str),
    ) -> Result<(), String> {
        if !nom_valable(&image.nom) {
            return Err(tr!("« {} » n'est pas un nom d'image.", image.nom));
        }
        let texte = &image.containerfile;
        let faite = ensure_image_within(&self.moteur, &image.nom, texte, &etape, BUILD_TIMEOUT);
        let faite = faite.await?;
        if faite != image.etiquette {
            return Err(tr!(
                "L'image {} porte ici le nom {faite} : les deux Binome n'ont pas la même version.",
                image.etiquette
            ));
        }
        let (bail, _) = self.ouvrir(lien, projet, &etape).await?;
        bail.apporter(&faite, &etape).await
    }

    async fn preparer(
        &self,
        lien: &Lien,
        projet: &str,
        travail: Travail,
        etape: impl Fn(&str),
    ) -> Result<(Bail, Option<Prises>, Depart), String> {
        let Travail {
            id,
            mut sous,
            secrets,
            sockets,
        } = travail;
        verifier(&sous)?;
        let (bail, pret) = self.ouvrir(lien, projet, etape).await?;
        montages_connus(&sous, &pret)?;
        if self.strictes && !bail.limites() {
            return Err(tr!("Le moteur de conteneurs de ce PC ne sait pas limiter un conteneur, et ce PC n'offre qu'une partie de ses moyens.").into());
        }
        sous.sockets = None;
        let mut prises = None;
        if !sockets.is_empty() {
            let rate = |e: io::Error| tr!("Sockets du conteneur : {e}");
            let dossier = bail.dossier_de_sockets().map_err(rate)?;
            let p = Prises::ouvrir(dossier, lien, projet, &id, &sockets).map_err(rate)?;
            if let Some(Source::Sockets(nom)) = bail.source(p.dossier.path()) {
                sous.sockets = Some(nom);
            }
            prises = Some(p);
        }
        let depart = bail.lancer_avec(&sous, &secrets.0);
        Ok((bail, prises, depart.map_err(|e| e.to_string())?))
    }
}

/// Le nom du conteneur d'un projet : pas celui d'un projet de ce PC, qui peut
/// avoir son propre Binome.
fn conteneur_du_projet(projet: &str) -> Result<String, String> {
    let id = format!("distant-{projet}");
    if !nom_valable(projet) || !nom_valable(&id) {
        return Err(tr!("« {projet} » n'est pas un projet."));
    }
    Ok(id)
}

/// Le PC ne sait suivre qu'un conteneur seul, qui dure autant que son flux.
fn verifier(sous: &SousConteneur) -> Result<(), String> {
    if sous.detache || sous.vie != Vie::Ephemere || sous.groupe.is_some() {
        return Err(tr!(
            "Ce PC ne lance pas encore de service : seulement un programme suivi jusqu'à sa fin."
        )
        .into());
    }
    Ok(())
}

/// Un montage que ce PC n'a pas donnerait une erreur obscure du moteur, et les
/// sockets sont celles d'autres conteneurs.
fn montages_connus(sous: &SousConteneur, pret: &Pret) -> Result<(), String> {
    let confies: BTreeSet<&str> = pret.confies.iter().map(|c| c.nom.as_str()).collect();
    let inconnu = sous.montages.iter().find(|m| match &m.source {
        Source::Projet | Source::PartieDuProjet(_) | Source::Volume(_) => false,
        Source::Dossier(chemin) => {
            let nom = chemin.split('/').next().unwrap_or_default();
            !confies.contains(nom)
        }
        Source::Sockets(_) => true,
    });
    match inconnu {
        None => Ok(()),
        Some(m) => Err(tr!(
            "Le dossier à monter sur « {} » n'est pas sur ce PC.",
            m.cible
        )),
    }
}

/// Range ce qui arrive ; prévient de la fin du flux, ou d'un serveur qui envoie
/// plus que convenu. Ne se termine jamais.
async fn ecouter(
    lecture: &mut ReadHalf<Flux>,
    recues: mpsc::UnboundedSender<Option<Vec<u8>>>,
    attente: Arc<AtomicUsize>,
    arret: &CancellationToken,
) {
    loop {
        let recu = match Trame::lire(lecture).await {
            Ok(Some(Trame::Entree(o))) => {
                let avant = attente.fetch_add(o.len(), Ordering::Relaxed);
                if avant + o.len() > FENETRE {
                    break;
                }
                Some(o)
            }
            Ok(Some(Trame::FinEntree)) => None,
            _ => break,
        };
        // Plus personne ne lit : le programme a fini.
        let _ = recues.send(recu);
    }
    arret.cancel();
    std::future::pending().await
}

fn commande(c: &Commande) -> Command {
    let mut commande = Command::new(&c.program);
    commande
        .args(&c.args)
        .envs(c.env.iter().map(|(n, v)| (n, v)))
        .kill_on_drop(true);
    commande
}

/// Suit le conteneur jusqu'à sa fin, ou jusqu'à `arret`.
async fn conduire(
    depart: &Depart,
    dire: &mpsc::Sender<Trame>,
    suite: Suite,
    arret: &CancellationToken,
) -> Result<i32, String> {
    let mut lancer = commande(&depart.commande);
    lancer
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut enfant = binome_agents::detect::spawn(&mut lancer)
        .await
        .map_err(|e| format!("{} : {e}", depart.commande.program.display()))?;
    let entree = enfant.stdin.take().expect("demandée juste avant");
    let sortie = enfant.stdout.take().expect("demandée juste avant");
    let erreurs = enfant.stderr.take().expect("demandée juste avant");
    let finir = async {
        let sorties = async {
            tokio::join!(
                relayer(sortie, dire, Trame::Sortie),
                relayer(erreurs, dire, Trame::Erreurs),
            )
        };
        tokio::join!(sorties, enfant.wait()).1
    };
    let fini = tokio::select! {
        statut = finir => Some(statut),
        () = nourrir(entree, dire, suite) => unreachable!("écoute sans fin"),
        () = arret.cancelled() => None,
    };
    match fini {
        Some(statut) => statut.map(code).map_err(|e| e.to_string()),
        None => {
            retirer(&depart.retirer, &mut enfant).await;
            Err(tr!("Arrêté.").into())
        }
    }
}

/// Comme un shell : 128 et le signal qui l'a tué.
fn code(statut: ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    let tue = || 128 + statut.signal().unwrap_or_default();
    statut.code().unwrap_or_else(tue)
}

async fn relayer(
    mut de: impl AsyncRead + Unpin,
    dire: &mpsc::Sender<Trame>,
    trame: fn(Vec<u8>) -> Trame,
) {
    let mut lot = vec![0; LOT];
    while let Ok(n @ 1..) = de.read(&mut lot).await {
        if dire.send(trame(lot[..n].to_vec())).await.is_err() {
            return;
        }
    }
}

/// Donne l'entrée au programme, et dit au serveur quand il peut en envoyer
/// d'autre. Ne se termine jamais.
async fn nourrir(entree: ChildStdin, dire: &mpsc::Sender<Trame>, mut suite: Suite) {
    let mut entree = Some(entree);
    while let Some(recu) = suite.entrees.recv().await {
        match (recu, &mut entree) {
            (None, _) => entree = None,
            (Some(o), e) => {
                // Un programme peut fermer son entrée avant la fin : le reste
                // se perd, comme dans un tuyau.
                if let Some(vers) = e
                    && vers.write_all(&o).await.is_err()
                {
                    entree = None;
                }
                suite.attente.fetch_sub(o.len(), Ordering::Relaxed);
                let _ = dire.send(Trame::Place(o.len() as u32)).await;
            }
        }
    }
    std::future::pending().await
}

/// Retire le conteneur, même s'il n'est pas encore tout à fait créé.
async fn retirer(c: &Commande, enfant: &mut Child) {
    for _ in 0..10 {
        let mut retrait = commande(c);
        retrait
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let _ = timeout(RETIRER, retrait.status()).await;
        if timeout(Duration::from_secs(2), enfant.wait()).await.is_ok() {
            return;
        }
    }
    tracing::warn!("un conteneur demandé par le serveur ne s'arrête pas");
}
