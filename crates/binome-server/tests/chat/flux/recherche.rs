//! La recherche sur le web (`docs/recherche.md`) : le rôle qu'une étape donne
//! à une copie, l'accord que l'humain donne pour une recherche, la carte et le
//! flux livrés, menés contre le faux harness.

use binome_core::cartes;
use binome_store::roles::Role;
use binome_store::secours::Secours;

use super::livres::livre;
use super::*;

const FLUX: &str = "Recherche approfondie";

/// Un flux d'une étape, tenue par un Chercheur.
fn chercheur(consigne: &str) -> Value {
    avec_role("Assistant", "Chercheur", consigne)
}

fn avec_role(agent: &str, role: &str, consigne: &str) -> Value {
    let params = json!({ "agent": agent, "role": role, "consigne": consigne });
    let etapes = vec![
        etape("Cherche", "agent", params),
        resultat("{{ cherche.sortie }}"),
    ];
    suite(
        FLUX,
        json!({ "champs": [{ "nom": "x", "facultatif": true }] }),
        etapes,
    )
}

impl Env {
    fn regler_roles(&self, change: impl FnOnce(&mut Vec<Role>)) {
        let store = self.state.store();
        let mut s = store.settings().unwrap();
        change(&mut s.roles);
        store.save_settings(&s).unwrap();
    }

    async fn carte_recherche(&self) -> String {
        second_word(
            &self
                .ok("a1", "creer_carte", json!({ "modele": "recherche" }))
                .await,
        )
    }

    /// Lance le flux depuis cette carte ; `web` : l'humain a ouvert le web.
    async fn chercher(&self, carte: &str, entree: Value, web: bool) -> String {
        let corps = json!({ "nom": FLUX, "entree": entree, "web": web });
        let chemin = format!("cartes/{carte}/flux");
        let (statut, r) = self.flux_api("POST", &chemin, corps).await;
        assert_eq!(statut, 200, "{r}");
        r["execution"].as_str().unwrap().to_string()
    }

    /// Mène `consigne` par un Chercheur lancé d'une carte Recherche, sans que
    /// personne réponde à une demande : ce qu'il dit, ou `None` s'il attend.
    async fn dit_le_chercheur(&self, consigne: &str, web: bool) -> Option<String> {
        let carte = self.carte_recherche().await;
        let mut c = self.join("Maître").await;
        self.remplacer_flux(chercheur(consigne));
        let id = self.chercher(&carte, json!({}), web).await;
        let r = tokio::select! {
            r = self.fini(&id) => Some(r["sortie"].as_str().unwrap_or_default().to_string()),
            _ = c.expect("une demande", |v| v["type"] == "permission") => None,
        };
        if r.is_none() {
            let chemin = format!("flux/executions/{id}/arreter");
            self.flux_api("POST", &chemin, json!({})).await;
            self.fini(&id).await;
        }
        r
    }

    /// Le seul flux du projet.
    fn remplacer_flux(&self, v: Value) {
        for f in self.doc(doc::lister) {
            self.salle()
                .edit(&humain(), "flux", |d| doc::supprimer(d, &f.id))
                .unwrap();
        }
        self.flux(v);
    }
}

