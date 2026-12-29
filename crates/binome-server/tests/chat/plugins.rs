//! Les plugins par l'API (docs/plugins.md) : examiner, installer, allumer, la
//! page de la carte et ses fichiers, l'export et l'import.

use std::collections::HashMap;
use std::io::{Cursor, Write};
use std::sync::Arc;

use reqwest::Method;
use zip::write::SimpleFileOptions;

use super::securite::is_permission;
use super::*;
use binome_server::{Construction, Sources};

const PART: &str = "io.github.fnyaker.binome";
const JS: &str = "export const dire = () => 1;";

fn paquet(version: &str, licence: &str) -> Vec<u8> {
    paquet_de(version, licence, "<p>ciel</p>", json!({}))
}

fn paquet_de(version: &str, licence: &str, html: &str, manifeste: Value) -> Vec<u8> {
    zipper(&contenu(version, licence, html, manifeste))
}

fn contenu(version: &str, licence: &str, html: &str, manifeste: Value) -> Vec<(String, String)> {
    let p = |c: &str| format!("{PART}/{c}");
    vec![
        (
            "plugin.json".to_string(),
            json!({ "name": "meteo", "version": version, "license": licence,
                "extensions": { PART: { "format": 1, "ouvre": [
                    { "motif": "**/*.csv", "modele": "lecteur", "parametre": "f" }] } } })
            .to_string(),
        ),
        (
            p("modeles/carte/modele.json"),
            json!({ "id": "carte", "nom": "Météo", "version": 1, "manifeste": manifeste })
                .to_string(),
        ),
        (p("modeles/carte/carte.html"), html.into()),
        (
            p("modeles/lecteur/modele.json"),
            json!({ "id": "lecteur", "nom": "Relevés", "version": 1, "parametres": [
                { "nom": "f", "libelle": "F", "sorte": "fichier" }],
                "manifeste": { "fichiersEcrits": ["{{f}}"] } })
            .to_string(),
        ),
        (p("modeles/lecteur/carte.html"), "<p>relevés</p>".into()),
        (
            p("roles/meteo.json"),
            json!({ "name": "Météorologue", "prompt": "Regarde." }).to_string(),
        ),
        (p("fichiers/js/app.js"), JS.into()),
        ("assets/icon.png".into(), "png".into()),
    ]
}

