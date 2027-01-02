//! Un agent dans plusieurs fils (docs/fils.md) : chacun a sa session, sa file et
//! ses demandes, et ils avancent en même temps.

use super::*;

/// Un fil où travaillent ces agents ; son id.
pub(crate) async fn fil(c: &mut Client, nom: &str, agents: &[&str]) -> String {
    let fil = c.open_channel(Some(nom), agents).await;
    fil["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn one_agent_works_in_several_threads_at_once() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let (x, y) = (
        fil(&mut c, "Un", &["a2"]).await,
        fil(&mut c, "Deux", &["a2"]).await,
    );
    c.say_in(&x, "sois lent").await;
    c.expect("il commence", |v| v["type"] == "chunk").await;
    // Occupé dans « Un », il répond ailleurs sans attendre.
    c.say_in(&y, "un mot").await;
    c.say("@Critique un autre").await;
    let mut finis = std::collections::HashSet::new();
    c.until("les deux autres répondent", |v| {
        let m = &v["message"];
        if v["type"] == "message" && m["authorName"] == "Critique" && m["status"] == "done" {
            finis.insert(m["channel"].as_str().unwrap().to_string());
        }
        finis.len() == 2
    })
    .await;
    assert_eq!(finis, [y.clone(), "fil".to_string()].into(), "« Un » dure");
    // Chaque état dit son fil ; celui du principal n'en nomme pas.
    let h = e.history().await;
    let etats: std::collections::HashMap<_, _> = h["agents"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["agentId"] == "a2")
        .map(|a| (a["thread"].as_str(), a["state"].as_str().unwrap()))
        .collect();
    assert_eq!(etats[&Some(x.as_str())], "thinking", "{etats:?}");
    assert_eq!(etats[&Some(y.as_str())], "idle", "{etats:?}");
    assert_eq!(etats[&None], "idle", "{etats:?}");

    // S'arrêter dans un fil n'arrête que lui.
    let arret = |fil: &str| json!({ "type": "stop", "agentId": "a2", "thread": fil });
    c.send(arret(&y)).await;
    c.say_in(&y, "encore là").await;
    c.until("il répond encore", is_done_in("Critique", y.clone()))
        .await;
    assert_eq!(texts(&e.history().await, "Critique").len(), 4);
    c.send(arret(&x)).await;
    let m = c
        .expect("arrêté", is_message("Critique", "cancelled"))
        .await;
    assert_eq!(m["message"]["channel"], x);
}

#[tokio::test]
async fn a_request_names_the_thread_it_comes_from() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let x = fil(&mut c, "Un", &["a2"]).await;
    c.say_in(&x, "permission").await;
    let p = c.expect("demande", |v| v["type"] == "permission").await;
    assert_eq!((&p["agentId"], &p["thread"]), (&json!("a2"), &json!(x)));
    // Elle n'arrête pas l'agent ailleurs.
    c.say("@Critique bonjour").await;
    c.expect("il répond", is_done_in("Critique", "fil".into()))
        .await;
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
        .await;
    c.expect("il finit", is_done_in("Critique", x)).await;
}

#[tokio::test]
async fn an_answer_returns_to_the_thread_that_asked() {
    let e = env_mcp(two_agents()).await;
    let mut c = e.join("Maître").await;
    let x = fil(&mut c, "Un", &["a1"]).await;
    // Depuis « Un », l'agent confie un travail à un autre.
    c.say_in(&x, "outil:ouvrir Critique dis:fait").await;
    let ouvert = c.expect("fil ouvert", |v| v["type"] == "channel").await["channel"].clone();
    assert_eq!(ouvert["parent"], x);
    let id = ouvert["id"].as_str().unwrap().to_string();
    c.expect("Critique répond", is_done_in("Critique", id.clone()))
        .await;
    // La réponse le réveille là où il l'a demandée, pas dans le fil principal.
    c.expect("il la reçoit", |v| {
        is_done_in("Assistant", x.clone())(v)
            && v["message"]["text"] == "Reçu : fait [modèle rapide]"
    })
    .await;
    let h = e.quiet().await;
    assert_eq!(in_channel(&h, &id).len(), 2, "une demande, une réponse");
    let ailleurs = h["agents"].as_array().unwrap();
    assert!(
        !ailleurs
            .iter()
            .any(|a| a["agentId"] == "a1" && a["thread"].is_null() && !a["context"].is_null()),
        "aucune session dans le fil principal : {ailleurs:?}"
    );
}

