use super::chiffre::essai::Navigateur;
use super::*;
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicU16, Ordering};

fn abonne(appareil: Option<&str>, adresse: &str) -> (Abonne, Navigateur) {
    let n = Navigateur::nouveau();
    let a = Abonne {
        appareil: appareil.map(str::to_string),
        adresse: adresse.into(),
        p256dh: n.p256dh.clone(),
        auth: n.auth.clone(),
    };
    (a, n)
}

fn sonnerie() -> (tempfile::TempDir, Sonnerie) {
    let d = tempfile::tempdir().unwrap();
    let s = Sonnerie::new(d.path());
    (d, s)
}

type Recu = (axum::http::HeaderMap, Vec<u8>);

/// Un faux service : répond `statut` et garde ce qu'il reçoit.
async fn service(statut: Arc<AtomicU16>) -> (String, Arc<Mutex<Vec<Recu>>>) {
    let recus = Arc::new(Mutex::new(Vec::new()));
    let garde = recus.clone();
    let recevoir = move |h: axum::http::HeaderMap, c: axum::body::Bytes| async move {
        garde.lock().unwrap().push((h, c.to_vec()));
        StatusCode::from_u16(statut.load(Ordering::SeqCst)).unwrap()
    };
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let debut = format!("http://{}/", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, Router::new().fallback(recevoir)).await });
    (debut, recus)
}

#[test]
fn only_the_browsers_services_are_called() {
    for bonne in [
        "https://fcm.googleapis.com/fcm/send/abc",
        "https://web.push.apple.com/Qabc",
        "https://updates.push.services.mozilla.com/wpush/v2/x",
        "https://par02p.notify.windows.com/w/?token=x",
    ] {
        assert!(adresse_permise(bonne, None).is_some(), "{bonne}");
    }
    for mauvaise in [
        "http://fcm.googleapis.com/x",
        "https://fcm.googleapis.com:8443/x",
        "https://moi@fcm.googleapis.com/x",
        "https://:mot@fcm.googleapis.com/x",
        "https://fauxpush.apple.com/x",
        "https://fcm.googleapis.com.exemple.fr/x",
        "https://127.0.0.1/x",
        "http://127.0.0.1:9/x",
        "data:text/plain,x",
        "rien",
    ] {
        assert!(adresse_permise(mauvaise, None).is_none(), "{mauvaise}");
    }
    let essai = Some("http://127.0.0.1:9/");
    assert!(adresse_permise("http://127.0.0.1:9/x", essai).is_some());
    assert!(adresse_permise("http://127.0.0.1:8/x", essai).is_none());
}

#[test]
fn touching_opens_the_project_where_it_waits() {
    assert_eq!(page("p1", None), "/?projet=p1");
    assert_eq!(
        page("p1", Some(&Lieu::Message("m1".into()))),
        "/?projet=p1&voir=message%3Am1"
    );
    assert_eq!(
        page("p1", Some(&Lieu::Apercu("a&b c".into()))),
        "/?projet=p1&voir=apercu%3Aa%26b+c"
    );
}

#[test]
fn the_content_fits_whatever_the_names() {
    let avis = Avis {
        etiquette: "e".into(),
        texte: "\u{1F980}".repeat(1000),
        ou: None,
        presse: true,
    };
    let c = contenu(&"é".repeat(81), &avis, "/?projet=x");
    assert!(c.len() <= chiffre::MAX_CLAIR);
    let v: Value = serde_json::from_slice(&c).unwrap();
    assert_eq!(v["texte"].as_str().unwrap().chars().count(), 300);
    assert_eq!(
        (&v["etiquette"], &v["adresse"]),
        (&json!("e"), &json!("/?projet=x"))
    );
}

#[test]
fn an_answer_says_what_to_do_next() {
    let j = |n| juger(StatusCode::from_u16(n).unwrap());
    assert_eq!(j(201), Envoi::Parti);
    assert_eq!((j(404), j(410)), (Envoi::Perdu, Envoi::Perdu));
    for n in [408, 429, 500, 503] {
        assert!(matches!(j(n), Envoi::Plus(_)), "{n}");
    }
    let dit = "Le service de notifications a répondu 403.";
    assert_eq!(j(403), Envoi::Refuse(dit.into()));
}

#[test]
fn what_is_kept_is_for_the_human_alone_and_survives_a_restart() {
    let (d, s) = sonnerie();
    let fichier = d.path().join(".sonnerie.json");
    assert!(!fichier.exists(), "rien tant que personne ne demande");
    std::fs::write(fichier.with_extension("tmp"), "reste").unwrap();
    let cle = s.identite().unwrap().publique();
    assert_eq!(s.identite().unwrap().publique(), cle);
    let droits = std::fs::metadata(&fichier).unwrap().permissions().mode();
    assert_eq!(droits & 0o777, 0o600);
    let (a, _) = abonne(Some("t1"), "https://x/1");
    let (b, _) = abonne(None, "https://x/2");
    s.changer(|f| f.abonnes = vec![a.clone(), b.clone()])
        .unwrap();

    let s = Sonnerie::new(d.path());
    assert_eq!(s.identite().unwrap().publique(), cle);
    assert_eq!(s.abonnes(), [a.clone(), b.clone()]);
    s.oublier_appareil("inconnu").unwrap();
    s.retirer("https://x/inconnue").unwrap();
    assert_eq!(s.abonnes().len(), 2);
    s.oublier_appareil("t1").unwrap();
    assert_eq!(s.abonnes(), [b]);
    s.retirer("https://x/2").unwrap();
    assert_eq!(s.abonnes(), []);

    // Une clé abîmée se refait ; les abonnements faits avec elle ne valent rien.
    s.changer(|f| (f.cle, f.abonnes) = ("abîmée".into(), vec![a]))
        .unwrap();
    assert_ne!(s.identite().unwrap().publique(), cle);
    assert_eq!(s.abonnes(), []);
}

