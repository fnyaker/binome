//! Les modèles de projet à cocher (chantier 21, `docs/modeles-de-projet.md`) :
//! les routes de l'interface, les outils `lister_options` et
//! `appliquer_option`, leur approbation et leur réglage. Toujours le faux
//! harness de `chat.rs`.

use binome_core::loro::{Frontiers, ID, LoroDoc};
use binome_core::modeles::{Genre, Plan};
use binome_core::places::elements_in_reading_order;
use binome_core::schema::ROOT_CANVAS;
use binome_core::{cartes as c, ops, projets as p};
use reqwest::Method;

use super::*;

impl Env {
    async fn api(&self, methode: Method, route: &str, corps: Value) -> (u16, Value) {
        let r = http()
            .request(methode, format!("http://{}/api{route}", self.host))
            .header("x-binome-token", TOKEN)
            .json(&corps)
            .send()
            .await
            .unwrap();
        let statut = r.status().as_u16();
        let texte = r.text().await.unwrap();
        (
            statut,
            serde_json::from_str(&texte).unwrap_or(Value::String(texte)),
        )
    }

    async fn du_projet(&self, methode: Method, route: &str, corps: Value) -> (u16, Value) {
        let route = format!("/projects/{}/{route}", self.project);
        self.api(methode, &route, corps).await
    }

    async fn ajouter(&self, modele: &str, options: &[&str], encore: bool) -> (u16, Value) {
        let corps = json!({ "modele": modele, "options": options, "encore": encore });
        self.du_projet(Method::POST, "options", corps).await
    }

    async fn recu(&self) -> Value {
        self.du_projet(Method::GET, "modele-de-projet", json!({}))
            .await
            .1
    }

    /// Crée un projet, qui devient celui des appels suivants.
    async fn nouveau(&mut self, corps: Value) -> Value {
        let (statut, info) = self.api(Method::POST, "/projects", corps).await;
        assert_eq!(statut, 201, "{info}");
        self.project = info["id"].as_str().unwrap().into();
        info
    }

    fn reglages(&self, f: impl FnOnce(&mut Settings)) {
        let mut s = self.state.store().settings().unwrap();
        f(&mut s);
        self.state.store().save_settings(&s).unwrap();
    }

    fn projets(&self) -> usize {
        self.state.store().list_projects().unwrap().len()
    }

    /// Les titres du canevas principal, dans l'ordre de lecture.
    fn titres(&self, canevas: &str) -> Vec<String> {
        self.doc(|d| {
            let l = elements_in_reading_order(d, canevas);
            l.into_iter().map(|e| e.text).collect()
        })
    }

    fn canevas(&self, nom: &str) -> String {
        self.doc(|d| canevas_nomme(d, nom))
    }

    fn fiches(&self) -> Vec<binome_flux::doc::Fiche> {
        self.doc(binome_flux::doc::lister)
    }
}

fn canevas_nomme(d: &LoroDoc, nom: &str) -> String {
    let tous = ops::canvases(d);
    tous.into_iter().find(|(_, n, _)| n == nom).unwrap().0
}

fn noms(agents: &Value) -> Vec<&str> {
    let agents = agents.as_array().unwrap();
    agents.iter().map(|a| a["name"].as_str().unwrap()).collect()
}

fn version(v: &Value) -> Frontiers {
    let ids = v.as_array().unwrap().iter().map(|i| {
        ID::new(
            i["peer"].as_str().unwrap().parse().unwrap(),
            i["counter"].as_i64().unwrap() as i32,
        )
    });
    Frontiers::from_iter(ids)
}

/// Le document une fois cette écriture annulée, comme le fait l'interface.
fn annule(doc: &LoroDoc, ecriture: &Value) -> LoroDoc {
    let doc = doc.fork();
    let diff = doc
        .diff(&version(&ecriture["apres"]), &version(&ecriture["avant"]))
        .unwrap();
    doc.apply_diff(diff).unwrap();
    doc.commit();
    doc
}

/// Les éléments et canevas du document, et ce qu'il a reçu.
fn etat(d: &LoroDoc) -> (Vec<String>, usize, usize, Option<p::Recu>) {
    let mut ids = ops::elements_of(d, ROOT_CANVAS);
    ids.sort();
    let flux = binome_flux::doc::lister(d).len();
    (ids, ops::canvases(d).len(), flux, p::recu(d))
}

// --- Les routes ---------------------------------------------------------------

