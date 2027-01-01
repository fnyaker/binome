//! Le back-end des cartes (`docs/back-end.md`) : un faux moteur de conteneurs
//! lance le vrai Python et le vrai Node, avec les vraies bibliothèques.

use super::cartes::wait_for;
use super::securite::app_approval;
use super::*;
use std::time::Instant;

const PYTHON: &str = r#"
import binome, os, time

@binome.repondre_a("doubler")
def doubler(donnees):
    return donnees * 2

@binome.repondre_a("casser")
async def casser(_):
    raise ValueError("pas de données")

@binome.repondre_a("noter")
def noter(texte):
    with open("/tmp/x" if False else "notes.txt", "a") as f:
        f.write(texte)
    binome.etat.ecrire("notes", open("notes.txt").read())
    return binome.etat.lire()

@binome.repondre_a("lent")
def lent(s):
    time.sleep(s)

@binome.repondre_a("tomber")
def tomber(_):
    print("je tombe", flush=True)
    os._exit(3)

@binome.repondre_a("projet")
def projet(_):
    return sorted(os.listdir(os.environ["BINOME_PROJET"]))
"#;

const NODE: &str = r#"
import binome from "binome";
binome.repondreA("saluer", async ({ nom }) => `${binome.carte.titre} salue ${nom}`);
binome.repondreA("casser", () => { throw new Error("raté"); });
await binome.ecouter("mesure", (v) => binome.etat.ecrire("vu", v));
await binome.repondre("prix", (d) => d.n * 3);
"#;

impl Env {
    pub(crate) async fn avec_moteur() -> Env {
        env_container(two_agents(), ContainerPref::Auto, &["podman"]).await
    }

    pub(crate) async fn carte_backend(&self, code: &str, manifeste: Value) -> String {
        let args =
            json!({ "titre": "Mesures", "html": "x", "backend": code, "manifeste": manifeste });
        second_word(&self.ok("a1", "creer_carte", args).await)
    }

    async fn envoyer_backend(&self, carte: &str, suite: &str, corps: Value) -> (u16, Value) {
        let url = format!(
            "http://{}/api/projects/{}/cartes/{carte}/{suite}",
            self.host, self.project
        );
        let r = http()
            .post(url)
            .header("x-binome-token", TOKEN)
            .json(&corps)
            .send()
            .await
            .unwrap();
        let statut = r.status().as_u16();
        let texte = r.text().await.unwrap();
        (
            statut,
            serde_json::from_str(&texte).unwrap_or(Value::String(texte)),
        )
    }

    pub(crate) async fn backend(&self, carte: &str, nom: &str, donnees: Value) -> (u16, Value) {
        let corps = json!({ "nom": nom, "donnees": donnees });
        self.envoyer_backend(carte, "backend/appeler", corps).await
    }

    async fn geste(&self, carte: &str, geste: &str) -> Value {
        let (statut, v) = self
            .envoyer_backend(carte, "backend", json!({ "geste": geste }))
            .await;
        assert_eq!(statut, 200, "{v}");
        v
    }

    pub(crate) async fn phase(&self, carte: &str) -> Value {
        let url = format!(
            "http://{}/api/projects/{}/cartes/{carte}/backend",
            self.host, self.project
        );
        let r = http().get(url).header("x-binome-token", TOKEN).send().await;
        r.unwrap().json().await.unwrap()
    }

