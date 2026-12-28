//! Les demandes de fusion de GitHub (`docs/code.md` § 7), contre un faux GitHub
//! sur ce PC : ce que la carte reçoit, et ce que GitHub reçoit, mot pour mot.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use reqwest::Method;

use super::*;

/// Une demande reçue : « PUT /repos/… », et son corps.
type Recue = (String, Value);

/// Un faux GitHub : `reponses` donne le statut et le corps de chaque « GET
/// /chemin?requête » ; ce qui manque n'existe pas.
#[derive(Clone, Default)]
struct Faux {
    reponses: Arc<Mutex<HashMap<String, (u16, Value)>>>,
    recues: Arc<Mutex<Vec<Recue>>>,
}

impl Faux {
    fn dire(&self, quoi: &str, statut: u16, corps: Value) {
        let mut r = self.reponses.lock().unwrap();
        r.insert(quoi.into(), (statut, corps));
    }

    /// Ce qui a été reçu depuis la dernière fois, sans les lectures.
    fn gestes(&self) -> Vec<Recue> {
        let recues = std::mem::take(&mut *self.recues.lock().unwrap());
        recues
            .into_iter()
            .filter(|(q, c)| {
                !q.starts_with("GET")
                    && !c["query"].as_str().is_some_and(|q| q.starts_with("query"))
            })
            .collect()
    }

