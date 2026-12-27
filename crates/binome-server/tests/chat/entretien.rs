//! L'entretien de Binome (`docs/entretien.md`), par l'API : la place qu'il
//! prend, ce qui se nettoie et ce qui reste.

use binome_store::coffre::Trousseau as _;
use reqwest::Method;

use super::*;

impl Env {
    async fn poste_disque(&self, cle: &str) -> Value {
        let (statut, v) = self.appel_api(Method::GET, "/api/place", json!({})).await;
        assert_eq!(statut, 200, "{v}");
        let postes = v["postes"].as_array().unwrap();
        postes.iter().find(|p| p["cle"] == cle).unwrap().clone()
    }

    async fn lignes(&self, cle: &str) -> Vec<Value> {
        self.poste_disque(cle).await["lignes"]
            .as_array()
            .unwrap()
            .clone()
    }

    async fn nettoyer(&self, cle: &str) -> (u16, Value) {
        let corps = json!({ "cle": cle });
        self.appel_api(Method::POST, "/api/place/nettoyer", corps)
            .await
    }

    fn conteneurs(&self, reste: &str) -> PathBuf {
        self.data.path().join(".conteneurs").join(reste)
    }

    /// Un fichier de `octets` octets, avec ses dossiers.
    fn poser(&self, chemin: &Path, octets: usize) {
        std::fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        std::fs::write(chemin, vec![7u8; octets]).unwrap();
    }
}

#[tokio::test]
async fn the_disk_says_what_binome_takes() {
    let e = env(two_agents()).await;
    let (statut, v) = e.appel_api(Method::GET, "/api/place", json!({})).await;
    assert_eq!(statut, 200);
    let cles: Vec<_> = v["postes"].as_array().unwrap().iter().collect();
    let cles: Vec<_> = cles.iter().map(|p| p["cle"].as_str().unwrap()).collect();
    assert_eq!(
        cles,
        [
            "images",
            "modeles",
            "compilations",
            "corbeille",
            "sauvegardes",
            "versions"
        ]
    );
    let (libre, taille) = (v["libre"].as_u64().unwrap(), v["taille"].as_u64().unwrap());
    assert!(0 < libre && libre < taille);
    // Une clé inconnue, une ligne disparue : rien ne bouge.
    assert_eq!(e.nettoyer("projets:tout").await.0, 404);
    let (statut, v) = e.nettoyer("corbeille:rien").await;
    assert_eq!(statut, 409);
    assert!(v.to_string().contains("n'est plus là"), "{v}");
}

#[tokio::test]
async fn only_the_images_of_binome_are_listed_and_a_used_one_stays() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let (libre, prise) = (
        "localhost/binome-codex:0123456789ab",
        "localhost/binome-opencode:ba9876543210",
    );
    std::fs::write(
        e.bin.path().join("images"),
        format!("{libre} 1200\n{prise} 800\ndocker.io/library/node:22 5000\nlocalhost/binome-perso:latest 9\n"),
    )
    .unwrap();
    std::fs::write(e.bin.path().join("images-prises"), format!("{prise}\n")).unwrap();
    let p = e.poste_disque("images").await;
    assert_eq!(p["octets"], 2000);
    let l = p["lignes"].as_array().unwrap();
    assert_eq!(l.len(), 2, "{l:?}");
    assert_eq!(l[0]["cle"], format!("images:podman:{libre}"));
    assert!(l[0].get("sert").is_none() && l[1]["sert"].is_string());
    assert_eq!(e.nettoyer(&format!("images:podman:{prise}")).await.0, 409);
    let autre = "images:podman:docker.io/library/node:22";
    assert_eq!(e.nettoyer(autre).await.0, 409, "elle n'est pas à Binome");
    let fait = e.nettoyer(&format!("images:podman:{libre}")).await;
    assert_eq!(fait, (200, json!({ "rendus": 1200 })));
    let restent = std::fs::read_to_string(e.bin.path().join("images")).unwrap();
    assert!(!restent.contains(libre) && restent.contains(prise) && restent.contains("node:22"));
}

