//! Notifier l'agent des changements, observer un élément (chantier 3,
//! `docs/notifier.md`) : le bouton « Notifier l'agent », le compteur des
//! changements en attente, les outils `observer_element`, `ne_plus_observer`
//! et `lister_observations`. Toujours le faux harness de `chat.rs`.

use binome_core::loro::{ExportMode, LoroDoc};
use binome_core::protocol::Frame;

use super::*;

/// Un onglet de l'humain avec sa copie du document : ses modifications
/// partent comme celles d'un navigateur (un pair Loro à lui).
struct Humain {
    c: Client,
    doc: LoroDoc,
}

impl Env {
    async fn humain(&self, name: &str) -> Humain {
        Humain {
            c: self.join(name).await,
            doc: LoroDoc::new(),
        }
    }

    /// L'id de l'observation dans une réponse de `observer_element`.
    async fn observe(&self, agent: &str, args: Value) -> String {
        let text = self.ok(agent, "observer_element", args).await;
        text.split("(observation ")
            .nth(1)
            .and_then(|rest| rest.split(')').next())
            .unwrap_or_else(|| panic!("pas d'id d'observation : {text}"))
            .to_string()
    }
}

impl Humain {
    /// Rattrape le document du moteur, applique `f`, valide et envoie.
    async fn edit(&mut self, e: &Env, f: impl FnOnce(&LoroDoc)) {
        let snapshot = e.state.room(&e.project).unwrap().snapshot().unwrap();
        self.doc.import(&snapshot).unwrap();
        let before = self.doc.oplog_vv();
        f(&self.doc);
        self.doc.commit();
        let update = self.doc.export(ExportMode::updates(&before)).unwrap();
        self.c
            .ws
            .send(Message::Binary(Frame::Update(update).encode().into()))
            .await
            .unwrap();
    }

    async fn retype(&mut self, e: &Env, id: &str, text: &str) {
        let id = id.to_string();
        let text = text.to_string();
        self.edit(e, move |d| {
            binome_core::ops::set_element_text(d, &id, &text).unwrap()
        })
        .await;
    }

    /// Attend que le dernier compteur reçu soit `counts` (les autres agents
    /// comptent aussi) ; il a pu arriver pendant l'attente d'une autre trame.
    async fn pending(&mut self, counts: Value) {
        if self.c.pending == counts {
            return;
        }
        self.c
            .expect(&format!("compteur {counts}"), |v| {
                v["type"] == "pending" && v["counts"] == counts
            })
            .await;
    }
}

fn is_text(start: impl Into<String>) -> impl Fn(&Value) -> bool {
    let start = start.into();
    move |v| {
        v["type"] == "message"
            && v["message"]["text"]
                .as_str()
                .is_some_and(|t| t.starts_with(&start))
    }
}

async fn note(e: &Env, text: &str) -> String {
    second_word(
        &e.ok(
            "a1",
            "ajouter_note",
            json!({ "texte": text, "x": 0, "y": 0 }),
        )
        .await,
    )
}

