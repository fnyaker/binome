//! Pour les tests : un PC relié dans le même programme, dont seul l'échange du
//! dossier répond.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use binome_connecteur::*;
use binome_distant::{Comptoir, DOSSIER, Distant};
use binome_miroir::{Poste, sur_un_flux};
use futures_util::future::BoxFuture;

/// Le chemin du PC au serveur.
struct Fil(Arc<Accueil>);

impl Route for Fil {
    fn joindre<'a>(&'a self, _: &'a Adresse) -> BoxFuture<'a, std::io::Result<Box<dyn Prise>>> {
        let (ici, la_bas) = tokio::io::duplex(65_536);
        let accueil = self.0.clone();
        tokio::spawn(async move { accueil.recevoir(la_bas).await.map(|_| ()) });
        Box::pin(async { Ok(Box::new(ici) as Box<dyn Prise>) })
    }
}

/// Relie un PC, qui garde ce qu'il faut dans `racine`.
pub(super) async fn relier(
    accueil: &Arc<Accueil>,
    racine: &Path,
    nom: &str,
    permis: Permis,
) -> (Connecteur, Lien) {
    let adresse = "https://a.b".parse().unwrap();
    let invitation = accueil.inviter(adresse, Duration::from_secs(60)).unwrap();
    let chemin = racine.join(format!("{nom}.json"));
    let inscription = Inscription::nouvelle(invitation, nom).unwrap();
    inscription.garder(&chemin).unwrap();
    let route = Fil(accueil.clone());
    let pc = Connecteur::lancer(chemin, route, Moyens::default(), permis, Delais::default());
    let pc = pc.unwrap();
    let lien = pc.relie().await.unwrap();
    (pc, lien)
}

/// Un PC, qui garde son miroir dans `racine`, vu du serveur pour `projet`.
pub(super) async fn pc(racine: &Path, projet: &str) -> (Connecteur, Distant) {
    let accueil = Accueil::nouveau(
        Identite::nouvelle().unwrap(),
        Registre::ouvrir(racine.join("machines.json")).unwrap(),
        Permis::default(),
        Delais::default(),
    );
    let (pc, lien) = relier(&accueil, racine, "PC", Permis::pour([DOSSIER])).await;
    let poste = Arc::new(Poste::nouveau(racine.join("pc")));
    tokio::spawn(async move {
        while let Some(e) = lien.accepter().await {
            let poste = poste.clone();
            let id = e.entete.details["projet"].as_str().unwrap().to_owned();
            sur_un_flux(e.flux, move |de, vers| poste.servir(&id, de, vers))
                .await
                .unwrap();
        }
    });
    let lien = accueil.attendre(&accueil.machines()[0].id).await;
    let comptoir = Comptoir::nouveau("aucun".into(), &[], &[]);
    (pc, comptoir.chez("m1", lien, projet))
}
