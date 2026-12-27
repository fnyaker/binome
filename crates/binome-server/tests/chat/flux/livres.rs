//! Les flux livrés, menés pour de vrai contre le faux harness, et l'étape qui
//! lance les recettes du projet.

use super::*;

/// Un flux livré, confié à l'assistant ; chaque agent dit ce que `dit` donne
/// pour son nom, à la place de sa consigne.
pub(super) fn livre(id: &str, dit: &[(&str, &str)]) -> Value {
    let (_, mut f) = binome_flux::livres::livres()
        .into_iter()
        .find(|(i, _)| *i == id)
        .unwrap();
    binome_flux::livres::confier(&mut f, &["Assistant".into()]);
    for (nom, texte) in dit {
        let n = f.noeuds.iter_mut().find(|n| n.nom == *nom).unwrap();
        assert!(n.params.contains_key("consigne"));
        n.params
            .insert("consigne".into(), json!(format!("dis:{texte}")));
    }
    f.json()
}

fn recette(code: &str) -> Value {
    suite(
        "Recettes",
        json!({}),
        vec![
            etape(
                "Pas",
                "script",
                json!({ "langage": "recette", "code": code }),
            ),
            resultat("{{ pas.sortie }}"),
        ],
    )
}

const COMPILER: &str = "compiler-puis-montrer";

#[tokio::test]
async fn a_rust_project_is_built_from_its_proposed_recipes() {
    let e = env(two_agents()).await;
    e.ecrire_fichier(
        "Cargo.toml",
        "[package]\nname = \"essai\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n",
    );
    e.ecrire_fichier("src/main.rs", "fn main() {}\n");
    let r = e.mener(livre(COMPILER, &[]), json!({})).await;
    assert_eq!(r["etat"], "reussie", "{r}");
    let dit = r["sortie"].as_str().unwrap();
    assert!(dit.starts_with("« construire » a réussi"), "{dit}");
    // Elle n'a rien à montrer : la recette manque, l'étape passe.
    assert!(!dit.contains("montrer"), "{dit}");
    let ecrites: Value =
        serde_json::from_str(&e.lire_fichier(".binome/recettes.json").unwrap()).unwrap();
    assert_eq!(
        ecrites["recettes"]["construire"]["commande"], "cargo build",
        "les recettes proposées sont écrites"
    );
}

#[tokio::test]
async fn a_node_project_is_built_then_shown() {
    let e = env(two_agents()).await;
    e.ecrire_fichier(
        "package.json",
        r#"{ "scripts": { "build": "node construire.js" } }"#,
    );
    e.ecrire_fichier("construire.js", "require('fs').writeFileSync('ok', '');");
    e.ecrire_fichier(
        "server.js",
        "require('http').createServer((q, r) => r.end('ok')).listen(process.env.PORT, '127.0.0.1');",
    );
    e.ecrire_fichier("node_modules/vide", "");
    let r = e.mener(livre(COMPILER, &[]), json!({})).await;
    assert_eq!(r["etat"], "reussie", "{r}");
    let dit = r["sortie"].as_str().unwrap();
    assert!(dit.starts_with("« construire » a réussi"), "{dit}");
    assert!(dit.contains("« montrer » répond"), "{dit}");
    assert!(e.lire_fichier("ok").is_some());
}

#[tokio::test]
async fn a_python_project_is_shown_and_a_broken_one_is_told() {
    let e = env(two_agents()).await;
    e.ecrire_fichier(
        "app.py",
        "import os\nfrom http.server import HTTPServer, SimpleHTTPRequestHandler\nHTTPServer(('127.0.0.1', int(os.environ['PORT'])), SimpleHTTPRequestHandler).serve_forever()\n",
    );
    let r = e.mener(livre(COMPILER, &[]), json!({})).await;
    assert_eq!(r["etat"], "reussie", "{r}");
    let dit = r["sortie"].as_str().unwrap();
    assert!(dit.starts_with("« montrer » répond"), "{dit}");

    e.ecrire_fichier("app.py", "import os\nos.environ['PORT']\nboum\n");
    let r = e
        .mener(livre(COMPILER, &[("Correction", "vu")]), json!({}))
        .await;
    assert_eq!(r["etat"], "refusee", "{r}");
    assert_eq!(passage(&r, "Correction")["sortie"], "vu");
    assert_eq!(
        r["etapes"][id_du(&r, "Correction")]["fois"],
        4,
        "autant d'essais que la boucle a de tours"
    );
    let dit = r["sortie"].as_str().unwrap();
    assert!(dit.contains("« montrer » a échoué"), "{dit}");
    assert!(dit.contains("boum"), "{dit}");
}