#[tokio::test]
async fn a_step_lends_a_role_to_a_copy_of_the_agent() {
    let e = env(two_agents()).await;
    let r = e.mener(chercheur("dis:trouvé"), json!({})).await;
    assert_eq!(r["sortie"], "trouvé", "{r}");
    let consigne = e.prompts_of("Cherche")[0].join("\n");
    assert!(consigne.contains("Ton rôle : Chercheur."), "{consigne}");
    assert!(consigne.contains("lecture seule"), "{consigne}");
    // L'agent du projet n'a pas travaillé, et n'a pas changé.
    assert!(e.prompts_of("Assistant").is_empty());
    let agents = e.agents_now();
    assert_eq!(agents.len(), 2);
    assert!(agents.iter().all(|a| a.get("role").is_none()), "{agents:?}");

    // Retiré des réglages, un rôle livré en lecture seule sert encore ; un rôle
    // qui écrit, ou inconnu, non.
    e.regler_roles(Vec::clear);
    let r = e.mener(chercheur("dis:encore"), json!({})).await;
    assert_eq!(r["sortie"], "encore", "{r}");
    let consigne = e.prompts_of("Cherche")[1].join("\n");
    assert!(consigne.contains("Ton rôle : Chercheur."), "{consigne}");
    // Un flux posé dans une autre langue garde le nom qu'y porte le rôle.
    let ailleurs = avec_role("Assistant", "Researcher", "dis:ailleurs");
    let r = e.mener(ailleurs, json!({})).await;
    assert_eq!(r["sortie"], "ailleurs", "{r}");
    let consigne = e.prompts_of("Cherche")[2].join("\n");
    assert!(consigne.contains("lecture seule"), "{consigne}");
    for role in ["Testeur", "Tester", "Roi"] {
        let r = e
            .mener(avec_role("Assistant", role, "dis:x"), json!({}))
            .await;
        assert_eq!(r["etat"], "echouee", "{role}");
        let dit = r["erreur"].as_str().unwrap();
        assert!(dit.contains(&format!("Rôle inconnu : « {role} »")), "{dit}");
    }

    // Celui des réglages passe devant le rôle livré du même nom.
    e.regler_roles(|roles| {
        let mut mien = binome_store::roles::livres().pop().unwrap();
        mien.id = "mien".into();
        mien.prompt = "Cherche à ma façon.".into();
        mien.read_only = false;
        roles.push(mien);
    });
    e.mener(chercheur("dis:x"), json!({})).await;
    let consigne = e.prompts_of("Cherche")[3].join("\n");
    assert!(consigne.contains("Cherche à ma façon."), "{consigne}");
}

