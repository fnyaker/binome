//! Les diagnostics du code (`docs/code.md` § 6), avec un faux serveur de
//! langage posé dans le projet.

use std::os::unix::fs::PermissionsExt;

use super::securite::emergency;
use super::*;

impl Env {
    fn poser_langage(&self) {
        let ou = self.travail().join(".venv/bin");
        std::fs::create_dir_all(&ou).unwrap();
        let faux = ou.join("pylsp");
        let texte = include_str!("../../../../web/e2e/harnais/langage/pylsp");
        std::fs::write(&faux, texte).unwrap();
        std::fs::set_permissions(&faux, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn poser_code(&self, chemin: &str, texte: &str) {
        std::fs::write(self.travail().join(chemin), texte).unwrap();
    }

    fn allumer_les_diagnostics(&self) {
        let store = self.state.store();
        let mut s = store.settings().unwrap();
        s.code_diagnostics = true;
        store.save_settings(&s).unwrap();
    }

    async fn diagnostics(&self, chemin: &str) -> Value {
        let r = http()
            .get(format!(
                "http://{}/api/projects/{}/code/diagnostics?chemin={chemin}",
                self.host, self.project
            ))
            .header("x-binome-token", TOKEN)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        r.json().await.unwrap()
    }

    /// Les serveurs lancés, le dernier à la fin.
    fn departs(&self) -> Vec<String> {
        let lus = std::fs::read_to_string(self.travail().join(".venv/departs"));
        lus.unwrap_or_default().lines().map(String::from).collect()
    }
}

async fn mort(pid: &str) {
    for _ in 0..200 {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        if stat.is_empty() || stat.contains(") Z") {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("le serveur {pid} vit encore");
}

#[tokio::test]
async fn a_file_is_checked_once_the_human_says_so() {
    let e = env(two_agents()).await;
    e.poser_langage();
    e.poser_code("a.py", "x = 1\n  ERREUR\nAVIS\n");
    let r = e.diagnostics("a.py").await;
    assert_eq!((&r["etat"], &r["constats"]), (&json!("coupe"), &json!([])));
    let args = |c: &str| json!({ "chemin": c });
    let non = e.fails("a1", "diagnostics", args("a.py")).await;
    assert!(non.contains("Code et terminal"), "{non}");
    assert!(e.departs().is_empty(), "coupé : rien ne se lance");

    e.allumer_les_diagnostics();
    let r = e.diagnostics("a.py").await;
    assert_eq!(r["etat"], "pret");
    assert_eq!(
        r["constats"][0],
        json!({ "ligne": 2, "colonne": 3, "finLigne": 2, "finColonne": 9,
                "gravite": "erreur", "texte": "Nom inconnu.", "source": "faux E1" })
    );
    assert_eq!(r["constats"].as_array().unwrap().len(), 2);
    let lu = e.code_get("fichier?chemin=a.py").await;
    assert_eq!(r["empreinte"], lu["empreinte"], "le texte que l'éditeur a");
    assert_eq!(
        e.ok("a1", "diagnostics", args("a.py")).await,
        "a.py:2:3 erreur : Nom inconnu. (faux E1)\na.py:3:1 avertissement : Jamais utilisé. (faux E1)"
    );
    // Corrigé sur le disque : le même serveur relit.
    e.poser_code("a.py", "x = 1\n");
    assert_eq!(
        e.ok("a1", "diagnostics", args("a.py")).await,
        "Rien à signaler dans « a.py »."
    );
    assert_eq!(e.departs().len(), 1);
    e.poser_code("notes.md", "ERREUR");
    assert_eq!(e.diagnostics("notes.md").await["etat"], "sans");
    e.fails("a1", "diagnostics", args("absent.py")).await;
    e.fails("a1", "diagnostics", args("../a.py")).await;
    // Aucun serveur pour ce langage.
    e.poser_code("a.tsx", "x");
    let r = e.diagnostics("a.tsx").await;
    assert_eq!(r["etat"], "absent");
    let raison = r["raison"].as_str().unwrap();
    assert!(raison.contains("typescript-language-server"), "{raison}");

    // Tombé, il le dit et ne repart pas aussitôt.
    e.poser_code("a.py", "TOMBE");
    let r = e.diagnostics("a.py").await;
    assert_eq!(r["etat"], "erreur");
    assert_eq!(r["raison"], "pylsp s'est arrêté : mémoire abîmée");
    e.poser_code("a.py", "");
    assert_eq!(e.diagnostics("a.py").await["etat"], "erreur");
    assert_eq!(e.departs().len(), 1);
}

#[tokio::test]
async fn the_server_stops_with_the_setting_and_with_the_emergency() {
    let e = env(two_agents()).await;
    e.poser_langage();
    e.poser_code("a.py", "AVIS");
    e.allumer_les_diagnostics();
    e.diagnostics("a.py").await;
    emergency(&e, json!({ "project": e.project })).await;
    mort(&e.departs()[0]).await;
    // La demande suivante en lance un autre.
    assert_eq!(e.diagnostics("a.py").await["etat"], "pret");
    let deux = e.departs();
    assert_eq!(deux.len(), 2);
    e.put_project(json!({ "agents": two_agents(), "codeDiagnostics": false }))
        .await;
    mort(&deux[1]).await;
    assert_eq!(e.diagnostics("a.py").await["etat"], "coupe");
}

#[tokio::test]
async fn with_an_agent_in_a_container_it_never_runs_on_the_pc() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    std::fs::create_dir_all(e.travail()).unwrap();
    e.poser_code("a.py", "ERREUR");
    e.allumer_les_diagnostics();
    // Selon la machine, le faux conteneur trouve ou non un vrai serveur.
    let etat = e.diagnostics("a.py").await["etat"].clone();
    assert!(["pret", "analyse", "absent"].contains(&etat.as_str().unwrap()));
    let run = e.engine_calls_starting("podman run").pop().unwrap();
    for mot in [
        "--network none",
        "--memory 2048m",
        ":/projet:ro",
        "-langage-",
    ] {
        assert!(run.contains(mot), "{mot} : {run}");
    }
}
