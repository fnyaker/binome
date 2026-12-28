//! Plusieurs flux dans un lien : permis, débit, fins et coupures.

mod commun;

use std::io::ErrorKind;
use std::num::NonZeroU64;
use std::time::Duration;

use binome_connecteur::*;
use commun::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::{Instant, timeout};

#[tokio::test(start_paused = true)]
async fn des_octets_dans_les_deux_sens() {
    let m = Monde::nouveau(Permis::pour(["avis"]));
    let (_c, pc, serveur) = m.relier(Permis::pour(["conteneur"])).await;
    for (qui, autre, genre) in [(&serveur, &pc, "conteneur"), (&pc, &serveur, "avis")] {
        let (ici, la_bas) = tokio::join!(qui.ouvrir(entete(genre)), autre.accepter());
        let (mut ici, mut la_bas) = (ici.unwrap(), la_bas.unwrap());
        assert_eq!(la_bas.entete, entete(genre));
        let gros = contenu(300_000);
        let envoi = async {
            ici.write_all(&gros).await.unwrap();
            ici.shutdown().await.unwrap();
            // Fermer deux fois n'est rien, écrire après est une erreur.
            ici.shutdown().await.unwrap();
            let e = ici.write_all(b"x").await.unwrap_err();
            assert_eq!(e.kind(), ErrorKind::BrokenPipe);
            tout(&mut ici).await.unwrap()
        };
        let reponse = async {
            let recu = tout(&mut la_bas.flux).await.unwrap();
            assert!(recu == gros);
            la_bas.flux.write_all(b"bien ").await.unwrap();
            assert_eq!(la_bas.flux.write(b"").await.unwrap(), 0);
            la_bas.flux.write_all(b"recu").await.unwrap();
            la_bas.flux.shutdown().await.unwrap();
        };
        let (retour, ()) = tokio::join!(envoi, reponse);
        assert_eq!(retour, b"bien recu");
    }
}

