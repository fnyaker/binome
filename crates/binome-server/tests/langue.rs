//! La langue de Binome, par la page et les réglages (voir `docs/langues.md`).
//! Un seul test : la langue vaut pour tout le processus.

use binome_server::AppState;
use binome_store::{Settings, Store};
use reqwest::Client;
use serde_json::{Value, json};
use tokio::net::TcpListener;

const TOKEN: &str = "test-token";

#[tokio::test]
async fn le_premier_navigateur_choisit_la_langue_et_les_reglages_la_changent() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("projets")).unwrap();
    let state = AppState::new(store, TOKEN);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(binome_server::serve(listener, state.clone()));
    let langue = || binome_langue::langue().code;
    let reglee = || state.store().settings().unwrap().language;
    let page = async |demandee: Option<&str>| {
        let mut r = Client::new().get(&base);
        if let Some(l) = demandee {
            r = r.header("accept-language", l);
        }
        r.send().await.unwrap().text().await.unwrap()
    };
    let regler = async |reglages: &Value| {
        let r = Client::new().put(format!("{base}/api/settings"));
        let r = r
            .header("x-binome-token", TOKEN)
            .json(reglages)
            .send()
            .await;
        let r = r.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    };

    // Au lancement, l'anglais, sauf si le système ou les réglages en disent une
    // autre.
    for (systeme, attendue) in [
        (Some("fr_FR.UTF-8"), "fr"),
        (Some("de_DE.UTF-8"), "en"),
        (Some("fr"), "fr"),
        (Some("C.UTF-8"), "en"),
        (Some("fr@euro"), "fr"),
        (None, "en"),
    ] {
        binome_server::langue_de_depart(&Settings::default(), systeme);
        assert_eq!(langue(), attendue, "{systeme:?}");
    }

    // Un visiteur sans langue connue ne fixe rien.
    page(None).await;
    page(Some("de")).await;
    assert_eq!((langue(), reglee()), ("en", None));

    // Le premier qui en demande une la fixe ; le suivant ne la change pas.
    let recue = page(Some("fr-FR,fr;q=0.9,en;q=0.8")).await;
    assert_eq!((langue(), reglee()), ("fr", Some("fr".into())));
    // La page n'est là que si l'interface est construite.
    assert!(!recue.contains("id=\"app\"") || recue.contains("<html lang=\"fr\""));
    let recue = page(Some("en")).await;
    assert_eq!((langue(), reglee()), ("fr", Some("fr".into())));
    assert!(!recue.contains("id=\"app\"") || recue.contains("<html lang=\"fr\""));

    // Les réglages la changent ; une langue inconnue se refuse, et une page qui
    // ne connaît pas ce réglage ne l'efface pas.
    let mut reglages = json!(state.store().settings().unwrap());
    reglages["language"] = "tlh".into();
    let (statut, texte) = regler(&reglages).await;
    assert_eq!(statut, 400);
    assert!(texte.contains("tlh"), "{texte}");
    assert_eq!(langue(), "fr");
    reglages["language"] = "en".into();
    assert_eq!(regler(&reglages).await.0, 200);
    assert_eq!((langue(), reglee()), ("en", Some("en".into())));
    let recue = page(Some("fr")).await;
    assert!(!recue.contains("id=\"app\"") || recue.contains("<html lang=\"en\""));
    reglages.as_object_mut().unwrap().remove("language");
    assert_eq!(regler(&reglages).await.0, 200);
    assert_eq!((langue(), reglee()), ("en", Some("en".into())));

    // Le prochain lancement la reprend.
    binome_langue::choisir("fr");
    binome_server::langue_de_depart(&state.store().settings().unwrap(), Some("fr_FR.UTF-8"));
    assert_eq!(langue(), "en");
}