    async fn repondre(self, r: axum::extract::Request) -> (axum::http::StatusCode, String) {
        let (tete, corps) = r.into_parts();
        let corps = axum::body::to_bytes(corps, usize::MAX).await.unwrap();
        let corps: Value = serde_json::from_slice(&corps).unwrap_or_default();
        let adresse = tete.uri.path_and_query().unwrap();
        let quoi = format!("{} {adresse}", tete.method);
        self.recues.lock().unwrap().push((quoi.clone(), corps));
        let code = |n: u16| axum::http::StatusCode::from_u16(n).unwrap();
        if tete.headers["authorization"] != "Bearer jeton-de-test" {
            return (code(401), r#"{"message":"Bad credentials"}"#.into());
        }
        match self.reponses.lock().unwrap().get(&quoi) {
            Some((s, Value::String(t))) => (code(*s), t.clone()),
            Some((s, v)) => (code(*s), v.to_string()),
            None => (code(404), r#"{"message":"Not Found"}"#.into()),
        }
    }
}

const DEPOT: &str = "/repos/ada/appli";

fn demande(numero: u64) -> Value {
    json!({
        "number": numero, "node_id": "PR_7", "title": "Ajoute b", "body": "Voilà.", "user": { "login": "ada" },
        "state": "open", "draft": false, "merged_at": null, "mergeable_state": "clean",
        "updated_at": "2026-12-28T10:00:00Z", "html_url": "https://github.com/ada/appli/pull/7",
        "additions": 3, "deletions": 1, "commits": 2, "changed_files": 1,
        "head": { "ref": "feat/b", "sha": "t1", "repo": { "full_name": "ada/appli" } },
        "base": { "ref": "main", "sha": "b2", "repo": { "full_name": "ada/appli" } },
    })
}

/// Un projet dont le dépôt est `ada/appli`, et le faux GitHub.
async fn relie() -> (Env, Faux) {
    let e = env(two_agents()).await;
    let memoire = binome_store::coffre::TrousseauMemoire::default();
    e.state.set_vault(Arc::new(memoire));
    let faux = Faux::default();
    let app = {
        let faux = faux.clone();
        axum::Router::new().fallback(move |r| faux.clone().repondre(r))
    };
    let porte = TcpListener::bind("127.0.0.1:0").await.unwrap();
    e.state
        .set_github(format!("http://{}", porte.local_addr().unwrap()));
    tokio::spawn(async move { axum::serve(porte, app).await.unwrap() });
    faux.dire("GET /user", 200, json!({ "login": "ada" }));
    let r = e
        .appel_api(
            Method::POST,
            "/api/github/connexion",
            json!({ "jeton": " jeton-de-test " }),
        )
        .await;
    assert_eq!(r, (200, json!({ "compte": "ada" })));

    let l = |s: &str| format!("GET {DEPOT}{s}");
    faux.dire(
        &l(""),
        200,
        json!({ "default_branch": "main", "permissions": { "push": true }, "allow_rebase_merge": false, "delete_branch_on_merge": false }),
    );
    faux.dire(&l("/pulls/7"), 200, demande(7));
    faux.dire(
        &l("/compare/b2...t1?per_page=1&page=2"),
        200,
        json!({ "merge_base_commit": { "sha": "b1" } }),
    );
    faux.dire(
        &l("/pulls/7/files?per_page=100&page=1"),
        200,
        json!([{ "filename": "src/é b.rs", "status": "modified", "additions": 3, "deletions": 1, "patch": "@@ -1,2 +1,4 @@" }]),
    );
    for vide in ["/issues/7/comments", "/pulls/7/reviews"] {
        faux.dire(&l(&format!("{vide}?per_page=100&page=1")), 200, json!([]));
    }
    faux.dire(
        &l("/commits/t1/check-runs?per_page=100&page=1"),
        200,
        json!({ "check_runs": [{ "id": 5, "name": "essais", "status": "completed", "conclusion": "failure", "app": { "slug": "github-actions" } }] }),
    );
    faux.dire(
        &l("/commits/t1/status?per_page=100"),
        200,
        json!({ "statuses": [{ "context": "autre", "state": "success" }] }),
    );
    let fils = json!([{ "id": "F1", "path": "src/é b.rs", "line": 2, "diffSide": "RIGHT", "isResolved": false,
        "comments": { "nodes": [{ "author": { "login": "lou" }, "body": "Pourquoi ?", "createdAt": "2026-12-28" }] } }]);
    faux.dire(
        "POST /graphql",
        200,
        json!({ "data": { "repository": { "pullRequest": { "reviewThreads": { "pageInfo": { "hasNextPage": false }, "nodes": fils } } } } }),
    );
    faux.gestes();
    (e, faux)
}

impl Env {
    async fn github(&self, m: Method, suite: &str, corps: Value) -> (u16, Value) {
        let base = format!("/api/projects/{}/code/github", self.project);
        self.appel_api(m, &format!("{base}{suite}"), corps).await
    }

    async fn demande(&self, m: Method, suite: &str, corps: Value) -> (u16, Value) {
        let suite = format!("/ada/appli/demandes{suite}");
        self.github(m, &suite, corps).await
    }
}

fn dit(r: &(u16, Value)) -> &str {
    r.1.as_str().unwrap_or_default()
}

#[tokio::test]
async fn github_is_linked_once_the_access_is_tried() {
    let (e, faux) = relie().await;
    let relier = |corps: Value| e.appel_api(Method::POST, "/api/github/connexion", corps);
    let etat = e.github(Method::GET, "", json!({})).await;
    assert_eq!(
        etat,
        (
            200,
            json!({ "depot": null, "relie": true, "compte": "ada" })
        )
    );
    let faux_jeton = relier(json!({ "jeton": "pas-le-bon" })).await;
    assert_eq!(
        faux_jeton,
        (409, json!("GitHub ne reconnaît pas cet accès."))
    );
    let coupe = relier(json!({ "jeton": "deux mots" })).await;
    assert_eq!(coupe.0, 400);
    assert!(dit(&coupe).contains("Ce n'est pas un jeton"));
    // Un essai manqué ne perd pas l'accès d'avant.
    let (_, etat) = e.github(Method::GET, "", json!({})).await;
    assert_eq!(etat["relie"], true);

    // Le dépôt du projet se lit de son distant.
    e.ecrire_fichier("a.txt", "un\n");
    let travail = e.workspace();
    for args in [
        &["init", "-q"][..],
        &["remote", "add", "origin", "git@github.com:ada/appli.git"],
    ] {
        let git = std::process::Command::new("git")
            .args(args)
            .current_dir(&travail)
            .status();
        assert!(git.unwrap().success());
    }
    let (_, etat) = e.github(Method::GET, "", json!({})).await;
    assert_eq!(
        etat["depot"],
        json!({ "proprietaire": "ada", "nom": "appli" })
    );

    let retire = e
        .appel_api(Method::DELETE, "/api/github/connexion", json!({}))
        .await;
    assert_eq!(retire.0, 204);
    let (_, etat) = e.github(Method::GET, "", json!({})).await;
    assert_eq!(
        (&etat["relie"], &etat["compte"]),
        (&json!(false), &Value::Null)
    );
    let sans = e.demande(Method::GET, "", json!({})).await;
    assert_eq!(sans, (424, json!("GitHub n'est pas relié à Binome.")));

    // Sans jeton collé : celui du PC, s'il en a un.
    let rien = relier(json!({})).await;
    assert_eq!(rien.0, 409);
    assert!(dit(&rien).contains("gh auth login"));
    let gh = e.bin.path().join("gh");
    std::fs::write(&gh, "#!/bin/sh\necho jeton-de-test\n").unwrap();
    let droits = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(&gh, droits).unwrap();
    assert_eq!(relier(json!({})).await, (200, json!({ "compte": "ada" })));

    // Révoqué chez GitHub : la carte propose de relier, sans perdre sa session.
    faux.dire(
        &format!("GET {DEPOT}/pulls/7"),
        401,
        json!({ "message": "Bad credentials" }),
    );
    let perdu = e.demande(Method::GET, "/7", json!({})).await;
    assert_eq!(perdu.0, 424);
}

#[tokio::test]
async fn requests_are_listed_opened_and_read() {
    let (e, faux) = relie().await;
    let liste = |etat: &str| {
        format!("GET {DEPOT}/pulls?state={etat}&sort=updated&direction=desc&per_page=50")
    };
    faux.dire(&liste("open"), 200, json!([demande(7)]));
    faux.dire(&liste("closed"), 200, json!([demande(6), demande(5)]));
    let (_, l) = e.demande(Method::GET, "", json!({})).await;
    assert_eq!((&l[0]["numero"], &l[1]), (&json!(7), &Value::Null));
    let (_, l) = e.demande(Method::GET, "?fermees=true", json!({})).await;
    assert_eq!(l.as_array().unwrap().len(), 2);

    let branches = format!("GET {DEPOT}/branches?per_page=100&page=1");
    let noms = json!([{ "name": "autre" }, { "name": "main" }]);
    faux.dire(&branches, 200, noms);
    let bases = e.github(Method::GET, "/ada/appli/bases", json!({})).await;
    assert_eq!(bases, (200, json!(["main", "autre"])));

    let corps =
        json!({ "titre": " Ajoute b ", "corps": "Voilà.\n", "de": "feat/b", "vers": "main" });
    faux.dire(&format!("POST {DEPOT}/pulls"), 201, demande(7));
    let (statut, neuve) = e.demande(Method::POST, "", corps).await;
    assert_eq!((statut, &neuve["numero"]), (200, &json!(7)));
    let envoye = json!({ "title": "Ajoute b", "body": "Voilà.", "head": "feat/b", "base": "main", "draft": false });
    assert_eq!(faux.gestes(), [(format!("POST {DEPOT}/pulls"), envoye)]);
    let sans = json!({ "titre": " ", "de": "feat/b", "vers": "main" });
    let sans = e.demande(Method::POST, "", sans).await;
    assert_eq!(sans, (400, json!("Donne un titre à la demande.")));

    let (statut, d) = e.demande(Method::GET, "/7", json!({})).await;
    assert_eq!(statut, 200, "{d}");
    assert_eq!(
        d,
        json!({
            "numero": 7, "titre": "Ajoute b", "auteur": "ada", "etat": "ouverte", "brouillon": false,
            "de": "feat/b", "vers": "main", "ailleurs": false, "quand": "2026-12-28T10:00:00Z",
            "adresse": "https://github.com/ada/appli/pull/7", "corps": "Voilà.", "tete": "t1", "base": "b1",
            "moi": true, "droit": true, "fusion": "clean", "methodes": ["merge", "squash"], "effaceSeul": false,
            "plus": 3, "moins": 1, "commits": 2, "fichiersEnTout": 1,
            "fichiers": [{ "chemin": "src/é b.rs", "genre": "modifie", "de": null, "plus": 3, "moins": 1, "plages": [[1, 4]] }],
            "tests": [
                { "id": 5, "nom": "essais", "issue": "echoue", "dit": "", "adresse": "" },
                { "id": null, "nom": "autre", "issue": "reussi", "dit": "", "adresse": "" },
            ],
            "testsCaches": null,
            "fils": [{ "id": "F1", "chemin": "src/é b.rs", "ligne": 2, "debut": null, "avant": false, "regle": false,
                "mots": [{ "auteur": "lou", "texte": "Pourquoi ?", "quand": "2026-12-28", "avis": null }] }],
            "conversation": [], "tronque": false,
        })
    );
    // Un nom que GitHub ne connaît pas ne part pas.
    let ailleurs = e
        .github(Method::GET, "/ada/a%20b/demandes", json!({}))
        .await;
    assert_eq!(ailleurs.0, 400);
}

#[tokio::test]
async fn long_lists_are_read_up_to_three_pages() {
    let (e, faux) = relie().await;
    let mots = |n: usize| -> Value {
        let un = json!({ "user": { "login": "lou" }, "body": "mot", "created_at": "2026" });
        vec![un; n].into()
    };
    let page = |p: usize, n: usize| {
        let quoi = format!("GET {DEPOT}/issues/7/comments?per_page=100&page={p}");
        faux.dire(&quoi, 200, mots(n));
    };
    let lire = async || {
        let (_, d) = e.demande(Method::GET, "/7", json!({})).await;
        let n = d["conversation"].as_array().unwrap().len();
        (n, d["tronque"].as_bool().unwrap())
    };
    page(1, 100);
    page(2, 99);
    assert_eq!(lire().await, (199, false));
    page(2, 100);
    page(3, 100);
    assert_eq!(lire().await, (300, true));
    // Une seule liste coupée suffit : ici les remarques, puis les avis.
    page(1, 0);
    let fils = |suite: bool| {
        let fils = json!({ "pageInfo": { "hasNextPage": suite }, "nodes": [] });
        let d = json!({ "repository": { "pullRequest": { "reviewThreads": fils } } });
        faux.dire("POST /graphql", 200, json!({ "data": d }));
    };
    fils(true);
    assert_eq!(lire().await, (0, true));
    fils(false);
    assert_eq!(lire().await, (0, false));
    for p in 1..=3 {
        let quoi = format!("GET {DEPOT}/pulls/7/reviews?per_page=100&page={p}");
        faux.dire(&quoi, 200, mots(100));
    }
    assert_eq!(lire().await, (300, true));
}

#[tokio::test]
async fn tests_are_read_even_without_the_right_to_checks() {
    let (e, faux) = relie().await;
    let verifications = format!("GET {DEPOT}/commits/t1/check-runs?per_page=100&page=1");
    let refus = json!({ "message": "Resource not accessible by personal access token" });
    faux.dire(&verifications, 403, refus.clone());
    let runs = format!("GET {DEPOT}/actions/runs?head_sha=t1&per_page=50");
    faux.dire(&runs, 200, json!({ "workflow_runs": [{ "id": 9 }] }));
    let jobs = format!("GET {DEPOT}/actions/runs/9/jobs?per_page=100&page=1");
    let job = json!({ "id": 5, "name": "essais", "status": "in_progress", "conclusion": null });
    faux.dire(&jobs, 200, json!({ "jobs": [job] }));
    let (_, d) = e.demande(Method::GET, "/7", json!({})).await;
    let vus = |d: &Value| {
        let l = d["tests"].as_array().unwrap().iter();
        l.map(|t| format!("{} {}", t["nom"], t["issue"]))
            .collect::<Vec<_>>()
    };
    assert_eq!(vus(&d), [r#""essais" "attente""#, r#""autre" "reussi""#]);
    assert_eq!(d["testsCaches"], Value::Null);

    faux.dire(&runs, 403, refus);
    let (_, d) = e.demande(Method::GET, "/7", json!({})).await;
    assert_eq!(vus(&d), [r#""autre" "reussi""#]);
    assert!(
        d["testsCaches"]
            .as_str()
            .unwrap()
            .contains("n'a pas ce droit")
    );
    // Une panne n'est pas un manque de droit : elle se dit telle quelle.
    faux.dire(&verifications, 500, json!({}));
    let (_, d) = e.demande(Method::GET, "/7", json!({})).await;
    assert!(d["testsCaches"].as_str().unwrap().contains("panne"));

    let journal = format!("GET {DEPOT}/actions/jobs/5/logs");
    faux.dire(
        &journal,
        200,
        json!(
            "2026-12-28T10:00:00.0Z raté\n2026-12-28T10:00:01.0Z ##[error]Sorti avec 1.\nménage\n"
        ),
    );
    let j = e
        .github(Method::GET, "/ada/appli/tests/5/journal", json!({}))
        .await;
    assert_eq!(j, (200, json!("raté\nSorti avec 1.")));
}

#[tokio::test]
async fn a_file_is_shown_before_and_after() {
    let (e, faux) = relie().await;
    let contenu = |chemin: &str, commit: &str, texte: Value| {
        let quoi = format!("GET {DEPOT}/contents/{chemin}?ref={commit}");
        faux.dire(&quoi, 200, texte);
    };
    contenu("src/%C3%A9%20b.rs", "b1", json!("avant\n"));
    contenu("src/%C3%A9%20b.rs", "t1", json!("après\n"));
    contenu("vieux.rs", "b1", json!("vieux\n"));
    contenu("neuf.rs", "t1", json!("neuf\n"));
    let lire = |q: &str| {
        let suite = format!("/7/fichier?base=b1&tete=t1&{q}");
        let e = &e;
        async move { e.demande(Method::GET, &suite, json!({})).await }
    };
    let paire = |a: Value, b: Value| (200, json!({ "avant": a, "apres": b, "garde": true }));
    assert_eq!(
        lire("chemin=src/%C3%A9%20b.rs").await,
        paire(json!("avant\n"), json!("après\n"))
    );
    assert_eq!(
        lire("chemin=neuf.rs&de=vieux.rs").await,
        paire(json!("vieux\n"), json!("neuf\n"))
    );
    assert_eq!(
        lire("chemin=neuf.rs").await,
        paire(Value::Null, json!("neuf\n"))
    );
    assert_eq!(lire("chemin=rien.rs").await.0, 404);
    let quoi = format!("GET {DEPOT}/contents/neuf.rs?ref=b1");
    faux.dire(&quoi, 500, json!({}));
    assert_eq!(lire("chemin=neuf.rs").await.0, 502, "une panne se dit");
}

#[tokio::test]
async fn a_review_leaves_with_its_remarks() {
    let (e, faux) = relie().await;
    let avis = format!("POST {DEPOT}/pulls/7/reviews");
    let mot = format!("POST {DEPOT}/issues/7/comments");
    faux.dire(&avis, 200, json!({}));
    faux.dire(&mot, 201, json!({}));
    let relire = |corps: Value| e.demande(Method::POST, "/7/relecture", corps);
    let remarques = json!([
        { "chemin": "a.rs", "de": 2, "a": 4, "texte": " Plus simple ? " },
        { "chemin": "a.rs", "de": 9, "a": 9, "texte": "Faute" },
    ]);
    let r = relire(json!({ "verdict": "changements", "texte": "À revoir", "tete": "t1", "remarques": remarques })).await;
    assert_eq!(r.0, 204, "{r:?}");
    let r = relire(json!({ "verdict": "approuver", "tete": "t1" })).await;
    assert_eq!(r.0, 204, "{r:?}");
    let une = json!([{ "chemin": "a.rs", "de": 1, "a": 1, "texte": "Oui" }]);
    let r = relire(json!({ "verdict": "commenter", "tete": "t1", "remarques": une })).await;
    assert_eq!(r.0, 204, "{r:?}");
    let r = relire(json!({ "verdict": "commenter", "texte": " Merci ", "tete": "t1" })).await;
    assert_eq!(r.0, 204, "{r:?}");
    let ligne = |n: u64, t: &str| json!({ "path": "a.rs", "line": n, "side": "RIGHT", "body": t });
    let mut plusieurs = ligne(4, "Plus simple ?");
    plusieurs["start_line"] = json!(2);
    plusieurs["start_side"] = json!("RIGHT");
    assert_eq!(
        faux.gestes(),
        [
            (
                avis.clone(),
                json!({ "commit_id": "t1", "event": "REQUEST_CHANGES", "body": "À revoir", "comments": [plusieurs, ligne(9, "Faute")] })
            ),
            (
                avis.clone(),
                json!({ "commit_id": "t1", "event": "APPROVE", "comments": [] })
            ),
            (
                avis.clone(),
                json!({ "commit_id": "t1", "event": "COMMENT", "comments": [ligne(1, "Oui")] })
            ),
            (mot, json!({ "body": "Merci" })),
        ]
    );
    let r = relire(json!({ "verdict": "commenter", "texte": " ", "tete": "t1" })).await;
    assert_eq!(r, (400, json!("Écris un mot, ou commente des lignes.")));
    let r = relire(json!({ "verdict": "changements", "tete": "t1", "remarques": une })).await;
    assert_eq!(r, (400, json!("Dis en un mot ce qui doit changer.")));
    assert_eq!(faux.gestes(), []);
    let refus = json!({ "message": "Unprocessable Entity", "errors": ["Can not approve your own pull request"] });
    faux.dire(&avis, 422, refus);
    let r = relire(json!({ "verdict": "approuver", "tete": "t1" })).await;
    assert!(dit(&r).contains("Can not approve your own"), "{r:?}");
}

#[tokio::test]
async fn a_thread_is_answered_and_settled() {
    let (e, faux) = relie().await;
    faux.dire("POST /graphql", 200, json!({ "data": {} }));
    let fil = |geste: &str, corps: Value| {
        let suite = format!("/ada/appli/fils/F1/{geste}");
        let e = &e;
        async move { e.github(Method::POST, &suite, corps).await }
    };
    assert_eq!(fil("repondre", json!({ "texte": " Fait. " })).await.0, 204);
    assert_eq!(fil("regler", json!({ "regle": true })).await.0, 204);
    assert_eq!(fil("regler", json!({ "regle": false })).await.0, 204);
    assert_eq!(e.demande(Method::POST, "/7/prete", json!({})).await.0, 204);
    let gestes = faux.gestes();
    let vus: Vec<_> = gestes
        .iter()
        .map(|(_, c)| {
            let q = c["query"].as_str().unwrap();
            let geste = q.split("{ ").nth(1).unwrap().split('(').next().unwrap();
            (geste.to_string(), c["variables"].clone())
        })
        .collect();
    let id = json!({ "id": "F1" });
    assert_eq!(
        vus,
        [
            (
                "addPullRequestReviewThreadReply".to_string(),
                json!({ "id": "F1", "texte": "Fait." })
            ),
            ("resolveReviewThread".into(), id.clone()),
            ("unresolveReviewThread".into(), id),
            (
                "markPullRequestReadyForReview".into(),
                json!({ "id": "PR_7" })
            ),
        ]
    );
    let r = fil("repondre", json!({ "texte": " " })).await;
    assert_eq!(r, (400, json!("Écris une réponse.")));
    // GraphQL répond 200 même quand il refuse.
    faux.dire(
        "POST /graphql",
        200,
        json!({ "data": null, "errors": [{ "message": "Must have write access" }] }),
    );
    let r = fil("regler", json!({ "regle": true })).await;
    assert_eq!(r, (409, json!("GitHub refuse : Must have write access")));
}

#[tokio::test]
async fn a_refusal_to_change_branch_is_told() {
    let (e, _) = relie().await;
    let aller = |nom: &str| {
        let corps = json!({ "nom": nom });
        let e = &e;
        async move { e.demande(Method::POST, "/7/branche", corps).await }
    };
    let faux_nom = aller("-x").await;
    assert_eq!(
        faux_nom,
        (409, json!("« -x » n'est pas un nom de branche."))
    );
    assert_eq!(aller("feat/b").await.0, 409, "le projet n'a pas de dépôt");
}

#[tokio::test]
async fn a_request_is_merged_as_it_was_read_or_closed() {
    let (e, faux) = relie().await;
    let fusion = format!("PUT {DEPOT}/pulls/7/merge");
    let branche = format!("DELETE {DEPOT}/git/refs/heads/feat/b");
    faux.dire(&fusion, 200, json!({ "merged": true }));
    faux.dire(&branche, 204, json!(""));
    let fusionner = |corps: Value| e.demande(Method::POST, "/7/fusionner", corps);
    let garder = json!({ "methode": "squash", "tete": "t1" });
    assert_eq!(
        fusionner(garder.clone()).await,
        (200, json!({ "avis": null }))
    );
    let envoye = json!({ "merge_method": "squash", "sha": "t1" });
    assert_eq!(faux.gestes(), [(fusion.clone(), envoye)]);

    let effacer = json!({ "methode": "merge", "tete": "t1", "effacerBranche": true });
    assert_eq!(
        fusionner(effacer.clone()).await,
        (200, json!({ "avis": null }))
    );
    let gestes = faux.gestes();
    assert_eq!(gestes[1].0, branche);

    // La branche d'une copie n'est pas à nous.
    let mut ailleurs = demande(7);
    ailleurs["head"]["repo"]["full_name"] = json!("lou/appli");
    faux.dire(&format!("GET {DEPOT}/pulls/7"), 200, ailleurs);
    assert_eq!(
        fusionner(effacer.clone()).await,
        (200, json!({ "avis": null }))
    );
    assert_eq!(faux.gestes().len(), 1);
    // La fusion faite, ce qui suit ne la fait plus échouer.
    faux.dire(&format!("GET {DEPOT}/pulls/7"), 200, demande(7));
    faux.dire(
        &branche,
        422,
        json!({ "message": "Reference does not exist" }),
    );
    let (statut, r) = fusionner(effacer.clone()).await;
    assert_eq!(statut, 200);
    assert_eq!(
        r["avis"],
        "La branche reste sur GitHub. GitHub refuse : Reference does not exist"
    );
    faux.dire(&format!("GET {DEPOT}/pulls/7"), 500, json!({}));
    let (_, r) = fusionner(effacer).await;
    assert!(r["avis"].as_str().unwrap().contains("panne"));

    faux.gestes();
    faux.dire(
        &fusion,
        409,
        json!({ "message": "Head branch was modified" }),
    );
    let r = fusionner(garder.clone()).await;
    assert_eq!(r, (409, json!("GitHub refuse : Head branch was modified")));

    let etat = format!("PATCH {DEPOT}/pulls/7");
    faux.dire(&etat, 200, demande(7));
    faux.gestes();
    for (fermee, mot) in [(true, "closed"), (false, "open")] {
        let r = e.demande(Method::POST, "/7/fermer", json!({ "fermee": fermee }));
        assert_eq!(r.await.0, 204);
        assert_eq!(faux.gestes(), [(etat.clone(), json!({ "state": mot }))]);
    }

    let neuf = format!("PUT {DEPOT}/pulls/7/update-branch");
    faux.dire(&neuf, 202, json!({}));
    let r = e.demande(Method::POST, "/7/mettre-a-jour", json!({ "tete": "t1" }));
    assert_eq!(r.await.0, 204);
    assert_eq!(
        faux.gestes(),
        [(neuf, json!({ "expected_head_sha": "t1" }))]
    );

    // Un projet archivé se lit, sans plus rien faire.
    e.state
        .store()
        .update_project(&e.project, |p| p.archived = true)
        .unwrap();
    assert_eq!(fusionner(garder).await.0, 403);
    assert_eq!(faux.gestes(), []);
}