#[tokio::test]
async fn the_notify_button_sends_the_human_changes_to_the_chosen_agents() {
    let e = env(two_agents()).await;
    let id = note(&e, "Idée").await;
    let mut h = e.humain("Maître").await;
    // À la connexion : rien en attente, l'agent a fait la note lui-même.
    h.pending(json!({ "a1": 0, "a2": 0 })).await;

    h.retype(&e, &id, "Idée retenue").await;
    h.pending(json!({ "a1": 1, "a2": 1 })).await;

    // Sans choix : l'agent par défaut.
    h.c.send(json!({ "type": "notify" })).await;
    let sent =
        h.c.expect("notification", is_text("@Assistant Changements"))
            .await;
    let expected = format!(
        "@Assistant Changements du canevas depuis ta dernière notification :\n\n\
         Canevas « Canevas principal » (id root) :\n\
         - note {id} : texte modifié\n  avant : « Idée »\n  après : « Idée retenue »\n\n\
         Relis le canevas avec lire_canevas pour le détail."
    );
    assert_eq!(sent["message"]["text"], expected);
    assert_eq!(sent["message"]["authorName"], "Maître");
    assert_eq!(sent["message"]["authorKind"], "human");
    h.pending(json!({ "a1": 0, "a2": 1 })).await;
    h.c.expect("réponse", is_message("Assistant", "done")).await;
    let prompts = e.prompts_of("Assistant");
    assert!(
        prompts.last().unwrap().last().unwrap().ends_with(&expected),
        "{prompts:?}"
    );
    // Critique n'a rien reçu.
    assert!(e.prompts_of("Critique").is_empty());

    // Un autre agent, choisi dans le menu.
    h.c.send(json!({ "type": "notify", "agentId": "a2" })).await;
    h.c.expect("à Critique", is_text("@Critique Changements"))
        .await;
    h.pending(json!({ "a1": 0, "a2": 0 })).await;
    h.c.expect("réponse", is_message("Critique", "done")).await;

    // Rien en attente : rien n'est envoyé.
    h.c.send(json!({ "type": "notify", "all": true })).await;
    let quiet = e.quiet().await;
    let notifications = messages(&quiet)
        .iter()
        .filter(|m| {
            m["authorKind"] == "human"
                && m["text"]
                    .as_str()
                    .unwrap()
                    .contains("Changements du canevas")
        })
        .count();
    assert_eq!(notifications, 2);

    // Une note de l'agent ajoutée puis supprimée par l'humain depuis la
    // dernière notification : il n'y a rien à dire.
    let b = second_word(
        &e.ok(
            "a2",
            "ajouter_note",
            json!({ "texte": "Autre", "x": 0, "y": 300 }),
        )
        .await,
    );
    h.edit(&e, |d| binome_core::ops::delete_element(d, &b).unwrap())
        .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        serde_json::to_value(e.state.room(&e.project).unwrap().pending_counts()).unwrap(),
        json!({ "a1": 0, "a2": 0 })
    );

    // @tous : chaque agent reçoit ce qu'il n'a pas vu.
    h.edit(&e, |d| binome_core::ops::delete_element(d, &id).unwrap())
        .await;
    h.pending(json!({ "a1": 1, "a2": 1 })).await;
    h.c.send(json!({ "type": "notify", "all": true })).await;
    h.c.expect("à Assistant", is_text("@Assistant Changements"))
        .await;
    h.c.expect("à Critique", is_text("@Critique Changements"))
        .await;
    let quiet = e.quiet().await;
    let last = texts(&quiet, "Maître").pop().unwrap();
    assert!(
        last.contains(&format!("- note {id} supprimée : « Idée retenue »")),
        "{last}"
    );
}

#[tokio::test]
async fn the_last_notification_point_survives_a_restart_of_the_engine() {
    let e = env(two_agents()).await;
    let id = note(&e, "Idée").await;
    let mut h = e.humain("Maître").await;
    h.pending(json!({ "a1": 0, "a2": 0 })).await;
    h.retype(&e, &id, "Idée 2").await;
    h.pending(json!({ "a1": 1, "a2": 1 })).await;
    h.c.send(json!({ "type": "notify" })).await;
    h.pending(json!({ "a1": 0, "a2": 1 })).await;
    e.quiet().await;
    e.state.flush_all();

    // Un autre moteur rouvre le projet : nouveau pair Loro, mêmes points.
    let again = AppState::new(Store::open(e.data.path()).unwrap(), TOKEN);
    let room = again.room(&e.project).unwrap();
    let counts = |room: &binome_server::Room| serde_json::to_value(room.pending_counts()).unwrap();
    assert_eq!(counts(&room), json!({ "a1": 0, "a2": 1 }));
    // Ce que fait un agent après la réouverture reste à lui.
    let agent = binome_core::Actor {
        id: "a1".into(),
        name: "Assistant".into(),
        kind: binome_core::ActorKind::Agent,
    };
    room.edit(&agent, "élément modifié", |d| {
        binome_core::ops::move_element(d, &id, 500.0, 0.0)
    })
    .unwrap();
    assert_eq!(counts(&room), json!({ "a1": 0, "a2": 1 }));
}

