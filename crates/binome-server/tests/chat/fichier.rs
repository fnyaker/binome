//! La carte Fichier (docs/fichier.md) : ses routes, les pages HTML du projet
//! sur l'origine des cartes, et ce qu'un agent ouvre chez l'humain.

use std::io::Write as _;
use std::os::unix::fs::symlink;

use reqwest::{Method, Response};

use super::fichiers::json_de;
use super::*;

const HTML: &str = "<!doctype html><script src=\"js/a.js\"></script>";

impl Env {
    /// Une requête à la carte Fichier : ses paramètres, ses en-têtes, son corps.
    async fn carte_fichier(
        &self,
        methode: Method,
        op: &str,
        q: &[(&str, &str)],
        entetes: &[(&str, &str)],
        corps: Vec<u8>,
    ) -> Response {
        let url = format!(
            "http://{}/api/projects/{}/code/{op}",
            self.host, self.project
        );
        let mut r = http()
            .request(methode, url)
            .query(q)
            .header("x-binome-token", TOKEN)
            .body(corps);
        for (nom, v) in entetes {
            r = r.header(*nom, *v);
        }
        r.send().await.unwrap()
    }

    async fn octets(&self, q: &[(&str, &str)], entetes: &[(&str, &str)]) -> Response {
        self.carte_fichier(Method::GET, "octets", q, entetes, vec![])
            .await
    }

    async fn remplacer(&self, q: &[(&str, &str)], corps: impl Into<Vec<u8>>) -> (u16, String) {
        let r = self
            .carte_fichier(Method::PUT, "octets", q, &[], corps.into())
            .await;
        (r.status().as_u16(), r.text().await.unwrap())
    }

    /// L'adresse d'une page : statut et réponse.
    async fn page(&self, q: &[(&str, &str)]) -> (u16, String) {
        let r = self
            .carte_fichier(Method::GET, "page-html", q, &[], vec![])
            .await;
        (r.status().as_u16(), r.text().await.unwrap())
    }

    pub(super) async fn archiver(&self) {
        let r = self
            .put_project(json!({ "agents": two_agents(), "archived": true }))
            .await;
        assert!(r.status().is_success());
    }
}

fn entete<'a>(r: &'a Response, nom: &str) -> &'a str {
    r.headers().get(nom).map_or("", |v| v.to_str().unwrap())
}

#[tokio::test]
async fn the_card_reads_a_file_whole_or_by_ranges() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("doc/un rapport.pdf", b"%PDF-1.7 abc");
    let q = [("chemin", "doc/un rapport.pdf")];
    let i = e
        .code_get("infos?chemin=/projet/doc/un%20rapport.pdf")
        .await;
    assert_eq!(
        (&i["chemin"], &i["existe"], &i["vue"], &i["modele"]),
        (
            &json!("doc/un rapport.pdf"),
            &json!(true),
            &json!("pdf"),
            &json!(null)
        )
    );
    assert_eq!(
        (&i["taille"], &i["type"], &i["ecriture"]),
        (&json!(12), &json!("application/pdf"), &json!(true))
    );
    let etag = format!("\"{}\"", i["empreinte"].as_str().unwrap());

    let r = e.octets(&q, &[]).await;
    assert_eq!(r.status(), 200);
    for (nom, v) in [
        ("etag", etag.as_str()),
        ("content-type", "application/pdf"),
        ("content-length", "12"),
        ("accept-ranges", "bytes"),
        ("x-content-type-options", "nosniff"),
        ("content-disposition", ""),
    ] {
        assert_eq!(entete(&r, nom), v, "{nom}");
    }
    let politique = entete(&r, "content-security-policy");
    assert!(politique.starts_with("sandbox"), "{politique}");
    assert_eq!(r.bytes().await.unwrap().as_ref(), b"%PDF-1.7 abc");

    let r = e.octets(&q, &[("range", "bytes=5-7")]).await;
    assert_eq!(r.status(), 206);
    assert_eq!(entete(&r, "content-range"), "bytes 5-7/12");
    assert_eq!(r.text().await.unwrap(), "1.7");
    let r = e.octets(&q, &[("range", "bytes=12-")]).await;
    assert_eq!(r.status(), 416);
    assert_eq!(entete(&r, "content-range"), "bytes */12");
    let r = e.octets(&q, &[("if-none-match", &etag)]).await;
    assert_eq!(r.status(), 304);

    // Une balise <video> n'a pas d'en-tête : le jeton va dans l'adresse.
    let url = |reste: &str| {
        format!(
            "http://{}/api/projects/{}/code/octets?chemin=doc/un%20rapport.pdf{reste}",
            e.host, e.project
        )
    };
    let seul = async |reste: &str| http().get(url(reste)).send().await.unwrap();
    assert_eq!(seul("").await.status(), 401);
    assert_eq!(seul("&token=faux").await.status(), 401);
    let r = seul(&format!("&token={TOKEN}&telecharger=1")).await;
    assert_eq!(r.status(), 200);
    assert!(entete(&r, "content-disposition").starts_with("attachment"));
}

