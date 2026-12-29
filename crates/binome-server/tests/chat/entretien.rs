//! L'entretien de Binome (`docs/entretien.md`), par l'API : la place qu'il
//! prend, ce qui se nettoie et ce qui reste.

use binome_store::coffre::Trousseau as _;
use reqwest::Method;

use std::sync::Arc;

use binome_server::{Construction, Journal, Sources};
use binome_store::settings::UpdateCheck;
use time::OffsetDateTime;

use super::*;

impl Env {
    async fn poste_disque(&self, cle: &str) -> Value {
        let (statut, v) = self.appel_api(Method::GET, "/api/place", json!({})).await;
        assert_eq!(statut, 200, "{v}");
        let postes = v["postes"].as_array().unwrap();
        postes.iter().find(|p| p["cle"] == cle).unwrap().clone()
    }

    async fn lignes(&self, cle: &str) -> Vec<Value> {
        self.poste_disque(cle).await["lignes"]
            .as_array()
            .unwrap()
            .clone()
    }

    async fn nettoyer(&self, cle: &str) -> (u16, Value) {
        let corps = json!({ "cle": cle });
        self.appel_api(Method::POST, "/api/place/nettoyer", corps)
            .await
    }

    /// Nettoie dès que plus rien ne travaille : le second agent finit parfois
    /// après, et une compilation d'un autre essai retient les siennes.
    async fn nettoyer_au_repos(&self, cle: &str) -> (u16, Value) {
        let mut fait = self.nettoyer(cle).await;
        for _ in 0..200 {
            if fait.0 == 200 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            fait = self.nettoyer(cle).await;
        }
        fait
    }

    fn conteneurs(&self, reste: &str) -> PathBuf {
        self.data.path().join(".conteneurs").join(reste)
    }

    /// Un fichier de `octets` octets, avec ses dossiers.
    fn poser(&self, chemin: &Path, octets: usize) {
        std::fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        std::fs::write(chemin, vec![7u8; octets]).unwrap();
    }
}

#[tokio::test]
async fn the_disk_says_what_binome_takes() {
    let e = env(two_agents()).await;
    let (statut, v) = e.appel_api(Method::GET, "/api/place", json!({})).await;
    assert_eq!(statut, 200);
    let cles: Vec<_> = v["postes"].as_array().unwrap().iter().collect();
    let cles: Vec<_> = cles.iter().map(|p| p["cle"].as_str().unwrap()).collect();
    assert_eq!(
        cles,
        [
            "images",
            "modeles",
            "compilations",
            "corbeille",
            "sauvegardes",
            "versions",
            "pieces"
        ]
    );
    let (libre, taille) = (v["libre"].as_u64().unwrap(), v["taille"].as_u64().unwrap());
    assert!(0 < libre && libre < taille);
    // Une clé inconnue, une ligne disparue : rien ne bouge.
    assert_eq!(e.nettoyer("projets:tout").await.0, 404);
    let (statut, v) = e.nettoyer("corbeille:rien").await;
    assert_eq!(statut, 409);
    assert!(v.to_string().contains("n'est plus là"), "{v}");
}

#[tokio::test]
async fn only_the_images_of_binome_are_listed_and_a_used_one_stays() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let (libre, prise) = (
        "localhost/binome-codex:0123456789ab",
        "localhost/binome-opencode:ba9876543210",
    );
    std::fs::write(
        e.bin.path().join("images"),
        format!("{libre} 1200\n{prise} 800\ndocker.io/library/node:22 5000\nlocalhost/binome-perso:latest 9\n"),
    )
    .unwrap();
    std::fs::write(e.bin.path().join("images-prises"), format!("{prise}\n")).unwrap();
    let p = e.poste_disque("images").await;
    assert_eq!(p["octets"], 2000);
    let l = p["lignes"].as_array().unwrap();
    assert_eq!(l.len(), 2, "{l:?}");
    assert_eq!(l[0]["cle"], format!("images:podman:{libre}"));
    assert!(l[0].get("sert").is_none() && l[1]["sert"].is_string());
    assert_eq!(e.nettoyer(&format!("images:podman:{prise}")).await.0, 409);
    let autre = "images:podman:docker.io/library/node:22";
    assert_eq!(e.nettoyer(autre).await.0, 409, "elle n'est pas à Binome");
    let fait = e.nettoyer(&format!("images:podman:{libre}")).await;
    assert_eq!(fait, (200, json!({ "rendus": 1200 })));
    let restent = std::fs::read_to_string(e.bin.path().join("images")).unwrap();
    assert!(!restent.contains(libre) && restent.contains(prise) && restent.contains("node:22"));
}

