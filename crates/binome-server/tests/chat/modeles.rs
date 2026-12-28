//! Les modèles de cartes (chantier 13a, `docs/modeles.md`) : les outils MCP,
//! les routes de l'interface, la mention « modifiée », les nouvelles versions
//! et les règles d'un kanban. Toujours le faux harness de `chat.rs`.

use binome_core::{Actor, ActorKind, cartes as c};

use super::*;

impl Env {
    async fn modeles(&self, methode: reqwest::Method, rest: &str, body: Value) -> (u16, Value) {
        let r = http()
            .request(
                methode,
                format!("http://{}/api/projects/{}{rest}", self.host, self.project),
            )
            .header("x-binome-token", TOKEN)
            .json(&body)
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

    pub(super) fn json(&self, id: &str) -> Value {
        self.doc(|d| serde_json::to_value(d.get_deep_value()).unwrap())["elements"][id].clone()
    }

    fn ecrire(&self, acteur: &Actor, carte: &str, cle: &str, valeur: Value) {
        self.state
            .room(&self.project)
            .unwrap()
            .edit(acteur, "état", |d| {
                c::ecrire_etat(d, carte, cle, Some(&valeur))
            })
            .unwrap();
    }

    /// Les messages du fil écrits par la carte.
    async fn de_la_carte(&self) -> Vec<String> {
        messages(&self.history().await)
            .iter()
            .filter(|m| m["authorId"].as_str().unwrap().starts_with("carte:"))
            .map(|m| m["text"].as_str().unwrap().to_string())
            .collect()
    }

    async fn de_binome(&self) -> Vec<String> {
        messages(&self.history().await)
            .iter()
            .filter(|m| m["authorId"] == "system")
            .map(|m| m["text"].as_str().unwrap().to_string())
            .collect()
    }
}

fn humain() -> Actor {
    Actor {
        id: "h".into(),
        name: "Maître".into(),
        kind: ActorKind::Human,
    }
}

fn agent_acteur(id: &str, nom: &str) -> Actor {
    Actor {
        id: id.into(),
        name: nom.into(),
        kind: ActorKind::Agent,
    }
}

async fn poser(e: &Env, args: Value) -> String {
    second_word(&e.ok("a1", "creer_carte", args).await)
}

#[tokio::test]
async fn an_agent_finds_and_reads_the_models() {
    let e = env(two_agents()).await;
    let liste = e.ok("a1", "lister_modeles", json!({})).await;
    let lignes: Vec<&str> = liste.lines().collect();
    assert_eq!(lignes.len(), 26);
    assert!(
        lignes[0].starts_with("- kanban (carte, livré, version 4) : Des colonnes")
            && lignes[0].ends_with("Paramètres : colonnes."),
        "{liste}"
    );
    assert!(lignes[22].starts_with("- appareil-electronique (canevas, livré, version 2)"));
    assert!(!lignes[18].contains("Paramètres"));

    let lu = e
        .ok("a1", "lire_modele", json!({ "modele": "kanban" }))
        .await;
    assert!(lu.starts_with("Modèle « Kanban » (kanban, livré, version 4).\nDes colonnes"));
    assert!(lu.contains("tache:<id>"), "{lu}");
    assert!(
        lu.contains("- colonnes (liste) : Colonnes, par défaut ["),
        "{lu}"
    );
    assert!(
        lu.contains("  - regle (rien | agent | file) : À l'arrivée d'une tâche\n"),
        "{lu}"
    );
    assert!(
        lu.contains("  - agent (nom d'agent) : Agent. Vide : l'agent"),
        "{lu}"
    );
    assert!(!lu.contains("--- js ---"));
    let lu = e
        .ok(
            "a1",
            "lire_modele",
            json!({ "modele": "tableau", "code": true }),
        )
        .await;
    for t in [
        "(texte | nombre | case)",
        "- fichier (chemin de fichier)",
        "- publie (sujet du bus)",
        "Manifeste : {",
        "{{fichier}}",
        "--- js ---\n// Tableau",
    ] {
        assert!(lu.contains(t), "{t}\n{lu}");
    }
    // Le Rust d'un modèle se lit avec le reste, seulement s'il en a.
    assert!(!lu.contains("--- rust ---"), "{lu}");
    let args = json!({ "modele": "thermique", "code": true });
    let lu = e.ok("a1", "lire_modele", args).await;
    let source = include_str!("../../../binome-core/livres/thermique/carte.rs");
    assert!(lu.ends_with(&format!("--- rust ---\n{source}")), "{lu}");
    let lu = e
        .ok(
            "a1",
            "lire_modele",
            json!({ "modele": "appareil-electronique" }),
        )
        .await;
    assert!(
        lu.contains(
            "- carte « Tâches » (kanban)\n- sous-canevas « Électronique »\n  - note : Donne leur fichier KiCad"
        ),
        "{lu}"
    );
    assert_eq!(
        e.fails("a1", "lire_modele", json!({ "modele": "zzz" }))
            .await,
        "Modèle introuvable : « zzz ». Utilise lister_modeles pour voir les modèles."
    );
    e.fails("a1", "lire_modele", json!({})).await;
}

#[tokio::test]
async fn a_card_comes_from_a_model_and_is_set_by_its_parameters() {
    let e = env(two_agents()).await;
    let texte = e
        .ok(
            "a1",
            "creer_carte",
            json!({ "modele": "tableau", "titre": " Mesures ", "parametres": { "fichier": "m.csv" }, "x": 5, "y": 6 }),
        )
        .await;
    let id = second_word(&texte);
    assert!(
        texte.starts_with(&format!(
            "Carte {id} créée sur « Canevas principal » en (5, 6) d'après le modèle tableau.\nSans fichier, "
        )),
        "{texte}"
    );
    let mut el = e.json(&id);
    // Les traductions du modèle suivent la carte.
    let textes = el["manifeste"].as_object_mut().unwrap().remove("textes");
    assert_eq!(textes.unwrap()["en"]["Ajouter une ligne"], "Add a row");
    assert_eq!(el["text"], "Mesures");
    assert_eq!(
        (el["x"].as_f64(), el["w"].as_f64(), el["h"].as_f64()),
        (Some(5.0), Some(560.0), Some(360.0))
    );
    assert_eq!(el["createur"], "a1");
    assert_eq!(
        el["manifeste"],
        json!({ "fichiers": ["m.csv"], "fichiersEcrits": ["m.csv"],
            "publie": { "projet/selection": "selection" }, "ecoute": { "projet/selection": "selection" } })
    );
    assert_eq!(el["modele"]["id"], "tableau");
    assert_eq!(el["parametres"]["fichier"], "m.csv");

    // Relire ne répète pas le code du modèle.
    let lue = e.ok("a1", "lire_carte", json!({ "id": id })).await;
    assert!(
        lue.contains("Modèle : tableau (livré, version 4)\nParamètres : {"),
        "{lue}"
    );
    assert!(lue.contains("Mode d'emploi : Sans fichier"), "{lue}");
    assert!(
        lue.ends_with(
            "Code : celui du modèle, sans changement (lire_modele avec code pour le lire)."
        ),
        "{lue}"
    );
    assert!(!lue.contains("--- js ---"));

    let r = e
        .ok(
            "a1",
            "modifier_carte",
            json!({ "id": id, "parametres": { "fichier": "n.csv" } }),
        )
        .await;
    assert_eq!(r, format!("Carte {id} réglée."));
    assert_eq!(e.json(&id)["manifeste"]["fichiers"], json!(["n.csv"]));
    // Avec un autre champ, tout s'applique.
    let r = e
        .ok(
            "a1",
            "modifier_carte",
            json!({ "id": id, "parametres": { "fichier": null }, "titre": "T2" }),
        )
        .await;
    assert_eq!(r, format!("Carte {id} modifiée."));
    assert_eq!(
        (
            e.json(&id)["text"].clone(),
            e.json(&id)["parametres"]["fichier"].clone()
        ),
        (json!("T2"), json!(""))
    );

    // Le code adapté : la carte le dit, et son code se relit.
    e.ok("a1", "modifier_carte", json!({ "id": id, "remplacements": [{ "champ": "css", "avant": "overflow: auto;", "après": "overflow: hidden;" }] }))
        .await;
    assert_eq!(e.json(&id)["modele"]["modifiee"], true);
    let lue = e.ok("a1", "lire_carte", json!({ "id": id })).await;
    assert!(lue.contains("(livré, version 4, code modifié)"), "{lue}");
    assert!(lue.contains("--- js ---\n// Tableau"), "{lue}");
    // Mettre à jour rend le code du modèle et garde les paramètres.
    let r = e
        .ok(
            "a1",
            "modifier_carte",
            json!({ "id": id, "mettre_a_jour": true }),
        )
        .await;
    assert_eq!(
        r,
        format!("Carte {id} passée à la version 4 du modèle tableau.")
    );
    assert!(e.json(&id)["modele"].get("modifiee").is_none());
    let h = e.ok("a1", "historique_carte", json!({ "id": id })).await;
    assert!(
        h.lines()
            .next()
            .unwrap()
            .ends_with("modèle tableau, version 4"),
        "{h}"
    );
}

#[tokio::test]
async fn bad_requests_about_models_say_why() {
    let e = env(two_agents()).await;
    let avec = |args: Value| {
        let e = &e;
        async move { e.fails("a1", "creer_carte", args).await }
    };
    assert!(
        avec(json!({ "modele": "zzz" }))
            .await
            .starts_with("Modèle introuvable")
    );
    for champ in ["html", "css", "js"] {
        let mut a = json!({ "modele": "kanban" });
        a[champ] = json!("x");
        assert!(
            avec(a)
                .await
                .starts_with("Avec modele, le code vient du modèle")
        );
    }
    assert!(
        avec(json!({ "modele": "kanban", "parametres": { "x": 1 } }))
            .await
            .starts_with("Paramètre inconnu")
    );
    assert_eq!(
        avec(json!({ "modele": "kanban", "parametres": 3 })).await,
        "Argument « parametres » invalide (objet { nom: valeur } attendu)."
    );
    assert!(
        avec(json!({ "modele": "kanban", "largeur": 1 }))
            .await
            .contains("20")
    );
    assert!(
        avec(json!({ "modele": "kanban", "hauteur": 1 }))
            .await
            .contains("20")
    );
    assert!(
        avec(json!({ "modele": "kanban", "canevas": "zz" }))
            .await
            .starts_with("Canevas introuvable")
    );
    assert_eq!(
        avec(json!({ "modele": "appareil-electronique", "parametres": { "x": 1 } })).await,
        "Un modèle de canevas n'a pas de paramètres."
    );
    let id = poser(&e, json!({ "titre": "Libre", "html": "<p>" })).await;
    assert_eq!(
        e.fails(
            "a1",
            "modifier_carte",
            json!({ "id": id, "mettre_a_jour": true })
        )
        .await,
        "Cette carte ne vient pas d'un modèle : elle n'a pas de paramètres."
    );
    assert_eq!(
        e.fails(
            "a1",
            "modifier_carte",
            json!({ "id": id, "mettre_a_jour": false })
        )
        .await,
        "Rien à modifier : donne remplacements, titre, manifeste, etat ou parametres."
    );
    let id = poser(&e, json!({ "modele": "tableau" })).await;
    assert!(
        e.fails(
            "a1",
            "modifier_carte",
            json!({ "id": id, "parametres": { "fichier": "../x" } })
        )
        .await
        .contains("../x")
    );
    assert!(
        e.fails("a1", "modifier_carte", json!({ "id": id, "mettre_a_jour": true, "remplacements": [{ "avant": "Tableau", "après": "x" }] }))
            .await
            .starts_with("Mets d'abord la carte à jour")
    );
}

#[tokio::test]
async fn an_agent_keeps_a_card_as_a_model_of_the_project() {
    let e = env(two_agents()).await;
    let id = poser(
        &e,
        json!({ "titre": "Météo", "html": "<p>v1</p>", "js": "a()" }),
    )
    .await;
    let garder = |nom: &str, d: &str| json!({ "carte": id, "nom": nom, "description": d });
    let r = e
        .ok(
            "a1",
            "enregistrer_modele",
            garder("Météo locale", "Le temps."),
        )
        .await;
    assert_eq!(
        r,
        "Modèle meteo-locale enregistré dans le projet (version 1)."
    );
    let liste = e.ok("a2", "lister_modeles", json!({})).await;
    assert!(
        liste.ends_with("- meteo-locale (carte, du projet, version 1) : Le temps."),
        "{liste}"
    );

    let copie = poser(&e, json!({ "modele": "meteo-locale" })).await;
    assert_eq!(
        (
            e.json(&copie)["html"].clone(),
            e.json(&copie)["text"].clone()
        ),
        (json!("<p>v1</p>"), json!("Météo locale"))
    );
    // Une nouvelle version se propose, sans rien écraser.
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": id, "remplacements": [{ "avant": "v1", "après": "v2" }] }),
    )
    .await;
    let r = e
        .ok(
            "a1",
            "enregistrer_modele",
            json!({ "carte": id, "nom": "Météo locale" }),
        )
        .await;
    assert_eq!(
        r,
        "Modèle meteo-locale enregistré dans le projet (version 2)."
    );
    let liste = e.ok("a1", "lister_modeles", json!({})).await;
    assert!(
        liste.ends_with("version 2) : Le temps."),
        "la description reste : {liste}"
    );
    assert_eq!(e.json(&copie)["html"], "<p>v1</p>");
    let lue = e.ok("a1", "lire_carte", json!({ "id": copie })).await;
    assert!(
        lue.contains("Modèle : meteo-locale (du projet, version 1), version 2 disponible"),
        "{lue}"
    );
    assert!(
        lue.contains("--- html ---\n<p>v1</p>"),
        "l'ancien code se relit : {lue}"
    );
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": copie, "mettre_a_jour": true }),
    )
    .await;
    assert_eq!(e.json(&copie)["html"], "<p>v2</p>");
    assert_eq!(e.json(&copie)["modele"]["version"], 2);

    // Un modèle effacé laisse ses cartes.
    let (s, _) = e
        .modeles(
            reqwest::Method::DELETE,
            "/modeles/projet/meteo-locale",
            json!(null),
        )
        .await;
    assert_eq!(s, 204);
    assert!(
        e.ok("a1", "lire_carte", json!({ "id": copie }))
            .await
            .contains("version 2), modèle effacé")
    );
    assert_eq!(
        e.fails(
            "a1",
            "modifier_carte",
            json!({ "id": copie, "mettre_a_jour": true })
        )
        .await,
        "Le modèle « meteo-locale » n'existe plus : adapte le code de la carte."
    );

    let refus = "Donne au modèle un nom de 60 caractères au plus, avec une lettre ou un chiffre.";
    assert_eq!(
        e.fails("a1", "enregistrer_modele", garder("???", "")).await,
        refus
    );
    assert_eq!(
        e.fails("a1", "enregistrer_modele", garder(&"a".repeat(61), ""))
            .await,
        refus
    );
    e.ok(
        "a1",
        "enregistrer_modele",
        garder(&"a".repeat(60), &"é".repeat(500)),
    )
    .await;
    assert_eq!(
        e.fails("a1", "enregistrer_modele", garder("b", &"é".repeat(501)))
            .await,
        "La description fait 500 caractères au plus."
    );
    e.fails(
        "a1",
        "enregistrer_modele",
        json!({ "carte": "zz", "nom": "b" }),
    )
    .await;
}

