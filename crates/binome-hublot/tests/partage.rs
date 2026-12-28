//! Un bureau partagé : la vidéo, les réponses et la main.

use binome_hublot::messages::{Codec, VersBureau, VersPage};
use binome_hublot::partage::{MAIN_AGENT_MS, Occupe, Partage, Pour, Suite};
use binome_hublot::qualite::Qualite;
use serde_json::{Value, json};

const H: Codec = Codec::H264;
const J: Codec = Codec::Jpeg;
const LENTE: Qualite = Qualite::Manuelle {
    images: 5,
    debit: 500,
    nettete: 30,
};

fn regarder(codecs: &[Codec], qualite: Qualite) -> VersBureau {
    VersBureau::Regarder {
        codecs: codecs.to_vec(),
        qualite,
    }
}

fn recu(numero: u32) -> VersBureau {
    VersBureau::Recu {
        numero,
        octets: 100,
        ms: 250,
    }
}

fn image(numero: u32, cle: bool) -> Vec<u8> {
    VersPage::Image {
        codec: H,
        cle,
        numero,
        largeur: 640,
        hauteur: 480,
        haut: 0,
        bande: 480,
        octets: vec![7],
    }
    .en_octets()
}

fn capture(id: u32) -> VersBureau {
    VersBureau::Capture {
        id,
        zone: None,
        cote: None,
    }
}

fn reponse(id: u32, erreur: Option<&str>) -> Vec<u8> {
    let erreur = erreur.map(String::from);
    VersPage::Reponse { id, erreur }.en_octets()
}

/// Un partage où ces pages regardent déjà, l'image clé reçue.
fn avec(pages: &[u64]) -> Partage {
    let mut p = Partage::default();
    for &id in pages {
        p.arriver(id);
        p.de_la_page(id, regarder(&[H, J], Qualite::Auto), 0);
    }
    assert_eq!(p.du_bureau(&image(1, true)), Pour::Pages(pages.to_vec()));
    p
}

fn bureau(s: Suite) -> Vec<VersBureau> {
    assert!(s.pages.is_empty(), "{s:?}");
    s.bureau
}

#[test]
fn one_video_serves_every_page() {
    let mut p = Partage::default();
    p.arriver(1);
    p.arriver(2);
    assert!(!p.regarde());
    assert_eq!(p.regler(LENTE), []);
    let r = |p: &mut Partage, id, c: &[Codec]| p.de_la_page(id, regarder(c, Qualite::Auto), 0);
    // La qualité est celle de la carte, pas celle que dit la page.
    assert_eq!(bureau(r(&mut p, 1, &[H, J])), [regarder(&[H, J], LENTE)]);
    assert!(p.regarde());
    assert_eq!(p.regler(LENTE), []);
    assert_eq!(p.regler(Qualite::Auto), [regarder(&[H, J], Qualite::Auto)]);
    // La seconde page n'a rien d'autre à demander qu'une image clé.
    assert_eq!(bureau(r(&mut p, 2, &[H, J])), [VersBureau::Cle]);
    // Une page qui ne lit que le JPEG l'impose à toutes, jusqu'à son départ.
    p.arriver(3);
    assert_eq!(bureau(r(&mut p, 3, &[J])), [regarder(&[J], Qualite::Auto)]);
    assert_eq!(bureau(p.partir(3)), [regarder(&[H, J], Qualite::Auto)]);
    assert_eq!(
        bureau(p.de_la_page(1, VersBureau::Arreter, 0)),
        [],
        "la seconde regarde encore"
    );
    assert_eq!(bureau(p.partir(2)), [VersBureau::Arreter]);
    assert!(!p.regarde());
    assert_eq!(bureau(p.partir(1)), []);
}

#[test]
fn a_page_joins_the_video_at_a_key_image() {
    let mut p = avec(&[1]);
    let etat = VersPage::Etat {
        largeur: 640,
        hauteur: 480,
        codec: H,
        images: 30,
        debit: 0,
    }
    .en_octets();
    assert_eq!(p.du_bureau(&etat), Pour::Pages(vec![1]));
    assert_eq!(p.taille(), Some((640, 480)));
    assert_eq!(p.arriver(2), Some(etat.clone()), "le dernier état d'abord");
    // Sans regarder, elle suit la taille de l'écran, pas la vidéo.
    assert_eq!(p.du_bureau(&etat), Pour::Pages(vec![1, 2]));
    assert_eq!(p.du_bureau(&image(2, true)), Pour::Pages(vec![1]));
    p.de_la_page(2, regarder(&[H], Qualite::Auto), 0);
    assert_eq!(p.du_bureau(&image(3, false)), Pour::Pages(vec![1]));
    assert_eq!(p.du_bureau(&image(4, true)), Pour::Pages(vec![1, 2]));
    assert_eq!(p.du_bureau(&image(5, false)), Pour::Pages(vec![1, 2]));
    // Une page qui n'arrive plus à lire repart aussi d'une image clé.
    assert_eq!(
        bureau(p.de_la_page(1, VersBureau::Cle, 0)),
        [VersBureau::Cle]
    );
    assert_eq!(p.du_bureau(&image(6, false)), Pour::Pages(vec![2]));
    assert_eq!(p.du_bureau(&[]), Pour::Personne);
}