#[tokio::test]
async fn a_project_at_work_keeps_its_caches() {
    let e = env(two_agents()).await;
    let home = e.conteneurs(&format!("rust/{}/home", e.project));
    let module = e.conteneurs(&format!("rust/{}/modules/m.wasm", e.project));
    let cache = e.conteneurs(&format!("caches/{}", e.project));
    e.poser(&home.join("crate"), 3000);
    e.poser(&module, 10);
    e.poser(&cache.join("npm/x"), 2000);
    e.poser(&e.conteneurs("rust/disparu/modules/m.wasm"), 10);
    let mut c = e.join("Maître").await;
    c.say("sois lent").await;
    c.expect("au travail", |v| v["type"] == "chunk").await;
    let cle = format!("compilations:rust:{}", e.project);
    let (statut, v) = e.nettoyer(&cle).await;
    assert_eq!(statut, 409);
    assert!(v.to_string().contains("travaille"), "{v}");
    assert!(home.exists());

    c.send(json!({ "type": "stop" })).await;
    c.expect("au repos", is_state("a1", "idle")).await;
    let l = e.lignes("compilations").await;
    let noms: Vec<_> = l.iter().map(|l| (&l["nom"], &l["detail"])).collect();
    assert_eq!(noms.len(), 3, "{l:?}");
    assert!(noms.contains(&(&json!("Projet supprimé"), &json!("Rust"))));
    assert!(noms.contains(&(&json!("Projet test"), &json!("recettes"))));
    assert_eq!(e.nettoyer(&cle).await.0, 200);
    assert!(!home.exists() && module.exists(), "les modules restent");
    let caches = format!("compilations:recettes:{}", e.project);
    assert_eq!(e.nettoyer(&caches).await.0, 200);
    assert!(!cache.exists());
    assert_eq!(e.nettoyer("compilations:rust:disparu").await.0, 200);
    assert!(!e.conteneurs("rust/disparu").exists());
    assert!(e.lignes("compilations").await.is_empty());
}

#[tokio::test]
async fn a_project_of_the_trash_goes_with_its_secrets() {
    let e = env(two_agents()).await;
    let vault = e.memory_vault();
    let corps = json!({ "project": e.project, "name": "JETON", "value": "valeur-secrete" });
    assert_eq!(e.secrets(Method::PUT, corps).await.0, 200);
    let cle = format!("projet/{}/JETON", e.project);
    assert!(vault.read(&cle).unwrap().is_some());
    e.state.store().trash_project(&e.project).unwrap();
    let l = e.lignes("corbeille").await;
    assert_eq!(l.len(), 1);
    assert_eq!(l[0]["nom"], "Projet test");
    assert!(l[0]["octets"].as_u64().unwrap() > 0);
    assert_eq!(e.nettoyer(l[0]["cle"].as_str().unwrap()).await.0, 200);
    assert!(e.lignes("corbeille").await.is_empty());
    assert_eq!(vault.read(&cle), Ok(None));
}

#[tokio::test]
async fn versions_are_forgotten_and_the_files_stay() {
    let e = env(two_agents()).await;
    assert!(
        e.lignes("versions").await.is_empty(),
        "regarder ne crée rien"
    );
    e.ecrire_fichier("a.txt", "un\n");
    let mut c = e.join("Maître").await;
    c.say("code:ecrit a.txt deux\\n").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    assert_eq!(e.versions().await.len(), 1);
    let l = e.lignes("versions").await;
    assert_eq!(l[0]["detail"], "1 version");
    let cle = format!("versions:{}", e.project);
    // Le second agent peut encore finir : on attend son repos.
    let mut fait = e.nettoyer(&cle).await;
    for _ in 0..100 {
        if fait.0 == 200 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        fait = e.nettoyer(&cle).await;
    }
    assert_eq!(fait.0, 200, "{fait:?}");
    assert!(e.versions().await.is_empty());
    assert_eq!(e.lu("a.txt").unwrap(), "deux\n");
    assert_eq!(e.nettoyer(&cle).await.0, 409, "plus rien à retirer");
}
