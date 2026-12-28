//! `binome connecter` : relie ce PC à un Binome installé sur un serveur, et
//! garde le lien tant que la commande tourne (voir `docs/connecteur.md`).
//!
//! Le PC décide de ce qu'il offre. Pour l'instant, il n'accepte aucun travail :
//! son permis est vide.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use binome_connecteur::{
    Arret, Connecteur, Delais, Etat, Inscription, Invitation, Moyens, Permis, Refus, RouteWeb,
};
use serde::{Deserialize, Serialize};

const REDEMANDER: &str =
    "Demande une nouvelle commande sur le serveur, dans Réglages, « Machines ».";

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
}

/// Ce que l'humain a choisi d'offrir ; absent : tout.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Offre {
    #[serde(skip_serializing_if = "Option::is_none")]
    coeurs: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    memoire_mo: Option<u64>,
}

impl Offre {
    /// Celle d'avant, avec ce qui vient d'être demandé.
    fn choisir(chemin: &Path, options: &Options, pc: Moyens) -> anyhow::Result<Self> {
        let mut offre: Self = match std::fs::read(chemin) {
            Ok(json) => serde_json::from_slice(&json)
                .with_context(|| format!("{} est illisible", chemin.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e).with_context(|| chemin.display().to_string()),
        };
        if options.coeurs.is_none() && options.memoire.is_none() {
            return Ok(offre);
        }
        if options.coeurs.is_some_and(|n| n > pc.coeurs) {
            bail!("Ce PC n'a que {} cœurs.", pc.coeurs);
        }
        if options.memoire.is_some_and(|n| n > memoire_max(pc)) {
            bail!("Ce PC n'a que {} Mo de mémoire.", pc.memoire_mo);
        }
        offre.coeurs = options.coeurs.or(offre.coeurs);
        offre.memoire_mo = options.memoire.or(offre.memoire_mo);
        std::fs::write(chemin, serde_json::to_vec_pretty(&offre)?)
            .with_context(|| format!("{} impossible à écrire", chemin.display()))?;
        Ok(offre)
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
        Arret::Demande => "Ce PC n'est plus relié.".into(),
        Arret::Remplacee => {
            "Une autre commande « binome connecter » a pris la place de celle-ci.".into()
        }
        Arret::Refus(Refus::Revoquee) => format!("Ce PC a été retiré du serveur. {REDEMANDER}"),
        Arret::Refus(r) => format!("Le serveur a refusé ce PC : {r}. {REDEMANDER}"),
    }
}

/// L'inscription à utiliser : celle d'une invitation neuve, à part tant que le
/// serveur n'a pas dit oui, ou celle qui a déjà servi.
fn inscription(options: &Options, neuve: &Path, gardee: &Path) -> anyhow::Result<PathBuf> {
    let Some(texte) = &options.invitation else {
        if !gardee.exists() {
            bail!("Ce PC n'est relié à aucun serveur. {REDEMANDER}");
        }
        return Ok(gardee.into());
    };
    let invitation: Invitation = texte
        .parse()
        .map_err(|e| anyhow::anyhow!("{e}. {REDEMANDER}"))?;
    let nom = options.nom.clone().unwrap_or_else(|| {
        let u = rustix::system::uname();
        u.nodename().to_string_lossy().into_owned()
    });
    Inscription::nouvelle(invitation, &nom)?
        .garder(neuve)
        .with_context(|| format!("{} impossible à écrire", neuve.display()))?;
    Ok(neuve.into())
}

pub async fn lancer(options: Options) -> anyhow::Result<()> {
    let maison = dirs::home_dir().context("dossier personnel introuvable")?;
    let dossier = maison.join("Binome").join("connecteur");
    let (neuve, gardee) = (dossier.join("nouvelle.json"), dossier.join("machine.json"));
    let chemin = inscription(&options, &neuve, &gardee)?;
    let pc = moyens_du_pc();
    let moyens = Offre::choisir(&dossier.join("offre.json"), &options, pc)?.moyens(pc);

    let serveur = Inscription::lire(&chemin)?.adresse;
    println!("Appel de {serveur}…");
    let connecteur = Connecteur::lancer(
        chemin,
        RouteWeb,
        moyens,
        Permis::default(),
        Delais::default(),
    )?;
    let mut etat = connecteur.etat();
    let mut a_garder = options.invitation.is_some();
    let mut dernier_echec = String::new();
    let fin = binome_server::fin_demandee();
    tokio::pin!(fin);
    loop {
        let vu = etat.borrow_and_update().clone();
        match vu {
            Etat::Appel => {}
            Etat::Relie(_) => {
                if std::mem::take(&mut a_garder) {
                    std::fs::rename(&neuve, &gardee)
                        .with_context(|| format!("{} impossible à écrire", gardee.display()))?;
                }
                dernier_echec.clear();
                println!(
                    "Relié à {serveur}, avec {} cœurs et {} Mo offerts. Aucun travail n'y est encore confié.\nLaisse cette commande tourner ; Ctrl+C la termine.",
                    moyens.coeurs, moyens.memoire_mo
                );
            }
            Etat::Attente(e) => {
                let echec = e.to_string();
                if echec != dernier_echec {
                    println!("Serveur non joint ({echec}). Ce PC réessaie tout seul.");
                    dernier_echec = echec;
                }
            }
            Etat::Arrete(Arret::Demande) => {
                println!("{}", explication(Arret::Demande));
                return Ok(());
            }
            Etat::Arrete(arret) => {
                if a_garder {
                    let _ = std::fs::remove_file(&neuve);
                }
                bail!(explication(arret));
            }
        }
        tokio::select! {
            r = etat.changed() => r?,
            () = &mut fin => connecteur.arreter().await,
        }
    }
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
        }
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