#[tokio::test]
async fn the_human_uses_the_library() {
    let e = env(two_agents()).await;
    use reqwest::Method;
    let (s, liste) = e.modeles(Method::GET, "/modeles", json!(null)).await;
    assert_eq!(s, 200);
    assert_eq!(
        (
            liste[0]["id"].clone(),
            liste[0]["niveau"].clone(),
            liste[0]["canevas"].clone()
        ),
        (json!("kanban"), json!("livre"), json!(false))
    );
    assert_eq!(liste[0]["parametres"][0]["nom"], "colonnes");
    assert_eq!(liste[22]["canevas"], true);
    assert!(liste[0].get("js").is_none());

    let (s, r) = e
        .modeles(
            Method::POST,
            "/modeles/livre/kanban/poser",
            json!({ "canevas": "root", "x": 3, "y": 4 }),
        )
        .await;
    assert_eq!(s, 200, "{r}");
    let id = r["elements"][0].as_str().unwrap().to_string();
    let el = e.json(&id);
    assert_eq!(
        (el["x"].as_f64(), el["y"].as_f64(), el["text"].clone()),
        (Some(3.0), Some(4.0), json!("Kanban"))
    );
    assert!(el.get("createur").is_none());
    let (s, r) = e
        .modeles(
            Method::POST,
            "/modeles/livre/vue-3d/poser",
            json!({ "canevas": "root", "titre": "vis.stl", "parametres": { "fichier": "vis.stl" } }),
        )
        .await;
    assert_eq!(s, 200, "{r}");
    let regle = e.json(r["elements"][0].as_str().unwrap());
    assert_eq!(
        (&regle["text"], &regle["parametres"]["fichier"]),
        (&json!("vis.stl"), &json!("vis.stl")),
        "posée déjà réglée"
    );
    let (s, r) = e
        .modeles(
            Method::POST,
            "/modeles/livre/kanban/poser",
            json!({ "canevas": "zz" }),
        )
        .await;
    assert_eq!(s, 400, "{r}");
    let (s, _) = e
        .modeles(
            Method::POST,
            "/modeles/livre/zz/poser",
            json!({ "canevas": "root" }),
        )
        .await;
    assert_eq!(s, 404);
    let (s, _) = e
        .modeles(
            Method::POST,
            "/modeles/projet/kanban/poser",
            json!({ "canevas": "root" }),
        )
        .await;
    assert_eq!(s, 404, "le niveau compte");

    let regler = format!("/cartes/{id}/modele");
    let colonnes = json!({ "parametres": { "colonnes": [{ "nom": "Une" }] } });
    assert_eq!(e.modeles(Method::POST, &regler, colonnes).await.0, 204);
    assert_eq!(e.json(&id)["parametres"]["colonnes"][0]["id"], "une");
    let (s, r) = e
        .modeles(Method::POST, &regler, json!({ "parametres": { "x": 1 } }))
        .await;
    assert_eq!(
        (s, r.as_str().unwrap().starts_with("Paramètre inconnu")),
        (400, true)
    );
    assert_eq!(
        e.modeles(Method::POST, "/cartes/zz/modele", json!({}))
            .await
            .0,
        404
    );

    // Commun à tous les projets : un autre projet le voit.
    let garder = |niveau: &str| json!({ "carte": id, "nom": "Mon kanban", "niveau": niveau });
    let (s, r) = e.modeles(Method::POST, "/modeles", garder("commun")).await;
    assert_eq!((s, r), (200, json!({ "id": "mon-kanban", "version": 1 })));
    assert_eq!(
        e.state.store().modeles_communs()[0].parametres[0]
            .defaut
            .as_ref()
            .unwrap()[0]["nom"],
        "Une"
    );
    assert!(
        e.ok("a1", "lister_modeles", json!({}))
            .await
            .contains("- mon-kanban (carte, commun à tous les projets, version 1)")
    );
    // Les versions se comptent par niveau et par nom.
    for (niveau, nom, version) in [
        ("commun", "Un autre", 1),
        ("projet", "Mon kanban", 1),
        ("commun", "Mon kanban", 2),
    ] {
        let d = json!({ "carte": id, "nom": nom, "niveau": niveau });
        let (s, r) = e.modeles(Method::POST, "/modeles", d).await;
        assert_eq!((s, &r["version"]), (200, &json!(version)), "{niveau} {nom}");
    }
    assert_eq!(
        e.modeles(Method::POST, "/modeles", garder("livre")).await.0,
        400
    );
    assert_eq!(
        e.modeles(Method::DELETE, "/modeles/commun/mon-kanban", json!(null))
            .await
            .0,
        204
    );
    assert_eq!(
        e.modeles(Method::DELETE, "/modeles/commun/mon-kanban", json!(null))
            .await
            .0,
        404
    );
    let (s, r) = e
        .modeles(Method::DELETE, "/modeles/livre/kanban", json!(null))
        .await;
    assert_eq!(
        (s, r),
        (400, json!("Les modèles livrés ne s'effacent pas."))
    );

    // Projet archivé : rien ne s'écrit.
    e.state
        .store()
        .update_project(&e.project, |p| p.archived = true)
        .unwrap();
    for (m, chemin, corps) in [
        (
            Method::POST,
            "/modeles/livre/kanban/poser",
            json!({ "canevas": "root" }),
        ),
        (Method::POST, "/modeles", garder("projet")),
        (Method::DELETE, "/modeles/projet/x", json!(null)),
        (Method::POST, regler.as_str(), json!({})),
    ] {
        assert_eq!(e.modeles(m, chemin, corps).await.0, 403, "{chemin}");
    }
    assert_eq!(e.modeles(Method::GET, "/modeles", json!(null)).await.0, 200);
    e.fails(
        "a1",
        "enregistrer_modele",
        json!({ "carte": id, "nom": "b" }),
    )
    .await;
}