#[tokio::test]
async fn an_agent_does_not_wake_itself_elsewhere_by_accident() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let x = fil(&mut c, "Un", &["a1", "a2"]).await;
    let ecrire = |texte: &str| json!({ "fil": x, "texte": texte });
    e.ok("a1", "ecrire", ecrire("dis:pour Critique")).await;
    c.expect("Critique répond", is_done_in("Critique", x.clone()))
        .await;
    let h = e.quiet().await;
    let a_dit = |h: &Value, texte: &str| {
        in_channel(h, &x)
            .iter()
            .filter(|(qui, dit)| qui == "Assistant" && dit == texte)
            .count()
    };
    assert_eq!(a_dit(&h, "pour Critique"), 0, "{h}");
    // S'il se nomme, il se parle.
    e.ok("a1", "ecrire", ecrire("dis:moi @Assistant")).await;
    c.expect("il répond", is_done_in("Assistant", x.clone()))
        .await;
}

#[tokio::test]
async fn an_unknown_thread_has_no_tools() {
    let e = env(two_agents()).await;
    let res = http()
        .post(e.mcp_url("a1&fil=absent"))
        .header("x-binome-token", TOKEN)
        .body(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 404);
}

/// Le fil de ce nom, dans l'historique.
pub(crate) fn du_nom(h: &Value, nom: &str) -> Value {
    let fils = h["channels"].as_array().unwrap();
    let trouve = fils.iter().find(|f| f["name"] == nom);
    trouve.unwrap_or_else(|| panic!("{nom} : {fils:?}")).clone()
}

pub(super) fn etat(h: &Value, agent: &str, fil: &str) -> (String, String) {
    let tous = h["agents"].as_array().unwrap();
    let la = |a: &&Value| a["agentId"] == agent && a["thread"].as_str().unwrap_or("fil") == fil;
    let a = tous.iter().find(la).unwrap_or_else(|| panic!("{tous:?}"));
    let mot = |k: &str| a[k].as_str().unwrap_or_default().to_string();
    (mot("state"), mot("detail"))
}

#[tokio::test]
async fn an_agent_gives_itself_a_piece_of_work_and_gets_it_back() {
    let e = env_mcp(two_agents()).await;
    let mut c = e.join("Maître").await;
    let demande = json!({ "agents": ["moi"], "mission": "dis:trouvé", "nom": "Recherche" });
    c.say(&format!("outil:json ouvrir_fil {demande}")).await;
    let ouvert = c.expect("fil ouvert", |v| v["type"] == "channel").await["channel"].clone();
    assert_eq!(ouvert["members"], json!(["a1"]));
    assert_eq!(
        (&ouvert["createdBy"], &ouvert["parent"]),
        (&json!("a1"), &json!("fil"))
    );
    let id = ouvert["id"].as_str().unwrap().to_string();
    let m = c
        .expect("il y travaille", |v| {
            is_done_in("Assistant", id.clone())(v) && v["message"]["text"] == "trouvé"
        })
        .await;
    assert_eq!(m["message"]["thread"], Value::Null);
    // La réponse lui revient là d'où il l'a demandée, et il la dit à l'humain.
    c.expect("il reçoit la réponse", |v| {
        is_done_in("Assistant", "fil".into())(v)
            && v["message"]["text"]
                .as_str()
                .unwrap()
                .starts_with("Reçu : trouvé")
    })
    .await;
    e.quiet().await;
    // L'humain qui y écrit ne parle qu'à ceux qui y travaillent.
    let avant = e.prompts_of("Assistant").len();
    c.say_in(&id, "dis:bien").await;
    c.expect("il lui répond", |v| {
        is_done_in("Assistant", id.clone())(v) && v["message"]["text"] == "bien"
    })
    .await;
    e.quiet().await;
    let prompts = e.prompts_of("Assistant");
    let recus = prompts[avant..].concat();
    let de_l_humain = recus.iter().filter(|b| b.ends_with("Maître : dis:bien"));
    assert_eq!(de_l_humain.count(), 1, "{recus:?}");
    // Deux contextes : la mission n'est pas dans celui du fil principal.
    let consignes = e.prompts_of("Assistant").concat();
    let consignes = consignes.iter().filter(|b| b.starts_with("Tu es l'agent"));
    assert_eq!(consignes.count(), 2);
}

