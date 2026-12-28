//! Coffre de secrets (chantier 15b, `docs/securite.md`) : un faux trousseau en
//! mémoire, jamais celui du système. Un secret arrive dans l'environnement du
//! harness, jamais dans son contexte ; sa valeur est masquée partout.

use std::sync::Arc;

use binome_store::coffre::{Trousseau, TrousseauMemoire};

use super::*;

const VALUE: &str = "sk-test-0123456789";

impl Env {
    pub(super) fn memory_vault(&self) -> Arc<TrousseauMemoire> {
        let vault = Arc::new(TrousseauMemoire::default());
        self.state.set_vault(vault.clone());
        vault
    }

    pub(super) async fn secrets(&self, method: reqwest::Method, body: Value) -> (u16, Value) {
        let res = http()
            .request(method, format!("http://{}/api/secrets", self.host))
            .header("x-binome-token", TOKEN)
            .json(&body)
            .send()
            .await
            .unwrap();
        let status = res.status().as_u16();
        let text = res.text().await.unwrap();
        (
            status,
            serde_json::from_str(&text).unwrap_or(Value::String(text)),
        )
    }

    async fn list_secrets(&self, project: Option<&str>) -> Value {
        let url = match project {
            Some(p) => format!("http://{}/api/secrets?project={p}", self.host),
            None => format!("http://{}/api/secrets", self.host),
        };
        let res = http()
            .get(url)
            .header("x-binome-token", TOKEN)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        res.json().await.unwrap()
    }

    /// Tout ce que le moteur a écrit dans le dossier des projets et dans le
    /// dossier du faux moteur (journaux, réglages, prompts…).
    pub(super) fn everything_written(&self) -> String {
        let mut out = String::new();
        for dir in [self.data.path(), self.bin.path()] {
            for entry in walk(dir) {
                if let Ok(bytes) = std::fs::read(&entry) {
                    out.push_str(&String::from_utf8_lossy(&bytes));
                }
            }
        }
        out
    }
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else if path.is_file() {
            out.push(path);
        }
    }
    out
}

#[tokio::test]
async fn a_secret_reaches_the_container_by_name_and_its_value_is_masked_everywhere() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let vault = e.memory_vault();
    let (status, list) = e
        .secrets(
            reqwest::Method::PUT,
            json!({ "name": "JETON_TEST", "value": VALUE }),
        )
        .await;
    assert_eq!(status, 200, "{list}");
    assert_eq!(
        list["app"],
        json!([{ "name": "JETON_TEST", "hasValue": true }])
    );
    assert_eq!(vault.read("application/JETON_TEST"), Ok(Some(VALUE.into())));
    assert_eq!(
        serde_json::to_value(&e.state.store().settings().unwrap().secrets).unwrap(),
        json!([{ "name": "JETON_TEST" }]),
        "seul le nom est dans les réglages"
    );

    let mut c = e.join("Maître").await;
    c.say("env:JETON_TEST").await;
    let frames = c.until("réponse", is_message("Assistant", "done")).await;
    let done = frames.last().unwrap();
    assert_eq!(done["message"]["text"], "Variable : [secret JETON_TEST]");
    for frame in &frames {
        assert!(!frame.to_string().contains(VALUE), "{frame}");
    }
    // Passé par son nom seul au moteur de conteneurs.
    let run = e.engine_calls_starting("podman run").pop().unwrap();
    assert!(run.contains(" -e JETON_TEST "), "{run}");
    // La consigne nomme le secret, sans sa valeur.
    let instruction = &e.prompts_of("Assistant")[0][0];
    assert!(
        instruction.contains(
            "Secrets disponibles en variables d'environnement : JETON_TEST. N'écris jamais leur valeur."
        ),
        "{instruction}"
    );

    // L'humain qui colle la valeur dans le fil : masquée aussi, et l'agent ne
    // la reçoit pas.
    c.say(&format!("voici {VALUE}")).await;
    let done = c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(
        done["message"]["text"],
        "Reçu : voici [secret JETON_TEST] [modèle rapide]"
    );
    let h = e.quiet().await;
    assert!(!h.to_string().contains(VALUE));
    // Un outil MCP : le journal d'audit masque ses arguments.
    let (text, error) = e
        .tool(
            "a1",
            "ecrire",
            json!({ "canal": "fil", "texte": format!("fuite {VALUE}") }),
        )
        .await;
    assert!(!error, "{text}");
    let tools = e.audit("kind=tool").await;
    assert_eq!(tools[0]["action"], "ecrire");
    assert!(
        tools[0]["detail"]
            .as_str()
            .unwrap()
            .contains("[secret JETON_TEST]")
    );
    assert!(
        !e.everything_written().contains(VALUE),
        "aucun fichier ne garde la valeur"
    );
}