fn zipper(entrees: &[(String, String)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (nom, t) in entrees {
        z.start_file(nom, SimpleFileOptions::default()).unwrap();
        z.write_all(t.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

impl Env {
    async fn examiner(&self, octets: Vec<u8>) -> (u16, Value) {
        let r = http()
            .post(format!("http://{}/api/plugins/examiner", self.host))
            .header("x-binome-token", TOKEN)
            .body(octets)
            .send()
            .await
            .unwrap();
        let statut = r.status().as_u16();
        let texte = r.text().await.unwrap();
        (statut, serde_json::from_str(&texte).unwrap_or(json!(texte)))
    }

    async fn plug(&self, m: Method, chemin: &str, corps: Value) -> Value {
        let (statut, v) = self.appel_api(m, chemin, corps).await;
        assert!((200..300).contains(&statut), "{chemin} : {statut} {v}");
        v
    }

    /// Un plugin installé et allumé dans le projet : son empreinte.
    async fn plugin(&self, version: &str) -> String {
        let (statut, v) = self.examiner(paquet(version, "MIT")).await;
        assert_eq!(statut, 200, "{v}");
        let e = v["plugin"]["empreinte"].as_str().unwrap().to_string();
        let corps = json!({ "empreinte": e, "projet": self.project });
        self.plug(Method::POST, "/api/plugins/installer", corps)
            .await;
        e
    }

    async fn poser_plugin(&self) -> String {
        let route = format!(
            "/api/projects/{}/modeles/plugin/meteo%3Acarte/poser",
            self.project
        );
        let v = self
            .plug(Method::POST, &route, json!({ "canevas": "root" }))
            .await;
        v["elements"][0].as_str().unwrap().to_string()
    }

    async fn plugin_de_carte(&self, carte: &str) -> (String, Value) {
        let route = format!("/api/projects/{}/cartes/{carte}/adresse", self.project);
        let v = self.plug(Method::GET, &route, json!({})).await;
        let billet = v["adresse"].as_str().unwrap();
        let billet = billet.rsplit("/c/").next().unwrap().to_string();
        (billet, v["plugin"].clone())
    }
}

#[tokio::test]
async fn a_plugin_is_examined_then_installed_then_turned_on() {
    let e = env(two_agents()).await;
    let (statut, v) = e.examiner(paquet("1.0", "MIT")).await;
    assert_eq!(statut, 200);
    assert_eq!(
        (&v["deja"], &v["plugin"]["nom"]),
        (&json!(null), &json!("meteo"))
    );
    let liste = |v: Value| v["plugins"].as_array().unwrap().clone();
    assert!(liste(e.plug(Method::GET, "/api/plugins", json!({})).await).is_empty());
    let empreinte = v["plugin"]["empreinte"].as_str().unwrap().to_string();
    let oublier = format!("/api/plugins/attente/{empreinte}");
    e.plug(Method::DELETE, &oublier, json!({})).await;
    let corps = json!({ "empreinte": empreinte });
    let (statut, v) = e
        .appel_api(Method::POST, "/api/plugins/installer", corps.clone())
        .await;
    assert_eq!(statut, 400);
    assert!(v.as_str().unwrap().contains("n'attend plus"));

    // Le catalogue en a un du même nom, venu d'ailleurs : il ne suit pas celui-ci.
    let ligne = json!([{ "nom": "meteo", "titre": "M", "version": "9.0.0", "empreinte": "a".repeat(64),
        "adresse": "https://a.fr/m.zip", "description": "", "licence": "MIT", "poids": 1, "ouvre": [] }]);
    e.state.set_plugins_proposes(&ligne.to_string()).unwrap();
    e.examiner(paquet("1.0", "MIT")).await;
    let v = e.plug(Method::POST, "/api/plugins/installer", corps).await;
    assert_eq!((&v["partout"], &v["projets"]), (&json!(false), &json!([])));
    assert_eq!(v["suivi"], json!(false));
    assert!(v["le"].as_str().unwrap().contains('T'));
    let (_, v) = e.examiner(paquet("2.0", "MIT")).await;
    assert_eq!(v["deja"], "autre-version");

    // Allumé partout, puis éteint ici, puis comme partout.
    let ici = format!("/api/projects/{}/plugins", e.project);
    assert!(liste(e.plug(Method::GET, &ici, json!({})).await).is_empty());
    e.plug(
        Method::PUT,
        "/api/plugins/meteo/partout",
        json!({ "empreinte": empreinte }),
    )
    .await;
    let vu = liste(e.plug(Method::GET, "/api/plugins", json!({})).await);
    assert_eq!(
        (&vu[0]["partout"], &vu[0]["projets"]),
        (&json!(true), &json!([]))
    );
    let un = format!("{ici}/meteo");
    let etat = |v: Value| {
        (
            v["plugins"][0]["allume"].clone(),
            v["plugins"][0]["herite"].clone(),
        )
    };
    assert_eq!(
        etat(e.plug(Method::GET, &ici, json!({})).await),
        (json!(true), json!(true))
    );
    e.plug(Method::PUT, &un, json!({ "allume": false })).await;
    assert_eq!(
        etat(e.plug(Method::GET, &ici, json!({})).await),
        (json!(false), json!(false))
    );
    let vu = liste(e.plug(Method::GET, "/api/plugins", json!({})).await);
    assert_eq!(vu[0]["projets"], json!([]), "éteint ici");
    e.plug(Method::PUT, &un, json!({ "allume": true })).await;
    let vu = liste(e.plug(Method::GET, "/api/plugins", json!({})).await);
    assert_eq!(vu[0]["projets"][0]["id"], json!(e.project));
    e.plug(Method::DELETE, &un, json!({})).await;
    assert_eq!(
        etat(e.plug(Method::GET, &ici, json!({})).await),
        (json!(true), json!(true))
    );
    e.plug(
        Method::PUT,
        "/api/plugins/meteo/partout",
        json!({ "empreinte": null }),
    )
    .await;
    assert!(liste(e.plug(Method::GET, &ici, json!({})).await).is_empty());

    // Ses rôles, une seule fois.
    let base = format!("/api/plugins/meteo/{empreinte}");
    let roles = format!("{base}/roles");
    let v = e.plug(Method::POST, &roles, json!({})).await;
    assert_eq!(v["ajoutes"], json!(["Météorologue"]));
    assert_eq!(
        e.plug(Method::POST, &roles, json!({})).await["ajoutes"],
        json!([])
    );
    let reglages = e.state.store().settings().unwrap();
    assert_eq!(
        reglages
            .roles
            .iter()
            .filter(|r| r.name == "Météorologue")
            .count(),
        1
    );

    let r = http()
        .get(format!("http://{}{base}/icone?token={TOKEN}", e.host))
        .send()
        .await
        .unwrap();
    assert_eq!(r.headers()["content-type"], "image/png");
    assert_eq!(r.text().await.unwrap(), "png");

    e.plug(Method::DELETE, &base, json!({})).await;
    for (m, route) in [
        (Method::DELETE, base.clone()),
        (Method::POST, roles),
        (Method::GET, format!("{base}/icone")),
    ] {
        assert_eq!(e.appel_api(m, &route, json!({})).await.0, 404, "{route}");
    }
}

#[tokio::test]
async fn a_card_joins_the_files_of_its_plugin_while_it_is_on() {
    let e = env(two_agents()).await;
    e.plugin("1.0").await;
    let origine = e.origine_des_cartes().await;
    // L'agent aussi voit le modèle.
    let vus = e.ok("a1", "lister_modeles", json!({})).await;
    assert!(
        vus.contains("- meteo:carte (carte, d'un plugin, version 1)"),
        "{vus}"
    );
    let id = e.poser_plugin().await;
    let (billet, etat) = e.plugin_de_carte(&id).await;
    assert_eq!(etat, json!({ "nom": "meteo", "etat": "pret" }));

    let lire = |chemin: String| {
        let url = format!("http://{origine}{chemin}");
        async move { http().get(url).send().await.unwrap() }
    };
    let r = lire(format!("/c/{billet}")).await;
    let csp = r.headers()["content-security-policy"]
        .to_str()
        .unwrap()
        .to_string();
    assert!(
        csp.contains(&format!("connect-src http://{origine};")),
        "{csp}"
    );
    let page = r.text().await.unwrap();
    let base = page
        .split(r#""plugin":{"base":""#)
        .nth(1)
        .expect("la page dit où il est");
    let base = base.split('"').next().unwrap().to_string();
    assert!(base.starts_with("/p/") && base.ends_with('/'), "{base}");

    let r = lire(format!("{base}js/app.js")).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["access-control-allow-origin"], "*");
    let cache = r.headers()["cache-control"].to_str().unwrap();
    assert!(cache.contains("immutable"), "{cache}");
    assert!(
        r.headers()["content-type"]
            .to_str()
            .unwrap()
            .contains("javascript")
    );
    assert_eq!(r.text().await.unwrap(), JS);
    let autre = base.replacen(&base[base.len() - 65..base.len() - 1], &"a".repeat(64), 1);
    for non in [
        format!("{base}js"),
        format!("{base}absent.js"),
        format!("{base}..%2F..%2Fplugin.json"),
        format!("{autre}js/app.js"),
        "/p/inconnu/x/js/app.js".into(),
    ] {
        assert_eq!(lire(non.clone()).await.status(), 404, "{non}");
    }

    // Une autre carte n'a rien de lui.
    let simple = second_word(
        &e.ok("a1", "creer_carte", json!({ "titre": "S", "html": "<p>" }))
            .await,
    );
    let (b2, etat) = e.plugin_de_carte(&simple).await;
    assert_eq!(etat, json!(null));
    let page = lire(format!("/c/{b2}")).await;
    // Elle ne joint que les documents du projet, pas l'adresse des plugins.
    let regles = page.headers()["content-security-policy"].to_str().unwrap();
    let joint = regles.split("; ").find(|r| r.starts_with("connect-src "));
    let joint = joint.unwrap();
    assert!(
        joint.ends_with("/d/") && joint.split(' ').count() == 2,
        "{joint}"
    );

    // Éteint, puis retiré : plus rien, et la carte le dit.
    let route = format!("/api/projects/{}/plugins/meteo", e.project);
    e.plug(Method::PUT, &route, json!({ "allume": false }))
        .await;
    assert_eq!(e.plugin_de_carte(&id).await.1["etat"], "eteint");
    assert_eq!(lire(format!("{base}js/app.js")).await.status(), 404);
    assert!(
        !e.ok("a1", "lister_modeles", json!({}))
            .await
            .contains("meteo")
    );
    assert!(e.json(&id)["html"].as_str().is_some(), "la carte reste");

    // Ce modèle ne s'efface pas à part.
    e.plug(Method::PUT, &route, json!({ "allume": true })).await;
    let modele = format!("/api/projects/{}/modeles/plugin/meteo%3Acarte", e.project);
    let (statut, v) = e.appel_api(Method::DELETE, &modele, json!({})).await;
    assert_eq!(statut, 400);
    assert!(v.as_str().unwrap().contains("éteins-le"), "{v}");
}

#[tokio::test]
async fn a_project_leaves_with_its_plugin() {
    let e = env(two_agents()).await;
    e.plugin("1.0").await;
    let dedans = |octets: &[u8]| {
        let z = zip::ZipArchive::new(Cursor::new(octets)).unwrap();
        z.file_names()
            .any(|n| n.is_ok_and(|n| n.starts_with("plugins/meteo/")))
    };
    let sortir = async |q: &str| e.sortir_projet(q).await.bytes().await.unwrap().to_vec();
    assert!(!dedans(&sortir("?plugins=").await));
    let octets = sortir("").await;
    assert!(dedans(&octets));
    let (statut, v) = e.entrer_projet(octets).await;
    assert_eq!(statut, 200, "{v}");
    assert_eq!(v["plugins"][0]["etat"], "pret");
    let base = v["plugins"][0]["empreinte"].as_str().unwrap();
    e.plug(
        Method::DELETE,
        &format!("/api/plugins/meteo/{base}"),
        json!({}),
    )
    .await;

    // Une licence qui ne le permet pas.
    let (_, v) = e.examiner(paquet("3.0", "Proprietary")).await;
    let corps = json!({ "empreinte": v["plugin"]["empreinte"], "projet": e.project });
    e.plug(Method::POST, "/api/plugins/installer", corps).await;
    assert!(!dedans(&sortir("?plugins=meteo").await));
}

#[tokio::test]
async fn a_plugin_comes_from_an_address_or_a_folder() {
    let e = env(two_agents()).await;
    let app = axum::Router::new()
        .route(
            "/p.zip",
            axum::routing::get(|| async { paquet("1.0", "MIT") }),
        )
        .route(
            "/loin",
            axum::routing::get(|| async {
                axum::response::Redirect::to("http://exemple.invalid/p.zip")
            }),
        );
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hote = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await });
    let demander = |adresse: String| {
        let corps = json!({ "adresse": adresse });
        e.appel_api(Method::POST, "/api/plugins/adresse", corps)
    };
    let bonne = format!("http://{hote}/p.zip");
    let (statut, v) = demander(format!(" {bonne} ")).await;
    assert_eq!(
        (statut, &v["plugin"]["adresse"]),
        (200, &json!(bonne)),
        "{v}"
    );
    let (statut, v) = demander(format!("http://{hote}/absent")).await;
    assert!(statut == 400 && v.as_str().unwrap().contains("404"), "{v}");
    // On ne suit pas une redirection vers une adresse qui n'est pas https.
    let (statut, v) = demander(format!("http://{hote}/loin")).await;
    assert!(statut == 400 && v.as_str().unwrap().contains("303"), "{v}");
    // Personne au bout : dit, sans répéter l'adresse.
    let (statut, v) = demander("http://127.0.0.1:1/secret".into()).await;
    let dit = v.as_str().unwrap();
    assert!(statut == 400 && dit.starts_with("Téléchargement impossible : "));
    assert!(!dit.contains("secret"), "{dit}");
    for non in [
        "http://exemple.invalid/p.zip",
        "ftp://127.0.0.1/p",
        "p.zip",
        "",
    ] {
        let (statut, v) = demander(non.into()).await;
        assert!(
            statut == 400 && v.as_str().unwrap().contains("https://"),
            "{non} {v}"
        );
    }

    let d = tempfile::tempdir().unwrap();
    std::fs::write(
        d.path().join("plugin.json"),
        r#"{"name":"nu","version":"1"}"#,
    )
    .unwrap();
    let dossier =
        |c: Value| e.appel_api(Method::POST, "/api/plugins/dossier", json!({ "chemin": c }));
    let (statut, v) = dossier(json!(d.path())).await;
    assert_eq!((statut, &v["plugin"]["nom"]), (200, &json!("nu")), "{v}");
    let (statut, v) = dossier(json!("plugins/nu")).await;
    assert!(
        statut == 400 && v.as_str().unwrap().contains("complet"),
        "{v}"
    );
}

#[tokio::test]
async fn a_proposed_plugin_opens_a_file_once_it_is_here() {
    let e = env(two_agents()).await;
    let vus = |v: Value| v["proposes"].clone();
    let lister = async || e.plug(Method::GET, "/api/plugins", json!({})).await;
    let app = axum::Router::new().route(
        "/p.zip",
        axum::routing::get(|| async { paquet("1.0", "MIT") }),
    );
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hote = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await });
    let empreinte = {
        let (_, v) = e.examiner(paquet("1.0", "MIT")).await;
        v["plugin"]["empreinte"].as_str().unwrap().to_string()
    };
    let attente = format!("/api/plugins/attente/{empreinte}");
    e.plug(Method::DELETE, &attente, json!({})).await;
    let proposer = |empreinte: &str| {
        let un = json!([{ "nom": "meteo", "titre": "La météo", "version": "1.0",
            "empreinte": empreinte, "adresse": format!("http://{hote}/p.zip"),
            "description": "Le ciel.", "licence": "MIT", "poids": 7,
            "ouvre": [{ "motif": "**/*.csv", "modele": "lecteur", "parametre": "f" }] }]);
        e.state.set_plugins_proposes(&un.to_string()).unwrap();
    };
    let ici = format!("/api/projects/{}/plugins", e.project);
    let ouvrir = async |c: &str| {
        let route = format!("{ici}/ouvrir?chemin={c}");
        e.plug(Method::GET, &route, json!({})).await["avec"].clone()
    };
    let avec = |etat: &str| {
        json!([{ "plugin": "meteo", "titre": "Relevés", "modele": "lecteur",
            "parametre": "f", "etat": etat }])
    };
    let prendre = "/api/plugins/proposes/meteo";
    let installer = async |octets: Vec<u8>, projet: Value| {
        let (_, v) = e.examiner(octets).await;
        let corps = json!({ "empreinte": v["plugin"]["empreinte"], "projet": projet });
        e.plug(Method::POST, "/api/plugins/installer", corps).await;
    };

    e.state.set_plugins_proposes("[]").unwrap();
    assert_eq!(vus(lister().await), json!([]));
    assert_eq!(ouvrir("a.csv").await, json!([]));
    assert_eq!(
        e.appel_api(Method::POST, prendre, json!({})).await.0,
        404,
        "inconnu"
    );

    // Pas celui annoncé : refusé, et rien ne reste.
    proposer(&"a".repeat(64));
    let (statut, v) = e.appel_api(Method::POST, prendre, json!({})).await;
    assert_eq!(statut, 400);
    assert!(
        v.as_str().unwrap().contains("n'est pas le plugin annoncé"),
        "{v}"
    );
    let corps = json!({ "empreinte": empreinte });
    let (statut, _) = e
        .appel_api(Method::POST, "/api/plugins/installer", corps)
        .await;
    assert_eq!(statut, 400, "il n'attend pas");

    proposer(&empreinte);
    assert_eq!(
        vus(lister().await),
        json!([{ "nom": "meteo", "titre": "La météo", "version": "1.0",
            "empreinte": empreinte, "description": "Le ciel.", "licence": "MIT",
            "poids": 7, "installe": false, "enPlus": [] }])
    );
    assert_eq!(
        ouvrir("notes/a.csv").await,
        json!([{ "plugin": "meteo", "titre": "La météo", "modele": "lecteur",
            "parametre": "f", "etat": "a-telecharger", "poids": 7 }])
    );
    assert_eq!(ouvrir("a.txt").await, json!([]));
    let route = format!("{ici}/ouvrir?chemin=../a.csv");
    assert_eq!(e.appel_api(Method::GET, &route, json!({})).await.0, 400);

    let v = e.plug(Method::POST, prendre, json!({})).await;
    assert_eq!(v["plugin"]["empreinte"], json!(empreinte));
    let corps = json!({ "empreinte": empreinte });
    e.plug(Method::POST, "/api/plugins/installer", corps).await;
    assert_eq!(vus(lister().await)[0]["installe"], json!(true));
    assert_eq!(ouvrir("a.csv").await, avec("eteint"));
    // Une autre version, allumée : c'est elle qui sert, une seule fois.
    installer(paquet("0.9", "MIT"), json!(e.project)).await;
    assert_eq!(ouvrir("a.csv").await, avec("pret"));
    let etats = e.plug(Method::GET, &ici, json!({})).await;
    assert_eq!(etats["plugins"][0]["version"], json!("0.9"));
}