#[test]
fn the_slowest_page_sets_the_pace() {
    let mut p = avec(&[1, 2]);
    let mut dit = |id, n, t| !bureau(p.de_la_page(id, recu(n), t)).is_empty();
    assert!(dit(1, 5, 0), "la seconde n'a encore rien dit");
    assert!(!dit(2, 3, 10), "le bureau sait déjà mieux");
    assert!(!dit(1, 9, 20));
    assert!(dit(2, 7, 30));
    assert!(!dit(1, 11, 40));
    assert!(dit(2, 11, 50));
    assert!(dit(1, 11, 60));
}

#[test]
fn a_frozen_page_stops_holding_the_others_and_comes_back() {
    let mut p = avec(&[1, 2]);
    p.de_la_page(1, recu(5), 0);
    p.de_la_page(2, recu(5), 0);
    // Longtemps, rien ne bouge : personne n'est en retard.
    assert_eq!(bureau(p.de_la_page(1, recu(6), 60_000)), []);
    assert_eq!(bureau(p.de_la_page(1, recu(7), 63_000)), []);
    assert_eq!(bureau(p.de_la_page(1, recu(8), 63_001)), [recu(8)]);
    assert_eq!(p.du_bureau(&image(9, true)), Pour::Pages(vec![1]));
    assert_eq!(
        bureau(p.de_la_page(2, recu(6), 70_000)),
        [VersBureau::Cle],
        "elle se réveille"
    );
    assert_eq!(p.du_bureau(&image(10, false)), Pour::Pages(vec![1]));
    assert_eq!(p.du_bureau(&image(11, true)), Pour::Pages(vec![1, 2]));

    // Une page qui avance, même lentement, n'est pas gelée.
    for (n, t) in [(12, 80_000), (13, 82_000), (14, 84_000), (15, 86_000)] {
        p.de_la_page(1, recu(n + 10), t);
        p.de_la_page(2, recu(n), t + 10);
    }
    assert_eq!(p.du_bureau(&image(30, true)), Pour::Pages(vec![1, 2]));
    // Celle dont la file déborde saute des images, puis demande la suite.
    p.deborde(2);
    p.deborde(9);
    assert_eq!(p.du_bureau(&image(31, true)), Pour::Pages(vec![1]));
    assert_eq!(
        bureau(p.de_la_page(2, VersBureau::Cle, 90_000)),
        [VersBureau::Cle]
    );
    assert_eq!(p.du_bureau(&image(32, true)), Pour::Pages(vec![1, 2]));
}

#[test]
fn the_count_starts_again_with_the_video() {
    let mut p = avec(&[1]);
    p.de_la_page(1, recu(500), 0);
    p.de_la_page(1, VersBureau::Arreter, 0);
    p.de_la_page(1, regarder(&[H], Qualite::Auto), 0);
    assert_eq!(bureau(p.de_la_page(1, recu(1), 0)), [recu(1)]);
}

#[test]
fn answers_go_back_to_who_asked() {
    let mut p = Partage::default();
    p.arriver(1);
    p.arriver(2);
    assert_eq!(bureau(p.de_la_page(1, capture(7), 0)), [capture(1)]);
    assert_eq!(bureau(p.de_la_page(2, capture(7), 0)), [capture(2)]);
    let agent = p.demande_d_agent();
    assert_eq!(agent, 3);
    let png = |id| VersPage::Capture {
        id,
        png: vec![1, 2],
    };
    assert_eq!(
        p.du_bureau(&png(2).en_octets()),
        Pour::Une(2, png(7).en_octets())
    );
    assert_eq!(
        p.du_bureau(&png(2).en_octets()),
        Pour::Personne,
        "déjà rendue"
    );
    assert_eq!(
        p.du_bureau(&reponse(1, Some("non"))),
        Pour::Une(1, reponse(7, Some("non")))
    );
    assert_eq!(p.du_bureau(&png(3).en_octets()), Pour::Agent(3, png(3)));
    assert_eq!(p.du_bureau(&[5, 0]), Pour::Personne, "illisible");
    // Une page partie n'attend plus rien ; un agent, si.
    p.de_la_page(1, capture(8), 0);
    p.demande_d_agent();
    p.partir(1);
    assert_eq!(p.du_bureau(&reponse(4, None)), Pour::Personne);
    assert!(matches!(p.du_bureau(&reponse(5, None)), Pour::Agent(5, _)));
}