#[tokio::test]
async fn a_thread_has_its_effort_its_role_and_its_copy() {
    let e = env(two_agents()).await;
    let mut settings = e.state.store().settings().unwrap();
    settings.roles = serde_json::from_value(json!([
        { "id": "r1", "name": "Relecteur", "prompt": "Relis tout.", "readOnly": true }
    ]))
    .unwrap();
    e.state.store().save_settings(&settings).unwrap();
    let voulu = json!({
        "agents": ["Critique"], "mission": "dis:lu", "nom": "Relecture",
        "role": "relecteur", "effort": "bas"
    });
    let dit = e.ok("a1", "ouvrir_fil", voulu).await;
    assert!(dit.starts_with("Fil « Relecture » ouvert"), "{dit}");
    let h = e.quiet().await;
    let f = du_nom(&h, "Relecture");
    assert_eq!(f["settings"], json!({ "role": "r1", "effort": "bas" }));
    let id = f["id"].as_str().unwrap();
    let consigne = e.prompts_of("Critique").concat()[0].clone();
    assert!(
        consigne.contains("Ton rôle : Relecteur. Relis tout."),
        "{consigne}"
    );
    // Ses droits sont ceux du rôle là, et les siens ailleurs.
    let note = json!({ "nom": "X" });
    let refus = e
        .fails(&format!("a2&fil={id}"), "creer_sous_canevas", note.clone())
        .await;
    assert!(refus.contains("lecture seule"), "{refus}");
    e.ok("a2", "creer_sous_canevas", note).await;

    for (voulu, attendu) in [
        (
            json!({ "agents": ["Critique"], "mission": "x", "role": "Chef" }),
            "Rôle inconnu : « Chef ». Rôles : Relecteur.",
        ),
        (
            json!({ "agents": ["Fantôme"], "mission": "x" }),
            "Agent inconnu : « Fantôme ». Utilise lister_agents pour connaître les noms.",
        ),
        (
            json!({ "agents": [], "mission": "x" }),
            "Nomme au moins un agent, toi compris.",
        ),
        (
            json!({ "agents": ["moi"], "mission": " " }),
            "La mission est vide.",
        ),
        (
            json!({ "agents": ["moi"], "mission": "x", "copie": "oui" }),
            "Argument « copie » invalide : true ou false est attendu.",
        ),
    ] {
        assert_eq!(e.fails("a1", "ouvrir_fil", voulu).await, attendu);
    }
    assert_eq!(e.history().await["channels"].as_array().unwrap().len(), 1);
}

/// Ouvrir un fil ne rend pas à un agent des droits que son rôle lui retire.
#[tokio::test]
async fn a_read_only_agent_takes_no_role_that_writes() {
    let mut agents = two_agents();
    agents[1]["role"] = json!("r1");
    let e = env(agents).await;
    let mut settings = e.state.store().settings().unwrap();
    settings.roles = serde_json::from_value(json!([
        { "id": "r1", "name": "Relecteur", "prompt": "", "readOnly": true },
        { "id": "r2", "name": "Auditeur", "prompt": "", "readOnly": true },
        { "id": "r3", "name": "Codeur", "prompt": "", "readOnly": false }
    ]))
    .unwrap();
    e.state.store().save_settings(&settings).unwrap();
    let voulu = |agent: &str, role: &str| json!({ "agents": [agent], "mission": "dis:x", "nom": role, "role": role });
    assert_eq!(
        e.fails("a1", "ouvrir_fil", voulu("Critique", "Codeur"))
            .await,
        "« Critique » est en lecture seule : il ne peut pas être « Codeur », qui écrit."
    );
    e.ok("a1", "ouvrir_fil", voulu("Critique", "Auditeur"))
        .await;
    e.ok("a1", "ouvrir_fil", voulu("moi", "Codeur")).await;
    e.quiet().await;
}

