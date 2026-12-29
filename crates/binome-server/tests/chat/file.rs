//! La file de tâches (`docs/file-de-taches.md`), de bout en bout : les tâches
//! d'une colonne vont aux agents libres, selon leur rôle.

use binome_core::{Actor, ActorKind, cartes as c};

use super::*;

fn humain() -> Actor {
    Actor {
        id: "h".into(),
        name: "Maître".into(),
        kind: ActorKind::Human,
    }
}

fn tache(titre: &str, colonne: &str, ordre: u32) -> Value {
    json!({ "titre": titre, "detail": "", "colonne": colonne, "ordre": ordre })
}

fn colonnes(role: &str) -> Value {
    json!({ "colonnes": [
        { "id": "idees", "nom": "Idées" },
        { "id": "faire", "nom": "À faire", "regle": "file" },
        { "id": "cours", "nom": "En cours" },
        { "id": "relire", "nom": "À relire", "regle": "file", "role": role },
        { "id": "relecture", "nom": "Relecture" },
        { "id": "fait", "nom": "Fait" }
    ] })
}

impl Env {
    async fn file(&self, role: &str) -> String {
        let texte = self
            .ok(
                "a1",
                "creer_carte",
                json!({ "modele": "file-de-taches", "titre": "File", "parametres": colonnes(role) }),
            )
            .await;
        second_word(&texte)
    }

    fn poser_taches(&self, acteur: &Actor, carte: &str, taches: &[(&str, Value)]) {
        let salle = self.state.room(&self.project).unwrap();
        salle
            .edit(acteur, "tâches", |d| {
                taches
                    .iter()
                    .try_for_each(|(cle, t)| c::ecrire_etat(d, carte, cle, Some(t)))
            })
            .unwrap();
    }

    fn tache(&self, carte: &str, cle: &str) -> Value {
        self.doc(|d| c::lire(d, carte).unwrap().etat[cle].clone())
    }

    /// « colonne agent statut » d'une tâche.
    fn ou(&self, carte: &str, cle: &str) -> String {
        let t = self.tache(carte, cle);
        let mot = |v: &Value| v.as_str().unwrap_or("-").to_string();
        let p = &t["prise"];
        format!(
            "{} {} {}",
            mot(&t["colonne"]),
            mot(&p["nom"]),
            mot(&p["statut"])
        )
    }