#[tokio::test]
async fn an_observed_note_notifies_its_agent_once_the_human_is_done() {
    let e = env(two_agents()).await;
    let id = note(&e, "Brouillon").await;
    let other = note(&e, "Ailleurs").await;
    let obs = e
        .observe(
            "a1",
            json!({ "id": id, "action": "notifier", "consigne": "Corrige les fautes.", "delai": 0.4 }),
        )
        .await;
    // Rangée dans le document : visible et synchronisée.
    let stored = e.doc(|d| binome_core::observations::get(d, &obs).unwrap());
    assert_eq!(stored.element.as_deref(), Some(id.as_str()));
    assert_eq!(
        (stored.agent.as_str(), stored.agent_name.as_str()),
        ("a1", "Assistant")
    );
    assert_eq!(stored.delay_ms, Some(400));

    let mut h = e.humain("Maître").await;
    // L'humain tape : chaque frappe repousse le déclenchement.
    for text in ["Brouillon r", "Brouillon re", "Brouillon relu"] {
        h.retype(&e, &id, text).await;
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    // Un autre élément ne compte pas pour cette observation.
    h.retype(&e, &other, "Ailleurs aussi").await;
    let message =
        h.c.expect("observation", is_text("@Assistant Observation"))
            .await;
    assert_eq!(message["message"]["authorKind"], "system");
    assert_eq!(
        message["message"]["text"],
        format!(
            "@Assistant Observation {obs} : l'humain a fini de modifier la note {id}.\n\n\
             Canevas « Canevas principal » (id root) :\n\
             - note {id} : texte modifié\n  avant : « Brouillon »\n  après : « Brouillon relu »\n\n\
             Consigne : Corrige les fautes.\n\n\
             Relis le canevas avec lire_canevas pour le détail."
        )
    );
    h.c.expect("réponse", is_message("Assistant", "done")).await;
    let quiet = e.quiet().await;
    let fired = messages(&quiet)
        .iter()
        .filter(|m| {
            m["authorKind"] == "system" && m["text"].as_str().unwrap().contains("Observation")
        })
        .count();
    assert_eq!(fired, 1, "un seul déclenchement pour toute la frappe");
    // Le bouton, lui, garde son propre point : la note compte encore.
    h.pending(json!({ "a1": 2, "a2": 2 })).await;

    // Listée, puis retirée : plus rien ne part.
    let list = e.ok("a2", "lister_observations", json!({})).await;
    assert_eq!(
        list,
        format!(
            "- {obs} : la note {id} « Brouillon relu », par Assistant → notifier, délai 0,4 s, consigne : « Corrige les fautes. »"
        )
    );
    assert_eq!(
        e.fails("a2", "ne_plus_observer", json!({ "id": obs }))
            .await,
        format!("L'observation {obs} est celle de Assistant : tu ne peux retirer que les tiennes.")
    );
    assert_eq!(
        e.ok("a1", "ne_plus_observer", json!({ "id": obs })).await,
        format!("Observation {obs} retirée.")
    );
    assert_eq!(
        e.ok("a1", "lister_observations", json!({})).await,
        "(aucune observation)"
    );
    h.retype(&e, &id, "Encore").await;
    tokio::time::sleep(Duration::from_millis(900)).await;
    let quiet = e.quiet().await;
    let fired = messages(&quiet)
        .iter()
        .filter(|m| {
            m["authorKind"] == "system" && m["text"].as_str().unwrap().contains("Observation")
        })
        .count();
    assert_eq!(fired, 1);
}

#[tokio::test]
async fn the_human_removes_an_observation_from_the_canvas() {
    let e = env(two_agents()).await;
    let id = note(&e, "x").await;
    let obs = e
        .observe(
            "a1",
            json!({ "id": id, "action": "notifier", "delai": 0.2 }),
        )
        .await;
    let mut h = e.humain("Maître").await;
    let removed = obs.clone();
    h.edit(&e, move |d| {
        binome_core::observations::remove(d, &removed).unwrap()
    })
    .await;
    h.retype(&e, &id, "y").await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    let quiet = e.quiet().await;
    assert!(
        !messages(&quiet)
            .iter()
            .any(|m| m["text"].as_str().unwrap().contains("Observation")),
        "{quiet}"
    );
    assert_eq!(
        e.fails("a1", "ne_plus_observer", json!({ "id": obs }))
            .await,
        format!(
            "Observation introuvable : « {obs} ». Utilise lister_observations pour voir les tiennes."
        )
    );
}

#[tokio::test]
async fn two_observations_wait_apart_and_a_removed_one_leaves_no_point() {
    let e = env(two_agents()).await;
    let a = note(&e, "a").await;
    let b = note(&e, "b").await;
    let mut ids = Vec::new();
    for id in [&a, &b] {
        ids.push(
            e.observe(
                "a1",
                json!({ "id": id, "action": "notifier", "delai": 0.2 }),
            )
            .await,
        );
    }
    assert_ne!(ids[0], ids[1], "deux éléments, deux observations");
    // Chaque observation a son point dans le journal, et son minuteur :
    // modifier les deux notes d'un coup en déclenche deux.
    let journal = e.state.store().journal(&e.project).unwrap();
    let point = |o: &str| journal.notify_point(&format!("observation:{o}")).unwrap();
    assert!(ids.iter().all(|o| point(o).is_some()));
    let mut h = e.humain("Maître").await;
    let (ta, tb) = (a.clone(), b.clone());
    h.edit(&e, move |d| {
        binome_core::ops::set_element_text(d, &ta, "a relue").unwrap();
        binome_core::ops::set_element_text(d, &tb, "b relue").unwrap();
    })
    .await;
    // Les deux minuteurs ont la même échéance : l'ordre n'est pas fixé.
    let mut seen = Vec::new();
    for _ in 0..2 {
        let sent =
            h.c.expect("notification", is_text("@Assistant Observation "))
                .await;
        seen.push(sent["message"]["text"].as_str().unwrap().to_string());
    }
    for (o, id) in ids.iter().zip([&a, &b]) {
        let start =
            format!("@Assistant Observation {o} : l'humain a fini de modifier la note {id}.");
        assert!(seen.iter().any(|t| t.starts_with(&start)), "{seen:?}");
    }

    // Retirée, l'observation n'a plus de point ; l'autre garde le sien.
    assert_eq!(
        e.ok("a1", "ne_plus_observer", json!({ "id": ids[0] }))
            .await,
        format!("Observation {} retirée.", ids[0])
    );
    assert_eq!(point(&ids[0]), None);
    assert!(point(&ids[1]).is_some());
    // Par l'id de la note : seulement une observation de l'appelant qui la
    // regarde, et pas une autre de ses observations.
    assert_eq!(
        e.fails("a1", "ne_plus_observer", json!({ "id": "inconnu" }))
            .await,
        "Observation introuvable : « inconnu ». Utilise lister_observations pour voir les tiennes."
    );
    assert_eq!(
        e.ok("a1", "ne_plus_observer", json!({ "id": b })).await,
        format!("Observation {} retirée.", ids[1])
    );

    // Un portail se nomme comme tel.
    let created = e
        .ok("a1", "creer_sous_canevas", json!({ "nom": "Détails" }))
        .await;
    let portal = created
        .split("portail ")
        .nth(1)
        .and_then(|rest| rest.split(' ').next())
        .unwrap();
    let text = e
        .ok(
            "a1",
            "observer_element",
            json!({ "id": portal, "action": "notifier" }),
        )
        .await;
    assert!(
        text.starts_with(&format!("Tu observes le portail {portal} (observation ")),
        "{text}"
    );
    // Un cadre aussi.
    let cadre = second_word(&e.ok("a1", "creer_cadre", json!({ "titre": "Idées" })).await);
    let text = e
        .ok(
            "a1",
            "observer_element",
            json!({ "id": cadre, "action": "notifier" }),
        )
        .await;
    assert!(
        text.starts_with(&format!("Tu observes le cadre {cadre} (observation ")),
        "{text}"
    );
}

#[tokio::test]
async fn a_canvas_observation_uses_the_delay_setting_and_reports_every_element() {
    let e = env(two_agents()).await;
    // Le réglage du projet : 300 ms ; celui de Critique : 200 ms.
    let mut critique = agent("a2", "Critique");
    critique["observationDelay"] = json!(200);
    let res = e
        .put_project(json!({
            "agents": [agent("a1", "Assistant"), critique],
            "observationDelay": 300
        }))
        .await;
    assert_eq!(res.status(), 200);
    let (sub, _) = {
        let text = e
            .ok("a1", "creer_sous_canevas", json!({ "nom": "Détails" }))
            .await;
        let sub = text
            .split("(id ")
            .nth(1)
            .unwrap()
            .split(')')
            .next()
            .unwrap()
            .to_string();
        (sub, text)
    };
    let inside = second_word(
        &e.ok(
            "a1",
            "ajouter_note",
            json!({ "texte": "dedans", "canevas": sub }),
        )
        .await,
    );
    let outside = note(&e, "dehors").await;
    let text = e
        .ok(
            "a1",
            "observer_element",
            json!({ "canevas": "Détails", "action": "notifier" }),
        )
        .await;
    assert!(
        text.starts_with("Tu observes le canevas « Détails » (id ")
            && text.ends_with(
                ") : tu recevras un message quand l'humain aura fini ses modifications (délai : réglage, 0,3 s)."
            ),
        "{text}"
    );
    let mut h = e.humain("Maître").await;
    h.retype(&e, &outside, "dehors 2").await;
    let target = sub.clone();
    h.edit(&e, move |d| {
        binome_core::ops::create_note(d, &target, 0.0, 300.0, "nouvelle").unwrap();
    })
    .await;
    h.retype(&e, &inside, "dedans 2").await;
    let message =
        h.c.expect("observation", is_text("@Assistant Observation"))
            .await;
    let text = message["message"]["text"].as_str().unwrap();
    assert!(
        text.contains(&format!(
            "l'humain a fini de modifier le canevas « Détails » (id {sub})"
        )),
        "{text}"
    );
    assert!(
        text.contains(&format!("- note {inside} : texte modifié")),
        "{text}"
    );
    assert!(
        text.contains("ajoutée en (0, 300), 220×140 : « nouvelle »"),
        "{text}"
    );
    assert!(!text.contains(&outside), "{text}");

    // Une simple frappe dans le canevas suffit à réarmer.
    h.retype(&e, &inside, "dedans 3").await;
    let again =
        h.c.expect("deuxième observation", is_text("@Assistant Observation"))
            .await;
    let text = again["message"]["text"].as_str().unwrap();
    assert!(text.contains("après : « dedans 3 »"), "{text}");

    // Une note qui quitte un canevas observé compte pour lui aussi.
    let text = e
        .ok(
            "a2",
            "observer_element",
            json!({ "canevas": "root", "action": "notifier" }),
        )
        .await;
    assert!(
        text.ends_with("(délai : réglage, 0,2 s)."),
        "le réglage de l'agent : {text}"
    );
    let (moved, target) = (outside.clone(), sub.clone());
    h.edit(&e, move |d| {
        d.get_map(binome_core::schema::ELEMENTS)
            .get(&moved)
            .unwrap()
            .into_container()
            .unwrap()
            .into_map()
            .unwrap()
            .insert("canvas", target.as_str())
            .unwrap();
    })
    .await;
    let left = h.c.expect("départ", is_text("@Critique Observation")).await;
    let text = left["message"]["text"].as_str().unwrap();
    assert!(
        text.contains(&format!(
            "- note {outside} : venue du canevas « Canevas principal »"
        )),
        "{text}"
    );
}

#[tokio::test]
async fn observer_element_checks_its_arguments() {
    let e = env(two_agents()).await;
    let id = note(&e, "x").await;
    for (args, error) in [
        (
            json!({ "action": "notifier" }),
            "Donne id (un élément), canevas ou sujet : un seul des trois.",
        ),
        (
            json!({ "id": id, "canevas": "root", "action": "notifier" }),
            "Donne id (un élément), canevas ou sujet : un seul des trois.",
        ),
        (
            json!({ "id": "absent", "action": "notifier" }),
            "Élément introuvable : « absent ». Utilise lire_canevas pour voir les ids.",
        ),
        (
            json!({ "canevas": "Nulle part", "action": "notifier" }),
            "Canevas introuvable : « Nulle part ». Utilise lister_canevas pour voir les canevas.",
        ),
        (
            json!({ "id": id, "action": "danser" }),
            "Action inconnue : « danser ». Choisis notifier ou fil.",
        ),
        (
            json!({ "id": id }),
            "Argument « action » manquant ou invalide (texte attendu).",
        ),
        (
            json!({ "id": id, "action": "notifier", "delai": 0.05 }),
            "Argument « delai » invalide : entre 0,1 et 3600 secondes.",
        ),
        (
            json!({ "id": id, "action": "notifier", "delai": 3601 }),
            "Argument « delai » invalide : entre 0,1 et 3600 secondes.",
        ),
        (
            json!({ "id": id, "action": "fil" }),
            "Donne base : le nom de l'agent qui y travaillera (voir lister_agents).",
        ),
        (
            json!({ "id": id, "action": "fil", "base": "Fantôme" }),
            "Agent inconnu : « Fantôme ». Utilise lister_agents pour connaître les noms.",
        ),
    ] {
        assert_eq!(
            e.fails("a1", "observer_element", args.clone()).await,
            error,
            "{args}"
        );
    }
    // Observer deux fois la même chose : la même observation, mise à jour.
    let first = e
        .observe("a1", json!({ "id": id, "action": "notifier" }))
        .await;
    let again = e
        .observe("a1", json!({ "id": id, "action": "notifier", "delai": 2 }))
        .await;
    assert_eq!(first, again);
    let list = e.ok("a1", "lister_observations", json!({})).await;
    assert_eq!(
        list,
        format!("- {first} : la note {id} « x », par Assistant (toi) → notifier, délai 2 s")
    );
    // On peut aussi retirer une observation par l'id de ce qu'on observe.
    assert_eq!(
        e.ok("a1", "ne_plus_observer", json!({ "id": id })).await,
        format!("Observation {first} retirée.")
    );
}

#[tokio::test]
async fn an_archived_or_stopped_project_triggers_nothing() {
    let e = env(two_agents()).await;
    let id = note(&e, "x").await;
    e.observe(
        "a1",
        json!({ "id": id, "action": "notifier", "delai": 0.2 }),
    )
    .await;
    let mut h = e.humain("Maître").await;

    // Après l'arrêt d'urgence, rien ne repart seul.
    h.c.send(json!({ "type": "emergencyStop" })).await;
    h.c.expect("arrêt", is_text("Arrêt d'urgence")).await;
    h.retype(&e, &id, "pendant l'arrêt").await;
    tokio::time::sleep(Duration::from_millis(600)).await;

    // Projet archivé : ni observation ni nouvelle demande.
    let res = e
        .put_project(json!({ "agents": two_agents(), "archived": true }))
        .await;
    assert_eq!(res.status(), 200);
    h.retype(&e, &id, "archivé").await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    let refused = "Le projet est archivé : il est en lecture seule pour les agents.";
    for (tool, args) in [
        (
            "observer_element",
            json!({ "id": id, "action": "notifier" }),
        ),
        ("ne_plus_observer", json!({ "id": id })),
    ] {
        assert_eq!(e.fails("a1", tool, args).await, refused, "{tool}");
    }
    assert!(
        e.ok("a1", "lister_observations", json!({}))
            .await
            .starts_with("- ")
    );
    let quiet = e.quiet().await;
    assert!(
        !messages(&quiet)
            .iter()
            .any(|m| m["text"].as_str().unwrap().contains("Observation")),
        "{quiet}"
    );
    assert!(e.prompts_of("Assistant").is_empty());
}

#[tokio::test]
async fn the_observation_tools_are_listed_for_every_agent() {
    let e = env(two_agents()).await;
    let list = e
        .rpc(
            "a1",
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
        )
        .await;
    let names = tool_names(&list);
    for tool in [
        "observer_element",
        "ne_plus_observer",
        "lister_observations",
    ] {
        assert!(names.contains(&tool.to_string()), "{names:?}");
    }
}

#[tokio::test]
async fn the_notify_button_speaks_for_the_human_after_a_stop_but_not_in_an_archive() {
    let e = env(two_agents()).await;
    let id = note(&e, "Idée").await;
    let mut h = e.humain("Maître").await;
    h.c.send(json!({ "type": "emergencyStop" })).await;
    h.c.expect("arrêt", is_text("Arrêt d'urgence")).await;
    h.retype(&e, &id, "Idée revue").await;
    h.pending(json!({ "a1": 1, "a2": 1 })).await;
    // Comme un message de l'humain, le bouton relance après l'arrêt.
    h.c.send(json!({ "type": "notify" })).await;
    h.c.expect("notification", is_text("@Assistant Changements"))
        .await;
    h.c.expect("réponse", is_message("Assistant", "done")).await;

    // Projet archivé : le bouton ne remet rien, et le dit une seule fois.
    let res = e
        .put_project(json!({ "agents": two_agents(), "archived": true }))
        .await;
    assert_eq!(res.status(), 200);
    for _ in 0..2 {
        h.c.send(json!({ "type": "notify", "agentId": "a2" })).await;
    }
    h.pending(json!({ "a1": 0, "a2": 1 })).await;
    h.pending(json!({ "a1": 0, "a2": 1 })).await;
    let quiet = e.quiet().await;
    let all = messages(&quiet);
    let told = all
        .iter()
        .filter(|m| {
            m["text"]
                .as_str()
                .unwrap()
                .starts_with("Ce projet est archivé")
        })
        .count();
    assert_eq!(told, 1, "{quiet}");
    assert!(
        !all.iter()
            .any(|m| m["text"].as_str().unwrap().starts_with("@Critique")),
        "{quiet}"
    );
}

#[tokio::test]
async fn the_observation_of_an_agent_who_left_the_project_does_nothing() {
    let e = env(two_agents()).await;
    let id = note(&e, "x").await;
    e.observe(
        "a2",
        json!({ "id": id, "action": "notifier", "delai": 0.2 }),
    )
    .await;
    let res = e
        .put_project(json!({ "agents": [agent("a1", "Assistant")] }))
        .await;
    assert_eq!(res.status(), 200);
    let mut h = e.humain("Maître").await;
    h.retype(&e, &id, "y").await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    let quiet = e.quiet().await;
    assert!(
        !messages(&quiet)
            .iter()
            .any(|m| m["text"].as_str().unwrap().contains("Observation")),
        "{quiet}"
    );
}

#[tokio::test]
async fn an_observation_made_in_a_thread_comes_back_there() {
    let e = env(two_agents()).await;
    let id = note(&e, "Texte").await;
    let mut h = e.humain("Maître").await;
    let fil = h.c.open_channel(Some("Veille"), &["a2"]).await["id"].clone();
    e.observe(
        &format!("a2&fil={}", fil.as_str().unwrap()),
        json!({ "id": id, "action": "notifier", "delai": 0.2 }),
    )
    .await;
    h.retype(&e, &id, "Texte modifié").await;
    let avis = h.c.expect("avis", is_text("@Critique Observation")).await;
    assert_eq!(avis["message"]["channel"], fil);
    let r = h.c.expect("réponse", is_message("Critique", "done")).await;
    assert_eq!(r["message"]["channel"], fil);
}

#[tokio::test]
async fn an_observation_can_open_a_thread() {
    let e = env(vec![agent("a1", "Assistant"), agent("a2", "Relecteur")]).await;
    let id = note(&e, "Texte").await;
    let text = e
        .ok(
            "a1",
            "observer_element",
            json!({ "id": id, "action": "fil", "base": "relecteur", "consigne": "Relis la note.", "delai": 0.2 }),
        )
        .await;
    assert!(
        text.ends_with(
            ") : un fil sera ouvert pour « Relecteur » quand l'humain aura fini ses modifications (délai : 0,2 s)."
        ),
        "{text}"
    );
    let obs = numero(&text);
    let mut h = e.humain("Maître").await;
    h.retype(&e, &id, "Texte modifié").await;
    let fil = h.c.expect("fil", |v| v["type"] == "channel").await["channel"].clone();
    assert_eq!(fil["members"], json!(["a2"]));
    assert_eq!(
        (&fil["createdBy"], &fil["parent"]),
        (&json!("a1"), &json!("fil"))
    );
    let mission =
        h.c.expect("mission", |v| {
            v["type"] == "message" && v["message"]["channel"] == fil["id"]
        })
        .await;
    assert_eq!(mission["message"]["authorName"], "Assistant");
    assert_eq!(
        mission["message"]["text"],
        format!(
            "Relis la note.\n\n\
             L'humain a fini de modifier la note {id} (observation {obs} de Assistant) :\n\n\
             Canevas « Canevas principal » (id root) :\n\
             - note {id} : texte modifié\n  avant : « Texte »\n  après : « Texte modifié »"
        )
    );
    e.quiet().await;
    assert_eq!(
        e.ok("a1", "lister_observations", json!({})).await,
        format!(
            "- {obs} : la note {id} « Texte modifié », par Assistant (toi) → fil pour « Relecteur », délai 0,2 s, consigne : « Relis la note. »"
        )
    );
    // Ce fil-là est au repos : une autre modification en ouvre un nouveau.
    h.retype(&e, &id, "Texte encore modifié").await;
    let autre = h.c.expect("fil", |v| v["type"] == "channel").await["channel"].clone();
    assert_ne!(autre["id"], fil["id"]);
    e.quiet().await;
    // Celui qui devait y travailler n'est plus là : on le dit.
    e.set_agents(vec![agent("a1", "Assistant")]).await;
    h.retype(&e, &id, "Encore").await;
    let refus = h.c.expect("refus", is_text("L'observation")).await;
    assert_eq!(
        refus["message"]["text"],
        format!(
            "L'observation {obs} de Assistant n'a pas pu ouvrir de fil : Agent inconnu : « Relecteur ». Utilise lister_agents pour connaître les noms."
        )
    );
}

/// L'id d'une observation, dans la réponse de l'outil.
pub(crate) fn numero(text: &str) -> String {
    let apres = text.split("(observation ").nth(1).unwrap();
    apres.split(')').next().unwrap().to_string()
}

#[tokio::test]
async fn a_busy_thread_makes_its_observation_wait_and_a_stop_opens_none() {
    let e = env(vec![agent("a1", "Assistant"), agent("a2", "Relecteur")]).await;
    let id = note(&e, "Texte").await;
    // « lent » : le faux harness fait durer le tour.
    e.observe(
        "a1",
        json!({ "id": id, "action": "fil", "base": "Relecteur", "consigne": "Relis lentement.", "delai": 0.2 }),
    )
    .await;
    let mut h = e.humain("Maître").await;
    h.retype(&e, &id, "un").await;
    h.c.expect("il y travaille", |v| v["type"] == "chunk").await;
    let ouverts = async || e.history().await["channels"].as_array().unwrap().len();
    assert_eq!(ouverts().await, 1);

    // On y travaille encore : l'observation attend, sans en ouvrir un second.
    h.retype(&e, &id, "deux").await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(ouverts().await, 1);

    // Après l'arrêt d'urgence, plus personne n'y travaille, mais rien ne repart.
    h.c.send(json!({ "type": "emergencyStop" })).await;
    h.c.expect("arrêt", is_text("Arrêt d'urgence")).await;
    h.retype(&e, &id, "trois").await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(ouverts().await, 1);
}
