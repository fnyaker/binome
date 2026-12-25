//! Le bus d'événements des cartes (chantier 4b, `docs/cartes.md` § 12) : la
//! publication par une carte et par un agent, le routage par le WebSocket,
//! les portées, les schémas, la limite de débit, la dernière valeur (gardée
//! après un redémarrage), les outils MCP et les observations de sujet.
//! Toujours le faux harness de `chat.rs`.

use super::*;

impl Env {
    /// Une carte créée par `agent` sur `canevas` avec ce manifeste : son id.
    async fn carte_bus(&self, agent: &str, titre: &str, canevas: &str, manifeste: Value) -> String {
        let text = self
            .ok(
                agent,
                "creer_carte",
                json!({ "titre": titre, "html": "<p></p>", "canevas": canevas, "manifeste": manifeste }),
            )
            .await;
        second_word(&text)
    }

    /// Un sous-canevas : son id.
    async fn sous_canevas(&self, nom: &str) -> String {
        let text = self
            .ok("a1", "creer_sous_canevas", json!({ "nom": nom }))
            .await;
        text.split("(id ")
            .nth(1)
            .unwrap()
            .split(')')
            .next()
            .unwrap()
            .to_string()
    }

    fn url_carte(&self, carte: &str, rest: &str) -> String {
        format!(
            "http://{}/api/projects/{}/cartes/{carte}{rest}",
            self.host, self.project
        )
    }

    /// `binome.emettre` d'une carte : le statut et le corps.
    async fn emettre(&self, carte: &str, body: Value) -> (u16, String) {
        let res = http()
            .post(self.url_carte(carte, "/emettre"))
            .header("x-binome-token", TOKEN)
            .json(&body)
            .send()
            .await
            .unwrap();
        (res.status().as_u16(), res.text().await.unwrap())
    }

    /// `binome.ecouter` d'une carte : le statut et le corps.
    async fn ecouter(&self, carte: &str, sujet: &str) -> (u16, String) {
        let res = http()
            .get(self.url_carte(carte, "/ecouter"))
            .query(&[("sujet", sujet)])
            .header("x-binome-token", TOKEN)
            .send()
            .await
            .unwrap();
        (res.status().as_u16(), res.text().await.unwrap())
    }

    /// Les erreurs que le moteur garde pour une carte (`erreurs_carte`).
    async fn erreurs(&self, carte: &str) -> String {
        self.ok("a1", "erreurs_carte", json!({ "id": carte })).await
    }
}

fn is_bus(v: &Value) -> bool {
    v["type"] == "bus"
}

fn json_of(body: &str) -> Value {
    serde_json::from_str(body).unwrap_or_else(|_| panic!("pas du JSON : {body}"))
}

