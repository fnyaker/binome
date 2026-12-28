//! Les machines reliées (`docs/connecteur.md`) : un PC s'inscrit avec un code,
//! se voit dans la liste, revient seul, se retire. Le PC est le vrai
//! connecteur ; il passe par l'accès distant, comme à travers un relais HTTPS.

use binome_connecteur::{
    Adresse, Arret, Connecteur, Delais, Etat, Inscription, Moyens, Permis, Prise, Refus, Route,
    depuis_messages,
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
    let delais = Delais {
        essai_min: Duration::from_millis(50),
        ..Delais::default()
    };
    Connecteur::lancer(chemin, Relais(l.port), MOYENS, Permis::default(), delais).unwrap()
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
    assert_eq!(c["commande"], format!("binome connecter '{invitation}'"));

    let d = tempfile::tempdir().unwrap();
    let chemin = d.path().join("machine.json");
    Inscription::nouvelle(invitation.parse().unwrap(), "Tour de Léa")
        .unwrap()
        .garder(&chemin)
        .unwrap();
    let pc = lancer(&l, chemin);
    let m = voir_reliee(&l, true).await;
    assert_eq!(m["nom"], "tour-de-lea");
    assert_eq!(m["moyens"], json!({ "coeurs": 12, "memoireMo": 32_000 }));
    let mut cles: Vec<&String> = m.as_object().unwrap().keys().collect();
    cles.sort();
    // Rien de sa clé.
    assert_eq!(
        cles,
        ["id", "inscriteLe", "moyens", "nom", "reliee", "vueLe"]
    );

    // Fermer l'accès la coupe ; elle revient seule à la réouverture.
    let (code, _) = l.pc("PUT", "", json!({ "actif": false })).await;
    assert_eq!(code, 200);
    voir_reliee(&l, false).await;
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
async fn un_appareil_ne_gere_les_machines_qu_avec_le_droit_aux_reglages() {
    let l = loin().await;
    l.activer().await;
    let jeton = l.associer("Téléphone").await;
    let essais = async || {
        let mut codes = Vec::new();
        for (methode, route) in [("GET", ""), ("POST", "/code"), ("DELETE", "/inconnue")] {
            let chemin = format!("/api/machines{route}");
            codes.push(l.api(&jeton, methode, &chemin, json!(null)).await.0);
        }
        codes
    };
    assert_eq!(essais().await, [403, 403, 403]);
    let (_, etat) = l.pc("GET", "", json!(null)).await;
    let id = etat["appareils"][0]["id"].as_str().unwrap();
    let droit = json!({ "reglages": true });
    l.pc("PUT", &format!("/appareils/{id}"), droit).await;
    assert_eq!(essais().await, [200, 200, 404]);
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
        let vu = etat
            .wait_for(|e| matches!(e, Etat::Arrete(_) | Etat::Relie(_)))
            .await;
        arrets.push(matches!(
            *vu.unwrap(),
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
