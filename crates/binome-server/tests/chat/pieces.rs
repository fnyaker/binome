//! Les documents que les cartes s'échangent (`docs/back-end.md` § 5), par
//! l'API, par l'origine des cartes et par les outils des agents.

use reqwest::Method;

use super::*;

/// sha-256 de « bonjour ».
const BONJOUR: &str = "2cb4b1431b84ec15d35ed83bb927e27e8967d75f4bcd9cc4b25c8d879ae23e18";

impl Env {
    async fn carte_nue(&self) -> String {
        self.carte_fichiers("Relevé", json!({})).await
    }

    fn documents_url(&self, carte: &str, reste: &str) -> String {
        format!(
            "http://{}/api/projects/{}/cartes/{carte}/documents/{reste}",
            self.host, self.project
        )
    }

    async fn deposer_document(
        &self,
        carte: &str,
        q: &[(&str, &str)],
        corps: impl Into<reqwest::Body>,
    ) -> (u16, String) {
        let r = http()
            .post(self.documents_url(carte, "deposer"))
            .query(q)
            .header("x-binome-token", TOKEN)
            .body(corps)
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    async fn url_document(&self, carte: &str, q: &[(&str, &str)]) -> (u16, String) {
        let r = http()
            .get(self.documents_url(carte, "url"))
            .query(q)
            .header("x-binome-token", TOKEN)
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    fn piece(&self, document: &str) -> PathBuf {
        self.data
            .path()
            .join(&self.project)
            .join("pieces")
            .join(document)
    }

    fn vieillir(&self, document: &str, heures: u64) {
        let chemin = self.piece(document);
        let f = std::fs::File::options().write(true).open(chemin).unwrap();
        let age = std::time::Duration::from_secs(heures * 3600);
        f.set_modified(std::time::SystemTime::now() - age).unwrap();
    }
}

#[tokio::test]
async fn a_card_deposits_a_document_and_shows_it_by_an_address() {
    let e = env(two_agents()).await;
    let origine = e.origine_des_cartes().await;
    let carte = e.carte_nue().await;
    let q = [("nom", "dossier/mes notes.txt"), ("type", "text/plain")];
    let (statut, r) = e.deposer_document(&carte, &q, "bonjour").await;
    assert_eq!(statut, 200, "{r}");
    let r: Value = serde_json::from_str(&r).unwrap();
    assert_eq!(
        r,
        json!({ "document": BONJOUR, "nom": "mes notes.txt", "type": "text/plain", "taille": 7 })
    );
    let q = [
        ("document", BONJOUR),
        ("nom", "mes notes.txt"),
        ("type", "text/plain"),
    ];
    let (statut, u) = e.url_document(&carte, &q).await;
    assert_eq!(statut, 200, "{u}");
    let u: Value = serde_json::from_str(&u).unwrap();
    let u = u["url"].as_str().unwrap().to_string();
    assert!(u.starts_with("/d/"), "{u}");
    assert!(
        u.ends_with(&format!("/{BONJOUR}/mes%20notes.txt?type=text%2Fplain")),
        "{u}"
    );

    let lire = async |u: &str, plage: Option<&str>| {
        let mut d = http().get(format!("http://{origine}{u}"));
        if let Some(p) = plage {
            d = d.header("range", p);
        }
        d.send().await.unwrap()
    };
    let l = lire(&u, None).await;
    assert_eq!(l.status(), 200);
    let entete = |l: &reqwest::Response, c: &str| l.headers()[c].to_str().unwrap().to_string();
    assert_eq!(entete(&l, "content-type"), "text/plain; charset=utf-8");
    assert_eq!(entete(&l, "access-control-allow-origin"), "*");
    assert_eq!(entete(&l, "x-content-type-options"), "nosniff");
    assert_eq!(entete(&l, "accept-ranges"), "bytes");
    assert_eq!(l.text().await.unwrap(), "bonjour");
    // Une vidéo se lit par morceaux.
    let l = lire(&u, Some("bytes=3-5")).await;
    assert_eq!(
        (l.status().as_u16(), entete(&l, "content-range")),
        (206, "bytes 3-5/7".into())
    );
    assert_eq!(l.text().await.unwrap(), "jou");

    // Une page ou un dessin déposés ne s'exécutent pas.
    for (nom, sorte, servi) in [
        ("a.html", "text/html", "text/plain; charset=utf-8"),
        ("a.html", "", "text/plain; charset=utf-8"),
        ("a.svg", "image/svg+xml", "image/svg+xml"),
        (
            "a.xhtml",
            "application/xhtml+xml",
            "application/octet-stream",
        ),
    ] {
        let q = [("document", BONJOUR), ("nom", nom), ("type", sorte)];
        let (_, u) = e.url_document(&carte, &q).await;
        let u: Value = serde_json::from_str(&u).unwrap();
        let l = lire(u["url"].as_str().unwrap(), None).await;
        assert_eq!(entete(&l, "content-type"), servi, "{nom} {sorte}");
        let csp = entete(&l, "content-security-policy");
        assert!(csp.starts_with("sandbox; default-src 'none'"), "{csp}");
    }
    // Le type de l'adresse ne se force pas non plus.
    let force = u.replace("text%2Fplain", "text%2Fhtml");
    let l = lire(&force, None).await;
    assert_eq!(entete(&l, "content-type"), "text/plain; charset=utf-8");

    // Hors d'un jeton, d'un document du projet, il n'y a rien.
    let jeton = u.split('/').nth(2).unwrap();
    for faux in [
        u.replace(jeton, "autre"),
        u.replace(BONJOUR, &"a".repeat(64)),
        u.replace(BONJOUR, "..%2Fproject.json"),
    ] {
        assert_eq!(lire(&faux, None).await.status(), 404, "{faux}");
    }
    for faux in ["", "../project.json", &"a".repeat(64)] {
        let (statut, t) = e.url_document(&carte, &[("document", faux)]).await;
        assert_eq!(statut, 404, "{faux}");
        assert!(t.starts_with("Document introuvable"), "{t}");
    }
    assert_eq!(e.deposer_document("rien", &[], "x").await.0, 404);
    // La carte partie, son adresse ne mène plus à rien.
    let salle = e.state.room(&e.project).unwrap();
    salle
        .edit(&humain(), "carte", |d| {
            binome_core::ops::delete_element(d, &carte)
        })
        .unwrap();
    assert_eq!(lire(&u, None).await.status(), 404);
}

#[tokio::test]
async fn a_document_stays_in_its_project() {
    let e = env(two_agents()).await;
    let origine = e.origine_des_cartes().await;
    let carte = e.carte_nue().await;
    e.deposer_document(&carte, &[], "bonjour").await;
    let autre = e.state.store().create_project("Autre").unwrap().id;
    let la = e.state.room(&autre).unwrap();
    let place = (0.0, 0.0, 300.0, 200.0);
    let voisine = la
        .edit(&humain(), "carte", |d| {
            binome_core::cartes::creer(
                d,
                "root",
                place,
                "V",
                &Default::default(),
                &Default::default(),
                None,
            )
        })
        .unwrap();
    let demander = async |document: &str| {
        let u = format!(
            "http://{}/api/projects/{autre}/cartes/{voisine}/documents/url?document={document}",
            e.host
        );
        let r = http().get(u).header("x-binome-token", TOKEN).send().await;
        r.unwrap()
    };
    assert_eq!(demander(BONJOUR).await.status(), 404);
    // Avec le jeton de la voisine et une vraie empreinte d'ailleurs, rien non plus.
    std::fs::create_dir_all(e.data.path().join(&autre).join("pieces")).unwrap();
    let sien = "b".repeat(64);
    std::fs::write(e.data.path().join(&autre).join("pieces").join(&sien), "x").unwrap();
    let u: Value = demander(&sien).await.json().await.unwrap();
    let u = u["url"].as_str().unwrap();
    let lire = async |u: String| http().get(format!("http://{origine}{u}")).send().await;
    assert_eq!(lire(u.to_string()).await.unwrap().status(), 200);
    let force = u.replace(&sien, BONJOUR);
    assert_eq!(lire(force).await.unwrap().status(), 404);
}

fn humain() -> binome_core::Actor {
    binome_core::Actor {
        id: "h".into(),
        name: "Léa".into(),
        kind: binome_core::ActorKind::Human,
    }
}

#[tokio::test]
async fn an_agent_reads_a_document_without_filling_its_context() {
    let e = env(two_agents()).await;
    let texte = "ligne é\n".repeat(1000);
    let depot = json!({ "texte": texte, "nom": "releve.csv" });
    let r = e.ok("a1", "deposer_document", depot).await;
    let r: Value = serde_json::from_str(&r).unwrap();
    assert_eq!(
        (&r["nom"], &r["type"]),
        (&json!("releve.csv"), &json!("text/csv"))
    );
    assert_eq!(r["taille"], 9000);
    let id = r["document"].as_str().unwrap();
    // Le type d'échange l'accepte tel quel.
    let types = binome_core::bus::valider(&json!("document"), &r);
    assert_eq!(types, Ok(()));

    let lire = async |args: Value| e.ok("a1", "lire_document", args).await;
    let t = lire(json!({ "document": id })).await;
    assert!(
        t.starts_with("8,8 Kio, du texte. Octets 0 à 4000 sur 9000"),
        "{t}"
    );
    assert!(t.ends_with("(La suite : debut 4000.)"), "{t}");
    assert!(t.len() < 4300 && !t.contains('\u{fffd}'), "{t}");
    let t = lire(json!({ "document": id, "debut": 8993 })).await;
    assert!(
        t.contains("Octets 8993 à 9000 sur 9000") && t.ends_with(":\ngne é\n"),
        "{t}"
    );
    let t = lire(json!({ "document": id, "debut": 99999 })).await;
    assert!(t.contains("sur 9000") && t.ends_with(":\n"), "{t}");

    let copie = json!({ "document": id, "copier": "../releve.csv" });
    let t = lire(copie.clone()).await;
    let chemin = t.split(" : ").nth(1).unwrap().split(" (").next().unwrap();
    let ecrit = std::fs::read_to_string(e.travail().join(chemin)).unwrap();
    assert_eq!(ecrit, texte);
    // Un second ne prend pas la place du premier.
    assert!(lire(copie).await.contains("releve (2).csv"));

    for (args, attendu) in [
        (json!({ "document": "x" }), "Document introuvable"),
        (json!({ "document": id, "debut": -1 }), "« debut » invalide"),
        (
            json!({ "document": id, "debut": 1.5 }),
            "« debut » invalide",
        ),
        (json!({}), "document"),
    ] {
        let t = e.fails("a1", "lire_document", args).await;
        assert!(t.contains(attendu), "{t}");
    }
}

#[tokio::test]
async fn an_agent_deposits_a_file_it_sees() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("donnees/photo.png", b"\x89PNG\0\xff");
    let r = e
        .ok(
            "a1",
            "deposer_document",
            json!({ "chemin": "donnees/photo.png" }),
        )
        .await;
    let r: Value = serde_json::from_str(&r).unwrap();
    assert_eq!(
        (&r["nom"], &r["type"]),
        (&json!("photo.png"), &json!("image/png"))
    );
    let t = e
        .ok("a1", "lire_document", json!({ "document": r["document"] }))
        .await;
    assert!(t.starts_with("6 o, pas du texte."), "{t}");

    std::os::unix::fs::symlink("/etc/hosts", e.travail().join("lien")).unwrap();
    e.ecrire_fichier(".git/config", "x");
    for (args, attendu) in [
        (json!({ "chemin": "rien" }), "Fichier introuvable"),
        (json!({ "chemin": "lien" }), "n'est pas un fichier"),
        (json!({ "chemin": "donnees" }), "n'est pas un fichier"),
        (json!({ "chemin": "../x" }), ".."),
        (json!({ "chemin": ".git/config" }), "git"),
        (json!({}), "l'un des deux"),
        (json!({ "chemin": "a", "texte": "b" }), "l'un des deux"),
    ] {
        let t = e.fails("a1", "deposer_document", args).await;
        assert!(t.contains(attendu), "{t}");
    }
}

#[tokio::test]
async fn an_archived_project_only_reads_its_documents() {
    let e = env(two_agents()).await;
    let r = e
        .ok("a1", "deposer_document", json!({ "texte": "bonjour" }))
        .await;
    assert!(r.contains(BONJOUR) && r.contains("text/plain"), "{r}");
    e.state
        .store()
        .update_project(&e.project, |p| p.archived = true)
        .unwrap();
    let t = e
        .ok("a1", "lire_document", json!({ "document": BONJOUR }))
        .await;
    assert!(t.ends_with("bonjour"), "{t}");
    e.fails("a1", "deposer_document", json!({ "texte": "a" }))
        .await;
    let copie = json!({ "document": BONJOUR, "copier": "a.txt" });
    e.fails("a1", "lire_document", copie).await;
}

#[tokio::test]
async fn the_documents_nothing_cites_are_counted_and_cleaned() {
    let e = env(two_agents()).await;
    let carte = e.carte_nue().await;
    e.deposer_document(&carte, &[], "bonjour").await;
    let cle = format!("pieces:{}", e.project);
    let ligne = async || {
        let (_, v) = e.appel_api(Method::GET, "/api/place", json!({})).await;
        let postes = v["postes"].as_array().unwrap().clone();
        let poste = postes.into_iter().find(|p| p["cle"] == "pieces").unwrap();
        assert_eq!(poste["octets"], 7);
        poste["lignes"][0].clone()
    };
    let nettoyer = || e.appel_api(Method::POST, "/api/place/nettoyer", json!({ "cle": cle }));
    let l = ligne().await;
    assert_eq!(
        (&l["cle"], &l["octets"], &l["rendus"]),
        (&json!(cle), &json!(7), &json!(0))
    );
    assert!(l["sert"].is_string(), "il vient d'arriver");
    assert_eq!(nettoyer().await.0, 409);

    // Une heure après : l'état d'une carte le retient, puis le lâche.
    e.vieillir(BONJOUR, 2);
    let etat = |v: Value| e.ok("a1", "modifier_carte", json!({ "id": carte, "etat": v }));
    etat(json!({ "releve": { "document": BONJOUR } })).await;
    assert!(ligne().await["sert"].is_string());
    etat(json!({ "releve": null })).await;
    let l = ligne().await;
    assert_eq!((&l["rendus"], &l["sert"]), (&json!(7), &Value::Null));
    let (statut, v) = nettoyer().await;
    assert_eq!((statut, v), (200, json!({ "rendus": 7 })));
    assert!(!e.piece(BONJOUR).exists());
    let (_, v) = e.appel_api(Method::GET, "/api/place", json!({})).await;
    assert!(
        !v.to_string().contains(&cle),
        "rien à dire d'un projet sans document"
    );
}
