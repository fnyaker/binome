//! Le PC est un autre programme, tué net au milieu d'un envoi : relancé, il se
//! relie avec sa clé et l'envoi reprend.
//!
//! Le programme est ce test lui-même, lancé avec une variable à lui.

mod commun;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use binome_connecteur::*;
use commun::*;
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use serde_json::json;
use tokio::net::{TcpListener, TcpStream};

const DOSSIER: &str = "BINOME_ESSAI_PC";
const TAILLE: usize = 24 << 20;

struct Tcp;

impl Route for Tcp {
    fn joindre<'a>(&'a self, a: &'a Adresse) -> BoxFuture<'a, std::io::Result<Box<dyn Prise>>> {
        async move {
            let s = TcpStream::connect((a.hote.as_str(), a.port)).await?;
            Ok(Box::new(s) as Box<dyn Prise>)
        }
        .boxed()
    }
}

/// Le rôle du PC. Lancé sans la variable, il ne fait rien.
#[tokio::test]
async fn role_du_pc() {
    let Some(dossier) = std::env::var_os(DOSSIER).map(PathBuf::from) else {
        return;
    };
    surveiller();
    let c = Connecteur::lancer(
        dossier.join("pc.json"),
        Tcp,
        Moyens::default(),
        Permis::default(),
        Delais::default(),
    )
    .unwrap();
    envoyer_jusqu_au_bout(|| c.relie(), &dossier.join("source"), "s", json!(null))
        .await
        .unwrap();
    c.arreter().await;
}

fn lancer_le_pc(dossier: &Path) -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "role_du_pc", "--test-threads=1"])
        .env(DOSSIER, dossier)
        .stdout(Stdio::null())
        .spawn()
        .unwrap()
}

#[tokio::test]
async fn tue_au_milieu_d_un_envoi_il_reprend() {
    // Le débit laisse le temps de le tuer en route.
    let debit = std::num::NonZeroU64::new(16 << 20);
    let m = Monde::nouveau(Permis {
        debit,
        ..Permis::pour([FICHIER])
    });
    let d = m.dossier.path();
    let ecoute = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = ecoute.local_addr().unwrap().port();
    let accueil = m.accueil.clone();
    tokio::spawn(async move {
        while let Ok((s, _)) = ecoute.accept().await {
            let accueil = accueil.clone();
            tokio::spawn(async move { accueil.recevoir(s).await.map(|_| ()) });
        }
    });
    let adresse = format!("http://127.0.0.1:{port}").parse().unwrap();
    let invitation = m.accueil.inviter(adresse, DIX_MINUTES).unwrap();
    Inscription::nouvelle(invitation, "PC")
        .unwrap()
        .garder(&d.join("pc.json"))
        .unwrap();
    std::fs::write(d.join("source"), contenu(TAILLE)).unwrap();
    let recus = d.join("recus");
    let reception = Reception::nouvelle(recus.clone(), u64::MAX).unwrap();
    let partiel = || -> u64 {
        std::fs::read_dir(&recus)
            .unwrap()
            .filter_map(|f| Some(f.ok()?.metadata().ok()?.len()))
            .sum()
    };

    let mut pc = lancer_le_pc(d);
    let lien = loop {
        if let Some(machine) = m.accueil.machines().first() {
            break m.accueil.attendre(&machine.id).await;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    let recevoir = async {
        let entrant = lien.accepter().await.unwrap();
        reception.recevoir(entrant).await
    };
    let tuer = async {
        while partiel() < 4 << 20 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        pc.kill().unwrap();
        pc.wait().unwrap();
    };
    let (recu, ()) = tokio::join!(recevoir, tuer);
    assert!(recu.is_err());
    assert_eq!(lien.fin().await, Fin::Coupee);
    let avant = partiel();
    assert!(avant >= 4 << 20 && avant < TAILLE as u64, "{avant}");

    let mut pc = lancer_le_pc(d);
    let id = m.id();
    let lien = loop {
        let lien = m.accueil.attendre(&id).await;
        if lien.fini().is_none() {
            break lien;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    let entrant = lien.accepter().await.unwrap();
    // Rien n'a été effacé avant de reprendre.
    assert_eq!(partiel(), avant);
    let recu = reception.recevoir(entrant).await.unwrap();
    assert!(std::fs::read(&recu.chemin).unwrap() == contenu(TAILLE));
    assert_eq!(lien.fin().await, Fin::Adieu(Adieu::Arret));
    assert!(pc.wait().unwrap().success());
    assert_eq!(m.accueil.machines().len(), 1);
}