#[tokio::test]
async fn the_models_are_listed_and_previewed() {
    let e = env(two_agents()).await;
    let (statut, liste) = e.api(Method::GET, "/modeles-de-projet", json!({})).await;
    assert_eq!(statut, 200);
    let ids: Vec<_> = liste.as_array().unwrap().iter().map(|m| &m["id"]).collect();
    assert_eq!(ids, ["logiciel", "hardware", "jeu-video", "apprentissage"]);
    let logiciel = &liste[0];
    let mut cles: Vec<_> = logiciel.as_object().unwrap().keys().collect();
    cles.sort();
    assert_eq!(
        cles,
        ["description", "id", "livre", "nom", "options", "version"]
    );
    assert_eq!(logiciel["livre"], true);
    let option = |id: &str| {
        let l = logiciel["options"].as_array().unwrap();
        l.iter().find(|o| o["id"] == id).unwrap().clone()
    };
    assert_eq!(option("code")["coche"], true);
    assert_eq!(option("relecteur")["agents"], json!(["Relecteur"]));
    assert_eq!(
        option("qualite")["flux"],
        json!(["Tester puis corriger", "Relire avant push"])
    );
    let comprendre = &liste[3]["options"][1];
    assert_eq!(
        (
            &comprendre["options"][0]["reglages"],
            &comprendre["reglages"]
        ),
        (&json!(["Explications des agents : pas à pas"]), &json!([]))
    );
    let rf = &liste[1]["options"][0]["options"][1];
    assert_eq!((&rf["id"], &rf["coche"]), (&json!("rf"), &json!(false)));

    let apercu = async |modele: &str, options: Value| {
        let corps = json!({ "modele": modele, "options": options });
        e.api(Method::POST, "/modeles-de-projet/apercu", corps)
            .await
    };
    let (statut, plan) = apercu("hardware", json!(["electronique", "electronique/rf"])).await;
    assert_eq!(statut, 200);
    let attendu = p::livres()[1]
        .apercu(&["electronique".into(), "electronique/rf".into()])
        .unwrap();
    assert_eq!(plan, json!(attendu));
    assert_eq!(plan["boites"].as_array().unwrap().len(), 4);
    assert_eq!(
        apercu("absent", json!([])).await,
        (404, json!("introuvable : modèle de projet « absent »"))
    );
    assert_eq!(
        apercu("hardware", json!(["electronique/rf"])).await,
        (
            400,
            json!("« Simulation RF » demande l'option « Électronique » (electronique).")
        )
    );
}

/// Vérifie que le canevas a chaque boîte du plan, à sa place.
fn comme_le_plan(d: &LoroDoc, canevas: &str, plan: &Plan) {
    let la = elements_in_reading_order(d, canevas);
    assert_eq!(la.len(), plan.boites.len());
    for b in &plan.boites {
        let e = la.iter().find(|e| (e.x, e.y) == (b.x, b.y)).unwrap();
        assert_eq!((e.w, e.h, &e.text), (b.w, b.h, &b.titre));
        assert_eq!(e.target.is_some(), b.genre == Genre::Canevas);
        if let (Some(cible), Some(p)) = (&e.target, &b.plan) {
            comme_le_plan(d, cible, p);
        }
    }
}

