//! Fichiers liés aux cartes (chantier 4c, `docs/cartes.md` § 14) : lire,
//! lister, écrire (avec l'accord de l'humain), les refus, la surveillance du
//! disque, les gros fichiers servis par l'origine des cartes et le dépôt d'un
//! fichier dans le canevas. Toujours le faux harness de `chat.rs`.

use std::os::unix::fs::symlink;

use base64::Engine as _;

use super::*;

impl Env {
    /// Le dossier de travail du projet (`espace-agents` par défaut).
    pub(crate) fn travail(&self) -> PathBuf {
        let d = self.data.path().join(&self.project).join("espace-agents");
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Écrit un fichier du dossier de travail.
    pub(crate) fn ecrire_fichier(&self, chemin: &str, contenu: impl AsRef<[u8]>) {
        let p = self.travail().join(chemin);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, contenu).unwrap();
    }

    fn fichiers_url(&self, carte: &str, rest: &str) -> String {
        format!(
            "http://{}/api/projects/{}/cartes/{carte}/fichiers/{rest}",
            self.host, self.project
        )
    }

    /// Une requête GET de l'API des fichiers d'une carte : statut et corps.
    async fn fichiers_get(&self, carte: &str, op: &str, q: &[(&str, &str)]) -> (u16, String) {
        let res = http()
            .get(self.fichiers_url(carte, op))
            .query(q)
            .header("x-binome-token", TOKEN)
            .send()
            .await
            .unwrap();
        (res.status().as_u16(), res.text().await.unwrap())
    }

    /// Une carte de `a1` avec ce manifeste : son id.
    pub(super) async fn carte_fichiers(&self, titre: &str, manifeste: Value) -> String {
        second_word(
            &self
                .ok(
                    "a1",
                    "creer_carte",
                    json!({ "titre": titre, "html": "<p></p>", "manifeste": manifeste }),
                )
                .await,
        )
    }

    /// Dépose un fichier : statut et corps.
    async fn deposer(&self, q: &[(&str, &str)], corps: impl Into<reqwest::Body>) -> (u16, String) {
        let res = http()
            .post(format!(
                "http://{}/api/projects/{}/fichiers/deposer",
                self.host, self.project
            ))
            .query(q)
            .header("x-binome-token", TOKEN)
            .body(corps)
            .send()
            .await
            .unwrap();
        (res.status().as_u16(), res.text().await.unwrap())
    }
}

impl Env {
    /// Démarre l'origine des cartes : son adresse.
    pub(crate) async fn origine_des_cartes(&self) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
        tokio::spawn(binome_server::serve_cards(listener, self.state.clone()));
        host
    }

    /// La carte telle que le document la garde.
    fn carte_lue(&self, id: &str) -> binome_core::cartes::Carte {
        self.doc(|d| binome_core::cartes::lire(d, id).unwrap())
    }

    /// L'adresse de la page d'une carte.
    async fn adresse_carte(&self, carte: &str) -> Value {
        http()
            .get(format!(
                "http://{}/api/projects/{}/cartes/{carte}/adresse",
                self.host, self.project
            ))
            .header("x-binome-token", TOKEN)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }
}

pub(crate) fn is_permission(v: &Value) -> bool {
    v["type"] == "permission"
}

pub(crate) fn json_de(body: &str) -> Value {
    serde_json::from_str(body).unwrap_or_else(|_| panic!("pas du JSON : {body}"))
}

fn is_fichiers(v: &Value) -> bool {
    v["type"] == "fichiers"
}

/// Les chemins changés d'une carte dans un message `fichiers`.
fn chemins_de(msg: &Value, carte: &str) -> Vec<(String, bool)> {
    msg["changements"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["carte"] == carte)
        .flat_map(|c| c["chemins"].as_array().unwrap().clone())
        .map(|c| {
            (
                c["chemin"].as_str().unwrap().to_string(),
                c["existe"].as_bool().unwrap(),
            )
        })
        .collect()
}

// --- Lire et lister ------------------------------------------------------------

