//! Le mode tournoi (`docs/tournoi.md`), de bout en bout : la même tâche à
//! plusieurs coureurs, chacun dans sa copie, puis un seul travail gardé.

use std::time::Instant;

use binome_core::{Actor, cartes as c};

use super::*;

impl Env {
    async fn tournoi(&self) -> String {
        let args = json!({ "modele": "tournoi", "titre": "Essai" });
        second_word(&self.ok("a1", "creer_carte", args).await)
    }

    async fn tournoi_api(&self, methode: &str, reste: &str, corps: Value) -> (u16, String) {
        let url = format!(
            "http://{}/api/projects/{}/tournois/{reste}",
            self.host, self.project
        );
        let r = http()
            .request(methode.parse().unwrap(), url)
            .header("x-binome-token", TOKEN)
            .json(&corps)
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    async fn courir(&self, carte: &str, corps: Value) {
        let (statut, dit) = self.tournoi_api("POST", carte, corps).await;
        assert_eq!((statut, dit.as_str()), (204, ""));
    }

    fn etat_tournoi(&self, carte: &str) -> Value {
        self.doc(|d| c::lire(d, carte).unwrap().etat.get("tournoi").cloned())
            .unwrap_or_default()
    }

    async fn tournoi_fini(&self, carte: &str) -> Value {
        for _ in 0..400 {
            let t = self.etat_tournoi(carte);
            if t["etat"] == "fini" {
                return t;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("pas fini : {}", self.etat_tournoi(carte));
    }

    /// Les agents du projet, une fois les coureurs partis.
    async fn seuls(&self, noms: &[&str]) {
        let mut vus = Vec::new();
        for _ in 0..200 {
            vus = self.agents_now();
            if vus
                .iter()
                .map(|a| a["name"].as_str().unwrap())
                .eq(noms.iter().copied())
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("{vus:?}");
    }

    async fn du_systeme(&self) -> Vec<String> {
        messages(&self.history().await)
            .iter()
            .filter(|m| m["authorId"] == "system")
            .map(|m| m["text"].as_str().unwrap().to_string())
            .collect()
    }
}

fn deux(tache: &str) -> Value {
    json!({ "consigne": tache, "coureurs": [
        { "harness": "opencode" },
        { "harness": "opencode", "model": "fournisseur/rapide" }
    ] })
}

fn etats(t: &Value) -> Vec<&str> {
    let coureurs = t["coureurs"].as_array().unwrap();
    coureurs
        .iter()
        .map(|c| c["etat"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn each_model_works_in_its_copy_and_one_work_is_kept() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("a.txt", "un\n");
    let k = e.tournoi().await;
    e.courir(&k, deux("code:ecrit a.txt deux\\n")).await;
    let t = e.tournoi_fini(&k).await;
    assert_eq!(etats(&t), ["fini", "fini"], "{t}");
    let noms: Vec<&Value> = (0..2).map(|i| &t["coureurs"][i]["nom"]).collect();
    assert_eq!(noms, ["opencode", "rapide"]);
    let second = &t["coureurs"][1];
    assert!(
        second["dit"]
            .as_str()
            .unwrap()
            .contains("Fichiers changés.")
    );
    assert_eq!(second["somme"]["tours"], 1);
    assert_eq!(e.lu("a.txt").unwrap(), "un\n", "rien n'entre sans choix");
    e.seuls(&["Assistant", "Critique"]).await;

    // Les copies survivent à leurs agents.
    let copies = e.code_get("copies").await;
    assert_eq!(copies.as_array().unwrap().len(), 2);
    let sceau = copies
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == second["id"])
        .unwrap()["sceau"]
        .clone();
    assert_eq!(
        e.du_systeme().await,
        ["Tournoi « Essai » : 2 modèles sur 2 ont fini. Compare et choisis dans la carte."]
    );
    // La tâche se suit dans son canal, pas dans le fil.
    let canal = e.history().await["channels"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["name"] == "Tournoi · Essai");
    assert!(canal);

    let choisir = format!("{k}/choisir");
    let faux = json!({ "coureur": second["id"], "sceau": "vieux" });
    let (statut, dit) = e.tournoi_api("POST", &choisir, faux).await;
    assert_eq!(statut, 409);
    assert!(dit.contains("a changé entre-temps"), "{dit}");
    let bon = json!({ "coureur": second["id"], "sceau": sceau });
    let (statut, dit) = e.tournoi_api("POST", &choisir, bon).await;
    assert_eq!((statut, dit.as_str()), (200, r#"["a.txt"]"#));
    assert_eq!(e.lu("a.txt").unwrap(), "deux\n");
    assert_eq!(e.etat_tournoi(&k)["choisi"], second["id"]);
    let versions = e.versions().await;
    assert_eq!(versions.len(), 1);
    let titre = &versions[0];
    assert!(titre.starts_with("rapide : Tournoi : code:"), "{titre}");

    // La carte resservira.
    e.courir(&k, deux("dis:rien à faire")).await;
    let t = e.tournoi_fini(&k).await;
    assert_eq!(t["choisi"], Value::Null);
    let (statut, dit) = e
        .tournoi_api(
            "POST",
            &choisir,
            json!({ "coureur": t["coureurs"][0]["id"] }),
        )
        .await;
    assert_eq!(statut, 409, "il n'a rien changé : {dit}");
}

#[tokio::test]
async fn a_judge_flow_advises_or_decides() {
    let e = env(two_agents()).await;
    let juge = json!({
        "nom": "Juge", "noeuds": [
            { "nom": "Départ", "sorte": "depart", "params": { "champs": [
                { "nom": "tache", "type": "texte_long" }, { "nom": "travaux", "type": "texte_long" } ] } },
            { "nom": "Tri", "sorte": "script", "params": { "langage": "python", "code":
                "import json, sys\ne = json.load(sys.stdin)\nassert e['tache'].startswith('code:'), e\nassert '## 2. rapide' in e['travaux'] and '+deux' in e['travaux'], e\nprint(json.dumps({'choix': 2, 'raison': 'Plus court.'}))",
                "entree": { "tache": "{{ entree.tache }}", "travaux": "{{ entree.travaux }}" } } },
            { "nom": "Résultat", "sorte": "resultat", "params": { "valeur": "{{ tri.sortie }}" } } ],
        "liens": [{ "de": "Départ", "vers": "Tri" }, { "de": "Tri", "vers": "Résultat" }]
    });
    let flux = binome_flux::Flux::lire(&juge).unwrap();
    let h = Actor::system();
    let salle = e.state.room(&e.project).unwrap();
    salle
        .edit(&h, "flux", |d| binome_flux::doc::creer(d, &flux))
        .unwrap();
    let k = e.tournoi().await;
    let mut d = deux("code:ecrit a.txt deux\\n");
    d["juge"] = json!("Juge");
    e.courir(&k, d.clone()).await;
    let t = e.tournoi_fini(&k).await;
    assert_eq!(
        t["avis"],
        json!({ "coureur": t["coureurs"][1]["id"], "raison": "Plus court." })
    );
    assert_eq!((&t["choisi"], e.lu("a.txt")), (&Value::Null, None));
    let dit = "Tournoi « Essai » : le juge garderait « rapide ». Compare et choisis dans la carte.";
    e.attend_du_systeme(dit).await;

    d["seul"] = json!(true);
    e.courir(&k, d).await;
    let dit = "Tournoi « Essai » : le juge garderait « rapide ». Son travail est dans le projet, en une version que tu peux annuler : a.txt.";
    e.attend_du_systeme(dit).await;
    assert_eq!(e.lu("a.txt").unwrap(), "deux\n");
    let t = e.etat_tournoi(&k);
    assert_eq!(t["choisi"], t["coureurs"][1]["id"]);
}

impl Env {
    async fn attend_du_systeme(&self, voulu: &str) {
        for _ in 0..300 {
            if self.du_systeme().await.iter().any(|d| d == voulu) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("{:?}", self.du_systeme().await);
    }
}

#[tokio::test]
async fn a_running_tournament_stops_and_leaves_no_agent() {
    let e = env_mcp(two_agents()).await;
    let k = e.tournoi().await;
    e.courir(&k, deux("code:ecrit a.txt deux\\n\nattend jamais"))
        .await;
    let t = e.etat_tournoi(&k);
    assert_eq!((&t["etat"], etats(&t)), (&json!("court"), vec!["court"; 2]));
    let id = t["coureurs"][0]["id"].as_str().unwrap().to_string();
    let refus = e.fails(&id, "rendre_copie", json!({ "resume": "x" })).await;
    assert!(refus.starts_with("Dans un tournoi, c'est l'humain qui choisit"));
    let (statut, dit) = e.tournoi_api("POST", &k, deux("x")).await;
    assert_eq!(
        (statut, dit.as_str()),
        (409, "Ce tournoi est déjà en cours.")
    );
    let (statut, dit) = e
        .tournoi_api("POST", &format!("{k}/choisir"), json!({ "coureur": id }))
        .await;
    assert_eq!(statut, 409);
    assert!(dit.starts_with("Attends la fin du tournoi"));

    let (statut, _) = e.tournoi_api("DELETE", &k, Value::Null).await;
    assert_eq!(statut, 204);
    assert_eq!(etats(&e.etat_tournoi(&k)), ["arrete", "arrete"]);
    e.seuls(&["Assistant", "Critique"]).await;

    // La carte supprimée emporte son tournoi.
    e.courir(&k, deux("code:attend jamais")).await;
    let salle = e.state.room(&e.project).unwrap();
    salle
        .edit(&Actor::system(), "suppression", |d| {
            binome_core::ops::delete_element(d, &k)
        })
        .unwrap();
    e.seuls(&["Assistant", "Critique"]).await;
}

#[tokio::test]
async fn a_failing_model_does_not_stop_the_others_and_bad_requests_say_why() {
    let e = env_with(two_agents(), |s| {
        let mut r = s.settings().unwrap();
        // Un secours fausserait la comparaison : il ne sert pas ici.
        r.model_fallback = vec![serde_json::from_value(json!({ "harness": "opencode" })).unwrap()];
        s.save_settings(&r).unwrap();
    })
    .await;
    let k = e.tournoi().await;
    let d = json!({ "consigne": "code:ecrit a.txt a", "coureurs": [
        { "harness": "opencode" }, { "harness": "absent" } ] });
    e.courir(&k, d).await;
    let t = e.tournoi_fini(&k).await;
    assert_eq!(etats(&t), ["fini", "echec"]);
    assert!(
        t["coureurs"][1]["dit"]
            .as_str()
            .unwrap()
            .contains("introuvable"),
        "{t}"
    );
    assert_eq!(
        e.du_systeme().await.last().unwrap(),
        "Tournoi « Essai » : 1 modèle sur 2 a fini. Compare et choisis dans la carte."
    );

    let refus = |d: Value| {
        let (e, k) = (&e, &k);
        async move {
            let (statut, dit) = e.tournoi_api("POST", k, d).await;
            assert_eq!(statut, 409);
            dit
        }
    };
    let mut un = deux("x");
    un["coureurs"].as_array_mut().unwrap().pop();
    assert_eq!(refus(un).await, "Un tournoi oppose de 2 à 6 modèles.");
    assert_eq!(refus(deux(" ")).await, "Écris la tâche à donner.");
    let mut sans = deux("x");
    sans["juge"] = json!("Absent");
    assert_eq!(refus(sans).await, "Le projet n'a pas de flux « Absent ».");
    let kanban = second_word(
        &e.ok("a1", "creer_carte", json!({ "modele": "kanban" }))
            .await,
    );
    let (statut, dit) = e.tournoi_api("POST", &kanban, deux("x")).await;
    assert_eq!(
        (statut, dit.as_str()),
        (409, "Cette carte n'est pas un tournoi.")
    );
}

#[tokio::test]
async fn the_supplied_judge_needs_an_agent_of_the_project() {
    let e = env(two_agents()).await;
    let k = e.tournoi().await;
    let mut d = deux("x");
    d["juge"] = json!("livre:departager");
    e.courir(&k, d.clone()).await;
    e.tournoi_fini(&k).await;

    // Une carte garde son tournoi quand le dernier agent part.
    e.set_agents(vec![]).await;
    let (statut, dit) = e.tournoi_api("POST", &k, d).await;
    assert_eq!(
        (statut, dit.as_str()),
        (409, "Le juge a besoin d'un agent dans le projet.")
    );
}

#[tokio::test]
async fn a_tournament_cut_by_a_restart_is_said_stopped() {
    let e = env(two_agents()).await;
    let k = e.tournoi().await;
    e.courir(&k, deux("code:attend jamais")).await;
    e.state.flush_all();
    let encore = AppState::new(Store::open(e.data.path()).unwrap(), TOKEN);
    let salle = encore.room(&e.project).unwrap();
    let t = salle.read(|d| c::lire(d, &k).unwrap().etat["tournoi"].clone());
    assert_eq!((&t["etat"], etats(&t)), (&json!("fini"), vec!["arrete"; 2]));
    e.tournoi_api("DELETE", &k, Value::Null).await;
}

#[tokio::test]
async fn a_model_stopped_alone_is_said_stopped_not_failed() {
    let e = env(two_agents()).await;
    let mut m = e.join("Maître").await;
    let k = e.tournoi().await;
    e.courir(&k, deux("code:attend jamais")).await;
    for _ in 0..400 {
        if e.alive_pids().len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    for c in e.etat_tournoi(&k)["coureurs"].as_array().unwrap() {
        m.send(json!({ "type": "stop", "agentId": c["id"] })).await;
    }
    let t = e.tournoi_fini(&k).await;
    assert_eq!(etats(&t), ["arrete", "arrete"]);
    assert_eq!(t["coureurs"][0]["dit"], "");
}

#[tokio::test]
async fn an_archived_project_runs_no_tournament() {
    let e = env(two_agents()).await;
    let k = e.tournoi().await;
    e.put_project(json!({ "agents": two_agents(), "archived": true }))
        .await;
    let (statut, dit) = e.tournoi_api("POST", &k, deux("x")).await;
    assert_eq!(statut, 409);
    assert_eq!(dit, "Ce projet ne se change plus : rien ne peut y courir.");
}

#[tokio::test]
async fn the_judge_stops_with_its_tournament() {
    let e = env(two_agents()).await;
    let (parti, fini) = (e.data.path().join("parti"), e.data.path().join("fini"));
    let code = format!(
        "import time\nopen({parti:?}, 'w').close()\ntime.sleep(1)\nopen({fini:?}, 'w').close()\nprint('{{}}')"
    );
    let juge = json!({
        "nom": "Lent", "noeuds": [
            { "nom": "Départ", "sorte": "depart", "params": { "champs": [
                { "nom": "tache", "type": "texte_long" }, { "nom": "travaux", "type": "texte_long" } ] } },
            { "nom": "Tri", "sorte": "script", "params": { "langage": "python", "code": code, "entree": {} } } ],
        "liens": [{ "de": "Départ", "vers": "Tri" }]
    });
    let flux = binome_flux::Flux::lire(&juge).unwrap();
    let salle = e.state.room(&e.project).unwrap();
    salle
        .edit(&Actor::system(), "flux", |d| {
            binome_flux::doc::creer(d, &flux)
        })
        .unwrap();
    let k = e.tournoi().await;
    let mut d = deux("code:ecrit a.txt deux\\n");
    d["juge"] = json!("Lent");
    e.courir(&k, d).await;
    for _ in 0..400 {
        if parti.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(parti.exists());
    assert_eq!(e.etat_tournoi(&k)["etat"], "juge");
    let (statut, _) = e.tournoi_api("DELETE", &k, Value::Null).await;
    assert_eq!(statut, 204);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(!fini.exists(), "le juge a continué");
}

#[tokio::test]
async fn a_tournament_stopped_while_it_gets_ready_never_runs() {
    let e = env(two_agents()).await;
    // De quoi laisser le temps d'arrêter pendant les copies.
    for i in 0..1500 {
        e.ecrire_fichier(&format!("d/{i}.txt"), "x");
    }
    let k = e.tournoi().await;
    let arreter = async {
        let limite = Instant::now() + Duration::from_secs(20);
        while e.agents_now().len() < 3 {
            assert!(Instant::now() < limite, "aucun coureur créé");
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert_eq!(e.etat_tournoi(&k), Value::Null, "déjà prêt");
        assert_eq!(e.tournoi_api("DELETE", &k, Value::Null).await.0, 204);
    };
    tokio::join!(e.courir(&k, deux("code:attend jamais")), arreter);
    assert_eq!(etats(&e.tournoi_fini(&k).await), ["arrete", "arrete"]);
    e.seuls(&["Assistant", "Critique"]).await;
}