#[tokio::test]
async fn a_project_is_created_from_a_model_as_previewed() {
    let mut e = env(two_agents()).await;
    // Vierge : comme avant.
    let vierge = e.nouveau(json!({ "name": "Vierge" })).await;
    assert_eq!(vierge["agents"], json!([]));
    assert_eq!(e.titres(ROOT_CANVAS), Vec::<String>::new());
    assert_eq!(e.recu().await, Value::Null);

    e.reglages(|s| {
        s.default_harness = Some("opencode".into());
        s.agent_guidance = "Sois bref.".into();
    });
    let m = &p::livres()[0];
    let info = e
        .nouveau(json!({ "name": "Appli", "modele": "logiciel" }))
        .await;
    assert_eq!(info["name"], "Appli");
    assert_eq!(noms(&info["agents"]), ["Assistant"]);
    let precochees = m.precochees();
    assert_eq!(
        e.recu().await,
        json!({ "id": "logiciel", "nom": m.nom, "version": 1, "options": precochees })
    );
    e.doc(|d| comme_le_plan(d, ROOT_CANVAS, &m.apercu(&precochees).unwrap()));
    assert!(e.fiches().is_empty());

    // Des options à soi : un agent et des flux.
    let corps = json!({ "name": "R", "modele": "logiciel", "options": ["relecteur", "qualite"] });
    let info = e.nouveau(corps).await;
    // Avant même que quelqu'un ouvre le projet, ses flux peuvent partir seuls.
    assert!(e.state.store().a_des_flux(&e.project));
    assert_eq!(noms(&info["agents"]), ["Assistant", "Relecteur"]);
    assert_eq!(e.recu().await["options"], json!(["qualite", "relecteur"]));
    let relecteur = &info["agents"][1];
    assert_eq!(relecteur["harness"], "opencode");
    let consigne = relecteur["agentGuidance"].as_str().unwrap();
    assert!(consigne.starts_with("Tu es le relecteur."), "{consigne}");
    // Celle de l'application n'y est pas recopiée : elle s'y ajoute.
    assert!(!consigne.contains("Sois bref."), "{consigne}");
    let reglages = e.state.store().settings().unwrap();
    let projet = e.state.store().project(&e.project).unwrap();
    let suivie = reglages.effective(&projet.overrides, Some(&projet.agents[1].overrides));
    let suivie = suivie.agent_guidance;
    assert!(
        suivie.contains("Sois bref.") && suivie.ends_with(consigne),
        "{suivie}"
    );
    // Il n'a rien d'autre : ses réglages sont ceux du projet.
    let mut cles: Vec<_> = relecteur.as_object().unwrap().keys().collect();
    cles.sort();
    assert_eq!(
        cles,
        ["agentGuidance", "effort", "harness", "id", "model", "name"]
    );
    let flux = e.fiches();
    let mut les_noms: Vec<_> = flux.iter().map(|f| f.flux.nom.as_str()).collect();
    les_noms.sort();
    assert_eq!(les_noms, ["Relire avant push", "Tester puis corriger"]);
    for f in &flux {
        assert!(!f.a_valider, "l'humain l'a choisi");
        let sans_agent =
            f.flux.noeuds.iter().filter(|n| {
                n.sorte == binome_flux::Sorte::Agent && n.texte("agent") != "Assistant"
            });
        assert_eq!(sans_agent.count(), 0);
    }
}

#[tokio::test]
async fn an_option_turns_on_its_settings_without_changing_the_chosen_ones() {
    let mut e = env(two_agents()).await;
    let de = |e: &Env| {
        let p = e.state.store().project(&e.project).unwrap();
        json!([
            p.overrides.explain_level,
            p.overrides.try_first,
            p.overrides.confidence_badge
        ])
    };
    let (statut, r) = e.ajouter("logiciel", &["qualite"], false).await;
    assert_eq!((statut, &r["reglages"]), (200, &json!([])), "{r}");
    assert_eq!(de(&e), json!([null, null, null]));

    // Le projet a déjà choisi son niveau : il le garde.
    e.put_project(json!({ "agents": two_agents(), "explainLevel": "short" }))
        .await;
    let options = [
        "comprendre",
        "comprendre/explications",
        "comprendre/essaie",
        "comprendre/confiance",
    ];
    let (statut, r) = e.ajouter("apprentissage", &options, false).await;
    assert_eq!(statut, 200, "{r}");
    assert_eq!(
        r["reglages"],
        json!(["Essaie d'abord : allumé", "Badge de confiance : allumé"])
    );
    assert_eq!(de(&e), json!(["short", true, true]));

    let info = e
        .nouveau(json!({ "name": "Cours", "modele": "apprentissage" }))
        .await;
    assert_eq!(info["explainLevel"], "beginner", "{info}");
    assert_eq!(de(&e), json!(["beginner", true, null]));
    assert_eq!(
        e.titres(&e.canevas("Comprendre"))[1..],
        ["Prédictions", "Quiz et révisions"]
    );
}

#[tokio::test]
async fn an_agent_reads_which_settings_an_option_turns_on() {
    let e = env(two_agents()).await;
    let texte = e.ok("a1", "lister_options", json!({})).await;
    let ligne = texte
        .lines()
        .find(|l| l.starts_with("- comprendre/essaie : "))
        .unwrap();
    assert!(
        ligne.contains(" Réglages : Essaie d'abord : allumé."),
        "{ligne}"
    );
    let ligne = texte
        .lines()
        .find(|l| l.starts_with("- comprendre : "))
        .unwrap();
    assert!(!ligne.contains("Réglages"), "{ligne}");

    e.ajouter("apprentissage", &["comprendre"], false).await;
    let mut c = e.join("Maître").await;
    let args = json!({ "modele": "apprentissage", "option": "comprendre/essaie" });
    let (r, ()) = tokio::join!(e.ok("a1", "appliquer_option", args), async {
        let p = c.expect("demande", est_demande).await;
        let detail = p["detail"].as_str().unwrap();
        assert!(
            detail.contains(
                "- réglage « Essaie d'abord : allumé », si le projet n'en a pas choisi un autre\n"
            ),
            "{detail}"
        );
        c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
            .await;
    });
    assert!(r.contains(" Réglages : Essaie d'abord : allumé."), "{r}");
}

