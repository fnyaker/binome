//! Les conteneurs de projet d'une machine : ouverts au premier besoin, fermés
//! après le dernier.
//!
//! Qui veut lancer un sous-conteneur demande un [`Bail`] avec
//! [`Maitres::ouvrir`], puis donne un [`SousConteneur`] à [`Bail::lancer`], seul
//! endroit d'où un sous-conteneur part. Il garde le bail tant qu'il s'en sert.

use std::any::Any;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use binome_agents::container::{BUILD_TIMEOUT, has_image, remove_command, selinux_enabled};
use binome_agents::detect;
use binome_langue::tr;
use tempfile::TempDir;
use tokio::process::Command;

use crate::image::{self, Podman};
use crate::machine::{self, Machine};
use crate::projet::{self, DOSSIERS, Filtre, Projet};
use crate::sous::{self, Source, SousConteneur};
use crate::{Commande, Moteur, Mount};

/// Combien de temps un conteneur de projet attend, vide, avant de se fermer.
pub const DELAI: Duration = Duration::from_secs(30);
/// Le sous-dossier de sockets du filtre qui sert à télécharger les images.
const FILTRE: &str = "maitre";

/// Ouvre dans un dossier le filtre réseau du Podman d'un conteneur de projet ;
/// il se ferme quand on lâche ce qui est rendu.
pub type Porte = Box<dyn Fn(&Path) -> std::io::Result<Garde> + Send + Sync>;
pub type Garde = Box<dyn Any + Send + Sync>;

/// Un dossier de la machine confié à un projet, en plus du sien.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confie {
    pub hote: PathBuf,
    /// Un nom valable (voir [`crate::nom_valable`]), le même d'une fois à l'autre.
    pub nom: String,
    pub ecriture: bool,
}

/// Ce qu'il faut pour ouvrir le conteneur d'un projet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ouverture {
    pub id: String,
    pub dossier: PathBuf,
    pub dossiers: Vec<Confie>,
}

/// Un sous-conteneur prêt à partir : un processus, dont l'entrée et la sortie
/// sont celles du sous-conteneur.
#[derive(Debug, Clone)]
pub struct Depart {
    pub commande: Commande,
    /// Ce qui le retire, s'il ne finit pas de lui-même.
    pub retirer: Commande,
}

/// Un conteneur de projet qui tourne.
struct Ouvert {
    moteur: Moteur,
    demande: Ouverture,
    limites: bool,
    sockets: TempDir,
    _porte: Garde,
}

/// Le conteneur d'un projet, s'il est ouvert. Le verrou se garde le temps de
/// l'ouvrir ou de le fermer.
type Case = Arc<tokio::sync::Mutex<Option<Arc<Ouvert>>>>;

/// Les conteneurs de projet de la machine.
pub struct Maitres {
    porte: Porte,
    reserve: String,
    delai: Duration,
    cases: Mutex<HashMap<(PathBuf, String), Case>>,
    machines: tokio::sync::Mutex<HashMap<PathBuf, Machine>>,
    /// Une image à la fois va dans la réserve.
    remplir: tokio::sync::Mutex<()>,
}

/// Le droit de se servir du conteneur d'un projet. Quand plus personne n'en a,
/// le conteneur se ferme.
pub struct Bail {
    maitres: Arc<Maitres>,
    ouvert: Option<Arc<Ouvert>>,
}