#[tokio::test]
async fn a_project_at_work_keeps_its_caches() {
    let e = env(two_agents()).await;
    let home = e.conteneurs(&format!("rust/{}/home", e.project));
    let module = e.conteneurs(&format!("rust/{}/modules/m.wasm", e.project));
    let cache = e.conteneurs(&format!("caches/{}", e.project));
    e.poser(&home.join("crate"), 3000);
    e.poser(&module, 10);
    e.poser(&cache.join("npm/x"), 2000);
    e.poser(&e.conteneurs("rust/disparu/modules/m.wasm"), 10);
    let mut c = e.join("Maître").await;
    c.say("sois lent").await;
    c.expect("au travail", |v| v["type"] == "chunk").await;
    let cle = format!("compilations:rust:{}", e.project);
    let (statut, v) = e.nettoyer(&cle).await;
    assert_eq!(statut, 409);
    assert!(v.to_string().contains("travaille"), "{v}");
    assert!(home.exists());

    c.send(json!({ "type": "stop" })).await;
    c.expect("au repos", is_state("a1", "idle")).await;
    let l = e.lignes("compilations").await;
    let noms: Vec<_> = l.iter().map(|l| (&l["nom"], &l["detail"])).collect();
    assert_eq!(noms.len(), 3, "{l:?}");
    assert!(noms.contains(&(&json!("Projet supprimé"), &json!("Rust"))));
    assert!(noms.contains(&(&json!("Projet test"), &json!("recettes"))));
    let fait = e.nettoyer_au_repos(&cle).await;
    assert_eq!(fait.0, 200, "{fait:?}");
    assert!(!home.exists() && module.exists(), "les modules restent");
    let caches = format!("compilations:recettes:{}", e.project);
    assert_eq!(e.nettoyer_au_repos(&caches).await.0, 200);
    assert!(!cache.exists());
    let disparu = e.nettoyer_au_repos("compilations:rust:disparu").await;
    assert_eq!(disparu.0, 200, "{disparu:?}");
    assert!(!e.conteneurs("rust/disparu").exists());
    assert!(e.lignes("compilations").await.is_empty());
}

#[tokio::test]
async fn a_project_of_the_trash_goes_with_its_secrets() {
    let e = env(two_agents()).await;
    let vault = e.memory_vault();
    let corps = json!({ "project": e.project, "name": "JETON", "value": "valeur-secrete" });
    assert_eq!(e.secrets(Method::PUT, corps).await.0, 200);
    let cle = format!("projet/{}/JETON", e.project);
    assert!(vault.read(&cle).unwrap().is_some());
    e.state.store().trash_project(&e.project).unwrap();
    let l = e.lignes("corbeille").await;
    assert_eq!(l.len(), 1);
    assert_eq!(l[0]["nom"], "Projet test");
    assert!(l[0]["octets"].as_u64().unwrap() > 0);
    assert_eq!(e.nettoyer(l[0]["cle"].as_str().unwrap()).await.0, 200);
    assert!(e.lignes("corbeille").await.is_empty());
    assert_eq!(vault.read(&cle), Ok(None));
}

#[tokio::test]
async fn versions_are_forgotten_and_the_files_stay() {
    let e = env(two_agents()).await;
    assert!(
        e.lignes("versions").await.is_empty(),
        "regarder ne crée rien"
    );
    e.ecrire_fichier("a.txt", "un\n");
    let mut c = e.join("Maître").await;
    c.say("code:ecrit a.txt deux\\n").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    assert_eq!(e.versions().await.len(), 1);
    let l = e.lignes("versions").await;
    assert_eq!(l[0]["detail"], "1 version");
    let cle = format!("versions:{}", e.project);
    let fait = e.nettoyer_au_repos(&cle).await;
    assert_eq!(fait.0, 200, "{fait:?}");
    assert!(e.versions().await.is_empty());
    assert_eq!(e.lu("a.txt").unwrap(), "deux\n");
    assert_eq!(e.nettoyer(&cle).await.0, 409, "plus rien à retirer");
}

