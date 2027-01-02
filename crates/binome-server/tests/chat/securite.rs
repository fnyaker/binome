//! Sécurité (chantier 15a, `docs/securite.md`) : héritage des réglages,
//! approbations, arrêt d'urgence, limites des conteneurs, projet archivé.
//! Toujours le faux harness et le faux moteur de conteneurs de `chat.rs`.

use super::*;

/// Règle l'approbation d'une catégorie au niveau de l'application.
pub(crate) fn app_approval(e: &Env, kind: &str, mode: &str) {
    let store = e.state.store();
    let mut settings = serde_json::to_value(store.settings().unwrap()).unwrap();
    settings["approvals"][kind] = json!(mode);
    store
        .save_settings(&serde_json::from_value(settings).unwrap())
        .unwrap();
}

/// Les suppressions passent sans demander : pour les tests qui vérifient la
/// suppression elle-même, pas son approbation.
pub(crate) fn auto_delete(e: &Env) {
    app_approval(e, "delete", "auto");
}

pub(super) fn is_permission(v: &Value) -> bool {
    v["type"] == "permission"
}

/// Ajoute une note au nom de `a1` et rend son id.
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

fn exists(e: &Env, id: &str) -> bool {
    e.doc(|d| binome_core::ops::element_info(d, id).is_ok())
}

// --- Approbations des demandes du harness ------------------------------------

#[tokio::test]
async fn a_harness_request_asks_every_time_by_default() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    for _ in 0..2 {
        c.say("permission").await;
        let p = c.expect("demande", is_permission).await;
        assert_eq!(p["kind"], "permission");
        assert_eq!(p["remember"], false);
        c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
            .await;
        let done = c.expect("réponse", is_message("Assistant", "done")).await;
        assert_eq!(done["message"]["text"], "Autorisé");
    }
}

#[tokio::test]
async fn an_automatic_approval_answers_the_harness_without_a_card() {
    let e = env(two_agents()).await;
    app_approval(&e, "permission", "auto");
    let mut c = e.join("Maître").await;
    c.say("permission").await;
    let frames = c.until("réponse", is_message("Assistant", "done")).await;
    assert!(!frames.iter().any(is_permission), "{frames:#?}");
    assert_eq!(frames.last().unwrap()["message"]["text"], "Autorisé");
    assert_eq!(e.quiet().await["permissions"], json!([]));
}

#[tokio::test]
async fn the_first_approval_is_remembered_for_the_project_and_the_agent() {
    let e = env(two_agents()).await;
    // Réglé au niveau du projet : l'application demande toujours.
    let mut agents = two_agents();
    let res = e
        .put_project(json!({ "agents": agents.clone(), "approvals": { "permission": "first" } }))
        .await;
    assert!(res.status().is_success());
    let mut c = e.join("Maître").await;

    // Critique refuse : rien n'est retenu.
    c.say("@Critique permission").await;
    let p = c.expect("demande de Critique", is_permission).await;
    assert_eq!(
        (p["agentId"].clone(), p["remember"].clone()),
        (json!("a2"), json!(true))
    );
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": null }))
        .await;
    c.expect("refusé", is_message("Critique", "done")).await;

    // Assistant accepte la première fois…
    c.say("permission").await;
    let p = c.expect("première demande", is_permission).await;
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
        .await;
    let done = c.expect("autorisé", is_message("Assistant", "done")).await;
    assert_eq!(done["message"]["text"], "Autorisé");
    // … puis plus rien ne lui est demandé.
    c.say("encore une permission").await;
    let frames = c
        .until("sans demande", is_message("Assistant", "done"))
        .await;
    assert!(!frames.iter().any(is_permission), "{frames:#?}");
    assert_eq!(frames.last().unwrap()["message"]["text"], "Autorisé");
    assert!(
        e.state
            .store()
            .journal(&e.project)
            .unwrap()
            .is_approved("a1", binome_store::ApprovalKind::Permission)
            .unwrap()
    );

    // Critique, qui avait refusé, est encore interrogé.
    c.say("@Critique permission").await;
    c.expect("Critique redemandé", is_permission).await;

    // Un agent qui remplace le réglage du projet : lui demande toujours.
    agents[0]["approvals"] = json!({ "permission": "ask" });
    e.set_agents_and(agents, json!({ "approvals": { "permission": "first" } }))
        .await;
    c.send(json!({ "type": "stop" })).await;
    e.quiet().await;
    c.say("permission").await;
    let p = c.expect("demandé à nouveau", is_permission).await;
    assert_eq!(p["agentId"], "a1");
    assert_eq!(p["remember"], false);
}