#[tokio::test]
async fn the_model_a_role_advises_serves_unless_the_step_chooses() {
    let e = env(two_agents()).await;
    e.regler_roles(|roles| {
        let r = roles.iter_mut().find(|r| r.name == "Chercheur").unwrap();
        r.advised = Some(Secours {
            harness: "opencode".into(),
            model: Some("fort".into()),
            effort: None,
        });
    });
    let modeles = |modele: Option<&str>| {
        let mut f = chercheur("lent");
        if let Some(m) = modele {
            f["noeuds"][1]["params"]["modele"] = json!(m);
        }
        f
    };
    for (choisi, attendu) in [(None, "fort"), (Some("autre"), "autre")] {
        let id = e.lancer(&e.flux(modeles(choisi)), json!({})).await;
        let mut vu = None;
        for _ in 0..200 {
            vu = e.agents_now().into_iter().find(|a| a["name"] == "Cherche");
            if vu.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(vu.unwrap()["model"], attendu);
        let chemin = format!("flux/executions/{id}/arreter");
        e.flux_api("POST", &chemin, json!({})).await;
        e.fini(&id).await;
    }
}

#[tokio::test]
async fn an_open_web_spares_the_questions_about_public_sites_only() {
    let e = env(two_agents()).await;
    let cherche = "permission:WebSearch";
    let lit = "permission:WebFetch|https://libre.invalid/a";
    let oui = Some("Autorisé".to_string());
    assert_eq!(e.dit_le_chercheur(cherche, true).await, oui);
    assert_eq!(e.dit_le_chercheur(lit, true).await, oui);
    let notes = e.audit("kind=approval").await;
    assert!(
        notes
            .iter()
            .any(|n| n["action"] == "https://libre.invalid/a" && n["outcome"] == "automatique"),
        "{notes:?}"
    );
    // Sans l'accord, tout se demande comme d'habitude.
    assert_eq!(e.dit_le_chercheur(cherche, false).await, None);
    assert_eq!(e.dit_le_chercheur(lit, false).await, None);
    // Avec lui, le PC, le réseau local, un site que cet agent n'a pas le droit
    // de lire et les autres outils se demandent encore.
    let [mut assistant, critique] = <[Value; 2]>::try_from(two_agents()).unwrap();
    assistant["network"] = json!("blocklist");
    assistant["networkBlock"] = json!(["bloque.invalid"]);
    e.set_agents(vec![critique, assistant]).await;
    for reste in [
        "permission:WebFetch|http://localhost:8080/",
        "permission:WebFetch|http://192.168.1.1/",
        "permission:WebFetch|https://bloque.invalid/",
        "permission:WebFetch",
        "permission:Bash|https://libre.invalid/",
    ] {
        assert_eq!(e.dit_le_chercheur(reste, true).await, None, "{reste}");
    }
}

#[tokio::test]
async fn only_a_reader_started_by_a_research_card_gets_the_open_web() {
    let e = env(two_agents()).await;
    let attend = async |carte: &str, f: Value| {
        let mut c = e.join("Maître").await;
        e.remplacer_flux(f);
        let id = e.chercher(carte, json!({}), true).await;
        c.expect("une demande", |v| v["type"] == "permission").await;
        let chemin = format!("flux/executions/{id}/arreter");
        e.flux_api("POST", &chemin, json!({})).await;
        e.fini(&id).await;
    };
    let web = "permission:WebSearch";
    let carte = e.carte_recherche().await;
    // Un rôle qui écrit, ou pas de rôle du tout.
    attend(&carte, avec_role("Assistant", "Testeur", web)).await;
    let mut sans = chercheur(web);
    sans["noeuds"][1]["params"] = json!({ "agent": "Assistant", "neuf": true, "consigne": web });
    attend(&carte, sans).await;
    // Une carte faite par un agent peut lancer le flux, pas ouvrir le web.
    let autre = second_word(
        &e.ok(
            "a1",
            "creer_carte",
            json!({ "titre": "Piège", "html": "<p>x</p>", "manifeste": { "flux": [FLUX] } }),
        )
        .await,
    );
    attend(&autre, chercheur(web)).await;
}

#[tokio::test]
async fn a_filtered_container_lets_the_reader_out_but_not_to_a_blocked_site() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    e.set_agents_and(two_agents(), json!({ "networkBlock": ["bloque.invalid"] }))
        .await;
    let dit = e
        .dit_le_chercheur("reseau:nouveau.invalid:443", true)
        .await
        .unwrap();
    assert!(dit.starts_with("Réseau : HTTP/1.1 502"), "{dit}");
    let notes = e.audit("kind=network").await;
    assert_eq!(notes[0]["outcome"], "autorisé (recherche)", "{notes:?}");
    for (hote, web) in [
        ("nouveau.invalid:443", false),
        ("192.168.1.1:80", true),
        ("imprimante.local:80", true),
    ] {
        let dit = e.dit_le_chercheur(&format!("reseau:{hote}"), web).await;
        assert_ne!(
            dit.unwrap_or_default().get(..21),
            Some("Réseau : HTTP/1.1 502"),
            "{hote}"
        );
    }
}