#[tokio::test]
async fn a_big_file_is_served_by_pieces() {
    let e = env(two_agents()).await;
    let mut gros = vec![b'a'; 6 * 1024 * 1024];
    gros.extend(b"la fin");
    e.ecrire_fichier("film.mp4", &gros);
    let q = [("chemin", "film.mp4")];
    let i = e.code_get("infos?chemin=film.mp4").await;
    assert_eq!(
        (&i["vue"], &i["taille"]),
        (&json!("video"), &json!(gros.len()))
    );
    let r = e.octets(&q, &[("range", "bytes=-6")]).await;
    assert_eq!(r.status(), 206);
    assert_eq!(r.text().await.unwrap(), "la fin");
    let r = e.octets(&q, &[]).await;
    assert!(r.bytes().await.unwrap() == gros, "entier");
}

#[tokio::test]
async fn nothing_leads_out_of_the_project() {
    let e = env(two_agents()).await;
    symlink("/etc", e.travail().join("etc")).unwrap();
    std::fs::create_dir_all(e.travail().join(".git")).unwrap();
    e.ecrire_fichier(".git/config", "secret");
    e.ecrire_fichier("dossier/x", "x");
    for (chemin, statut) in [
        ("etc/hostname", 403),
        (".git/config", 403),
        ("dossier/../.git/config", 400),
        ("../a", 400),
        ("/etc/hostname", 400),
        ("dossier", 400),
        ("absent.pdf", 404),
        ("", 400),
    ] {
        let q = [("chemin", chemin)];
        for op in ["octets", "classeur", "page-html"] {
            let r = e.carte_fichier(Method::GET, op, &q, &[], vec![]).await;
            assert_eq!(r.status(), statut, "{op} {chemin}");
        }
        if statut != 404 {
            let r = e.carte_fichier(Method::GET, "infos", &q, &[], vec![]).await;
            assert_eq!(r.status(), statut, "infos {chemin}");
            let (s, _) = e.remplacer(&q, "piraté").await;
            assert_eq!(s, statut, "PUT {chemin}");
        }
    }
    assert_eq!(
        std::fs::read_to_string(e.travail().join(".git/config")).unwrap(),
        "secret"
    );
    let i = e.code_get("infos?chemin=absent.pdf").await;
    assert_eq!((&i["existe"], &i["vue"]), (&json!(false), &json!("pdf")));
}