#[tokio::test]
async fn a_refused_creation_leaves_no_project() {
    let e = env(two_agents()).await;
    let avant = e.projets();
    for (corps, statut, texte) in [
        (
            json!({ "name": "X", "modele": "absent" }),
            404,
            "introuvable : modèle de projet « absent »",
        ),
        (
            json!({ "name": "X", "modele": "../logiciel" }),
            404,
            "introuvable : modèle de projet « ../logiciel »",
        ),
        (
            json!({ "name": "X", "modele": "hardware", "options": ["firmware", "x"] }),
            400,
            "Option inconnue : « x ».",
        ),
        (
            json!({ "name": "X", "options": ["code"] }),
            400,
            "Choisis le modèle dont viennent les options.",
        ),
    ] {
        let (s, r) = e.api(Method::POST, "/projects", corps).await;
        assert_eq!(s, statut);
        assert!(r.as_str().unwrap().starts_with(texte), "{r}");
    }
    assert_eq!(e.projets(), avant);
    let vide = json!({ "name": "X", "options": [] });
    assert_eq!(e.api(Method::POST, "/projects", vide).await.0, 201);
}

#[tokio::test]
async fn options_are_added_once_and_undone_in_one_step() {
    let e = env(two_agents()).await;
    // Le projet a déjà une note : l'ajout se fait à côté.
    e.ok(
        "a1",
        "ajouter_note",
        json!({ "texte": "À moi", "x": 0, "y": 0 }),
    )
    .await;
    let avant = e.doc(etat);
    let (statut, r) = e
        .ajouter("logiciel", &["architecture", "qualite", "relecteur"], false)
        .await;
    assert_eq!(statut, 200, "{r}");
    assert_eq!(r["agents"], json!(["Relecteur"]));
    assert_eq!(
        r["flux"],
        json!(["Tester puis corriger", "Relire avant push"])
    );
    assert_eq!(r["elements"].as_array().unwrap().len(), 2);
    assert_eq!(e.titres(ROOT_CANVAS)[0], "À moi");
    assert_eq!(e.doc(ops::canvases).len(), 3);
    assert_eq!(
        noms(&json!(e.agents_now())),
        ["Assistant", "Critique", "Relecteur"]
    );
    assert_eq!(e.agents_now()[2]["harness"], "opencode", "celui du premier");
    assert_eq!(e.doc(|d| etat(&annule(d, &r))), avant);

    // Une option déjà posée ne se repose pas, sauf si on le demande.
    assert_eq!(
        e.ajouter("logiciel", &["architecture"], false).await,
        (409, json!("Le projet a déjà : architecture."))
    );
    let carte = e.doc(|d| {
        let l = elements_in_reading_order(d, &canevas_nomme(d, "Architecture"));
        l.into_iter().find(|x| x.text == "Décisions").unwrap()
    });
    e.ok("a1", "ajouter_note", json!({ "texte": "En plus" }))
        .await;
    super::securite::auto_delete(&e);
    e.ok("a1", "supprimer_element", json!({ "id": carte.id }))
        .await;
    let (statut, r) = e
        .ajouter("logiciel", &["architecture", "qualite", "relecteur"], true)
        .await;
    assert_eq!(statut, 200);
    assert_eq!(r["elements"].as_array().unwrap().len(), 1);
    assert_eq!((&r["agents"], &r["flux"]), (&json!([]), &json!([])));
    assert!(
        e.titres(&e.canevas("Architecture"))
            .contains(&"Décisions".into())
    );

    // Celles qui manquent se posent, même demandées avec d'autres ; une
    // sous-option trouve son option déjà là.
    assert_eq!(
        e.ajouter("logiciel", &["qualite", "code"], false).await.0,
        200
    );
    assert_eq!(e.ajouter("hardware", &["electronique"], false).await.0, 200);
    let (statut, r) = e.ajouter("hardware", &["electronique/rf"], false).await;
    assert_eq!((statut, r["elements"].as_array().unwrap().len()), (200, 1));
    let recu = e.recu().await;
    assert_eq!(recu["id"], "logiciel");
    assert_eq!(
        recu["options"],
        json!(["architecture", "qualite", "relecteur", "code"])
    );
    assert_eq!(
        recu["autres"],
        json!({ "hardware": ["electronique", "electronique/rf"] })
    );

    for (modele, options, statut, texte) in [
        (
            "absent",
            vec!["code"],
            404,
            "introuvable : modèle de projet « absent »",
        ),
        ("logiciel", vec![], 400, "Choisis au moins une option."),
        ("logiciel", vec!["x"], 400, "Option inconnue : « x »."),
        ("hardware", vec!["mecanique/fluides"], 400, "« "),
    ] {
        let (s, r) = e.ajouter(modele, &options, false).await;
        assert_eq!(s, statut, "{r}");
        assert!(r.as_str().unwrap().starts_with(texte), "{r}");
    }
    let absent = e
        .api(
            Method::POST,
            "/projects/absent/options",
            json!({ "modele": "logiciel", "options": ["code"] }),
        )
        .await;
    assert_eq!(absent.0, 404);
}