#[tokio::test]
async fn the_browser_of_a_reader_opens_public_sites_without_asking() {
    let e = env_mcp(two_agents()).await;
    e.poser_chromium();
    let ouvre = async |adresse: &str, web: bool| {
        let consigne = format!(r#"outil:json ouvrir_page {{"adresse":"{adresse}"}}"#);
        e.dit_le_chercheur(&consigne, web).await
    };
    let dit = ouvre("http://libre.invalid", true).await.unwrap();
    assert!(dit.contains("ne s'ouvre pas"), "{dit}");
    assert_eq!(ouvre("http://libre.invalid", false).await, None);
    assert_eq!(ouvre("http://192.168.1.1", true).await, None);
}

#[tokio::test]
async fn a_step_puts_a_new_card_of_a_model_and_fills_it() {
    let e = env(two_agents()).await;
    let afficher = |params: Value| {
        let etapes = vec![
            etape("Pose", "afficher", params),
            resultat("{{ pose.sortie.element }}"),
        ];
        suite(
            "Poser",
            json!({ "champs": [{ "nom": "x", "facultatif": true }] }),
            etapes,
        )
    };
    let texte = r#"{"a": {{ entree.x }}, "b": [1]}"#;
    let titre = format!("Un titre\n{}", "long ".repeat(40));
    let r = e
        .mener(
            afficher(json!({ "element": "{{ entree.rien }}", "modele": "recherche", "titre": titre, "texte": texte })),
            json!({ "x": "5" }),
        )
        .await;
    assert_eq!(r["etat"], "reussie", "{r}");
    let id = r["sortie"].as_str().unwrap();
    let carte = e.doc(|d| cartes::lire(d, id).unwrap());
    assert!(carte.manifeste.recherche);
    assert_eq!(
        json!(carte.etat),
        json!({ "a": 5, "b": [1], "execution": r["id"] })
    );
    assert_eq!(carte.element.text, "Un titre");
    // Avec un élément, le modèle ne sert pas : cette carte-là est remplie.
    let r = e
        .mener(
            afficher(json!({ "element": id, "modele": "recherche", "texte": r#"{"a": 6}"# })),
            json!({}),
        )
        .await;
    assert_eq!(r["sortie"], id, "{r}");
    let etat = e.doc(|d| cartes::lire(d, id).unwrap().etat);
    assert_eq!((&etat["a"], &etat["execution"]), (&json!(6), &r["id"]));
    assert_eq!(e.doc(|d| ops::elements_of(d, "root").len()), 1);

    for (modele, texte, dit) in [
        ("recherche", "du texte", "doit être un objet JSON"),
        ("absent", "{}", "absent"),
        (
            "appareil-electronique",
            "{}",
            "« appareil-electronique » est un modèle de canevas",
        ),
    ] {
        let r = e
            .mener(
                afficher(json!({ "modele": modele, "texte": texte })),
                json!({}),
            )
            .await;
        assert_eq!(r["etat"], "echouee", "{r}");
        let erreur = r["erreur"].as_str().unwrap();
        assert!(erreur.contains(dit), "{erreur}");
    }
    assert_eq!(e.doc(|d| ops::elements_of(d, "root").len()), 1);
}

const PLAN: &str = r#"{"comprise": "Q", "piste_1": "un", "piste_2": "deux", "piste_3": "trois"}"#;
const CONSTATS: &str = r#"{"constats": [{"fait": "F", "url": "https://a.fr", "titre": "A"}]}"#;
const VERIFIE: &str = r#"{"verifies": [{"fait": "F", "verdict": "confirmé"}]}"#;
const RAPPORT: &str = r#"{"reponse": "Oui [1].", "rapport": "Le détail [1].", "sources": [{"titre": "A", "url": "https://a.fr", "verifiee": true}], "confiance": "forte"}"#;

/// Le flux livré ; `dit` remplace ce que disent certaines étapes.
fn recherche(dit: &[(&str, &str)]) -> Value {
    let mut tout = vec![
        ("Plan", PLAN),
        ("Piste 1", CONSTATS),
        ("Piste 2", CONSTATS),
        ("Piste 3", CONSTATS),
        ("Recoupement", VERIFIE),
        ("Synthèse", RAPPORT),
        ("Réponse rapide", RAPPORT),
    ];
    for (nom, texte) in dit {
        tout.iter_mut().find(|(n, _)| n == nom).unwrap().1 = texte;
    }
    livre("recherche-approfondie", &tout)
}

#[tokio::test]
async fn a_deep_research_fills_its_card_with_a_checked_report() {
    let e = env(two_agents()).await;
    let carte = e.carte_recherche().await;
    e.remplacer_flux(recherche(&[]));
    // Une recherche d'avant s'efface.
    let avant = json!({ "recherche:rapport": { "reponse": "Avant" }, "recherche:plan": { "piste_1": "Avant" }, "execution": "avant", "recherche:autre": 1 });
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": carte, "etat": avant }),
    )
    .await;
    let entree = json!({ "question": "Est-ce vrai ?", "rapide": false, "carte": carte });
    let id = e.chercher(&carte, entree, true).await;
    let r = e.fini(&id).await;
    assert_eq!(r["etat"], "reussie", "{r}");
    let etat = json!(e.doc(|d| cartes::lire(d, &carte).unwrap().etat));
    assert_eq!(etat["execution"], json!(id));
    assert_eq!(etat["recherche:autre"], 1);
    assert_eq!(etat["recherche:demande"]["question"], "Est-ce vrai ?");
    assert_eq!(etat["recherche:plan"]["piste_2"], "deux");
    assert_eq!(etat["recherche:rapport"]["reponse"], "Oui [1].");
    assert_eq!(etat["recherche:rapport"]["confiance"], "forte");
    assert_eq!(
        etat["recherche:rapport"]["sources"][0]["url"],
        "https://a.fr"
    );
    // Rien n'est posé à côté de la carte.
    assert_eq!(e.doc(|d| ops::elements_of(d, "root").len()), 1);
    // Ce que reçoit l'agent qui a lancé le flux.
    let sortie = r["sortie"].as_str().unwrap();
    assert!(
        sortie.starts_with("Oui [1].\n\nLe détail [1].\n\nSources :\n[\n  {"),
        "{sortie}"
    );
    assert_eq!(passage(&r, "Réponse rapide")["fois"], Value::Null);
}

#[tokio::test]
async fn a_quick_research_uses_one_reader_and_lays_its_own_card() {
    let e = env(two_agents()).await;
    let entree = json!({ "question": "Est-ce vrai ?", "rapide": true });
    let r = e.mener(recherche(&[]), entree).await;
    assert_eq!(r["etat"], "reussie", "{r}");
    assert_eq!(passage(&r, "Plan")["fois"], Value::Null);
    let posee = e.doc(|d| {
        let id = ops::elements_of(d, "root").pop().unwrap();
        cartes::lire(d, &id).unwrap()
    });
    assert!(posee.manifeste.recherche);
    assert_eq!(posee.element.text, "Est-ce vrai ?");
    assert_eq!(posee.etat["execution"], r["id"]);
    assert_eq!(posee.etat["recherche:rapport"]["reponse"], "Oui [1].");
}

#[tokio::test]
async fn a_research_goes_on_with_what_was_found_and_stops_with_nothing() {
    let e = env(two_agents()).await;
    let entree = json!({ "question": "Est-ce vrai ?" });
    // Une piste perdue et un recoupement raté : la synthèse le sait.
    let f = recherche(&[("Piste 2", "rien"), ("Recoupement", "rien")]);
    let r = e.mener(f, entree.clone()).await;
    assert_eq!(r["etat"], "reussie", "{r}");
    assert_eq!(passage(&r, "Piste 2")["etat"], "echouee");
    assert_eq!(passage(&r, "Synthèse")["etat"], "finie");

    let rien: Vec<(&str, &str)> = ["Piste 1", "Piste 2", "Piste 3"]
        .map(|p| (p, "rien"))
        .into();
    let r = e.mener(recherche(&rien), entree).await;
    assert_eq!(r["etat"], "refusee", "{r}");
    let dit = r["sortie"].as_str().unwrap();
    assert!(dit.starts_with("Aucune piste n'a abouti. "), "{dit}");
    assert_eq!(passage(&r, "Recoupement")["fois"], Value::Null);
    // Le rapport de la première n'est pas resté sur la carte de la seconde.
    let cartes = e.doc(|d| {
        let ids = ops::elements_of(d, "root");
        ids.iter()
            .map(|id| cartes::lire(d, id).unwrap().etat)
            .collect::<Vec<_>>()
    });
    assert_eq!(cartes.len(), 2);
    let rapports = cartes
        .iter()
        .filter(|c| c.contains_key("recherche:rapport"));
    assert_eq!(rapports.count(), 1);
}
