//! « Barrière renforcée » (docs/barriere.md) : tout conteneur du projet part
//! dans gVisor, et rien ne part sans.

use super::graphique::COMPOSE;
use super::securite::app_approval;
use super::*;

/// Un systemd-run qui dit ce qu'on lui demande, puis lance la commande.
const SYSTEMD: &str = r#"#!/bin/sh
echo "systemd-run $*" >> "$(dirname "$0")/moteur.log"
while [ "$1" != -- ]; do shift; done
shift; exec "$@"
"#;

async fn projet(gvisor: bool, reglages: Value) -> Env {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    app_approval(&e, "permission", "auto");
    app_approval(&e, "delete", "auto");
    let outils = [("systemd-run", SYSTEMD), ("runsc", "#!/bin/sh\n")];
    for (nom, script) in outils.iter().take(if gvisor { 2 } else { 1 }) {
        let f = e.bin.path().join(nom);
        std::fs::write(&f, script).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    e.regler_barriere(true, reglages).await;
    e
}

impl Env {
    async fn regler_barriere(&self, barriere: bool, mut reglages: Value) {
        if reglages["agents"].is_null() {
            reglages["agents"] = json!(two_agents());
        }
        reglages["strongBarrier"] = json!(barriere);
        let r = self.put_project(reglages).await;
        assert!(r.status().is_success(), "{}", r.text().await.unwrap());
    }

    /// Les conteneurs lancés : combien, et combien derrière la barrière.
    fn lances(&self) -> (usize, usize) {
        let journal = self.faux("moteur.log");
        let lances = || {
            let siens = journal.lines().filter(|l| l.starts_with("podman "));
            siens.filter(|l| l.contains(" run --rm"))
        };
        let gvisor = format!("--runtime {}/runsc", self.bin.path().display());
        let derriere = lances().filter(|l| l.contains(&gvisor)).count();
        (lances().count(), derriere)
    }

    async fn tester(&self) -> String {
        self.ok("a1", "lancer_recette", json!({ "nom": "tester" }))
            .await
    }
}

async fn refus(e: &Env, voulu: &str) {
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    let vu = c
        .expect("le refus", |v| {
            v["type"] == "agentState" && v["state"] == "error"
        })
        .await;
    assert!(vu["detail"].as_str().unwrap().contains(voulu), "{vu}");
    assert_eq!(e.lances().0, 0);
}

#[tokio::test]
async fn an_agent_and_a_recipe_run_behind_the_barrier() {
    let e = projet(true, json!({ "memory": 512, "cpus": 1 })).await;
    e.recettes(json!({ "tester": { "commande": "true" } }));
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(e.lances(), (1, 1));
    let dit = e.tester().await;
    assert!(dit.contains("a réussi"), "{dit}");
    assert_eq!(e.lances(), (2, 2));
    let journal = e.faux("moteur.log");
    assert!(journal.contains("-p CPUQuota=100% -p MemoryMax=512M"));
    // Le réglage change : l'agent repart, sans elle.
    e.regler_barriere(false, json!({})).await;
    c.say("encore").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(e.lances(), (3, 2));
}

#[tokio::test]
async fn nothing_leaves_without_gvisor() {
    let e = projet(false, json!({})).await;
    e.recettes(json!({ "tester": { "commande": "true" } }));
    let dit = e.tester().await;
    assert!(dit.contains("sudo binome barriere"), "{dit}");
    refus(&e, "sudo binome barriere").await;
}

#[tokio::test]
async fn what_it_cannot_hold_is_refused() {
    for (reglage, voulu) in [
        ("nestedPodman", "coupe l'un des deux"),
        ("projectContainer", "coupe l'un des deux"),
    ] {
        let e = projet(true, json!({ reglage: true })).await;
        refus(&e, voulu).await;
    }
    let e = projet(true, json!({ "containers": "off" })).await;
    e.recettes(json!({ "tester": { "commande": "true" } }));
    let dit = e.tester().await;
    assert!(dit.contains("demande un conteneur"), "{dit}");
    refus(&e, "demande un conteneur").await;
}

#[tokio::test]
async fn services_and_desktop_windows_are_refused() {
    let e = projet(true, json!({ "graphicApps": "desktop" })).await;
    e.services(COMPOSE);
    let dit = e
        .ok("a1", "lancer_recette", json!({ "nom": "services" }))
        .await;
    assert!(dit.contains("services ne partent pas"), "{dit}");
    e.recettes(json!({ "tester": { "commande": "true", "ecran": true } }));
    let dit = e.tester().await;
    assert!(dit.contains("sur le bureau"), "{dit}");
    assert_eq!(e.lances().0, 0);
}

/// L'application entière dans le vrai gVisor (docs/barriere.md), avec les
/// `podman`, `runsc` et `systemd-run` de la machine. Les images peuvent venir
/// d'une base toute prête, comme pour le conteneur de projet.
#[tokio::test]
#[ignore = "demande Podman, gVisor et systemd"]
async fn a_real_gvisor_runs_the_project() {
    let e = env_container(two_agents(), ContainerPref::Auto, &[]).await;
    app_approval(&e, "permission", "auto");
    for nom in ["podman", "runsc", "systemd-run"] {
        let chemin = std::env::var_os("PATH").unwrap();
        let vrai = std::env::split_paths(&chemin).map(|d| d.join(nom));
        let vrai = vrai.into_iter().find(|f| f.exists()).expect(nom);
        std::os::unix::fs::symlink(vrai, e.bin.path().join(nom)).unwrap();
    }
    e.state.agents().scan_and_connect().await;
    // Le réseau d'office : filtré, donc par les sockets de Binome.
    e.regler_barriere(true, json!({ "memory": 700, "cpus": 2 }))
        .await;
    e.recettes(json!({
        "tester": { "commande": "dmesg | head -1; free -m | sed -n 2p; echo \"chez $(pwd)\"; id -u; echo ecrit > depuis-le-conteneur" },
        "montrer": {
            "commande": "exec node -e 'require(\"http\").createServer((q, r) => r.end(\"page\")).listen(process.env.PORT)'",
            "serveur": true, "delai": 120
        }
    }));
    let dit = e.tester().await;
    println!("{dit}");
    assert!(dit.contains("Starting gVisor"), "{dit}");
    assert!(dit.contains("chez /projet\n0"), "{dit}");
    let ecrit = std::fs::read_to_string(e.travail().join("depuis-le-conteneur"));
    assert_eq!(ecrit.unwrap(), "ecrit\n");

    let dit = e
        .ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
        .await;
    println!("{dit}");
    assert!(dit.contains("répond"), "{dit}");

    e.join("Maître").await.say("bonjour").await;
    super::maitre::longtemps("la réponse de l'agent", async || {
        let vu = e.history().await["messages"].to_string();
        (vu.contains("Reçu : bonjour"), vu)
    })
    .await;
    e.state.emergency_stop(Some(&e.project)).await;
}
