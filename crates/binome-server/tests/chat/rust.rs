//! Le Rust des cartes et des flux (`docs/rust.md`) : le vrai script de
//! compilation, dans un faux conteneur, avec un faux Cargo
//! (`web/e2e/harnais/rust`). Rien ne se compile ici.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use sha2::{Digest, Sha256};

use super::*;

const BON: &str = "use binome::Json;\nfn f(_: Json) -> f64 { 1.0 }\nbinome::exporter!(f);";
const FAUX: &str = "use binome::Json;\nfn f(_: Json) -> f64 { \"FAUTE\" }\nbinome::exporter!(f);";

impl Env {
    async fn carte_rust(&self, rust: &str, manifeste: Value) -> String {
        let texte = self
            .ok(
                "a1",
                "creer_carte",
                json!({ "titre": "Calcul", "html": "<p>x</p>", "rust": rust, "manifeste": manifeste }),
            )
            .await;
        second_word(&texte)
    }

    async fn rust(&self, methode: &str, carte: &str) -> Value {
        let url = format!(
            "http://{}/api/projects/{}/cartes/{carte}/rust",
            self.host, self.project
        );
        let r = http()
            .request(methode.parse().unwrap(), url)
            .header("x-binome-token", TOKEN)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        r.json().await.unwrap()
    }

    /// Attend que le module de la carte ne se compile plus : quelques secondes,
    /// bien plus quand toute la suite se partage deux cœurs.
    async fn rust_fini(&self, carte: &str) -> Value {
        for _ in 0..600 {
            let v = self.rust("GET", carte).await;
            if v["phase"] != "compile" {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("la compilation ne finit pas");
    }

    /// La page de la carte et sa politique.
    async fn page_rust(&self, carte: &str) -> (String, String) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        tokio::spawn(binome_server::serve_cards(listener, self.state.clone()));
        let a: Value = http()
            .get(format!(
                "http://{}/api/projects/{}/cartes/{carte}/adresse?hote=127.0.0.1",
                self.host, self.project
            ))
            .header("x-binome-token", TOKEN)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let r = http()
            .get(a["adresse"].as_str().unwrap())
            .send()
            .await
            .unwrap();
        let csp = r.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .to_string();
        (r.text().await.unwrap(), csp)
    }

    /// Les lancements de Cargo dans ce projet.
    fn cargo(&self) -> Vec<String> {
        let log = (self.data.path().join(".conteneurs/rust"))
            .join(&self.project)
            .join("home/cargo.log");
        std::fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    }

    fn permettre(&self, crates: &[&str]) {
        let store = self.state.store();
        let mut s = store.settings().unwrap();
        s.rust_crates = crates.iter().map(|c| c.to_string()).collect();
        store.save_settings(&s).unwrap();
    }
}

/// L'état d'un module prêt, avec le nom que lui donnent ses octets.
fn prete(octets: &[u8]) -> Value {
    let module: String = Sha256::digest(octets)[..8]
        .iter()
        .map(|o| format!("{o:02x}"))
        .collect();
    json!({ "phase": "prete", "ancien": false, "module": module })
}

#[tokio::test]
async fn a_card_keeps_its_last_good_module_when_its_rust_is_wrong() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let mut c = e.join("Maître").await;
    let id = e.carte_rust(BON, json!({})).await;
    assert_eq!(e.rust_fini(&id).await, prete(b"\0asm-faux"));
    let vu = c
        .expect("le module prêt", |v| {
            v["type"] == "rust" && v["etat"]["phase"] == "prete"
        })
        .await;
    assert_eq!(vu["carte"], json!(id));
    let module = B64.encode(b"\0asm-faux");
    let (page, csp) = e.page_rust(&id).await;
    assert!(page.contains(&format!("\"rust\":{{\"module\":\"{module}\"}}")));
    assert!(csp.contains("'wasm-unsafe-eval'") && !csp.contains("'unsafe-eval'"));

    // Le conteneur : sans réseau, sans dossier du projet, sources en lecture.
    let runs = e.engine_calls_starting("podman run");
    assert_eq!(runs.len(), 1);
    let run = &runs[0];
    assert!(run.contains(" --network none "), "{run}");
    assert_eq!(run.matches(" -v ").count(), 2, "{run}");
    assert!(
        run.contains(":/projet:ro ") && !run.contains(" -e "),
        "{run}"
    );
    let label = format!(" --label fr.binome.projet={} ", e.project);
    assert!(run.contains(&label), "{run}");
    let dit = e.ok("a1", "erreurs_carte", json!({ "id": id })).await;
    assert!(dit.starts_with("Aucune erreur"), "{dit}");

