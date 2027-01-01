//! Applications à fenêtre et services (chantier 23c, `docs/apercu.md` § 4 et
//! `docs/services.md`) : le vrai moteur, avec les faux `podman compose` et écran
//! de `web/e2e/harnais`.

use super::fichiers::{is_permission, json_de};
use super::recettes::{etat, sur_le_pc};
use super::reseau::env_value;
use super::securite::app_approval;
use super::*;

/// Une base et un site ; la page est celle du site.
pub(super) const COMPOSE: &str = "services:
  base:
    image: postgres:17
    ports: ['5432']
    volumes: ['donnees:/var/lib/postgresql/data']
  site:
    build: .
    ports: ['8000']
volumes: { donnees: {} }
";

pub(super) async fn conteneurs() -> Env {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    app_approval(&e, "permission", "auto");
    app_approval(&e, "delete", "auto");
    e
}

impl Env {
    pub(super) fn faux(&self, nom: &str) -> String {
        std::fs::read_to_string(self.bin.path().join(nom)).unwrap_or_default()
    }

    pub(super) fn services(&self, compose: &str) {
        self.ecrire_fichier("compose.yaml", compose);
        self.recettes(json!({ "services": { "compose": "compose.yaml", "delai": 20 } }));
    }

    async fn detail(&self, nom: &str) -> Value {
        json_de(
            &self
                .recettes_api("GET", &format!("/{nom}/services"))
                .await
                .1,
        )
    }
}

#[tokio::test]
async fn a_window_is_shown_in_the_preview() {
    let e = conteneurs().await;
    let origine = e.origine_des_cartes().await;
    e.recettes(json!({ "montrer": {
        "commande": "echo ouverte; exec sleep 300", "ecran": true, "recharge": "main"
    }}));
    e.recettes_api("POST", "/montrer/lancer").await;
    let vu = e.attendre_execution("elle démarre", etat("en-cours")).await;
    assert_eq!(
        (&vu["ecran"], &vu["bureau"], &vu["services"]),
        (&json!(true), &json!(false), &json!(false))
    );
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(e.tableau().await["executions"][0]["etat"], "en-cours");
    e.ecrire_fichier("fenetre", "");
    e.attendre_execution("sa fenêtre est là", etat("prete"))
        .await;

    let page = e.page_apercu(&origine, "/").await;
    let csp = page.headers()["content-security-policy"].to_str().unwrap();
    assert!(csp.starts_with("default-src 'none'; script-src 'self'"));
    assert!(page.text().await.unwrap().contains("/ecran.js"));
    let fenetre = || async { e.page_apercu(&origine, "/fenetre").await.text().await };
    assert_eq!(fenetre().await.unwrap(), "true");
    assert_eq!(e.page_apercu(&origine, "/ecran.js").await.status(), 200);
    assert_eq!(e.page_apercu(&origine, "/autre").await.status(), 404);
    // Une page d'ailleurs n'ouvre pas l'écran.
    assert_eq!(e.page_apercu(&origine, "/flux").await.status(), 403);

    // L'agent la voit aussi, sans navigateur.
    let r = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": "capturer_apercu", "arguments": {} } });
    let contenu = e.rpc("a1", r).await["result"]["content"].clone();
    assert_eq!(contenu[0]["text"], "La fenêtre en 640×400.", "{contenu}");
    assert_eq!(contenu[1]["mimeType"], "image/png");
    let liste = e.ok("a1", "lister_recettes", json!({})).await;
    assert!(
        liste.starts_with("- montrer (fenêtre) : echo ouverte") && liste.contains("sa fenêtre"),
        "{liste}"
    );

    // Fermée, l'application tourne toujours ; l'écran le dit.
    std::fs::remove_file(e.travail().join("fenetre")).unwrap();
    for _ in 0..100 {
        if fenetre().await.unwrap() == "false" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(fenetre().await.unwrap(), "false");
    let run = e.faux("moteur.log");
    assert!(
        run.contains(":/run/ecran ") && run.contains("binome-ecran /run/ecran/ecran.sock sh -c"),
        "{run}"
    );
}

#[tokio::test]
async fn the_screen_is_joined_by_its_own_page_only() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let e = conteneurs().await;
    let origine = e.origine_des_cartes().await;
    e.recettes(json!({ "montrer": { "commande": "exec sleep 300", "ecran": true } }));
    e.ecrire_fichier("fenetre", "");
    e.ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
        .await;
    let adresse = e.tableau().await["adresses"]["montrer"].clone();
    let hote = adresse.as_str().unwrap()[7..].trim_end_matches('/');
    let ouvrir = async |o: &str| {
        let mut r = format!("ws://{origine}/flux")
            .into_client_request()
            .unwrap();
        r.headers_mut().insert("host", hote.parse().unwrap());
        r.headers_mut().insert("origin", o.parse().unwrap());
        tokio_tungstenite::connect_async(r).await
    };
    assert!(ouvrir("http://apercu-autre.localhost:1").await.is_err());
    let (mut ws, _) = ouvrir(&format!("http://{hote}")).await.unwrap();
    let dix = Duration::from_secs(10);
    let lu = tokio::time::timeout(dix, ws.next()).await.unwrap();
    assert_eq!(lu.unwrap().unwrap().into_data(), "RFB 003.008\n");
    ws.send(b"RFB 003.008\n".to_vec().into()).await.unwrap();
    let lu = tokio::time::timeout(dix, ws.next()).await.unwrap();
    assert_eq!(lu.unwrap().unwrap().into_data()[..], [1, 1]);
    // L'application s'arrête : l'écran se ferme.
    e.recettes_api("POST", "/montrer/arreter").await;
    let fin = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(Ok(m)) = ws.next().await {
            if m.is_close() {
                break;
            }
        }
    });
    assert!(fin.await.is_ok());
}