#[tokio::test]
async fn the_human_replaces_a_file_and_its_versions_stay() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("f.pdf", b"%PDF un");
    let base = e.code_get("infos?chemin=f.pdf").await["empreinte"].clone();
    let q = |base| [("chemin", "f.pdf"), ("base", base), ("nom", "Maître")];
    let (s, corps) = e.remplacer(&q(base.as_str().unwrap()), *b"%PDF deux").await;
    assert_eq!(s, 200, "{corps}");
    let neuve = json_de(&corps)["empreinte"].clone();
    assert_eq!(
        e.code_get("infos?chemin=f.pdf").await["empreinte"],
        neuve,
        "la base du prochain enregistrement"
    );
    let v = e.code_get("versions?chemin=f.pdf").await[0].clone();
    assert_eq!(v["titre"], "Modifie f.pdf");
    assert_eq!(v["auteur"]["nom"], "Maître");

    // Un autre l'a changé entre-temps : rien n'est écrasé.
    let (s, texte) = e.remplacer(&q(base.as_str().unwrap()), "perdu").await;
    assert_eq!(s, 409);
    assert!(texte.contains("a changé entre-temps"), "{texte}");
    let (s, _) = e.remplacer(&[("chemin", "f.pdf")], "perdu").await;
    assert_eq!(s, 409, "sans base : il n'existait pas");
    let (s, _) = e.remplacer(&[("chemin", "neuf/a.bin")], [0u8, 1]).await;
    assert_eq!(s, 200);
    assert_eq!(
        std::fs::read(e.travail().join("neuf/a.bin")).unwrap(),
        [0, 1]
    );

    // Les deux côtés de la version.
    let id = v["id"].to_string();
    for (cote, texte) in [("avant", "%PDF un"), ("apres", "%PDF deux")] {
        let r = e
            .octets(
                &[("chemin", "f.pdf"), ("version", &id), ("cote", cote)],
                &[],
            )
            .await;
        assert_eq!(r.text().await.unwrap(), texte);
    }
    let r = e
        .octets(&[("chemin", "f.pdf"), ("version", &id)], &[])
        .await;
    assert_eq!(r.text().await.unwrap(), "%PDF deux", "« apres » par défaut");
    let i = e
        .code_get(&format!("infos?chemin=f.pdf&version={id}&cote=avant"))
        .await;
    assert_eq!(
        (&i["empreinte"], &i["ecriture"]),
        (&base, &json!(false)),
        "une version ne s'écrit pas"
    );
    for (q, statut) in [
        ([("chemin", "f.pdf"), ("version", "999")], 404),
        ([("chemin", "autre"), ("version", id.as_str())], 404),
        ([("chemin", "f.pdf"), ("cote", "milieu")], 400),
    ] {
        assert_eq!(e.octets(&q, &[]).await.status(), statut, "{q:?}");
    }

    let recents = e.code_get("recents").await;
    let mut chemins: Vec<&str> = recents
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["chemin"].as_str().unwrap())
        .collect();
    assert!(recents[0]["quand"].as_str().unwrap().ends_with('Z'));
    chemins.sort_unstable();
    assert_eq!(chemins, ["f.pdf", "neuf/a.bin"]);
}

#[tokio::test]
async fn a_version_without_its_content_says_so() {
    let e = env(two_agents()).await;
    let gros = vec![0u8; 5 * 1024 * 1024 + 1];
    let (s, corps) = e.remplacer(&[("chemin", "gros.bin")], gros.clone()).await;
    assert_eq!(s, 200, "{corps}");
    let id = e.code_get("versions?chemin=gros.bin").await[0]["id"].to_string();
    let r = e
        .octets(&[("chemin", "gros.bin"), ("version", &id)], &[])
        .await;
    assert_eq!(r.status(), 410);
    let texte = r.text().await.unwrap();
    assert!(texte.contains("n'a pas été gardé"), "{texte}");
    // 50 Mio passent, un octet de plus non.
    let plein = vec![0u8; 50 * 1024 * 1024];
    let (s, corps) = e.remplacer(&[("chemin", "plein.bin")], plein.clone()).await;
    assert_eq!(s, 200, "{corps}");
    let trop = [plein, vec![0]].concat();
    let (s, texte) = e.remplacer(&[("chemin", "trop.bin")], trop).await;
    assert_eq!(s, 413, "{texte}");
    assert!(!e.travail().join("trop.bin").exists());
}

#[tokio::test]
async fn an_archived_project_or_a_read_only_folder_keeps_its_files() {
    let docs = tempfile::tempdir().unwrap();
    std::fs::write(docs.path().join("a.md"), "a").unwrap();
    let e = env(two_agents()).await;
    let r = e
        .put_project(json!({
            "agents": two_agents(),
            "extraFolders": [{ "path": docs.path(), "name": "Docs", "write": false }]
        }))
        .await;
    assert!(r.status().is_success());
    let i = e.code_get("infos?chemin=/dossiers/Docs/a.md").await;
    assert_eq!(
        (&i["existe"], &i["ecriture"]),
        (&json!(true), &json!(false))
    );
    let base = i["empreinte"].as_str().unwrap();
    let q = [("chemin", "/dossiers/Docs/a.md"), ("base", base)];
    assert_eq!(e.remplacer(&q, "b").await.0, 403);
    assert_eq!(
        std::fs::read_to_string(docs.path().join("a.md")).unwrap(),
        "a"
    );

    e.archiver().await;
    let (s, texte) = e.remplacer(&[("chemin", "neuf")], "x").await;
    assert_eq!(s, 403);
    assert!(texte.contains("archivé"), "{texte}");
    let refus = e
        .fails("a1", "montrer_fichier", json!({ "chemin": "neuf" }))
        .await;
    assert!(refus.contains("archivé"), "{refus}");
}