    // Une faute : elle se lit, et la carte garde son module.
    let dit = e
        .ok(
            "a1",
            "modifier_carte",
            json!({ "id": id, "remplacements": [{ "champ": "rust", "avant": "1.0", "après": "\"FAUTE\"" }] }),
        )
        .await;
    assert!(dit.contains("Son module Rust se compile"), "{dit}");
    let v = e.rust_fini(&id).await;
    assert_eq!((&v["phase"], &v["ancien"]), (&json!("echec"), &json!(true)));
    // Le même module : la carte n'a pas à se recharger.
    assert_eq!(v["module"], prete(b"\0asm-faux")["module"]);
    assert_eq!(
        v["erreurs"],
        json!([{ "message": "mismatched types : expected `f64`, found `&str`", "ligne": 2, "colonne": 5, "aide": "remove the quotes" }])
    );
    assert!(e.page_rust(&id).await.0.contains(&module));
    let dit = e.ok("a1", "erreurs_carte", json!({ "id": id })).await;
    assert!(
        dit.contains("rust ligne 2")
            && dit.contains("mismatched types")
            && dit.contains("aide : remove the quotes"),
        "{dit}"
    );
    let lu = e.ok("a1", "lire_carte", json!({ "id": id })).await;
    assert!(lu.contains("Module Rust : ne se compile pas (erreurs_carte) ; la carte garde le dernier module qui marchait"));
    assert!(lu.contains("--- rust ---\nuse binome::Json;"), "{lu}");

    // Relire ne recompile pas ; un nouvel essai, si.
    assert_eq!(e.cargo().len(), 2);
    e.rust("POST", &id).await;
    e.rust_fini(&id).await;
    assert_eq!(e.cargo().len(), 3);

    // Le code d'avant revient : son module est encore là.
    let dit = e
        .ok(
            "a1",
            "modifier_carte",
            json!({ "id": id, "remplacements": [{ "avant": "\"FAUTE\"", "après": "1.0" }] }),
        )
        .await;
    assert!(dit.contains("Son module Rust : compilé."), "{dit}");
    c.expect("le module revenu", |v| {
        v["type"] == "rust" && v["etat"]["phase"] == "prete"
    })
    .await;
    assert_eq!(e.rust("GET", &id).await, prete(b"\0asm-faux"));
    assert_eq!(e.cargo().len(), 3);
}

/// Remplace dans le Rust d'une carte.
async fn changer(e: &Env, id: &str, avant: &str, apres: &str) -> String {
    let r = json!([{ "champ": "rust", "avant": avant, "après": apres }]);
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": id, "remplacements": r }),
    )
    .await
}

#[tokio::test]
async fn the_module_of_a_card_outlives_the_compilations_of_the_others() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let une = e.carte_rust(BON, json!({})).await;
    e.rust_fini(&une).await;
    let autre = BON.replace("1.0", "2.0");
    let deux = e.carte_rust(&autre, json!({})).await;
    e.rust_fini(&deux).await;
    changer(&e, &une, "1.0", "\"FAUTE\"").await;
    let v = e.rust_fini(&une).await;
    assert_eq!((&v["phase"], &v["ancien"]), (&json!("echec"), &json!(true)));
}

#[tokio::test]
async fn code_that_changes_before_its_turn_is_not_compiled() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    // Deux secondes de compilations avant la sienne.
    for n in 0..2 {
        e.carte_rust(&format!("// LENT {n}\n{BON}"), json!({}))
            .await;
    }
    let id = e.carte_rust(BON, json!({})).await;
    changer(&e, &id, "1.0", "2.0").await;
    assert_eq!(e.rust_fini(&id).await, prete(b"\0asm-faux"));
    // Celle d'avant a peut-être son tour après : rien ne doit partir.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(e.cargo().len(), 3);
}

#[tokio::test]
async fn a_heavy_cache_starts_again_from_nothing() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    e.put_project(json!({ "agents": two_agents(), "cpus": 1, "memory": 512 }))
        .await;
    let store = e.state.store();
    let mut s = store.settings().unwrap();
    s.rust_cache_mb = 1;
    store.save_settings(&s).unwrap();
    let poids = (e.data.path().join(".conteneurs/rust"))
        .join(&e.project)
        .join("home/cible/poids");
    std::fs::create_dir_all(poids.parent().unwrap()).unwrap();
    for (n, mio, garde) in [(0, 1, true), (1, 2, false)] {
        std::fs::write(&poids, vec![0; mio << 20]).unwrap();
        let id = e.carte_rust(&format!("// {n}\n{BON}"), json!({})).await;
        assert_eq!(e.rust_fini(&id).await["phase"], "prete");
        assert_eq!(poids.exists(), garde, "{mio} Mio");
    }
    let run = &e.engine_calls_starting("podman run")[0];
    assert!(
        run.contains(" --cpus ") && run.contains(" --memory "),
        "{run}"
    );
}