#[tokio::test]
async fn an_application_without_a_window_says_why() {
    let e = conteneurs().await;
    let essai = async |commande: &str, delai: u32| {
        e.recettes(json!({ "montrer": { "commande": commande, "ecran": true, "delai": delai } }));
        e.ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
            .await
    };
    let muette = essai("exec sleep 300", 1).await;
    assert!(muette.contains("Aucune fenêtre en 1 s"), "{muette}");
    let partie = essai("echo 'Error: pas de police' >&2; exit 4", 20).await;
    assert!(
        partie.contains("(code 4)") && partie.contains("pas de police"),
        "{partie}"
    );
    // Finie sans erreur, mais sans avoir rien montré.
    essai("echo rien", 20).await;
    assert_eq!(e.tableau().await["executions"][0]["etat"], "echouee");
    e.ecrire_fichier("sans-ecran", "");
    let nue = essai("true", 20).await;
    assert!(
        nue.contains("(code 69)") && nue.contains("tigervnc-standalone-server"),
        "{nue}"
    );
}

#[tokio::test]
async fn a_window_closed_without_an_error_is_not_a_failure() {
    let e = conteneurs().await;
    e.ecrire_fichier("fenetre", "");
    let finir = async |code: u8| {
        let commande = format!("while [ ! -e fermer ]; do sleep 0.1; done; rm fermer; exit {code}");
        e.recettes(
            json!({ "montrer": { "commande": commande, "ecran": true, "recharge": "main" } }),
        );
        let r = e
            .ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
            .await;
        assert!(r.contains("a ouvert sa fenêtre"), "{r}");
        e.ecrire_fichier("fermer", "");
        for _ in 0..200 {
            let etat = e.tableau().await["executions"][0]["etat"].clone();
            if etat != "prete" {
                return etat;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("elle tourne encore");
    };
    assert_eq!(finir(0).await, "arretee");
    assert_eq!(finir(4).await, "echouee");
}

#[tokio::test]
async fn on_the_pc_the_window_goes_to_the_desktop_only_when_asked() {
    let e = sur_le_pc().await;
    e.recettes(json!({ "montrer": { "commande": "exec sleep 300", "ecran": true } }));
    // Coupé : elle passe par l'écran virtuel, que ce PC n'a pas.
    let r = e
        .ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
        .await;
    assert!(!r.contains("bureau"), "{r}");
    e.put_project(json!({ "agents": two_agents(), "graphicApps": "desktop" }))
        .await;
    let r = e
        .ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
        .await;
    assert!(r.contains("est ouverte sur le bureau de l'humain"), "{r}");
    let vu = e.tableau().await["executions"][0].clone();
    assert_eq!(
        (&vu["bureau"], &vu["etat"]),
        (&json!(true), &json!("prete"))
    );
    let rien = e.fails("a1", "capturer_apercu", json!({})).await;
    assert!(rien.contains("sur le bureau de l'humain"), "{rien}");
}

#[tokio::test]
async fn a_dangerous_compose_file_is_refused_whole() {
    let e = conteneurs().await;
    e.services(
        "services: { a: { image: x, privileged: true, network_mode: host, cap_add: [ALL], volumes: ['/etc:/e', '/var/run/docker.sock:/s'] } }",
    );
    let refus = e.fails("a1", "deployer", json!({})).await;
    for attendu in [
        "privileged",
        "network_mode: host",
        "cap_add",
        "« /etc » sort du dossier du projet",
        "docker.sock",
    ] {
        assert!(refus.contains(attendu), "{attendu} : {refus}");
    }
    let vu = e.detail("services").await;
    assert_eq!(vu["detail"], Value::Null);
    assert!(vu["refus"].as_str().unwrap().contains("privileged"));
    // L'humain ne le lance pas non plus.
    e.recettes_api("POST", "/services/lancer").await;
    let rate = e.attendre_execution("refusé", etat("echouee")).await;
    assert!(rate["resume"].as_str().unwrap().contains("cap_add"));
    assert!(!e.faux("moteur.log").contains(" up "));
}

#[tokio::test]
async fn services_take_one_place_for_the_whole_file() {
    let e = conteneurs().await;
    e.services(COMPOSE);
    // Un service compte 0,25 cœur : ici, aucun n'entrera jamais.
    e.offrir(200);
    let refus = e.ok("a1", "deployer", json!({})).await;
    assert!(
        refus.contains("« serveur » offre 0,2 cœurs et 100000 Mo, il en faut 0,25 et 512"),
        "{refus}"
    );
    e.offrir(250);
    let dit = e.ok("a1", "deployer", json!({})).await;
    assert!(dit.starts_with("« services » répond"), "{dit}");
}

#[tokio::test]
async fn services_run_side_by_side_and_show_their_page() {
    let e = conteneurs().await;
    let origine = e.origine_des_cartes().await;
    e.services(COMPOSE);
    let dit = e.ok("a1", "deployer", json!({})).await;
    assert!(dit.starts_with("« services » répond"), "{dit}");
    assert!(
        dit.contains("- base : running (Up 2 seconds)") && dit.contains("- site : running"),
        "{dit}"
    );
    let vu = e.detail("services").await;
    assert_eq!(vu["services"][1]["nom"], "site");
    assert_eq!(vu["services"][1]["fabrique"], true);
    assert_eq!(vu["donnees"], true);
    assert!(
        vu["detail"]
            .as_str()
            .unwrap()
            .starts_with("Services : base (postgres:17), site (fabriqué ici).")
    );
    // Ce que Binome a lancé : ses noms, son étiquette, fermé au réseau.
    let c: Value = serde_json::from_str(&e.faux("composition.json")).unwrap();
    assert_eq!(c["networks"]["default"]["internal"], true);
    assert_eq!(
        c["services"]["site"]["labels"]["fr.binome.projet"],
        e.project
    );
    assert_eq!(c["services"]["site"]["ports"], Value::Null);

    // La page du site, par la passerelle. (Lancée sous « services ».)
    let adresse = e.tableau().await["adresses"]["services"].clone();
    let hote = adresse.as_str().unwrap()[7..].trim_end_matches('/');
    let page = http()
        .get(format!("http://{origine}/a"))
        .header("host", hote);
    let page = page.send().await.unwrap();
    // Le réseau filtré du projet vaut aussi pour la page.
    assert!(page.headers().contains_key("connection-allowlist"));
    let page = page.text().await.unwrap();
    assert!(page.contains("Servie par site:8000, /a"), "{page}");
    let liste = e.ok("a1", "lister_recettes", json!({})).await;
    assert!(liste.contains("- services (services) : "), "{liste}");

    let journal = e
        .ok(
            "a1",
            "lire_journal",
            json!({ "recette": "services", "service": "base" }),
        )
        .await;
    assert!(journal.contains("journal de binome-"), "{journal}");
    let (code, dit) = e
        .recettes_api("GET", "/services/services/site/journal")
        .await;
    assert_eq!(
        (
            code,
            dit.contains("-services-site"),
            dit.contains("attention")
        ),
        (200, true, true),
        "{dit}"
    );
    let (code, dit) = e.recettes_api("GET", "/services/services/x/journal").await;
    assert_eq!((code, dit.contains("n'est pas un service")), (409, true));

    // Relancés, l'ancienne version part d'abord ; arrêtés, il ne reste rien.
    e.ok("a1", "deployer", json!({ "recette": "services" }))
        .await;
    assert_eq!(e.faux("services").lines().count(), 3);
    e.recettes_api("POST", "/services/arreter").await;
    e.attendre_execution("arrêtés", etat("arretee")).await;
    assert_eq!(e.faux("services"), "");
    assert_eq!(e.detail("services").await["services"], json!([]));
    let (_, dit) = e
        .recettes_api("GET", "/services/services/site/journal")
        .await;
    assert_eq!(dit, "site  | prêt avec une image d'ici");
    assert_eq!(e.faux("volumes").lines().count(), 1, "les données restent");
}

#[tokio::test]
async fn services_get_the_project_but_none_of_its_paths() {
    let e = conteneurs().await;
    let copies = || {
        let d = e.data.path().join(".conteneurs/fabrique").join(&e.project);
        std::fs::read_dir(d).map_or(0, |d| d.count())
    };
    e.ecrire_fichier("web/Dockerfile", "FROM x");
    e.services("services: { site: { build: web, volumes: ['.:/app'] } }");
    e.ok("a1", "deployer", json!({})).await;
    let c: Value = serde_json::from_str(&e.faux("composition.json")).unwrap();
    let site = &c["services"]["site"];
    let projet = e.travail().canonicalize().unwrap();
    assert_eq!(site["volumes"][0]["source"], projet.to_str().unwrap());
    let contexte = std::path::PathBuf::from(site["build"]["context"].as_str().unwrap());
    assert!(!contexte.starts_with(&projet), "{contexte:?}");
    assert_eq!(
        std::fs::read_to_string(contexte.join("Dockerfile")).unwrap(),
        "FROM x"
    );
    assert_eq!(copies(), 1);
    e.recettes_api("POST", "/services/arreter").await;
    e.attendre_execution("arrêtés", etat("arretee")).await;
    for _ in 0..100 {
        if copies() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(copies(), 0, "la copie part avec eux");
    // Ce faux moteur ne dit pas sa version : il est trop vieux.
    e.services("services: { site: { image: x, volumes: ['./web:/web'] } }");
    let dit = e.ok("a1", "deployer", json!({})).await;
    assert!(
        dit.contains("partagent une partie du projet (site)"),
        "{dit}"
    );
}

#[tokio::test]
async fn a_published_port_is_joined_from_the_pc_and_from_the_recipes() {
    let e = conteneurs().await;
    let occupe = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let pris = occupe.local_addr().unwrap().port();
    let libre = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = libre.local_addr().unwrap().port();
    drop(libre);
    e.ecrire_fichier(
        "compose.yaml",
        format!(
            "services: {{ site: {{ image: web, environment: {{ CLE: $JETON }}, ports: ['{port}:80', '{pris}:81'] }} }}"
        ),
    );
    e.recettes(json!({
        "services": { "compose": "compose.yaml", "delai": 20 },
        "tester": { "commande": "true" },
        "montrer": { "commande": "exec sleep 300", "serveur": true, "port": port, "delai": 1 }
    }));
    e.memory_vault();
    let secret = json!({ "project": null, "name": "JETON", "value": "valeur-secrète-du-jeton" });
    let (code, dit) = e.secrets(reqwest::Method::PUT, secret).await;
    assert_eq!(code, 200, "{dit}");
    let dit = e
        .ok("a1", "deployer", json!({ "recette": "services" }))
        .await;
    assert!(dit.contains(&format!("127.0.0.1:{port}")), "{dit}");
    assert!(!dit.contains(&format!("127.0.0.1:{pris}")), "{dit}");
    let journal = e
        .ok("a1", "lire_journal", json!({ "recette": "services" }))
        .await;
    assert!(
        journal.contains(&format!("Le port {pris} de ce PC est déjà pris")),
        "{journal}"
    );
    // Le secret se nomme : sa valeur ne va pas dans le fichier de Compose.
    let ecrit = e.faux("composition.json");
    assert!(ecrit.contains("${JETON}"), "{ecrit}");
    assert!(!ecrit.contains("valeur-secrète"), "{ecrit}");
    let page = http().get(format!("http://127.0.0.1:{port}/b")).send();
    let page = page.await.unwrap().text().await.unwrap();
    assert!(page.contains("Servie par site:80, /b"), "{page}");

    // Une recette joint ce port, mais ni le moteur ni son propre port.
    let relais = || env_value(&e.last_run(), "BINOME_RELAIS").unwrap();
    let mene = |relais: &str, p: &str| relais.split(',').any(|r| r.starts_with(&format!("{p}=")));
    let moteur = e.host.rsplit(':').next().unwrap();
    e.ok("a1", "lancer_recette", json!({ "nom": "tester" }))
        .await;
    let vu = relais();
    assert!(mene(&vu, &port.to_string()), "{vu}");
    assert!(!mene(&vu, moteur), "{vu}");
    assert_eq!(env_value(&e.last_run(), "PORT"), None);
    e.ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
        .await;
    assert_eq!(env_value(&e.last_run(), "PORT"), Some(port.to_string()));
    let vu = relais();
    assert!(!mene(&vu, &port.to_string()), "{vu}");
}

#[tokio::test]
async fn services_without_a_page_are_ready_when_they_all_run() {
    let e = conteneurs().await;
    e.ecrire_fichier(
        "compose.yml",
        "services: { base: { image: postgres }, migration: { image: finit } }",
    );
    // Sans recette : Binome écrit celle du fichier qu'il trouve.
    let dit = e.ok("a1", "deployer", json!({})).await;
    assert!(
        dit.starts_with("« montrer » : les services tournent."),
        "{dit}"
    );
    assert!(dit.contains("- migration : exited"), "{dit}");
    e.services("services: { base: { image: lente } }");
    e.recettes(json!({ "services": { "compose": "compose.yaml", "delai": 1 } }));
    let lente = e
        .ok("a1", "deployer", json!({ "recette": "services" }))
        .await;
    assert!(
        lente.contains("Les services ne sont pas prêts après 1 s"),
        "{lente}"
    );
    e.services("services: { base: { image: casse } }");
    let casse = e.ok("a1", "deployer", json!({})).await;
    assert!(casse.contains("base introuvable"), "{casse}");
    std::fs::write(e.bin.path().join("sans-compose"), "").unwrap();
    let sans = e.ok("a1", "deployer", json!({})).await;
    assert!(sans.contains("docker-compose ou podman-compose"), "{sans}");
}

#[tokio::test]
async fn the_human_accepts_the_services_and_the_erasure() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    e.services(COMPOSE);
    let mut c = e.join("Maître").await;
    // L'outil, l'accord attendu, ce qui se passe pendant qu'il lit, la réponse.
    for (outil, sorte, change, choix, attendu) in [
        (
            "deployer",
            "permission",
            false,
            "refuser",
            "L'humain a refusé",
        ),
        (
            "deployer",
            "permission",
            true,
            "autoriser",
            "a changé entre-temps",
        ),
        (
            "deployer",
            "permission",
            false,
            "autoriser",
            "« services » répond",
        ),
        (
            "remettre_donnees",
            "delete",
            false,
            "refuser",
            "L'humain a refusé",
        ),
        // Les mêmes services : un seul accord.
        (
            "remettre_donnees",
            "delete",
            false,
            "autoriser",
            "Volumes effacés : 1.",
        ),
    ] {
        let appel = e.tool("a1", outil, json!({}));
        let reponse = async {
            let p = c.expect("demande", is_permission).await;
            assert_eq!(p["kind"], sorte);
            if outil == "deployer" {
                assert!(
                    p["detail"]
                        .as_str()
                        .unwrap()
                        .contains("avec le réseau du PC")
                );
            }
            if change {
                e.ecrire_fichier("compose.yaml", COMPOSE.replace("17", "18"));
            }
            c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": choix }))
                .await;
        };
        let ((texte, _), ()) = tokio::join!(appel, reponse);
        assert!(texte.contains(attendu), "{outil} : {texte}");
    }
}

#[tokio::test]
async fn publishing_always_asks_even_from_a_compose_file() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    app_approval(&e, "permission", "auto");
    e.ecrire_fichier("compose.yaml", COMPOSE);
    e.recettes(json!({ "deployer": { "compose": "compose.yaml" } }));
    let mut c = e.join("Maître").await;
    for (outil, args) in [
        ("deployer", json!({})),
        ("lancer_recette", json!({ "nom": "deployer" })),
    ] {
        let appel = e.tool("a1", outil, args);
        let reponse = async {
            let p = c.expect("demande", is_permission).await;
            assert_eq!(p["kind"], "push");
            c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "refuser" }))
                .await;
        };
        let ((texte, _), ()) = tokio::join!(appel, reponse);
        assert!(texte.contains("L'humain a refusé"), "{texte}");
    }
}

