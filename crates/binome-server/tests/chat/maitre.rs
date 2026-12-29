//! « Un conteneur par projet » (docs/conteneur-de-projet.md) : tout part de
//! lui, avec un faux moteur qui n'y laisse voir que ce qu'il a reçu.

use super::fichiers::json_de;
use super::graphique::COMPOSE;
use super::securite::app_approval;
use super::*;

/// Un projet qui a son conteneur, et ces réglages en plus.
async fn projet(reglages: Value) -> Env {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    app_approval(&e, "permission", "auto");
    app_approval(&e, "delete", "auto");
    let bin = e.bin.path();
    std::fs::rename(bin.join("podman"), bin.join("moteur-seul")).unwrap();
    // Un module : Node le reconnaît à son extension.
    std::fs::write(bin.join("faux-maitre.mjs"), include_str!("faux-maitre.mjs")).unwrap();
    let script = "#!/bin/sh\nexec node \"$(dirname \"$0\")/faux-maitre.mjs\" \"$@\"\n";
    std::fs::write(bin.join("podman"), script).unwrap();
    std::fs::set_permissions(bin.join("podman"), std::fs::Permissions::from_mode(0o755)).unwrap();
    e.regler_maitre(true, reglages).await;
    e
}

impl Env {
    async fn regler_maitre(&self, maitre: bool, mut reglages: Value) {
        reglages["agents"] = json!(two_agents());
        reglages["projectContainer"] = json!(maitre);
        let r = self.put_project(reglages).await;
        assert!(r.status().is_success(), "{}", r.text().await.unwrap());
    }

    fn maitre_ouvert(&self) -> bool {
        let nom = format!("ouvert.binome-maitre-{}", self.project);
        self.bin.path().join(nom).exists()
    }

    /// Les commandes données au moteur de l'ordinateur qui commencent ainsi.
    fn dehors(&self, debut: &str) -> Vec<String> {
        let journal = self.faux("maitre.log");
        let lignes = journal.lines().filter(|l| l.starts_with(debut));
        lignes.map(String::from).collect()
    }
}

#[tokio::test]
async fn an_agent_leaves_from_the_container_of_its_project() {
    let e = projet(json!({})).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert!(
        e.dehors("run --rm").is_empty(),
        "rien ne part de l'ordinateur"
    );
    let maitres = e.dehors("run -d");
    let sien = format!("--name binome-maitre-{} ", e.project);
    let sien = maitres.iter().find(|l| l.contains(&sien)).unwrap();
    assert!(!sien.contains("--privileged") && !sien.contains("podman.sock"));
    let agent = e.dehors("exec").into_iter().find(|l| l.contains(" run "));
    let agent = agent.unwrap();
    for morceau in [
        " binome-maitre dedans podman run --init --name binome-",
        " --network none ",
        " -v /projet:/projet ",
        " -v /dossiers/harness-opencode:/root ",
        " -v /run/binome/binome-",
        " binome-relais opencode ",
    ] {
        assert!(agent.contains(morceau), "{morceau} : {agent}");
    }
    // Le deuxième tour garde la session, et le conteneur.
    c.say("encore").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(e.dehors("run -d").len(), maitres.len());
    assert!(e.maitre_ouvert());

    // Réglage coupé : l'agent repart de l'ordinateur.
    e.regler_maitre(false, json!({})).await;
    c.say("et là").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(e.dehors("run --rm").len(), 1);
}

#[tokio::test]
async fn an_emergency_stop_takes_the_whole_container_and_it_opens_again() {
    let e = projet(json!({})).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    // Le faux moteur ne retire que ce qu'on nomme.
    let nom = format!("ouvert.binome-maitre-{}", e.project);
    std::fs::remove_file(e.bin.path().join(nom)).unwrap();
    e.state.emergency_stop(Some(&e.project)).await;
    c.say("bonjour encore").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert!(e.maitre_ouvert());
}