    async fn attend(&self, carte: &str, cle: &str, voulu: &str) {
        for _ in 0..200 {
            if self.ou(carte, cle) == voulu {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("{cle} : « {} », pas « {voulu} »", self.ou(carte, cle));
    }

    /// Laisse à la file le temps de se tromper.
    async fn souffler(&self) {
        tokio::time::sleep(Duration::from_millis(300)).await;
    }

    async fn dits(&self, auteur: &str) -> Vec<String> {
        messages(&self.history().await)
            .iter()
            .filter(|m| m["authorId"].as_str().unwrap().starts_with(auteur))
            .map(|m| m["text"].as_str().unwrap().to_string())
            .collect()
    }
}

#[tokio::test]
async fn tasks_go_to_free_agents_one_each_and_the_next_when_done() {
    let e = env(two_agents()).await;
    let k = e.file("").await;
    let mut premiere = tache("Un", "faire", 1);
    premiere["detail"] = json!("Le détail.");
    e.poser_taches(
        &humain(),
        &k,
        &[
            ("tache:3", tache("Trois", "faire", 3)),
            ("tache:2", tache("Deux", "faire", 2)),
            ("tache:1", premiere),
        ],
    );
    // Le faux harness finit son tour sans rendre la tâche : il la garde.
    e.attend(&k, "tache:1", "cours Assistant attente").await;
    e.attend(&k, "tache:2", "cours Critique attente").await;
    assert_eq!(e.ou(&k, "tache:3"), "faire - -");
    let recus = e.dits("carte:").await;
    assert_eq!(recus.len(), 2, "{recus:?}");
    assert!(
        recus.iter().any(|r| r.starts_with(
            "[carte « File »] Cette tâche est pour toi : « Un » (tache:1).\nLe détail.\nQuand elle est finie, appelle finir_tache"
        )),
        "{recus:?}"
    );

    // Rendue : elle passe dans la file suivante, et l'agent prend la suite.
    let dit = e
        .ok("a2", "finir_tache", json!({ "resultat": " C'est fait. " }))
        .await;
    assert_eq!(dit, "« Deux » est finie.");
    e.attend(&k, "tache:3", "cours Critique attente").await;
    let t = e.tache(&k, "tache:2");
    assert_eq!(t["colonne"], "relire");
    assert_eq!(
        t["resultat"],
        json!({ "nom": "Critique", "texte": "C'est fait." })
    );

    // Le suivant de la chaîne lit ce qui a été dit.
    e.ok("a1", "finir_tache", json!({ "resultat": "ok" })).await;
    e.attend(&k, "tache:2", "relecture Assistant attente").await;
    let recus = e.dits("carte:").await;
    assert!(
        recus.iter().any(|r| r.contains("« Deux »")
            && r.contains("Ce qu'en a dit « Critique » avant toi : C'est fait.")),
        "{recus:?}"
    );
    e.ok("a1", "finir_tache", json!({ "resultat": "ok" })).await;
    assert_eq!(e.ou(&k, "tache:2"), "fait - -");
}

#[tokio::test]
async fn an_agent_busy_in_a_thread_gets_no_task() {
    let e = env(two_agents()).await;
    let k = e.file("").await;
    let mut c = e.join("Maître").await;
    let fil = c.open_channel(Some("Ailleurs"), &["a1"]).await;
    c.say_in(fil["id"].as_str().unwrap(), "sois lent").await;
    c.expect("il travaille", |v| v["type"] == "chunk").await;
    e.poser_taches(&humain(), &k, &[("tache:1", tache("Un", "faire", 1))]);
    e.attend(&k, "tache:1", "cours Critique attente").await;
    c.send(json!({ "type": "stop" })).await;
}

#[tokio::test]
async fn a_queue_with_a_role_waits_for_an_agent_that_has_it() {
    let e = env(two_agents()).await;
    let k = e.file("Relecteur").await;
    let mut voulue = tache("Tester", "faire", 1);
    voulue["role"] = json!("testeur");
    e.poser_taches(
        &humain(),
        &k,
        &[
            ("tache:1", tache("Relire", "relire", 1)),
            ("tache:2", tache("Relire encore", "relire", 2)),
            ("tache:3", voulue),
        ],
    );
    let attendu = [
        "La tâche « Tester » attend dans la carte « File » : aucun agent n'a le rôle « testeur ». Donne-le à un agent dans les réglages du projet, ou change le rôle de la colonne.",
        "La tâche « Relire » attend dans la carte « File » : aucun agent n'a le rôle « Relecteur ». Donne-le à un agent dans les réglages du projet, ou change le rôle de la colonne.",
    ];
    for _ in 0..100 {
        if e.dits("system").await.len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(e.dits("system").await, attendu, "une fois par rôle");

    let mut critique = agent("a2", "Critique");
    critique["role"] = json!("relecteur");
    e.set_agents(vec![agent("a1", "Assistant"), critique]).await;
    e.attend(&k, "tache:1", "relecture Critique attente").await;
    assert_eq!(e.ou(&k, "tache:2"), "relire - -");
    assert_eq!(e.ou(&k, "tache:3"), "faire - -");
    // Un rôle en lecture seule rend quand même sa tâche.
    e.ok("a2", "finir_tache", json!({ "resultat": "rien à dire" }))
        .await;
    e.attend(&k, "tache:2", "relecture Critique attente").await;
}

#[tokio::test]
async fn a_moved_or_blocked_task_frees_its_agent() {
    let e = env(vec![agent("a1", "Assistant")]).await;
    let k = e.file("").await;
    e.poser_taches(
        &humain(),
        &k,
        &[
            ("tache:1", tache("Un", "faire", 1)),
            ("tache:2", tache("Deux", "faire", 2)),
        ],
    );
    e.attend(&k, "tache:1", "cours Assistant attente").await;
    let mut t = e.tache(&k, "tache:1");
    t["colonne"] = json!("idees");
    e.poser_taches(&humain(), &k, &[("tache:1", t)]);
    e.attend(&k, "tache:2", "cours Assistant attente").await;
    assert_eq!(e.ou(&k, "tache:1"), "idees - -", "la prise est effacée");

    let dit = e
        .ok(
            "a1",
            "finir_tache",
            json!({ "resultat": "Pas d'accès.", "bloquee": true }),
        )
        .await;
    assert_eq!(
        dit,
        "« Deux » est marquée bloquée : l'humain la verra sur la carte."
    );
    assert_eq!(e.ou(&k, "tache:2"), "cours Assistant bloquee");
    let refus = e
        .fails("a1", "finir_tache", json!({ "resultat": "encore" }))
        .await;
    assert!(refus.starts_with("Tu n'as pas de tâche"));
    // Remise dans la file, elle repart avec la raison.
    let mut t = e.tache(&k, "tache:2");
    t["colonne"] = json!("faire");
    e.poser_taches(&humain(), &k, &[("tache:2", t)]);
    e.attend(&k, "tache:2", "cours Assistant attente").await;
    assert!(
        e.dits("carte:")
            .await
            .last()
            .unwrap()
            .contains("Pas d'accès.")
    );

    // L'agent quitte le projet : sa tâche n'est plus à personne.
    e.set_agents(vec![agent("a9", "Autre")]).await;
    e.attend(&k, "tache:2", "cours - -").await;
}

#[tokio::test]
async fn nothing_is_given_while_paused_or_stopped() {
    let e = env(vec![agent("a1", "Assistant")]).await;
    let mut c = e.join("Maître").await;
    let k = e.file("").await;
    e.sur_agent("a1", "pause", json!({ "pause": true })).await;
    e.poser_taches(&humain(), &k, &[("tache:1", tache("Un", "faire", 1))]);
    e.souffler().await;
    assert_eq!(e.ou(&k, "tache:1"), "faire - -");
    assert_eq!(e.dits("system").await.len(), 1, "seulement la pause");
    e.sur_agent("a1", "pause", json!({ "pause": false })).await;
    e.attend(&k, "tache:1", "cours Assistant attente").await;

    e.state.emergency_stop(Some(&e.project)).await;
    e.poser_taches(
        &humain(),
        &k,
        &[
            ("tache:1", Value::Null),
            ("tache:2", tache("Deux", "faire", 1)),
        ],
    );
    e.souffler().await;
    assert_eq!(e.ou(&k, "tache:2"), "faire - -");
    // L'humain écrit : tout reprend.
    c.say("on reprend").await;
    e.attend(&k, "tache:2", "cours Assistant attente").await;
}

#[tokio::test]
async fn a_task_waiting_when_the_project_opens_is_given() {
    let e = env(two_agents()).await;
    let k = e.file("Relecteur").await;
    e.poser_taches(&humain(), &k, &[("tache:1", tache("Un", "faire", 1))]);
    e.attend(&k, "tache:1", "cours Assistant attente").await;
    e.poser_taches(&humain(), &k, &[("tache:2", tache("Deux", "relire", 1))]);
    e.souffler().await;
    e.state.flush_all();

    let magasin = Store::open(e.data.path()).unwrap();
    magasin
        .update_project(&e.project, |p| p.agents[1].role = Some("relecteur".into()))
        .unwrap();
    let encore = AppState::new(magasin, TOKEN);
    let salle = encore.room(&e.project).unwrap();
    let colonne = || salle.read(|d| c::lire(d, &k).unwrap().etat["tache:2"]["colonne"].clone());
    for _ in 0..100 {
        if colonne() == "relecture" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(colonne(), "relecture");
    let tenue = salle.read(|d| c::lire(d, &k).unwrap().etat["tache:1"]["prise"]["nom"].clone());
    assert_eq!(tenue, "Assistant", "elle reste à son agent");
}

#[tokio::test]
async fn a_queue_nobody_looks_at_stops_after_a_hundred_tasks() {
    let e = env(vec![agent("a1", "Assistant")]).await;
    let k = e.file("").await;
    let robot = Actor {
        id: "a1".into(),
        name: "Assistant".into(),
        kind: ActorKind::Agent,
    };
    let taches: Vec<(String, Value)> = (0..102)
        .map(|i| (format!("tache:{i}"), tache(&format!("T{i}"), "faire", i)))
        .collect();
    let taches: Vec<(&str, Value)> = taches
        .iter()
        .map(|(c, t)| (c.as_str(), t.clone()))
        .collect();
    e.poser_taches(&robot, &k, &taches);
    for i in 0..100 {
        e.attend(&k, &format!("tache:{i}"), "cours Assistant attente")
            .await;
        // Sans quoi la file « À relire » lui en donnerait d'autres.
        e.poser_taches(&robot, &k, &[(&format!("tache:{i}"), Value::Null)]);
    }
    e.souffler().await;
    assert_eq!(e.ou(&k, "tache:100"), "faire - -");
    let dits = e.dits("system").await;
    assert_eq!(
        dits,
        [
            "La carte « File » a donné 100 tâches sans que tu y touches : la file s'arrête là. Ajoute ou déplace une tâche pour qu'elle reprenne."
        ]
    );
    e.poser_taches(&humain(), &k, &[("tache:x", tache("X", "idees", 1))]);
    e.attend(&k, "tache:100", "cours Assistant attente").await;
}