#[test]
fn an_unreadable_file_is_never_overwritten() {
    let d = tempfile::tempdir().unwrap();
    let fichier = d.path().join(".sonnerie.json");
    std::fs::write(&fichier, "{").unwrap();
    let s = Sonnerie::new(d.path());
    assert!(matches!(s.identite(), Err(ApiError::Unavailable(_))));
    assert_eq!(s.abonnes(), []);
    assert_eq!(std::fs::read_to_string(&fichier).unwrap(), "{");
    std::fs::remove_file(&fichier).unwrap();
    std::fs::create_dir(&fichier).unwrap();
    let s = Sonnerie::new(d.path());
    assert!(matches!(s.identite(), Err(ApiError::Unavailable(_))));
}

#[test]
fn a_screen_that_shows_binome_stays_quiet_for_a_moment() {
    let (_d, s) = sonnerie();
    let (t1, t2) = (Associe("t1".into()), "t2".to_string());
    s.noter_regard(Some(&t1), true);
    let la = s.regards.lock().unwrap()[&Some(t1.0.clone())];
    assert!(s.regarde(Some(&t1.0), la));
    assert!(!s.regarde(Some(&t2), la) && !s.regarde(None, la));
    assert!(s.regarde(Some(&t1.0), la + PRESENCE - Duration::from_secs(1)));
    assert!(!s.regarde(Some(&t1.0), la + PRESENCE));
    s.noter_regard(Some(&t1), false);
    assert!(!s.regarde(Some(&t1.0), la));
    s.noter_regard(None, true);
    assert!(s.regarde(None, Instant::now()));
}

#[tokio::test]
async fn the_service_carries_what_it_cannot_read() {
    let (_d, s) = sonnerie();
    let statut = Arc::new(AtomicU16::new(201));
    let (debut, recus) = service(statut).await;
    *s.essai.lock().unwrap() = Some(debut.clone());
    let (a, n) = abonne(None, &format!("{debut}secrete"));
    assert_eq!(s.envoyer(&a, b"bonjour", true, "s1").await, Envoi::Parti);
    assert_eq!(s.envoyer(&a, b"bonjour", false, "s1").await, Envoi::Parti);
    assert_eq!(s.envoyer(&a, b"bonjour", false, "s2").await, Envoi::Parti);
    let recus = std::mem::take(&mut *recus.lock().unwrap());
    let entete = |i: usize, nom: &str| recus[i].0[nom].to_str().unwrap().to_string();
    assert_eq!(entete(0, "content-encoding"), "aes128gcm");
    assert_eq!(entete(0, "ttl"), "86400");
    assert_eq!(
        (entete(0, "urgency"), entete(1, "urgency")),
        ("high".into(), "normal".into())
    );
    assert_eq!(entete(0, "topic"), entete(1, "topic"));
    assert_ne!(entete(0, "topic"), entete(2, "topic"));
    assert_eq!(entete(0, "topic").len(), 32);
    let publique = s.identite().unwrap().publique();
    assert!(entete(0, "authorization").ends_with(&format!(", k={publique}")));
    let clair = n.ouvrir(&recus[0].1);
    assert!(clair.starts_with(b"bonjour\x02\0"));
}

#[tokio::test(start_paused = true)]
async fn a_failing_service_is_tried_again_and_its_answer_kept() {
    let (_d, s) = sonnerie();
    let statut = Arc::new(AtomicU16::new(503));
    let (debut, recus) = service(statut.clone()).await;
    *s.essai.lock().unwrap() = Some(debut.clone());
    let (a, _) = abonne(None, &format!("{debut}x"));
    s.changer(|f| f.abonnes.push(a.clone())).unwrap();
    let erreur = || s.erreurs.lock().unwrap().get(&a.adresse).cloned();
    let combien = || recus.lock().unwrap().len();
    s.insister(&a, b"x", true, "s").await;
    assert_eq!(combien(), 3);
    assert_eq!(
        erreur().unwrap(),
        "Le service de notifications a répondu 503."
    );
    statut.store(403, Ordering::SeqCst);
    s.insister(&a, b"x", true, "s").await;
    assert_eq!(combien(), 4, "un refus ne change pas en insistant");
    assert!(erreur().unwrap().contains("403"));
    statut.store(201, Ordering::SeqCst);
    s.insister(&a, b"x", true, "s").await;
    assert_eq!((combien(), erreur()), (5, None));
    // Le navigateur s'est désabonné : on l'oublie.
    statut.store(410, Ordering::SeqCst);
    s.insister(&a, b"x", true, "s").await;
    assert_eq!((combien(), s.abonnes().len()), (6, 0));
}

#[tokio::test]
async fn what_cannot_leave_is_said_or_forgotten() {
    let (_d, s) = sonnerie();
    let (mut a, _) = abonne(None, "https://exemple.fr/x");
    assert_eq!(s.envoyer(&a, b"x", true, "s").await, Envoi::Perdu);
    *s.essai.lock().unwrap() = Some("http://127.0.0.1:1/".into());
    a.adresse = "http://127.0.0.1:1/x".into();
    let dit = "Le service de notifications est injoignable.";
    assert_eq!(
        s.envoyer(&a, b"x", true, "s").await,
        Envoi::Plus(dit.into())
    );
    a.auth = "AAAA".into();
    assert_eq!(s.envoyer(&a, b"x", true, "s").await, Envoi::Perdu);
}
