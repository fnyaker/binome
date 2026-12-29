//! Les rôles des agents (`docs/roles.md`), de bout en bout.

use super::*;

fn avec_role(id: &str, nom: &str, role: &str) -> Value {
    let mut a = agent(id, nom);
    a["role"] = json!(role);
    a
}

#[tokio::test]
async fn a_role_adds_its_prompt_and_follows_its_changes() {
    let e = env(vec![avec_role("a1", "Assistant", "testeur")]).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let prompt = e.prompts_of("Assistant")[0].join("\n");
    assert!(
        prompt.contains("Ton rôle : Testeur. Tu cherches"),
        "{prompt}"
    );
    assert!(!prompt.contains("lecture seule : ne change"), "{prompt}");

    // Le rôle change pour tous les projets : dit au message suivant.
    let mut s = e.state.store().settings().unwrap();
    s.roles[2].prompt = "Essaie tout deux fois.".into();
    e.state.store().save_settings(&s).unwrap();
    c.say("encore").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    let prompt = e.prompts_of("Assistant")[1].join("\n");
    assert!(
        prompt.contains("Ta façon de travailler a changé"),
        "{prompt}"
    );
    assert!(prompt.contains("Essaie tout deux fois."), "{prompt}");
}

#[tokio::test]
async fn a_read_only_role_has_no_tool_that_changes_the_project() {
    let e = env_mcp(vec![avec_role("a1", "Relecteur", "relecteur")]).await;
    let outils = e
        .rpc(
            "a1",
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
        )
        .await;
    let noms: Vec<&str> = outils["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(noms.contains(&"lire_canevas") && noms.contains(&"ajouter_note"));
    assert!(!noms.contains(&"creer_carte") && !noms.contains(&"commiter"));
    let (texte, erreur) = e.tool("a1", "creer_carte", json!({ "titre": "x" })).await;
    assert!(
        erreur && texte.starts_with("Ton rôle est en lecture seule"),
        "{texte}"
    );
    let (texte, erreur) = e.tool("a1", "ajouter_note", json!({ "texte": "x" })).await;
    assert!(!erreur, "{texte}");
}

#[tokio::test]
async fn a_subagent_gets_a_role_and_never_more_rights_than_its_base() {
    let mut ouvrier = agent("a2", "Ouvrier");
    ouvrier["duplicable"] = json!(true);
    let mut sage = avec_role("a3", "Sage", "relecteur");
    sage["duplicable"] = json!(true);
    let e = env_mcp(vec![agent("a1", "Chef"), ouvrier, sage]).await;
    let mut s = e.state.store().settings().unwrap();
    s.roles[1].advised = Some(binome_store::secours::Secours {
        harness: "opencode".into(),
        model: Some("fort".into()),
        effort: None,
    });
    e.state.store().save_settings(&s).unwrap();

    let (liste, _) = e.tool("a1", "lister_agents", json!({})).await;
    assert!(
        liste.contains("Sage : harness opencode, modèle par défaut, rôle Relecteur"),
        "{liste}"
    );
    assert!(
        liste.ends_with(
            "Rôles à donner à un sous-agent : Architecte, Relecteur, Testeur, Avocat du diable, Chercheur."
        ),
        "{liste}"
    );

    let creer = |base: &str, role: &str| json!({ "base": base, "role": role });
    let (texte, erreur) = e
        .tool("a1", "creer_sous_agent", creer("Ouvrier", "relecteur"))
        .await;
    assert!(!erreur, "{texte}");
    let p = e.state.store().project(&e.project).unwrap();
    let copie = p.agents.last().unwrap();
    assert_eq!(copie.name, "Relecteur");
    assert_eq!(copie.role.as_deref(), Some("relecteur"));
    assert_eq!(copie.model.as_deref(), Some("fort"));

    // Un second du même rôle : le nom est pris, il porte un numéro.
    let (texte, erreur) = e
        .tool("a1", "creer_sous_agent", creer("Ouvrier", "relecteur"))
        .await;
    assert!(!erreur, "{texte}");
    let p = e.state.store().project(&e.project).unwrap();
    assert_eq!(p.agents.last().unwrap().name, "Relecteur 2");

    let (texte, erreur) = e
        .tool("a1", "creer_sous_agent", creer("Sage", "Testeur"))
        .await;
    assert!(erreur && texte.contains("est en lecture seule"), "{texte}");
    let (texte, erreur) = e
        .tool("a1", "creer_sous_agent", creer("Ouvrier", "Roi"))
        .await;
    assert!(
        erreur && texte.contains("Rôle inconnu : « Roi »"),
        "{texte}"
    );
    // En lecture seule elle aussi, la copie est permise.
    let mut s = e.state.store().settings().unwrap();
    s.subagent_limit = 5;
    e.state.store().save_settings(&s).unwrap();
    e.ok("a1", "creer_sous_agent", creer("Sage", "Relecteur"))
        .await;
    // Sans rôle demandé, la copie garde celui de son modèle.
    e.tool("a1", "creer_sous_agent", json!({ "base": "Sage" }))
        .await;
    let p = e.state.store().project(&e.project).unwrap();
    assert_eq!(p.agents.last().unwrap().role.as_deref(), Some("relecteur"));
}

#[tokio::test]
async fn a_read_only_role_sees_the_project_read_only_and_needs_no_copy() {
    let mut a = avec_role("a1", "Relecteur", "relecteur");
    a["workspace"] = json!("copy");
    let e = env_container(vec![a], ContainerPref::Podman, &["podman"]).await;
    let docs = tempfile::tempdir().unwrap();
    let chemin = docs.path().canonicalize().unwrap();
    let regle = e.state.store().update_project(&e.project, |p| {
        p.extra_folders = vec![binome_store::ExtraFolder {
            path: chemin.to_str().unwrap().into(),
            name: "Docs".into(),
            write: true,
        }];
    });
    regle.unwrap();
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Relecteur", "done")).await;
    let lancements = e.engine_calls();
    for monte in ["espace-agents:/projet:ro", ":/dossiers/Docs:ro"] {
        assert!(
            lancements.iter().any(|l| l.contains(monte)),
            "{monte} : {lancements:?}"
        );
    }
}