#[test]
fn only_the_page_with_the_hand_acts() {
    let mut p = Partage::default();
    p.arriver(1);
    p.arriver(2);
    let clic = || VersBureau::Souris { x: 1.0, y: 2.0 };
    let gestes = |id| VersBureau::Gestes {
        id,
        gestes: json!([]),
    };
    assert_eq!(p.de_la_page(1, clic(), 0), Suite::default());
    let refus = p.de_la_page(1, gestes(4), 0);
    assert_eq!(refus.bureau, []);
    assert_eq!(
        refus.pages,
        [(1, reponse(4, Some("Prends d'abord la main.")))]
    );
    assert_eq!(p.prendre(1, "Ada"), []);
    assert_eq!(p.prendre(1, "Ada"), [], "déjà à elle");
    assert!(p.humain_a_la_main());
    assert_eq!(bureau(p.de_la_page(1, clic(), 0)), [clic()]);
    assert_eq!(bureau(p.de_la_page(1, gestes(4), 0)), [gestes(1)]);
    // Ce qui n'appartient qu'au moteur ne passe jamais.
    let taille = VersBureau::Taille {
        largeur: 640,
        hauteur: 480,
    };
    assert_eq!(p.de_la_page(1, taille, 0), Suite::default());
    assert_eq!(p.de_la_page(1, VersBureau::Relacher, 0), Suite::default());
    let lancer = VersBureau::Lancer {
        id: 5,
        commande: "foot".into(),
    };
    let refus = p.de_la_page(1, lancer, 0);
    assert_eq!((refus.bureau.len(), refus.pages.len()), (0, 1));

    // Une autre page passe devant ; rendre ce qu'on n'a plus ne fait rien.
    assert_eq!(p.prendre(2, "Alan"), [VersBureau::Relacher]);
    assert_eq!(p.rendre(1), []);
    assert_eq!(p.de_la_page(1, clic(), 0), Suite::default());
    assert_eq!(p.rendre(2), [VersBureau::Relacher]);
    assert!(!p.humain_a_la_main());
    // Une page fermée d'un coup rend la main.
    p.prendre(2, "Alan");
    assert_eq!(bureau(p.partir(1)), []);
    assert_eq!(bureau(p.partir(2)), [VersBureau::Relacher]);
    assert!(!p.humain_a_la_main());
}

#[test]
fn agents_wait_for_the_human_and_for_each_other() {
    let mut p = Partage::default();
    p.arriver(1);
    p.arriver(2);
    let dit = |p: &Partage, t| p.etat(1, true, t);
    let rien =
        json!({ "type": "etat", "ouvert": false, "main": null, "attend": false, "agent": null });
    assert_eq!(p.etat(1, false, 0), rien);

    assert_eq!(p.agir("a1", 1000), Ok(()));
    assert_eq!(p.agir("a1", 2000), Ok(()), "sa minute repart");
    let jusque = 2000 + MAIN_AGENT_MS;
    assert_eq!(p.agir("a2", jusque - 1), Err(Occupe::Agent("a1".into())));
    let etat = dit(&p, jusque - 1);
    assert_eq!(etat["main"], json!({ "sorte": "agent", "id": "a1" }));
    assert_eq!(
        (&etat["agent"], &etat["attend"]),
        (&json!("a1"), &json!(false))
    );
    let etat = dit(&p, jusque);
    assert_eq!(
        (&etat["main"], &etat["agent"]),
        (&Value::Null, &Value::Null)
    );
    assert!(p.a_prevenir().is_empty(), "seul l'humain fait attendre");
    assert_eq!(p.agir("a2", jusque), Ok(()));

    // L'humain passe devant, et l'agent est prévenu quand il rend la main.
    assert_eq!(p.prendre(1, "Ada"), [VersBureau::Relacher]);
    assert_eq!(dit(&p, jusque)["attend"], false);
    assert_eq!(p.agir("a2", jusque), Err(Occupe::Humain("Ada".into())));
    p.servir("a1", jusque);
    let etat = dit(&p, jusque);
    assert_eq!(
        etat["main"],
        json!({ "sorte": "humain", "nom": "Ada", "moi": true })
    );
    assert_eq!(
        (&etat["agent"], &etat["attend"]),
        (&json!("a1"), &json!(true))
    );
    assert_eq!(p.etat(2, true, jusque)["main"]["moi"], false);
    assert!(p.a_prevenir().is_empty(), "il l'a encore");
    p.rendre(1);
    assert_eq!(p.a_prevenir(), ["a2"]);
    assert!(p.a_prevenir().is_empty());
    assert_eq!(p.agir("a2", jusque), Ok(()));
}

#[test]
fn a_new_desktop_starts_from_nothing() {
    let mut p = avec(&[1]);
    p.du_bureau(
        &VersPage::Etat {
            largeur: 1,
            hauteur: 1,
            codec: H,
            images: 1,
            debit: 1,
        }
        .en_octets(),
    );
    p.de_la_page(1, capture(1), 0);
    p.agir("a1", 0).unwrap();
    p.ouvrir();
    assert!(!p.regarde());
    assert_eq!((p.arriver(1), p.taille()), (None, None));
    assert_eq!(p.etat(1, true, 0)["main"], Value::Null);
    assert_eq!(p.du_bureau(&reponse(1, None)), Pour::Personne);
    let s = p.de_la_page(1, regarder(&[H], Qualite::Auto), 0);
    assert_eq!(bureau(s), [regarder(&[H], Qualite::Auto)]);
    // La main de l'humain reste à lui.
    p.prendre(1, "Ada");
    p.ouvrir();
    assert!(p.humain_a_la_main());
}