/// Un fichier que l'humain choisit pour une carte s'enregistre sans autre accord.
#[tokio::test]
async fn a_card_saves_the_file_its_human_chose() {
    let e = env(two_agents()).await;
    e.plugin("1.0").await;
    let mut c = e.join("Maître").await;
    let base = format!("/api/projects/{}", e.project);
    let poser = async |f: &str| {
        let corps = json!({ "canevas": "root", "parametres": { "f": f } });
        let route = format!("{base}/modeles/plugin/meteo%3Alecteur/poser");
        let v = e.plug(Method::POST, &route, corps).await;
        v["elements"][0].as_str().unwrap().to_string()
    };
    let ecrire = |id: &str, chemin: &str, texte: &str| {
        let requete = http()
            .post(e.fichiers_url(id, "ecrire"))
            .header("x-binome-token", TOKEN)
            .json(&json!({ "chemin": chemin, "texte": texte }))
            .send();
        tokio::spawn(async move { requete.await.unwrap().status().as_u16() })
    };
    let lu = |f: &str| std::fs::read_to_string(e.travail().join(f)).unwrap();
    let mut demande = async |ecriture: tokio::task::JoinHandle<u16>, quoi: &str| {
        let p = c.expect(quoi, is_permission).await;
        let non = json!({ "type": "permit", "requestId": p["requestId"], "optionId": "refuser" });
        c.send(non).await;
        assert_eq!(ecriture.await.unwrap(), 403, "{quoi}");
    };

    let id = poser("./a.csv").await;
    assert_eq!(e.json(&id)["fichiersConfies"], json!(["a.csv"]));
    assert_eq!(ecrire(&id, "a.csv", "un").await.unwrap(), 204);
    assert_eq!(lu("a.csv"), "un");

    // Un autre fichier donné par un agent : il faut l'accord.
    let regler = json!({ "id": id, "parametres": { "f": "b.csv" } });
    e.ok("a1", "modifier_carte", regler).await;
    demande(ecrire(&id, "b.csv", "x"), "choisi par un agent").await;
    // Le même, redonné par l'humain.
    let route = format!("{base}/cartes/{id}/modele");
    let choix = json!({ "parametres": { "f": "b.csv" } });
    e.plug(Method::POST, &route, choix).await;
    assert_eq!(e.json(&id)["fichiersConfies"], json!(["b.csv"]));
    assert_eq!(ecrire(&id, "b.csv", "deux").await.unwrap(), 204);

    // Son code n'est plus celui que l'humain a posé : l'accord ne vaut plus.
    let code = json!({ "id": id, "remplacements": [{ "avant": "relevés", "après": "autre" }] });
    e.ok("a1", "modifier_carte", code).await;
    demande(ecrire(&id, "b.csv", "x"), "code changé").await;
    assert_eq!(lu("b.csv"), "deux");

    // Un agent pose la carte lui-même.
    let pose = json!({ "modele": "meteo:lecteur", "parametres": { "f": "c.csv" } });
    let id = second_word(&e.ok("a1", "creer_carte", pose).await);
    assert_eq!(e.json(&id)["fichiersConfies"], Value::Null);
    demande(ecrire(&id, "c.csv", "x"), "posée par un agent").await;
}