#[tokio::test]
async fn a_canvas_model_brings_linked_subcanvases() {
    let e = env(two_agents()).await;
    let r = e
        .ok(
            "a1",
            "creer_carte",
            json!({ "modele": "appareil-electronique" }),
        )
        .await;
    assert_eq!(
        r,
        "Modèle appareil-electronique posé sur « Canevas principal » en (0, 0) : 5 éléments (voir lire_canevas)."
    );
    // Sa place est annoncée à l'interface ; un second se pose dessous, sans rien recouvrir.
    let (_, modeles) = e
        .modeles(reqwest::Method::GET, "/modeles", json!(null))
        .await;
    let m = modeles
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "appareil-electronique")
        .unwrap();
    assert_eq!(
        (&m["largeur"], &m["hauteur"]),
        (&json!(1000.0), &json!(620.0))
    );
    let second = e
        .ok(
            "a1",
            "creer_carte",
            json!({ "modele": "appareil-electronique", "canevas": "root" }),
        )
        .await;
    assert!(second.contains("en (0, 660) : 5"), "{second}");
    let arbre = e.ok("a1", "lister_canevas", json!({})).await;
    for nom in ["Électronique", "Firmware", "Mécanique"] {
        assert!(arbre.contains(nom), "{arbre}");
    }
    let firmware = e
        .ok("a1", "lire_canevas", json!({ "canevas": "Firmware" }))
        .await;
    assert!(firmware.contains("Brochage reçu"), "{firmware}");
}