#[tokio::test]
async fn a_project_secret_goes_to_its_agents_and_may_reuse_the_application_value() {
    let e = env(two_agents()).await;
    e.memory_vault();
    let put = |body: Value| e.secrets(reqwest::Method::PUT, body);
    assert_eq!(
        put(json!({ "name": "COMMUN", "value": "valeur-commune" }))
            .await
            .0,
        200
    );
    let (status, list) = put(json!({
        "project": e.project, "name": "COMMUN", "agents": ["a2"]
    }))
    .await;
    assert_eq!(status, 200, "{list}");
    assert_eq!(
        list["project"],
        json!([{ "name": "COMMUN", "agents": ["a2"], "hasValue": false }])
    );
    assert_eq!(list["app"], json!([{ "name": "COMMUN", "hasValue": true }]));
    assert_eq!(e.list_secrets(Some(&e.project)).await, list);
    let mut c = e.join("Maître").await;
    c.say("env:COMMUN").await;
    let done = c.expect("Assistant", is_message("Assistant", "done")).await;
    assert_eq!(
        done["message"]["text"], "Variable absente",
        "sur le PC aussi, réservé à a2"
    );
    c.say("env:COMMUN @Critique").await;
    let done = c.expect("Critique", is_message("Critique", "done")).await;
    assert_eq!(done["message"]["text"], "Variable : [secret COMMUN]");

    // Une valeur propre au projet remplace celle de l'application ; la
    // session repart avec elle.
    assert_eq!(
        put(json!({ "project": e.project, "name": "COMMUN", "value": "valeur-du-projet", "agents": ["a2"] }))
            .await
            .0,
        200
    );
    c.say("env:COMMUN @Critique").await;
    let done = c.expect("Critique", is_message("Critique", "done")).await;
    assert_eq!(done["message"]["text"], "Variable : [secret COMMUN]");
    let prompts = e.prompts_of("Critique");
    assert_eq!(prompts.len(), 2, "une nouvelle session : {prompts:?}");

    // Retirer le secret du projet : l'application reprend la main.
    let (status, list) = e
        .secrets(
            reqwest::Method::DELETE,
            json!({ "project": e.project, "name": "COMMUN" }),
        )
        .await;
    assert_eq!(status, 200);
    assert_eq!(list["project"], json!([]));
    c.say("env:COMMUN").await;
    let done = c.expect("Assistant", is_message("Assistant", "done")).await;
    assert_eq!(done["message"]["text"], "Variable : [secret COMMUN]");
    assert!(!e.everything_written().contains("valeur-commune"));
    assert!(!e.everything_written().contains("valeur-du-projet"));
}

