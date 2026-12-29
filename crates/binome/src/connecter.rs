//! `binome connecter` : relie ce PC à un Binome installé sur un serveur, et
//! garde le lien tant que la commande tourne (voir `docs/connecteur.md`).
//!
//! Le PC décide de ce qu'il offre : rien, tant que son humain n'a pas dit pour
//! quels projets.

mod arret;
mod miroirs;
mod service;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, bail};
use binome_agents::container::{RuntimeChoice, find_runtimes, pick};
use binome_agents::detect::search_dirs;
use binome_connecteur::{
    Arret, Conditions, Connecteur, Delais, Entrant, Etat, Inscription, Invitation, Lien, Moyens,
    Permis, Refus, RouteWeb,
};
use binome_distant::{Atelier, CONTENEUR, DOSSIER, Limites, OFFRE, Trame};
use binome_langue::{dire, texte, tr};
use binome_maitre::gestion::{self, Maitres};
use binome_maitre::nom_valable;
use serde::{Deserialize, Serialize};
use tokio::net::UnixStream;
use tokio::task::JoinSet;

use miroirs::{Dedans, Miroirs, offrir};
use service::Service;

const REDEMANDER: &str =
    texte!("Demande une nouvelle commande sur le serveur, dans Réglages, « Machines ».");

/// Pour retirer les conteneurs qui tournent encore à la fin.
const RANGER: Duration = Duration::from_secs(60);

/// Un worker qui s'inscrit n'attend pas plus un serveur qui ne répond pas.
const INSCRIRE: Duration = Duration::from_secs(10);

#[derive(clap::Args)]
pub struct Options {
    /// L'invitation donnée par le serveur, la première fois. Ensuite, ce PC
    /// s'en souvient.
    invitation: Option<String>,

    /// Le nom à montrer sur le serveur. Par défaut : celui du PC.
    #[arg(long, requires = "invitation")]
    nom: Option<String>,

    /// Les cœurs à offrir, au plus. Gardé pour les fois suivantes ; par défaut,
    /// tous.
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
    coeurs: Option<u32>,

    /// La mémoire à offrir, au plus, en Mo. Gardée pour les fois suivantes ;
    /// par défaut, toute.
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    memoire: Option<u64>,

    /// Les projets dont ce PC lance les conteneurs : « tous », « aucun », ou
    /// leurs identifiants, séparés par des virgules. Gardé pour les fois
    /// suivantes ; par défaut, aucun.
    #[arg(long)]
    projets: Option<Projets>,

    /// Inscrit cette machine comme worker, puis rend la main : un service la
    /// garde ensuite reliée (docs/workers.md). Sauf choix contraire, elle
    /// accepte tous les projets.
    #[arg(long, requires = "invitation")]
    worker: bool,

    /// Garde ce PC relié par un service de ta session, relancé à chaque
    /// ouverture (Linux). Relancé avec un programme plus récent : le met à jour.
    #[arg(long, conflicts_with = "worker")]
    installer: bool,

    /// Défait --installer et oublie le serveur. Garde les copies des projets.
    #[arg(long, exclusive = true)]
    retirer: bool,

    /// Rend au serveur tout le travail en cours sur ce PC, sans attendre qu'il
    /// finisse, puis dit quand l'éteindre.
    #[arg(long, conflicts_with_all = ["invitation", "coeurs", "memoire", "projets", "installer"])]
    eteindre: bool,

    /// Avec --eteindre : n'attend pas ce qui bloque ou traîne.
    #[arg(long, requires = "eteindre")]
    forcer: bool,
}

/// Relancer la commande ne changerait rien : il faut l'humain.
#[derive(Debug)]
pub struct Definitif(String);

impl Definitif {
    /// Le code de fin (`EX_CONFIG`), que connaît `binome-worker.service`.
    pub const CODE: i32 = 78;
}

impl std::fmt::Display for Definitif {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Definitif {}

/// Les projets acceptés.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Projets {
    #[default]
    Aucun,
    Tous,
    Seulement(BTreeSet<String>),
}

impl FromStr for Projets {
    type Err = String;

    fn from_str(texte: &str) -> Result<Self, String> {
        match texte {
            "tous" => return Ok(Self::Tous),
            "aucun" => return Ok(Self::Aucun),
            _ => {}
        }
        let ids: BTreeSet<String> = texte.split(',').map(|id| id.trim().into()).collect();
        match ids.iter().find(|id| !nom_valable(id)) {
            Some(faux) => Err(tr!("« {faux} » n'est pas l'identifiant d'un projet")),
            None => Ok(Self::Seulement(ids)),
        }
    }
}