#[tokio::test]
async fn a_card_reads_and_lists_the_files_of_its_manifest() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("notes/a.md", "# Bonjour");
    e.ecrire_fichier("notes/b.txt", "pas dans le motif");
    e.ecrire_fichier("img/p.png", [0x89u8, b'P', b'N', b'G', 0, 1]);
    let id = e
        .carte_fichiers("Lecteur", json!({ "fichiers": ["notes/*.md", "img/*"] }))
        .await;

    let (s, body) = e
        .fichiers_get(&id, "lire", &[("chemin", "notes/a.md")])
        .await;
    assert_eq!(s, 200, "{body}");
    assert_eq!(
        json_de(&body),
        json!({ "sorte": "texte", "texte": "# Bonjour" })
    );
    // Comme l'agent l'écrit dans son conteneur.
    let (_, body) = e
        .fichiers_get(&id, "lire", &[("chemin", "/projet/notes/a.md")])
        .await;
    assert_eq!(json_de(&body)["texte"], "# Bonjour");
    let (_, body) = e
        .fichiers_get(&id, "lire", &[("chemin", "img/p.png")])
        .await;
    let v = json_de(&body);
    assert_eq!(v["sorte"], "binaire");
    assert_eq!(
        base64::engine::general_purpose::STANDARD
            .decode(v["base64"].as_str().unwrap())
            .unwrap(),
        [0x89u8, b'P', b'N', b'G', 0, 1]
    );

    let (s, body) = e.fichiers_get(&id, "lister", &[("motif", "**")]).await;
    assert_eq!(s, 200, "{body}");
    assert_eq!(
        json_de(&body),
        json!({ "fichiers": [{ "chemin": "img/p.png", "taille": 6 }, { "chemin": "notes/a.md", "taille": 9 }] }),
        "seulement ce que le manifeste permet"
    );
    let (_, body) = e.fichiers_get(&id, "lister", &[("motif", "notes/*")]).await;
    assert_eq!(json_de(&body)["fichiers"].as_array().unwrap().len(), 1);

    let (s, body) = e
        .fichiers_get(&id, "motif", &[("motif", "notes/*.md")])
        .await;
    assert_eq!(s, 200, "{body}");
    assert_eq!(
        json_de(&body),
        json!({ "motif": "notes/*.md", "expression": "^notes/[^/]*\\.md$" })
    );

    // Les refus.
    for (op, q, statut, texte) in [
        (
            "lire",
            ("chemin", "notes/b.txt"),
            403,
            "La carte n'a pas le droit de lire « notes/b.txt » : ajoute un motif à manifeste.fichiers.",
        ),
        (
            "lire",
            ("chemin", "../secret"),
            400,
            "« .. » est refusé dans un chemin : « ../secret ».",
        ),
        (
            "lire",
            ("chemin", "/etc/passwd"),
            400,
            "Chemin hors du dossier de travail et des dossiers supplémentaires : « /etc/passwd ». Écris-le relatif au dossier de travail, ou /dossiers/<nom>/….",
        ),
        (
            "lire",
            ("chemin", "notes/absent.md"),
            404,
            "Fichier introuvable : « notes/absent.md ».",
        ),
        (
            "motif",
            ("motif", "a/{b"),
            400,
            "Accolade non fermée dans le motif « a/{b ».",
        ),
        (
            "lister",
            ("motif", "../*"),
            400,
            "« .. » est refusé dans un motif : « ../* ».",
        ),
    ] {
        let (s, body) = e.fichiers_get(&id, op, &[q]).await;
        assert_eq!((s, body.as_str()), (statut, texte), "{op} {q:?}");
    }
    // Un lien qui sort du dossier de travail.
    let dehors = tempfile::tempdir().unwrap();
    std::fs::write(dehors.path().join("secret.md"), "secret").unwrap();
    symlink(
        dehors.path().join("secret.md"),
        e.travail().join("notes/lien.md"),
    )
    .unwrap();
    let (s, body) = e
        .fichiers_get(&id, "lire", &[("chemin", "notes/lien.md")])
        .await;
    assert_eq!(
        (s, body.as_str()),
        (
            403,
            "« notes/lien.md » mène hors du dossier de travail et des dossiers supplémentaires : refusé."
        )
    );
    let (_, body) = e.fichiers_get(&id, "lister", &[("motif", "notes/*")]).await;
    assert_eq!(
        json_de(&body)["fichiers"].as_array().unwrap().len(),
        1,
        "{body}"
    );
    // Une carte sans fichiers, ou inconnue.
    let rien = e.carte_fichiers("Rien", json!({})).await;
    let (s, _) = e
        .fichiers_get(&rien, "lire", &[("chemin", "notes/a.md")])
        .await;
    assert_eq!(s, 403);
    let (s, _) = e
        .fichiers_get("inconnue", "lire", &[("chemin", "notes/a.md")])
        .await;
    assert_eq!(s, 404);
}