#[tokio::test]
async fn a_recipe_is_filtered_even_when_the_network_is_open() {
    let e = projet(json!({ "network": "unlimited" })).await;
    e.recettes(json!({ "tester": { "commande": "echo \"par $HTTP_PROXY\"; pwd" } }));
    let dit = e
        .ok("a1", "lancer_recette", json!({ "nom": "tester" }))
        .await;
    assert!(dit.contains("a réussi"), "{dit}");
    assert!(dit.contains("par http://127.0.0.1:3128"), "{dit}");
    let recette = e.dehors("exec").into_iter().find(|l| l.contains(" run "));
    let recette = recette.unwrap();
    assert!(recette.contains(" -v /dossiers/caches:/root "), "{recette}");
    assert!(recette.contains(" --network none "), "{recette}");
}

#[tokio::test]
async fn a_window_is_seen_through_the_container_of_the_project() {
    let e = projet(json!({})).await;
    e.recettes(json!({ "montrer": { "commande": "exec sleep 300", "ecran": true } }));
    e.ecrire_fichier("fenetre", "");
    e.ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
        .await;
    let ecran = e.dehors("exec").into_iter().find(|l| l.contains(" run "));
    let ecran = ecran.unwrap();
    assert!(ecran.contains(":/run/ecran "), "{ecran}");
}

/// Le bureau du PC ne se joint que depuis lui.
#[tokio::test]
async fn a_window_on_the_desktop_does_not_leave_from_the_container_of_the_project() {
    let e = projet(json!({ "graphicApps": "desktop" })).await;
    e.recettes(json!({ "montrer": { "commande": "exec sleep 300", "ecran": true } }));
    let nom = json!({ "nom": "montrer" });
    e.ok("a1", "lancer_recette", nom).await;
    assert!(!e.maitre_ouvert());
}

#[tokio::test]
async fn services_live_together_in_the_container_of_the_project() {
    let e = projet(json!({ "network": "unlimited" })).await;
    e.ecrire_fichier("Dockerfile", "FROM x");
    e.services(COMPOSE);
    let dit = e.ok("a1", "deployer", json!({})).await;
    assert!(dit.starts_with("« services » répond"), "{dit}");
    assert!(dit.contains("- base : running"), "{dit}");
    assert!(dit.contains("ne sortent pas sur Internet"), "{dit}");
    assert!(e.dehors("compose").is_empty());
    let compose = e.dehors("exec");
    let up = compose.iter().find(|l| l.contains(" up ")).unwrap();
    for morceau in [
        " -e COMPOSE_ANSI ",
        " podman-compose --podman-build-args=--network=host -p ",
        " -f /run/binome/binome-",
    ] {
        assert!(up.contains(morceau), "{morceau} : {up}");
    }
    let limite = || {
        let recu = json_de(&e.faux("compose.recu"));
        recu["services"]["base"]["mem_limit"].is_string()
    };
    assert!(limite());
    let dit = e.ok("a1", "remettre_donnees", json!({})).await;
    assert!(dit.contains("Volumes effacés : 1"), "{dit}");
}

/// Podman refuserait la limite : mieux vaut un service sans elle.
#[tokio::test]
async fn services_go_without_limits_where_the_machine_cannot_set_them() {
    let e = projet(json!({})).await;
    e.ecrire_fichier("Dockerfile", "FROM x");
    std::fs::write(e.bin.path().join("sans-session"), "").unwrap();
    e.services(COMPOSE);
    let dit = e.ok("a1", "deployer", json!({})).await;
    assert!(dit.starts_with("« services » répond"), "{dit}");
    // Leur réseau était déjà filtré : rien ne change pour eux.
    assert!(!dit.contains("ne sortent pas sur Internet"), "{dit}");
    let recu = json_de(&e.faux("compose.recu"));
    let base = &recu["services"]["base"];
    assert!(
        base.is_object() && base.get("mem_limit").is_none(),
        "{base}"
    );
}

#[tokio::test]
async fn podman_inside_a_container_and_a_project_container_do_not_mix() {
    let e = projet(json!({ "nestedPodman": true })).await;
    e.recettes(json!({ "tester": { "commande": "true" } }));
    let dit = e
        .ok("a1", "lancer_recette", json!({ "nom": "tester" }))
        .await;
    assert!(dit.contains("coupe l'un des deux"), "{dit}");
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    let vu = c
        .expect("le refus", |v| {
            v["type"] == "agentState" && v["state"] == "error"
        })
        .await;
    assert!(
        vu["detail"].as_str().unwrap().contains("coupe l'un"),
        "{vu}"
    );
    assert!(!e.maitre_ouvert());
}

