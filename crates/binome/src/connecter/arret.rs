//! `binome connecter --eteindre` (voir `docs/eteindre.md`) : une deuxième commande
//! demande à celle qui tourne de rendre tout le travail de ce PC. Elles se
//! parlent par une socket de `~/Binome/connecteur/`.

use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use anyhow::bail;
use binome_connecteur::{Entete, Lien};
use binome_distant::{ETEINDRE, Trame};
use binome_langue::tr;
use serde_json::json;
use tokio::net::{UnixListener, UnixStream};

const FORCER: &[u8] = b"forcer";

fn socket(dossier: &Path) -> PathBuf {
    dossier.join("commande.sock")
}

/// Pour la commande qui garde le lien. Celle d'avant n'écoute plus.
pub fn ecouter(dossier: &Path) -> io::Result<UnixListener> {
    let ou = socket(dossier);
    let _ = std::fs::remove_file(&ou);
    let ecoute = UnixListener::bind(&ou)?;
    std::fs::set_permissions(&ou, std::fs::Permissions::from_mode(0o600))?;
    Ok(ecoute)
}

/// Demande au serveur d'arrêter ce qui travaille ici, et raconte à `ici`. Rend
/// `true` quand il ne reste qu'à fermer le connecteur.
pub async fn rendre(ici: &mut UnixStream, lien: Option<Lien>) -> io::Result<bool> {
    let Some(Trame::Entree(ordre)) = Trame::lire(ici).await? else {
        return Ok(false);
    };
    let coupe = Trame::Etape(
        tr!("Serveur non joint : ce qui n'est pas encore parti y ira quand ce PC sera rallumé.")
            .into(),
    );
    let Some(lien) = lien.filter(|l| l.fini().is_none()) else {
        coupe.ecrire(ici).await?;
        return Ok(true);
    };
    let entete = Entete {
        genre: ETEINDRE.into(),
        details: json!({ "forcer": ordre == FORCER }),
    };
    let Ok(mut flux) = lien.ouvrir(entete).await else {
        let vieux = tr!(
            "Le serveur n'a pas compris : les deux Binome n'ont peut-être pas la même version."
        );
        Trame::Refus(vieux.into()).ecrire(ici).await?;
        return Ok(false);
    };
    loop {
        match Trame::lire(&mut flux).await {
            Ok(Some(Trame::Fin(_))) => return Ok(true),
            Ok(Some(refus @ Trame::Refus(_))) => {
                refus.ecrire(ici).await?;
                return Ok(false);
            }
            Ok(Some(etape)) => etape.ecrire(ici).await?,
            _ => {
                coupe.ecrire(ici).await?;
                return Ok(true);
            }
        }
    }
}

/// Un texte venu d'ailleurs, sans rien qui commande le terminal : il cite des
/// fichiers dont un agent a choisi le nom.
fn propre(texte: &str) -> String {
    texte.replace(|c: char| c.is_control() && c != '\n', "\u{fffd}")
}