#[tokio::test]
async fn test_data_starts_again_from_nothing() {
    let e = conteneurs().await;
    e.ecrire_fichier("compose.yaml", COMPOSE);
    e.recettes(json!({
        "services": { "compose": "compose.yaml" },
        "donnees": { "commande": "echo rempli | tee -a rempli" }
    }));
    e.ok("a1", "deployer", json!({})).await;
    let avant = e.tableau().await["executions"][0]["id"].clone();
    let (code, dit) = e
        .recettes_json("POST", "/services/donnees", json!({}))
        .await;
    assert_eq!(code, 200, "{dit}");
    assert!(
        dit.starts_with("Volumes effacés : 1.") && dit.contains("« donnees » a réussi"),
        "{dit}"
    );
    assert!(e.travail().join("rempli").exists());
    let rm = e.faux("moteur.log");
    assert!(
        rm.contains(&format!(
            "volume rm -f binome-{}-services_donnees",
            e.project
        )),
        "{rm}"
    );
    let t = e.tableau().await;
    let services = t["executions"].as_array().unwrap();
    let services = services.iter().find(|x| x["recette"] == "services");
    assert_ne!(services.unwrap()["id"], avant, "relancés");

    // Sans services, la recette suffit, et ce qui est montré se relance.
    e.recettes(json!({
        "montrer": { "commande": "exec sleep 300", "ecran": true, "recharge": "main" },
        "donnees": { "commande": "echo encore" }
    }));
    e.ecrire_fichier("fenetre", "");
    e.ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
        .await;
    let dit = e.ok("a1", "remettre_donnees", json!({})).await;
    assert!(
        dit.contains("encore") && dit.ends_with("« montrer » est relancée."),
        "{dit}"
    );
    e.recettes(json!({ "montrer": { "commande": "true" } }));
    let rien = e.fails("a1", "remettre_donnees", json!({})).await;
    assert!(rien.contains("il faut une recette « donnees »"), "{rien}");
}

