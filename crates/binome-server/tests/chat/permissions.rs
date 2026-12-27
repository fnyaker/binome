//! Les droits réglés par agent (`docs/securite.md` § 2 et 7) : outils retirés,
//! commandes interdites ou toujours demandées, accords à oublier, et fichiers
//! touchés au journal d'audit.

use super::securite::app_approval;
use super::*;

fn is_permission(v: &Value) -> bool {
    v["type"] == "permission"
}

/// L'agent `a1` avec ces réglages, et « Critique ».
fn regle(change: Value) -> Vec<Value> {
    let mut agents = two_agents();
    for (cle, valeur) in change.as_object().unwrap() {
        agents[0][cle] = valeur.clone();
    }
    agents
}

impl Env {
    async fn outils(&self, agent: &str) -> Vec<String> {
        let liste = self
            .rpc(
                agent,
                json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
            )
            .await;
        let outils = liste["result"]["tools"].as_array().unwrap();
        let nom = |t: &Value| t["name"].as_str().unwrap().to_string();
        outils.iter().map(nom).collect()
    }

    /// `GET` (sans corps) ou `DELETE` des accords retenus.
    async fn accords(&self, oubli: Option<Value>) -> Value {
        let url = format!(
            "http://{}/api/projects/{}/approbations",
            self.host, self.project
        );
        let requete = match &oubli {
            None => http().get(url),
            Some(corps) => http().delete(url).json(corps),
        };
        let res = requete
            .header("x-binome-token", TOKEN)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        res.json().await.unwrap()
    }
}

// --- Outils retirés -----------------------------------------------------------

#[tokio::test]
async fn a_family_of_tools_is_taken_from_one_agent() {
    let e = env_mcp(two_agents()).await;
    e.set_agents(regle(json!({ "toolsOff": ["git", "cartes"] })))
        .await;
    let siens = e.outils("a1").await;
    let a = |outils: &[String], nom: &str| outils.iter().any(|o| o == nom);
    assert!(a(&siens, "ecrire") && a(&siens, "lire_canevas") && a(&siens, "ouvrir_page"));
    assert!(!a(&siens, "commiter") && !a(&siens, "creer_carte"));
    let autres = e.outils("a2").await;
    assert!(a(&autres, "commiter") && a(&autres, "creer_carte"));

    // Demandé quand même : refusé, avec la raison.
    let (texte, erreur) = e.tool("a1", "commiter", json!({ "message": "x" })).await;
    assert!(
        erreur && texte.starts_with("L'humain t'a retiré cet outil (famille « Git »)"),
        "{texte}"
    );
    e.ok("a1", "ajouter_note", json!({ "texte": "x" })).await;
}

