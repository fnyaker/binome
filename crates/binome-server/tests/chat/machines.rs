//! Les machines reliées (`docs/connecteur.md`) : un PC s'inscrit avec un code,
//! se voit dans la liste, revient seul, se retire. Le PC est le vrai
//! connecteur ; il passe par l'accès distant, comme à travers un relais HTTPS.

use binome_connecteur::{
    Adresse, Arret, Connecteur, Delais, Entete, Etat, Inscription, Moyens, Permis, Prise, Refus,
    Route, depuis_messages,
};
use futures_util::future::{self, BoxFuture};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use super::acces::{Loin, NOM, loin};
use super::fichiers::json_de;
use super::*;

const MOYENS: Moyens = Moyens {
    coeurs: 12,
    memoire_mo: 32_000,
};

const PATIENCE: Duration = Duration::from_secs(20);

/// Le chemin d'un relais : il garde le nom demandé et signe ce qu'il transmet.
struct Relais(u16);

impl Route for Relais {
    fn joindre<'a>(&'a self, a: &'a Adresse) -> BoxFuture<'a, std::io::Result<Box<dyn Prise>>> {
        Box::pin(async move {
            let url = format!("ws://127.0.0.1:{}{}", self.0, binome_connecteur::CHEMIN);
            let mut r = url.into_client_request().unwrap();
            let hote = format!("{}:{}", a.hote, a.port).parse().unwrap();
            r.headers_mut().insert("host", hote);
            r.headers_mut()
                .insert("x-forwarded-for", "100.64.0.9".parse().unwrap());
            let (ws, _) = connect_async(r).await.map_err(std::io::Error::other)?;
            let (ecriture, lecture) = ws.split();
            let lecture = lecture.filter_map(|m| {
                future::ready(match m {
                    Ok(Message::Binary(o)) => Some(Ok(o)),
                    Ok(_) => None,
                    Err(e) => Some(Err(std::io::Error::other(e))),
                })
            });
            let ecriture = ecriture
                .with(|o| {
                    future::ok::<_, tokio_tungstenite::tungstenite::Error>(Message::Binary(o))
                })
                .sink_map_err(std::io::Error::other);
            Ok(Box::new(depuis_messages(lecture, ecriture)) as Box<dyn Prise>)
        })
    }
}

/// `/api/machines…`, depuis le PC qui héberge Binome.
async fn machines(l: &Loin, methode: &str, reste: &str) -> (u16, Value) {
    let r = http()
        .request(
            methode.parse().unwrap(),
            format!("http://{}/api/machines{reste}", l.e.host),
        )
        .header("x-binome-token", TOKEN)
        .send()
        .await
        .unwrap();
    let code = r.status().as_u16();
    let texte = r.text().await.unwrap();
    (code, serde_json::from_str(&texte).unwrap_or(json!(texte)))
}