#[tokio::test]
async fn an_agent_in_its_copy_leaves_the_services_to_the_project() {
    let mut agents = two_agents();
    agents[0]["workspace"] = json!("copy");
    let e = env_container(agents, ContainerPref::Auto, &["podman"]).await;
    app_approval(&e, "permission", "auto");
    e.services(COMPOSE);
    // Son premier tour fait sa copie.
    let mut c = e.join("Maître").await;
    c.say("code:ecrit a copie\\n").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    let refus = e
        .fails("a1", "lancer_recette", json!({ "nom": "services" }))
        .await;
    assert!(refus.contains("pas de ta copie"), "{refus}");
    let dit = e.ok("a1", "deployer", json!({})).await;
    assert!(dit.contains("- site : running"), "{dit}");
}

#[tokio::test]
async fn podman_inside_changes_the_image_and_needs_podman() {
    for (moteur, attendu) in [("podman", None), ("docker", Some("demande Podman"))] {
        let e = env_container(two_agents(), ContainerPref::Auto, &[moteur]).await;
        app_approval(&e, "permission", "auto");
        e.recettes(json!({ "tester": { "commande": "true" } }));
        e.put_project(json!({ "agents": two_agents(), "nestedPodman": true }))
            .await;
        let dit = e
            .ok("a1", "lancer_recette", json!({ "nom": "tester" }))
            .await;
        match attendu {
            None => {
                assert!(dit.contains("a réussi"), "{dit}");
                assert!(e.faux("moteur.log").contains("--device /dev/fuse"));
            }
            Some(a) => assert!(dit.contains(a), "{dit}"),
        }
    }
}