/// Une release de plugins, sur ce PC.
struct Publication {
    base: String,
    fichiers: Arc<std::sync::Mutex<HashMap<String, Vec<u8>>>>,
}

impl Publication {
    async fn ouvrir(e: &Env) -> Self {
        let fichiers: Arc<std::sync::Mutex<HashMap<String, Vec<u8>>>> = Default::default();
        let table = fichiers.clone();
        let app = axum::Router::new().fallback(move |r: axum::extract::Request| {
            let corps = table.lock().unwrap().get(r.uri().path()).cloned();
            async move { corps.ok_or(axum::http::StatusCode::NOT_FOUND) }
        });
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await });
        let sources = Sources {
            npm: "http://127.0.0.1:1".into(),
            github: "http://127.0.0.1:1".into(),
            plugins: base.clone(),
        };
        e.state
            .suivre_mises_a_jour(Construction::default(), sources);
        Self { base, fichiers }
    }

    fn poser(&self, chemin: &str, octets: Vec<u8>) {
        let mut f = self.fichiers.lock().unwrap();
        f.insert(chemin.into(), octets);
    }

    /// Publie ce paquet ; rend son empreinte.
    async fn publier(&self, e: &Env, version: &str, octets: Vec<u8>) -> String {
        let (_, v) = e.examiner(octets.clone()).await;
        let empreinte = v["plugin"]["empreinte"].as_str().unwrap().to_string();
        let attente = format!("/api/plugins/attente/{empreinte}");
        e.plug(Method::DELETE, &attente, json!({})).await;
        self.poser(&format!("/meteo-{version}.zip"), octets);
        self.annoncer(version, &empreinte);
        empreinte
    }

    fn annoncer(&self, version: &str, empreinte: &str) {
        let ligne = |nom: &str, adresse: String| {
            json!({ "nom": nom, "titre": "La météo", "version": version, "empreinte": empreinte,
                "adresse": adresse, "description": "", "licence": "MIT", "poids": 7,
                "ouvre": [], "plusTard": true })
        };
        let l = json!([
            ligne("meteo", format!("{}/meteo-{version}.zip", self.base)),
            ligne("ailleurs", "https://a.fr/x.zip".into())
        ]);
        // Un catalogue bien rempli passe aussi.
        let texte = l.to_string() + &" ".repeat(4096);
        self.poser("/catalogue.json", texte.into_bytes());
    }
}