#[tokio::test]
async fn the_card_reads_a_workbook() {
    let e = env(two_agents()).await;
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (nom, texte) in [
        ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
        (
            "content.xml",
            r#"<table:table table:name="Un"><table:table-row><table:table-cell><text:p>a</text:p></table:table-cell></table:table-row></table:table><table:table table:name="Été"><table:table-row><table:table-cell office:value="2.50"/></table:table-row></table:table>"#,
        ),
    ] {
        z.start_file(nom, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(texte.as_bytes()).unwrap();
    }
    e.ecrire_fichier("c.ods", z.finish().unwrap().into_inner());
    assert_eq!(
        e.code_get("classeur?chemin=c.ods&feuille=%C3%89t%C3%A9")
            .await,
        json!({ "feuilles": ["Un", "Été"], "feuille": "Été", "lignes": [["2.5"]], "tronque": false })
    );
    assert_eq!(e.code_get("classeur?chemin=c.ods").await["feuille"], "Un");
    e.ecrire_fichier("faux.xlsx", "non");
    let (s, texte) = e.code_api("GET", "classeur?chemin=faux.xlsx", None).await;
    assert_eq!(s, 400);
    assert!(texte.starts_with("Classeur illisible"), "{texte}");
}

#[tokio::test]
async fn a_page_of_the_project_lives_alone_with_its_folder() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("site/index.html", HTML);
    e.ecrire_fichier("site/js/a.js", "1");
    e.ecrire_fichier("site/film.mp4", "0123456789");
    e.ecrire_fichier("secret.txt", "secret");
    e.ecrire_fichier("site/.git/config", "secret");
    symlink("../secret.txt", e.travail().join("site/lien.txt")).unwrap();
    symlink("/etc", e.travail().join("site/etc")).unwrap();
    let (s, texte) = e.page(&[("chemin", "site/index.html")]).await;
    assert_eq!(s, 503, "{texte}");
    let origine = e.origine_des_cartes().await;
    let (s, corps) = e.page(&[("chemin", "site/index.html")]).await;
    assert_eq!(s, 200, "{corps}");
    let adresse = json_de(&corps)["adresse"].as_str().unwrap().to_string();
    // L'autre nom de la machine, comme une carte.
    let port = origine.rsplit(':').next().unwrap();
    let debut = format!("http://localhost:{port}/h/");
    assert!(adresse.starts_with(&debut), "{adresse}");
    let billet = adresse[debut.len()..].strip_suffix("/index.html").unwrap();

    let base = format!("http://{origine}/h/{billet}");
    let lire = async |reste: &str| http().get(format!("{base}/{reste}")).send().await.unwrap();
    let r = lire("index.html").await;
    assert_eq!(r.status(), 200);
    let politique = entete(&r, "content-security-policy").to_string();
    assert!(politique.starts_with("sandbox allow-scripts allow-forms; default-src 'none'"));
    assert!(
        politique.contains(&format!("connect-src {base}/;")),
        "{politique}"
    );
    assert_eq!(entete(&r, "x-content-type-options"), "nosniff");
    assert_eq!(entete(&r, "connection-allowlist"), "(response-origin)");
    assert!(entete(&r, "content-type").starts_with("text/html"));
    assert_eq!(r.text().await.unwrap(), HTML);
    let r = lire("js/a.js").await;
    assert_eq!(entete(&r, "access-control-allow-origin"), "*");
    assert!(entete(&r, "content-type").contains("javascript"));
    assert_eq!(r.text().await.unwrap(), "1");
    let r = http()
        .get(format!("{base}/film.mp4"))
        .header("range", "bytes=2-3")
        .send()
        .await
        .unwrap();
    assert_eq!(
        (r.status().as_u16(), r.text().await.unwrap()),
        (206, "23".into())
    );

    // Ni plus haut, ni par un lien, ni `.git`, ni l'API, ni sans billet.
    for reste in [
        "%2e%2e%2fsecret.txt",
        "js/%2e%2e/%2e%2e/secret.txt",
        "%2fetc%2fhostname",
        "%2fprojet%2fsecret.txt",
        "lien.txt",
        "etc/hostname",
        ".git/config",
        "absent.js",
        "js",
        "",
    ] {
        assert_eq!(lire(reste).await.status(), 404, "{reste}");
    }
    for chemin in [
        "h/faux/index.html".to_string(),
        format!(
            "api/projects/{}/code/octets?chemin=secret.txt&token={TOKEN}",
            e.project
        ),
    ] {
        let r = http()
            .get(format!("http://{origine}/{chemin}"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 404, "{chemin}");
    }
    // Le billet n'ouvre rien sur l'interface.
    let r = http()
        .get(format!("http://{}/h/{billet}/index.html", e.host))
        .send()
        .await
        .unwrap();
    assert_ne!(r.text().await.unwrap(), HTML);

    let (s, texte) = e.page(&[("chemin", "secret.txt")]).await;
    assert_eq!(
        (s, texte.as_str()),
        (400, "« secret.txt » n'est pas une page HTML.")
    );
}

#[tokio::test]
async fn an_agent_shows_a_file_in_its_card() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("doc/r.pdf", "%PDF");
    let montrer = |args: Value| e.ok("a1", "montrer_fichier", args);
    let texte = montrer(json!({ "chemin": "doc/r.pdf" })).await;
    assert!(
        texte.starts_with(
            "L'humain n'a pas ce projet ouvert : « doc/r.pdf » l'attend dans une nouvelle carte"
        ),
        "{texte}"
    );
    let mut c = e.join("Maître").await;
    let texte = montrer(json!({ "chemin": "/projet/doc/r.pdf", "page": 3 })).await;
    assert!(
        texte.starts_with("« doc/r.pdf » est ouvert chez l'humain, dans sa carte ("),
        "{texte}"
    );
    let msg = c
        .expect("montrerFichier", |v| v["type"] == "montrerFichier")
        .await;
    let carte = msg["carte"].as_str().unwrap().to_string();
    assert!(texte.contains(&carte));
    assert_eq!(
        msg,
        json!({ "type": "montrerFichier", "carte": carte, "chemin": "doc/r.pdf", "page": 3 })
    );
    let el = e.json(&carte);
    assert_eq!(el["text"], "r.pdf");
    assert_eq!(el["createur"], "a1");
    assert_eq!(el["modele"]["id"], "fichier");
    assert_eq!(el["parametres"], json!({ "chemin": "doc/r.pdf" }));
    assert_eq!(e.journal_tail().summary, "fichier montré");

    // Un autre fichier : une autre carte, qui ne recouvre pas la première.
    e.ecrire_fichier("b.mp4", "b");
    montrer(json!({ "chemin": "b.mp4", "instant": 1.5 })).await;
    let msg = c
        .expect("montrerFichier", |v| v["type"] == "montrerFichier")
        .await;
    assert_ne!(msg["carte"], carte);
    assert_eq!(msg["instant"], 1.5);
    let autre = e.json(msg["carte"].as_str().unwrap());
    assert_ne!((&autre["x"], &autre["y"]), (&el["x"], &el["y"]));
    montrer(json!({ "chemin": "b.mp4", "instant": 0 })).await;
    let msg = c
        .expect("montrerFichier", |v| v["type"] == "montrerFichier")
        .await;
    assert_eq!(msg["instant"], 0.0, "le tout début");
}