#[tokio::test]
async fn a_dropped_file_opens_in_the_card_made_for_it() {
    let e = env(two_agents()).await;
    let deposer = |nom: &'static str| {
        let e = &e;
        async move {
            let r = http()
                .post(format!(
                    "http://{}/api/projects/{}/fichiers/deposer?nom={nom}&canevas=root",
                    e.host, e.project
                ))
                .header("x-binome-token", TOKEN)
                .body("a,b\n1,2\n")
                .send()
                .await
                .unwrap();
            let v: Value = r.json().await.unwrap();
            e.json(v["carte"].as_str().unwrap())
        }
    };
    for nom in ["mesures.CSV", "mesures.tsv"] {
        let el = deposer(nom).await;
        assert_eq!(el["modele"]["id"], "tableau", "{nom}");
        assert_eq!(el["parametres"]["fichier"], format!("deposes/{nom}"));
        assert_eq!(el["text"], nom);
    }
    for (nom, modele) in [
        ("flux.mmd", "diagramme"),
        ("Boîtier.STEP", "vue-3d"),
        ("alim.kicad_pcb", "electronique"),
        ("flux.mermaid", "diagramme"),
        ("plaque.DXF", "vue-2d"),
    ] {
        let el = deposer(nom).await;
        assert_eq!(el["modele"]["id"], modele, "{nom}");
        assert_eq!(el["parametres"]["fichier"], format!("deposes/{nom}"));
    }
    // Le reste s'ouvre dans la carte Fichier.
    for nom in ["a.txt", "rapport.pdf", "sans-extension"] {
        let el = deposer(nom).await;
        assert_eq!(el["modele"]["id"], "fichier", "{nom}");
        assert_eq!(el["parametres"]["chemin"], format!("deposes/{nom}"));
    }
}