#[tokio::test]
async fn a_thread_without_a_name_takes_those_of_its_agents() {
    let e = env(two_agents()).await;
    for (agents, nom) in [
        (json!(["moi"]), "Assistant"),
        (json!(["Critique"]), "Assistant · Critique"),
    ] {
        let voulu = json!({ "agents": agents, "mission": "dis:x" });
        e.ok("a1", "ouvrir_fil", voulu).await;
        assert_eq!(du_nom(&e.quiet().await, nom)["createdBy"], "a1");
    }
    // Nommé deux fois, un agent n'y est qu'une.
    let voulu = json!({
        "agents": ["Critique", "moi", "critique"], "mission": "dis:x", "nom": "Tous"
    });
    e.ok("a1", "ouvrir_fil", voulu).await;
    let h = e.quiet().await;
    assert_eq!(du_nom(&h, "Tous")["members"], json!(["a2", "a1"]));
}

#[tokio::test]
async fn a_thread_with_its_effort_keeps_its_session_when_a_setting_is_saved() {
    let e = env(two_agents()).await;
    let voulu =
        json!({ "agents": ["Critique"], "mission": "dis:un", "nom": "Fond", "effort": "haut" });
    e.ok("a1", "ouvrir_fil", voulu).await;
    let id = du_nom(&e.quiet().await, "Fond")["id"].clone();
    e.set_agents(two_agents()).await;
    let mut c = e.join("Maître").await;
    let id = id.as_str().unwrap();
    c.say_in(id, "dis:deux").await;
    c.expect("réponse", is_done_in("Critique", id.to_string()))
        .await;
    // La même session : la seconde demande ne redonne pas la consigne.
    let demandes = e.prompts_of("Critique");
    assert_eq!(demandes.len(), 2, "{demandes:?}");
    assert!(!demandes[1][0].starts_with("Tu es l'agent"), "{demandes:?}");
}

#[tokio::test]
async fn an_effort_out_of_range_is_refused_or_told() {
    let mut critique = agent("a2", "Critique");
    critique["efforts"] = json!({ "min": "bas", "max": "bas", "strict": true });
    let e = env(vec![agent("a1", "Assistant"), critique.clone()]).await;
    let voulu =
        |effort: &str| json!({ "agents": ["Critique"], "mission": "dis:x", "effort": effort });
    assert_eq!(
        e.fails("a1", "ouvrir_fil", voulu("haut")).await,
        "« Critique » travaille avec un effort de bas à bas, pas haut."
    );
    e.ok("a1", "ouvrir_fil", voulu("bas")).await;
    critique["efforts"]["strict"] = json!(false);
    e.set_agents(vec![agent("a1", "Assistant"), critique]).await;
    let dit = e.ok("a1", "ouvrir_fil", voulu("haut")).await;
    assert!(
        dit.contains("« Critique » : effort conseillé de bas à bas."),
        "{dit}"
    );
}

#[tokio::test]
async fn an_agent_works_in_no_more_threads_than_allowed() {
    let mut critique = agent("a2", "Critique");
    critique["maxInstances"] = json!(1);
    let e = env(vec![agent("a1", "Assistant"), critique]).await;
    let mut c = e.join("Maître").await;
    let (x, y) = (
        fil(&mut c, "Un", &["a2"]).await,
        fil(&mut c, "Deux", &["a1", "a2"]).await,
    );
    let z = fil(&mut c, "Trois", &["a2"]).await;
    c.say_in(&x, "sois lent").await;
    c.expect("il commence", |v| v["type"] == "chunk").await;
    // Un agent demande d'abord, l'humain ensuite : l'humain passe devant.
    e.ok("a1", "ecrire", json!({ "fil": y, "texte": "dis:deux" }))
        .await;
    c.say_in(&z, "dis:trois").await;
    let h = e
        .wait_history("les deux attendent", |h| {
            [&y, &z].iter().all(|f| {
                h["agents"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|a| a["thread"] == ***f && a["state"] == "starting")
            })
        })
        .await;
    let attend = "En attente : « Critique » travaille déjà dans 1 fil, son maximum.";
    assert_eq!(etat(&h, "a2", &y), ("starting".into(), attend.into()));
    c.send(json!({ "type": "stop", "agentId": "a2", "thread": x }))
        .await;
    let mut ordre = Vec::new();
    c.until("chacun son tour", |v| {
        let m = &v["message"];
        if v["type"] == "message" && m["authorName"] == "Critique" && m["status"] == "done" {
            ordre.push(m["text"].as_str().unwrap().to_string());
        }
        ordre.len() == 2
    })
    .await;
    assert_eq!(ordre, ["trois", "deux"]);

    // Arrêté pendant qu'il attend, il n'attend plus.
    c.say_in(&x, "sois lent").await;
    c.expect("il recommence", |v| v["type"] == "chunk").await;
    c.say_in(&y, "dis:jamais").await;
    e.wait_history("il attend", |h| etat(h, "a2", &y).0 == "starting")
        .await;
    c.send(json!({ "type": "stop", "agentId": "a2", "thread": y }))
        .await;
    e.wait_history("il n'attend plus", |h| etat(h, "a2", &y).0 == "idle")
        .await;
    c.send(json!({ "type": "stop" })).await;
    let h = e.quiet().await;
    assert!(!texts(&h, "Critique").contains(&"jamais".to_string()));
}