#[tokio::test]
async fn a_deleted_project_leaves_no_container() {
    let e = projet(json!({})).await;
    e.recettes(json!({ "tester": { "commande": "true" } }));
    e.ok("a1", "lancer_recette", json!({ "nom": "tester" }))
        .await;
    assert!(e.maitre_ouvert());
    let r = http()
        .delete(format!("http://{}/api/projects/{}", e.host, e.project))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "confirm": "supprimer projet" }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 204, "{}", r.text().await.unwrap());
    assert!(!e.maitre_ouvert());
    let volume = format!("volume rm binome-maitre-{}", e.project);
    assert_eq!(e.dehors(&volume).len(), 1);
}

#[tokio::test]
async fn a_rust_step_is_compiled_and_run_in_the_container_of_the_project() {
    let e = projet(json!({})).await;
    let f = super::rust::etape(
        "fn main() { binome::rendre(binome::entree()) }",
        json!({ "entree": "{{ entree.n }}" }),
    );
    let r = e.mener(f, json!({ "n": [1, 2] })).await;
    assert_eq!(r["sortie"], json!([1, 2]), "{r}");
    let lances = e.dehors("exec");
    let lances: Vec<&String> = lances.iter().filter(|l| l.contains(" run ")).collect();
    assert_eq!(lances.len(), 2, "{lances:?}");
    for l in lances {
        assert!(l.contains(" -v /dossiers/rust/"), "{l}");
        assert!(l.contains(":/projet:ro ") && l.contains(" --network none "));
    }
    assert!(e.dehors("run --rm").is_empty());
}

/// Son dossier vide est là où le conteneur du projet le voit, et nulle part
/// chez Binome sans ce réglage.
#[tokio::test]
async fn a_bare_model_leaves_from_the_container_of_the_project_too() {
    let e = projet(json!({})).await;
    let demander = async || {
        let reglages = json!({ "harness": "opencode", "modele": "", "texte": "dis:oui" });
        let f = super::flux::suite(
            "Modèle",
            json!({}),
            vec![super::flux::etape("Trie", "modele", reglages)],
        );
        let r = e.mener(f, json!({})).await;
        assert_eq!(r["etat"], "reussie", "{r}");
    };
    demander().await;
    let dedans = e.dehors("exec").into_iter().find(|l| l.contains(" run "));
    assert!(dedans.unwrap().contains(" -v /dossiers/rust/"));
    e.regler_maitre(false, json!({})).await;
    demander().await;
    let seul = e.dehors("run --rm").pop().unwrap();
    let vide = seul.split(" -v ").find(|v| v.contains(":/projet")).unwrap();
    assert!(!vide.contains(&e.project), "{seul}");
}