#[tokio::test]
async fn an_agent_only_shows_what_it_sees() {
    let docs = tempfile::tempdir().unwrap();
    std::fs::write(docs.path().join("plan.md"), "plan").unwrap();
    let e = env(two_agents()).await;
    let mut agents = two_agents();
    agents[1]["folders"] = json!([]);
    let r = e
        .put_project(json!({
            "agents": agents,
            "extraFolders": [{ "path": docs.path(), "name": "Docs", "write": false }]
        }))
        .await;
    assert!(r.status().is_success());
    symlink("/etc", e.travail().join("etc")).unwrap();
    e.ecrire_fichier(".git/config", "secret");
    let plan = json!({ "chemin": "/dossiers/Docs/plan.md" });
    e.ok("a1", "montrer_fichier", plan.clone()).await;
    let avant = e.ok("a1", "lire_canevas", json!({})).await;
    let refus = e.fails("a2", "montrer_fichier", plan).await;
    assert!(refus.contains("« Docs »"), "{refus}");
    for (args, attendu) in [
        (json!({ "chemin": "etc/hostname" }), "mène hors"),
        (json!({ "chemin": ".git/config" }), ".git"),
        (json!({ "chemin": "../x" }), "« .. »"),
        (json!({ "chemin": "absent.md" }), "introuvable"),
        (json!({}), "chemin"),
        (json!({ "chemin": "a", "page": 0 }), "« page »"),
        (json!({ "chemin": "a", "ligne": 0 }), "« ligne »"),
        (json!({ "chemin": "a", "instant": -1 }), "« instant »"),
    ] {
        let refus = e.fails("a1", "montrer_fichier", args.clone()).await;
        assert!(refus.contains(attendu), "{args} : {refus}");
    }
    assert_eq!(
        e.ok("a1", "lire_canevas", json!({})).await,
        avant,
        "un refus ne pose rien"
    );
}