#[tokio::test]
async fn a_stopped_thread_leaves_the_requests_of_the_others() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let x = fil(&mut c, "Un", &["a2"]).await;
    let y = fil(&mut c, "Deux", &["a2"]).await;
    let mut demandes = Vec::new();
    for f in [&x, &y] {
        c.say_in(f, "permission").await;
        let p = c.expect("il demande", |v| v["type"] == "permission").await;
        demandes.push(p["requestId"].clone());
    }
    c.send(json!({ "type": "stop", "agentId": "a2", "thread": x }))
        .await;
    c.expect("arrêté", is_message("Critique", "cancelled"))
        .await;
    c.send(json!({ "type": "permit", "requestId": demandes[1], "optionId": "autoriser" }))
        .await;
    let r = c.expect("réponse", is_message("Critique", "done")).await;
    assert_eq!(r["message"]["channel"], *y);
    assert_eq!(r["message"]["text"], "Autorisé");
}

#[tokio::test]
async fn an_agent_sees_which_threads_are_at_work() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let x = fil(&mut c, "Un", &["a2"]).await;
    fil(&mut c, "Deux", &["a2"]).await;
    c.say_in(&x, "sois lent").await;
    c.expect("il travaille", |v| v["type"] == "chunk").await;
    let dit = e.ok("a2", "lister_fils", json!({})).await;
    let etats: Vec<&str> = dit
        .lines()
        .skip(1)
        .map(|l| l.rsplit(", ").next().unwrap())
        .collect();
    assert_eq!(etats, ["au travail", "au repos"], "{dit}");
    c.send(json!({ "type": "stop" })).await;
}

#[tokio::test]
async fn a_finished_thread_is_put_away_with_those_it_opened() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    e.ok(
        "a1",
        "ouvrir_fil",
        json!({ "agents": ["Critique"], "mission": "sois lent", "nom": "Un" }),
    )
    .await;
    c.expect("il commence", |v| v["type"] == "chunk").await;
    let un = du_nom(&e.history().await, "Un")["id"]
        .as_str()
        .unwrap()
        .to_string();
    let dedans = format!("a2&fil={un}");
    e.ok(
        &dedans,
        "ouvrir_fil",
        json!({ "agents": ["Assistant"], "mission": "sois lent", "nom": "Deux" }),
    )
    .await;
    // Pas de l'intérieur : il s'arrêterait lui-même.
    assert_eq!(
        e.fails(&dedans, "fermer_fil", json!({ "fil": "Un" })).await,
        "Tu travailles dans ce fil : finis ta réponse, et celui qui l'a ouvert le rangera."
    );
    assert_eq!(
        e.fails(&dedans, "fermer_fil", json!({ "fil": "fil" }))
            .await,
        "Le fil principal ne se range pas."
    );
    assert_eq!(
        e.ok("a1", "fermer_fil", json!({ "fil": "Un" })).await,
        "Fil « Un » rangé."
    );
    let h = e.quiet().await;
    for nom in ["Un", "Deux"] {
        assert_eq!(du_nom(&h, nom)["closed"], true, "{nom}");
    }
    assert_eq!(texts(&h, "Critique").len(), 2, "sa mission, son travail");
    assert!(
        !e.ok("a1", "lister_fils", json!({}))
            .await
            .contains("« Un »")
    );
    // Y écrire le rouvre, lui seul.
    c.say_in(&un, "dis:encore").await;
    c.expect("il répond", |v| {
        is_done_in("Critique", un.clone())(v) && v["message"]["text"] == "encore"
    })
    .await;
    let h = e.quiet().await;
    assert_eq!(du_nom(&h, "Un").get("closed"), None);
    assert_eq!(du_nom(&h, "Deux")["closed"], true);
    // L'humain range aussi.
    c.send(json!({ "type": "closeChannel", "channel": un, "closed": true }))
        .await;
    e.wait_history("rangé", |h| du_nom(h, "Un")["closed"] == true)
        .await;
}