#[tokio::test]
async fn extra_folders_are_seen_as_the_creator_sees_them() {
    let docs = tempfile::tempdir().unwrap();
    std::fs::write(docs.path().join("plan.md"), "plan").unwrap();
    let e = env(two_agents()).await;
    let dossiers = json!([{ "path": docs.path(), "name": "Docs", "write": false }]);
    let mut agents = two_agents();
    agents[1]["folders"] = json!([]);
    let res = e
        .put_project(json!({ "agents": agents, "extraFolders": dossiers }))
        .await;
    assert!(res.status().is_success(), "{}", res.text().await.unwrap());
    let manifeste = json!({ "fichiers": ["/dossiers/Docs/*.md"] });
    let id = e.carte_fichiers("Docs", manifeste.clone()).await;
    let (s, body) = e
        .fichiers_get(&id, "lire", &[("chemin", "/dossiers/Docs/plan.md")])
        .await;
    assert_eq!((s, json_de(&body)["texte"].clone()), (200, json!("plan")));
    // L'agent a2 ne voit aucun dossier : sa carte non plus.
    let text = e
        .ok(
            "a2",
            "creer_carte",
            json!({ "titre": "Docs de a2", "html": "x", "manifeste": manifeste }),
        )
        .await;
    let sienne = second_word(&text);
    let (s, body) = e
        .fichiers_get(&sienne, "lire", &[("chemin", "/dossiers/Docs/plan.md")])
        .await;
    assert_eq!(
        (s, body.as_str()),
        (
            403,
            "Dossier supplémentaire inconnu, ou que cette carte ne voit pas : « Docs »."
        )
    );
}

// --- Gros fichiers -----------------------------------------------------------------