#[tokio::test]
async fn an_agent_name_already_taken_is_not_doubled() {
    let e = env(vec![agent("a1", " relecteur ")]).await;
    let (statut, r) = e.ajouter("logiciel", &["relecteur"], false).await;
    assert_eq!((statut, &r["agents"]), (200, &json!([])));
    assert_eq!(e.agents_now().len(), 1);
    // Sans harness, il n'y a pas d'agent à ajouter.
    let e = env(vec![]).await;
    let (statut, r) = e.ajouter("logiciel", &["relecteur"], false).await;
    assert_eq!((statut, &r["agents"]), (200, &json!([])));
    assert!(e.agents_now().is_empty());
}

#[tokio::test]
async fn everyone_sees_the_added_agents() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    e.ajouter("logiciel", &["relecteur"], false).await;
    let m = c.expect("agents", |v| v["type"] == "agents").await;
    assert_eq!(noms(&m["agents"]), ["Assistant", "Critique", "Relecteur"]);
}

#[tokio::test]
async fn nothing_is_added_to_an_archived_project() {
    let e = env(two_agents()).await;
    let corps = json!({ "agents": two_agents(), "archived": true });
    assert_eq!(e.du_projet(Method::PUT, "settings", corps).await.0, 200);
    assert_eq!(
        e.ajouter("logiciel", &["code"], false).await,
        (
            403,
            json!("Ce projet est archivé ou en lecture seule : rien ne s'y ajoute.")
        )
    );
    let r = e
        .fails(
            "a1",
            "appliquer_option",
            json!({ "option": "code", "modele": "logiciel" }),
        )
        .await;
    assert!(r.contains("archivé"), "{r}");
    assert!(e.titres(ROOT_CANVAS).is_empty());
    // Le lire et le garder restent possibles.
    e.ok("a1", "lister_options", json!({})).await;
    let garde = json!({ "nom": "D'archive" });
    assert_eq!(
        e.du_projet(Method::POST, "modele-de-projet", garde).await.0,
        200
    );
}

// --- Garder un projet -----------------------------------------------------------

#[tokio::test]
async fn the_flows_of_a_project_go_with_its_model() {
    use binome_flux::{Flux, doc};
    let mut e = env(two_agents()).await;
    let flux = |nom: &str| {
        Flux::lire(&json!({ "nom": nom, "description": "Relit.", "noeuds": [
            { "nom": "Départ", "sorte": "depart", "params": { "declencheurs": [{ "genre": "element", "element": "e1" }] } },
            { "nom": "Relire", "sorte": "agent", "params": { "agent": "Critique", "consigne": "Relis." } },
            { "nom": "Note", "sorte": "afficher", "params": { "element": "e1", "texte": "{{ precedent }}" } }],
            "liens": [{ "de": "Départ", "vers": "Relire" }, { "de": "Relire", "vers": "Note" }] }))
        .unwrap()
    };
    let acteur = binome_core::Actor::system();
    let salle = e.state.room(&e.project).unwrap();
    salle
        .edit(&acteur, "flux", |d| {
            doc::creer(d, &flux("Relecture"))?;
            // L'humain n'a pas encore validé celui-ci.
            let id = doc::creer(d, &flux("Louche"))?;
            doc::signer(d, &id, Some(("a1", "Assistant")), true)
        })
        .unwrap();
    let garde = json!({ "nom": "Avec flux" });
    let (statut, r) = e.du_projet(Method::POST, "modele-de-projet", garde).await;
    assert_eq!(statut, 200, "{r}");
    let (_, liste) = e.api(Method::GET, "/modeles-de-projet", json!({})).await;
    assert_eq!(
        liste[4]["options"],
        json!([{ "id": "flux-relecture", "nom": "Flux « Relecture »", "description": "Relit.",
                 "coche": false, "agents": [], "flux": ["Relecture"], "reglages": [], "options": [] }])
    );
    e.reglages(|s| s.default_harness = Some("opencode".into()));
    e.nouveau(json!({ "name": "Sans", "modele": "avec-flux" }))
        .await;
    assert!(e.fiches().is_empty(), "il se coche");
    let corps = json!({ "name": "Suite", "modele": "avec-flux", "options": ["flux-relecture"] });
    e.nouveau(corps).await;
    let fiches = e.fiches();
    assert_eq!(fiches.len(), 1);
    let f = &fiches[0].flux;
    assert_eq!(f.nom, "Relecture");
    let params = |nom: &str| {
        let n = f.noeuds.iter().find(|n| n.nom == nom).unwrap();
        json!(n.params)
    };
    // « Critique » n'est pas dans ce projet, l'élément e1 non plus.
    assert_eq!(params("Relire")["agent"], "Assistant");
    assert_eq!(params("Note"), json!({ "texte": "{{ precedent }}" }));
    assert_eq!(params("Départ"), json!({ "declencheurs": [] }));
    // Un flux n'est pas une carte de la bibliothèque du projet.
    let cartes = e.doc(binome_core::modeles::du_projet);
    assert!(cartes.is_empty());
}