/// La commande `binome connecter --eteindre`.
pub async fn demander(dossier: &Path, forcer: bool) -> anyhow::Result<()> {
    let Ok(mut la) = UnixStream::connect(socket(dossier)).await else {
        println!(
            "{}",
            tr!("« binome connecter » ne tourne pas ici : tu peux éteindre ce PC.")
        );
        return Ok(());
    };
    let ordre = if forcer { FORCER } else { &[] };
    Trame::Entree(ordre.to_vec()).ecrire(&mut la).await?;
    loop {
        match Trame::lire(&mut la).await {
            Ok(Some(Trame::Etape(t))) => println!("{}", propre(&t)),
            Ok(Some(Trame::Fin(_))) => {
                println!("{}", tr!("Tu peux éteindre ce PC."));
                return Ok(());
            }
            Ok(Some(Trame::Refus(raison))) => bail!(
                "{}",
                tr!(
                    "{}\nRelance la même commande pour réessayer, ou ajoute --forcer pour arrêter quand même : ce qui n'est pas parti reviendra quand ce PC sera rallumé.",
                    propre(&raison)
                )
            ),
            _ => bail!("{}", tr!("« binome connecter » s'est arrêté avant la fin.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_connecteur::*;
    use futures_util::future::BoxFuture;
    use std::sync::Arc;

    /// Un serveur dans le même programme.
    struct Fil(Arc<Accueil>);

    impl Route for Fil {
        fn joindre<'a>(&'a self, _: &'a Adresse) -> BoxFuture<'a, io::Result<Box<dyn Prise>>> {
            let (ici, la_bas) = tokio::io::duplex(65_536);
            let accueil = self.0.clone();
            tokio::spawn(async move { accueil.recevoir(la_bas).await.map(|_| ()) });
            Box::pin(async { Ok(Box::new(ici) as Box<dyn Prise>) })
        }
    }

    /// Ce que lit la commande `--eteindre`, et si le connecteur peut fermer.
    async fn demande(lien: Option<Lien>, ordre: &[u8]) -> (Vec<Trame>, bool) {
        let (mut elle, mut ici) = UnixStream::pair().unwrap();
        Trame::Entree(ordre.to_vec())
            .ecrire(&mut elle)
            .await
            .unwrap();
        let rendu = rendre(&mut ici, lien).await.unwrap();
        drop(ici);
        let mut lu = Vec::new();
        while let Some(t) = Trame::lire(&mut elle).await.unwrap() {
            lu.push(t);
        }
        (lu, rendu)
    }

    #[test]
    fn ce_qui_s_affiche_ne_commande_pas_le_terminal() {
        // Un agent choisit le nom des fichiers qu'il laisse sur ce PC.
        assert_eq!(
            propre("a\u{1b}]52;c;eA==\u{7}é\u{9b}\r\nb"),
            "a�]52;c;eA==�é��\nb"
        );
    }

    #[tokio::test]
    async fn un_refus_s_affiche_sans_commande_de_terminal() {
        let d = tempfile::tempdir().unwrap();
        let ecoute = ecouter(d.path()).unwrap();
        let repondre = async {
            let (mut ici, _) = ecoute.accept().await.unwrap();
            Trame::lire(&mut ici).await.unwrap();
            let refus = Trame::Refus("non\u{1b}[2J".into());
            refus.ecrire(&mut ici).await.unwrap();
            std::future::pending::<()>().await;
        };
        let dit = tokio::select! {
            dit = demander(d.path(), false) => dit.unwrap_err().to_string(),
            () = repondre => unreachable!(),
        };
        assert!(dit.starts_with("non�[2J\nRelance"), "{dit:?}");
    }

    #[tokio::test]
    async fn ce_que_dit_le_serveur_arrive_et_la_fin_attend_la_fermeture() {
        let d = tempfile::tempdir().unwrap();
        let relier = async |permis| {
            let accueil = Accueil::nouveau(
                Identite::nouvelle().unwrap(),
                Registre::ouvrir(d.path().join("machines.json")).unwrap(),
                permis,
                Delais::default(),
            );
            let invitation = accueil
                .inviter(
                    "https://a.b".parse().unwrap(),
                    std::time::Duration::from_secs(60),
                )
                .unwrap();
            let chemin = d.path().join("pc.json");
            let inscription = Inscription::nouvelle(invitation, "PC").unwrap();
            inscription.garder(&chemin).unwrap();
            let (rien, moyens) = (Permis::default(), Moyens::default());
            let route = Fil(accueil.clone());
            let pc = Connecteur::lancer(chemin, route, moyens, rien, Delais::default()).unwrap();
            let lien = pc.relie().await.unwrap();
            let machine = accueil.machines().last().unwrap().id.clone();
            (pc, lien, accueil.attendre(&machine).await)
        };
        let (pc, lien, serveur) = relier(Permis::pour([ETEINDRE])).await;
        let etape = Trame::Etape("un".into());
        let non = Trame::Refus("non".into());
        for (ordre, dites, vues, fini) in [
            // La fin ne se dit qu'une fois tout fermé ici.
            (
                FORCER,
                vec![etape.clone(), Trame::Fin(0)],
                vec![etape.clone()],
                true,
            ),
            (&[][..], vec![non.clone()], vec![non.clone()], false),
        ] {
            let repondre = async {
                let mut e = serveur.accepter().await.unwrap();
                assert_eq!(e.entete.details["forcer"], ordre == FORCER);
                for t in &dites {
                    t.ecrire(&mut e.flux).await.unwrap();
                }
            };
            let (vu, ()) = tokio::join!(demande(Some(lien.clone()), ordre), repondre);
            assert_eq!(vu, (vues, fini));
        }

        let coupe = |vu: (Vec<Trame>, bool)| {
            assert!(vu.1);
            assert!(matches!(&vu.0[..], [Trame::Etape(t)] if t.contains("Serveur non joint")));
        };
        let raccrocher = async { drop(serveur.accepter().await) };
        let (vu, ()) = tokio::join!(demande(Some(lien.clone()), &[]), raccrocher);
        coupe(vu);
        coupe(demande(None, &[]).await);
        pc.arreter().await;
        coupe(demande(Some(lien), &[]).await);

        // Un serveur d'avant cet ordre.
        let (_pc, lien, _serveur) = relier(Permis::default()).await;
        let (vu, fini) = demande(Some(lien), &[]).await;
        assert!(!fini && matches!(&vu[..], [Trame::Refus(t)] if t.contains("même version")));
    }
}