impl Projets {
    /// Ce que le serveur peut ouvrir ici.
    fn permis(&self) -> Permis {
        let conditions = match self {
            Self::Aucun => return Permis::default(),
            Self::Tous => Conditions::new(),
            Self::Seulement(ids) => [("projet".into(), ids.clone())].into(),
        };
        Permis {
            genres: [
                (CONTENEUR.into(), conditions.clone()),
                (DOSSIER.into(), conditions),
                (OFFRE.into(), Conditions::new()),
            ]
            .into(),
            debit: None,
        }
    }

    /// Ceux que le serveur peut confier à ce PC ; `None` : tous.
    fn liste(&self) -> Option<BTreeSet<String>> {
        match self {
            Self::Aucun => Some(BTreeSet::new()),
            Self::Tous => None,
            Self::Seulement(ids) => Some(ids.clone()),
        }
    }

    fn dit(&self) -> String {
        match self {
            Self::Aucun => {
                tr!("Il ne lance aucun conteneur : choisis tes projets avec --projets.").into()
            }
            Self::Tous => tr!("Il lance les conteneurs de tous les projets.").into(),
            Self::Seulement(ids) => {
                let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
                tr!("Il lance les conteneurs de : {}.", ids.join(", "))
            }
        }
    }
}

/// Ce que l'humain a choisi d'offrir ; absent : tout.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Offre {
    #[serde(skip_serializing_if = "Option::is_none")]
    coeurs: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    memoire_mo: Option<u64>,
    projets: Projets,
}