#[tokio::test]
async fn a_project_is_kept_as_a_model_without_its_secrets() {
    let mut e = env(two_agents()).await;
    let coffre = e.memory_vault();
    let secret = "sk-test-0123456789";
    let (statut, r) = e
        .secrets(
            Method::PUT,
            json!({ "project": e.project, "name": "CLE", "value": secret }),
        )
        .await;
    assert!(statut < 300, "{r}");
    drop(coffre);
    let carte = second_word(
        &e.ok(
            "a1",
            "creer_carte",
            json!({ "titre": "Météo", "html": format!("<p>{secret}</p>"),
                    "manifeste": { "reseau": ["https://meteo.fr"] } }),
        )
        .await,
    );
    e.state
        .room(&e.project)
        .unwrap()
        .edit(&binome_core::Actor::system(), "test", |d| {
            c::ecrire_etat(d, &carte, secret, Some(&json!([secret])))?;
            c::ecrire_valeur(
                d,
                &carte,
                "reseauAccorde",
                Some(&json!(["https://meteo.fr"])),
            )
        })
        .unwrap();
    e.ajouter("logiciel", &["architecture"], false).await;

    let garder = async |corps: Value| e.du_projet(Method::POST, "modele-de-projet", corps).await;
    let etat = json!({ "nom": " Mon appli ", "description": " Pour moi. ", "etat": true });
    assert_eq!(
        garder(etat).await,
        (200, json!({ "id": "mon-appli", "version": 1 }))
    );
    let fichier = e.data.path().join(".modeles-de-projet/mon-appli.json");
    let texte = std::fs::read_to_string(&fichier).unwrap();
    assert!(!texte.contains(secret));
    assert_eq!(texte.matches("[secret CLE]").count(), 3);
    assert!(!texte.contains("reseauAccorde") && !texte.contains("Critique"));

    // Le même nom en fait la version suivante, sans l'état.
    assert_eq!(
        garder(json!({ "nom": "Mon appli" })).await,
        (200, json!({ "id": "mon-appli", "version": 2 }))
    );
    let texte = std::fs::read_to_string(&fichier).unwrap();
    assert_eq!(texte.matches("[secret CLE]").count(), 1);
    let (_, liste) = e.api(Method::GET, "/modeles-de-projet", json!({})).await;
    let mien = &liste[4];
    assert_eq!(
        (&mien["id"], &mien["livre"]),
        (&json!("mon-appli"), &json!(false))
    );
    assert_eq!(mien["options"][0]["nom"], "Architecture");

    for (nom, texte) in [
        ("", "Donne au modèle un nom de 60 caractères au plus"),
        (" ?! ", "Donne au modèle un nom de 60 caractères au plus"),
        (
            &"n".repeat(61),
            "Donne au modèle un nom de 60 caractères au plus",
        ),
        ("Logiciel", "« Logiciel » est le nom d'un modèle livré"),
    ] {
        let (s, r) = garder(json!({ "nom": nom })).await;
        assert_eq!(s, 400);
        assert!(r.as_str().unwrap().starts_with(texte), "{r}");
    }
    let (s, r) = garder(json!({ "nom": "a", "description": "d".repeat(501) })).await;
    assert_eq!(
        (s, r),
        (400, json!("Une description fait 500 caractères au plus."))
    );
    assert_eq!(garder(json!({ "nom": "n".repeat(60) })).await.0, 200);

    // Repris : les mêmes éléments, mais la carte redemande son réseau.
    let titres = e.titres(ROOT_CANVAS);
    e.nouveau(json!({ "name": "Suite", "modele": "mon-appli" }))
        .await;
    let mut repris = e.titres(ROOT_CANVAS);
    let mut attendus = titres;
    repris.sort();
    attendus.sort();
    assert_eq!(repris, attendus);
    let carte = e.doc(|d| {
        let l = elements_in_reading_order(d, ROOT_CANVAS);
        let id = l.into_iter().find(|x| x.text == "Météo").unwrap().id;
        c::lire(d, &id).unwrap()
    });
    assert_eq!(carte.manifeste.reseau, ["https://meteo.fr"]);
    assert_eq!((carte.accorde, carte.refuse), (None, None));

    let effacer = async |id: &str| {
        e.api(
            Method::DELETE,
            &format!("/modeles-de-projet/{id}"),
            json!({}),
        )
        .await
    };
    assert_eq!(
        effacer("logiciel").await,
        (403, json!("Les modèles livrés ne s'effacent pas."))
    );
    for id in ["absent", "..%2Freglages", "%2E%2E%2Fmon-appli"] {
        assert_eq!(effacer(id).await.0, 404, "{id}");
    }
    assert!(fichier.exists());
    assert_eq!(effacer("mon-appli").await.0, 204);
    assert!(!fichier.exists());
    assert_eq!(effacer("mon-appli").await.0, 404);
}

