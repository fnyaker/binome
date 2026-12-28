//! La connexion de Claude Code : renouvelée par le PC seulement, et ce que
//! l'humain lit quand elle est perdue. Voir `docs/conteneurs.md`.

use super::*;

const FICHIER: &str = ".claude/.credentials.json";

fn claude() -> Vec<Value> {
    vec![json!({ "id": "a1", "name": "Assistant", "harness": "claude-code" })]
}

fn compte(acces: &str, renouvellement: &str, fin: u64) -> Value {
    json!({ "claudeAiOauth": {
        "accessToken": acces, "refreshToken": renouvellement, "expiresAt": fin
    }})
}

fn ecrire(dir: &Path, v: &Value) {
    std::fs::create_dir_all(dir.join(".claude")).unwrap();
    std::fs::write(dir.join(FICHIER), v.to_string()).unwrap();
}

/// Installe un faux `claude` : `auth status` renouvelle la connexion du PC.
pub(super) async fn installer(e: &Env, neuf: &Value) {
    let claude = e.bin.path().join("claude");
    let script = format!(
        "#!/bin/sh\n[ \"$1 $2\" = \"auth status\" ] && echo '{neuf}' > \"$HOME/{FICHIER}\"\nexit 0\n"
    );
    std::fs::write(&claude, script).unwrap();
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
    e.state.agents().scan_and_connect().await;
}

const LOIN: u64 = 99_999_999_999_999;

#[tokio::test]
async fn the_pc_alone_renews_the_login_and_the_container_follows() {
    let e = env_container(claude(), ContainerPref::Auto, &["podman"]).await;
    ecrire(e.home.path(), &compte("a0", "r0", 1000));
    installer(&e, &compte("a1", "r1", LOIN)).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;

    let copie = e
        .data
        .path()
        .join(".conteneurs/claude-code/home")
        .join(FICHIER);
    let vu = || -> Value { serde_json::from_slice(&std::fs::read(&copie).unwrap()).unwrap() };
    let attendu =
        |acces: &str| json!({ "claudeAiOauth": { "accessToken": acces, "expiresAt": LOIN } });
    assert_eq!(vu(), attendu("a1"));

    // Le PC renouvelle de son côté pendant que la session tourne.
    ecrire(e.home.path(), &compte("a2", "r2", LOIN));
    for _ in 0..100 {
        if vu() == attendu("a2") {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("le conteneur garde l'ancienne connexion : {}", vu());
}

#[tokio::test]
async fn a_lost_login_says_how_to_sign_in_again() {
    let e = env_container(claude(), ContainerPref::Auto, &["podman"]).await;
    installer(&e, &json!({})).await;
    let attendu = |detail: &str| {
        format!(
            "L'agent « Assistant » n'est plus connecté à Claude Code ({detail}). Sur le PC, lance « claude auth login » dans un terminal, puis renvoie ton message."
        )
    };
    let mut c = e.join("Maître").await;
    c.say("connexion-perdue").await;
    c.until("état", is_state("a1", "needsAuth")).await;
    assert_eq!(system_text(&mut c).await, attendu("jeton refusé"));

    // Refusée dès l'ouverture : la même phrase.
    e.flags("--needs-auth");
    c.say("on réessaie").await;
    c.until("état", is_state("a1", "needsAuth")).await;
    assert_eq!(
        system_text(&mut c).await,
        attendu("authentification requise")
    );

    e.flags("");
    c.say("reconnecté").await;
    c.expect("réponse", is_message("Assistant", "done")).await;
}