#[tokio::test]
async fn bad_secrets_are_refused_and_the_value_is_never_given_back() {
    let e = env(two_agents()).await;
    let vault = e.memory_vault();
    let put = |body: Value| e.secrets(reqwest::Method::PUT, body);
    let (status, text) = put(json!({ "name": "1A", "value": "assez-long" })).await;
    assert_eq!(status, 400);
    assert!(
        text.as_str()
            .unwrap()
            .contains("n'est pas un nom de variable")
    );
    let (status, text) = put(json!({ "name": "A", "value": "abc" })).await;
    assert_eq!(status, 400);
    assert!(
        text.as_str()
            .unwrap()
            .starts_with("un secret fait au moins 4 caractères")
    );
    let (status, text) = put(json!({ "name": "A", "value": "assez-long", "agents": ["a1"] })).await;
    assert_eq!(status, 400);
    assert_eq!(text, "un secret de l'application va à tous les agents");
    let (status, _) = put(json!({ "name": "PATH", "value": "assez-long" })).await;
    assert_eq!(status, 400);
    let (status, _) =
        put(json!({ "project": "inconnu", "name": "A", "value": "assez-long" })).await;
    assert_eq!(status, 404);
    // Sans valeur, un secret de l'application n'en a pas.
    let (status, list) = put(json!({ "name": "VIDE" })).await;
    assert_eq!(status, 200);
    assert_eq!(list["app"], json!([{ "name": "VIDE", "hasValue": false }]));
    assert!(!list.to_string().contains("assez-long"));
    // Les réglages enregistrés par l'interface ne touchent pas aux secrets.
    let res = e.put_settings(|s| s["secrets"] = json!([])).await;
    assert!(res.status().is_success());
    assert_eq!(e.state.store().settings().unwrap().secrets.len(), 1);
    // Retirer efface la valeur du trousseau.
    put(json!({ "name": "VIDE", "value": "une-valeur" })).await;
    assert_eq!(
        vault.read("application/VIDE"),
        Ok(Some("une-valeur".into()))
    );
    let (status, list) = e
        .secrets(reqwest::Method::DELETE, json!({ "name": "VIDE" }))
        .await;
    assert_eq!(status, 200);
    assert_eq!(list["app"], json!([]));
    assert_eq!(vault.read("application/VIDE"), Ok(None));
}

/// Un trousseau injoignable, comme le Secret Service absent.
pub(super) struct Ferme;

impl Trousseau for Ferme {
    fn read(&self, _: &str) -> Result<Option<String>, String> {
        Err("trousseau fermé".into())
    }
    fn write(&self, _: &str, _: &str) -> Result<(), String> {
        Err("trousseau fermé".into())
    }
    fn remove(&self, _: &str) -> Result<(), String> {
        Err("trousseau fermé".into())
    }
}

#[tokio::test]
async fn an_unreachable_keyring_is_said_clearly() {
    let e = env(two_agents()).await;
    e.state.set_vault(Arc::new(Ferme));
    // Sans secret déclaré, le trousseau n'est jamais ouvert.
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    let done = c.expect("réponse", is_message("Assistant", "done")).await;
    assert_eq!(done["message"]["text"], "Reçu : bonjour [modèle rapide]");
    let (status, text) = e
        .secrets(
            reqwest::Method::PUT,
            json!({ "name": "AUTRE", "value": "valeur-longue" }),
        )
        .await;
    assert_eq!(status, 500);
    assert_eq!(text, "trousseau fermé");
    assert!(
        e.state.store().settings().unwrap().secrets.is_empty(),
        "rien d'enregistré"
    );
    // Un secret déclaré, et le trousseau fermé : l'agent ne démarre pas.
    let store = e.state.store();
    let mut settings = store.settings().unwrap();
    settings.secrets.push(binome_store::coffre::SecretRef {
        name: "JETON".into(),
        agents: None,
    });
    store.save_settings(&settings).unwrap();
    c.say("bonjour").await;
    let failed = c.expect("échec", is_message("Binome", "done")).await;
    assert_eq!(
        failed["message"]["text"],
        "L'agent « Assistant » n'a pas pu lire ses secrets : trousseau fermé"
    );
}

#[tokio::test]
async fn a_secret_added_while_the_project_is_open_is_masked_as_soon_as_it_is_saved() {
    let e = env(two_agents()).await;
    e.memory_vault();
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    c.expect("réponse", is_message("Assistant", "done")).await;

    // Un secret de l'application, ajouté projet ouvert : le message de
    // l'humain qui le colle est masqué tout de suite, avant toute session.
    let (status, _) = e
        .secrets(
            reqwest::Method::PUT,
            json!({ "name": "APP_SEUL", "value": "valeur-application" }),
        )
        .await;
    assert_eq!(status, 200);
    c.say("voici valeur-application").await;
    let human = c.expect("humain", is_message("Maître", "done")).await;
    assert_eq!(human["message"]["text"], "voici [secret APP_SEUL]");
    c.expect("réponse", is_message("Assistant", "done")).await;

    // Puis un secret du projet seul.
    e.secrets(reqwest::Method::DELETE, json!({ "name": "APP_SEUL" }))
        .await;
    let (status, _) = e
        .secrets(
            reqwest::Method::PUT,
            json!({ "project": e.project, "name": "PROJET_SEUL", "value": "valeur-projet" }),
        )
        .await;
    assert_eq!(status, 200);
    c.say("voici valeur-projet").await;
    let human = c.expect("humain", is_message("Maître", "done")).await;
    assert_eq!(human["message"]["text"], "voici [secret PROJET_SEUL]");
    let h = e.quiet().await;
    assert!(!h.to_string().contains("valeur-projet"));
    assert!(!h.to_string().contains("valeur-application"));
}

