//! Les plugins par l'API (docs/plugins.md) : examiner, installer, allumer, la
//! page de la carte et ses fichiers, l'export et l'import.

use std::io::{Cursor, Write};

use reqwest::Method;
use zip::write::SimpleFileOptions;

use super::*;

const PART: &str = "io.github.fnyaker.binome";
const JS: &str = "export const dire = () => 1;";

fn paquet(version: &str, licence: &str) -> Vec<u8> {
    let p = |c: &str| format!("{PART}/{c}");
    let entrees = [
        (
            "plugin.json".to_string(),
            json!({ "name": "meteo", "version": version, "license": licence,
                "extensions": { PART: { "format": 1, "ouvre": [
                    { "motif": "**/*.csv", "modele": "lecteur", "parametre": "f" }] } } })
            .to_string(),
        ),
        (
            p("modeles/carte/modele.json"),
            json!({ "id": "carte", "nom": "Météo", "version": 1 }).to_string(),
        ),
        (p("modeles/carte/carte.html"), "<p>ciel</p>".into()),
        (
            p("modeles/lecteur/modele.json"),
            json!({ "id": "lecteur", "nom": "Relevés", "version": 1, "parametres": [
                { "nom": "f", "libelle": "F", "sorte": "fichier" }] })
            .to_string(),
        ),
        (
            p("roles/meteo.json"),
            json!({ "name": "Météorologue", "prompt": "Regarde." }).to_string(),
        ),
        (p("fichiers/js/app.js"), JS.into()),
        ("assets/icon.png".into(), "png".into()),
    ];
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

    e.examiner(paquet("1.0", "MIT")).await;
    let v = e.plug(Method::POST, "/api/plugins/installer", corps).await;
    assert_eq!((&v["partout"], &v["projets"]), (&json!(false), &json!([])));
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
    let origine = e.cartes_origine().await;
    // L'agent aussi voit le modèle.
    let vus = e.ok("a1", "lister_modeles", json!({})).await;
    assert!(
        vus.contains("- meteo:carte (carte, d'un plugin, version 1)"),
        "{vus}"
    );
    // L'origine des cartes démarre à part.
    let route = format!("/api/projects/{}/cartes/x/adresse", e.project);
    for _ in 0..100 {
        if e.appel_api(Method::GET, &route, json!({})).await.0 != 503 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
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
            "poids": 7, "installe": false }])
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