/// Un faux registre npm et un faux GitHub, sur ce PC : `reponses` donne le
/// corps de chaque chemin, le reste n'existe pas. Rend aussi les demandes.
async fn faux_internet(
    reponses: &[(&str, Value)],
) -> (Sources, Arc<std::sync::Mutex<Vec<String>>>) {
    let table: std::collections::HashMap<String, Value> = reponses
        .iter()
        .map(|(c, v)| (c.to_string(), v.clone()))
        .collect();
    let vues = Arc::new(std::sync::Mutex::new(Vec::new()));
    let notees = vues.clone();
    let repondre = move |r: axum::extract::Request| {
        let entetes = r.headers();
        let agent = entetes["user-agent"].to_str().unwrap().to_string();
        // Rien d'autre que la demande : ni jeton, ni cookie, ni corps.
        let connus = ["host", "user-agent", "accept"];
        assert!(entetes.keys().all(|n| connus.contains(&n.as_str())));
        notees.lock().unwrap().push(format!("{agent} {}", r.uri()));
        let corps = table.get(r.uri().path()).cloned();
        async move {
            match corps {
                Some(Value::Null) => (axum::http::StatusCode::BAD_GATEWAY, String::new()),
                Some(v) => (axum::http::StatusCode::OK, v.to_string()),
                None => (axum::http::StatusCode::NOT_FOUND, String::new()),
            }
        }
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = axum::Router::new().fallback(repondre);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let sources = Sources {
        npm: format!("{base}/npm"),
        github: format!("{base}/gh"),
        plugins: format!("{base}/plugins"),
    };
    (sources, vues)
}

fn construit(commit: &str) -> Construction {
    Construction {
        commit: commit.into(),
        date: "2026-12-01T00:00:00Z".into(),
        sources: PathBuf::new(),
    }
}

fn commits(shas: &[&str]) -> Value {
    let un = |sha: &&str| json!({ "sha": sha, "commit": { "committer": { "date": "2026-12-20T00:00:00Z" } } });
    shas.iter().map(un).collect()
}

impl Env {
    async fn maj(&self) -> Value {
        self.appel_api(Method::GET, "/api/mises-a-jour", json!({}))
            .await
            .1
    }

    /// Les lignes de la cloche sur Binome lui-même.
    async fn cloche(&self) -> Vec<String> {
        let v = self
            .appel_api(Method::GET, "/api/notifications", json!({}))
            .await
            .1;
        let tous = v.as_array().unwrap();
        let binome = tous.iter().find(|p| p["id"] == "binome");
        let lignes = binome.map_or(vec![], |b| b["attentes"].as_array().unwrap().clone());
        assert!(
            lignes
                .iter()
                .all(|l| l["ou"] == json!({ "t": "reglage", "id": "Mises à jour" }))
        );
        lignes
            .iter()
            .map(|l| l["texte"].as_str().unwrap().into())
            .collect()
    }
}

#[tokio::test]
async fn newer_versions_are_told_and_never_installed() {
    let e = env(two_agents()).await;
    let (sources, vues) = faux_internet(&[
        (
            "/gh/repos/fnyaker/binome/commits",
            commits(&["neuf", "vieux"]),
        ),
        ("/npm/opencode-ai/latest", json!({ "version": "99.0.0" })),
        (
            "/npm/@openai/codex/latest",
            json!({ "version": "1; rm -rf /" }),
        ),
        ("/npm/pi-acp/latest", Value::Null),
    ])
    .await;
    e.state.suivre_mises_a_jour(construit("vieux"), sources);
    let avant = e.maj().await;
    assert_eq!(avant["quand"], Value::Null);
    assert_eq!(avant["binome"]["etat"], "inconnu");
    assert!(e.cloche().await.is_empty());

    let (statut, v) = e
        .appel_api(Method::POST, "/api/mises-a-jour/verifier", json!({}))
        .await;
    assert_eq!(statut, 200, "{v}");
    assert_eq!(v["binome"]["etat"], "nouvelle");
    assert_eq!(
        v["binome"]["texte"],
        "1 changement plus récent sur la branche main."
    );
    assert_eq!(v["binome"]["commit"], "vieux");
    let marche = v["binome"]["marche"].as_array().unwrap();
    assert_eq!(marche[0], "git pull");
    let h = &v["harness"][0];
    assert_eq!(
        (&h["id"], &h["paquets"][0]["derniere"]),
        (&json!("opencode"), &json!("99.0.0"))
    );
    assert_eq!(h["paquets"][0]["nouvelle"], true);
    let erreurs = v["erreurs"].to_string();
    assert!(erreurs.contains("a répondu 502 (pi-acp)"), "{erreurs}");
    assert!(
        erreurs.contains("ne donne pas de version") && erreurs.contains("@openai/codex"),
        "{erreurs}"
    );
    // Rien n'a changé tout seul.
    assert_eq!(e.state.agents().versions().await.len(), 0);
    let dites = [
        "Une version plus récente de Binome existe.",
        "Une version plus récente de opencode existe.",
    ];
    assert_eq!(e.cloche().await, dites);

    // Chez tout le monde les mêmes demandes : ni ce qui tourne, ni ce qui sert.
    let vues = vues.lock().unwrap().clone();
    assert_eq!(vues.len(), 3 + binome_agents::versions::paquets().len());
    assert!(
        vues.iter()
            .all(|v| v.starts_with("binome /") && !v.contains("vieux")),
        "{vues:?}"
    );
}

#[tokio::test]
async fn a_harness_moves_on_only_when_the_human_says_so() {
    let e = env(two_agents()).await;
    let (sources, _) =
        faux_internet(&[("/npm/opencode-ai/latest", json!({ "version": "99.0.0" }))]).await;
    e.state.suivre_mises_a_jour(construit("a"), sources);
    let route = "/api/mises-a-jour/harness/opencode";
    let choix = |v: &str| json!({ "versions": { "opencode-ai": v } });
    let (statut, _) = e.appel_api(Method::PUT, route, choix("99.0.0")).await;
    assert_eq!(statut, 400, "pas encore vue");
    e.appel_api(Method::POST, "/api/mises-a-jour/verifier", json!({}))
        .await;
    let (statut, v) = e.appel_api(Method::PUT, route, choix("99.0.0")).await;
    assert_eq!(statut, 200, "{v}");
    let p = &v["harness"][0]["paquets"][0];
    assert_eq!(
        (&p["version"], &p["nouvelle"]),
        (&json!("99.0.0"), &json!(false))
    );
    assert_eq!(e.state.agents().versions().await["opencode-ai"], "99.0.0");
    assert!(e.cloche().await.is_empty());

    // Une page restée ouverte n'efface pas ce choix, et n'en pose pas un autre.
    let mut s = e.appel_api(Method::GET, "/api/settings", json!({})).await.1;
    s["harnessVersions"] = json!({ "opencode-ai": "1.0.0" });
    let (statut, s) = e.appel_api(Method::PUT, "/api/settings", s).await;
    assert_eq!(
        (statut, &s["harnessVersions"]["opencode-ai"]),
        (200, &json!("99.0.0"))
    );

    let origine = p["origine"].as_str().unwrap();
    assert_eq!(e.appel_api(Method::PUT, route, choix(origine)).await.0, 200);
    assert!(e.state.agents().versions().await.is_empty());
    let inconnu = "/api/mises-a-jour/harness/rien";
    assert_eq!(
        e.appel_api(Method::PUT, inconnu, choix("1.0.0")).await.0,
        404
    );
}

#[tokio::test]
async fn the_daily_check_obeys_its_setting() {
    let e = env(two_agents()).await;
    let (sources, vues) =
        faux_internet(&[("/npm/opencode-ai/latest", json!({ "version": "1.0.0" }))]).await;
    e.state.suivre_mises_a_jour(construit("a"), sources);
    let mut s = e.state.store().settings().unwrap();
    assert_eq!(s.update_check, UpdateCheck::Daily);
    s.update_check = UpdateCheck::Manual;
    e.state.store().save_settings(&s).unwrap();
    let la = OffsetDateTime::now_utc();
    let demandes = || vues.lock().unwrap().len();
    e.state.mises_a_jour_dues(la).await;
    assert_eq!(demandes(), 0);
    s.update_check = UpdateCheck::Daily;
    e.state.store().save_settings(&s).unwrap();
    e.state.mises_a_jour_dues(la).await;
    let une = demandes();
    assert!(une > 0);
    e.state
        .mises_a_jour_dues(la + time::Duration::hours(23))
        .await;
    assert_eq!(demandes(), une, "une fois par jour");
    e.state
        .mises_a_jour_dues(la + time::Duration::hours(24))
        .await;
    assert_eq!(demandes(), 2 * une);
}

#[tokio::test]
async fn the_first_check_starts_alone() {
    let e = env(two_agents()).await;
    let (sources, vues) = faux_internet(&[]).await;
    e.state.suivre_mises_a_jour(construit("a"), sources);
    e.state
        .planifier_mises_a_jour(Duration::ZERO, Duration::from_secs(3600));
    for _ in 0..200 {
        if !vues.lock().unwrap().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("aucune vérification n'est partie");
}

#[tokio::test]
async fn without_internet_what_was_known_stays() {
    let e = env(two_agents()).await;
    let (_, v) = e
        .appel_api(Method::POST, "/api/mises-a-jour/verifier", json!({}))
        .await;
    assert!(
        v["erreurs"][0].as_str().unwrap().contains("ne sait pas où"),
        "{v}"
    );
    let (sources, _) =
        faux_internet(&[("/npm/opencode-ai/latest", json!({ "version": "99.0.0" }))]).await;
    e.state.suivre_mises_a_jour(construit("a"), sources);
    let (_, avant) = e
        .appel_api(Method::POST, "/api/mises-a-jour/verifier", json!({}))
        .await;
    // Personne n'écoute là.
    let sourd = Sources {
        npm: "http://127.0.0.1:1".into(),
        github: "http://127.0.0.1:1".into(),
        plugins: String::new(),
    };
    e.state.suivre_mises_a_jour(construit("a"), sourd);
    let (statut, v) = e
        .appel_api(Method::POST, "/api/mises-a-jour/verifier", json!({}))
        .await;
    assert_eq!(statut, 200);
    assert_eq!(
        (&v["quand"], &v["harness"]),
        (&avant["quand"], &avant["harness"])
    );
    let erreurs = v["erreurs"].as_array().unwrap();
    assert_eq!(erreurs[0], "Le dépôt de Binome (GitHub) ne répond pas.");
    assert_eq!(erreurs.len(), 2, "une phrase par service : {erreurs:?}");

    // Binome en déduit qu'Internet manque, et dit ce qui marche.
    let connexion = async || {
        let r = e.appel_api(Method::GET, "/api/connexion", json!({})).await;
        assert_eq!(r.0, 200);
        r.1
    };
    let c = connexion().await;
    assert_eq!(c["internet"], false);
    let (marche, attend) = (c["marche"].to_string(), c["attend"].to_string());
    assert!(
        marche.contains("Canevas") && !marche.contains("Modèles locaux"),
        "{marche}"
    );
    assert!(attend.contains("Réponses de opencode\""), "{attend}");
    // Un seul service qui répond, même mal, suffit à lever le doute.
    let (presque, _) = faux_internet(&[("/npm/pi-acp/latest", Value::Null)]).await;
    let github = "http://127.0.0.1:1".into();
    e.state
        .suivre_mises_a_jour(construit("a"), Sources { github, ..presque });
    e.appel_api(Method::POST, "/api/mises-a-jour/verifier", json!({}))
        .await;
    let c = connexion().await;
    // Ce PC peut vraiment ne pas avoir de réseau : seule la suite en dépend.
    if std::fs::read_to_string("/proc/net/route").is_ok_and(|r| r.contains("\t00000000\t")) {
        assert_eq!(c, json!({ "internet": true, "marche": [], "attend": [] }));
    }
}

#[tokio::test]
async fn the_technical_log_is_read_without_any_secret() {
    use std::io::Write as _;
    let e = env(two_agents()).await;
    let route = "/api/journal-technique";
    let (_, v) = e.appel_api(Method::GET, route, json!({})).await;
    assert_eq!(v, json!({ "lignes": [], "octets": 0, "coupe": false }));

    let vault = e.memory_vault();
    let journal = Arc::new(Journal::new(e.data.path(), None, 5));
    let dire = |t: &str| (&*journal).write_all(t.as_bytes()).unwrap();
    // Écrit avant que Binome connaisse ce secret d'un projet.
    dire("INFO valeur-du-projet\n");
    e.state.suivre_journal(journal.clone());
    let corps = json!({ "project": e.project, "name": "JETON", "value": "valeur-du-projet" });
    assert_eq!(e.secrets(Method::PUT, corps).await.0, 200);
    let maison = e.home.path().display().to_string();
    dire(&format!("WARN {maison}/x {TOKEN}\n"));
    let (statut, v) = e.appel_api(Method::GET, route, json!({})).await;
    assert_eq!(statut, 200, "{v}");
    assert_eq!(
        v["lignes"],
        json!(["INFO [secret JETON]", "WARN ~/x [secret jeton de Binome]"])
    );
    // Lu une fois, il ne s'écrit même plus.
    dire("INFO valeur-du-projet\n");
    let ecrit = std::fs::read_to_string(e.data.path().join(".journal/moteur.log")).unwrap();
    assert!(ecrit.ends_with("INFO [secret JETON]\n"), "{ecrit}");

    let export = format!("{route}/export");
    let (statut, texte) = e.appel_api(Method::GET, &export, json!({})).await;
    let texte = texte.as_str().unwrap();
    assert_eq!(statut, 200);
    assert!(texte.starts_with("Journal technique de Binome ") && texte.contains("WARN ~/x"));
    assert!(!texte.contains("valeur-du-projet") && !texte.contains(TOKEN));

    // L'écran a les 500 dernières, l'export a tout.
    let vu = async || e.appel_api(Method::GET, route, json!({})).await.1;
    dire(&"INFO ligne\n".repeat(497));
    let v = vu().await;
    assert_eq!(
        (v["lignes"].as_array().unwrap().len(), &v["coupe"]),
        (500, &json!(false)),
        "tout y est encore"
    );
    dire("INFO ligne\n");
    let v = vu().await;
    assert_eq!(
        (v["lignes"].as_array().unwrap().len(), &v["coupe"]),
        (500, &json!(true))
    );

    // Le trousseau ne répond plus : rien ne se montre.
    e.state.set_vault(Arc::new(partage::Verrouille));
    let (statut, v) = e.appel_api(Method::GET, route, json!({})).await;
    assert_eq!(statut, 500, "{v}");
    assert!(v.to_string().contains("trousseau"));
    e.state.set_vault(vault);

    assert_eq!(e.appel_api(Method::DELETE, route, json!({})).await.0, 204);
    assert_eq!(vu().await["lignes"], json!([]));
    // Le réglage s'applique tout de suite.
    dire("INFO encore\n");
    let mut s = e.appel_api(Method::GET, "/api/settings", json!({})).await.1;
    s["journalSize"] = json!(101);
    assert_eq!(
        e.appel_api(Method::PUT, "/api/settings", s.clone()).await.0,
        400
    );
    s["journalSize"] = json!(0);
    s["shortcuts"] = json!({"annuler": ""});
    let (statut, v) = e.appel_api(Method::PUT, "/api/settings", s.clone()).await;
    assert_eq!(statut, 400);
    assert!(v.to_string().contains("raccourci de « annuler »"), "{v}");
    s["shortcuts"] = json!({"annuler": "Alt+Z"});
    assert_eq!(e.appel_api(Method::PUT, "/api/settings", s).await.0, 200);
    let garde = e.appel_api(Method::GET, "/api/settings", json!({})).await.1;
    assert_eq!(garde["shortcuts"], json!({"annuler": "Alt+Z"}));
    dire("INFO éteint\n");
    assert_eq!(vu().await["octets"], 0);
}