#[tokio::test(start_paused = true)]
async fn le_pc_ne_laisse_ouvrir_que_ce_qu_il_permet() {
    let m = Monde::nouveau(Permis::default());
    let (c, pc, serveur) = m.relier(Permis::pour(["a", "b"])).await;
    let refus = serveur.ouvrir(entete("terminal")).await;
    assert!(matches!(refus, Err(Erreur::Flux(RefusFlux::NonPermis))));
    let refus = pc.ouvrir(entete("a")).await;
    assert!(matches!(refus, Err(Erreur::Flux(RefusFlux::NonPermis))));

    let mut a = serveur.ouvrir(entete("a")).await.unwrap();
    let mut b = serveur.ouvrir(entete("b")).await.unwrap();
    let (mut a_pc, mut b_pc) = (pc.accepter().await.unwrap(), pc.accepter().await.unwrap());
    if a_pc.entete.genre == "b" {
        std::mem::swap(&mut a_pc, &mut b_pc);
    }
    // Retiré en route : le flux ouvert s'arrête, l'autre continue.
    c.permettre(Permis::pour(["b"]));
    let e = a_pc.flux.read_u8().await.unwrap_err();
    assert_eq!(e.kind(), ErrorKind::PermissionDenied);
    let e = a_pc.flux.write_all(b"x").await.unwrap_err();
    assert_eq!(e.kind(), ErrorKind::PermissionDenied);
    drop(a_pc);
    assert_eq!(
        a.read_u8().await.unwrap_err().kind(),
        ErrorKind::UnexpectedEof
    );
    b.write_all(b"b").await.unwrap();
    b.flush().await.unwrap();
    assert_eq!(b_pc.flux.read_u8().await.unwrap(), b'b');
    // Le serveur l'apprend.
    timeout(Duration::from_secs(1), async {
        while serveur.permis_distant() != Permis::pour(["b"]) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
    assert!(serveur.ouvrir(entete("a")).await.is_err());

    // Dans l'autre sens aussi.
    m.accueil.permettre(Permis::pour(["avis"]));
    assert!(pc.ouvrir(entete("avis")).await.is_ok());
}

#[tokio::test(start_paused = true)]
async fn une_coupure_ne_passe_pas_pour_une_fin() {
    let m = Monde::nouveau(Permis::default());
    let (_c, pc, serveur) = m.relier(Permis::pour(["a"])).await;
    // Lâché sans avoir fini.
    let mut a = serveur.ouvrir(entete("a")).await.unwrap();
    let mut b = pc.accepter().await.unwrap().flux;
    a.shutdown().await.unwrap();
    b.write_all(b"deb").await.unwrap();
    b.flush().await.unwrap();
    drop(b);
    let mut recu = [0; 3];
    a.read_exact(&mut recu).await.unwrap();
    assert_eq!(&recu, b"deb");
    assert_eq!(
        tout(&mut a).await.unwrap_err().kind(),
        ErrorKind::UnexpectedEof
    );

    // Le réseau lâche, au milieu d'un envoi.
    let mut a = serveur.ouvrir(entete("a")).await.unwrap();
    let mut b = pc.accepter().await.unwrap().flux;
    a.shutdown().await.unwrap();
    b.write_all(b"deb").await.unwrap();
    b.flush().await.unwrap();
    assert_eq!(a.read_u8().await.unwrap(), b'd');
    m.reseau.couper();
    assert!(tout(&mut a).await.is_err());
    assert!(b.write_all(&contenu(100)).await.is_err() || b.flush().await.is_err());
    serveur.fin().await;
    let refus = serveur.ouvrir(entete("a")).await;
    assert!(matches!(refus, Err(Erreur::Coupee)), "{refus:?}");
}

#[tokio::test(start_paused = true)]
async fn un_flux_que_personne_ne_lit_ne_bloque_pas_les_autres() {
    let m = Monde::nouveau(Permis::default());
    let (_c, pc, serveur) = m.relier(Permis::pour(["a"])).await;
    let mut plein = serveur.ouvrir(entete("a")).await.unwrap();
    let _oublie = pc.accepter().await.unwrap();
    let gros = contenu(4 << 20);
    let bloque = timeout(Duration::from_secs(5), plein.write_all(&gros)).await;
    assert!(bloque.is_err(), "la mémoire de l'autre bout est bornée");

    let mut a = serveur.ouvrir(entete("a")).await.unwrap();
    let mut b = pc.accepter().await.unwrap().flux;
    let petit = contenu(100_000);
    let (_, recu) = tokio::join!(
        async {
            a.write_all(&petit).await.unwrap();
            a.shutdown().await.unwrap();
        },
        tout(&mut b)
    );
    assert!(recu.unwrap() == petit);
}

#[tokio::test(start_paused = true)]
async fn le_debit_se_limite_par_flux() {
    let m = Monde::nouveau(Permis::pour(["avis"]));
    let permis = Permis {
        debit: NonZeroU64::new(1 << 20),
        ..Permis::pour(["a"])
    };
    let (_c, pc, serveur) = m.relier(permis).await;
    let un = |vers_le_pc: bool| {
        let (pc, serveur) = (pc.clone(), serveur.clone());
        async move {
            let (mut de, mut vers) = if vers_le_pc {
                let de = serveur.ouvrir(entete("a")).await.unwrap();
                (de, pc.accepter().await.unwrap().flux)
            } else {
                let de = pc.ouvrir(entete("avis")).await.unwrap();
                (de, serveur.accepter().await.unwrap().flux)
            };
            let debut = Instant::now();
            let gros = contenu(3 << 20);
            let (_, recu) = tokio::join!(
                async {
                    de.write_all(&gros).await.unwrap();
                    de.shutdown().await.unwrap();
                },
                tout(&mut vers)
            );
            assert!(recu.unwrap() == gros);
            debut.elapsed().as_millis()
        }
    };
    // Trois à la fois : chacun a son débit, dans les deux sens.
    let durees = tokio::join!(un(true), un(true), un(false));
    for d in [durees.0, durees.1, durees.2] {
        assert!((2_700..=3_200).contains(&d), "{d} ms pour 3 Mio");
    }

    // Celui qui ouvre peut limiter le sien.
    let mut de = serveur.ouvrir(entete("a")).await.unwrap();
    let mut vers = pc.accepter().await.unwrap().flux;
    de.limiter(NonZeroU64::new(1_000).unwrap());
    let debut = Instant::now();
    tokio::join!(
        async { de.write_all(&contenu(2_000)).await.unwrap() },
        async { vers.read_exact(&mut [0; 2_000]).await.unwrap() }
    );
    assert!(debut.elapsed() >= Duration::from_millis(1_700));
}

#[tokio::test(start_paused = true)]
async fn au_dela_de_200_flux_ouvrir_attend() {
    let m = Monde::nouveau(Permis::default());
    let (_c, pc, serveur) = m.relier(Permis::pour(["a"])).await;
    let (mut ici, mut la_bas) = (Vec::new(), Vec::new());
    for _ in 0..200 {
        ici.push(serveur.ouvrir(entete("a")).await.unwrap());
        la_bas.push(pc.accepter().await.unwrap());
    }
    let attend = serveur.ouvrir(entete("a"));
    let mut attend = std::pin::pin!(attend);
    let seconde = Duration::from_secs(1);
    assert!(timeout(seconde, &mut attend).await.is_err());
    ici.pop();
    assert!(timeout(seconde, attend).await.unwrap().is_ok());
    assert_eq!(serveur.fini(), None);

    // Une coupure libère aussi celui qui attend.
    let attend = serveur.ouvrir(entete("a"));
    let (r, ()) = tokio::join!(attend, async { m.reseau.couper() });
    assert!(matches!(r, Err(Erreur::Coupee)));
}

/// Personne n'accepte : ouvrir ne reste pas suspendu pour autant, et le reste
/// du lien vit.
#[tokio::test(start_paused = true)]
async fn les_flux_non_acceptes_attendent_sans_rien_bloquer() {
    let m = Monde::nouveau(Permis::pour(["avis"]));
    let (_c, pc, serveur) = m.relier(Permis::pour(["a"])).await;
    let mut gardes = Vec::new();
    for _ in 0..40 {
        gardes.push(serveur.ouvrir(entete("a")).await.unwrap());
    }
    assert!(pc.ouvrir(entete("avis")).await.is_ok());
    tokio::time::sleep(DIX_MINUTES).await;
    assert_eq!(serveur.fini(), None);
    for _ in 0..40 {
        assert!(pc.accepter().await.is_some());
    }
}

/// Un envoi accepté mais pas encore parti ne se dit pas parti.
#[tokio::test(start_paused = true)]
async fn vider_attend_que_tout_soit_parti() {
    let m = Monde::nouveau(Permis::default());
    let (_c, pc, serveur) = m.relier(Permis::pour(["a"])).await;
    let mut a = serveur.ouvrir(entete("a")).await.unwrap();
    let mut b = pc.accepter().await.unwrap().flux;
    let seconde = Duration::from_secs(1);
    let mut acceptes = 0;
    let bloc = contenu(10_000);
    while let Ok(n) = timeout(seconde, a.write(&bloc)).await {
        acceptes += n.unwrap();
    }
    assert!(timeout(seconde, a.flush()).await.is_err());
    let (vide, _) = tokio::join!(timeout(seconde, a.flush()), async {
        b.read_exact(&mut vec![0; acceptes]).await.unwrap()
    });
    vide.unwrap().unwrap();
}

/// yamux ne réveille pas un flux qui attend quand l'autre bout se retire :
/// sans rien faire, il attendrait toujours.
#[tokio::test(start_paused = true)]
async fn un_flux_qui_attend_apprend_que_l_autre_bout_est_parti() {
    let m = Monde::nouveau(Permis::pour(["b"]));
    let (c, pc, serveur) = m.relier(Permis::pour(["a"])).await;
    let mut ouvert = serveur.ouvrir(entete("a")).await.unwrap();
    let _la_bas = pc.accepter().await.unwrap();
    let mut plein = serveur.ouvrir(entete("a")).await.unwrap();
    let _la_bas_aussi = pc.accepter().await.unwrap();
    let mut recu = {
        let mut f = pc.ouvrir(entete("b")).await.unwrap();
        f.write_all(b"dernier").await.unwrap();
        f.shutdown().await.unwrap();
        serveur.accepter().await.unwrap().flux
    };
    let mut attendu = pc.ouvrir(entete("b")).await.unwrap();
    let mut entrant = serveur.accepter().await.unwrap().flux;
    attendu.write_all(b"debut").await.unwrap();

    let lire = tokio::spawn(async move { ouvert.read_u8().await.unwrap_err().kind() });
    let lire_entrant = tokio::spawn(async move { entrant.read_to_end(&mut Vec::new()).await });
    // Personne ne lit là-bas : l'écriture finit par attendre.
    let ecrire = tokio::spawn(async move {
        loop {
            if let Err(e) = plein.write_all(&[0; 16_384]).await {
                return e.kind();
            }
        }
    });
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(!lire.is_finished() && !lire_entrant.is_finished() && !ecrire.is_finished());

    c.arreter().await;
    let delai = Duration::from_secs(10);
    let kind = tokio::time::timeout(delai, lire).await.unwrap().unwrap();
    assert_eq!(kind, std::io::ErrorKind::UnexpectedEof);
    let fin = tokio::time::timeout(delai, lire_entrant).await.unwrap();
    assert!(fin.unwrap().is_err());
    tokio::time::timeout(delai, ecrire).await.unwrap().unwrap();
    // Ce qui était arrivé reste à lire.
    assert_eq!(tout(&mut recu).await.unwrap(), b"dernier");
}
