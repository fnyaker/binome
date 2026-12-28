//! La § 3 du contrat : la qualité réglée à la main, et celle qui suit la page.

use binome_hublot::qualite::{Consigne, Qualite, Regulateur};
use serde_json::{Value, json};

fn lire(v: Value) -> Result<Qualite, serde_json::Error> {
    serde_json::from_value(v)
}

fn manuelle(images: u32, debit: u32, nettete: u32) -> Qualite {
    Qualite::Manuelle {
        images,
        debit,
        nettete,
    }
}

fn auto() -> Regulateur {
    Regulateur::new(Qualite::Auto, 0)
}

const DEPART: Consigne = Consigne {
    images: 30,
    debit: 6000,
    nettete: 25,
    suspendu: false,
    cle: false,
};

#[test]
fn la_qualite_se_lit_bornee_et_s_ecrit() {
    let m = |i, d, n| {
        lire(json!({ "mode": "manuelle", "images": i, "debit": d, "nettete": n })).unwrap()
    };
    assert_eq!(m(30, 4000, 25), manuelle(30, 4000, 25));
    assert_eq!(m(0, 1, 0), manuelle(1, 100, 10));
    assert_eq!(m(999, 99_999, 99), manuelle(60, 50_000, 45));
    assert_eq!(m(30, 0, 25), manuelle(30, 0, 25));
    assert_eq!(lire(json!({ "mode": "auto" })).unwrap(), Qualite::Auto);
    assert!(lire(json!({ "mode": "autre" })).is_err());
    assert!(lire(json!({ "mode": "manuelle" })).is_err());

    assert_eq!(
        serde_json::to_value(manuelle(30, 4000, 25)).unwrap(),
        json!({ "mode": "manuelle", "images": 30, "debit": 4000, "nettete": 25 })
    );
    assert_eq!(
        serde_json::to_value(Qualite::Auto).unwrap(),
        json!({ "mode": "auto" })
    );
}

#[test]
fn a_la_main_seul_un_trop_grand_retard_suspend() {
    let mut r = Regulateur::new(manuelle(99, 1, 25), 0);
    let attendue = Consigne {
        images: 60,
        debit: 100,
        nettete: 25,
        suspendu: false,
        cle: false,
    };
    assert_eq!(r.consigne(0), attendue);
    r.envoyee(1, 1_000_000, 0);
    r.envoyee(2, 1_000_000, 100);
    assert_eq!(r.consigne(2_000), attendue);
    // Le retard ne change jamais le débit choisi.
    r.recu(1, 1_000, 1_000, 1_000);
    assert_eq!(r.consigne(1_000), attendue);
    let suspendue = Consigne {
        suspendu: true,
        ..attendue
    };
    assert_eq!(r.consigne(2_101), suspendue);
    r.recu(2, 1_000, 1_000, 2_200);
    let reprise = Consigne {
        cle: true,
        ..attendue
    };
    assert_eq!(r.consigne(2_200), reprise);
    assert_eq!(r.consigne(2_201), attendue);
}

/// Une image de `octets` toutes les 100 ms, de `de` à `a` (exclu), dessinée
/// `latence` ms plus tard ; un `recu` toutes les 250 ms environ.
fn defiler(r: &mut Regulateur, de: u64, a: u64, octets: u64, latence: u64) {
    let mut dessinees = 0;
    for t in (de..a).step_by(100) {
        r.envoyee((t / 100) as u32, octets as usize, t);
        if t % 300 == 200 && t >= de + latence {
            let numero = (t - latence) / 100;
            r.recu(numero as u32, octets * 3, 300, t);
            dessinees += 1;
        }
    }
    assert!(dessinees > 0);
}

#[test]
fn en_auto_depart_a_30_images_et_6000() {
    assert_eq!(auto().consigne(0), DEPART);
}

#[test]
fn un_retard_ramene_a_70_pour_cent_de_ce_qui_arrive() {
    let mut r = auto();
    for i in 0..10 {
        r.envoyee(i, 50_000, u64::from(i) * 100);
    }
    // L'image 1, partie à 100, n'est pas dessinée à 501 : 401 ms de retard.
    // 125 000 octets en 250 ms : 4 000 kbit/s.
    r.recu(0, 125_000, 250, 501);
    assert_eq!(r.consigne(501).debit, 2800);
}

#[test]
fn quatre_cents_ms_ne_sont_pas_encore_un_retard() {
    let mut r = auto();
    r.envoyee(0, 50_000, 0);
    r.envoyee(1, 50_000, 100);
    r.recu(0, 1_000, 250, 500);
    assert_eq!(r.consigne(500), DEPART);
}

#[test]
fn le_debit_baisse_au_plus_une_fois_par_seconde() {
    let mut r = auto();
    for i in 0..30 {
        r.envoyee(i, 50_000, 0);
    }
    r.recu(0, 125_000, 250, 500);
    assert_eq!(r.consigne(500).debit, 2800);
    r.recu(1, 31_250, 250, 1_499);
    assert_eq!(r.consigne(1_499).debit, 2800);
    r.recu(2, 31_250, 250, 1_500);
    assert_eq!(r.consigne(1_500).debit, 700);
}