#[tokio::test]
async fn a_card_drives_a_card_of_another_canvas_with_the_project_scope() {
    let e = env(two_agents()).await;
    let elec = e.sous_canevas("Électronique").await;
    let firm = e.sous_canevas("Firmware").await;
    let curseur = e
        .carte_bus("a1", "Curseur", &elec, json!({ "publie": ["curseur"] }))
        .await;
    let ici = e
        .carte_bus("a1", "Voisine", &elec, json!({ "ecoute": ["curseur"] }))
        .await;
    let graphique = e
        .carte_bus("a1", "Graphique", &firm, json!({ "ecoute": ["curseur"] }))
        .await;
    let mut c = e.join("Maître").await;

    // Portée projet : les deux cartes qui écoutent la reçoivent.
    let (status, body) = e
        .emettre(
            &curseur,
            json!({ "sujet": "curseur", "donnees": { "valeur": 3 }, "portee": "projet" }),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    let publie = json_of(&body);
    let msg = c.expect("événement", is_bus).await;
    assert_eq!(msg["evenement"], publie);
    assert_eq!(msg["evenement"]["sujet"], "curseur");
    assert_eq!(msg["evenement"]["donnees"], json!({ "valeur": 3 }));
    assert_eq!(
        msg["evenement"]["de"],
        json!({ "id": format!("carte:{curseur}"), "nom": "carte « Curseur »" })
    );
    assert_eq!(msg["evenement"]["portee"], "projet");
    assert!(msg["evenement"].get("canevas").is_none());
    let mut attendues = vec![ici.clone(), graphique.clone()];
    attendues.sort();
    assert_eq!(msg["cartes"], json!(attendues));

    // Portée canevas (le défaut) : la voisine seulement.
    e.emettre(&curseur, json!({ "sujet": "curseur", "donnees": 4 }))
        .await;
    let msg = c.expect("événement du canevas", is_bus).await;
    assert_eq!(msg["evenement"]["portee"], "canevas");
    assert_eq!(msg["evenement"]["canevas"], elec);
    assert_eq!(msg["cartes"], json!([ici]));
    assert!(
        msg["evenement"]["horodatage"].as_u64() > publie["horodatage"].as_u64(),
        "l'horloge avance"
    );

    // Un id de canevas : le graphique seulement.
    e.emettre(
        &curseur,
        json!({ "sujet": "curseur", "donnees": 5, "portee": firm }),
    )
    .await;
    let msg = c.expect("événement vers Firmware", is_bus).await;
    assert_eq!(msg["evenement"]["canevas"], firm);
    assert_eq!(msg["cartes"], json!([graphique]));
    let (status, body) = e
        .emettre(
            &curseur,
            json!({ "sujet": "curseur", "donnees": 1, "portee": "absent" }),
        )
        .await;
    assert_eq!(
        (status, body.as_str()),
        (400, "Canevas introuvable : « absent ».")
    );

    // La dernière valeur que chaque carte voit, d'après sa portée.
    let derniere = |body: String| json_of(&body)["derniere"]["donnees"].clone();
    let (status, body) = e.ecouter(&graphique, "curseur").await;
    assert_eq!(status, 200);
    assert_eq!(derniere(body), json!(5));
    assert_eq!(derniere(e.ecouter(&ici, "curseur").await.1), json!(4));
    // Une carte qui n'écoute pas ce sujet.
    let (status, body) = e.ecouter(&curseur, "curseur").await;
    assert_eq!(
        (status, body.as_str()),
        (
            403,
            "La carte n'écoute pas « curseur » : ajoute-le à manifeste.ecoute."
        )
    );
    // Rien encore sur un sujet écouté : null.
    let muet = e
        .carte_bus("a1", "Muette", &firm, json!({ "ecoute": ["autre"] }))
        .await;
    assert_eq!(
        json_of(&e.ecouter(&muet, "autre").await.1),
        json!({ "derniere": null })
    );
    assert_eq!(e.ecouter("absente", "x").await.0, 404);
}

#[tokio::test]
async fn a_card_publishes_only_what_its_manifest_declares_and_the_creator_hears_of_it() {
    let e = env(two_agents()).await;
    let carte = e
        .carte_bus("a1", "Curseur", "root", json!({ "publie": ["a"] }))
        .await;
    let (status, body) = e
        .emettre(&carte, json!({ "sujet": "b", "donnees": 1 }))
        .await;
    assert_eq!(
        (status, body.as_str()),
        (
            403,
            "La carte n'a pas le droit de publier « b » : ajoute-le à manifeste.publie."
        )
    );
    let (status, body) = e
        .emettre(&carte, json!({ "sujet": "deux mots", "donnees": 1 }))
        .await;
    assert_eq!(status, 400);
    assert!(body.starts_with("Un sujet s'écrit sans espace"), "{body}");
    assert_eq!(e.emettre("absente", json!({ "sujet": "a" })).await.0, 404);
    // Le refus est une erreur de la carte : rangée, et l'agent créateur prévenu.
    let erreurs = e.erreurs(&carte).await;
    assert!(
        erreurs.contains("- bus : La carte n'a pas le droit de publier « b »"),
        "{erreurs}"
    );
    let h = e
        .wait_history("message au créateur", |h| {
            texts(h, "Binome")
                .iter()
                .any(|t| t.starts_with("@Assistant La carte « Curseur »"))
        })
        .await;
    let texte = texts(&h, "Binome")
        .into_iter()
        .find(|t| t.starts_with("@Assistant La carte"))
        .unwrap();
    assert_eq!(
        texte,
        format!(
            "@Assistant La carte « Curseur » ({carte}) a une erreur : La carte n'a pas le droit de publier « b » : ajoute-le à manifeste.publie. (bus). Lis le détail avec erreurs_carte et corrige-la avec modifier_carte."
        )
    );
    // Sans donnée : null.
    let (status, body) = e.emettre(&carte, json!({ "sujet": "a" })).await;
    assert_eq!(status, 200);
    assert_eq!(json_of(&body)["donnees"], Value::Null);
}

#[tokio::test]
async fn data_that_breaks_a_schema_is_refused_and_reported() {
    let e = env(two_agents()).await;
    let schema = json!({ "type": "object", "properties": { "valeur": { "type": "number" } }, "required": ["valeur"] });
    let curseur = e
        .carte_bus(
            "a1",
            "Curseur",
            "root",
            json!({ "publie": { "curseur": schema } }),
        )
        .await;
    let petit = json!({ "type": "object", "properties": { "valeur": { "maximum": 10 } } });
    let jauge = e
        .carte_bus(
            "a2",
            "Jauge",
            "root",
            json!({ "ecoute": { "curseur": petit } }),
        )
        .await;
    let (status, body) = e
        .emettre(
            &curseur,
            json!({ "sujet": "curseur", "donnees": { "valeur": "a" } }),
        )
        .await;
    assert_eq!(status, 400);
    assert_eq!(
        body,
        format!(
            "Donnée refusée pour « curseur » : elle ne respecte pas le schéma de la carte « Curseur » ({curseur}, manifeste.publie) à /valeur : doit être de type number."
        )
    );
    let (status, body) = e
        .emettre(
            &curseur,
            json!({ "sujet": "curseur", "donnees": { "valeur": 11 } }),
        )
        .await;
    assert_eq!(status, 400);
    assert!(
        body.contains(&format!(
            "la carte « Jauge » ({jauge}, manifeste.ecoute) à /valeur : doit valoir au plus 10"
        )),
        "{body}"
    );
    let erreurs = e.erreurs(&curseur).await;
    assert!(
        erreurs.contains("- bus : Donnée refusée pour « curseur »"),
        "{erreurs}"
    );
    // Rien n'a été gardé : la jauge ne voit aucune valeur.
    assert_eq!(
        json_of(&e.ecouter(&jauge, "curseur").await.1),
        json!({ "derniere": null })
    );
    // Un agent passe par les mêmes schémas ; l'erreur lui revient.
    let err = e
        .fails(
            "a1",
            "publier_evenement",
            json!({ "sujet": "curseur", "donnees": { "valeur": 12 } }),
        )
        .await;
    assert!(err.starts_with("Donnée refusée pour « curseur »"), "{err}");
    e.ok(
        "a1",
        "publier_evenement",
        json!({ "sujet": "curseur", "donnees": { "valeur": 2 } }),
    )
    .await;
    assert_eq!(
        json_of(&e.ecouter(&jauge, "curseur").await.1)["derniere"]["donnees"],
        json!({ "valeur": 2 })
    );
}

/// `n` appels en moins d'une seconde, la fenêtre de la limite. Sur une machine
/// chargée ils débordent parfois : la mesure ne dit alors rien, on recommence.
async fn rafale<T, F: Future<Output = T>>(n: usize, appel: impl Fn() -> F) -> Vec<T> {
    for _ in 0..10 {
        let debut = std::time::Instant::now();
        let mut out = Vec::new();
        for _ in 0..n {
            out.push(appel().await);
        }
        if debut.elapsed() < Duration::from_secs(1) {
            return out;
        }
        tokio::time::sleep(Duration::from_millis(1100)).await;
    }
    panic!("machine trop lente pour {n} appels en une seconde");
}

#[tokio::test]
async fn the_rate_of_a_card_is_limited_by_the_setting_of_its_creator() {
    let e = env(two_agents()).await;
    let mut critique = agent("a2", "Critique");
    critique["busRate"] = json!(2);
    let res = e
        .put_project(json!({ "agents": [agent("a1", "Assistant"), critique], "busRate": 3 }))
        .await;
    assert_eq!(res.status(), 200);
    let a = e
        .carte_bus("a1", "A", "root", json!({ "publie": ["x"] }))
        .await;
    let b = e
        .carte_bus("a2", "B", "root", json!({ "publie": ["x"] }))
        .await;
    let trop = |n| (429, format!("Trop d'événements : {n} par seconde au plus."));
    let emis = |carte: &str| {
        let (e, carte) = (&e, carte.to_string());
        rafale(4, move || {
            let carte = carte.clone();
            async move {
                let (statut, corps) = e.emettre(&carte, json!({ "sujet": "x" })).await;
                (statut, if statut == 200 { String::new() } else { corps })
            }
        })
    };
    let ok = || (200, String::new());
    assert_eq!(emis(&a).await, [ok(), ok(), ok(), trop(3)], "3 : le projet");
    assert_eq!(
        emis(&b).await,
        [ok(), ok(), trop(2), trop(2)],
        "2 : l'agent créateur"
    );
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert_eq!(
        e.emettre(&b, json!({ "sujet": "x" })).await.0,
        200,
        "une seconde après"
    );
    // Un agent a sa propre limite.
    let publies = rafale(4, || async {
        let (texte, erreur) = e
            .tool("a1", "publier_evenement", json!({ "sujet": "y" }))
            .await;
        erreur.then_some(texte)
    })
    .await;
    assert_eq!(publies, [None, None, None, Some(trop(3).1)]);
    // Hors bornes : refusé.
    let res = e
        .put_project(json!({ "agents": two_agents(), "busRate": 0 }))
        .await;
    assert_eq!(res.status(), 400);
}

#[tokio::test]
async fn agents_publish_read_and_list_the_topics() {
    let e = env(two_agents()).await;
    let firm = e.sous_canevas("Firmware").await;
    let graphique = e
        .carte_bus(
            "a1",
            "Graphique",
            &firm,
            json!({ "ecoute": { "curseur": { "type": "number" } } }),
        )
        .await;
    let curseur = e
        .carte_bus(
            "a1",
            "Curseur",
            "root",
            json!({ "publie": ["curseur"], "ecoute": ["autre"] }),
        )
        .await;
    assert_eq!(
        e.ok("a2", "lire_evenements", json!({})).await,
        "(aucun événement)"
    );
    let mut c = e.join("Maître").await;
    let text = e
        .ok(
            "a2",
            "publier_evenement",
            json!({ "sujet": "curseur", "donnees": 7 }),
        )
        .await;
    let msg = c.expect("événement de l'agent", is_bus).await;
    let h = msg["evenement"]["horodatage"].as_u64().unwrap();
    assert_eq!(
        text,
        format!("Événement « curseur » publié (projet, horodatage {h}) : 1 carte le reçoit.")
    );
    assert_eq!(
        msg["evenement"]["de"],
        json!({ "id": "a2", "nom": "Critique" })
    );
    assert_eq!(msg["cartes"], json!([graphique]));
    // Vers un canevas, par son nom.
    let text = e
        .ok(
            "a1",
            "publier_evenement",
            json!({ "sujet": "autre", "donnees": { "a": 1 }, "portee": "Firmware" }),
        )
        .await;
    let h2 = c.expect("deuxième", is_bus).await["evenement"]["horodatage"]
        .as_u64()
        .unwrap();
    assert_eq!(
        text,
        format!(
            "Événement « autre » publié (canevas « Firmware », horodatage {h2}) : aucune carte ne le reçoit."
        )
    );
    assert_eq!(
        e.fails(
            "a1",
            "publier_evenement",
            json!({ "sujet": "x", "portee": "canevas" })
        )
        .await,
        "Un agent n'a pas de canevas : donne la portée projet, ou l'id ou le nom d'un canevas."
    );
    assert!(
        e.fails(
            "a1",
            "publier_evenement",
            json!({ "sujet": "x", "portee": "Nulle part" })
        )
        .await
        .starts_with("Canevas introuvable : « Nulle part »")
    );
    assert_eq!(
        e.fails("a1", "publier_evenement", json!({})).await,
        "Argument « sujet » manquant ou invalide (texte attendu)."
    );

    // Lire : tout, par sujet, depuis un horodatage, un nombre.
    let tout = e.ok("a1", "lire_evenements", json!({})).await;
    assert_eq!(
        tout,
        format!(
            "- {h} · curseur · projet · de Critique : 7\n- {h2} · autre · canevas « Firmware » · de Assistant : {{\"a\":1}}"
        )
    );
    assert_eq!(
        e.ok("a1", "lire_evenements", json!({ "sujet": "autre" }))
            .await,
        format!("- {h2} · autre · canevas « Firmware » · de Assistant : {{\"a\":1}}")
    );
    assert_eq!(
        e.ok("a1", "lire_evenements", json!({ "depuis": h })).await,
        format!("- {h2} · autre · canevas « Firmware » · de Assistant : {{\"a\":1}}")
    );
    assert_eq!(
        e.ok("a1", "lire_evenements", json!({ "nombre": 1 })).await,
        format!("- {h2} · autre · canevas « Firmware » · de Assistant : {{\"a\":1}}")
    );
    assert_eq!(
        e.fails("a1", "lire_evenements", json!({ "depuis": "hier" }))
            .await,
        "Argument « depuis » invalide (un horodatage en millisecondes, entier, attendu)."
    );
    assert_eq!(
        e.fails("a1", "lire_evenements", json!({ "nombre": 0 }))
            .await,
        "Argument « nombre » invalide : de 1 à 100."
    );
    // Une longue donnée est coupée.
    e.ok(
        "a1",
        "publier_evenement",
        json!({ "sujet": "long", "donnees": "a".repeat(600) }),
    )
    .await;
    let long = e
        .ok("a1", "lire_evenements", json!({ "sujet": "long" }))
        .await;
    assert!(long.ends_with(&format!("\"{}…", "a".repeat(499))), "{long}");

    // Lister : qui publie, qui écoute, les schémas, les dernières valeurs.
    let sujets = e.ok("a1", "lister_sujets", json!({})).await;
    assert_eq!(
        sujets,
        format!(
            "- autre\n  écouté par : carte « Curseur » ({curseur})\n  dernière valeur (canevas « Firmware », horodatage {h2}, de Assistant) : {{\"a\":1}}\n\
             - curseur\n  publié par : carte « Curseur » ({curseur})\n  écouté par : carte « Graphique » ({graphique}, avec schéma)\n  dernière valeur (projet, horodatage {h}, de Critique) : 7\n\
             - long\n  dernière valeur (projet, horodatage {}, de Assistant) : \"{}…",
            e.state.room(&e.project).unwrap().bus_horloge(),
            "a".repeat(499)
        )
    );
}

#[tokio::test]
async fn an_empty_project_has_no_topic_and_an_archived_one_publishes_nothing() {
    let e = env(two_agents()).await;
    assert_eq!(
        e.ok("a1", "lister_sujets", json!({})).await,
        "(aucun sujet)"
    );
    let res = e
        .put_project(json!({ "agents": two_agents(), "archived": true }))
        .await;
    assert_eq!(res.status(), 200);
    assert_eq!(
        e.fails("a1", "publier_evenement", json!({ "sujet": "x" }))
            .await,
        "Le projet est archivé : il est en lecture seule pour les agents."
    );
    // Lire reste permis.
    assert_eq!(
        e.ok("a1", "lire_evenements", json!({})).await,
        "(aucun événement)"
    );
}

#[tokio::test]
async fn the_last_value_survives_a_restart_of_the_engine() {
    let e = env(two_agents()).await;
    let ecoute = e
        .carte_bus("a1", "Graphique", "root", json!({ "ecoute": ["curseur"] }))
        .await;
    e.ok(
        "a1",
        "publier_evenement",
        json!({ "sujet": "curseur", "donnees": 9 }),
    )
    .await;
    e.quiet().await;
    e.state.flush_all();
    let avant = e.state.room(&e.project).unwrap().bus_horloge();

    // Un autre moteur rouvre le projet.
    let again = AppState::new(Store::open(e.data.path()).unwrap(), TOKEN);
    let room = again.room(&e.project).unwrap();
    assert_eq!(
        room.bus_horloge(),
        avant,
        "l'horloge repart de la dernière valeur"
    );
    let derniere = room.bus_derniere(&ecoute, "curseur").unwrap().unwrap();
    assert_eq!(derniere.donnees, json!(9));
    assert_eq!(derniere.horodatage, avant);
}

#[tokio::test]
async fn an_agent_observes_a_topic_and_hears_when_it_is_published() {
    let e = env(two_agents()).await;
    let curseur = e
        .carte_bus("a2", "Curseur", "root", json!({ "publie": ["curseur"] }))
        .await;
    // Un événement d'avant l'observation ne compte pas.
    e.emettre(
        &curseur,
        json!({ "sujet": "curseur", "donnees": 0, "portee": "projet" }),
    )
    .await;
    let text = e
        .ok(
            "a1",
            "observer_element",
            json!({ "sujet": "curseur", "action": "notifier", "consigne": "Recalcule.", "delai": 0.3 }),
        )
        .await;
    let obs = text
        .split("(observation ")
        .nth(1)
        .unwrap()
        .split(')')
        .next()
        .unwrap()
        .to_string();
    assert_eq!(
        text,
        format!(
            "Tu observes le sujet « curseur » (observation {obs}) : tu recevras un message quand il sera publié (délai : 0,3 s)."
        )
    );
    let stored = e.doc(|d| binome_core::observations::get(d, &obs).unwrap());
    assert_eq!(stored.sujet.as_deref(), Some("curseur"));
    assert_eq!((stored.element, stored.canvas), (None, None));
    let point = e.state.room(&e.project).unwrap().bus_horloge();

    let mut c = e.join("Maître").await;
    // Une rafale : un seul message, après le calme.
    for v in 1..=3 {
        e.emettre(
            &curseur,
            json!({ "sujet": "curseur", "donnees": v, "portee": "projet" }),
        )
        .await;
    }
    // Un autre sujet ne compte pas.
    e.ok("a2", "publier_evenement", json!({ "sujet": "autre" }))
        .await;
    let msg = c
        .expect("observation du sujet", |v| {
            v["type"] == "message"
                && v["message"]["text"]
                    .as_str()
                    .is_some_and(|t| t.starts_with("@Assistant Observation"))
        })
        .await;
    let texte = msg["message"]["text"].as_str().unwrap().to_string();
    let h = texte
        .split("horodatage ")
        .nth(1)
        .unwrap()
        .split(')')
        .next()
        .unwrap()
        .to_string();
    assert_eq!(
        texte,
        format!(
            "@Assistant Observation {obs} : le sujet « curseur » a reçu 3 événements.\n\n\
             Le dernier, de carte « Curseur » (projet, horodatage {h}) :\n3\n\n\
             Consigne : Recalcule.\n\n\
             Lis-les avec lire_evenements (sujet « curseur », depuis {point})."
        ),
    );
    assert!(point > 0, "{point}");
    c.expect("réponse", is_message("Assistant", "done")).await;
    e.quiet().await;
    // Le déclenchement suivant repart du dernier événement envoyé.
    e.emettre(
        &curseur,
        json!({ "sujet": "curseur", "donnees": 4, "portee": "projet" }),
    )
    .await;
    let msg = c
        .expect("deuxième observation", |v| {
            v["type"] == "message"
                && v["message"]["text"]
                    .as_str()
                    .is_some_and(|t| t.starts_with("@Assistant Observation"))
        })
        .await;
    let texte = msg["message"]["text"].as_str().unwrap();
    assert!(
        texte.contains("a reçu un événement.\n\n") && texte.ends_with(&format!("depuis {h}).")),
        "{texte}"
    );
    c.expect("réponse", is_message("Assistant", "done")).await;
    e.quiet().await;
    // Listée, et retirée par son sujet.
    let list = e.ok("a2", "lister_observations", json!({})).await;
    assert_eq!(
        list,
        format!(
            "- {obs} : le sujet « curseur », par Assistant → notifier, délai 0,3 s, consigne : « Recalcule. »"
        )
    );
    assert_eq!(
        e.ok("a1", "ne_plus_observer", json!({ "id": "curseur" }))
            .await,
        format!("Observation {obs} retirée.")
    );
    assert_eq!(
        e.fails(
            "a1",
            "observer_element",
            json!({ "sujet": "a", "id": "b", "action": "notifier" })
        )
        .await,
        "Donne id (un élément), canevas ou sujet : un seul des trois."
    );
    assert!(
        e.fails(
            "a1",
            "observer_element",
            json!({ "sujet": "deux mots", "action": "notifier" })
        )
        .await
        .starts_with("Un sujet s'écrit sans espace")
    );
}

#[tokio::test]
async fn a_topic_observation_can_send_a_subagent() {
    let mut ouvrier = agent("a2", "Ouvrier");
    ouvrier["duplicable"] = json!(true);
    let e = env(vec![agent("a1", "Assistant"), ouvrier]).await;
    let text = e
        .ok(
            "a1",
            "observer_element",
            json!({ "sujet": "mesure", "action": "sous_agent", "base": "Ouvrier", "delai": 0.2 }),
        )
        .await;
    assert!(
        text.ends_with(
            ") : un sous-agent copie de « Ouvrier » sera créé quand il sera publié (délai : 0,2 s)."
        ),
        "{text}"
    );
    let obs = text
        .split("(observation ")
        .nth(1)
        .unwrap()
        .split(')')
        .next()
        .unwrap()
        .to_string();
    let point = e.state.room(&e.project).unwrap().bus_horloge();
    let mut c = e.join("Maître").await;
    e.ok(
        "a1",
        "publier_evenement",
        json!({ "sujet": "mesure", "donnees": 1 }),
    )
    .await;
    let mission = c
        .expect("mission", |v| {
            v["type"] == "message" && v["message"]["channel"] != "fil"
        })
        .await;
    let h = e.state.room(&e.project).unwrap().bus_horloge();
    assert_eq!(
        mission["message"]["text"],
        format!(
            "Regarde ces événements.\n\n\
             Le sujet « mesure » a reçu un événement (observation {obs} de Assistant).\n\n\
             Le dernier, de Assistant (projet, horodatage {h}) :\n1\n\n\
             Lis-les avec lire_evenements (sujet « mesure », depuis {point}).\n\n\
             Rends compte à Assistant avec ecrire dans ce canal."
        )
    );
    e.quiet().await;
}
