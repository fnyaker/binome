//! L'inscription, la reconnexion, le retrait d'une machine.

mod commun;

use std::sync::atomic::Ordering;
use std::time::Duration;

use binome_connecteur::*;
use commun::*;
use tokio::io::AsyncWriteExt;
use tokio::time::{Instant, sleep, timeout};

#[tokio::test(start_paused = true)]
async fn s_inscrit_une_fois_puis_revient_avec_sa_cle() {
    let m = Monde::nouveau(Permis::pour(["avis"]));
    let chemin = m.inscription("Mon PC");
    let c = m.lancer(chemin.clone(), Permis::pour(["conteneur"]));
    let pc = c.relie().await.unwrap();
    let inscrites = m.accueil.machines();
    assert_eq!(inscrites.len(), 1);
    assert_eq!(inscrites[0].nom, "mon-pc");
    assert_eq!(inscrites[0].moyens, MOYENS);
    assert!(Inscription::lire(&chemin).unwrap().confirmee());

    // Chacun sait ce que l'autre permet.
    let serveur = m.accueil.attendre(&m.id()).await;
    assert_eq!(pc.permis_distant(), Permis::pour(["avis"]));
    assert_eq!(serveur.permis_distant(), Permis::pour(["conteneur"]));

    c.arreter().await;
    assert_eq!(arret(&c).await, Arret::Demande);
    assert_eq!(pc.fini(), Some(Fin::Fermee));
    assert_eq!(serveur.fin().await, Fin::Adieu(Adieu::Arret));

    let c = m.lancer(chemin, Permis::default());
    assert!(c.relie().await.is_some());
    assert_eq!(m.accueil.machines().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn un_code_deja_pris_ou_inconnu_arrete_le_connecteur() {
    let m = Monde::nouveau(Permis::default());
    let invitation = m.accueil.inviter(adresse(), DIX_MINUTES).unwrap();
    let mut essais = Vec::new();
    for nom in ["a", "b"] {
        let chemin = m.dossier.path().join(nom);
        let i = Inscription::nouvelle(invitation.clone(), nom).unwrap();
        i.garder(&chemin).unwrap();
        essais.push(m.lancer(chemin, Permis::default()));
        if nom == "a" {
            essais[0].relie().await.unwrap();
        }
    }
    assert!(essais[1].relie().await.is_none());
    assert_eq!(arret(&essais[1]).await, Arret::Refus(Refus::CodeInvalide));
    // Un serveur qui a tout oublié ne reconnaît plus la machine.
    drop(essais.remove(0));
    std::fs::remove_file(m.dossier.path().join("machines.json")).unwrap();
    m.reseau
        .changer(Monde::serveur(m.dossier.path(), Permis::default()));
    let c = m.lancer(m.dossier.path().join("a"), Permis::default());
    assert_eq!(arret(&c).await, Arret::Refus(Refus::Inconnue));
}

#[tokio::test(start_paused = true)]
async fn un_autre_serveur_a_la_meme_adresse_n_est_pas_cru() {
    let m = Monde::nouveau(Permis::default());
    let (c, ..) = m.relier(Permis::default()).await;
    let ailleurs = tempfile::tempdir().unwrap();
    m.reseau
        .changer(Monde::serveur(ailleurs.path(), Permis::default()));
    m.reseau.couper();
    let mut etat = c.etat();
    let e = etat.wait_for(|e| matches!(e, Etat::Attente(_))).await;
    drop(e.unwrap());
    // Il insiste, sans jamais se relier ni renoncer.
    assert!(timeout(DIX_MINUTES, c.relie()).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn une_coupure_se_repare_seule() {
    let m = Monde::nouveau(Permis::default());
    let (c, pc, serveur) = m.relier(Permis::default()).await;
    m.reseau.couper();
    assert_eq!(pc.fin().await, Fin::Coupee);
    assert_eq!(serveur.fin().await, Fin::Coupee);
    assert!(pc.accepter().await.is_none());
    let encore = c.relie().await.unwrap();
    assert_eq!(encore.fini(), None);
    let la_bas = m.accueil.attendre(&m.id()).await;
    assert_eq!(la_bas.fini(), None);
    assert_eq!(m.accueil.machines().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn les_essais_s_espacent_et_se_devancent() {
    let m = Monde::nouveau(Permis::default());
    let (c, ..) = m.relier(Permis::default()).await;
    sleep(DIX_MINUTES).await;
    m.reseau.absent.store(true, Ordering::Relaxed);
    m.reseau.couper();
    let avant = m.reseau.appels.load(Ordering::Relaxed);
    sleep(Duration::from_secs(3_600)).await;
    let essais = m.reseau.appels.load(Ordering::Relaxed) - avant;
    // 60 s au plus long, 30 s au plus court, et quelques essais rapprochés.
    assert!((60..=130).contains(&essais), "{essais} essais en une heure");

    m.reseau.absent.store(false, Ordering::Relaxed);
    let debut = Instant::now();
    c.reessayer();
    c.relie().await.unwrap();
    assert!(debut.elapsed() < Duration::from_secs(1));
}

#[tokio::test(start_paused = true)]
async fn un_lien_qui_a_tenu_se_refait_vite() {
    let m = Monde::nouveau(Permis::default());
    let (c, ..) = m.relier(Permis::default()).await;
    // Coupé aussitôt relié, plusieurs fois : les essais s'espacent.
    for _ in 0..8 {
        m.reseau.couper();
        while !matches!(*c.etat().borrow(), Etat::Attente(_)) {
            c.etat().changed().await.unwrap();
        }
        c.relie().await.unwrap();
    }
    let refaire = async || {
        let debut = Instant::now();
        m.reseau.couper();
        c.etat()
            .wait_for(|e| matches!(e, Etat::Attente(_)))
            .await
            .unwrap();
        c.relie().await.unwrap();
        debut.elapsed()
    };
    assert!(refaire().await > Duration::from_secs(20));
    sleep(Duration::from_secs(45)).await;
    assert!(refaire().await < Duration::from_secs(2));
}

#[tokio::test(start_paused = true)]
async fn un_reseau_muet_se_remarque_des_deux_cotes() {
    let m = Monde::nouveau(Permis::default());
    let (c, pc, serveur) = m.relier(Permis::default()).await;
    // Les signes de vie suffisent à garder un lien où rien ne passe.
    sleep(DIX_MINUTES).await;
    assert_eq!((pc.fini(), serveur.fini()), (None, None));

    m.reseau.gele.store(true, Ordering::Relaxed);
    let debut = Instant::now();
    assert_eq!(pc.fin().await, Fin::Silence);
    assert_eq!(serveur.fin().await, Fin::Silence);
    let duree = debut.elapsed().as_secs();
    assert!((30..=46).contains(&duree), "{duree} s");
    m.reseau.gele.store(false, Ordering::Relaxed);
    c.relie().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn retirer_une_machine_la_coupe_et_l_empeche_de_revenir() {
    let m = Monde::nouveau(Permis::default());
    let (c, pc, _) = m.relier(Permis::default()).await;
    let id = m.id();
    let depart = m.accueil.suivre();
    let debut = Instant::now();
    assert!(m.accueil.revoquer(&id).await.unwrap());
    assert!(m.accueil.lien(&id).is_none());
    depart.await;
    assert_eq!(pc.fin().await, Fin::Adieu(Adieu::Revoquee));
    assert!(debut.elapsed() < Duration::from_secs(1));
    assert_eq!(arret(&c).await, Arret::Refus(Refus::Revoquee));
    assert!(!m.accueil.revoquer(&id).await.unwrap());

    let c = m.lancer(m.dossier.path().join("PC.json"), Permis::default());
    assert_eq!(arret(&c).await, Arret::Refus(Refus::Revoquee));
}

/// Un bout qui ne lit plus ne retarde pas la coupure.
#[tokio::test(start_paused = true)]
async fn retirer_une_machine_muette_la_coupe_aussi() {
    let m = Monde::nouveau(Permis::default());
    let (_c, _pc, serveur) = m.relier(Permis::pour(["x"])).await;
    let mut flux = serveur.ouvrir(entete("x")).await.unwrap();
    m.reseau.gele.store(true, Ordering::Relaxed);
    // Remplit ce qui peut l'être, jusqu'à bloquer l'écriture.
    let bloque = serveur.ouvrir(entete("x"));
    assert!(timeout(Duration::from_secs(1), bloque).await.is_err());
    let debut = Instant::now();
    assert!(m.accueil.revoquer(&m.id()).await.unwrap());
    // Les flux s'arrêtent sans attendre l'adieu.
    let e = flux.write_all(b"x").await.unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::ConnectionAborted);
    assert_eq!(debut.elapsed(), Duration::ZERO);
    assert_eq!(serveur.fin().await, Fin::Fermee);
    assert!(debut.elapsed() <= Duration::from_secs(4));
}

#[tokio::test(start_paused = true)]
async fn le_serveur_redemarre() {
    let m = Monde::nouveau(Permis::default());
    let (c, pc, _) = m.relier(Permis::default()).await;
    m.accueil.fermer().await;
    assert_eq!(pc.fin().await, Fin::Adieu(Adieu::Arret));
    let neuf = Monde::serveur(m.dossier.path(), Permis::default());
    m.reseau.changer(neuf.clone());
    neuf.attendre(&m.id()).await;
    c.relie().await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn une_cle_copiee_ne_fait_pas_se_battre_deux_pc() {
    let m = Monde::nouveau(Permis::default());
    let (ancien, _, au_serveur) = m.relier(Permis::default()).await;
    let neuf = m.lancer(m.dossier.path().join("PC.json"), Permis::default());
    let lien = neuf.relie().await.unwrap();
    assert_eq!(arret(&ancien).await, Arret::Remplacee);
    assert_eq!(au_serveur.fin().await, Fin::Fermee);
    // Le départ de l'ancien n'emporte pas le neuf.
    sleep(DIX_MINUTES).await;
    assert_eq!(lien.fini(), None);
    assert!(m.accueil.lien(&m.id()).is_some());
}

#[tokio::test(start_paused = true)]
async fn lacher_le_connecteur_ferme_tout() {
    let m = Monde::nouveau(Permis::default());
    let (c, pc, serveur) = m.relier(Permis::default()).await;
    let avant = m.accueil.machines()[0].vue_le.clone();
    drop((c, pc));
    serveur.fin().await;
    // La place se libère et la date de départ se garde.
    while m.accueil.lien(&m.id()).is_some() || m.accueil.machines()[0].vue_le == avant {
        sleep(Duration::from_millis(10)).await;
    }
}

/// Trop de machines à la fois : les suivantes attendent leur tour.
#[tokio::test(start_paused = true)]
async fn des_appels_muets_ne_bloquent_pas_le_serveur_longtemps() {
    let m = Monde::nouveau(Permis::default());
    let muets: Vec<_> = (0..32)
        .map(|_| {
            let (ici, la_bas) = tokio::io::duplex(64);
            let accueil = m.accueil.clone();
            (
                ici,
                tokio::spawn(async move { accueil.recevoir(la_bas).await.map(|_| ()) }),
            )
        })
        .collect();
    tokio::task::yield_now().await;
    let (_ici, la_bas) = tokio::io::duplex(64);
    let trop = m.accueil.recevoir(la_bas).await;
    assert!(matches!(trop, Err(Erreur::Refus(Refus::Indisponible))));
    let debut = Instant::now();
    m.relier(Permis::default()).await;
    assert!(debut.elapsed() < Duration::from_secs(30));
    for (_ici, r) in muets {
        assert!(matches!(r.await.unwrap(), Err(Erreur::Delai)));
    }
}

/// Un refus passager ne décourage pas le connecteur, et ne perd pas le code.
#[tokio::test(start_paused = true)]
async fn un_refus_passager_se_retente() {
    let m = Monde::nouveau(Permis::default());
    // Le registre ne peut pas s'écrire : un dossier est à sa place.
    let registre = m.dossier.path().join("machines.json");
    std::fs::create_dir(&registre).unwrap();
    std::fs::write(registre.join("x"), "").unwrap();
    let c = m.lancer(m.inscription("PC"), Permis::default());
    let mut etat = c.etat();
    let vu = etat.wait_for(|e| matches!(e, Etat::Attente(_))).await;
    match &*vu.unwrap() {
        Etat::Attente(e) => {
            assert!(matches!(**e, Erreur::Refus(Refus::Indisponible)), "{e}");
        }
        e => panic!("{e:?}"),
    }
    std::fs::remove_dir_all(&registre).unwrap();
    assert!(c.relie().await.is_some());
}

#[tokio::test(start_paused = true)]
async fn lacher_l_accueil_coupe_les_machines() {
    let m = Monde::nouveau(Permis::default());
    let (_c, pc, serveur) = m.relier(Permis::default()).await;
    let ailleurs = tempfile::tempdir().unwrap();
    m.reseau
        .changer(Monde::serveur(ailleurs.path(), Permis::default()));
    drop((m.accueil, serveur));
    let fin = timeout(Duration::from_secs(1), pc.fin()).await;
    assert_eq!(fin, Ok(Fin::Coupee));
}