#[test]
fn un_retard_ne_fait_jamais_monter() {
    let mut r = auto();
    r.envoyee(0, 1, 0);
    r.envoyee(1, 1, 0);
    // 40 000 kbit/s : une vieille file qui se vide.
    r.recu(0, 1_250_000, 250, 500);
    assert_eq!(r.consigne(500).debit, 6000);
}

#[test]
fn le_debit_reste_au_dessus_de_150_avec_moins_d_images() {
    let images = |octets: u64| {
        let mut r = auto();
        r.envoyee(0, 1, 0);
        r.envoyee(1, 1, 0);
        r.recu(0, octets, 1_000, 1_000);
        let c = r.consigne(1_000);
        (c.debit, c.images)
    };
    assert_eq!(images(0), (150, 8));
    assert_eq!(images(89_250), (499, 8)); // 714 kbit/s
    assert_eq!(images(89_375), (500, 15)); // 715 kbit/s
    assert_eq!(images(267_750), (1499, 15)); // 2 142 kbit/s
    assert_eq!(images(267_875), (1500, 30)); // 2 143 kbit/s
}

#[test]
fn le_temps_ou_rien_ne_partait_ne_compte_pas_dans_ce_qui_arrive() {
    let mut r = auto();
    // L'écran n'a pas bougé pendant 10 s : la page compte `ms` depuis son
    // `recu` d'avant, mais les octets sont arrivés en 500 ms.
    r.envoyee(0, 250_000, 10_000);
    r.envoyee(1, 250_000, 10_050);
    r.recu(0, 250_000, 10_500, 10_500);
    assert_eq!(r.consigne(10_500).debit, 2800);
}

#[test]
fn sans_duree_aucune_mesure() {
    let mut r = auto();
    r.envoyee(0, 1, 0);
    r.envoyee(1, 1, 0);
    r.recu(0, 0, 0, 500);
    assert_eq!(r.consigne(500).debit, 6000);
}

#[test]
fn tout_va_bien_trois_secondes_il_monte_de_15_pour_cent() {
    let mut r = auto();
    // 50 000 octets toutes les 100 ms : 4 000 kbit/s, plus de la moitié.
    defiler(&mut r, 0, 3_000, 50_000, 100);
    assert_eq!(r.consigne(2_999).debit, 6000);
    r.recu(29, 1, 100, 3_000);
    assert_eq!(r.consigne(3_000).debit, 6900);
    // Trois secondes de plus avant la marche suivante.
    defiler(&mut r, 3_000, 6_000, 50_000, 100);
    assert_eq!(r.consigne(5_999).debit, 6900);
    r.recu(59, 1, 100, 6_000);
    assert_eq!(r.consigne(6_000).debit, 7935);
}

#[test]
fn un_debit_qui_sert_a_la_moitie_ou_moins_ne_monte_pas() {
    let apres = |octets: usize| {
        let mut r = auto();
        r.envoyee(0, octets, 0);
        r.recu(0, 1, 3_000, 3_000);
        r.consigne(3_000).debit
    };
    // 3 000 kbit/s pendant 3 s : 1 125 000 octets.
    assert_eq!(apres(1_125_000), 6000);
    assert_eq!(apres(1_126_000), 6900);
}

#[test]
fn les_trois_secondes_repartent_apres_un_moment_calme() {
    let mut r = auto();
    r.envoyee(0, 10, 0);
    r.recu(0, 10, 100, 20_000);
    // L'écran bouge enfin : la moyenne ne traîne pas les 20 s de calme.
    defiler(&mut r, 20_000, 23_000, 50_000, 100);
    r.recu(229, 1, 100, 23_000);
    assert_eq!(r.consigne(23_000).debit, 6900);
}

#[test]
fn un_retard_fait_repartir_les_trois_secondes() {
    let mut r = auto();
    r.envoyee(0, 3_000_000, 0);
    r.envoyee(1, 1, 1_000);
    // En retard à 2 000, mais ce qui arrive (40 000 kbit/s) ne fait rien baisser.
    r.recu(0, 1_250_000, 250, 2_000);
    r.envoyee(2, 3_000_000, 2_000);
    r.recu(2, 1, 250, 3_500);
    assert_eq!(r.consigne(3_500).debit, 6000);
    r.recu(2, 1, 250, 5_000); // un double ne compte pas
    assert_eq!(r.consigne(5_000).debit, 6000);
    r.envoyee(3, 1, 5_000);
    r.recu(3, 1, 250, 5_000);
    assert_eq!(r.consigne(5_000).debit, 6900);
}