#[tokio::test]
async fn a_file_card_hears_about_its_file() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    e.ok(
        "a1",
        "creer_carte",
        json!({ "modele": "fichier", "parametres": { "chemin": "a.pdf" } }),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    e.ecrire_fichier("a.pdf", "%PDF");
    let msg = c
        .expect("le fichier apparaît", |v| v["type"] == "code")
        .await;
    assert_eq!(msg["fichiers"], json!(["a.pdf"]));
}

// --- Annoter --------------------------------------------------------------------

/// Une annotation de l'humain, à cet endroit d'un fichier.
fn annotation(chemin: &str, ou: Value, texte: &str, extrait: &str) -> Value {
    json!({
        "chemin": chemin, "auteur": "Maître", "quand": "2026-12-25T14:32:00Z", "texte": texte,
        "ou": ou, "extrait": extrait, "etat": "ouverte", "reponses": []
    })
}

impl Env {
    /// Une carte Fichier de l'humain, avec ces clés d'état.
    fn carte_annotee(&self, chemin: &str, etat: &[(&str, Value)]) -> String {
        let modele = binome_core::modeles::livres();
        let modele = modele.iter().find(|m| m.id == "fichier").unwrap();
        let livre = (binome_core::modeles::Niveau::Livre, modele.clone());
        let regle = json!({ "chemin": chemin });
        let copie = binome_core::modeles::composer(&livre, regle.as_object().unwrap()).unwrap();
        let room = self.state.room(&self.project).unwrap();
        room.edit(&binome_core::Actor::system(), "annote", |doc| {
            let ici = (0.0, 0.0, 640.0, 520.0);
            let id = binome_core::modeles::creer_carte(doc, "root", ici, chemin, &copie, None)?;
            for (cle, v) in etat {
                binome_core::cartes::ecrire_etat(doc, &id, cle, Some(v))?;
            }
            Ok(id)
        })
        .unwrap()
    }

    fn etat_de(&self, carte: &str, cle: &str) -> Value {
        self.doc(|d| binome_core::cartes::lire(d, carte).unwrap().etat[cle].clone())
    }
}