#[tokio::test]
async fn changing_the_agents_of_a_secret_leaves_the_other_secrets_alone() {
    let e = env(two_agents()).await;
    e.memory_vault();
    for (name, agent) in [("A_SECRET", "a1"), ("B_SECRET", "a2")] {
        let (status, list) = e
            .secrets(
                reqwest::Method::PUT,
                json!({ "project": e.project, "name": name, "value": format!("valeur-{name}"), "agents": [agent] }),
            )
            .await;
        assert_eq!(status, 200, "{list}");
    }
    let (status, list) = e
        .secrets(
            reqwest::Method::PUT,
            json!({ "project": e.project, "name": "A_SECRET", "agents": ["a2"] }),
        )
        .await;
    assert_eq!(status, 200, "{list}");
    assert_eq!(
        list["project"],
        json!([
            { "name": "A_SECRET", "agents": ["a2"], "hasValue": true },
            { "name": "B_SECRET", "agents": ["a2"], "hasValue": true }
        ])
    );
}

#[tokio::test]
async fn a_secret_saved_before_the_project_opens_is_masked_from_the_first_message() {
    let e = env_with(two_agents(), |store| {
        let mut s = store.settings().unwrap();
        s.secrets = vec![binome_store::coffre::SecretRef {
            name: "DEJA_LA".into(),
            agents: None,
        }];
        store.save_settings(&s).unwrap();
    })
    .await;
    let vault = e.memory_vault();
    vault
        .write("application/DEJA_LA", "valeur-deja-la")
        .unwrap();
    // Premier message, avant toute session d'agent.
    let mut c = e.join("Maître").await;
    c.say("voici valeur-deja-la").await;
    let human = c.expect("humain", is_message("Maître", "done")).await;
    assert_eq!(human["message"]["text"], "voici [secret DEJA_LA]");
}

/// Supprimé, un projet garde les valeurs de ses secrets tant qu'il est dans la
/// corbeille ; effacé pour de bon, elles partent avec lui.
#[tokio::test]
async fn secrets_leave_the_keyring_with_their_project() {
    let e = env(two_agents()).await;
    let vault = e.memory_vault();
    for project in [None, Some(&e.project)] {
        let body = json!({ "project": project, "name": "JETON", "value": VALUE });
        let (status, body) = e.secrets(reqwest::Method::PUT, body).await;
        assert_eq!(status, 200, "{body}");
    }
    let cle = format!("projet/{}/JETON", e.project);
    assert_eq!(vault.read(&cle), Ok(Some(VALUE.into())));

    e.state.store().trash_project(&e.project).unwrap();
    e.state.vider_corbeille().await;
    let jete = e.data.path().join(".corbeille").join(&e.project);
    assert!(jete.exists());
    assert_eq!(vault.read(&cle), Ok(Some(VALUE.into())), "en corbeille");

    std::fs::write(jete.join("supprime-le.txt"), "2020-01-01T00:00:00Z").unwrap();
    // Le trousseau ne répond pas : le projet attend, sa valeur n'est pas perdue de vue.
    e.state.set_vault(Arc::new(TrousseauMuet));
    e.state.vider_corbeille().await;
    assert!(jete.exists());

    e.state.set_vault(vault.clone());
    e.state.vider_corbeille().await;
    assert!(!jete.exists());
    assert_eq!(vault.read(&cle), Ok(None));
    assert_eq!(vault.read("application/JETON"), Ok(Some(VALUE.into())));
}

/// Un trousseau verrouillé.
struct TrousseauMuet;

impl Trousseau for TrousseauMuet {
    fn read(&self, _: &str) -> Result<Option<String>, String> {
        Err("verrouillé".into())
    }
    fn write(&self, _: &str, _: &str) -> Result<(), String> {
        Err("verrouillé".into())
    }
    fn remove(&self, _: &str) -> Result<(), String> {
        Err("verrouillé".into())
    }
}
