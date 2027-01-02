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

#[tokio::test]
async fn an_agent_is_told_which_of_the_tools_it_hears_about_it_lacks() {
    let e = env_mcp(vec![
        avec_role("a1", "Relecteur", "relecteur"),
        agent("a2", "Critique"),
    ])
    .await;
    let mut c = e.join("Maître").await;
    c.say("@Relecteur @Critique bonjour").await;
    c.expect("réponse", is_message("Relecteur", "done")).await;
    e.quiet().await;
    let dit = |qui: &str| e.prompts_of(qui)[0].join("\n");
    let prompt = dit("Relecteur");
    let (_, absents) = prompt
        .split_once("tu n'as pas ces outils, et c'est voulu : ")
        .expect(&prompt);
    let absents = absents.split_once(". ").unwrap().0;
    let absents: Vec<&str> = absents.split(", ").collect();
    for outil in [
        "creer_carte",
        "modifier_element",
        "lancer_bureau",
        "retenir",
    ] {
        assert!(absents.contains(&outil), "{outil} : {absents:?}");
    }
    for outil in ["ajouter_note", "lire_canevas", "ouvrir_page", "ecrire"] {
        assert!(!absents.contains(&outil), "{outil} : {absents:?}");
    }
    let theme = e.ok("a1", "guide_theme", json!({})).await;
    assert!(theme.contains("var(--text)"), "{theme}");
    // Celui qui a tout n'en entend pas parler.
    assert!(!dit("Critique").contains("tu n'as pas ces outils"));
}