#[tokio::test]
async fn an_agent_sees_what_the_others_cost_before_asking_them() {
    let mut agents = vec![
        agent("a1", "Assistant"),
        agent("a2", "Critique"),
        agent("a3", "Local"),
    ];
    agents[0]["model"] = json!("anthropic/claude-opus-5-5");
    agents[1]["model"] = json!("anthropic/claude-haiku-5-5");
    agents[2]["model"] = json!("ollama/qwen");
    agents[2]["efforts"] = json!({ "min": null, "max": "low", "strict": false });
    let e = env(agents).await;
    let dit = e.ok("a1", "lister_agents", json!({})).await;
    let lignes: Vec<&str> = dit.lines().collect();
    assert!(lignes[0].contains("$ la tâche moyenne"), "{dit}");
    assert!(!lignes[0].contains("fois le tien"), "{dit}");
    assert!(lignes[1].contains("$ la tâche moyenne, "), "{dit}");
    assert!(lignes[1].contains(" fois le tien"), "{dit}");
    assert!(lignes[1].contains("4 fils à la fois"), "{dit}");
    assert!(lignes[2].contains("gratuit (modèle de ce PC)"), "{dit}");
    assert!(lignes[2].contains("1 fil à la fois"), "{dit}");
    assert!(lignes[2].contains("effort conseillé jusqu'à low"), "{dit}");
    let ouvert = json!({ "agents": ["Critique"], "mission": "dis:x" });
    let dit = e.ok("a1", "ouvrir_fil", ouvert).await;
    assert!(dit.contains("« Critique » : environ "), "{dit}");
    assert!(dit.contains(" fois le tien"), "{dit}");

    // Assez de tours mesurés avec ce modèle : leur moyenne remplace la tâche
    // supposée, et ceux d'un autre modèle n'y changent rien.
    let harness = e.state.store().project(&e.project).unwrap().agents[1]
        .harness
        .clone();
    let mesurer = |modele: &str, harness: &str, entree: u64| {
        let tour = binome_store::conso::Tour {
            harness: harness.into(),
            modele: modele.into(),
            entree,
            ..Default::default()
        };
        let conso = e.state.store().conso().unwrap();
        for _ in 0..20 {
            conso
                .ajouter(&tour, time::OffsetDateTime::now_utc())
                .unwrap();
        }
    };
    let critique = async || {
        let dit = e.ok("a1", "lister_agents", json!({})).await;
        dit.lines().nth(1).unwrap().to_string()
    };
    let suppose = critique().await;
    mesurer("anthropic/claude-opus-5-5", &harness, 50_000_000);
    mesurer("anthropic/claude-haiku-5-5", "autre", 50_000_000);
    assert_eq!(critique().await, suppose);
    mesurer("anthropic/claude-haiku-5-5", &harness, 50_000_000);
    assert_ne!(critique().await, suppose);
}

#[tokio::test]
async fn the_human_is_told_when_many_threads_are_opened() {
    let e = env(two_agents()).await;
    for i in 0..20 {
        assert_eq!(e.du_systeme().await.len(), 0, "{i}");
        e.ok(
            "a1",
            "ouvrir_fil",
            json!({ "agents": ["moi"], "mission": "dis:x" }),
        )
        .await;
        e.quiet().await;
    }
    assert_eq!(
        e.du_systeme().await,
        [
            "Les agents ont ouvert 20 fils depuis ton dernier message. Rien n'est arrêté : pour arrêter un fil, ouvre-le et arrête ceux qui y travaillent."
        ]
    );
}