/// L'application entière, avec un vrai moteur (voir
/// docs/conteneur-de-projet.md) : `BINOME_ESSAI_MOTEUR=podman=<chemin>` ou
/// `docker=<chemin>`. Ses images `binome-recettes` et `binome-opencode` peuvent
/// venir d'une base toute prête, où `opencode` est le faux harness.
#[tokio::test]
#[ignore = "demande un vrai moteur de conteneurs"]
async fn a_real_engine_runs_the_whole_project_in_one_container() {
    let voulu = std::env::var("BINOME_ESSAI_MOTEUR").expect("BINOME_ESSAI_MOTEUR");
    let (nom, chemin) = voulu.split_once('=').expect("podman=… ou docker=…");
    let e = env_container(two_agents(), ContainerPref::Auto, &[]).await;
    app_approval(&e, "permission", "auto");
    app_approval(&e, "delete", "auto");
    std::os::unix::fs::symlink(chemin, e.bin.path().join(nom)).unwrap();
    e.state.agents().scan_and_connect().await;
    e.regler_maitre(true, json!({ "network": "unlimited" }))
        .await;

    e.recettes(json!({
        "tester": { "commande": "echo \"chez $(pwd)\"; id -u; echo ecrit > depuis-le-conteneur" },
        "montrer": {
            "commande": "exec node -e 'require(\"http\").createServer((q, r) => r.end(\"page\")).listen(process.env.PORT)'",
            "serveur": true, "delai": 60
        },
        "services": { "compose": "compose.yaml", "delai": 120 }
    }));
    let dit = e
        .ok("a1", "lancer_recette", json!({ "nom": "tester" }))
        .await;
    println!("{dit}");
    assert!(dit.contains("chez /projet\n0"), "{dit}");
    let ecrit = std::fs::read_to_string(e.travail().join("depuis-le-conteneur"));
    assert_eq!(ecrit.unwrap(), "ecrit\n");

    let dit = e
        .ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
        .await;
    println!("{dit}");
    assert!(dit.contains("répond"), "{dit}");

    e.join("Maître").await.say("bonjour").await;
    longtemps("la réponse de l'agent", async || {
        let vu = e.history().await["messages"].to_string();
        (vu.contains("Reçu : bonjour"), vu)
    })
    .await;

    // Une image fabriquée là, avec la sortie du conteneur de projet ; une
    // partie du projet montée ; un service qui en joint un autre par son nom.
    e.ecrire_fichier("site/index.txt", "du projet");
    e.ecrire_fichier(
        "Dockerfile",
        "FROM binome-recettes-base\nRUN node -e 'require(\"net\").connect(3128, \"127.0.0.1\").on(\"connect\", () => process.exit(0)).on(\"error\", () => process.exit(7))'\nCMD [\"node\", \"-e\", \"require('http').createServer((q, r) => r.end(require('fs').readFileSync('/site/index.txt'))).listen(8000)\"]\n",
    );
    let base = image_des_recettes(&e);
    let dockerfile = std::fs::read_to_string(e.travail().join("Dockerfile")).unwrap();
    e.ecrire_fichier(
        "Dockerfile",
        dockerfile.replace("binome-recettes-base", &base),
    );
    e.ecrire_fichier(
        "compose.yaml",
        format!(
            "services:\n  site:\n    build: .\n    ports: ['8000']\n    volumes: ['./site:/site:ro', 'garde:/garde']\n  ami:\n    image: {base}\n    depends_on: [site]\n    command: [\"node\", \"-e\", \"const f = () => fetch('http://site:8000').then((r) => r.text()).then((t) => console.log('ami : ' + t), () => setTimeout(f, 300)); f(); setInterval(() => {{}}, 1000)\"]\nvolumes: {{ garde: {{}} }}\n"
        ),
    );
    let dit = e
        .ok("a1", "lancer_recette", json!({ "nom": "services" }))
        .await;
    println!("{dit}");
    assert!(dit.starts_with("« services » répond"), "{dit}");
    assert!(dit.contains("- ami : running"), "{dit}");
    longtemps("un service en joint un autre", async || {
        let lire = json!({ "recette": "services", "service": "ami" });
        let journal = e.ok("a1", "lire_journal", lire).await;
        (journal.contains("ami : du projet"), journal)
    })
    .await;
    e.state.emergency_stop(Some(&e.project)).await;
    let r = http()
        .delete(format!("http://{}/api/projects/{}", e.host, e.project))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "confirm": "supprimer projet" }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 204);
}

/// Attend une minute au plus que `essai` réussisse ; il rend aussi ce qu'il voit.
pub(super) async fn longtemps(quoi: &str, essai: impl AsyncFn() -> (bool, String)) {
    let mut vu = String::new();
    for _ in 0..60 {
        let (fini, dernier) = essai().await;
        if fini {
            return;
        }
        vu = dernier;
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    panic!("{quoi} : {vu}");
}

/// L'image que Binome donne aux recettes de ce projet.
fn image_des_recettes(e: &Env) -> String {
    let texte = std::fs::read_to_string(e.travail().join(binome_core::recettes::FICHIER)).unwrap();
    let recettes = binome_core::recettes::Recettes::lire(&texte).unwrap();
    let texte = binome_agents::container::recettes_containerfile(&recettes, false);
    let empreinte = format!("{:016x}", binome_agents::container::fnv1a(texte.as_bytes()));
    format!("binome-recettes:{}", &empreinte[..12])
}