#[tokio::test]
async fn a_big_file_goes_through_an_address_of_the_card_origin_for_that_card_only() {
    let e = env(two_agents()).await;
    let gros = "x".repeat(2 * 1024 * 1024);
    e.ecrire_fichier("meca/gros.step", &gros);
    e.ecrire_fichier("meca/petit.step", "petit");
    // 1 Mio tout juste passe encore par le message.
    e.ecrire_fichier("meca/moyen.step", "y".repeat(1024 * 1024));
    let id = e
        .carte_fichiers("3D", json!({ "fichiers": ["meca/*.step"] }))
        .await;
    let autre = e
        .carte_fichiers("Autre", json!({ "fichiers": ["autre/*"] }))
        .await;
    let origine = e.origine_des_cartes().await;

    let (s, body) = e
        .fichiers_get(&id, "lire", &[("chemin", "meca/moyen.step")])
        .await;
    assert_eq!(s, 200);
    assert_eq!(json_de(&body)["sorte"], "texte");
    let (s, body) = e
        .fichiers_get(&id, "lire", &[("chemin", "meca/gros.step")])
        .await;
    assert_eq!(s, 200, "{body}");
    let v = json_de(&body);
    assert_eq!(v["sorte"], "url");
    assert_eq!(v["taille"], 2 * 1024 * 1024);
    assert_eq!(v["texte"], true);
    let url = v["url"].as_str().unwrap().to_string();
    assert!(
        url.starts_with("/f/") && url.ends_with("/projet/meca/gros.step"),
        "{url}"
    );
    let (s, body) = e
        .fichiers_get(&id, "url", &[("chemin", "meca/petit.step")])
        .await;
    assert_eq!(s, 200, "{body}");
    let petit = json_de(&body)["url"].as_str().unwrap().to_string();

    let res = http()
        .get(format!("http://{origine}{url}"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let h = res.headers().clone();
    assert_eq!(
        h["access-control-allow-origin"], "*",
        "une carte a l'origine null"
    );
    assert_eq!(h["x-content-type-options"], "nosniff");
    assert_eq!(h["cache-control"], "no-store");
    assert_eq!(h["content-security-policy"], "sandbox; default-src 'none'");
    assert_eq!(res.text().await.unwrap(), gros);
    let res = http()
        .get(format!("http://{origine}{petit}?v=12"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        res.text().await.unwrap(),
        "petit",
        "le paramètre est ignoré"
    );

    // Le jeton est celui de cette carte : il ne lit que son manifeste.
    let jeton = url.split('/').nth(2).unwrap();
    for chemin in [
        format!("/f/{jeton}/projet/autre/x"),
        "/f/inconnu/projet/meca/petit.step".to_string(),
        format!("/f/{jeton}/projet/meca/absent.step"),
        format!("/f/{jeton}/etc/passwd"),
        format!("/f/{jeton}/projet/../secret"),
    ] {
        let res = http()
            .get(format!("http://{origine}{chemin}"))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 404, "{chemin}");
    }
    let (_, body) = e
        .fichiers_get(&autre, "url", &[("chemin", "meca/petit.step")])
        .await;
    assert!(body.contains("n'a pas le droit"), "{body}");
    // La page d'une carte qui a des fichiers joint sa propre origine.
    let a = e.adresse_carte(&id).await;
    let page = http()
        .get(
            a["adresse"]
                .as_str()
                .unwrap()
                .replace("localhost", "127.0.0.1"),
        )
        .send()
        .await
        .unwrap();
    let csp = page.headers()["content-security-policy"]
        .to_str()
        .unwrap()
        .to_string();
    assert!(
        csp.contains(&format!("connect-src http://{origine};")),
        "{csp}"
    );
}

// --- Écrire -------------------------------------------------------------------

#[tokio::test]
async fn a_card_writes_a_file_with_the_human_s_approval() {
    let docs = tempfile::tempdir().unwrap();
    let e = env(two_agents()).await;
    let res = e
        .put_project(json!({ "agents": two_agents(), "extraFolders": [{ "path": docs.path(), "name": "Docs" }] }))
        .await;
    assert!(res.status().is_success());
    let id = e
        .carte_fichiers(
            "Export",
            json!({ "fichiers": ["notes/*"], "fichiersEcrits": ["sortie/*.json", "/dossiers/Docs/*"] }),
        )
        .await;
    let mut c = e.join("Maître").await;
    let ecrire = |body: Value| {
        let url = e.fichiers_url(&id, "ecrire");
        tokio::spawn(async move {
            let res = http()
                .post(url)
                .header("x-binome-token", TOKEN)
                .json(&body)
                .send()
                .await
                .unwrap();
            (res.status().as_u16(), res.text().await.unwrap())
        })
    };

    let attente = ecrire(json!({ "chemin": "sortie/a.json", "texte": "{\"n\":1}" }));
    let p = c.expect("demande d'écriture", is_permission).await;
    assert_eq!(p["kind"], "card");
    assert_eq!(p["agentId"], "a1");
    assert_eq!(
        p["title"],
        "La carte « Export » veut écrire le fichier sortie/a.json"
    );
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
        .await;
    assert_eq!(attente.await.unwrap(), (204, String::new()));
    assert_eq!(
        std::fs::read_to_string(e.travail().join("sortie/a.json")).unwrap(),
        "{\"n\":1}"
    );
    // Des octets, en base64 ; puis la carte relit ce qu'elle a écrit.
    let attente = ecrire(json!({ "chemin": "sortie/b.json", "base64": "AAEC" }));
    let p = c.expect("deuxième demande", is_permission).await;
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
        .await;
    assert_eq!(attente.await.unwrap().0, 204);
    assert_eq!(
        std::fs::read(e.travail().join("sortie/b.json")).unwrap(),
        [0u8, 1, 2]
    );
    let (_, body) = e
        .fichiers_get(&id, "lire", &[("chemin", "sortie/b.json")])
        .await;
    assert_eq!(json_de(&body)["sorte"], "binaire", "écrire permet de lire");

    // Refusé par l'humain : rien n'est écrit.
    let attente = ecrire(json!({ "chemin": "sortie/c.json", "texte": "x" }));
    let p = c.expect("troisième demande", is_permission).await;
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "refuser" }))
        .await;
    let (s, body) = attente.await.unwrap();
    assert_eq!(s, 403);
    assert!(body.starts_with("L'humain a refusé"), "{body}");
    assert!(!e.travail().join("sortie/c.json").exists());

    // Refusé sans rien demander.
    for (body, statut, texte) in [
        (
            json!({ "chemin": "notes/a.txt", "texte": "x" }),
            403,
            "La carte n'a pas le droit d'écrire « notes/a.txt » : ajoute un motif à manifeste.fichiersEcrits.",
        ),
        (
            json!({ "chemin": "/dossiers/Docs/a.txt", "texte": "x" }),
            403,
            "Le dossier « Docs » est en lecture seule : on n'y écrit pas.",
        ),
        (
            json!({ "chemin": "sortie/d.json" }),
            400,
            "Donne « texte » (un texte) ou « base64 » (des octets).",
        ),
        (
            json!({ "chemin": "sortie/d.json", "base64": "pas du base64 !" }),
            400,
            "« base64 » n'est pas du base64 valide.",
        ),
        (
            json!({ "chemin": "../x.json", "texte": "x" }),
            400,
            "« .. » est refusé dans un chemin : « ../x.json ».",
        ),
    ] {
        let (s, b) = ecrire(body.clone()).await.unwrap();
        assert_eq!((s, b.as_str()), (statut, texte), "{body}");
    }
    // Un projet archivé n'écrit rien.
    let res = e
        .put_project(json!({ "agents": two_agents(), "archived": true }))
        .await;
    assert!(res.status().is_success());
    let (s, b) = ecrire(json!({ "chemin": "sortie/e.json", "texte": "x" }))
        .await
        .unwrap();
    assert_eq!(
        (s, b.as_str()),
        (
            403,
            "Le projet est archivé : il est en lecture seule pour les agents."
        )
    );
}