impl Offre {
    /// Celle d'avant, avec ce qui vient d'être demandé.
    fn choisir(chemin: &Path, options: &Options, pc: Moyens) -> anyhow::Result<Self> {
        let mut offre: Self = match std::fs::read(chemin) {
            Ok(json) => serde_json::from_slice(&json)
                .with_context(|| tr!("{} est illisible", chemin.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e).with_context(|| chemin.display().to_string()),
        };
        // Personne ne viendra le régler : un worker neuf sert à tout.
        let neuf = options.worker && !chemin.exists();
        let projets = options.projets.clone().or(neuf.then_some(Projets::Tous));
        if options.coeurs.is_none() && options.memoire.is_none() && projets.is_none() {
            return Ok(offre);
        }
        if options.coeurs.is_some_and(|n| n > pc.coeurs) {
            bail!("{}", tr!("Ce PC n'a que {} cœurs.", pc.coeurs));
        }
        if options.memoire.is_some_and(|n| n > memoire_max(pc)) {
            bail!("{}", tr!("Ce PC n'a que {} Mo de mémoire.", pc.memoire_mo));
        }
        offre.coeurs = options.coeurs.or(offre.coeurs);
        offre.memoire_mo = options.memoire.or(offre.memoire_mo);
        if let Some(projets) = projets {
            offre.projets = projets;
        }
        std::fs::write(chemin, serde_json::to_vec_pretty(&offre)?)
            .with_context(|| tr!("{} impossible à écrire", chemin.display()))?;
        Ok(offre)
    }

    /// L'humain a-t-il choisi un plafond ?
    fn limite(&self) -> bool {
        self.coeurs.is_some() || self.memoire_mo.is_some()
    }

    /// Jamais plus que ce que le PC a, même s'il a changé depuis.
    fn moyens(&self, pc: Moyens) -> Moyens {
        Moyens {
            coeurs: self.coeurs.map_or(pc.coeurs, |n| n.min(pc.coeurs)),
            memoire_mo: self
                .memoire_mo
                .map_or(pc.memoire_mo, |n| n.min(memoire_max(pc))),
        }
    }
}

/// De quoi faire travailler des agents ici.
struct Travaux {
    atelier: Arc<Atelier>,
    miroirs: Arc<Miroirs>,
    projets: Projets,
}

/// Ce qu'il faut pour cela, si ce PC accepte des projets.
fn travaux(offre: &Offre, moyens: Moyens, dossier: &Path) -> anyhow::Result<Option<Arc<Travaux>>> {
    if offre.projets == Projets::Aucun {
        return Ok(None);
    }
    if moyens.memoire_mo == 0 {
        bail!(
            "{}",
            tr!("La mémoire de ce PC ne se lit pas : dis combien offrir avec --memoire (en Mo).")
        );
    }
    let moteur = pick(&find_runtimes(&search_dirs()), RuntimeChoice::Auto);
    let moteur = moteur.ok().flatten().context(
        tr!("Aucun moteur de conteneurs sur ce PC : installe Podman (ou Docker), ou relance avec --projets aucun."),
    )?;
    // Un Binome peut aussi tourner sur ce PC : il a sa propre réserve d'images.
    let maitres = Maitres::new(
        Box::new(binome_server::sortie_des_images),
        "reserve-distant",
        gestion::DELAI,
    );
    let limites = Limites {
        moyens,
        strictes: offre.limite(),
    };
    let miroirs = Miroirs::nouveaux(dossier);
    let dossiers = Box::new(Dedans(miroirs.clone()));
    Ok(Some(Arc::new(Travaux {
        atelier: Atelier::nouveau(moteur, maitres, dossiers, limites),
        miroirs,
        projets: offre.projets.clone(),
    })))
}

impl Travaux {
    async fn servir(&self, lien: &Lien, entrant: Entrant) {
        match entrant.entete.genre.as_str() {
            DOSSIER => self.miroirs.echanger(entrant).await,
            OFFRE => offrir(entrant, self.projets.liste()).await,
            _ => self.atelier.servir(lien, entrant).await,
        }
    }
}

/// Répond à ce que le serveur demande sur ce lien, jusqu'à sa fin et celle de
/// tous les conteneurs lancés.
async fn repondre(travaux: Arc<Travaux>, lien: Lien) {
    let mut en_cours = JoinSet::new();
    while let Some(entrant) = lien.accepter().await {
        let (travaux, lien) = (travaux.clone(), lien.clone());
        en_cours.spawn(async move { travaux.servir(&lien, entrant).await });
        while en_cours.try_join_next().is_some() {}
    }
    en_cours.join_all().await;
}

/// Une mémoire illisible (0) ne limite rien : l'humain la connaît.
fn memoire_max(pc: Moyens) -> u64 {
    match pc.memoire_mo {
        0 => u64::MAX,
        n => n,
    }
}

fn moyens_du_pc() -> Moyens {
    let coeurs = std::thread::available_parallelism().map_or(1, |n| n.get());
    Moyens {
        coeurs: coeurs.try_into().unwrap_or(u32::MAX),
        memoire_mo: binome_agents::places::memoire_du_pc().unwrap_or_default(),
    }
}

/// Pourquoi le connecteur s'est arrêté de lui-même.
fn explication(arret: Arret) -> String {
    match arret {
        Arret::Demande => tr!("Ce PC n'est plus relié.").into(),
        Arret::Remplacee => {
            tr!("Une autre commande « binome connecter » a pris la place de celle-ci.").into()
        }
        Arret::Refus(Refus::Revoquee) => {
            tr!("Ce PC a été retiré du serveur. {}", dire(REDEMANDER))
        }
        Arret::Refus(r) => tr!("Le serveur a refusé ce PC : {r}. {}", dire(REDEMANDER)),
    }
}

/// L'inscription à utiliser : celle d'une invitation neuve, à part tant que le
/// serveur n'a pas dit oui, ou celle qui a déjà servi.
fn inscription(options: &Options, neuve: &Path, gardee: &Path) -> anyhow::Result<PathBuf> {
    let Some(texte) = &options.invitation else {
        if !gardee.exists() {
            bail!(Definitif(tr!(
                "Ce PC n'est relié à aucun serveur. {}",
                dire(REDEMANDER)
            )));
        }
        return Ok(gardee.into());
    };
    let invitation: Invitation = texte
        .parse()
        .map_err(|e| anyhow::anyhow!("{e}. {}", dire(REDEMANDER)))?;
    let nom = options.nom.clone().unwrap_or_else(|| {
        let u = rustix::system::uname();
        u.nodename().to_string_lossy().into_owned()
    });
    let mut inscription = Inscription::nouvelle(invitation, &nom)?;
    inscription.worker = options.worker;
    inscription
        .garder(neuve)
        .with_context(|| tr!("{} impossible à écrire", neuve.display()))?;
    Ok(neuve.into())
}

/// Inscrit cette machine, ou retrouve l'inscription qu'elle avait auprès du même
/// serveur, puis coupe : son service prend la suite.
async fn inscrire(
    neuve: &Path,
    gardee: &Path,
    moyens: Moyens,
    permis: Permis,
) -> anyhow::Result<()> {
    let invitee = Inscription::lire(neuve)?;
    let ancienne = Inscription::lire(gardee).ok();
    let retrouvee = ancienne.and_then(|a| invitee.retrouvee(&a));
    let serveur = invitee.adresse.clone();
    println!("{}", tr!("Appel de {serveur}…"));
    for i in retrouvee.into_iter().chain([invitee]) {
        i.garder(neuve)?;
        let c = Connecteur::lancer(
            neuve.into(),
            RouteWeb,
            moyens,
            permis.clone(),
            Delais::default(),
        )?;
        let mut etat = c.etat();
        let jouee = etat.wait_for(|e| matches!(e, Etat::Relie(_) | Etat::Arrete(_)));
        let _ = tokio::time::timeout(INSCRIRE, jouee).await;
        let vu = etat.borrow().clone();
        c.arreter().await;
        match vu {
            Etat::Relie(_) => {
                std::fs::rename(neuve, gardee)
                    .with_context(|| tr!("{} impossible à écrire", gardee.display()))?;
                println!("{}", tr!("Inscrit auprès de {serveur}."));
                return Ok(());
            }
            // Retiré du serveur : l'invitation le fait revenir, avec une clé neuve.
            Etat::Arrete(Arret::Refus(Refus::Revoquee | Refus::Inconnue)) => {}
            Etat::Arrete(arret) => bail!(Definitif(explication(arret))),
            Etat::Attente(e) => bail!("{}", tr!("Le serveur {serveur} n'a pas répondu ({e}).")),
            Etat::Appel => break,
        }
    }
    bail!("{}", tr!("Le serveur {serveur} n'a pas répondu."))
}

pub async fn lancer(options: Options) -> anyhow::Result<()> {
    let maison = dirs::home_dir().context(tr!("dossier personnel introuvable"))?;
    let dossier = maison.join("Binome").join("connecteur");
    if options.eteindre {
        return arret::demander(&dossier, options.forcer).await;
    }
    let service = Service::nouveau(&maison, &dossier);
    if options.retirer {
        return service.retirer();
    }
    if options.installer {
        service::verifier(&mut std::io::stdin().lock())?;
    }
    let (neuve, gardee) = (dossier.join("nouvelle.json"), dossier.join("machine.json"));
    let chemin = inscription(&options, &neuve, &gardee)?;
    let pc = moyens_du_pc();
    let offre = Offre::choisir(&dossier.join("offre.json"), &options, pc)?;
    let moyens = offre.moyens(pc);
    let travaux = travaux(&offre, moyens, &dossier)?;
    let permis = offre.projets.permis();
    if options.worker {
        return inscrire(&neuve, &gardee, moyens, permis).await;
    }
    if options.installer {
        if options.invitation.is_some() {
            let tournait = service.suspendre()?;
            let inscrit = inscrire(&neuve, &gardee, moyens, permis).await;
            if inscrit.is_err() && tournait {
                service.reprendre()?;
            }
            inscrit?;
        }
        return service.installer();
    }

    let serveur = Inscription::lire(&chemin)?.adresse;
    println!("{}", tr!("Appel de {serveur}…"));
    let connecteur = Connecteur::lancer(chemin, RouteWeb, moyens, permis, Delais::default())?;
    let mut etat = connecteur.etat();
    let mut a_garder = options.invitation.is_some();
    let mut dernier_echec = String::new();
    // Rien de neuf à dire quand seule la commande d'à côté a parlé.
    let mut change = true;
    let fin = binome_server::fin_demandee();
    tokio::pin!(fin);
    let mut en_cours = JoinSet::new();
    let ecoute = arret::ecouter(&dossier).context(tr!("socket de cette commande"))?;
    let (rendu, mut a_fermer) = tokio::sync::mpsc::unbounded_channel();
    // Qui attend de savoir que tout est fermé ici.
    let mut a_prevenir: Vec<UnixStream> = Vec::new();
    let fini = async {
    loop {
        let vu = change.then(|| etat.borrow_and_update().clone());
        match vu {
            None | Some(Etat::Appel) => {}
            Some(Etat::Relie(lien)) => {
                if let Some(travaux) = &travaux {
                    en_cours.spawn(repondre(travaux.clone(), lien));
                }
                if std::mem::take(&mut a_garder) {
                    std::fs::rename(&neuve, &gardee)
                        .with_context(|| tr!("{} impossible à écrire", gardee.display()))?;
                }
                dernier_echec.clear();
                println!("{}", tr!(
                    "Relié à {serveur}, avec {} cœurs et {} Mo offerts. {}\nLaisse cette commande tourner ; Ctrl+C la termine.",
                    moyens.coeurs,
                    moyens.memoire_mo,
                    offre.projets.dit()
                ));
            }
            Some(Etat::Attente(e)) => {
                let echec = e.to_string();
                if echec != dernier_echec {
                    println!("{}", tr!("Serveur non joint ({echec}). Ce PC réessaie tout seul."));
                    dernier_echec = echec;
                }
            }
            Some(Etat::Arrete(Arret::Demande)) => {
                println!("{}", explication(Arret::Demande));
                return Ok(());
            }
            Some(Etat::Arrete(arret)) => {
                if a_garder {
                    let _ = std::fs::remove_file(&neuve);
                }
                bail!(Definitif(explication(arret)));
            }
        }
        change = tokio::select! {
            r = etat.changed() => r.map(|()| true)?,
            () = &mut fin => {
                connecteur.arreter().await;
                true
            }
            Some(ici) = a_fermer.recv() => {
                a_prevenir.push(ici);
                connecteur.arreter().await;
                true
            }
            Ok((mut ici, _)) = ecoute.accept() => {
                let lien = match &*etat.borrow() {
                    Etat::Relie(lien) => Some(lien.clone()),
                    _ => None,
                };
                let rendu = rendu.clone();
                tokio::spawn(async move {
                    if let Ok(true) = arret::rendre(&mut ici, lien).await {
                        let _ = rendu.send(ici);
                    }
                });
                false
            }
        };
    }
    }
    .await;
    connecteur.arreter().await;
    // Le lien est fini : chaque conteneur se retire de lui-même.
    let _ = tokio::time::timeout(RANGER, en_cours.join_all()).await;
    if let Some(travaux) = travaux {
        travaux.atelier.fermer().await;
    }
    for mut ici in a_prevenir {
        let _ = Trame::Fin(0).ecrire(&mut ici).await;
    }
    fini
}

#[cfg(test)]
mod tests {
    use super::*;