impl Env {
    /// La vérification d'un autre jour ; rend ce qui n'a pas marché.
    async fn un_jour_de_plus(&self) -> String {
        let store = self.state.store();
        let _ = std::fs::remove_file(store.root().join(".mises-a-jour.json"));
        let la = time::OffsetDateTime::now_utc();
        self.state.mises_a_jour_dues(la).await;
        let v = self.plug(Method::GET, "/api/mises-a-jour", json!({})).await;
        v["erreurs"].to_string()
    }

    /// Les versions installées, la dernière d'abord : toutes du catalogue.
    async fn versions_installees(&self) -> Vec<String> {
        let v = self.plug(Method::GET, "/api/plugins", json!({})).await;
        let l = v["plugins"].as_array().unwrap().clone();
        assert!(l.iter().all(|p| p["suivi"] == true));
        let version = |p: &Value| p["version"].as_str().unwrap().to_string();
        l.iter().map(version).collect()
    }

    fn version_ici(&self, projet: &str) -> String {
        let p = self.state.store().project(projet).unwrap();
        p.plugins[0].version.clone()
    }
}

#[tokio::test]
async fn a_published_plugin_follows_its_new_versions() {
    let e = env(two_agents()).await;
    let release = Publication::ouvrir(&e).await;
    let origine = e.origine_des_cartes().await;
    let proposes = async || {
        let v = e.plug(Method::GET, "/api/plugins", json!({})).await;
        v["proposes"].clone()
    };
    e.state.set_plugins_proposes("[]").unwrap();
    // Rien n'est encore publié : ce n'est pas une panne.
    assert!(!e.un_jour_de_plus().await.contains("plugins"));

    let mit = |v: &str, html: &str, m: Value| paquet_de(v, "MIT", html, m);
    let un = release
        .publier(&e, "1.0.0", mit("1.0.0", "<p>un</p>", json!({})))
        .await;
    assert!(!e.un_jour_de_plus().await.contains("plugins"));
    let l = proposes().await;
    assert_eq!(l.as_array().unwrap().len(), 1, "publié ailleurs : ignoré");
    assert!(e.versions_installees().await.is_empty(), "rien tout seul");

    let installer = async |empreinte: &str, projet: Value| {
        let corps = json!({ "empreinte": empreinte, "projet": projet });
        e.plug(Method::POST, "/api/plugins/installer", corps).await;
    };
    let prendre = "/api/plugins/proposes/meteo";
    e.plug(Method::POST, prendre, json!({})).await;
    installer(&un, json!(e.project)).await;
    let (carte, changee) = (e.poser_plugin().await, e.poser_plugin().await);
    let code = json!({ "id": changee, "remplacements": [{ "avant": "un", "après": "à moi" }] });
    e.ok("a1", "modifier_carte", code).await;
    let html = |id: &str| e.json(id)["html"].as_str().unwrap().to_string();
    // Une page déjà ouverte garde les fichiers de sa version.
    let (billet, _) = e.plugin_de_carte(&carte).await;
    let page = http().get(format!("http://{origine}/c/{billet}")).send();
    let page = page.await.unwrap().text().await.unwrap();
    let base = page.split(r#""plugin":{"base":""#).nth(1).unwrap();
    let base = base.split('"').next().unwrap().to_string();
    let fichier = format!("http://{origine}{base}js/app.js");

    // La suivante arrive seule ; la carte la prend quand elle se montre.
    let deux = mit("1.1.0", "<p>deux</p>", json!({}));
    release.publier(&e, "1.1.0", deux).await;
    assert!(!e.un_jour_de_plus().await.contains("météo"));
    assert_eq!(e.versions_installees().await, ["1.1.0", "1.0.0"]);
    assert_eq!(e.version_ici(&e.project), "1.1.0");
    assert_eq!(html(&carte), "<p>un</p>");
    assert_eq!(http().get(fichier).send().await.unwrap().status(), 200);
    e.plugin_de_carte(&carte).await;
    e.plugin_de_carte(&changee).await;
    assert_eq!(html(&carte), "<p>deux</p>");
    assert_eq!(html(&changee), "<p>à moi</p>", "elle est à lui");

    // Un paquet qui n'est pas celui annoncé : refusé, et dit.
    release.annoncer("1.2.0", &"a".repeat(64));
    let quoi = "Mise à jour de La météo : Téléchargement impossible";
    assert!(e.un_jour_de_plus().await.contains(quoi));
    release.poser("/meteo-1.2.0.zip", mit("1.2.0", "x", json!({})));
    assert!(e.un_jour_de_plus().await.contains("pas le plugin annoncé"));
    assert_eq!(e.version_ici(&e.project), "1.1.0");

    // Plus de droits : elle attend, même si on l'écarte.
    let reseau = json!({ "reseau": ["https://meteo.fr"] });
    let trois = mit("2.0.0", "<p>trois</p>", reseau);
    let empreinte = release.publier(&e, "2.0.0", trois).await;
    for _ in 0..2 {
        assert!(!e.un_jour_de_plus().await.contains("météo"));
        assert_eq!(e.version_ici(&e.project), "1.1.0");
        let en_plus = proposes().await[0]["enPlus"].to_string();
        assert!(en_plus.contains("meteo.fr"), "{en_plus}");
        let attente = format!("/api/plugins/attente/{empreinte}");
        e.plug(Method::DELETE, &attente, json!({})).await;
        // Elle ne se télécharge pas deux fois.
        release.fichiers.lock().unwrap().remove("/meteo-2.0.0.zip");
    }
    let cloche = e
        .plug(Method::GET, "/api/notifications", json!({}))
        .await
        .to_string();
    assert!(cloche.contains("La nouvelle version de La météo demande plus de droits."));
    let ou = r#""ou":{"id":"Plugins","t":"reglage"}"#;
    assert!(cloche.contains(ou), "{cloche}");

    // L'humain accepte : le projet la suit, sa carte attend un geste.
    installer(&empreinte, Value::Null).await;
    assert_eq!(e.version_ici(&e.project), "2.0.0");
    assert_eq!(e.versions_installees().await, ["2.0.0", "1.1.0"]);
    assert_eq!(proposes().await[0]["enPlus"], json!([]));
    e.plugin_de_carte(&carte).await;
    assert_eq!(html(&carte), "<p>deux</p>");
}

/// La mise à jour se reconnaît aussi quand l'humain la prend lui-même.
/// La page et la mise à jour seule prennent le même paquet au même moment : il
/// attend toujours l'accord que ses droits demandent.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_version_with_more_rights_never_slips_in() {
    let e = env(two_agents()).await;
    let release = Publication::ouvrir(&e).await;
    let verifier = "/api/mises-a-jour/verifier";
    let prendre = "/api/plugins/proposes/meteo";
    let un = release.publier(&e, "1.0.0", paquet("1.0.0", "MIT")).await;
    e.plug(Method::POST, verifier, json!({})).await;
    e.plug(Method::POST, prendre, json!({})).await;
    let corps = json!({ "empreinte": un, "projet": e.project });
    e.plug(Method::POST, "/api/plugins/installer", corps).await;
    let reseau = json!({ "reseau": ["https://meteo.fr"] });
    let neuf = paquet_de("1.0.1", "MIT", "x", reseau);
    let deux = release.publier(&e, "1.0.1", neuf).await;
    let attente = format!("/api/plugins/attente/{deux}");
    for _ in 0..60 {
        e.plug(Method::POST, verifier, json!({})).await;
        let pris = async || {
            for _ in 0..3 {
                let v = e.plug(Method::POST, prendre, json!({})).await;
                assert_eq!(v["deja"], "remplace");
            }
        };
        tokio::join!(pris(), pris(), pris());
        e.plug(Method::DELETE, &attente, json!({})).await;
    }
    assert_eq!(e.version_ici(&e.project), "1.0.0");
}