#[tokio::test]
async fn an_agent_is_told_what_it_lost_and_restarts_with_the_new_list() {
    let e = env_mcp(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    assert!(
        !e.prompts_of("Assistant")[0]
            .join("\n")
            .contains("t'a retiré")
    );

    e.set_agents(regle(
        json!({ "toolsOff": ["canevas"], "browser": "off", "commandBlock": ["rm"] }),
    ))
    .await;
    assert!(!e.outils("a1").await.iter().any(|o| o == "ouvrir_page"));
    c.say("encore").await;
    let trames = c.until("réponse", is_message("Assistant", "done")).await;
    assert!(
        trames
            .iter()
            .any(|t| t["type"] == "agentState" && t["state"] == "starting"),
        "la session repart : {trames:#?}"
    );
    let prompt = e.prompts_of("Assistant").pop().unwrap().join("\n");
    for dit in [
        "L'humain t'a retiré ces outils de Binome : Canevas, Navigateur. Fais sans.",
        "Commandes que l'humain t'interdit : rm.",
    ] {
        assert!(prompt.contains(dit), "{prompt}");
    }
}

#[tokio::test]
async fn an_absurd_pattern_is_refused() {
    let e = env(two_agents()).await;
    let trop: Vec<String> = (0..51).map(|n| format!("x{n}")).collect();
    let mut agents = two_agents();
    agents[0]["commandBlock"] = json!(trop);
    assert_eq!(
        e.put_project(json!({ "agents": agents })).await.status(),
        400
    );
    let corps = json!({ "agents": two_agents(), "commandAsk": trop });
    assert_eq!(e.put_project(corps).await.status(), 400);
    let res = e.put_settings(|s| s["commandAsk"] = json!(trop)).await;
    assert_eq!(res.status(), 400);
}

// --- Commandes ----------------------------------------------------------------

#[tokio::test]
async fn a_forbidden_command_is_refused_without_asking() {
    let e = env(regle(json!({ "commandBlock": ["docker *"] }))).await;
    // Même quand tout est accordé d'office.
    app_approval(&e, "permission", "auto");
    let mut c = e.join("Maître").await;
    for tour in 0..2 {
        c.say("commande:cd a && docker rm -f base").await;
        let trames = c.until("réponse", is_message("Assistant", "done")).await;
        assert!(!trames.iter().any(is_permission), "{trames:#?}");
        assert_eq!(trames.last().unwrap()["message"]["text"], "Refusé");
        // Dit une fois dans le fil, pas à chaque essai.
        let dits = trames
            .iter()
            .filter(|t| {
                t["message"]["text"].as_str().is_some_and(|t| {
                    t.starts_with(
                        "« Assistant » voulait lancer une commande interdite (« docker * »)",
                    )
                })
            })
            .count();
        assert_eq!(dits, usize::from(tour == 0), "{trames:#?}");
    }
    let audit = e.audit("kind=approval").await;
    assert_eq!(audit[0]["action"], "cd a && docker rm -f base");
    assert_eq!(audit[0]["outcome"], "refusée d'office");

    // Une autre commande passe, un autre agent aussi.
    for dit in ["commande:docker-compose", "commande:docker ps\n@Critique"] {
        c.say(dit).await;
        let fini = |v: &Value| v["type"] == "message" && v["message"]["text"] == "Autorisé";
        c.expect(dit, fini).await;
    }
}

#[tokio::test]
async fn some_commands_always_ask_whatever_was_granted() {
    let e = env(two_agents()).await;
    app_approval(&e, "permission", "auto");
    let mut c = e.join("Maître").await;
    c.say("commande:ls").await;
    let trames = c.until("réponse", is_message("Assistant", "done")).await;
    assert!(!trames.iter().any(is_permission));

    c.say("commande:sudo apt install x").await;
    let p = c.expect("demande", is_permission).await;
    assert_eq!(p["title"], "Terminal");
    assert_eq!(
        p["detail"],
        "sudo apt install x\n\nCommande toujours soumise à ton accord (« sudo »)."
    );
    assert_eq!(p["remember"], false);
    let choix: Vec<&str> = p["options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["optionId"].as_str().unwrap())
        .collect();
    assert_eq!(choix, ["autoriser", "refuser"], "sans « toujours »");
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
        .await;
    let fini = c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(fini["message"]["text"], "Autorisé");

    // Retenir un accord ne la concerne pas non plus.
    app_approval(&e, "permission", "first");
    let journal = e.state.store().journal(&e.project).unwrap();
    let genre = binome_store::ApprovalKind::Permission;
    journal.remember_approval("a1", genre).unwrap();
    c.say("commande:cd a && git push").await;
    let p = c.expect("demande", is_permission).await;
    assert_eq!(p["remember"], false);
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "refuser" }))
        .await;
    c.expect("réponse", is_message("Assistant", "done")).await;
}

#[tokio::test]
async fn a_question_shows_its_command_with_secrets_masked() {
    let e = env(two_agents()).await;
    e.memory_vault();
    let corps = json!({ "name": "JETON", "value": "sk-test-0123456789" });
    e.secrets(reqwest::Method::PUT, corps).await;
    let mut c = e.join("Maître").await;
    c.say("commande:curl -H sk-test-0123456789").await;
    let p = c.expect("demande", is_permission).await;
    assert_eq!(p["detail"], "curl -H [secret JETON]");
    assert_eq!(p["options"].as_array().unwrap().len(), 3);
}

// --- Accords retenus ------------------------------------------------------------