#[tokio::test]
async fn putting_a_thread_away_stops_what_runs_in_it() {
    let e = env_mcp(two_agents()).await;
    let mut c = e.join("Maître").await;
    let x = fil(&mut c, "Un", &["a2"]).await;
    c.say_in(&x, "sois lent").await;
    c.expect("il travaille", |v| v["type"] == "chunk").await;
    // Un second message attend dans sa file.
    c.say_in(&x, "dis:jamais").await;
    let ranger = |fil: &str| json!({ "type": "closeChannel", "channel": fil, "closed": true });
    c.send(ranger(&x)).await;
    c.expect("arrêté", is_message("Critique", "cancelled"))
        .await;
    e.plus_de_processus().await;
    let h = e.quiet().await;
    assert_eq!(texts(&h, "Critique").len(), 1, "{h}");

    // Une autorisation demandée se retire avec le fil.
    c.say_in(&x, "permission").await;
    let p = c.expect("demande", |v| v["type"] == "permission").await;
    c.send(ranger(&x)).await;
    let fini = c.expect("retirée", |v| v["type"] == "permissionDone").await;
    assert_eq!(fini["requestId"], p["requestId"]);
    e.plus_de_processus().await;
}

impl Env {
    async fn plus_de_processus(&self) {
        for _ in 0..100 {
            if self.alive_pids().is_empty() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("un harness tourne encore");
    }
}

#[tokio::test]
async fn an_agent_can_work_in_a_copy_in_one_thread_only() {
    let e = env(two_agents()).await;
    for (nom, copie) in [("Un", json!(true)), ("Deux", json!(false))] {
        e.ok(
            "a1",
            "ouvrir_fil",
            json!({ "agents": ["Critique"], "mission": "dis:x", "nom": nom, "copie": copie }),
        )
        .await;
        let f = du_nom(&e.quiet().await, nom);
        assert_eq!(f["settings"], json!({ "copy": copie }));
    }
    let un = du_nom(&e.history().await, "Un")["id"].clone();
    let la = format!("a2&fil={}", un.as_str().unwrap());
    let ou = async |qui: &str| e.ok(qui, "lister_dossiers", json!({})).await;
    assert_ne!(ou(&la).await, ou("a2").await, "sa copie, là seulement");
}

#[tokio::test]
async fn the_session_of_a_thread_closes_by_itself_after_a_rest() {
    let e = env(two_agents()).await;
    let salle = e.state.room(&e.project).unwrap();
    salle.chat().regler_le_repos(Duration::from_millis(300));
    let mut c = e.join("Maître").await;
    let x = fil(&mut c, "Un", &["a2"]).await;
    c.say("dis:ici").await;
    c.say_in(&x, "dis:premier").await;
    e.wait_history("les deux ont répondu", |h| {
        texts(h, "Critique").contains(&"premier".to_string())
            && texts(h, "Assistant").contains(&"ici".to_string())
    })
    .await;
    for _ in 0..200 {
        if e.alive_pids().len() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // Celle du fil principal reste ouverte, même longtemps après.
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(e.alive_pids().len(), 1);
}

#[tokio::test]
async fn the_session_of_a_resting_thread_closes_and_starts_again() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let x = fil(&mut c, "Un", &["a2"]).await;
    let y = fil(&mut c, "Deux", &["a2"]).await;
    c.say("dis:ici").await;
    c.say_in(&x, "dis:premier").await;
    c.say_in(&y, "sois lent").await;
    e.wait_history("deux au repos", |h| {
        etat(h, "a2", &x).0 == "idle" && etat(h, "a1", "fil").0 == "idle"
    })
    .await;
    c.expect("l'autre travaille", |v| v["type"] == "chunk")
        .await;
    let salle = e.state.room(&e.project).unwrap();
    salle
        .chat()
        .fermer_les_sessions_au_repos(Duration::from_secs(60));
    assert_eq!(e.alive_pids().len(), 3, "pas encore");
    salle.chat().fermer_les_sessions_au_repos(Duration::ZERO);
    for _ in 0..100 {
        if e.alive_pids().len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // Restent le fil principal, et celui qui travaille.
    assert_eq!(e.alive_pids().len(), 2);
    c.send(json!({ "type": "stop" })).await;
    e.quiet().await;
    // Au message suivant, il relit ce qui s'est dit là.
    c.say_in(&x, "dis:second").await;
    e.wait_history("il répond", |h| {
        texts(h, "Critique").contains(&"second".to_string())
    })
    .await;
    let recus = e.prompts_of("Critique").concat();
    assert!(
        recus
            .iter()
            .any(|b| b.starts_with("Dit ici sans toi") && b.contains("premier")),
        "{recus:?}"
    );
}