    const PC: Moyens = Moyens {
        coeurs: 8,
        memoire_mo: 16_000,
    };

    fn options(coeurs: Option<u32>, memoire: Option<u64>) -> Options {
        Options {
            invitation: None,
            nom: None,
            coeurs,
            memoire,
            projets: None,
            worker: false,
            installer: false,
            retirer: false,
            eteindre: false,
            forcer: false,
        }
    }

    #[test]
    fn les_projets_choisis_se_gardent_et_font_le_permis() {
        let d = tempfile::tempdir().unwrap();
        let chemin = d.path().join("offre.json");
        let choisir = |texte: Option<&str>| {
            let projets = texte.map(|t| t.parse().unwrap());
            let options = Options {
                projets,
                ..options(None, None)
            };
            Offre::choisir(&chemin, &options, PC).unwrap()
        };
        let admet = |o: &Offre| {
            ["p1", "p2", "p3"].map(|p| {
                o.projets.permis().admet(&binome_connecteur::Entete {
                    genre: CONTENEUR.into(),
                    details: serde_json::json!({ "projet": p }),
                })
            })
        };
        assert_eq!(admet(&choisir(None)), [false; 3]);
        for texte in ["p1, p2", "tous", "aucun"] {
            let o = choisir(Some(texte));
            assert_eq!(admet(&o), admet(&choisir(None)), "{texte}");
            let voulu = match texte {
                "tous" => ([true; 3], "tous les projets"),
                "aucun" => ([false; 3], "aucun conteneur"),
                _ => ([true, true, false], "p1, p2."),
            };
            assert_eq!(admet(&o), voulu.0);
            assert!(o.projets.dit().contains(voulu.1), "{}", o.projets.dit());
            // Ce qui est annoncé est ce qui est permis.
            let annonce = o.projets.liste();
            let annonces =
                ["p1", "p2", "p3"].map(|p| annonce.as_ref().is_none_or(|l| l.contains(p)));
            assert_eq!(annonces, voulu.0);
        }
        // Rien d'autre n'est ouvert au serveur.
        assert_eq!(Projets::Tous.permis().genres.len(), 3);
        for faux in ["", "a,", "../x", "a b"] {
            assert!(faux.parse::<Projets>().is_err(), "{faux}");
        }
        // Le fichier d'avant ce réglage.
        std::fs::write(&chemin, r#"{"coeurs":2}"#).unwrap();
        assert_eq!(choisir(None).projets, Projets::Aucun);
    }

    #[test]
    fn sans_memoire_connue_ce_pc_ne_lance_rien() {
        let d = tempfile::tempdir().unwrap();
        let moyens = Moyens {
            memoire_mo: 0,
            ..PC
        };
        let mut offre = Offre::default();
        assert!(travaux(&offre, moyens, d.path()).unwrap().is_none());
        offre.projets = Projets::Tous;
        let dit = travaux(&offre, moyens, d.path()).err().unwrap();
        assert!(dit.to_string().contains("--memoire"), "{dit}");
    }

    #[test]
    fn un_seul_plafond_choisi_suffit() {
        let limite = |coeurs, memoire_mo| {
            let projets = Projets::Tous;
            Offre {
                coeurs,
                memoire_mo,
                projets,
            }
            .limite()
        };
        assert!(limite(Some(2), None) && limite(None, Some(4000)));
        assert!(!limite(None, None));
    }

    #[test]
    fn l_offre_se_garde_et_ne_depasse_jamais_le_pc() {
        let d = tempfile::tempdir().unwrap();
        let chemin = d.path().join("offre.json");
        let moyens = |o: Options| {
            let offre = Offre::choisir(&chemin, &o, PC).map_err(|e| e.to_string())?;
            let m = offre.moyens(PC);
            Ok::<_, String>((m.coeurs, m.memoire_mo))
        };
        assert_eq!(moyens(options(None, None)), Ok((8, 16_000)));
        assert!(!chemin.exists());
        assert_eq!(moyens(options(Some(8), None)), Ok((8, 16_000)));
        assert_eq!(moyens(options(Some(2), None)), Ok((2, 16_000)));
        assert_eq!(moyens(options(None, Some(16_000))), Ok((2, 16_000)));
        assert_eq!(moyens(options(None, Some(4_000))), Ok((2, 4_000)));
        assert_eq!(moyens(options(None, None)), Ok((2, 4_000)));
        assert!(
            moyens(options(Some(9), None))
                .unwrap_err()
                .contains("8 cœurs")
        );
        assert!(
            moyens(options(None, Some(16_001)))
                .unwrap_err()
                .contains("16000 Mo")
        );
        assert_eq!(moyens(options(None, None)), Ok((2, 4_000)));

        // Le PC a perdu de la mémoire et des cœurs depuis.
        let petit = Moyens {
            coeurs: 1,
            memoire_mo: 1_000,
        };
        let offre = Offre::choisir(&chemin, &options(None, None), petit).unwrap();
        assert_eq!(offre.moyens(petit), petit);

        // macOS : la mémoire ne se lit pas, l'humain la dit.
        let muet = Moyens {
            memoire_mo: 0,
            ..PC
        };
        let offre = Offre::choisir(&chemin, &options(None, Some(99_000)), muet).unwrap();
        assert_eq!(offre.moyens(muet).memoire_mo, 99_000);
        assert_eq!(Offre::default().moyens(muet).memoire_mo, 0);

        std::fs::write(&chemin, "{").unwrap();
        assert!(
            moyens(options(None, None))
                .unwrap_err()
                .contains("illisible")
        );
        std::fs::remove_file(&chemin).unwrap();
        std::fs::create_dir(&chemin).unwrap();
        assert!(moyens(options(None, None)).is_err());
    }

    #[test]
    fn chaque_arret_dit_quoi_faire() {
        assert!(explication(Arret::Remplacee).contains("autre commande"));
        for r in [Refus::Revoquee, Refus::CodeInvalide, Refus::Inconnue] {
            assert!(explication(Arret::Refus(r)).ends_with(REDEMANDER));
        }
        assert!(explication(Arret::Refus(Refus::Revoquee)).contains("retiré"));
        assert!(explication(Arret::Refus(Refus::CodeInvalide)).contains("périmé"));
    }
}