#[test]
fn le_debit_plafonne_a_20_000() {
    let mut r = auto();
    for i in 1..=20u32 {
        let t = u64::from(i) * 3_000;
        r.envoyee(i, 10_000_000, t);
        r.recu(i, 1, 250, t);
    }
    assert_eq!(r.consigne(60_000).debit, 20_000);
}

#[test]
fn une_page_muette_suspend_puis_reprend_par_une_cle() {
    let mut r = auto();
    r.envoyee(1, 1_000, 0);
    r.envoyee(2, 1_000, 100);
    assert_eq!(r.consigne(2_000), DEPART);
    let suspendue = Consigne {
        suspendu: true,
        ..DEPART
    };
    assert_eq!(r.consigne(2_001), suspendue);
    // Le débit n'a pas fondu : rien ne dit ce qui arrive.
    assert_eq!(r.consigne(600_000), suspendue);

    // Une partie seulement : toujours suspendu, même si le retard retombe.
    r.envoyee(3, 1_000, 600_000);
    r.recu(2, 250_000, 250, 600_100);
    assert_eq!(r.consigne(600_100), suspendue);
    // La page a rattrapé.
    r.recu(3, 250_000, 250, 600_200);
    assert_eq!(
        r.consigne(600_200),
        Consigne {
            cle: true,
            ..DEPART
        }
    );
    assert_eq!(r.consigne(600_201), DEPART);
}

#[test]
fn une_page_a_jour_n_est_jamais_suspendue() {
    let mut r = auto();
    r.envoyee(1, 1_000, 0);
    r.recu(1, 1_000, 250, 250);
    assert_eq!(r.consigne(60_000), DEPART);
}

#[test]
fn les_trois_secondes_repartent_a_la_reprise() {
    let mut r = auto();
    r.envoyee(1, 10_000_000, 0);
    assert!(r.consigne(2_500).suspendu);
    r.recu(1, 1, 3_000, 3_000);
    assert_eq!(r.consigne(3_000).debit, 6000);
    r.envoyee(2, 10_000_000, 3_000);
    r.recu(2, 1, 250, 5_999);
    assert_eq!(r.consigne(5_999).debit, 6000);
    r.envoyee(3, 1, 6_000);
    r.recu(3, 1, 250, 6_000);
    assert_eq!(r.consigne(6_000).debit, 6900);
}

#[test]
fn les_numeros_font_le_tour() {
    let mut r = auto();
    r.envoyee(u32::MAX, 1_000, 0);
    r.envoyee(0, 1_000, 10);
    r.envoyee(1, 1_000, 2_000);
    // 0 vient après le plus grand : les deux premières sont dessinées.
    r.recu(0, 2_000, 250, 2_050);
    assert_eq!(r.consigne(4_000), DEPART);
    assert!(r.consigne(4_001).suspendu);
}

#[test]
fn un_recu_absent_est_rattrape_par_le_suivant() {
    let mut r = auto();
    for i in 0..5 {
        r.envoyee(i, 1_000, u64::from(i) * 100);
    }
    r.recu(4, 5_000, 500, 500);
    assert_eq!(r.consigne(60_000), DEPART);
}

#[test]
fn un_recu_en_double_ou_d_une_image_jamais_envoyee_est_ignore() {
    let mut r = auto();
    r.envoyee(1, 1_000, 0);
    r.envoyee(2, 1_000, 100);
    r.recu(1, 1_250_000, 250, 200);
    // Sinon, ces deux-là feraient tomber le débit, ou solderaient l'image 2.
    r.recu(1, 1, 250, 1_000);
    r.recu(900, 1, 250, 1_000);
    assert_eq!(r.consigne(1_000), DEPART);
    assert!(r.consigne(2_101).suspendu);
}

#[test]
fn les_bandes_d_une_image_portent_le_meme_numero() {
    let mut r = auto();
    for _ in 0..3 {
        r.envoyee(5, 1_000, 0);
    }
    r.recu(5, 3_000, 250, 250);
    assert_eq!(r.consigne(60_000), DEPART);
}

#[test]
fn une_cle_demandee_oublie_les_images_perdues() {
    // Après une erreur de décodage, elles ne seront jamais dessinées.
    let mut r = auto();
    r.envoyee(1, 1_000, 0);
    assert!(r.consigne(3_000).suspendu);
    r.cle_demandee(3_000);
    assert_eq!(
        r.consigne(3_000),
        Consigne {
            cle: true,
            ..DEPART
        }
    );
    assert_eq!(r.consigne(60_000), DEPART);
    // Sans suspension, le programme envoie déjà la clé demandée.
    r.cle_demandee(60_000);
    assert_eq!(r.consigne(60_000), DEPART);
}

#[test]
fn une_heure_qui_recule_ne_casse_rien() {
    let mut r = Regulateur::new(Qualite::Auto, 1_000);
    r.envoyee(1, 1_000, 1_000);
    r.envoyee(2, 1_000, 1_000);
    r.recu(1, u64::MAX, u64::MAX, 500);
    assert_eq!(r.consigne(0), DEPART);
}