#[tokio::test]
async fn an_archived_project_compiles_nothing() {
    let e = env(two_agents()).await;
    let id = e.carte_rust(BON, json!({})).await;
    assert_eq!(e.rust_fini(&id).await["phase"], "impossible");
    let dit = e.ok("a1", "erreurs_carte", json!({ "id": id })).await;
    assert!(dit.starts_with("Module Rust : pas compilé"), "{dit}");
    e.archiver().await;
    let v = e.rust("POST", &id).await;
    assert_eq!(
        (&v["phase"], &v["raison"]),
        (
            &json!("impossible"),
            &json!("le projet est archivé ou en lecture seule.")
        )
    );
}

#[tokio::test]
async fn a_first_module_that_fails_leaves_the_page_without_one() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let id = e.carte_rust(FAUX, json!({})).await;
    let v = e.rust_fini(&id).await;
    assert_eq!(
        (&v["phase"], &v["ancien"]),
        (&json!("echec"), &json!(false))
    );
    let (page, _) = e.page_rust(&id).await;
    assert!(page.contains("\"raison\":\"Le module Rust ne se compile pas encore.\""));
    // Une carte sans Rust n'a rien à en dire.
    let id = second_word(
        &e.ok("a1", "creer_carte", json!({ "titre": "Sans", "html": "x" }))
            .await,
    );
    assert_eq!(e.rust("GET", &id).await, Value::Null);
    // Pendant la première compilation, la page attend.
    let id = e.carte_rust(&format!("// LENT\n{BON}"), json!({})).await;
    assert_eq!(
        e.rust("GET", &id).await,
        json!({ "phase": "compile", "ancien": false })
    );
    assert!(
        e.page_rust(&id)
            .await
            .0
            .contains("\"rust\":{\"attente\":true}")
    );
    assert_eq!(e.rust_fini(&id).await, prete(b"\0asm-faux"));
}

#[tokio::test]
async fn crates_are_taken_only_when_the_human_allows_them() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let id = e.carte_rust(BON, json!({ "crates": ["glam"] })).await;
    let v = e.rust_fini(&id).await;
    assert_eq!(v["phase"], "impossible");
    assert!(
        v["raison"]
            .as_str()
            .unwrap()
            .contains("« glam » n'est pas permise"),
        "{v}"
    );
    assert!(e.cargo().is_empty(), "rien ne part");

    e.permettre(&["glam@0.34"]);
    let permises: Value = http()
        .get(format!(
            "http://{}/api/projects/{}/rust/crates",
            e.host, e.project
        ))
        .header("x-binome-token", TOKEN)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(permises, json!(["glam@0.34"]));
    assert_eq!(e.rust_fini(&id).await["phase"], "prete");
    let mots: Vec<String> = e
        .cargo()
        .iter()
        .map(|l| l.split(' ').next().unwrap().to_string())
        .collect();
    assert_eq!(mots, ["build", "fetch", "build"]);
    // Seul le téléchargement a du réseau, filtré.
    let runs = e.engine_calls_starting("podman run");
    let relais: Vec<bool> = runs.iter().map(|r| r.contains("binome-relais")).collect();
    assert_eq!(relais, [false, true, false]);
    assert!(runs.iter().all(|r| r.contains(" --network none ")));

    e.permettre(&["regex@1"]);
    let refuse = e.carte_rust(BON, json!({ "crates": ["regex"] })).await;
    // Le registre d'une autre crate est déjà là : celle-ci passe sans réseau.
    assert_eq!(e.rust_fini(&refuse).await["phase"], "prete");
}

#[tokio::test]
async fn a_crate_that_cannot_be_downloaded_says_what_to_allow() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    e.permettre(&["regex@1"]);
    let id = e.carte_rust(BON, json!({ "crates": ["regex"] })).await;
    let v = e.rust_fini(&id).await;
    assert_eq!(v["phase"], "impossible");
    let raison = v["raison"].as_str().unwrap();
    assert!(
        raison.contains("failed to download regex") && raison.contains("doit autoriser crates.io"),
        "{raison}"
    );
}