// --- Approbation des suppressions --------------------------------------------

#[tokio::test]
async fn an_empty_subcanvas_is_deleted_once_the_human_agrees() {
    let e = env(two_agents()).await;
    let dit = e
        .ok("a1", "creer_sous_canevas", json!({ "nom": "Essais" }))
        .await;
    let id = dit
        .split_once("(id ")
        .unwrap()
        .1
        .split_once(')')
        .unwrap()
        .0
        .to_string();
    let mut c = e.join("Maître").await;
    let args = json!({ "canevas": "Essais" });
    let (fait, ()) = tokio::join!(e.ok("a1", "supprimer_canevas", args.clone()), async {
        let p = c.expect("demande de suppression", is_permission).await;
        assert_eq!(p["kind"], "delete");
        assert_eq!(
            p["title"],
            format!("Supprimer le sous-canevas vide « Essais » ({id})")
        );
        c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
            .await;
    });
    assert_eq!(fait, format!("Sous-canevas « Essais » ({id}) supprimé."));
    assert_eq!(
        e.ok("a1", "lister_canevas", json!({})).await,
        "- Canevas principal (id root) : 0 élément"
    );
    assert!(
        e.fails("a1", "supprimer_canevas", args)
            .await
            .contains("introuvable")
    );
    let racine = e
        .fails("a1", "supprimer_canevas", json!({ "canevas": "root" }))
        .await;
    assert!(racine.contains("principal ne se supprime pas"), "{racine}");
}

#[tokio::test]
async fn a_deletion_waits_for_the_human_and_a_refusal_keeps_the_element() {
    let e = env(two_agents()).await;
    let id = note(&e, "à garder").await;
    let mut c = e.join("Maître").await;

    let (refused, ()) = tokio::join!(
        e.tool("a1", "supprimer_element", json!({ "id": id })),
        async {
            let p = c.expect("demande de suppression", is_permission).await;
            assert_eq!(p["kind"], "delete");
            assert_eq!(p["agentId"], "a1");
            assert_eq!(p["remember"], false);
            assert_eq!(p["title"], format!("Supprimer la note « à garder » ({id})"));
            assert_eq!(
                p["options"],
                json!([
                    { "optionId": "autoriser", "name": "Autoriser", "kind": "allow_once" },
                    { "optionId": "refuser", "name": "Refuser", "kind": "reject_once" }
                ])
            );
            c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "refuser" }))
                .await;
        }
    );
    assert_eq!(
        refused,
        (
            format!("L'humain a refusé : Supprimer la note « à garder » ({id})."),
            true
        )
    );
    assert!(exists(&e, &id));

    // Accordé : supprimé. Rien n'est retenu en mode « à chaque fois ».
    let (allowed, ()) = tokio::join!(
        e.tool("a1", "supprimer_element", json!({ "id": id })),
        async {
            let p = c.expect("nouvelle demande", is_permission).await;
            c.send(
                json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }),
            )
            .await;
        }
    );
    assert_eq!(allowed, (format!("Élément {id} supprimé."), false));
    assert!(!exists(&e, &id));
    assert_eq!(e.history().await["permissions"], json!([]));
    // Un élément introuvable ne demande rien.
    let missing = e
        .fails("a1", "supprimer_element", json!({ "id": id }))
        .await;
    assert!(missing.starts_with("Élément introuvable"), "{missing}");
}