#[tokio::test]
async fn fast_virtual_machines_give_the_device_or_say_why_not() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    app_approval(&e, "permission", "auto");
    e.recettes(json!({ "tester": { "commande": "true" } }));
    let lancer = || e.ok("a1", "lancer_recette", json!({ "nom": "tester" }));
    lancer().await;
    assert!(!e.faux("moteur.log").contains("/dev/kvm"));
    e.put_project(json!({ "agents": two_agents(), "kvm": true }))
        .await;
    let dit = lancer().await;
    // Selon la machine qui lance l'essai.
    if binome_agents::container::devices(false, true).is_ok() {
        assert!(dit.contains("a réussi"), "{dit}");
        assert!(e.faux("moteur.log").contains("--device /dev/kvm"));
    } else {
        assert!(dit.contains("« Machines virtuelles rapides »"), "{dit}");
    }
}

#[tokio::test]
async fn the_human_can_say_that_a_command_opens_a_window() {
    let e = conteneurs().await;
    e.services(COMPOSE);
    let corps = json!({ "commande": "python3 jeu.py", "ecran": true, "port": 3000 });
    let (code, dit) = e.recettes_json("PUT", "/services", corps).await;
    assert_eq!(code, 204, "{dit}");
    let r = e.tableau().await["recettes"]["services"].clone();
    assert_eq!(
        r,
        json!({ "commande": "python3 jeu.py", "ecran": true, "serveur": true, "delai": 20 })
    );
}