#[tokio::test]
async fn an_automatic_card_approval_writes_at_once() {
    let e = env(two_agents()).await;
    let res = e
        .put_project(json!({ "agents": two_agents(), "approvals": { "card": "auto" } }))
        .await;
    assert!(res.status().is_success());
    let id = e
        .carte_fichiers("Export", json!({ "fichiersEcrits": ["a.txt"] }))
        .await;
    let res = http()
        .post(e.fichiers_url(&id, "ecrire"))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "chemin": "a.txt", "texte": "vite" }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 204);
    assert_eq!(
        std::fs::read_to_string(e.travail().join("a.txt")).unwrap(),
        "vite"
    );
    // 16 Mio tout juste passent, un octet de plus non.
    let ecrire = |texte: String| {
        http()
            .post(e.fichiers_url(&id, "ecrire"))
            .header("x-binome-token", TOKEN)
            .json(&json!({ "chemin": "a.txt", "texte": texte }))
            .send()
    };
    let res = ecrire("x".repeat(16 * 1024 * 1024)).await.unwrap();
    assert_eq!(res.status(), 204);
    assert_eq!(
        std::fs::metadata(e.travail().join("a.txt")).unwrap().len(),
        16 * 1024 * 1024
    );
    let res = ecrire("x".repeat(16 * 1024 * 1024 + 1)).await.unwrap();
    assert_eq!(res.status(), 413);
    assert_eq!(
        res.text().await.unwrap(),
        "Un fichier écrit par une carte fait 16 Mio au plus."
    );
}