#[tokio::test]
async fn a_remembered_approval_is_listed_and_forgotten() {
    let e = env(two_agents()).await;
    app_approval(&e, "permission", "first");
    assert_eq!(e.accords(None).await, json!([]));
    let mut c = e.join("Maître").await;
    for qui in ["Assistant", "Critique"] {
        c.say(&format!("@{qui} permission")).await;
        let p = c.expect("demande", is_permission).await;
        let accord =
            json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" });
        c.send(accord).await;
        c.expect("réponse", is_message(qui, "done")).await;
    }
    let journal = e.state.store().journal(&e.project).unwrap();
    journal.grant_domain("parti", "exemple.fr").unwrap();
    let vus = e.accords(None).await;
    assert_eq!(vus.as_array().unwrap().len(), 3);
    assert_eq!(vus[0]["domain"], "exemple.fr");
    assert_eq!(vus[0].get("agentName"), None);
    assert_eq!(
        (&vus[2]["agentName"], &vus[2]["kind"], &vus[2]["agentId"]),
        (&json!("Assistant"), &json!("permission"), &json!("a1"))
    );

    // Un seul oublié : lui seul est redemandé.
    let reste = e
        .accords(Some(json!({ "agent": "a1", "kind": "permission" })))
        .await;
    assert_eq!(reste.as_array().unwrap().len(), 2);
    c.say("@Critique permission").await;
    let trames = c
        .until("sans demande", is_message("Critique", "done"))
        .await;
    assert!(!trames.iter().any(is_permission));
    c.say("@Assistant permission").await;
    c.expect("redemandé", is_permission).await;

    assert_eq!(e.accords(Some(json!({}))).await, json!([]));
}

/// Oublier un domaine vaut tout de suite, sans attendre la session suivante.
#[tokio::test]
async fn a_forgotten_domain_is_closed_at_once() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    app_approval(&e, "network", "first");
    let mut c = e.join("Maître").await;
    let cible = "reseau:bloque.invalid:443";
    c.say(cible).await;
    let p = c.expect("carte", is_permission).await;
    let accord =
        json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser-domaine" });
    c.send(accord).await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    for _ in 0..100 {
        if e.accords(None).await != json!([]) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(e.accords(None).await[0]["domain"], "bloque.invalid");
    c.say(cible).await;
    let trames = c.until("réponse", is_message("Assistant", "done")).await;
    assert!(!trames.iter().any(is_permission), "{trames:#?}");

    let oubli = json!({ "agent": "a1", "kind": "network", "domain": "bloque.invalid" });
    assert_eq!(e.accords(Some(oubli)).await, json!([]));
    c.say(cible).await;
    c.expect("redemandé", is_permission).await;
}

// --- Fichiers touchés -------------------------------------------------------------

#[tokio::test]
async fn the_audit_log_names_the_files_a_harness_tool_touches() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("code:ecrit src/a.rs a\\n\nlit src/a.rs\nlit /etc/hostname")
        .await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let audit = e.audit("kind=file").await;
    let lignes: Vec<_> = audit
        .iter()
        .rev()
        .map(|l| {
            (
                l["action"].as_str().unwrap(),
                l["outcome"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        lignes,
        [
            ("src/a.rs", "modifié"),
            ("src/a.rs", "lu"),
            ("/etc/hostname", "lu")
        ]
    );
    assert_eq!(audit[0]["agentName"], "Assistant");
    assert_ne!(audit[0]["detail"], "");
}

// --- Cumul dangereux ----------------------------------------------------------------

#[tokio::test]
async fn an_agent_that_can_leak_what_it_sees_is_reported() {
    let e = env(two_agents()).await;
    let risques = async || -> Value {
        http()
            .get(format!(
                "http://{}/api/projects/{}/risques",
                e.host, e.project
            ))
            .header("x-binome-token", TOKEN)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    };
    assert_eq!(risques().await, json!([]), "rien de privé");
    e.memory_vault();
    let corps =
        json!({ "project": e.project, "name": "JETON", "value": "abcdefgh", "agents": ["a2"] });
    e.secrets(reqwest::Method::PUT, corps).await;
    let vus = risques().await;
    assert_eq!(vus.as_array().unwrap().len(), 1, "{vus}");
    assert_eq!(vus[0]["agentId"], "a2");
    let constat = vus[0]["constat"].as_str().unwrap();
    assert!(
        constat.contains("Données privées : secrets JETON."),
        "{constat}"
    );
}