#[tokio::test]
async fn the_settings_of_a_card_are_offered_the_files_of_the_project() {
    let e = env(two_agents()).await;
    let travail = e.travail();
    std::fs::create_dir_all(travail.join("mesures")).unwrap();
    for nom in ["mesures/b.csv", "mesures/a.tsv", "notes.md"] {
        std::fs::write(travail.join(nom), "x").unwrap();
    }
    // Un tableau sans fichier : son manifeste n'en lit encore aucun.
    let c = poser(&e, json!({ "modele": "tableau" })).await;
    let demander = |motif: &'static str| {
        let (e, c) = (&e, &c);
        async move {
            http()
                .get(format!(
                    "http://{}/api/projects/{}/cartes/{c}/fichiers/proposer",
                    e.host, e.project
                ))
                .query(&[("motif", motif)])
                .header("x-binome-token", TOKEN)
                .send()
                .await
                .unwrap()
        }
    };
    let v: Value = demander("**/*.{csv,tsv}").await.json().await.unwrap();
    assert_eq!(v, json!({ "fichiers": ["mesures/a.tsv", "mesures/b.csv"] }));
    assert_eq!(demander("../*").await.status(), 400);
}

// --- Les règles du kanban ----------------------------------------------------

fn colonnes(agent: &str) -> Value {
    json!({ "colonnes": [
        { "id": "idees", "nom": "Idées" },
        { "id": "agent", "nom": "À faire par l'agent", "regle": "agent", "agent": agent }
    ] })
}