#[tokio::test]
async fn without_an_engine_only_the_shipped_modules_work() {
    let e = env(two_agents()).await;
    let texte = e
        .ok("a1", "creer_carte", json!({ "modele": "thermique" }))
        .await;
    let id = second_word(&texte);
    let livre = include_bytes!("../../../binome-core/livres/thermique/carte.wasm");
    assert_eq!(e.rust("GET", &id).await, prete(livre));
    assert!(e.page_rust(&id).await.0.contains("\"module\":\"AGFzbQ"));
    // Changé, il se compilerait : la carte garde le livré, et dit pourquoi.
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": id, "remplacements": [{ "champ": "rust", "avant": "MAILLES: f64 = 96.0", "après": "MAILLES: f64 = 48.0" }] }),
    )
    .await;
    let v = e.rust_fini(&id).await;
    assert_eq!(
        (&v["phase"], &v["ancien"]),
        (&json!("impossible"), &json!(true))
    );
    assert_eq!(
        v["raison"],
        "Compiler du Rust demande Podman ou Docker, et aucun n'est installé sur ce PC."
    );
    assert!(e.page_rust(&id).await.0.contains("\"module\":\"AGFzbQ"));
}

#[tokio::test]
async fn the_known_crates_can_all_be_allowed() {
    let e = env(vec![]).await;
    let v: Value = http()
        .get(format!("http://{}/api/rust/crates", e.host))
        .header("x-binome-token", TOKEN)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        v[0],
        json!({ "crate": "glam@0.34", "role": "Vecteurs et matrices, pour la géométrie", "licence": "MIT ou Apache-2.0" })
    );
    assert_eq!(
        v.as_array().unwrap().len(),
        binome_core::rust::CONNUES.len()
    );
}

pub(super) fn etape(code: &str, reste: Value) -> Value {
    let mut params = json!({ "langage": "rust", "code": code });
    for (c, v) in reste.as_object().unwrap() {
        params[c] = v.clone();
    }
    json!({ "nom": "F", "noeuds": [
        { "nom": "Départ", "sorte": "depart" },
        { "nom": "Calcul", "sorte": "script", "params": params },
        { "nom": "Fin", "sorte": "resultat", "params": { "valeur": "{{ calcul.sortie }}" } }
    ], "liens": [{ "de": "Départ", "vers": "Calcul" }, { "de": "Calcul", "vers": "Fin" }] })
}

#[tokio::test]
async fn a_rust_step_is_compiled_once_and_sees_only_its_input() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let f = etape(
        "fn main() { binome::rendre(binome::entree()) }",
        json!({ "entree": "{{ entree.n }}" }),
    );
    let r = e.mener(f.clone(), json!({ "n": [1, 2] })).await;
    assert_eq!(
        (&r["etat"], &r["sortie"]),
        (&json!("reussie"), &json!([1, 2])),
        "{r}"
    );
    let r = e.mener(f, json!({ "n": { "a": 3 } })).await;
    assert_eq!(r["sortie"], json!({ "a": 3 }), "{r}");
    assert_eq!(e.cargo().len(), 1, "le programme est gardé");

    let runs = e.engine_calls_starting("podman run");
    let lances: Vec<&String> = runs.iter().filter(|r| r.ends_with(" ./module")).collect();
    assert_eq!(lances.len(), 2, "{runs:?}");
    for run in lances {
        assert!(
            run.contains(" --network none ") && run.contains(":/projet:ro "),
            "{run}"
        );
        assert_eq!(run.matches(" -v ").count(), 2, "{run}");
        assert!(
            !run.contains("espace-agents") && !run.contains(" -e "),
            "{run}"
        );
    }
    e.wait_for_call("conteneur retiré", "podman rm").await;
    // Le dossier de l'exécution part avec elle.
    let ici = e.data.path().join(".conteneurs/rust").join(&e.project);
    let reste: Vec<String> = std::fs::read_dir(ici)
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(reste.len(), 2, "home et programmes : {reste:?}");
}

#[tokio::test]
async fn a_rust_step_says_its_errors() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let erreur = |r: &Value| r["erreur"].as_str().unwrap_or_default().to_string();
    let r = e
        .mener(etape("fn main() {\n    FAUTE\n}", json!({})), json!({}))
        .await;
    assert_eq!(r["etat"], "echouee", "{r}");
    assert!(
        erreur(&r).contains(
            "Le programme Rust ne se compile pas.\nmain.rs, ligne 2, colonne 5 : mismatched types"
        ),
        "{r}"
    );
    let r = e
        .mener(etape("fn main() { /* ÉCHOUE */ }", json!({})), json!({}))
        .await;
    assert!(
        erreur(&r).contains("Le script a fini avec le code 1."),
        "{r}"
    );
    let r = e
        .mener(
            etape("fn main() {}", json!({ "crates": ["glam"] })),
            json!({}),
        )
        .await;
    assert!(erreur(&r).contains("« glam » n'est pas permise"), "{r}");
}
