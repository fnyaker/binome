//! Envoyer un fichier, avec des coupures, des refus et des disques pleins.

mod commun;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use binome_connecteur::*;
use commun::*;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::task::JoinHandle;

const MIO: usize = 1 << 20;

struct Envoi {
    m: Monde,
    c: Connecteur,
    pc: Lien,
    reception: Arc<Reception>,
    source: PathBuf,
}

async fn envoi(place: u64, taille: usize) -> Envoi {
    let m = Monde::nouveau(Permis::pour([FICHIER]));
    let (c, pc, _) = m.relier(Permis::default()).await;
    let reception = Reception::nouvelle(m.dossier.path().join("recus"), place).unwrap();
    let source = m.dossier.path().join("source");
    std::fs::write(&source, contenu(taille)).unwrap();
    Envoi {
        m,
        c,
        pc,
        reception: Arc::new(reception),
        source,
    }
}

impl Envoi {
    /// Le serveur reçoit tout ce qui arrive, d'une connexion à l'autre.
    fn recevoir(&self) -> JoinHandle<Recu> {
        let (accueil, id) = (self.m.accueil.clone(), self.m.id());
        let reception = self.reception.clone();
        tokio::spawn(async move {
            loop {
                let lien = accueil.attendre(&id).await;
                while let Some(e) = lien.accepter().await {
                    if let Ok(recu) = reception.recevoir(e).await {
                        return recu;
                    }
                }
                lien.fin().await;
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
    }

    /// Une réception, et ce qu'en disent les deux bouts.
    async fn un(&self, a: &Annonce) -> (Result<()>, Result<Recu>) {
        let lien = self.m.accueil.attendre(&self.m.id()).await;
        tokio::join!(envoyer(&self.pc, &self.source, a), async {
            let e = lien.accepter().await.unwrap();
            self.reception.recevoir(e).await
        })
    }

    async fn annonce(&self) -> Annonce {
        Annonce::du_fichier(&self.source, "copie.tar", json!({"projet": 7}))
            .await
            .unwrap()
    }

    fn restes(&self) -> Vec<String> {
        let mut noms: Vec<_> = std::fs::read_dir(self.m.dossier.path().join("recus"))
            .unwrap()
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        noms.sort();
        noms
    }
}

#[tokio::test(start_paused = true)]
async fn arrive_entier_avec_son_etiquette() {
    for taille in [0, 1, 3 * MIO + 5] {
        let e = envoi(u64::MAX, taille).await;
        let a = e.annonce().await;
        assert_eq!(a.taille, taille as u64);
        assert_eq!(a.empreinte, Empreinte::de(&contenu(taille)));
        let (parti, recu) = e.un(&a).await;
        parti.unwrap();
        let recu = recu.unwrap();
        assert_eq!(recu.annonce, a);
        assert!(std::fs::read(&recu.chemin).unwrap() == contenu(taille));
        assert_eq!(e.restes(), [a.empreinte.to_string()]);

        // Renvoyé : rien ne repasse.
        let avant = e.m.reseau.montes.load(Ordering::Relaxed);
        let (parti, encore) = e.un(&a).await;
        parti.unwrap();
        assert_eq!(encore.unwrap(), recu);
        assert!(e.m.reseau.montes.load(Ordering::Relaxed) - avant < 5_000);
    }
}

#[tokio::test(start_paused = true)]
async fn reprend_ou_la_coupure_l_a_laisse() {
    let taille = 12 * MIO;
    let e = envoi(u64::MAX, taille).await;
    let recu = e.recevoir();
    *e.m.reseau.paliers.lock().unwrap() = [11, 7, 3].map(|p| (p * MIO) as u64).into();
    let a = envoyer_jusqu_au_bout(|| e.c.relie(), &e.source, "gros", json!(null))
        .await
        .unwrap();
    assert!(e.m.reseau.paliers.lock().unwrap().is_empty());
    let recu = recu.await.unwrap();
    assert_eq!(recu.annonce, a);
    assert!(std::fs::read(&recu.chemin).unwrap() == contenu(taille));
    // Chaque coupure ne fait perdre que ce qui était en route.
    let passes = e.m.reseau.montes.load(Ordering::Relaxed) as usize;
    assert!(passes < taille + 3 * MIO, "{passes} octets pour {taille}");
}

#[tokio::test(start_paused = true)]
async fn un_debut_abime_se_refait() {
    let e = envoi(u64::MAX, MIO).await;
    let a = e.annonce().await;
    let partiel =
        e.m.dossier
            .path()
            .join(format!("recus/{}.partiel", a.empreinte));
    std::fs::write(&partiel, vec![0; MIO / 2]).unwrap();
    let (parti, recu) = e.un(&a).await;
    assert!(matches!(parti, Err(Erreur::Fichier(RefusFichier::Abime))));
    assert!(matches!(recu, Err(Erreur::Fichier(RefusFichier::Abime))));
    assert!(e.restes().is_empty());

    // Trop long : repris du début. L'envoi jusqu'au bout insiste de lui-même.
    std::fs::write(&partiel, vec![0; 2 * MIO]).unwrap();
    e.un(&a).await.0.unwrap();
    std::fs::remove_file(
        e.m.dossier
            .path()
            .join("recus")
            .join(a.empreinte.to_string()),
    )
    .unwrap();
    std::fs::write(&partiel, vec![0; 5]).unwrap();
    let recu = e.recevoir();
    envoyer_jusqu_au_bout(|| e.c.relie(), &e.source, "x", json!(null))
        .await
        .unwrap();
    assert!(std::fs::read(recu.await.unwrap().chemin).unwrap() == contenu(MIO));
}

#[tokio::test(start_paused = true)]
async fn un_fichier_qui_change_en_route_n_arrive_pas() {
    let e = envoi(u64::MAX, MIO).await;
    let a = e.annonce().await;
    std::fs::write(&e.source, vec![1; MIO]).unwrap();
    let (parti, recu) = e.un(&a).await;
    assert!(matches!(parti, Err(Erreur::Fichier(RefusFichier::Abime))));
    assert!(recu.is_err());
    // Raccourci, puis disparu.
    std::fs::write(&e.source, vec![1; 10]).unwrap();
    let (parti, recu) = e.un(&a).await;
    assert!(matches!(parti, Err(Erreur::Fichier(RefusFichier::Abime))));
    assert!(recu.is_err());
    std::fs::remove_file(&e.source).unwrap();
    let (parti, recu) = e.un(&a).await;
    assert!(matches!(parti, Err(Erreur::Io(_))));
    assert!(recu.is_err());
}

#[tokio::test(start_paused = true)]
async fn sans_place_il_est_refuse() {
    let e = envoi(MIO as u64, MIO).await;
    // Un fichier déjà là prend la place.
    let autre = e.m.dossier.path().join("recus/autre");
    std::fs::write(&autre, "x").unwrap();
    let a = e.annonce().await;
    let (parti, recu) = e.un(&a).await;
    assert!(matches!(parti, Err(Erreur::Fichier(RefusFichier::Place))));
    assert!(matches!(recu, Err(Erreur::Fichier(RefusFichier::Place))));
    // Insister ne sert à rien : l'envoi jusqu'au bout rend l'erreur.
    let _recevoir = e.recevoir();
    let r = envoyer_jusqu_au_bout(|| e.c.relie(), &e.source, "x", json!(null)).await;
    assert!(matches!(r, Err(Erreur::Fichier(RefusFichier::Place))));
    _recevoir.abort();
    // Tout juste la place, le début déjà arrivé ne compte pas deux fois.
    std::fs::remove_file(&autre).unwrap();
    let partiel = format!("recus/{}.partiel", a.empreinte);
    std::fs::write(e.m.dossier.path().join(partiel), &contenu(MIO)[..MIO / 2]).unwrap();
    e.un(&a).await.0.unwrap();
}

/// Deux envois en même temps ne se partagent pas une place qui n'existe pas.
#[tokio::test(start_paused = true)]
async fn la_place_se_reserve_des_l_annonce() {
    let e = envoi(MIO as u64 + 10, MIO).await;
    let a = e.annonce().await;
    let lien = e.m.accueil.attendre(&e.m.id()).await;
    // Un premier envoi annoncé, qui n'envoie rien.
    let ouvrir = |a: &Annonce| Entete {
        genre: FICHIER.into(),
        details: serde_json::to_value(a).unwrap(),
    };
    let mut premier = e.pc.ouvrir(ouvrir(&a)).await.unwrap();
    let (reception, entrant) = (e.reception.clone(), lien.accepter().await.unwrap());
    let en_cours = tokio::spawn(async move { reception.recevoir(entrant).await });
    let mut depart = [0; 4];
    premier.read_exact(&mut depart).await.unwrap();

    let petit = e.m.dossier.path().join("petit");
    std::fs::write(&petit, [1; 11]).unwrap();
    let b = Annonce::du_fichier(&petit, "b", json!(null)).await.unwrap();
    let recevoir = async {
        let entrant = lien.accepter().await.unwrap();
        e.reception.recevoir(entrant).await
    };
    let (parti, _) = tokio::join!(envoyer(&e.pc, &petit, &b), recevoir);
    assert!(matches!(parti, Err(Erreur::Fichier(RefusFichier::Place))));
    // Le premier abandonne : sa place revient.
    drop(premier);
    assert!(en_cours.await.unwrap().is_err());
    let recevoir = async {
        let entrant = lien.accepter().await.unwrap();
        e.reception.recevoir(entrant).await
    };
    let (parti, _) = tokio::join!(envoyer(&e.pc, &petit, &b), recevoir);
    parti.unwrap();
}

#[tokio::test(start_paused = true)]
async fn une_annonce_douteuse_est_refusee() {
    let e = envoi(u64::MAX, 3).await;
    let bonne = e.annonce().await;
    for nom in ["", ".", "..", "../x", "a/b", "a\nb", &"n".repeat(256)] {
        let a = Annonce {
            nom: nom.into(),
            ..bonne.clone()
        };
        let (parti, _) = e.un(&a).await;
        assert!(
            matches!(parti, Err(Erreur::Fichier(RefusFichier::Annonce))),
            "{nom:?}"
        );
    }
    let a = Annonce {
        nom: "n".repeat(255),
        ..bonne
    };
    e.un(&a).await.0.unwrap();

    let lien = e.m.accueil.attendre(&e.m.id()).await;
    let mut flux = e.pc.ouvrir(entete(FICHIER)).await.unwrap();
    let entrant = lien.accepter().await.unwrap();
    assert!(e.reception.recevoir(entrant).await.is_err());
    assert!(!tout(&mut flux).await.unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn un_disque_qui_refuse_se_dit() {
    let e = envoi(u64::MAX, MIO).await;
    let a = e.annonce().await;
    // Un dossier à la place du fichier en cours.
    let partiel =
        e.m.dossier
            .path()
            .join(format!("recus/{}.partiel", a.empreinte));
    std::fs::create_dir(&partiel).unwrap();
    let (parti, _) = e.un(&a).await;
    assert!(matches!(
        parti,
        Err(Erreur::Fichier(RefusFichier::Ecriture))
    ));
}

/// Le même fichier par deux flux à la fois : un seul s'écrit, les deux arrivent.
#[tokio::test(start_paused = true)]
async fn deux_envois_du_meme_fichier() {
    let e = envoi(u64::MAX, 2 * MIO).await;
    let a = e.annonce().await;
    let lien = e.m.accueil.attendre(&e.m.id()).await;
    let recevoir = || async {
        let entrant = lien.accepter().await.unwrap();
        e.reception.recevoir(entrant).await.unwrap()
    };
    let (x, y, r, s) = tokio::join!(
        envoyer(&e.pc, &e.source, &a),
        envoyer(&e.pc, &e.source, &a),
        recevoir(),
        recevoir()
    );
    x.unwrap();
    y.unwrap();
    assert_eq!(r, s);
    assert!(std::fs::read(&r.chemin).unwrap() == contenu(2 * MIO));
}

#[tokio::test(start_paused = true)]
async fn les_envois_abandonnes_s_effacent() {
    let e = envoi(u64::MAX, MIO).await;
    let a = e.annonce().await;
    let lien = e.m.accueil.attendre(&e.m.id()).await;
    let entete = Entete {
        genre: FICHIER.into(),
        details: serde_json::to_value(&a).unwrap(),
    };
    let mut flux = e.pc.ouvrir(entete).await.unwrap();
    flux.write_all(&contenu(1_000)).await.unwrap();
    flux.flush().await.unwrap();
    let (reception, entrant) = (e.reception.clone(), lien.accepter().await.unwrap());
    let en_cours = tokio::spawn(async move { reception.recevoir(entrant).await });
    let mut depart = [0; 4];
    flux.read_exact(&mut depart).await.unwrap();
    std::fs::write(e.m.dossier.path().join("recus/garde"), "").unwrap();

    // En cours, il reste.
    e.reception.nettoyer(Duration::ZERO).unwrap();
    assert_eq!(e.restes().len(), 2);
    drop(flux);
    assert!(en_cours.await.unwrap().is_err());
    // Ce qui était arrivé est sur le disque, trop récent pour partir.
    let partiel =
        e.m.dossier
            .path()
            .join(format!("recus/{}.partiel", a.empreinte));
    assert_eq!(std::fs::read(&partiel).unwrap(), contenu(1_000));
    e.reception.nettoyer(DIX_MINUTES).unwrap();
    assert_eq!(e.restes().len(), 2);
    e.reception.nettoyer(Duration::ZERO).unwrap();
    assert_eq!(e.restes(), ["garde"]);
}

#[tokio::test(start_paused = true)]
async fn sans_permis_ni_lien_l_envoi_s_arrete() {
    let e = envoi(u64::MAX, 3).await;
    e.m.accueil.permettre(Permis::default());
    let r = envoyer_jusqu_au_bout(|| e.c.relie(), &e.source, "x", json!(null)).await;
    assert!(matches!(r, Err(Erreur::Flux(RefusFlux::NonPermis))));
    e.c.arreter().await;
    let r = envoyer_jusqu_au_bout(|| e.c.relie(), &e.source, "x", json!(null)).await;
    assert!(matches!(r, Err(Erreur::Coupee)));
}

/// Celui qui reçoit lâche à chaque fois, sans que le réseau y soit pour rien.
#[tokio::test(start_paused = true)]
async fn un_echec_qui_se_repete_finit_par_se_dire() {
    let e = envoi(u64::MAX, 3).await;
    let lien = e.m.accueil.attendre(&e.m.id()).await;
    let lacher = async {
        let mut n = 0;
        while let Some(entrant) = lien.accepter().await {
            drop(entrant);
            n += 1;
            if n == 3 {
                break;
            }
        }
        n
    };
    let (r, n) = tokio::join!(
        envoyer_jusqu_au_bout(|| e.c.relie(), &e.source, "x", json!(null)),
        lacher
    );
    assert!(matches!(r, Err(Erreur::Coupee)));
    assert_eq!(n, 3);
}

/// Tout était arrivé, sauf la fin de l'échange : rien ne repasse.
#[tokio::test(start_paused = true)]
async fn un_partiel_complet_n_est_pas_renvoye() {
    let e = envoi(u64::MAX, MIO).await;
    let a = e.annonce().await;
    let partiel = format!("recus/{}.partiel", a.empreinte);
    std::fs::write(e.m.dossier.path().join(partiel), contenu(MIO)).unwrap();
    let avant = e.m.reseau.montes.load(Ordering::Relaxed);
    let (parti, recu) = e.un(&a).await;
    parti.unwrap();
    assert!(std::fs::read(recu.unwrap().chemin).unwrap() == contenu(MIO));
    assert!(e.m.reseau.montes.load(Ordering::Relaxed) - avant < 5_000);
}

/// Celui qui envoie dit avoir fini avant d'avoir tout donné.
#[tokio::test(start_paused = true)]
async fn un_envoi_trop_court_garde_son_debut() {
    let e = envoi(u64::MAX, 1_000).await;
    let a = e.annonce().await;
    let lien = e.m.accueil.attendre(&e.m.id()).await;
    let entete = Entete {
        genre: FICHIER.into(),
        details: serde_json::to_value(&a).unwrap(),
    };
    let mut flux = e.pc.ouvrir(entete).await.unwrap();
    flux.write_all(&contenu(10)).await.unwrap();
    flux.shutdown().await.unwrap();
    let entrant = lien.accepter().await.unwrap();
    let recu = e.reception.recevoir(entrant).await;
    assert!(matches!(recu, Err(Erreur::Coupee)));
    let partiel = format!("recus/{}.partiel", a.empreinte);
    let garde = std::fs::read(e.m.dossier.path().join(partiel)).unwrap();
    assert_eq!(garde, contenu(10));
    e.un(&a).await.0.unwrap();
}