fn tache(titre: &str, colonne: &str) -> Value {
    json!({ "titre": titre, "detail": "", "colonne": colonne, "ordre": 1 })
}

#[tokio::test]
async fn a_task_that_arrives_wakes_the_agent_of_its_column_once() {
    let e = env(two_agents()).await;
    let k = poser(
        &e,
        json!({ "modele": "kanban", "titre": "Tâches", "parametres": colonnes("critique") }),
    )
    .await;
    e.ecrire(&humain(), &k, "tache:1", tache("Relire", "idees"));
    assert!(
        e.de_la_carte().await.is_empty(),
        "cette colonne ne réveille personne"
    );
    let mut t = tache("Relire", "agent");
    t["detail"] = json!("Le chapitre 2.");
    e.ecrire(&humain(), &k, "tache:1", t.clone());
    let attendu = format!(
        "[carte « Tâches »] Maître a mis la tâche « Relire » (tache:1) dans « À faire par l'agent ».\nLe chapitre 2.\n\nPour la faire avancer : modifier_carte sur {k} (voir lire_carte)."
    );
    assert_eq!(e.de_la_carte().await, [attendu]);
    // Critique a reçu le message ; Assistant non.
    let recus = messages(&e.history().await);
    assert!(
        recus.iter().any(|m| m["authorId"] == "a2") || {
            let mut vu = false;
            for _ in 0..100 {
                if messages(&e.history().await)
                    .iter()
                    .any(|m| m["authorId"] == "a2")
                {
                    vu = true;
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            vu
        }
    );
    assert!(
        !messages(&e.history().await)
            .iter()
            .any(|m| m["authorId"] == "a1")
    );
    // Changer son texte sur place ne réveille pas.
    t["titre"] = json!("Relire bien");
    e.ecrire(&humain(), &k, "tache:1", t);
    e.ecrire(&humain(), &k, "autre", json!(1));
    assert_eq!(e.de_la_carte().await.len(), 1);
}

/// Dupliquer un kanban, ou annuler sa suppression, ne redonne pas ses tâches à
/// l'agent.
#[tokio::test]
async fn a_board_that_appears_with_its_tasks_wakes_nobody() {
    let e = env(two_agents()).await;
    let k = poser(
        &e,
        json!({ "modele": "kanban", "parametres": colonnes("critique") }),
    )
    .await;
    let json = e.json(&k);
    let salle = e.state.room(&e.project).unwrap();
    let copie = salle
        .edit(&humain(), "copie", |d| {
            let m = binome_core::modeles::livres()[0].clone();
            let m = (binome_core::modeles::Niveau::Livre, m);
            let valeurs = json["parametres"].as_object().unwrap();
            let c = binome_core::modeles::composer(&m, valeurs).unwrap();
            let id = binome_core::modeles::creer_carte(
                d,
                "root",
                (0.0, 0.0, 100.0, 100.0),
                "Copie",
                &c,
                None,
            )?;
            c::ecrire_etat(d, &id, "tache:1", Some(&tache("Déjà là", "agent")))?;
            Ok(id)
        })
        .unwrap();
    assert!(e.de_la_carte().await.is_empty());
    // Une tâche qui y arrive ensuite, si.
    e.ecrire(&humain(), &copie, "tache:2", tache("Neuve", "agent"));
    let recus = e.de_la_carte().await;
    assert_eq!(recus.len(), 1);
    assert!(
        recus[0].contains("Neuve") && !recus[0].contains("Déjà là"),
        "{recus:?}"
    );
}

#[tokio::test]
async fn without_a_name_the_creator_is_woken_and_nobody_wakes_themselves() {
    let e = env(two_agents()).await;
    let k = second_word(
        &e.ok(
            "a2",
            "creer_carte",
            json!({ "modele": "kanban", "titre": "K", "parametres": colonnes("") }),
        )
        .await,
    );
    // Critique, le créateur, déplace lui-même : il le sait déjà.
    e.ecrire(
        &agent_acteur("a2", "Critique"),
        &k,
        "tache:1",
        tache("A", "agent"),
    );
    assert!(e.de_la_carte().await.is_empty());
    // Assistant déplace : Critique est réveillé.
    e.ok("a1", "modifier_carte", json!({ "id": k, "etat": { "tache:2": tache("B", "agent"), "tache:3": tache("C", "agent") } })).await;
    let recus = e.de_la_carte().await;
    assert_eq!(recus.len(), 1, "un seul message pour les deux");
    assert!(
        recus[0].contains("Assistant a mis la tâche « B »") && recus[0].contains("« C »"),
        "{recus:?}"
    );
}

#[tokio::test]
async fn five_wakes_per_minute_then_the_human_is_told() {
    let e = env(two_agents()).await;
    let k = poser(
        &e,
        json!({ "modele": "kanban", "titre": "K", "parametres": colonnes("") }),
    )
    .await;
    for i in 0..6 {
        e.ecrire(
            &humain(),
            &k,
            &format!("tache:{i}"),
            tache(&format!("T{i}"), "agent"),
        );
    }
    assert_eq!(e.de_la_carte().await.len(), 5);
    assert_eq!(
        e.de_binome().await,
        [
            "La carte « K » a déjà réveillé des agents 5 fois en une minute : Assistant n'est pas prévenu de la tâche « T5 ». Déplace-la à nouveau plus tard."
        ]
    );
}

#[tokio::test]
async fn agents_moving_tasks_count_in_the_relay_limit() {
    let e = env_with(two_agents(), |s| {
        let mut r = s.settings().unwrap();
        r.relay_limit = 2;
        s.save_settings(&r).unwrap();
    })
    .await;
    let k = poser(
        &e,
        json!({ "modele": "kanban", "titre": "K", "parametres": colonnes("Critique") }),
    )
    .await;
    for i in 0..3 {
        e.ecrire(
            &agent_acteur("a1", "Assistant"),
            &k,
            &format!("tache:{i}"),
            tache("T", "agent"),
        );
    }
    assert_eq!(e.de_la_carte().await.len(), 2);
    assert!(e.de_binome().await[0].starts_with("Les agents ont échangé 2 messages sans toi"));
}

#[tokio::test]
async fn known_tasks_do_not_arrive_again_after_a_restart() {
    let e = env(two_agents()).await;
    let k = poser(
        &e,
        json!({ "modele": "kanban", "titre": "K", "parametres": colonnes("") }),
    )
    .await;
    e.ecrire(&humain(), &k, "tache:1", tache("A", "agent"));
    e.quiet().await;
    e.state.flush_all();

    // Un autre moteur rouvre le projet : modifier la tâche sur place ne
    // réveille personne, en faire arriver une autre si.
    let again = AppState::new(Store::open(e.data.path()).unwrap(), TOKEN);
    let room = again.room(&e.project).unwrap();
    let envois = || {
        let journal = again.store().journal(&e.project).unwrap();
        let tous = journal.recent_messages(100).unwrap();
        tous.iter()
            .filter(|m| m.author_id.starts_with("carte:"))
            .count()
    };
    assert_eq!(envois(), 1);
    let ecrire = |cle: &str, t: Value| {
        room.edit(&humain(), "état", |d| c::ecrire_etat(d, &k, cle, Some(&t)))
            .unwrap()
    };
    ecrire("tache:1", tache("A bis", "agent"));
    assert_eq!(envois(), 1);
    ecrire("tache:2", tache("B", "agent"));
    assert_eq!(envois(), 2);
}