#[tokio::test]
async fn a_kept_file_is_checked_each_time_it_is_read() {
    let e = env(two_agents()).await;
    let dossier = e.data.path().join(".modeles-de-projet");
    std::fs::create_dir_all(&dossier).unwrap();
    let base = |id: &str, option: Value| {
        let mut o = json!({ "id": "o", "nom": "O" });
        o.as_object_mut()
            .unwrap()
            .extend(option.as_object().unwrap().clone());
        let m = json!({ "id": id, "nom": id, "version": 1, "options": [o] });
        std::fs::write(dossier.join(format!("{id}.json")), m.to_string()).unwrap();
    };
    base("bon", json!({ "flux": ["avis-croises"] }));
    base("flux-inconnu", json!({ "flux": ["avis-croises", "../x"] }));
    base("reseau", json!({ "network": "unlimited" }));
    base(
        "droit",
        json!({ "agents": [{ "nom": "A", "approvals": { "delete": "auto" } }] }),
    );
    base(
        "carte",
        json!({ "contenu": { "cartes": [{ "modele": "absent", "titre": "" }] } }),
    );
    let (_, liste) = e.api(Method::GET, "/modeles-de-projet", json!({})).await;
    let ids: Vec<_> = liste.as_array().unwrap()[4..]
        .iter()
        .map(|m| &m["id"])
        .collect();
    assert_eq!(ids, ["bon"]);
    for id in ["flux-inconnu", "reseau", "droit", "carte"] {
        assert_eq!(e.ajouter(id, &["o"], false).await.0, 404, "{id}");
    }
}

// --- Les outils -----------------------------------------------------------------

fn est_demande(v: &Value) -> bool {
    v["type"] == "permission"
}

fn regler(e: &Env, valeur: &str) {
    e.reglages(|s| s.project_options = serde_json::from_value(json!(valeur)).unwrap());
}

#[tokio::test]
async fn an_agent_reads_the_options() {
    let e = env(two_agents()).await;
    let texte = e.ok("a1", "lister_options", json!({})).await;
    assert!(
        texte.starts_with("Ce projet ne vient d'aucun modèle.\n\nModèle « "),
        "{texte}"
    );
    assert!(!texte.contains("Déjà dans le projet"));
    e.ajouter("logiciel", &["qualite", "relecteur"], false)
        .await;
    let texte = e.ok("a1", "lister_options", json!({})).await;
    let nom = &p::livres()[0].nom;
    assert!(
        texte.starts_with(&format!(
            "Ce projet vient du modèle « {nom} » (logiciel).\n"
        )),
        "{texte}"
    );
    let ligne = |debut: &str| texte.lines().find(|l| l.starts_with(debut)).unwrap();
    assert!(
        ligne("- qualite : ")
            .ends_with(" Flux : Tester puis corriger, Relire avant push. Déjà dans le projet.")
    );
    assert!(ligne("- relecteur : ").ends_with(" Agents : Relecteur. Déjà dans le projet."));
    assert!(!ligne("- code : ").contains("Déjà"));
    assert!(texte.contains("- electronique/rf : "));
}