#[tokio::test]
async fn a_new_version_says_it_replaces_the_old_one() {
    let e = env(two_agents()).await;
    let release = Publication::ouvrir(&e).await;
    let verifier = async || {
        let route = "/api/mises-a-jour/verifier";
        e.plug(Method::POST, route, json!({})).await;
    };
    let un = release.publier(&e, "1.0.0", paquet("1.0.0", "MIT")).await;
    verifier().await;
    let prendre = "/api/plugins/proposes/meteo";
    let v = e.plug(Method::POST, prendre, json!({})).await;
    assert_eq!(v["deja"], json!(null));
    let corps = json!({ "empreinte": un, "projet": e.project });
    e.plug(Method::POST, "/api/plugins/installer", corps).await;
    let reseau = json!({ "reseau": ["https://meteo.fr"] });
    release
        .publier(&e, "1.0.1", paquet_de("1.0.1", "MIT", "x", reseau))
        .await;
    verifier().await;
    let v = e.plug(Method::POST, prendre, json!({})).await;
    assert_eq!(v["deja"], "remplace");

    // Et seule, après une vérification demandée.
    release.publier(&e, "1.0.2", paquet("1.0.2", "MIT")).await;
    verifier().await;
    for _ in 0..200 {
        if e.version_ici(&e.project) == "1.0.2" {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("la mise à jour n'est pas venue");
}

#[tokio::test]
async fn a_plugin_gives_its_tools_to_agents_in_their_container() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let mut c = e.join("Maître").await;
    let mcp = json!({ "mcpServers": {
        "radar": { "command": "./outils/radar", "args": ["${PLUGIN_ROOT}/d"] },
        "ciel": { "command": "uvx" },
        "loin": { "url": "https://a.fr/mcp" },
    } });
    let mut entrees = contenu("1.0.0", "MIT", "<p>ciel</p>", json!({}));
    entrees.push(("mcp.json".into(), mcp.to_string()));
    entrees.push(("outils/radar".into(), "#!/bin/sh".into()));
    let (_, v) = e.examiner(zipper(&entrees)).await;
    let fiche = &v["plugin"];
    assert_eq!(fiche["serveurs"], json!(["ciel", "radar"]));
    assert!(fiche["remarques"].to_string().contains("« loin »"), "{v}");
    let empreinte = fiche["empreinte"].as_str().unwrap();
    let corps = json!({ "empreinte": empreinte });
    e.plug(Method::POST, "/api/plugins/installer", corps).await;

    let mut session = async |texte: &str| {
        c.say(texte).await;
        c.expect("réponse", is_message("Assistant", "done")).await;
        let s = e.sessions().pop().unwrap()["mcpServers"].clone();
        let run = e.engine_calls_starting("podman run").pop().unwrap();
        (s.as_array().unwrap()[1..].to_vec(), run)
    };
    let noms = |l: &[Value]| -> Vec<String> {
        l.iter()
            .map(|s| s["name"].as_str().unwrap().into())
            .collect()
    };
    // Installé, mais éteint : rien.
    let (recus, run) = session("un").await;
    assert!(recus.is_empty() && !run.contains("/plugins/"), "{run}");

    let regler = format!("/api/projects/{}/plugins/meteo", e.project);
    e.plug(Method::PUT, &regler, json!({ "allume": true }))
        .await;
    let (recus, run) = session("deux").await;
    assert_eq!(noms(&recus), ["ciel", "radar"]);
    assert_eq!(recus[1]["command"], "sh");
    assert_eq!(
        recus[1]["args"].as_array().unwrap()[2..],
        [
            "/plugins/meteo",
            "/plugins/meteo/outils/radar",
            "/plugins/meteo/d"
        ]
    );
    let montage = format!(".plugins/meteo/{empreinte}/contenu:/plugins/meteo:ro");
    assert_eq!(run.matches(&montage).count(), 1, "{run}");

    // Un serveur de l'humain qui porte le même nom l'emporte ; un agent peut n'en vouloir aucun.
    let sien = json!({ "name": "Radar", "kind": "command", "command": "radar", "args": [], "env": [], "everyone": true });
    let regle = |mcp: Value| {
        let mut a1 = agent("a1", "Assistant");
        a1["mcp"] = mcp;
        json!({ "agents": [a1, agent("a2", "Critique")], "mcpServers": [sien.clone()] })
    };
    assert_eq!(e.put_project(regle(json!(null))).await.status(), 200);
    let (recus, _) = session("trois").await;
    assert_eq!(recus[1]["command"], "radar");
    assert_eq!(e.put_project(regle(json!(["radar"]))).await.status(), 200);
    let (recus, run) = session("quatre").await;
    assert_eq!(noms(&recus), ["Radar"]);
    assert!(!run.contains("/plugins/"), "{run}");
}

#[tokio::test]
async fn a_plugin_runs_nothing_on_the_human_s_computer() {
    let e = env(two_agents()).await;
    let mut entrees = contenu("1.0.0", "MIT", "<p>ciel</p>", json!({}));
    let mcp = json!({ "mcpServers": { "ciel": { "command": "uvx" } } });
    entrees.push(("mcp.json".into(), mcp.to_string()));
    let (_, v) = e.examiner(zipper(&entrees)).await;
    let corps = json!({ "empreinte": v["plugin"]["empreinte"], "projet": e.project });
    e.plug(Method::POST, "/api/plugins/installer", corps).await;
    let mut c = e.join("Maître").await;
    c.say("un").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert!(!e.sessions()[0]["mcpServers"].to_string().contains("ciel"));
}