#[tokio::test]
async fn a_deletion_can_be_automatic_or_remembered_the_first_time() {
    let e = env(two_agents()).await;
    auto_delete(&e);
    let id = note(&e, "x").await;
    assert_eq!(
        e.ok("a1", "supprimer_element", json!({ "id": id })).await,
        format!("Élément {id} supprimé.")
    );

    app_approval(&e, "delete", "first");
    let mut c = e.join("Maître").await;
    let first = note(&e, "première").await;
    let (answer, ()) = tokio::join!(
        e.tool("a1", "supprimer_element", json!({ "id": first })),
        async {
            let p = c.expect("première fois", is_permission).await;
            assert_eq!(p["remember"], true);
            c.send(
                json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }),
            )
            .await;
        }
    );
    assert!(!answer.1, "{answer:?}");
    let second = note(&e, "seconde").await;
    e.ok("a1", "supprimer_element", json!({ "id": second }))
        .await;
    assert!(!exists(&e, &second), "retenu : plus de demande");
}

#[tokio::test]
async fn a_deletion_asked_during_a_turn_is_attached_to_the_reply_and_withdrawn_by_stop() {
    let e = env_mcp(two_agents()).await;
    let id = note(&e, "cible").await;
    let mut c = e.join("Maître").await;
    c.say(&format!(r#"outil:json supprimer_element {{"id":"{id}"}}"#))
        .await;
    let streaming = c
        .expect("réponse en cours", is_message("Assistant", "streaming"))
        .await;
    let p = c.expect("demande", is_permission).await;
    assert_eq!(p["messageId"], streaming["message"]["id"]);
    c.send(json!({ "type": "stop", "agentId": "a1" })).await;
    let done = c.expect("retirée", |v| v["type"] == "permissionDone").await;
    assert_eq!(done["requestId"], p["requestId"]);
    e.quiet().await;
    assert!(exists(&e, &id), "rien n'a été supprimé");
}

// --- Arrêt d'urgence ---------------------------------------------------------

/// `POST /api/emergency-stop` : la réponse JSON.
pub(crate) async fn emergency(e: &Env, body: Value) -> Value {
    let res = http()
        .post(format!("http://{}/api/emergency-stop", e.host))
        .header("x-binome-token", TOKEN)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    res.json().await.unwrap()
}

const HALTED: &str = "Arrêt d'urgence : agents et conteneurs arrêtés. Rien ne repart seul : écris un message pour relancer.";

#[tokio::test]
async fn the_emergency_stop_kills_every_agent_in_mid_turn_and_nothing_restarts_alone() {
    let e = env_mcp(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("@tous soyez lents").await;
    c.until("deux en cours", {
        let mut chunks = std::collections::HashSet::new();
        move |v| {
            if v["type"] == "chunk" {
                chunks.insert(v["messageId"].as_str().unwrap().to_string());
            }
            chunks.len() == 2
        }
    })
    .await;
    assert_eq!(e.alive_pids().len(), 2);
    c.send(json!({ "type": "emergencyStop" })).await;
    let frames = c
        .until("message système", |v| {
            v["type"] == "message" && v["message"]["text"] == HALTED
        })
        .await;
    let cancelled: Vec<_> = frames
        .iter()
        .filter(|f| f["type"] == "message" && f["message"]["status"] == "cancelled")
        .collect();
    assert_eq!(cancelled.len(), 2, "{frames:#?}");
    let h = e.quiet().await;
    assert!(
        h["agents"]
            .as_array()
            .unwrap()
            .iter()
            .all(|a| a["state"] == "idle" && a["detail"].is_null())
    );
    for _ in 0..50 {
        if e.alive_pids().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(e.alive_pids().is_empty(), "processus tués");

    // Un message d'agent ne réveille plus personne…
    e.ok(
        "a1",
        "ecrire",
        json!({ "fil": "fil", "texte": "@Critique réveille-toi" }),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(e.alive_pids().is_empty(), "rien ne repart seul");
    assert!(
        texts(&e.quiet().await, "Critique")
            .iter()
            .all(|t| t.starts_with('.'))
    );
    // … jusqu'à ce que l'humain écrive.
    c.say("@Critique on reprend").await;
    let done = c.expect("reprise", is_message("Critique", "done")).await;
    assert!(
        done["message"]["text"]
            .as_str()
            .unwrap()
            .contains("on reprend")
    );
}

#[tokio::test]
async fn the_emergency_route_stops_one_project_or_the_whole_application() {
    let e = env(two_agents()).await;
    let other = e.second_project(two_agents()).await;
    let mut c = e.join("Maître").await;
    let mut o = Client::join(&e.host, &other, "Maître").await;
    c.say("sois lent").await;
    o.say("sois lent").await;
    c.expect("ici", |v| v["type"] == "chunk").await;
    o.expect("là-bas", |v| v["type"] == "chunk").await;

    // Le projet seulement.
    assert_eq!(
        emergency(&e, json!({ "project": e.project })).await,
        json!({ "agents": 1, "containers": 0 })
    );
    c.expect("arrêté ici", is_message("Assistant", "cancelled"))
        .await;
    let h = Client::join(&e.host, &other, "Observateur").await.history;
    assert_eq!(
        messages(&h).last().unwrap()["status"],
        "streaming",
        "l'autre projet continue"
    );

    // Toute l'application.
    assert_eq!(
        emergency(&e, json!({})).await,
        json!({ "agents": 1, "containers": 0 })
    );
    o.expect("arrêté là-bas", is_message("Assistant", "cancelled"))
        .await;
    o.expect("dit", |v| {
        v["type"] == "message" && v["message"]["text"] == HALTED
    })
    .await;
    // Un projet inconnu.
    let res = http()
        .post(format!("http://{}/api/emergency-stop", e.host))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "project": "inconnu" }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 404);
}

#[tokio::test]
async fn the_emergency_stop_kills_an_image_build_and_removes_the_containers() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    std::fs::write(e.bin.path().join("build-lent"), "").unwrap();
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("démarrage", is_state("a1", "starting")).await;
    let pid_file = e.bin.path().join("build.pid");
    for _ in 0..100 {
        if pid_file.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let pid = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .to_string();
    let alive = |pid: &str| {
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .map(|s| !s.rsplit(") ").next().unwrap_or("").starts_with('Z'))
            .unwrap_or(false)
    };
    assert!(alive(&pid));

    c.send(json!({ "type": "emergencyStop" })).await;
    c.expect("au repos", is_state("a1", "idle")).await;
    for _ in 0..50 {
        if !alive(&pid) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!alive(&pid), "la construction est tuée");
    let ps = e.wait_for_call("conteneurs cherchés", "podman ps").await;
    assert_eq!(
        ps,
        format!(
            "podman ps -aq --filter label=fr.binome.projet={}",
            e.project
        )
    );
    assert!(e.engine_calls_starting("podman run").is_empty());

    // L'humain relance : l'image se construit, l'agent répond.
    std::fs::remove_file(e.bin.path().join("build-lent")).unwrap();
    c.say("on reprend").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    // Le conteneur lancé est retiré par le prochain arrêt, et compté.
    let report = emergency(&e, json!({})).await;
    assert_eq!(report["containers"], 1, "{report}");
    let removed = e.wait_for_call("conteneur retiré", "podman rm -f").await;
    assert!(
        removed.contains(&format!("binome-{}-a1-", e.project)),
        "{removed}"
    );
    assert!(
        e.engine_calls()
            .contains(&"podman ps -aq --filter label=fr.binome.projet".to_string())
    );
}

// --- Limites des conteneurs --------------------------------------------------

/// Les valeurs de `option` dans la dernière commande `run`.
fn run_option(e: &Env, option: &str) -> Option<String> {
    let run = e.engine_calls_starting("podman run").pop().unwrap();
    let words: Vec<&str> = run.split_whitespace().collect();
    words
        .iter()
        .position(|w| *w == option)
        .map(|i| words[i + 1].to_string())
}

#[tokio::test]
async fn containers_are_labelled_and_limited_at_three_levels() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let half = (std::thread::available_parallelism().map_or(1, |n| n.get()) / 2).max(1);
    assert_eq!(run_option(&e, "--cpus"), Some(half.to_string()));
    assert_eq!(run_option(&e, "--memory").as_deref(), Some("4096m"));
    assert_eq!(
        run_option(&e, "--label"),
        Some(format!("fr.binome.projet={}", e.project))
    );

    // Le projet remplace : la session repart avec ses limites.
    e.set_agents_and(two_agents(), json!({ "cpus": 1, "memory": "none" }))
        .await;
    c.say("encore").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(e.engine_calls_starting("podman run").len(), 2);
    assert_eq!(run_option(&e, "--cpus").as_deref(), Some("1"));
    assert_eq!(run_option(&e, "--memory"), None, "aucune limite");

    // L'agent remplace le projet.
    let mut agents = two_agents();
    agents[0]["memory"] = json!(512);
    e.set_agents_and(agents, json!({ "cpus": 1, "memory": "none" }))
        .await;
    c.say("et encore").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(e.engine_calls_starting("podman run").len(), 3);
    assert_eq!(run_option(&e, "--memory").as_deref(), Some("512m"));
    assert_eq!(run_option(&e, "--cpus").as_deref(), Some("1"));
}

#[tokio::test]
async fn limits_and_agent_settings_are_checked_when_saved() {
    let e = env(two_agents()).await;
    let res = e.put_settings(|s| s["cpus"] = json!(0)).await;
    assert_eq!(res.status(), 400);
    assert!(res.text().await.unwrap().contains("au moins 1 processeur"));
    let res = e.put_settings(|s| s["memory"] = json!(10)).await;
    assert_eq!(res.status(), 400);
    let res = e
        .put_project(json!({ "agents": two_agents(), "memory": 32 }))
        .await;
    assert_eq!(res.status(), 400);
    let mut agents = two_agents();
    agents[1]["relayLimit"] = json!(3);
    let res = e.put_project(json!({ "agents": agents })).await;
    assert_eq!(res.status(), 400);
    assert!(
        res.text()
            .await
            .unwrap()
            .contains("le réglage relayLimit n'existe pas pour un agent")
    );
    // Valide : enregistré à plat, à côté des champs du projet.
    let mut agents = two_agents();
    agents[0]["approvals"] = json!({ "delete": "auto" });
    agents[0]["maxInstances"] = json!(2);
    let res = e
        .put_project(json!({ "agents": agents, "relayLimit": 4, "writeMode": "suggestion" }))
        .await;
    assert_eq!(res.status(), 200);
    let saved: Value = res.json().await.unwrap();
    assert_eq!(saved["relayLimit"], 4);
    assert_eq!(saved["writeMode"], "suggestion");
    assert_eq!(saved["agents"][0]["approvals"], json!({ "delete": "auto" }));
    assert_eq!(saved["agents"][0]["maxInstances"], 2);
    assert!(saved["agents"][1].get("approvals").is_none());
}

#[tokio::test]
async fn the_project_relay_limit_replaces_the_application_one() {
    let e = env(two_agents()).await;
    e.set_agents_and(two_agents(), json!({ "relayLimit": 1 }))
        .await;
    let mut c = e.join("Maître").await;
    // Chaque écho mentionne l'autre agent : ils se répondraient sans fin.
    c.say("@Assistant @Critique ping").await;
    c.expect("garde-fou", |v| {
        v["type"] == "message"
            && v["message"]["text"]
                == "Les agents ont échangé 1 messages sans toi : écris un message pour les relancer."
    })
    .await;
}

// --- Projet archivé ----------------------------------------------------------

const ARCHIVED: &str = "Ce projet est archivé : les agents ne travaillent pas. Désarchive-le dans les réglages du projet pour les relancer.";

#[tokio::test]
async fn an_archived_project_stops_its_agents_and_is_read_only_for_them() {
    let e = env(two_agents()).await;
    let id = note(&e, "lisible").await;
    let mut c = e.join("Maître").await;
    c.say("sois lent").await;
    c.expect("en cours", |v| v["type"] == "chunk").await;

    let res = e
        .put_project(json!({ "agents": two_agents(), "archived": true }))
        .await;
    assert_eq!(res.status(), 200);
    assert_eq!(res.json::<Value>().await.unwrap()["archived"], true);
    c.expect("arrêté", is_message("Assistant", "cancelled"))
        .await;
    e.quiet().await;
    for _ in 0..50 {
        if e.alive_pids().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(e.alive_pids().is_empty());

    // L'humain écrit : personne ne se réveille, un seul rappel.
    c.say("@tous vous êtes là ?").await;
    c.expect("rappel", |v| {
        v["type"] == "message" && v["message"]["text"] == ARCHIVED
    })
    .await;
    c.say("et maintenant ?").await;
    let h = e.quiet().await;
    let reminders = messages(&h)
        .iter()
        .filter(|m| m["text"] == ARCHIVED)
        .count();
    assert_eq!(reminders, 1);
    assert!(e.alive_pids().is_empty(), "aucun agent réveillé");

    // Les outils d'écriture sont refusés, la lecture reste.
    let refused = "Le projet est archivé : il est en lecture seule pour les agents.";
    for (tool, args) in [
        ("ecrire", json!({ "fil": "fil", "texte": "x" })),
        (
            "ouvrir_fil",
            json!({ "agents": ["Critique"], "mission": "x" }),
        ),
        ("ajouter_note", json!({ "texte": "x" })),
        ("modifier_element", json!({ "id": id, "texte": "y" })),
        ("supprimer_element", json!({ "id": id })),
        ("creer_sous_canevas", json!({ "nom": "S" })),
        ("creer_cadre", json!({ "titre": "C", "elements": [id] })),
        ("modifier_cadre", json!({ "id": id, "plie": true })),
        ("ranger", json!({})),
        ("fermer_fil", json!({ "fil": "Un" })),
        ("commiter", json!({ "message": "x" })),
        ("pousser", json!({})),
    ] {
        assert_eq!(e.fails("a1", tool, args).await, refused, "{tool}");
    }
    assert!(
        e.ok("a1", "lire_canevas", json!({}))
            .await
            .contains("lisible")
    );
    assert!(
        e.ok("a1", "lister_agents", json!({}))
            .await
            .contains("Critique")
    );

    // Désarchivé : l'agent répond de nouveau.
    e.set_agents(two_agents()).await;
    c.say("on reprend").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
}

impl Env {
    /// `PUT` des réglages du projet : ces agents et ces réglages remplacés.
    pub(crate) async fn set_agents_and(&self, agents: Vec<Value>, overrides: Value) {
        let mut body = overrides;
        body["agents"] = json!(agents);
        let res = self.put_project(body).await;
        assert!(res.status().is_success(), "{}", res.text().await.unwrap());
    }

    /// Un second projet avec ces agents ; son id.
    async fn second_project(&self, agents: Vec<Value>) -> String {
        let project: Value = http()
            .post(format!("http://{}/api/projects", self.host))
            .header("x-binome-token", TOKEN)
            .json(&json!({ "name": "Autre projet" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let id = project["id"].as_str().unwrap().to_string();
        let res = http()
            .put(format!("http://{}/api/projects/{id}/settings", self.host))
            .header("x-binome-token", TOKEN)
            .json(&json!({ "agents": agents }))
            .send()
            .await
            .unwrap();
        assert!(res.status().is_success());
        id
    }
}

#[tokio::test]
async fn stopping_an_agent_that_is_starting_stops_its_turn() {
    let e = env(two_agents()).await;
    e.flags("--tarde");
    let mut c = e.join("Maître").await;
    c.say("code:attend jamais").await;
    c.expect("démarrage", is_state("a1", "starting")).await;
    c.send(json!({ "type": "stop", "agentId": "a1" })).await;
    c.expect("arrêt", is_message("Assistant", "cancelled"))
        .await;
    // Le message suivant part normalement.
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
}

#[tokio::test]
async fn stopping_a_starting_agent_works_even_when_the_request_is_huge() {
    let e = env(two_agents()).await;
    e.flags("--tarde");
    let mut c = e.join("Maître").await;
    // Plus gros que le tampon du tube : l'envoi se fait en plusieurs fois, et
    // l'arrêt arrive au milieu.
    c.say(&format!("{} sois lent", "x".repeat(400_000))).await;
    c.expect("démarrage", is_state("a1", "starting")).await;
    c.send(json!({ "type": "stop", "agentId": "a1" })).await;
    c.expect("arrêt", is_message("Assistant", "cancelled"))
        .await;
}