#[tokio::test]
async fn an_agent_adds_an_option_once_the_human_agrees() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let args = json!({ "modele": "logiciel", "option": "qualite" });
    let vide = e.doc(etat);

    // Refusé : rien n'est posé.
    let (r, ()) = tokio::join!(e.fails("a1", "appliquer_option", args.clone()), async {
        let p = c.expect("demande", est_demande).await;
        assert_eq!(
            (&p["kind"], &p["remember"]),
            (&json!("projectOptions"), &json!(false))
        );
        assert_eq!(
            p["title"],
            "Ajouter « Qualité » au projet (Conception logicielle)"
        );
        let detail = p["detail"].as_str().unwrap();
        assert!(detail.contains("- sous-canevas « Qualité »\n"), "{detail}");
        assert!(
            detail.contains("- flux « Relire avant push »\n"),
            "{detail}"
        );
        assert!(e.titres(ROOT_CANVAS).is_empty(), "rien avant l'accord");
        c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "refuser" }))
            .await;
    });
    assert!(r.starts_with("L'humain a refusé"), "{r}");
    assert_eq!(e.doc(etat), vide);

    let (r, ()) = tokio::join!(e.ok("a1", "appliquer_option", args.clone()), async {
        let p = c.expect("demande", est_demande).await;
        c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
            .await;
    });
    assert!(r.starts_with("« Qualité » ajouté : 1 éléments"), "{r}");
    assert!(
        r.contains(" Flux : Tester puis corriger, Relire avant push "),
        "{r}"
    );
    // Une seule écriture à annuler, au nom de l'agent.
    let ecriture = c.expect("écriture", |v| v["type"] == "ecriture").await;
    assert_eq!(ecriture["actor"]["name"], "Assistant");
    assert_eq!(e.doc(|d| etat(&annule(d, &ecriture))), vide);
    // Un flux posé par un agent attend l'humain, comme tous les siens.
    assert!(
        e.fiches()
            .iter()
            .all(|f| f.a_valider && f.auteur.as_deref() == Some("a1"))
    );

    let r = e.fails("a1", "appliquer_option", args).await;
    assert_eq!(r, "Le projet a déjà : qualite.");
}

#[tokio::test]
async fn the_setting_allows_or_refuses_at_the_three_levels() {
    let e = env(two_agents()).await;
    let appliquer = |option: &'static str| json!({ "modele": "logiciel", "option": option });
    regler(&e, "autoriser");
    let r = e.ok("a1", "appliquer_option", appliquer("relecteur")).await;
    assert!(r.ends_with(" Agents : Relecteur."), "{r}");
    // Le modèle du projet est le défaut.
    e.ok("a1", "appliquer_option", json!({ "option": " code " }))
        .await;
    let note = e.doc(|d| {
        let l = elements_in_reading_order(d, &canevas_nomme(d, "Développement"));
        l.into_iter().find(|x| x.kind == "carte").unwrap().id
    });
    let createur = e.doc(|d| c::lire(d, &note).unwrap().createur);
    assert_eq!(createur.as_deref(), Some("a1"));

    // Le projet refuse ; un agent peut quand même.
    let mut agents: Vec<Value> = e.agents_now();
    agents[1]["projectOptions"] = json!("autoriser");
    e.set_agents_and(agents, json!({ "projectOptions": "refuser" }))
        .await;
    let r = e
        .fails("a1", "appliquer_option", appliquer("architecture"))
        .await;
    assert!(r.starts_with("L'humain ne laisse pas les agents"), "{r}");
    e.ok("a2", "appliquer_option", appliquer("architecture"))
        .await;
    assert_eq!(
        e.recu().await["options"],
        json!(["relecteur", "code", "architecture"])
    );
}

#[tokio::test]
async fn the_tool_checks_what_it_is_asked() {
    let e = env(two_agents()).await;
    regler(&e, "autoriser");
    for (args, debut) in [
        (json!({}), "Argument « option »"),
        (
            json!({ "option": "code" }),
            "Ce projet ne vient d'aucun modèle",
        ),
        (
            json!({ "option": "code", "modele": "absent" }),
            "Modèle de projet introuvable : « absent ».",
        ),
        (
            json!({ "option": "x", "modele": "logiciel" }),
            "Option inconnue : « x ».",
        ),
        (
            json!({ "option": "electronique/rf", "modele": "hardware" }),
            "« Simulation RF » demande l'option « Électronique »",
        ),
    ] {
        let r = e.fails("a1", "appliquer_option", args).await;
        assert!(r.starts_with(debut), "{r}");
    }
    assert_eq!(e.recu().await, Value::Null);
}
