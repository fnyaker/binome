//! `binome connecter --eteindre` (voir `docs/eteindre.md`) : une deuxième commande
//! demande à celle qui tourne de rendre tout le travail de ce PC. Elles se
//! parlent par une socket de `~/Binome/connecteur/`.

use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use anyhow::bail;
use binome_connecteur::{Entete, Lien};
use binome_distant::{ETEINDRE, Trame};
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
        "Serveur non joint : ce qui n'est pas encore parti y ira quand ce PC sera rallumé.".into(),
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
        let vieux =
            "Le serveur n'a pas compris : les deux Binome n'ont peut-être pas la même version.";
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

/// La commande `binome connecter --eteindre`.
pub async fn demander(dossier: &Path, forcer: bool) -> anyhow::Result<()> {
    let Ok(mut la) = UnixStream::connect(socket(dossier)).await else {
        println!("« binome connecter » ne tourne pas ici : tu peux éteindre ce PC.");
        return Ok(());
    };
    let ordre = if forcer { FORCER } else { &[] };
    Trame::Entree(ordre.to_vec()).ecrire(&mut la).await?;
    loop {
        match Trame::lire(&mut la).await {
            Ok(Some(Trame::Etape(t))) => println!("{t}"),
            Ok(Some(Trame::Fin(_))) => {
                println!("Tu peux éteindre ce PC.");
                return Ok(());
            }
            Ok(Some(Trame::Refus(raison))) => bail!(
                "{raison}\nRelance la même commande pour réessayer, ou ajoute --forcer pour arrêter quand même : ce qui n'est pas parti reviendra quand ce PC sera rallumé."
            ),
            _ => bail!("« binome connecter » s'est arrêté avant la fin."),
        }
    }
}