/// Lance une commande jusqu'au bout ; rend sa sortie, ou ce qu'elle dit de son
/// échec.
async fn faire(commande: &Commande, duree: Duration) -> Result<String, String> {
    let mut c = Command::new(&commande.program);
    c.args(&commande.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let lire = async { detect::spawn(&mut c).await?.wait_with_output().await };
    let sortie = tokio::time::timeout(duree, lire)
        .await
        .map_err(|_| tr!("rien après {} secondes", duree.as_secs()))?
        .map_err(|e| format!("{} : {e}", commande.program.display()))?;
    let texte = |octets: &[u8]| String::from_utf8_lossy(octets).trim().to_string();
    if sortie.status.success() {
        return Ok(texte(&sortie.stdout));
    }
    let erreur = texte(&sortie.stderr);
    let lignes: Vec<&str> = erreur.lines().collect();
    Err(lignes[lignes.len().saturating_sub(5)..].join(" / "))
}

/// Pour une commande qui ne télécharge ni ne fabrique rien.
const COURT: Duration = Duration::from_secs(90);

/// Pour figer des programmes : au-delà, il y a un problème à dire.
const GEL: Duration = Duration::from_secs(20);

impl Maitres {
    /// `reserve` : le nom de la réserve d'images de cette machine.
    pub fn new(porte: Porte, reserve: &str, delai: Duration) -> Arc<Self> {
        Arc::new(Maitres {
            porte,
            reserve: reserve.into(),
            delai,
            cases: Mutex::default(),
            machines: Default::default(),
            remplir: Default::default(),
        })
    }

    fn case(&self, moteur: &Moteur, id: &str) -> Case {
        let mut cases = self.cases.lock().unwrap();
        let cle = (moteur.path.clone(), id.to_string());
        Arc::clone(cases.entry(cle).or_default())
    }

    /// Le conteneur du projet, ouvert s'il ne l'est pas ; `dire` reçoit l'étape
    /// longue. Des dossiers en plus le rouvrent, sauf s'il sert à quelqu'un.
    pub async fn ouvrir(
        self: &Arc<Self>,
        moteur: &Moteur,
        demande: Ouverture,
        dire: impl Fn(&str),
    ) -> Result<Bail, String> {
        let image = self.image(moteur, dire).await?;
        let (ici, moteur) = (Arc::clone(self), moteur.clone());
        // À part : abandonner l'attente ne laisse pas un conteneur que personne
        // ne fermerait.
        tokio::spawn(async move { ici.ouvrir_avec(moteur, demande, image).await })
            .await
            .map_err(|e| e.to_string())?
    }

    async fn ouvrir_avec(
        self: Arc<Self>,
        moteur: Moteur,
        demande: Ouverture,
        (image, limites): (String, bool),
    ) -> Result<Bail, String> {
        let bail = |ouvert: &Arc<Ouvert>| Bail {
            maitres: Arc::clone(&self),
            ouvert: Some(Arc::clone(ouvert)),
        };
        let case = self.case(&moteur, &demande.id);
        let mut case = case.lock().await;
        if let Some(ouvert) = &*case
            && ouvert.vit().await
        {
            if ouvert.suffit(&demande) {
                return Ok(bail(ouvert));
            }
            if Arc::strong_count(ouvert) > 1 {
                return Err(tr!("Les dossiers de ce projet ont changé, et son conteneur ne peut les recevoir qu'en se rouvrant : arrête ce qui y tourne (agents, recettes, terminaux), puis recommence.").into());
            }
            ouvert.fermer().await;
        }
        *case = None;
        let ouvert = self.demarrer(moteur, demande, image, limites).await;
        let ouvert = Arc::new(ouvert.map_err(|e| tr!("Conteneur du projet : {e}"))?);
        *case = Some(Arc::clone(&ouvert));
        Ok(bail(&ouvert))
    }

    /// L'image du conteneur de projet, fabriquée si elle manque, et si cette
    /// machine sait limiter chaque sous-conteneur.
    async fn image(&self, moteur: &Moteur, dire: impl Fn(&str)) -> Result<(String, bool), String> {
        // Gardé jusqu'au bout : elle ne se fabrique qu'une fois.
        let mut machines = self.machines.lock().await;
        if !machines.contains_key(&moteur.path) {
            let reponse = faire(&machine::demander(moteur), COURT).await?;
            let machine = machine::lire(moteur.kind, &reponse).map_err(|e| e.to_string())?;
            let podman = Podman::pour(machine.cgroups_v2);
            if !has_image(moteur, &image::etiquette(podman)).await? {
                dire(tr!(
                    "Fabrication du conteneur de projet : quelques minutes, une seule fois…"
                ));
                let contexte = tempfile::tempdir().map_err(|e| e.to_string())?;
                image::ecrire(contexte.path(), podman).map_err(|e| e.to_string())?;
                let fabriquer = image::construire(moteur, podman, contexte.path());
                faire(&fabriquer, BUILD_TIMEOUT)
                    .await
                    .map_err(|e| tr!("L'image du conteneur de projet a échoué : {e}"))?;
            }
            machines.insert(moteur.path.clone(), machine);
        }
        let machine = &machines[&moteur.path];
        let image = image::etiquette(Podman::pour(machine.cgroups_v2));
        Ok((image, machine.limites))
    }

    async fn demarrer(
        &self,
        moteur: Moteur,
        demande: Ouverture,
        image: String,
        limites: bool,
    ) -> Result<Ouvert, String> {
        let rate = |e: std::io::Error| e.to_string();
        let sockets = dossier_prive(None).map_err(rate)?;
        let filtre = sockets.path().join(FILTRE);
        std::fs::create_dir(&filtre).map_err(rate)?;
        let porte = (self.porte)(&filtre).map_err(rate)?;
        let seccomp = tempfile::NamedTempFile::new().map_err(rate)?;
        std::fs::write(&seccomp, image::SECCOMP).map_err(rate)?;
        let projet = Projet {
            id: demande.id.clone(),
            image,
            dossier: demande.dossier.clone(),
            dossiers: demande
                .dossiers
                .iter()
                .map(|d| Mount {
                    host: d.hote.clone(),
                    target: format!("{DOSSIERS}/{}", d.nom),
                    write: d.ecriture,
                })
                .collect(),
            sockets: Some(sockets.path().to_path_buf()),
            filtre: Some(Filtre {
                sous_dossier: FILTRE.into(),
                relais: vec![],
            }),
            // La réserve ne se lit pas elle-même.
            reserve: (demande.id != self.reserve).then(|| projet::nom(&self.reserve)),
            cpus: None,
            memoire: None,
            selinux: selinux_enabled(),
        };
        projet::verifier(&projet).map_err(|e| e.to_string())?;
        // Un arrêt brutal de Binome en laisse un.
        let ancien = remove_command(&moteur, &projet::nom(&demande.id));
        let _ = faire(&ancien, COURT).await;
        let lancer = projet::lancer(&moteur, &projet, &seccomp.path().display().to_string());
        faire(&lancer, COURT).await?;
        // Attend aussi qu'il soit prêt.
        if let Err(e) = faire(&sous::preparer(&moteur, &demande.id), COURT).await {
            let _ = faire(&ancien, COURT).await;
            return Err(e);
        }
        Ok(Ouvert {
            moteur,
            demande,
            limites,
            sockets,
            _porte: porte,
        })
    }

    /// Ferme le conteneur du projet si plus personne ne s'en sert.
    async fn fermer_si_vide(&self, moteur: &Moteur, id: &str) {
        let case = self.case(moteur, id);
        let mut case = case.lock().await;
        if let Some(ouvert) = case.take_if(|o| Arc::strong_count(o) == 1) {
            ouvert.fermer().await;
        }
    }

    /// Fige tout ce qui tourne dans le conteneur d'un projet, ou le fait
    /// repartir. Sans effet s'il n'est pas ouvert.
    pub async fn geler(&self, moteur: &Moteur, id: &str, figes: bool) -> Result<(), String> {
        let case = self.case(moteur, id);
        let case = case.lock().await;
        if case.is_none() {
            return Ok(());
        }
        faire(&projet::geler(moteur, id, figes), GEL).await?;
        Ok(())
    }

    /// Efface le conteneur d'un projet supprimé et tout ce qu'il gardait, chez
    /// chacun de ces moteurs.
    pub async fn effacer(&self, moteurs: &[Moteur], id: &str) {
        for moteur in moteurs {
            let case = self.case(moteur, id);
            let mut case = case.lock().await;
            for commande in projet::effacer(moteur, id) {
                // La plupart des projets n'en ont pas.
                let _ = faire(&commande, COURT).await;
            }
            *case = None;
        }
    }

    /// Ferme tous les conteneurs de projet : Binome s'arrête.
    pub async fn fermer_tout(&self) {
        let cases: Vec<Case> = self.cases.lock().unwrap().values().cloned().collect();
        let mut taches = tokio::task::JoinSet::new();
        for case in cases {
            taches.spawn(async move {
                if let Some(ouvert) = case.lock().await.take() {
                    ouvert.fermer().await;
                }
            });
        }
        while taches.join_next().await.is_some() {}
    }
}

/// Un dossier que seul ce compte peut ouvrir, dans `parent` ou à l'endroit
/// habituel des sockets.
fn dossier_prive(parent: Option<&Path>) -> std::io::Result<TempDir> {
    use std::os::unix::fs::PermissionsExt;
    let ailleurs = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let ailleurs = ailleurs.filter(|d| d.is_dir());
    let base = parent.map(Path::to_path_buf).or(ailleurs);
    tempfile::Builder::new()
        .prefix("binome-")
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in(base.unwrap_or_else(std::env::temp_dir))
}

impl Ouvert {
    async fn vit(&self) -> bool {
        let essai =
            projet::interieur(&self.moteur, &self.demande.id).voisin("true", Vec::new(), &[]);
        faire(&essai, COURT).await.is_ok()
    }

    /// Voit-il déjà tout ce que cette demande veut voir ?
    fn suffit(&self, demande: &Ouverture) -> bool {
        self.demande.dossier == demande.dossier
            && demande
                .dossiers
                .iter()
                .all(|d| self.demande.dossiers.contains(d))
    }

    async fn fermer(&self) {
        if let Err(e) = faire(&projet::arreter(&self.moteur, &self.demande.id), COURT).await {
            tracing::warn!(projet = %self.demande.id, "fermeture du conteneur de projet : {e}");
        }
    }

    fn source(&self, hote: &Path) -> Option<Source> {
        let reste = |base: &Path| Some(hote.strip_prefix(base).ok()?.to_str()?.to_string());
        if let Some(reste) = reste(self.sockets.path()) {
            return Some(Source::Sockets(reste));
        }
        let projet = std::iter::once((&self.demande.dossier, None));
        let confies = self.demande.dossiers.iter();
        // Le plus précis l'emporte : l'un peut être dans l'autre.
        let (base, nom) = projet
            .chain(confies.map(|d| (&d.hote, Some(&d.nom))))
            .filter(|(base, _)| hote.starts_with(base))
            .max_by_key(|(base, _)| base.components().count())?;
        Some(match (nom, reste(base)?.as_str()) {
            (None, "") => Source::Projet,
            (None, partie) => Source::PartieDuProjet(partie.into()),
            (Some(nom), "") => Source::Dossier(nom.clone()),
            (Some(nom), partie) => Source::Dossier(format!("{nom}/{partie}")),
        })
    }
}

impl Bail {
    fn ouvert(&self) -> &Ouvert {
        self.ouvert.as_ref().expect("gardé jusqu'à sa fin")
    }

    /// Le Podman du conteneur de projet.
    pub fn moteur(&self) -> Moteur {
        projet::interieur(&self.ouvert().moteur, &self.ouvert().demande.id)
    }

    /// Le moteur de la machine, où il tourne.
    pub fn machine(&self) -> &Moteur {
        &self.ouvert().moteur
    }

    /// Un sous-conteneur peut-il y avoir ses propres limites ?
    pub fn limites(&self) -> bool {
        self.ouvert().limites
    }

    /// Un dossier privé où poser des sockets, que ses sous-conteneurs peuvent
    /// recevoir ([`Source::Sockets`]).
    pub fn dossier_de_sockets(&self) -> std::io::Result<TempDir> {
        dossier_prive(Some(self.ouvert().sockets.path()))
    }

    /// Où est, dans le conteneur de projet, ce dossier de la machine. `None` :
    /// il n'y est pas.
    pub fn source(&self, hote: &Path) -> Option<Source> {
        self.ouvert().source(hote)
    }

    /// Prépare le lancement d'un sous-conteneur, dont l'image est déjà là
    /// ([`Bail::apporter`]).
    pub fn lancer(&self, sous: &SousConteneur) -> Result<Depart, projet::Erreur> {
        let o = self.ouvert();
        let commande = sous::lancer(&o.moteur, &o.demande.id, sous, o.limites)?;
        Ok(self.depart(sous, commande))
    }

    /// Comme [`Bail::lancer`], pour une autre machine : la commande porte déjà
    /// les valeurs de ses `secrets` (voir [`sous::lancer_avec`]).
    pub fn lancer_avec(
        &self,
        sous: &SousConteneur,
        secrets: &BTreeMap<String, String>,
    ) -> Result<Depart, projet::Erreur> {
        let o = self.ouvert();
        let commande = sous::lancer_avec(&o.moteur, &o.demande.id, sous, secrets, o.limites)?;
        Ok(self.depart(sous, commande))
    }

    fn depart(&self, sous: &SousConteneur, commande: Commande) -> Depart {
        Depart {
            commande,
            retirer: remove_command(&self.moteur(), &sous.nom),
        }
    }

    /// Met dans la réserve une image du moteur de la machine, si le conteneur de
    /// projet ne la voit pas encore.
    pub async fn apporter(&self, image: &str, dire: impl Fn(&str)) -> Result<(), String> {
        let dedans = self.moteur();
        if has_image(&dedans, image).await? {
            return Ok(());
        }
        let _seule = self.maitres.remplir.lock().await;
        if has_image(&dedans, image).await? {
            return Ok(());
        }
        dire(tr!("Copie de l'image dans la réserve des projets…"));
        let vide = tempfile::tempdir().map_err(|e| e.to_string())?;
        let dehors = &self.ouvert().moteur;
        let demande = Ouverture {
            id: self.maitres.reserve.clone(),
            dossier: vide.path().to_path_buf(),
            dossiers: vec![],
        };
        let reserve = self.maitres.ouvrir(dehors, demande, |_| {}).await?;
        let sortir = dehors.commande(vec!["save".into(), image.into()]);
        let entrer = reserve.moteur().commande(vec!["load".into()]);
        copier(&sortir, &entrer)
            .await
            .map_err(|e| tr!("Copie de l'image {image} : {e}"))?;
        // Son dossier disparaît : elle se ferme avant.
        reserve.fermer_maintenant().await;
        if has_image(&dedans, image).await? {
            Ok(())
        } else {
            Err(tr!("L'image {image} n'est pas arrivée dans la réserve."))
        }
    }

    async fn fermer_maintenant(mut self) {
        let (moteur, id) = self.rendre();
        self.maitres.fermer_si_vide(&moteur, &id).await;
    }

    /// Rend le bail ; dit quel conteneur regarder.
    fn rendre(&mut self) -> (Moteur, String) {
        let o = self.ouvert();
        let qui = (o.moteur.clone(), o.demande.id.clone());
        self.ouvert = None;
        qui
    }
}

impl Drop for Bail {
    fn drop(&mut self) {
        if self.ouvert.is_none() {
            return;
        }
        let (moteur, id) = self.rendre();
        let maitres = Arc::clone(&self.maitres);
        // Sans moteur d'exécution, Binome s'arrête : [`Maitres::fermer_tout`]
        // s'en charge.
        if let Ok(ici) = tokio::runtime::Handle::try_current() {
            ici.spawn(async move {
                tokio::time::sleep(maitres.delai).await;
                maitres.fermer_si_vide(&moteur, &id).await;
            });
        }
    }
}

/// Donne à `vers` ce qu'écrit `de`.
async fn copier(de: &Commande, vers: &Commande) -> Result<(), String> {
    let rate = |e: std::io::Error| e.to_string();
    let commande = |c: &Commande| {
        let mut cmd = Command::new(&c.program);
        cmd.args(&c.args).stderr(Stdio::piped()).kill_on_drop(true);
        cmd
    };
    let mut de = commande(de);
    de.stdin(Stdio::null()).stdout(Stdio::piped());
    let mut de = detect::spawn(&mut de).await.map_err(rate)?;
    let tuyau = de.stdout.take().expect("demandée juste avant");
    let mut entrer = commande(vers);
    entrer
        .stdin(TryInto::<Stdio>::try_into(tuyau).map_err(rate)?)
        .stdout(Stdio::null());
    let vers = detect::spawn(&mut entrer).await.map_err(rate)?;
    // Elle garde le tuyau ouvert : `de` y écrirait sans fin après la mort de `vers`.
    drop(entrer);
    let tout = async { tokio::try_join!(de.wait_with_output(), vers.wait_with_output()) };
    let (de, vers) = tokio::time::timeout(BUILD_TIMEOUT, tout)
        .await
        .map_err(|_| "trop long")?
        .map_err(rate)?;
    for fin in [vers, de] {
        if !fin.status.success() {
            return Err(String::from_utf8_lossy(&fin.stderr).trim().to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