    pub(crate) async fn attendre_phase(&self, carte: &str, phase: &str) -> Value {
        for _ in 0..400 {
            let v = self.phase(carte).await;
            if v["etat"]["phase"] == phase {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("jamais « {phase} » : {}", self.phase(carte).await);
    }
}

fn python() -> Value {
    json!({ "backend": { "langage": "python" } })
}

#[tokio::test]
async fn a_page_calls_the_python_of_its_card() {
    let e = Env::avec_moteur().await;
    let id = e.carte_backend(PYTHON, python()).await;
    assert_eq!(e.phase(&id).await["etat"], json!({ "phase": "arrete" }));
    let mut c = e.join("Maître").await;
    // Le premier appel le démarre.
    assert_eq!(
        e.backend(&id, "doubler", json!(21)).await,
        (200, json!({ "donnees": 42 }))
    );
    assert_eq!(e.phase(&id).await["etat"], json!({ "phase": "marche" }));
    // Les pages affichées suivent.
    c.expect("il marche", |v| {
        v["type"] == "backend" && v["carte"] == *id && v["etat"]["phase"] == "marche"
    })
    .await;
    let run = e
        .engine_calls_starting("podman run --cap-drop ALL")
        .pop()
        .unwrap();
    for option in [
        "--security-opt no-new-privileges",
        "--read-only",
        "--network none",
        ":/run/carte:ro",
        ":/donnees ",
        " --cpus ",
        " --memory ",
    ] {
        assert!(run.contains(option), "{option} : {run}");
    }
    // Ce qu'il écrit dans l'état arrive dans la carte.
    let (_, v) = e.backend(&id, "noter", json!("a")).await;
    assert_eq!(v["donnees"], json!({ "notes": "a" }));
    assert_eq!(e.element_json(&id)["etat"]["notes"], "a");
    assert_eq!(
        e.backend(&id, "projet", Value::Null).await.1["donnees"],
        json!([])
    );
    // Les appels ne s'attendent pas entre eux.
    let lent = e.backend(&id, "lent", json!(1));
    let vite = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let debut = Instant::now();
        e.backend(&id, "doubler", json!(1)).await;
        debut.elapsed()
    };
    assert!(tokio::join!(lent, vite).1 < Duration::from_millis(700));
    // Un arrêt à la main tient, même si la page est affichée.
    e.geste(&id, "arreter").await;
    let etat = e.geste(&id, "vue").await["etat"].clone();
    assert_eq!(etat, json!({ "phase": "arrete", "raison": "à la main" }));
    c.expect("il est arrêté", |v| {
        v["type"] == "backend" && v["etat"]["raison"] == "à la main"
    })
    .await;
    assert_eq!(e.backend(&id, "doubler", json!(1)).await.0, 403);
    assert_eq!(e.engine_calls_starting("podman rm -f").len(), 1);
    // Ses données restent d'un lancement à l'autre.
    e.geste(&id, "relancer").await;
    let (_, v) = e.backend(&id, "noter", json!("b")).await;
    assert_eq!(v["donnees"]["notes"], "ab");
}

#[tokio::test]
async fn a_mistake_in_the_backend_reaches_its_author() {
    let e = Env::avec_moteur().await;
    let id = e.carte_backend(PYTHON, python()).await;
    let (statut, dit) = e.backend(&id, "casser", Value::Null).await;
    assert_eq!((statut, dit), (502, json!("ValueError: pas de données")));
    let erreurs = e.ok("a1", "erreurs_carte", json!({ "id": id })).await;
    assert!(erreurs.contains("backend ligne 10"), "{erreurs}");
    let (statut, dit) = e.backend(&id, "absente", Value::Null).await;
    assert_eq!(statut, 502);
    let dit = dit.as_str().unwrap();
    assert!(
        dit.contains("« absente »") && dit.contains("casser, doubler"),
        "{dit}"
    );
    let (statut, _) = e
        .envoyer_backend(
            &id,
            "backend/appeler",
            json!({ "nom": "lent", "donnees": 5, "delai": 200 }),
        )
        .await;
    assert_eq!(statut, 504);
}

#[tokio::test]
async fn a_new_code_replaces_the_running_one() {
    let e = Env::avec_moteur().await;
    let id = e.carte_backend(PYTHON, python()).await;
    e.backend(&id, "doubler", json!(1)).await;
    let r = json!([{ "champ": "backend", "avant": "donnees * 2", "après": "donnees * 3" }]);
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": id, "remplacements": r }),
    )
    .await;
    for _ in 0..200 {
        if e.backend(&id, "doubler", json!(10)).await.1 == json!({ "donnees": 30 }) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("l'ancien code tourne encore");
}

#[tokio::test]
async fn a_backend_sees_the_state_change_and_its_deletion_is_noted() {
    let e = Env::avec_moteur().await;
    app_approval(&e, "delete", "auto");
    let id = e.carte_backend(PYTHON, python()).await;
    assert_eq!(e.backend(&id, "noter", json!("a")).await.0, 200);
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": id, "etat": { "autre": 7 } }),
    )
    .await;
    let mut vu = Value::Null;
    for _ in 0..100 {
        vu = e.backend(&id, "noter", json!("a")).await.1["donnees"]["autre"].take();
        if vu == 7 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(vu, 7);

    let gardes = e.data.path().join(".conteneurs/backends").join(&e.project);
    let dossiers: Vec<_> = std::fs::read_dir(gardes).unwrap().flatten().collect();
    assert_eq!(dossiers.len(), 1);
    let marque = dossiers[0].path().join("effacee");
    assert!(!marque.exists());
    e.ok("a1", "supprimer_element", json!({ "id": id })).await;
    wait_for("l'effacement noté", || marque.exists()).await;
}

/// `toujours` : il tourne projet fermé, repart avec Binome, et l'arrêt d'urgence
/// le tient arrêté.
#[tokio::test]
async fn a_permanent_backend_starts_again_with_binome() {
    let mut e = Env::avec_moteur().await;
    app_approval(&e, "backend", "auto");
    let m = json!({ "backend": { "langage": "python", "vie": "toujours" } });
    let id = e.carte_backend(PYTHON, m).await;
    e.attendre_phase(&id, "marche").await;
    e.state.emergency_stop(Some(&e.project)).await;
    let v = e.attendre_phase(&id, "arrete").await;
    assert_eq!(v["etat"]["raison"], "à la main");
    e.geste(&id, "vue").await;
    assert_eq!(e.phase(&id).await["etat"]["phase"], "arrete");

    e.state.flush_all();
    let store = Store::open(e.data.path()).unwrap();
    let search = Search {
        dirs: vec![e.bin.path().into()],
        home: Some(e.home.path().into()),
        servers: Vec::new(),
    };
    let agents = Agents::with_search(store.root(), search);
    e.state = AppState::with_agents(store, TOKEN, agents);
    e.state.init().await;
    let prise = TcpListener::bind("127.0.0.1:0").await.unwrap();
    e.host = prise.local_addr().unwrap().to_string();
    tokio::spawn(binome_server::serve(prise, e.state.clone()));
    e.attendre_phase(&id, "marche").await;
    // Archivé, le projet l'arrête.
    let archive = json!({ "agents": two_agents(), "archived": true });
    assert!(e.put_project(archive).await.status().is_success());
    e.attendre_phase(&id, "arrete").await;
}

#[tokio::test]
async fn an_image_from_elsewhere_is_downloaded_first() {
    let e = Env::avec_moteur().await;
    app_approval(&e, "backend", "auto");
    let casse = e.bin.path().join("pull-casse");
    std::fs::write(&casse, "").unwrap();
    let m = json!({ "backend": { "image": "exemple/outil:1", "commande": ["true"] } });
    let id = e.carte_backend("", m).await;
    e.geste(&id, "vue").await;
    let v = e.attendre_phase(&id, "echec").await;
    let raison = v["etat"]["raison"].as_str().unwrap();
    assert!(
        raison.contains("exemple/outil:1 impossible à télécharger : Error: image inconnue"),
        "{raison}"
    );
    let lances = || e.engine_calls_starting("podman run --cap-drop");
    assert!(lances().is_empty());

    std::fs::remove_file(casse).unwrap();
    e.geste(&id, "relancer").await;
    for _ in 0..200 {
        if !lances().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(lances()[0].contains(" exemple/outil:1 true"));
    assert!(
        !e.engine_calls_starting("podman pull exemple/outil:1")
            .is_empty()
    );
}

/// Binome doit savoir, sans ouvrir le projet, s'il a un back-end à lancer.
#[tokio::test]
async fn the_project_remembers_whether_a_backend_always_runs() {
    let e = Env::avec_moteur().await;
    app_approval(&e, "backend", "auto");
    app_approval(&e, "delete", "auto");
    let marque = e.data.path().join(".conteneurs/backends");
    let marque = marque.join(&e.project).join("toujours");
    let attendre = async |oui: bool, quand: &str| {
        for _ in 0..200 {
            if marque.exists() == oui {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{quand} : attendu {oui}");
    };
    let vie = |v: &str| json!({ "backend": { "langage": "python", "vie": v } });
    let id = e.carte_backend(PYTHON, vie("ouverte")).await;
    e.attendre_phase(&id, "marche").await;
    assert!(!marque.exists());
    // Même pendant qu'il tourne.
    for (v, oui) in [("toujours", true), ("ouverte", false), ("toujours", true)] {
        let args = json!({ "id": id, "manifeste": vie(v) });
        e.ok("a1", "modifier_carte", args).await;
        attendre(oui, v).await;
    }
    e.ok("a1", "supprimer_element", json!({ "id": id })).await;
    attendre(false, "effacée").await;
}

#[tokio::test]
async fn a_backend_that_falls_gets_up_then_stays_down() {
    let e = Env::avec_moteur().await;
    let id = e.carte_backend(PYTHON, python()).await;
    let (statut, dit) = e.backend(&id, "tomber", Value::Null).await;
    assert_eq!(statut, 502);
    assert!(
        dit.as_str().unwrap().contains("arrêté pendant l'appel"),
        "{dit}"
    );
    assert_eq!(e.backend(&id, "doubler", json!(2)).await.1["donnees"], 4);
    let journal = e.phase(&id).await["journal"].as_str().unwrap().to_string();
    assert!(
        journal.contains("je tombe\n") && journal.contains("(code 3)"),
        "{journal}"
    );

    // Un code qui ne démarre pas s'arrête de lui-même, et dit pourquoi.
    let id = e.carte_backend("import binome\nx = 1 / 0", python()).await;
    e.geste(&id, "vue").await;
    let v = e.attendre_phase(&id, "echec").await;
    assert!(
        v["etat"]["raison"]
            .as_str()
            .unwrap()
            .contains("5 fois de suite"),
        "{v}"
    );
    let erreurs = e.ok("a1", "erreurs_carte", json!({ "id": id })).await;
    assert!(erreurs.contains("backend ligne 2"), "{erreurs}");
    assert!(erreurs.contains("ZeroDivisionError"), "{erreurs}");
    let lances = e.engine_calls_starting("podman run --cap-drop").len();
    e.geste(&id, "vue").await;
    assert_eq!(
        e.engine_calls_starting("podman run --cap-drop").len(),
        lances
    );
}

#[tokio::test]
async fn a_javascript_backend_speaks_on_the_bus() {
    let e = Env::avec_moteur().await;
    let m = json!({ "backend": { "langage": "javascript", "vie": "ouverte" }, "ecoute": ["mesure", "prix"] });
    let id = e.carte_backend(NODE, m).await;
    // « ouverte » : il part sans qu'on le regarde.
    e.attendre_phase(&id, "marche").await;
    let (_, v) = e.backend(&id, "saluer", json!({ "nom": "Ada" })).await;
    assert_eq!(v["donnees"], "Mesures salue Ada");
    let (statut, dit) = e.backend(&id, "casser", Value::Null).await;
    assert_eq!((statut, dit), (502, json!("raté")));
    let erreurs = e.ok("a1", "erreurs_carte", json!({ "id": id })).await;
    assert!(erreurs.contains("backend ligne 4"), "{erreurs}");
    e.ok(
        "a1",
        "publier_evenement",
        json!({ "sujet": "mesure", "donnees": 7 }),
    )
    .await;
    wait_for("mesure reçue", || e.element_json(&id)["etat"]["vu"] == 7).await;
    let r = e
        .ok(
            "a2",
            "appeler_carte",
            json!({ "sujet": "prix", "donnees": { "n": 5 } }),
        )
        .await;
    assert!(r.contains("15"), "{r}");

    // Arrêté, une question le réveille ; elle lui arrive quand il est prêt.
    let m = json!({ "backend": { "langage": "javascript" }, "ecoute": ["mesure", "prix", "cout"] });
    let code = NODE.replace("\"prix\"", "\"cout\"").replace("* 3", "* 4");
    let id = e.carte_backend(&code, m).await;
    assert_eq!(e.phase(&id).await["etat"]["phase"], "arrete");
    let r = e
        .ok(
            "a2",
            "appeler_carte",
            json!({ "sujet": "cout", "donnees": { "n": 5 } }),
        )
        .await;
    assert!(r.contains("20"), "{r}");
}

#[tokio::test]
async fn the_human_grants_or_refuses_what_a_backend_asks() {
    let e = Env::avec_moteur().await;
    let mut c = e.join("Maître").await;
    let m = json!({ "backend": { "langage": "python", "projet": "lire", "reseau": true } });
    let id = e.carte_backend(PYTHON, m).await;
    std::fs::create_dir_all(e.workspace()).unwrap();
    std::fs::write(e.workspace().join("a.txt"), "x").unwrap();
    e.geste(&id, "vue").await;
    let p = c.expect("demande", |v| v["type"] == "permission").await;
    assert_eq!(p["kind"], "backend");
    assert_eq!(
        p["title"],
        "Le back-end de la carte « Mesures » demande à utiliser le réseau du projet, lire le dossier du projet"
    );
    assert_eq!(e.phase(&id).await["etat"]["phase"], "accord");
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": null }))
        .await;
    e.attendre_phase(&id, "refuse").await;
    assert!(e.engine_calls_starting("podman run --cap-drop").is_empty());
    assert_eq!(e.backend(&id, "projet", Value::Null).await.0, 403);
    // L'humain change d'avis.
    e.geste(&id, "relancer").await;
    let p = c
        .expect("deuxième demande", |v| v["type"] == "permission")
        .await;
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
        .await;
    e.attendre_phase(&id, "marche").await;
    let (_, v) = e.backend(&id, "projet", Value::Null).await;
    assert!(
        v["donnees"].as_array().unwrap().contains(&json!("a.txt")),
        "{v}"
    );
    let run = e
        .engine_calls_starting("podman run --cap-drop")
        .pop()
        .unwrap();
    assert!(
        run.contains(":/projet:ro") && run.contains(":/run/binome"),
        "{run}"
    );
    assert_eq!(
        e.element_json(&id)["backendAccorde"],
        json!(["reseau", "projet:lire"])
    );
    // Un droit de plus se demande à nouveau, et lui seul.
    let m = json!({ "backend": { "langage": "python", "projet": "ecrire", "reseau": true } });
    e.ok("a1", "modifier_carte", json!({ "id": id, "manifeste": m }))
        .await;
    let p = c
        .expect("nouveau droit", |v| v["type"] == "permission")
        .await;
    assert_eq!(
        p["title"],
        "Le back-end de la carte « Mesures » demande à lire et modifier le dossier du projet"
    );
    // L'arrêt d'urgence n'attend pas de réponse.
    c.send(json!({ "type": "emergencyStop" })).await;
    e.attendre_phase(&id, "arrete").await;
    e.geste(&id, "vue").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    e.attendre_phase(&id, "arrete").await;
}

/// Une carte attend la réponse, pas l'agent qui l'a créée : la fin de son tour
/// n'emporte pas la demande.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_card_asks_outlives_the_turn_of_its_author() {
    let e = Env::avec_moteur().await;
    let mut c = e.join("Maître").await;
    let m = json!({
        "fichiersEcrits": ["sortie/*.json"],
        "backend": { "langage": "python", "projet": "lire" },
    });
    let id = e.carte_backend(PYTHON, m).await;
    c.say("raconte lentement").await;
    c.expect("il commence", |v| v["type"] == "chunk").await;
    let corps = json!({ "chemin": "sortie/a.json", "texte": "{}" });
    let ecrire = e.envoyer_backend(&id, "fichiers/ecrire", corps);
    let repondre = async {
        e.geste(&id, "vue").await;
        let mut demandes = Vec::new();
        for _ in 0..2 {
            let p = c.expect("demande", |v| v["type"] == "permission").await;
            demandes.push(p["requestId"].clone());
        }
        c.expect("son tour est fini", is_message("Assistant", "done"))
            .await;
        for demande in demandes {
            c.send(json!({ "type": "permit", "requestId": demande, "optionId": "autoriser" }))
                .await;
        }
    };
    let ((statut, dit), ()) = tokio::join!(ecrire, repondre);
    assert_eq!(statut, 204, "{dit}");
    e.attendre_phase(&id, "marche").await;
}

#[tokio::test]
async fn preparing_the_container_does_not_count_in_the_delay_of_a_call() {
    // Le faux moteur met 300 ms à construire l'image, puis Python démarre.
    let e = Env::avec_moteur().await;
    let id = e.carte_backend(PYTHON, python()).await;
    let corps = json!({ "nom": "doubler", "donnees": 2, "delai": 300 });
    let (statut, v) = e.envoyer_backend(&id, "backend/appeler", corps).await;
    assert_eq!((statut, &v["donnees"]), (200, &json!(4)), "{v}");
}

#[tokio::test]
async fn an_agent_tries_the_backend_it_writes() {
    let e = Env::avec_moteur().await;
    let args = json!({ "titre": "A", "html": "x", "backend": PYTHON });
    let r = e.ok("a1", "creer_carte", args).await;
    assert!(r.contains("pas de « backend » dans son manifeste"), "{r}");
    let id = second_word(&r);
    let r = e.fails("a1", "backend_carte", json!({ "id": id })).await;
    assert!(r.contains("n'a pas de back-end"), "{r}");
    let args = json!({ "id": id, "manifeste": python() });
    let r = e.ok("a1", "modifier_carte", args).await;
    assert!(r.contains("Son back-end : arrêté, il partira"), "{r}");
    let args = json!({ "id": id, "appeler": "doubler", "donnees": 4 });
    let r = e.ok("a1", "backend_carte", args).await;
    assert_eq!(
        r,
        "Réponse de « doubler » : 8\nBack-end : en marche.\nSon journal est vide."
    );
    let args = json!({ "id": id, "appeler": "casser", "relancer": true });
    let r = e.ok("a1", "backend_carte", args).await;
    assert!(
        r.starts_with("« casser » a échoué : ValueError: pas de données\n"),
        "{r}"
    );
    assert!(
        r.contains("Fin de son journal :\n") && r.contains("Traceback"),
        "{r}"
    );
    let lu = e.ok("a1", "lire_carte", json!({ "id": id })).await;
    assert!(lu.contains("\nBack-end : en marche\n") && lu.contains("\n--- backend ---\n"));
    let args = json!({ "titre": "B", "html": "x", "manifeste": python() });
    let r = e.ok("a1", "creer_carte", args).await;
    assert!(r.contains("le champ backend est vide"), "{r}");
}

#[tokio::test]
async fn two_backends_pass_a_big_document_by_its_reference() {
    let e = Env::avec_moteur().await;
    let python_ = r#"
import binome
@binome.repondre_a("faire")
def faire(taille):
    return binome.documents.deposer(b"x" * taille, nom="a.bin")
"#;
    let node = r#"
import binome from "binome";
binome.repondreA("compter", async (r) => (await binome.documents.lire(r)).length);
"#;
    let javascript = json!({ "backend": { "langage": "javascript" } });
    let depose = e.carte_backend(python_, python()).await;
    let lit = e.carte_backend(node, javascript).await;
    let (statut, r) = e.backend(&depose, "faire", json!(3_000_000)).await;
    assert_eq!(
        (statut, &r["donnees"]["taille"]),
        (200, &json!(3_000_000)),
        "{r}"
    );
    let lu = e.backend(&lit, "compter", r["donnees"].clone()).await;
    assert_eq!(lu, (200, json!({ "donnees": 3_000_000 })));
}

type PageDeTunnel = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

/// La page d'une carte qui ouvre un tunnel ; rendue quand son back-end est relié.
async fn relier(e: &Env, id: &str, nom: &str, mode: &str) -> PageDeTunnel {
    let url = format!(
        "ws://{}/api/projects/{}/cartes/{id}/tunnels?nom={nom}&token={TOKEN}",
        e.host, e.project
    );
    let (mut page, _) = connect_async(url).await.unwrap();
    let dit = Message::Text(json!({ "mode": mode }).to_string().into());
    assert_eq!(trame(&mut page).await, dit);
    let dit = Message::Text(r#"{"ouvert":true}"#.into());
    assert_eq!(trame(&mut page).await, dit);
    page
}

async fn trame(page: &mut PageDeTunnel) -> Message {
    let t = tokio::time::timeout(Duration::from_secs(20), page.next()).await;
    t.expect("une trame").unwrap().unwrap()
}

/// La page n'appelle rien : ouvrir son tunnel fait partir le back-end, qui lui
/// répond, et ses erreurs reviennent à la carte.
async fn essayer_le_tunnel(langage: &str, code: &str) {
    let e = Env::avec_moteur().await;
    let manifeste = json!({ "backend": { "langage": langage }, "tunnels": { "a/b": "complet" } });
    let id = e.carte_backend(code, manifeste).await;
    let mut page = relier(&e, &id, "a/b", "complet").await;
    for (message, retour) in [("abc", Some("cba")), ("erreur", None), ("de", Some("ed"))] {
        page.send(Message::Binary(message.into())).await.unwrap();
        while let Some(retour) = retour {
            if let Message::Binary(b) = trame(&mut page).await {
                assert_eq!(b, retour);
                break;
            }
        }
    }
    e.attendre_phase(&id, "marche").await;
    for _ in 0..100 {
        let lu = e.ok("a1", "lire_carte", json!({ "id": id })).await;
        if lu.contains("exprès") {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("l'erreur n'est pas dans la carte");
}

#[tokio::test]
async fn a_tunnel_wakes_the_python_of_its_card() {
    let code = r#"
import binome, time

def recu(m):
    if m == b"erreur":
        raise ValueError("exprès")
    t.envoyer(m[::-1])

# Un message qui arrive avant la fin du code attend que `t` existe.
ouvert = binome.tunnel("a/b", sur_message=recu)
time.sleep(0.3)
t = ouvert
"#;
    essayer_le_tunnel("python", code).await;
}

#[tokio::test]
async fn a_tunnel_wakes_the_javascript_of_its_card() {
    let code = r#"
import binome from "binome";
const t = binome.tunnel("a/b");
t.surMessage = (m) => {
  if (new TextDecoder().decode(m) === "erreur") throw new Error("exprès");
  t.envoyer(m.reverse());
};
"#;
    essayer_le_tunnel("javascript", code).await;
}

/// La carte d'exemple (`web/e2e/exemples/tunnel`) : son back-end calcule une
/// courbe à la fréquence que demande sa page.
#[tokio::test]
async fn the_example_back_end_draws_what_its_page_asks() {
    let e = Env::avec_moteur().await;
    let code = include_str!("../../../../web/e2e/exemples/tunnel/backend.py");
    let manifeste =
        json!({ "backend": { "langage": "python" }, "tunnels": { "mesures": "direct" } });
    let id = e.carte_backend(code, manifeste).await;
    let mut page = relier(&e, &id, "mesures", "direct").await;
    let demande = 7f64.to_le_bytes().to_vec();
    page.send(Message::Binary(demande.into())).await.unwrap();
    let b = loop {
        if let Message::Binary(b) = trame(&mut page).await {
            page.send(Message::Text(r#"{"lus":1}"#.into()))
                .await
                .unwrap();
            assert_eq!(b.len(), 8 + 4 * 200);
            if b[..8] == 7f64.to_le_bytes() {
                break b;
            }
        }
    };
    let (points, _) = b[8..].as_chunks::<4>();
    let points: Vec<f32> = points.iter().map(|p| f32::from_le_bytes(*p)).collect();
    // Sept périodes par seconde, une seconde de points : quatorze passages par zéro.
    let zeros = points.windows(2).filter(|p| p[0] * p[1] < 0.0).count();
    assert!((13..=14).contains(&zeros), "{zeros}");
}