#[tokio::test]
async fn an_agent_reads_the_notes_and_answers_them() {
    let e = env(two_agents()).await;
    assert_eq!(
        e.ok("a1", "annotations", json!({})).await,
        "Aucune annotation ouverte."
    );
    let zone = json!({ "page": 3, "zone": [0.1, 0.255, 0.5, 0.04] });
    let mut finie = annotation("b.mp4", json!({ "instant": 84.5 }), "Couper ici", "");
    finie["etat"] = json!("resolue");
    let carte = e.carte_annotee(
        "doc/r.pdf",
        &[
            (
                "annotation:n1",
                annotation("doc/r.pdf", zone, "Quel total ?", "Total\n12 €"),
            ),
            ("annotation:n2", finie),
            ("annotation:n3", json!("abîmée")),
            ("page", json!(3)),
        ],
    );
    let attendu = "- n1, doc/r.pdf, page 3, zone x 10 %, y 26 %, largeur 50 %, hauteur 4 %, par Maître (2026-12-25T14:32:00Z), ouverte\n  Quel total ?\n  Extrait :\n  > Total\n  > 12 €";
    assert_eq!(e.ok("a1", "annotations", json!({})).await, attendu);
    let toutes = e.ok("a1", "annotations", json!({ "toutes": true })).await;
    assert_eq!(
        toutes,
        format!(
            "{attendu}\n- n2, b.mp4, à 1:24, par Maître (2026-12-25T14:32:00Z), résolue\n  Couper ici"
        )
    );
    let un = json!({ "chemin": "/projet/b.mp4", "toutes": true });
    assert!(e.ok("a1", "annotations", un).await.starts_with("- n2"));
    assert_eq!(
        e.ok("a1", "annotations", json!({ "chemin": "b.mp4" }))
            .await,
        "Aucune annotation ouverte sur « b.mp4 »."
    );

    // Répondre, puis résoudre.
    let texte = e
        .ok(
            "a1",
            "repondre_annotation",
            json!({ "id": "n1", "message": "  12 € hors taxe  " }),
        )
        .await;
    assert_eq!(texte, "Réponse ajoutée à l'annotation n1 de doc/r.pdf.");
    let v = e.etat_de(&carte, "annotation:n1");
    assert_eq!(v["etat"], "ouverte");
    assert_eq!(v["texte"], "Quel total ?", "le reste ne bouge pas");
    assert_eq!(v["ou"]["page"], 3);
    let r = &v["reponses"][0];
    assert_eq!(
        (&r["auteur"], &r["texte"]),
        (&json!("Assistant"), &json!("12 € hors taxe"))
    );
    assert!(r["quand"].as_str().unwrap().starts_with("20"));
    assert_eq!(e.journal_tail().summary, "réponse à une annotation");
    let texte = e
        .ok(
            "a2",
            "repondre_annotation",
            json!({ "id": "annotation:n1", "resoudre": true }),
        )
        .await;
    assert_eq!(texte, "L'annotation n1 de doc/r.pdf est résolue.");
    let v = e.etat_de(&carte, "annotation:n1");
    assert_eq!(
        (&v["etat"], v["reponses"].as_array().unwrap().len()),
        (&json!("resolue"), 1)
    );
    let toutes = e.ok("a1", "annotations", json!({ "toutes": true })).await;
    assert!(
        toutes.contains("\n  Réponses :\n  - Assistant ("),
        "{toutes}"
    );
    assert!(toutes.contains(") : 12 € hors taxe\n"), "{toutes}");

    // `resoudre: false` rouvre.
    e.ok(
        "a1",
        "repondre_annotation",
        json!({ "id": "n1", "message": "à revoir", "resoudre": false }),
    )
    .await;
    let v = e.etat_de(&carte, "annotation:n1");
    assert_eq!(
        (&v["etat"], v["reponses"].as_array().unwrap().len()),
        (&json!("ouverte"), 2)
    );

    for (args, attendu) in [
        (json!({ "message": "x" }), "« id »"),
        (json!({ "id": "n1" }), "« message » ou « resoudre »"),
        (json!({ "id": "n1", "message": "  " }), "vide"),
        (json!({ "id": "n1", "message": "é".repeat(4001) }), "4000"),
        (json!({ "id": "n1", "resoudre": "oui" }), "« resoudre »"),
        (json!({ "id": "n3", "resoudre": true }), "« n3 »"),
        (json!({ "id": "zz", "resoudre": true }), "« zz »"),
    ] {
        let refus = e.fails("a1", "repondre_annotation", args.clone()).await;
        assert!(refus.contains(attendu), "{args} : {refus}");
    }
    e.ok(
        "a1",
        "repondre_annotation",
        json!({ "id": "n1", "message": "é".repeat(4000) }),
    )
    .await;
    assert!(
        e.fails("a1", "annotations", json!({ "toutes": 1 }))
            .await
            .contains("« toutes »")
    );
    e.fails("a1", "annotations", json!({ "chemin": "../x" }))
        .await;

    e.archiver().await;
    let refus = e
        .fails(
            "a1",
            "repondre_annotation",
            json!({ "id": "n1", "resoudre": true }),
        )
        .await;
    assert!(refus.contains("archivé"), "{refus}");
}