/// Attend que la première machine soit reliée, ou non.
async fn voir_reliee(l: &Loin, voulu: bool) -> Value {
    for _ in 0..500 {
        let m = machines(l, "GET", "").await.1["machines"][0].clone();
        if m["reliee"] == voulu {
            return m;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("la machine devrait être reliée : {voulu}");
}

fn lancer(l: &Loin, chemin: PathBuf) -> Connecteur {
    lancer_avec(l, chemin, Permis::default())
}

fn lancer_avec(l: &Loin, chemin: PathBuf, permis: Permis) -> Connecteur {
    let delais = Delais {
        essai_min: Duration::from_millis(50),
        ..Delais::default()
    };
    Connecteur::lancer(chemin, Relais(l.port), MOYENS, permis, delais).unwrap()
}

/// La commande d'un PC ou d'un worker télécharge ce Binome, et seulement avec
/// son secret.
#[tokio::test]
async fn une_machine_recoit_le_programme_qui_tourne_ici() {
    let l = loin().await;
    l.activer().await;
    let demande = |corps: Value| {
        let url = format!("http://{}/api/machines/code", l.e.host);
        let r = http()
            .post(url)
            .header("x-binome-token", TOKEN)
            .json(&corps);
        async { json_de(&r.send().await.unwrap().text().await.unwrap()) }
    };
    let de_loin = |chemin: &str| l.depuis("GET", l.port, chemin).send();
    // Plusieurs centaines de mégaoctets : lu une fois, reçu une fois.
    let ici = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    let empreinte = binome_connecteur::Empreinte::de(&ici);
    for (corps, fichier, fin) in [
        (
            json!({}),
            "binome-pc",
            " && ./binome-pc connecter --installer ",
        ),
        (
            json!({ "worker": true }),
            "binome-worker",
            " && sudo ./binome-worker worker --paquets ",
        ),
    ] {
        let c = demande(corps).await;
        assert_eq!(c["processeur"], std::env::consts::ARCH);
        assert_eq!(c["telecharge"], true);
        let mots: Vec<&str> = c["commande"].as_str().unwrap().split('\'').collect();
        let [_, adresse, _, verifier, lancer, invitation, ""] = mots[..] else {
            panic!("{mots:?}");
        };
        assert!(lancer.ends_with(fin), "{lancer}");
        assert_eq!(invitation, c["invitation"]);
        let chemin = adresse.strip_prefix(&format!("https://{NOM}:{}", l.port));
        let chemin = chemin.expect("à la même adresse que l'invitation");
        // De loin, sans être un appareil associé.
        let r = l.depuis("GET", l.port, chemin);
        let r = r.timeout(Duration::from_secs(120)).send().await.unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(r.content_length(), Some(ici.len() as u64));
        if fichier == "binome-pc" {
            assert!(r.bytes().await.unwrap() == ici);
        }
        assert_eq!(verifier, format!("{empreinte}  {fichier}"));
    }
    let faux = de_loin("/api/machines/programme/autre").await.unwrap();
    assert_eq!(faux.status(), 404);
}

#[tokio::test]
async fn un_pc_se_relie_revient_et_se_retire() {
    let l = loin().await;
    let (code, liste) = machines(&l, "GET", "").await;
    assert_eq!(code, 200);
    assert_eq!(liste, json!({ "adresse": null, "machines": [] }));
    // Sans adresse joignable, une invitation ne servirait à rien.
    let (code, non) = machines(&l, "POST", "/code").await;
    assert_eq!(code, 409);
    assert!(non.as_str().unwrap().contains("Accès depuis"), "{non}");

    l.activer().await;
    let adresse = format!("https://{NOM}:{}", l.port);
    assert_eq!(machines(&l, "GET", "").await.1["adresse"], *adresse);
    let (code, c) = machines(&l, "POST", "/code").await;
    assert_eq!((code, &c["secondes"]), (200, &json!(900)));
    let invitation = c["invitation"].as_str().unwrap();
    assert!(invitation.starts_with(&format!("{adresse}#")));

    let d = tempfile::tempdir().unwrap();
    let chemin = d.path().join("machine.json");
    Inscription::nouvelle(invitation.parse().unwrap(), "Tour de Léa")
        .unwrap()
        .garder(&chemin)
        .unwrap();
    let pc = lancer(&l, chemin);
    let m = voir_reliee(&l, true).await;
    assert_eq!(
        (&m["nom"], &m["worker"]),
        (&json!("tour-de-lea"), &json!(false))
    );
    assert_eq!(m["moyens"], json!({ "coeurs": 12, "memoireMo": 32_000 }));
    let mut cles: Vec<&String> = m.as_object().unwrap().keys().collect();
    cles.sort();
    // Rien de sa clé.
    assert_eq!(
        cles,
        [
            "arret",
            "id",
            "inscriteLe",
            "moyens",
            "nom",
            "reliee",
            "vueLe",
            "worker"
        ]
    );

    // Rien n'y travaille : elle peut s'éteindre aussitôt, ou continuer.
    let arret = format!("/{}/arret", m["id"].as_str().unwrap());
    let (code, _) = machines(&l, "DELETE", &arret).await;
    assert_eq!(code, 404);
    assert_eq!(machines(&l, "POST", "/inconnue/arret").await.0, 404);
    let (code, vu) = machines(&l, "POST", &arret).await;
    assert_eq!((code, &vu["machines"][0]["reliee"]), (200, &json!(true)));
    let mut vu = Value::Null;
    for _ in 0..500 {
        vu = machines(&l, "GET", "").await.1["machines"][0]["arret"].clone();
        if vu["etape"]["genre"] == "pret" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!((&vu["total"], &vu["restes"]), (&json!(0), &json!([])));
    let (code, vu) = machines(&l, "DELETE", &arret).await;
    assert_eq!((code, &vu["machines"][0]["arret"]), (200, &Value::Null));

    // Fermer l'accès la coupe ; elle revient seule à la réouverture.
    let (code, _) = l.pc("PUT", "", json!({ "actif": false })).await;
    assert_eq!(code, 200);
    voir_reliee(&l, false).await;
    let (code, dit) = machines(&l, "POST", &arret).await;
    assert_eq!(code, 409);
    assert!(dit.as_str().unwrap().contains("n'est pas reliée"), "{dit}");
    l.activer().await;
    voir_reliee(&l, true).await;

    let id = m["id"].as_str().unwrap();
    let (code, liste) = machines(&l, "DELETE", &format!("/{id}")).await;
    assert_eq!((code, &liste["machines"]), (200, &json!([])));
    let mut etat = pc.etat();
    let fini = etat.wait_for(|e| matches!(e, Etat::Arrete(_))).await;
    assert!(matches!(
        *fini.unwrap(),
        Etat::Arrete(Arret::Refus(Refus::Revoquee))
    ));
    let (code, _) = machines(&l, "DELETE", &format!("/{id}")).await;
    assert_eq!(code, 404);
}

#[tokio::test]
async fn seul_un_appareil_du_proprietaire_gere_les_machines() {
    let l = loin().await;
    l.activer().await;
    let jeton = l.associer("Téléphone").await;
    let essais = async || {
        let mut codes = Vec::new();
        for (methode, route) in [
            ("GET", ""),
            ("POST", "/code"),
            ("DELETE", "/inconnue"),
            ("POST", "/inconnue/arret"),
        ] {
            let chemin = format!("/api/machines{route}");
            codes.push(l.api(&jeton, methode, &chemin, json!({})).await.0);
        }
        codes
    };
    assert_eq!(essais().await, [403, 403, 403, 403]);
    let (_, etat) = l.pc("GET", "", json!(null)).await;
    let id = etat["appareils"][0]["id"].as_str().unwrap();
    // Un PC relié reçoit les fichiers du projet : « réglages » ne suffit pas.
    let droits = json!({ "reglages": true, "terminal": true });
    l.pc("PUT", &format!("/appareils/{id}"), droits).await;
    assert_eq!(essais().await, [403, 403, 403, 403]);
    let droit = json!({ "proprietaire": true });
    l.pc("PUT", &format!("/appareils/{id}"), droit).await;
    assert_eq!(essais().await, [200, 200, 404, 404]);
    let (code, _) = l.api("", "GET", "/api/machines", json!(null)).await;
    assert_eq!(code, 401);
}

#[tokio::test]
async fn sans_code_valable_rien_ne_s_inscrit() {
    let l = loin().await;
    l.activer().await;
    let (_, c) = machines(&l, "POST", "/code").await;
    let d = tempfile::tempdir().unwrap();
    let mut arrets = Vec::new();
    for nom in ["un", "deux"] {
        let chemin = d.path().join(nom);
        Inscription::nouvelle(c["invitation"].as_str().unwrap().parse().unwrap(), nom)
            .unwrap()
            .garder(&chemin)
            .unwrap();
        let pc = lancer(&l, chemin);
        let mut etat = pc.etat();
        let vu = etat.wait_for(|e| matches!(e, Etat::Arrete(_) | Etat::Relie(_)));
        let vu = tokio::time::timeout(PATIENCE, vu).await;
        arrets.push(matches!(
            *vu.expect("ni relié ni refusé").unwrap(),
            Etat::Arrete(Arret::Refus(Refus::CodeInvalide))
        ));
        drop(pc);
    }
    assert_eq!(arrets, [false, true]);
    let (_, liste) = machines(&l, "GET", "").await;
    assert_eq!(liste["machines"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn un_registre_abime_se_dit_et_ne_s_ecrase_pas() {
    let l = loin().await;
    l.activer().await;
    let fichier = l.e.state.store().root().join("machines.json");
    std::fs::write(&fichier, "{").unwrap();
    for (methode, reste) in [("GET", ""), ("POST", "/code"), ("DELETE", "/x")] {
        let (code, dit) = machines(&l, methode, reste).await;
        assert_eq!(code, 500, "{methode}");
        assert!(dit.as_str().unwrap().contains("machines.json"), "{dit}");
    }
    assert_eq!(std::fs::read_to_string(&fichier).unwrap(), "{");
    // Réparé, il se relit sans redémarrer.
    std::fs::write(&fichier, json!({ "machines": [] }).to_string()).unwrap();
    assert_eq!(machines(&l, "GET", "").await.0, 200);
    let (code, texte) = l.api("", "GET", "/api/health", json!(null)).await;
    assert_eq!((code, json_de(&format!("\"{texte}\""))), (200, json!("ok")));
}

/// Le serveur lance un conteneur sur le PC par une commande ordinaire ; le PC ne
/// joint au serveur que la socket citée (docs/conteneurs-distants.md).
#[tokio::test]
async fn un_conteneur_part_sur_un_pc_relie() {
    use binome_distant::{CONTENEUR, SOCKET, Secrets, Trame, passer};
    use binome_maitre::sous::SousConteneur;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let l = loin().await;
    l.activer().await;
    let (_, c) = machines(&l, "POST", "/code").await;
    let d = tempfile::tempdir().unwrap();
    let chemin = d.path().join("machine.json");
    let invitation = c["invitation"].as_str().unwrap().parse().unwrap();
    let inscription = Inscription::nouvelle(invitation, "Tour").unwrap();
    inscription.garder(&chemin).unwrap();
    assert!(l.e.state.projet_distant("inconnue", "p1").is_none());
    let pc = lancer_avec(&l, chemin, Permis::pour([CONTENEUR]));
    let id = voir_reliee(&l, true).await["id"].clone();
    let projet = l.e.state.projet_distant(id.as_str().unwrap(), "p1");
    let projet = projet.unwrap();

    let ecoute = tokio::net::UnixListener::bind(d.path().join("filtre.sock")).unwrap();
    tokio::spawn(async move {
        let (mut s, _) = ecoute.accept().await.unwrap();
        s.write_all(b"filtre").await.unwrap();
    });
    let citees = ["filtre.sock".to_string()];
    let sous = SousConteneur::nouveau("a", "img:1");
    let depart = projet.lancer(sous, Some((d.path(), &citees))).unwrap();
    assert!(depart.commande.program.is_absolute());
    assert_eq!(depart.commande.args[0], "conteneur-distant");
    assert_eq!(
        depart.retirer.args,
        ["conteneur-distant", "--arreter", &depart.commande.args[1]]
    );

    // Le PC répond avec ce qu'il lit sur la socket.
    let lien = pc.relie().await.unwrap();
    let repondre = async {
        let mut e = lien.accepter().await.unwrap();
        assert_eq!(e.entete.details, json!({ "projet": "p1" }));
        let Trame::Travail(t) = Trame::lire(&mut e.flux).await.unwrap().unwrap() else {
            panic!("un travail attendu");
        };
        let details = json!({ "projet": "p1", "conteneur": t.id, "socket": "filtre.sock" });
        let genre = SOCKET.to_string();
        let mut s = lien.ouvrir(Entete { genre, details }).await.unwrap();
        let mut lu = Vec::new();
        s.read_to_end(&mut lu).await.unwrap();
        Trame::Sortie(lu).ecrire(&mut e.flux).await.unwrap();
        Trame::Fin(4).ecrire(&mut e.flux).await.unwrap();
        e.flux.shutdown().await.unwrap();
        // Le serveur ferme ensuite de son côté.
        while let Ok(Some(_)) = Trame::lire(&mut e.flux).await {}
    };
    let socket = PathBuf::from(&depart.commande.args[1]);
    let (mut sortie, entree) = (Vec::new(), tokio::io::empty());
    let suivre = passer(
        &socket,
        Secrets::default(),
        entree,
        &mut sortie,
        tokio::io::sink(),
    );
    let (code, ()) = tokio::join!(suivre, repondre);
    assert_eq!((code, &*sortie), (4, &b"filtre"[..]));
}

/// Un PC prend rang quand il accepte des projets, reste éteint quand il part, et
/// disparaît quand on le retire.
#[tokio::test]
async fn un_pc_prend_rang_selon_ce_qu_il_accepte() {
    use binome_distant::{OFFRE, Offre, Trame};

    let l = loin().await;
    l.activer().await;
    let d = tempfile::tempdir().unwrap();
    let inscrire = async |nom: &str| {
        let (_, c) = machines(&l, "POST", "/code").await;
        let chemin = d.path().join(nom);
        let invitation = c["invitation"].as_str().unwrap().parse().unwrap();
        let inscription = Inscription::nouvelle(invitation, nom).unwrap();
        inscription.garder(&chemin).unwrap();
        chemin
    };
    let rang = || -> Vec<(String, bool)> {
        let toutes = l.e.state.agents().places().machines().into_iter();
        let autres = toutes.filter(|m| m.nom != "serveur");
        autres.map(|m| (m.nom, m.allumee)).collect()
    };
    let attendre = async |voulu: &[(&str, bool)]| {
        let voulu: Vec<_> = voulu.iter().map(|(n, a)| (n.to_string(), *a)).collect();
        for _ in 0..500 {
            if rang() == voulu {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("{voulu:?} attendu, vu {:?}", rang());
    };
    /// Un PC qui répond ces projets.
    async fn offrir(pc: &Connecteur, projets: &[&str]) {
        let demande = async { pc.relie().await.unwrap().accepter().await.unwrap() };
        let demande = tokio::time::timeout(PATIENCE, demande).await;
        let mut e = demande.expect("rien n'est demandé à ce PC");
        assert_eq!(e.entete.genre, OFFRE);
        let projets = Some(projets.iter().map(|p| p.to_string()).collect());
        let offre = Trame::Offre(Offre { projets });
        offre.ecrire(&mut e.flux).await.unwrap();
    }

    // Sans permis, il n'accepte rien : seulement dans la liste.
    let muet = lancer(&l, inscrire("muet").await);
    let tour = inscrire("tour").await;
    let pc = lancer_avec(&l, tour.clone(), Permis::pour([OFFRE]));
    offrir(&pc, &["p1"]).await;
    attendre(&[("tour", true)]).await;
    // Un autre projet n'y va jamais.
    let demande = binome_agents::container::RunOptions {
        project: "p2".into(),
        ..Default::default()
    };
    let mut demande = demande.demande(
        binome_machines::Genre::Fil,
        None,
        "i",
        binome_machines::Vie::Tour,
    );
    demande.machine = binome_machines::Choix::Seulement("tour".into());
    let places = l.e.state.agents().places();
    let refus = places.prendre(demande.clone(), |_| {}).await.unwrap_err();
    assert!(refus.contains("n'accepte pas ce projet"), "{refus}");
    demande.projet = "p1".into();
    assert!(places.prendre(demande, |_| {}).await.is_ok());

    pc.arreter().await;
    attendre(&[("tour", false)]).await;
    // Son humain n'accepte plus rien.
    let pc = lancer_avec(&l, tour, Permis::pour([OFFRE]));
    offrir(&pc, &[]).await;
    attendre(&[]).await;
    pc.arreter().await;
    assert_eq!(rang(), []);
    drop(muet);

    // Au démarrage, les machines connues sont éteintes ; une retirée s'en va.
    l.e.state.init().await;
    attendre(&[("muet", false), ("tour", false)]).await;
    let (_, liste) = machines(&l, "GET", "").await;
    let connues = liste["machines"].as_array().unwrap();
    let tour = connues.iter().find(|m| m["nom"] == "tour").unwrap();
    let id = tour["id"].as_str().unwrap();
    machines(&l, "DELETE", &format!("/{id}")).await;
    assert_eq!(rang(), [("muet".to_string(), false)]);
}