// --- Surveillance ---------------------------------------------------------------------

#[tokio::test]
async fn a_card_hears_when_its_files_change_on_the_disk() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("notes/a.md", "v1");
    let id = e
        .carte_fichiers(
            "Notes",
            json!({ "fichiers": ["notes/*.md", "plus/tard/*.txt"] }),
        )
        .await;
    let rien = e
        .carte_fichiers("Rien", json!({ "fichiers": ["ailleurs/*"] }))
        .await;
    let mut c = e.join("Maître").await;

    e.ecrire_fichier("notes/a.md", "v2");
    e.ecrire_fichier("notes/a.txt", "hors du motif");
    let msg = c.expect("changement", is_fichiers).await;
    assert_eq!(chemins_de(&msg, &id), [("notes/a.md".to_string(), true)]);
    assert!(chemins_de(&msg, &rien).is_empty(), "{msg}");

    std::fs::remove_file(e.travail().join("notes/a.md")).unwrap();
    let msg = c.expect("suppression", is_fichiers).await;
    assert_eq!(chemins_de(&msg, &id), [("notes/a.md".to_string(), false)]);

    // Un dossier qui n'existait pas : on le voit naître, puis son contenu.
    std::fs::create_dir_all(e.travail().join("plus/tard")).unwrap();
    tokio::time::sleep(Duration::from_millis(600)).await;
    e.ecrire_fichier("plus/tard/x.txt", "x");
    let msg = c
        .expect("le fichier du nouveau dossier", |v| {
            is_fichiers(v) && !chemins_de(v, &id).is_empty()
        })
        .await;
    assert_eq!(
        chemins_de(&msg, &id),
        [("plus/tard/x.txt".to_string(), true)]
    );

    // Un manifeste qui change change ce qu'on surveille.
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": rien, "manifeste": { "fichiers": ["notes/*.md"] } }),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    e.ecrire_fichier("notes/b.md", "b");
    let msg = c.expect("les deux cartes", is_fichiers).await;
    assert_eq!(chemins_de(&msg, &rien), [("notes/b.md".to_string(), true)]);
    assert_eq!(chemins_de(&msg, &id), [("notes/b.md".to_string(), true)]);
}

// --- Déposer --------------------------------------------------------------------------

#[tokio::test]
async fn a_dropped_file_is_copied_and_shown_by_a_linked_card() {
    let e = env(two_agents()).await;
    let (s, body) = e
        .deposer(
            &[
                ("nom", "photo.png"),
                ("canevas", "root"),
                ("x", "10"),
                ("y", "20"),
            ],
            vec![0x89u8, b'P', b'N', b'G'],
        )
        .await;
    assert_eq!(s, 200, "{body}");
    let v = json_de(&body);
    assert_eq!(v["chemin"], "deposes/photo.png");
    let carte = v["carte"].as_str().unwrap().to_string();
    assert_eq!(
        std::fs::read(e.travail().join("deposes/photo.png")).unwrap(),
        [0x89u8, b'P', b'N', b'G']
    );
    let lue = e.carte_lue(&carte);
    assert_eq!(lue.element.text, "photo.png");
    assert_eq!((lue.element.x, lue.element.y), (10.0, 20.0));
    assert_eq!(lue.element.canvas, "root");
    assert_eq!(lue.createur, None, "une carte de l'humain");
    assert_eq!(
        lue.manifeste.json(),
        json!({ "fichiers": ["deposes/photo.png"] })
    );
    assert!(lue.code.js.contains("const sorte = \"image\";"));
    let tail = e.journal_tail();
    assert_eq!(tail.summary, "fichier déposé");
    // Le même nom : une copie à côté, sans écraser.
    let (_, body) = e
        .deposer(&[("nom", "photo.png"), ("canevas", "root")], "autre")
        .await;
    assert_eq!(json_de(&body)["chemin"], "deposes/photo (2).png");
    // Un texte, un binaire inconnu.
    let (_, body) = e
        .deposer(&[("nom", "lisez-moi.md"), ("canevas", "root")], "# Titre")
        .await;
    let texte = json_de(&body)["carte"].as_str().unwrap().to_string();
    assert!(
        e.carte_lue(&texte)
            .code
            .js
            .contains("const sorte = \"texte\";")
    );
    let (_, body) = e
        .deposer(&[("nom", "piece.step"), ("canevas", "root")], vec![0u8, 1])
        .await;
    let autre = json_de(&body)["carte"].as_str().unwrap().to_string();
    assert!(
        e.carte_lue(&autre)
            .code
            .js
            .contains("const sorte = \"autre\";")
    );
    // Collé dans le fil : la copie, sans carte.
    let (s, body) = e.deposer(&[("nom", "capture.png")], "img").await;
    assert_eq!(s, 200, "{body}");
    assert_eq!(
        json_de(&body),
        json!({ "chemin": "deposes/capture.png", "carte": null })
    );
    // La carte relit le fichier déposé.
    let (_, body) = e
        .fichiers_get(&texte, "lire", &[("chemin", "deposes/lisez-moi.md")])
        .await;
    assert_eq!(json_de(&body)["texte"], "# Titre");

    // Les refus.
    let (s, body) = e.deposer(&[("canevas", "root")], "x").await;
    assert_eq!((s, body.as_str()), (400, "« nom » manquant."));
    let (s, body) = e
        .deposer(&[("nom", "a.txt"), ("canevas", "inconnu")], "x")
        .await;
    assert_eq!(s, 404, "{body}");
    assert!(
        !e.travail().join("deposes/a.txt").exists(),
        "rien n'est copié"
    );
}

#[tokio::test]
async fn the_drop_folder_is_a_setting_of_the_project() {
    let e = env(two_agents()).await;
    let res = e
        .put_project(json!({ "agents": two_agents(), "dropFolder": "medias/recus" }))
        .await;
    assert!(res.status().is_success());
    let (_, body) = e.deposer(&[("nom", "a.txt")], "x").await;
    assert_eq!(json_de(&body)["chemin"], "medias/recus/a.txt");
    let res = e
        .put_project(json!({ "agents": two_agents(), "dropFolder": "../dehors" }))
        .await;
    assert_eq!(res.status(), 400);
    let res = e.put_settings(|s| s["dropFolder"] = json!("/abs")).await;
    assert_eq!(res.status(), 400);
    let res = e.put_settings(|s| s["dropFolder"] = json!("recus")).await;
    assert!(res.status().is_success());
    let res = e.put_project(json!({ "agents": two_agents() })).await;
    assert!(res.status().is_success());
    let (_, body) = e.deposer(&[("nom", "b.txt")], "x").await;
    assert_eq!(
        json_de(&body)["chemin"],
        "recus/b.txt",
        "hérité de l'application"
    );
    // Un projet archivé ne reçoit rien.
    let res = e
        .put_project(json!({ "agents": two_agents(), "archived": true }))
        .await;
    assert!(res.status().is_success());
    let (s, _) = e.deposer(&[("nom", "c.txt")], "x").await;
    assert_eq!(s, 403);
}

// --- Les agents -------------------------------------------------------------------------

#[tokio::test]
async fn the_card_tools_tell_the_agents_about_files() {
    let e = env(two_agents()).await;
    let id = e
        .carte_fichiers(
            "Notes",
            json!({ "fichiers": ["notes/*.md"], "fichiersEcrits": ["out/*"] }),
        )
        .await;
    let text = e.ok("a1", "lire_carte", json!({ "id": id })).await;
    assert!(
        text.contains(r#"Manifeste : {"fichiers":["notes/*.md"],"fichiersEcrits":["out/*"]}"#),
        "{text}"
    );
    assert!(
        e.fails(
            "a1",
            "creer_carte",
            json!({ "titre": "x", "html": "x", "manifeste": { "fichiers": ["../x"] } })
        )
        .await
        .contains("« .. » est refusé dans un motif"),
    );
}