fn id_du(r: &Value, nom: &str) -> String {
    let noeuds = r["definition"]["noeuds"].as_array().unwrap();
    let n = noeuds.iter().find(|n| n["nom"] == nom).unwrap();
    n["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn a_recipe_step_runs_what_exists_and_stops_what_it_leaves() {
    let e = env(two_agents()).await;
    // Rien de connu dans le projet : un agent n'a rien à y corriger.
    let r = e.mener(recette("tester?"), json!({})).await;
    assert_eq!(
        r["sortie"],
        "Le projet n'a aucune de ces recettes : tester."
    );
    let r = e.mener(recette("tester"), json!({})).await;
    assert_eq!(r["etat"], "echouee", "{r}");
    assert!(r["erreur"].as_str().unwrap().contains("pas de recettes"));
    e.recettes(json!({
        "bon": { "commande": "echo a > a" },
        "casse": { "commande": "echo raté; exit 3" },
        "long": { "commande": "sleep 300" },
    }));
    let r = e.mener(recette("absente?"), json!({})).await;
    assert_eq!(
        r["sortie"],
        "Le projet n'a aucune de ces recettes : absente."
    );
    let r = e.mener(recette("absente"), json!({})).await;
    let dit = r["erreur"].as_str().unwrap();
    assert!(dit.contains("Recette introuvable : « absente »"), "{dit}");
    // La première qui échoue arrête l'étape.
    let r = e.mener(recette("casse\nbon"), json!({})).await;
    let dit = r["erreur"].as_str().unwrap();
    assert!(dit.contains("« casse » a échoué"), "{dit}");
    assert!(dit.contains("raté") && dit.contains("code 3"), "{dit}");
    assert!(e.lire_fichier("a").is_none());

    let mut f = recette("long");
    f["noeuds"][1]["params"]["delai"] = json!(1);
    let r = e.mener(f, json!({})).await;
    assert!(r["erreur"].as_str().unwrap().contains("a dépassé"), "{r}");
    e.recette_ou("long", "arretee").await;
}

#[tokio::test]
async fn a_server_changed_while_it_starts_is_awaited_and_stays() {
    let e = env(two_agents()).await;
    e.application("lente");
    let f = e.flux(recette("montrer"));
    let x = e.lancer(&f, json!({})).await;
    e.attendre_lente().await;
    e.ecrire_fichier("version.txt", "2");
    let r = e.fini(&x).await;
    assert_eq!(r["etat"], "reussie", "{r}");
    let dit = r["sortie"].as_str().unwrap();
    assert!(dit.starts_with("« montrer » répond"), "{dit}");
    // L'étape finie, l'application reste à regarder.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let t = e.flux_api("GET", "recettes", Value::Null).await.1;
    assert_eq!(t["executions"][0]["etat"], "prete", "{t}");
}

impl Env {
    async fn recette_ou(&self, nom: &str, etat: &str) {
        for _ in 0..200 {
            let (_, t) = self.flux_api("GET", "recettes", Value::Null).await;
            let l = t["executions"].as_array().unwrap();
            if l.iter().any(|x| x["recette"] == nom && x["etat"] == etat) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("« {nom} » n'est jamais {etat}");
    }
}

#[tokio::test]
async fn three_judges_must_all_agree() {
    let e = env(two_agents()).await;
    let oui = "{\"bon\": true}";
    let non = "{\"bon\": false, \"raison\": \"Il manque la page 2.\"}";
    let entree = json!({ "agent": "Critique", "demande": "Deux pages", "reponse": "Fini" });
    let juges = |a, b, c| {
        livre(
            "juges-avant-de-finir",
            &[
                ("Demande tenue", a),
                ("Résultat juste", b),
                ("Simple et sûr", c),
            ],
        )
    };
    let r = e.mener(juges(oui, oui, oui), entree.clone()).await;
    assert_eq!(
        (r["etat"].as_str(), r["sortie"].as_str()),
        (Some("reussie"), Some("Les trois juges acceptent.")),
        "{r}"
    );
    for f in [
        juges(non, oui, oui),
        juges(oui, non, oui),
        juges(oui, oui, non),
    ] {
        let r = e.mener(f, entree.clone()).await;
        assert_eq!(r["etat"], "refusee", "{r}");
        let raison = r["sortie"].as_str().unwrap().trim();
        assert_eq!(raison, "Il manque la page 2.");
    }
}

#[tokio::test]
async fn a_commit_that_breaks_the_checks_leaves_a_note() {
    let e = env(two_agents()).await;
    let f = livre(
        "verifier-apres-un-commit",
        &[("Explication", "Le test 3 casse")],
    );
    let entree = json!({ "commit": "abc", "auteur": "Zoé", "titre": "Range", "fichiers": ["a"] });
    e.recettes(json!({ "tester": { "commande": "test ! -e casse" } }));
    let r = e.mener(f.clone(), entree.clone()).await;
    assert_eq!(r["etat"], "reussie", "{r}");
    assert!(
        r["sortie"]
            .as_str()
            .unwrap()
            .contains("« tester » a réussi")
    );
    e.ecrire_fichier("casse", "");
    let r = e.mener(f, entree).await;
    assert_eq!(
        (r["etat"].as_str(), r["sortie"].as_str()),
        (Some("refusee"), Some("Le test 3 casse")),
        "{r}"
    );
    let notes = e.salle().read(|d| {
        binome_core::ops::elements_of(d, binome_core::schema::ROOT_CANVAS)
            .iter()
            .filter_map(|id| binome_core::ops::element_info(d, id).ok())
            .map(|i| i.text)
            .collect::<Vec<_>>()
    });
    assert_eq!(notes, ["Après « Range »\n\nLe test 3 casse"]);
}