#[tokio::test]
async fn an_agent_only_sees_the_notes_of_its_files() {
    let docs = tempfile::tempdir().unwrap();
    let e = env(two_agents()).await;
    let mut agents = two_agents();
    agents[1]["folders"] = json!([]);
    let r = e
        .put_project(json!({
            "agents": agents,
            "extraFolders": [{ "path": docs.path(), "name": "Docs", "write": false }]
        }))
        .await;
    assert!(r.status().is_success());
    let plan = "/dossiers/Docs/plan.md";
    let note = annotation(plan, json!({ "lignes": [2, 4] }), "Secret", "texte secret");
    let carte = e.carte_annotee(plan, &[("annotation:s", note.clone())]);
    let vue = e.ok("a1", "annotations", json!({})).await;
    assert!(
        vue.contains("lignes 2 à 4") && vue.contains("Secret"),
        "{vue}"
    );
    assert_eq!(
        e.ok("a2", "annotations", json!({ "toutes": true })).await,
        "Aucune annotation."
    );
    let refus = e
        .fails("a2", "annotations", json!({ "chemin": plan }))
        .await;
    assert!(refus.contains("« Docs »"), "{refus}");
    let refus = e
        .fails(
            "a2",
            "repondre_annotation",
            json!({ "id": "s", "resoudre": true }),
        )
        .await;
    assert_eq!(
        refus,
        e.fails(
            "a2",
            "repondre_annotation",
            json!({ "id": "s", "resoudre": true })
        )
        .await
    );
    assert!(refus.starts_with("Annotation introuvable"), "{refus}");
    assert_eq!(e.etat_de(&carte, "annotation:s"), note);
}

#[tokio::test]
async fn a_copied_card_keeps_one_conversation() {
    let e = env(two_agents()).await;
    let note = annotation("a.md", json!({ "lignes": [7, 7] }), "Ici", "");
    let etat = [("annotation:n", note.clone())];
    let cartes = [
        e.carte_annotee("a.md", &etat),
        e.carte_annotee("a.md", &etat),
    ];
    // Une carte ordinaire peut nommer ses clés comme elle veut.
    let autre = e.carte_fichiers("Libre", json!({})).await;
    let vue = e.ok("a1", "annotations", json!({})).await;
    assert_eq!(vue.matches("- n, a.md, ligne 7").count(), 1, "{vue}");
    e.state
        .room(&e.project)
        .unwrap()
        .edit(&binome_core::Actor::system(), "état", |doc| {
            binome_core::cartes::ecrire_etat(doc, &autre, "annotation:x", Some(&note))
        })
        .unwrap();
    assert_eq!(e.ok("a1", "annotations", json!({})).await, vue);
    e.ok(
        "a1",
        "repondre_annotation",
        json!({ "id": "n", "message": "Fait", "resoudre": true }),
    )
    .await;
    for c in &cartes {
        let v = e.etat_de(c, "annotation:n");
        assert_eq!(
            (&v["etat"], &v["reponses"][0]["texte"]),
            (&json!("resolue"), &json!("Fait"))
        );
    }
}

#[tokio::test]
async fn too_many_notes_are_cut_and_said() {
    let e = env(two_agents()).await;
    let cles: Vec<String> = (10..61).map(|i| format!("annotation:n{i}")).collect();
    let note = || annotation("a.md", json!({}), "Ici", "");
    let etat: Vec<(&str, Value)> = cles.iter().map(|c| (c.as_str(), note())).collect();
    let carte = e.carte_annotee("a.md", &etat);
    let vue = e.ok("a1", "annotations", json!({})).await;
    assert_eq!(vue.matches("- n").count(), 50);
    assert!(vue.contains("- n59,") && !vue.contains("- n60,"), "{vue}");
    assert!(vue.contains("\n(1 de plus : "), "{vue}");
    let resoudre = json!({ "id": "n10", "resoudre": true });
    e.ok("a1", "repondre_annotation", resoudre).await;
    assert_eq!(e.etat_de(&carte, "annotation:n10")["reponses"], json!([]));
    let vue = e.ok("a1", "annotations", json!({})).await;
    assert_eq!(vue.matches("- n").count(), 50);
    assert!(!vue.contains("de plus"), "{vue}");
}
