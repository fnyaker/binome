//! Les flux aux limites : ce qui ne doit pas partir, la file, ce qu'arrêter
//! touche ou laisse, ce que le fil en dit, le redémarrage de Binome.

use super::*;
use binome_store::heritage::ApprovalMode;

/// Le temps que l'éditeur se calme et que la salle guette les flux.
const GUET: Duration = Duration::from_millis(600);
/// Plus long que le délai d'observation réglé par [`Env::regler_flux`].
const APRES: Duration = Duration::from_millis(500);

impl Env {
    /// Un flux à la fois, et un délai d'observation court.
    fn regler_flux(&self, f: impl FnOnce(&mut binome_store::Settings)) {
        let store = self.state.store();
        let mut s = store.settings().unwrap();
        s.observation_delay = 100;
        f(&mut s);
        store.save_settings(&s).unwrap();
    }

    fn poser_note(&self, canevas: &str, texte: &str) -> String {
        self.salle()
            .edit(&humain(), "note", |d| {
                ops::create_note(d, canevas, 0.0, 0.0, texte)
            })
            .unwrap()
    }

    fn ecrire_note(&self, id: &str, texte: &str) {
        self.salle()
            .edit(&humain(), "note", |d| ops::set_element_text(d, id, texte))
            .unwrap();
    }

    /// Les exécutions connues d'un flux, finies ou non.
    async fn connues(&self, flux: &str) -> Vec<Value> {
        let chemin = format!("flux/executions?flux={flux}");
        let l = self.flux_api("GET", &chemin, Value::Null).await.1;
        l.as_array().unwrap().clone()
    }

    async fn une_execution(&self, flux: &str) -> String {
        for _ in 0..200 {
            if let Some(x) = self.connues(flux).await.first() {
                return x["id"].as_str().unwrap().to_string();
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("{flux} n'est pas parti");
    }

    async fn arreter(&self, execution: &str) {
        let chemin = format!("flux/executions/{execution}/arreter");
        assert_eq!(self.flux_api("POST", &chemin, json!({})).await.0, 204);
    }

    async fn publier(&self, sujet: &str) {
        let donnees = json!({ "sujet": sujet, "donnees": {} });
        self.ok("a1", "publier_evenement", donnees).await;
    }
}

/// Un flux d'une étape, avec un déclencheur.
fn quand(nom: &str, declencheur: Value, etape: Value) -> Value {
    suite(nom, json!({ "declencheurs": [declencheur] }), vec![etape])
}

fn sur(sujet: &str) -> Value {
    json!({ "genre": "evenement", "sujet": sujet })
}

fn dort(nom: &str) -> Value {
    etape(nom, "script", json!({ "code": "sleep 300" }))
}

fn demande(nom: &str, agent: &str, consigne: &str) -> Value {
    etape(
        nom,
        "agent",
        json!({ "agent": agent, "consigne": consigne }),
    )
}

fn refus(texte: &str) -> Value {
    etape(
        "Refus",
        "resultat",
        json!({ "refus": true, "valeur": texte }),
    )
}

#[tokio::test]
async fn the_conversation_says_what_a_flow_answers_and_what_failed() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    e.flux(quand(
        "Non",
        json!({ "genre": "commande" }),
        refus("pas ça"),
    ));
    e.flux(quand(
        "Panne",
        sur("projet/panne"),
        etape("Casse", "script", json!({ "code": "exit 3" })),
    ));
    let bon = e.flux(quand("Bon", sur("projet/bon"), resultat("bien")));
    c.say("/non").await;
    let r = c
        .expect("refus", |v| v["message"]["authorName"] == "Flux « Non »")
        .await;
    assert_eq!(r["message"]["text"], "Refusé : pas ça");
    assert_eq!(r["message"]["channel"], "fil");
    // D'un canal qui n'existe pas, la réponse vient dans le fil.
    c.say_in("inconnu", "/non").await;
    let r = c
        .expect("refus", |v| v["message"]["authorName"] == "Flux « Non »")
        .await;
    assert_eq!(r["message"]["channel"], "fil");
    tokio::time::sleep(GUET).await;
    e.publier("projet/bon").await;
    e.executions(&bon, 1).await;
    e.publier("projet/panne").await;
    e.wait_history("la panne est dite", |h| !texts(h, "Binome").is_empty())
        .await;
    let h = e.quiet().await;
    assert_eq!(
        texts(&h, "Maître"),
        ["/non"],
        "la commande reste dans le fil"
    );
    let dits = texts(&h, "Binome");
    assert_eq!(dits.len(), 1, "{dits:?}");
    assert!(
        dits[0].starts_with("Le flux « Panne » a échoué. « Casse »"),
        "{dits:?}"
    );
}

#[tokio::test]
async fn a_change_starts_only_the_flows_in_service_that_wait_for_it() {
    let e = env(two_agents()).await;
    e.regler_flux(|_| {});
    let note = e.poser_note("root", "a");
    let canevas = e
        .salle()
        .edit(&humain(), "canevas", |d| {
            ops::create_subcanvas(d, "root", "Ailleurs", 0.0, 0.0)
        })
        .unwrap()
        .0;
    let element = |nom: &str, id: &str| {
        let d = json!({ "genre": "element", "element": id });
        e.flux(quand(nom, d, resultat("{{ entree.texte }}")))
    };
    let dedans = element("Dedans", &canevas);
    let elle = element("Elle", &note);
    let eteint = element("Éteint", &note);
    let a_valider = element("Écrit par un agent", &note);
    e.salle()
        .edit(&humain(), "flux", |d| {
            let binome_core::loro::ValueOrContainer::Container(binome_core::loro::Container::Map(
                m,
            )) = d.get_map("flux").get(&eteint).unwrap()
            else {
                panic!("flux")
            };
            m.insert("actif", false)?;
            doc::signer(d, &a_valider, Some(("a1", "Assistant")), true)
        })
        .unwrap();
    tokio::time::sleep(GUET).await;
    // Déplacer n'est pas changer.
    e.salle()
        .edit(&humain(), "déplacement", |d| {
            ops::move_element(d, &note, 5.0, 5.0)
        })
        .unwrap();
    tokio::time::sleep(APRES).await;
    assert_eq!(e.connues(&elle).await.len(), 0);
    e.ecrire_note(&note, "b");
    assert_eq!(e.executions(&elle, 1).await[0]["sortie"], "b");
    e.ecrire_note(&note, "c");
    e.executions(&elle, 2).await;
    e.poser_note(&canevas, "dans le canevas");
    let r = e.executions(&dedans, 1).await;
    assert_eq!(r[0]["sortie"], "dans le canevas");
    assert_eq!(r.len(), 1, "{r:#?}");
    assert_eq!(e.connues(&eteint).await.len(), 0);
    assert_eq!(e.connues(&a_valider).await.len(), 0);
    // Il attend l'humain ; on ne le dit qu'une fois.
    assert_eq!(
        texts(&e.quiet().await, "Binome"),
        [
            "Le flux « Écrit par un agent », écrit par Assistant, devait partir : valide-le d'abord dans la carte « Flux »."
        ]
    );
    // Après un arrêt d'urgence, rien ne part, et rien ne le répète.
    e.state.emergency_stop(Some(&e.project)).await;
    e.ecrire_note(&note, "d");
    tokio::time::sleep(APRES).await;
    assert_eq!(e.connues(&elle).await.len(), 2);
    let dits = texts(&e.quiet().await, "Binome");
    assert_eq!(dits.len(), 2, "l'avis d'avant et l'arrêt : {dits:?}");
    // Lancer un flux à la main remet tout en marche.
    let x = e.lancer(&dedans, json!({})).await;
    e.fini(&x).await;
    e.ecrire_note(&note, "e");
    assert_eq!(e.executions(&elle, 3).await[0]["sortie"], "e");
}

#[tokio::test]
async fn a_change_waits_once_in_the_queue_and_the_queue_has_an_end() {
    let e = env(two_agents()).await;
    e.regler_flux(|s| s.flow_limit = 1);
    let note = e.poser_note("root", "a");
    let lent = e.flux(suite("Lent", json!({}), vec![dort("Dort")]));
    let autre = e.flux(suite("Autre", json!({}), vec![resultat("ok")]));
    let elle = e.flux(quand(
        "Elle",
        json!({ "genre": "element", "element": note }),
        resultat("ok"),
    ));
    let fichier = e.flux(quand(
        "Fichier",
        json!({ "genre": "fichier", "motif": "x*.txt" }),
        resultat("ok"),
    ));
    tokio::time::sleep(GUET).await;
    let un = e.lancer(&lent, json!({})).await;
    e.recit_ou(&un, "en cours", |r| r["etat"] == "en-cours")
        .await;
    e.lancer(&autre, json!({})).await;
    // Un autre flux qui attend ou qui tourne n'empêche pas celui-ci.
    e.ecrire_note(&note, "b");
    let x = e.une_execution(&elle).await;
    assert_eq!(e.recit(&x).await["etat"], "attente");
    e.ecrire_note(&note, "c");
    tokio::time::sleep(APRES).await;
    assert_eq!(e.connues(&elle).await.len(), 1, "il attend déjà");
    e.ecrire_fichier("x1.txt", "x");
    e.une_execution(&fichier).await;
    // Ce que quelqu'un attend passe tout de suite.
    let noeud = e.salle().read(|d| {
        let f = doc::trouver(d, &autre).unwrap().flux;
        f.nomme("Résultat").unwrap().id.clone()
    });
    let essai = format!("flux/{autre}/etapes/{noeud}/essayer");
    let (statut, r) = e.flux_api("POST", &essai, json!({})).await;
    assert_eq!(statut, 200, "{r}");
    let r = e.fini(r["execution"].as_str().unwrap()).await;
    assert_eq!(r["etat"], "reussie");
    // Trois attendent ; à cinquante, on refuse.
    for _ in 3..50 {
        e.lancer(&autre, json!({})).await;
    }
    let (statut, r) = e
        .flux_api("POST", &format!("flux/{autre}/lancer"), json!({}))
        .await;
    assert_eq!(
        (statut, r),
        (409, json!("50 flux attendent déjà leur tour."))
    );
    assert_eq!(e.flux_api("POST", &essai, json!({})).await.0, 200);
    // Une interface qui arrive reçoit les exécutions, sans les essais.
    let v = e.join("Tard").await.flux;
    assert_eq!(v["complet"], true);
    let genres: Vec<&Value> = v["executions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| &x["origine"]["genre"])
        .collect();
    assert!(genres.contains(&&json!("main")), "{genres:?}");
    assert!(!genres.contains(&&json!("essai")), "{genres:?}");
}

#[tokio::test]
async fn stopping_an_agent_stops_its_review_only_and_a_flow_answer_is_not_reviewed() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let relire = |nom: &str, agent: &str, geste: Value| {
        let d = json!({ "genre": "fin_de_tour", "agent": agent });
        e.flux(quand(nom, d, geste))
    };
    let casse = etape("Casse", "script", json!({ "code": "exit 3" }));
    let panne = relire("Panne", "Critique", casse);
    // La réponse à une étape de flux ne va qu'au flux.
    let r = e
        .mener(
            suite(
                "Relais",
                json!({}),
                vec![demande("Dit", "Critique", "dis:oui")],
            ),
            json!({}),
        )
        .await;
    assert_eq!(r["sortie"], "oui");
    e.quiet().await;
    assert_eq!(e.connues(&panne).await.len(), 0);
    // Une relecture qui échoue se dit, et la réponse reste.
    c.say("@Critique non").await;
    e.executions(&panne, 1).await;
    let h = e.quiet().await;
    assert_eq!(texts(&h, "Critique").len(), 2, "{h}");
    let dits = texts(&h, "Binome");
    assert!(
        dits[0].starts_with(
            "La réponse de Critique n'a pas été relue par le flux « Panne ». « Casse »"
        ),
        "{dits:?}"
    );
    let un = relire("Un", "Assistant", dort("Dort"));
    let deux = relire("Deux", "Critique", dort("Dort"));
    c.say("dis:a").await;
    c.say("@Critique b").await;
    let (un, deux) = (e.une_execution(&un).await, e.une_execution(&deux).await);
    c.send(json!({ "type": "stop", "agentId": "a1" })).await;
    assert_eq!(e.fini(&un).await["etat"], "arretee");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(e.recit(&deux).await["etat"], "en-cours");
    c.send(json!({ "type": "stop" })).await;
    assert_eq!(e.fini(&deux).await["etat"], "arretee");
}

#[tokio::test]
async fn a_stopped_flow_leaves_the_agent_to_the_others() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let flux = |nom: &str, consigne: &str| {
        e.flux(suite(
            nom,
            json!({}),
            vec![demande("Dit", "Critique", consigne)],
        ))
    };
    let (long, court) = (flux("Long", "sois lent"), flux("Court", "dis:court"));
    let long = e.lancer(&long, json!({})).await;
    c.expect("premier point", |v| v["type"] == "chunk").await;
    // Un autre flux ne l'attend pas : il a son fil.
    let court = e.lancer(&court, json!({})).await;
    assert_eq!(e.fini(&court).await["sortie"], "court");
    c.expect("réponse au flux", is_message("Critique", "done"))
        .await;
    assert_eq!(e.recit(&long).await["etat"], "en-cours");
    // Dans le fil du flux, l'humain attend son tour ; arrêté, il lui laisse la
    // place.
    let ou = e.history().await["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["name"] == "Flux · Long")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    c.say_in(&ou, "humain").await;
    c.expect("message remis", |v| v["message"]["authorName"] == "Maître")
        .await;
    e.arreter(&long).await;
    let r = c.expect("réponse", is_message("Critique", "done")).await;
    let dit = r["message"]["text"].as_str().unwrap();
    assert!(dit.contains("humain"), "{dit}");
    let h = e.quiet().await;
    assert_eq!(texts(&h, "Critique").len(), 3, "{h}");
}

#[tokio::test]
async fn a_step_that_waited_too_long_does_not_interrupt_its_neighbour() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let mut tard = demande("Tard", "Critique", "dis:tard");
    tard["params"]["delai"] = json!(1);
    let mut f = suite(
        "Deux",
        json!({}),
        vec![
            demande("Lent", "Critique", "sois lent"),
            etape(
                "Pause",
                "script",
                json!({ "code": "while [ ! -e feu ]; do sleep 0.02; done" }),
            ),
            tard,
            etape("Note", "script", json!({ "code": "echo x > note" })),
        ],
    );
    relier(
        &mut f,
        &[
            ("Départ", "sortie", "Lent"),
            ("Départ", "sortie", "Pause"),
            ("Pause", "sortie", "Tard"),
            ("Tard", "erreur", "Note"),
        ],
    );
    let id = e.flux(f);
    let x = e.lancer(&id, json!({})).await;
    c.expect("premier point", |v| v["type"] == "chunk").await;
    e.ecrire_fichier("feu", "vert");
    e.salle_fichier("note").await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    let r = e.recit(&x).await;
    assert_eq!(passage(&r, "Tard")["etat"], "echouee", "{r}");
    assert_eq!(passage(&r, "Lent")["etat"], "en-cours", "{r}");
    e.arreter(&x).await;
}

#[tokio::test]
async fn a_flow_stops_waiting_for_an_agent_stopped_or_removed() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let f = e.flux(suite(
        "Question",
        json!({}),
        vec![demande("Dit", "Critique", "sois lent")],
    ));
    for retirer in [false, true] {
        let x = e.lancer(&f, json!({})).await;
        c.expect("premier point", |v| v["type"] == "chunk").await;
        if retirer {
            e.set_agents(vec![agent("a1", "Assistant")]).await;
        } else {
            c.send(json!({ "type": "stop", "agentId": "a2" })).await;
        }
        let r = e.fini(&x).await;
        assert_eq!(r["etat"], "echouee", "{r}");
        c.expect("annulé", is_message("Critique", "cancelled"))
            .await;
    }
}

#[tokio::test]
async fn a_flow_keeps_its_place_when_another_agent_stops_or_leaves() {
    let mut agents = vec![
        agent("a1", "Assistant"),
        agent("a2", "Critique"),
        agent("a3", "Relecteur"),
    ];
    agents[1]["maxInstances"] = json!(1);
    let e = env(agents.clone()).await;
    let mut c = e.join("Maître").await;
    c.say("@Assistant dis:prêt").await;
    e.quiet().await;
    c.say("@Critique @Relecteur sois lent").await;
    e.wait_history("ils travaillent", |h| {
        let agents = h["agents"].as_array().unwrap();
        agents.iter().filter(|a| a["state"] == "thinking").count() == 2
    })
    .await;
    // Critique est pris : la demande du flux attend dans sa file.
    let f = e.flux(suite(
        "Question",
        json!({}),
        vec![demande("Dit", "Critique", "dis:fini")],
    ));
    let x = e.lancer(&f, json!({})).await;
    e.wait_history("il attend", |h| {
        h["agents"].as_array().unwrap().iter().any(|a| {
            a["detail"]
                .as_str()
                .is_some_and(|d| d.starts_with("En attente"))
        })
    })
    .await;
    c.send(json!({ "type": "stop", "agentId": "a1" })).await;
    agents.pop();
    e.set_agents(agents).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(e.recit(&x).await["etat"], "en-cours");
    c.send(json!({ "type": "stop", "agentId": "a2", "thread": "fil" }))
        .await;
    assert_eq!(e.fini(&x).await["sortie"], "fini");
}

#[tokio::test]
async fn a_throwaway_copy_keeps_the_model_of_its_agent() {
    let mut critique = agent("a2", "Critique");
    critique["model"] = json!("fort");
    let e = env(vec![agent("a1", "Assistant"), critique]).await;
    let mut etape = demande("Copie", "Critique", "sois lent");
    etape["params"]["harness"] = json!("opencode");
    let id = e.flux(suite("Copie", json!({}), vec![etape]));
    let x = e.lancer(&id, json!({})).await;
    e.recit_ou(&x, "agent au travail", |r| {
        r["etapes"].to_string().contains("\"message\"")
    })
    .await;
    let agents = e.agents_now();
    assert_eq!(agents[2]["name"], "Copie");
    assert_eq!(agents[2]["model"], "fort");
    e.arreter(&x).await;
}

#[tokio::test]
async fn what_an_agent_does_for_a_flow_does_not_start_it_again() {
    let e = env_mcp(two_agents()).await;
    let tour = r#"outil:json publier_evenement {"sujet": "projet/tour", "donnees": {}}"#;
    let id = e.flux(quand(
        "Ronde",
        sur("projet/tour"),
        demande("Publie", "Critique", tour),
    ));
    tokio::time::sleep(GUET).await;
    e.publier("projet/tour").await;
    let r = e.executions(&id, 1).await;
    assert_eq!(r[0]["etat"], "reussie", "{r:?}");
    let dit = e.ok("a1", "lire_evenements", json!({})).await;
    assert!(dit.contains("Critique"), "l'agent a bien publié : {dit}");
    tokio::time::sleep(APRES).await;
    assert_eq!(e.connues(&id).await.len(), 1);
}

#[tokio::test]
async fn a_bare_model_gets_no_permission_and_secrets_are_hidden() {
    let e = env(two_agents()).await;
    e.memory_vault();
    let secret = json!({ "name": "JETON", "value": "valeur-secrete" });
    assert_eq!(e.secrets(reqwest::Method::PUT, secret).await.0, 200);
    let r = e
        .mener(
            suite(
                "Secret",
                json!({ "champs": [{ "nom": "x" }] }),
                vec![
                    etape(
                        "Demande",
                        "modele",
                        json!({ "harness": "opencode", "texte": "permission:Bash" }),
                    ),
                    etape("Montre", "script", json!({ "code": "echo valeur-secrete" })),
                ],
            ),
            json!({ "x": "voici valeur-secrete" }),
        )
        .await;
    assert_eq!(r["etat"], "reussie", "{r}");
    assert_eq!(r["sortie"], "[secret JETON]");
    // Ce que l'humain a tapé non plus ne garde pas la valeur.
    assert_eq!(r["entree"]["x"], "voici [secret JETON]");
    assert!(!r.to_string().contains("valeur-secrete"), "{r}");
    let dit = passage(&r, "Demande")["sortie"].to_string();
    assert!(!dit.contains("allow"), "{dit}");
}

#[tokio::test]
async fn an_approved_flow_may_open_the_way_to_the_next_ones() {
    let e = env(two_agents()).await;
    let ecrire = |nom: &str| {
        let f = suite(nom, json!({}), vec![resultat("ok")]);
        let e = &e;
        async move { e.ok("a1", "creer_flux", json!({ "flux": f })).await }
    };
    let regler = |mode| {
        e.regler_flux(|s| {
            s.approvals.insert(ApprovalKind::Flow, mode);
        })
    };
    let valider = |reference: &str| {
        let id = e.salle().read(|d| doc::trouver(d, reference).unwrap().id);
        let e = &e;
        async move {
            let chemin = format!("flux/{id}/valider");
            assert_eq!(e.flux_api("POST", &chemin, json!(humain())).await.0, 204);
        }
    };
    // À chaque fois : accepter l'un n'accepte pas le suivant.
    assert!(ecrire("Un").await.contains("doit le valider"));
    valider("Un").await;
    let audit = e.audit("kind=approval").await;
    assert_eq!(audit[0]["action"], "Flux « Un »", "{audit:?}");
    assert_eq!(audit[0]["outcome"], "accordée", "{audit:?}");
    // La première fois seulement : l'accord d'avant ne comptait pas.
    regler(ApprovalMode::First);
    assert!(ecrire("Deux").await.contains("doit le valider"));
    valider("Deux").await;
    assert_eq!(ecrire("Trois").await, "Flux « Trois » créé.");
}

#[tokio::test]
async fn nothing_leaves_after_an_emergency_stop_nor_with_an_unknown_agent() {
    let e = env(two_agents()).await;
    let f = suite("Absent", json!({}), vec![demande("Dit", "Personne", "x")]);
    let id = e.flux(f);
    let (statut, r) = e
        .flux_api("POST", &format!("flux/{id}/lancer"), json!({}))
        .await;
    assert_eq!(statut, 409);
    assert!(r.as_str().unwrap().contains("Personne"), "{r}");
    e.flux(quand(
        "Garde",
        json!({ "genre": "avant_push" }),
        resultat("ok"),
    ));
    let push = || e.flux_api("POST", "flux/avant-push?agent=a1", json!({}));
    assert_eq!(push().await.1["accepte"], true);
    e.state.emergency_stop(Some(&e.project)).await;
    let r = push().await.1;
    assert_eq!(r["accepte"], false);
    assert!(
        r["message"]
            .as_str()
            .unwrap()
            .starts_with("L'humain a tout arrêté"),
        "{r}"
    );
}

#[tokio::test]
async fn a_long_text_gets_a_bigger_note_and_every_flow_its_copy() {
    let e = env(two_agents()).await;
    let poser = |nom: &'static str, n: usize| {
        let f = suite(
            nom,
            json!({}),
            vec![etape("Pose", "afficher", json!({ "texte": "a".repeat(n) }))],
        );
        let e = &e;
        async move {
            let r = e.mener(f, json!({})).await;
            let id = r["sortie"]["element"].as_str().unwrap().to_string();
            e.salle().read(|d| ops::element_info(d, &id).unwrap().h)
        }
    };
    let petite = poser("Tri !", 1).await;
    assert_eq!(poser("Tri ?", 200).await, petite);
    assert!(poser("Tri", 201).await > petite);
    // Des noms qui se ressemblent, ou sans une lettre, ne s'écrasent pas.
    let mut f = Flux::lire(&suite("x", json!({}), vec![resultat("ok")])).unwrap();
    f.nom = "!!!".into();
    e.salle()
        .edit(&humain(), "flux", |d| doc::creer(d, &f))
        .unwrap();
    let dossier = e.data.path().join(&e.project).join("flux");
    let compter = || std::fs::read_dir(&dossier).map_or(0, |d| d.count());
    for _ in 0..100 {
        if compter() == 4 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(compter(), 4);
}

#[tokio::test]
async fn at_the_start_projects_with_flows_open_unless_archived() {
    let e = env(two_agents()).await;
    let id = e.flux(suite("Long", json!({}), vec![dort("Dort")]));
    let x = e.lancer(&id, json!({})).await;
    e.recit_ou(&x, "en cours", |r| r["etat"] == "en-cours")
        .await;
    tokio::time::sleep(GUET).await;
    let store = Store::open(e.data.path()).unwrap();
    store
        .save_snapshot(&e.project, &e.salle().read(|d| d.fork()))
        .unwrap();
    // Ce qu'un arrêt brutal laisse : un agent jetable, une exécution en cours.
    let regler = |archive: bool| {
        store
            .update_project(&e.project, |p| {
                p.archived = archive;
                let mut reste = p.agents[1].clone();
                (reste.id, reste.name) = ("j".into(), "Reste".into());
                reste.spawned_by = Some("flux:mort".into());
                // Un sous-agent d'avant les fils.
                let mut ancien = p.agents[1].clone();
                (ancien.id, ancien.name) = ("s".into(), "Ancien".into());
                ancien.spawned_by = Some("a1".into());
                ancien.based_on = Some("a2".into());
                p.agents.retain(|a| a.id != "j" && a.id != "s");
                p.agents.extend([reste, ancien]);
            })
            .unwrap();
    };
    let demarrer = async |archive: bool| {
        let search = Search {
            dirs: vec![],
            home: None,
            servers: Vec::new(),
        };
        let store = Store::open(e.data.path()).unwrap();
        let agents = Agents::with_search(store.root(), search);
        let autre = AppState::with_agents(store, TOKEN, agents);
        autre.init().await;
        let agents = autre.store().project(&e.project).unwrap().agents;
        let noms: Vec<String> = agents.iter().map(|a| a.name.clone()).collect();
        let ordinaires = agents
            .iter()
            .filter(|a| a.spawned_by.is_none() && a.based_on.is_none());
        assert_eq!(ordinaires.count(), if archive { 2 } else { 3 });
        (salle_recit(&autre, &e.project, &x)["etat"].clone(), noms)
    };
    regler(true);
    let (etat, noms) = demarrer(true).await;
    assert_eq!(etat, "en-cours", "un projet archivé reste fermé");
    assert_eq!(noms.len(), 4);
    regler(false);
    let (etat, noms) = demarrer(false).await;
    assert_eq!(etat, "interrompue");
    assert_eq!(noms, ["Assistant", "Critique", "Ancien"]);
}

#[tokio::test]
async fn a_project_open_for_reading_runs_nothing() {
    let e = env(two_agents()).await;
    let id = e.flux(suite("Simple", json!({}), vec![resultat("ok")]));
    let store = Store::open(e.data.path()).unwrap();
    store
        .save_snapshot(&e.project, &e.salle().read(|d| d.fork()))
        .unwrap();
    let index = e.data.path().join(&e.project).join("project.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&index).unwrap()).unwrap();
    v["format"] = json!(999);
    std::fs::write(&index, v.to_string()).unwrap();
    let autre = AppState::new(store, TOKEN);
    let ecoute = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hote = ecoute.local_addr().unwrap();
    tokio::spawn(binome_server::serve(ecoute, autre));
    let r = http()
        .post(format!(
            "http://{hote}/api/projects/{}/flux/{id}/lancer",
            e.project
        ))
        .header("x-binome-token", TOKEN)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 409);
    assert_eq!(r.text().await.unwrap(), "Le projet est fermé.");
}

/// Un flux que les agents peuvent appeler.
fn outil(nom: &str, etapes: Vec<Value>) -> Value {
    suite(
        nom,
        json!({ "declencheurs": [{ "genre": "outil" }] }),
        etapes,
    )
}

#[tokio::test]
async fn a_command_answers_where_it_was_typed_and_an_unknown_one_goes_to_the_agent() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let commande = |nom: &str, geste: Value| {
        e.flux(quand(nom, json!({ "genre": "commande" }), geste));
    };
    commande("Vide", resultat(""));
    commande(
        "Casse",
        etape("Script", "script", json!({ "code": "exit 3" })),
    );
    e.flux(suite("Sourd", json!({}), vec![resultat("non")]));
    let canal = c.open_channel(Some("Revue"), &["a2"]).await;
    let canal = canal["id"].as_str().unwrap();
    c.say_in(canal, "/vide").await;
    let r = c
        .expect("fini", |v| v["message"]["authorName"] == "Flux « Vide »")
        .await;
    assert_eq!(r["message"]["text"], "Terminé.");
    assert_eq!(r["message"]["channel"], canal);
    c.say("/casse").await;
    let r = c
        .expect("échec", |v| v["message"]["authorName"] == "Flux « Casse »")
        .await;
    let dit = r["message"]["text"].as_str().unwrap();
    assert!(dit.starts_with("Échec. « Script »"), "{dit}");
    // Ni un nom inconnu, ni un flux sans commande : l'agent reçoit le message.
    for texte in ["/inconnu", "/sourd"] {
        c.say(texte).await;
        let r = c.expect("agent", is_message("Assistant", "done")).await;
        assert!(r["message"]["text"].as_str().unwrap().contains(texte));
    }
}

#[tokio::test]
async fn a_flow_someone_waits_for_never_queues_nor_blocks_its_own_agent() {
    let e = env(two_agents()).await;
    e.regler_flux(|s| s.flow_limit = 1);
    let mut c = e.join("Maître").await;
    let lent = e.flux(suite("Lent", json!({}), vec![dort("Dort")]));
    let x = e.lancer(&lent, json!({})).await;
    e.recit_ou(&x, "en cours", |r| r["etat"] == "en-cours")
        .await;
    // Appelé par l'agent même qui y travaille : une copie le remplace.
    e.flux(outil(
        "Appel",
        vec![demande("Copie", "Assistant", "dis:copié")],
    ));
    let dit = e.ok("a1", "lancer_flux", json!({ "nom": "Appel" })).await;
    assert_eq!(dit, "copié");
    e.flux(quand(
        "Garde",
        json!({ "genre": "avant_push" }),
        demande("Vérifie", "Assistant", "dis:vu"),
    ));
    let r = e
        .flux_api("POST", "flux/avant-push?agent=a1", json!({}))
        .await;
    assert_eq!(r.1["accepte"], true);
    let relecture = e.flux(quand(
        "Relecture",
        json!({ "genre": "fin_de_tour", "agent": "Assistant" }),
        demande("Relit", "Assistant", "dis:relu"),
    ));
    c.say("bonjour").await;
    assert_eq!(e.executions(&relecture, 1).await[0]["sortie"], "relu");
    let h = e.quiet().await;
    for (qui, quoi) in [("Copie", "copié"), ("Vérifie", "vu"), ("Relit", "relu")] {
        assert_eq!(texts(&h, qui), [quoi]);
    }
    // Sans champs demandés, la consigne arrive sans mode d'emploi.
    let recu = &texts(&h, "Flux « Appel »")[0];
    assert!(!recu.contains("JSON"), "{recu}");
}

#[tokio::test]
async fn a_flow_waiting_for_the_human_leaves_its_place() {
    let e = env(two_agents()).await;
    e.regler_flux(|s| s.flow_limit = 1);
    let question = etape("Avis", "validation", json!({ "texte": "Bon ?" }));
    let id = e.flux(suite("Question", json!({}), vec![question]));
    let x = e.lancer(&id, json!({})).await;
    e.recit_ou(&x, "question", |r| r["demandes"].is_array())
        .await;
    let r = e
        .mener(suite("Autre", json!({}), vec![resultat("ok")]), json!({}))
        .await;
    assert_eq!(r["etat"], "reussie");
    assert_eq!(e.recit(&x).await["etat"], "en-cours");
}

#[tokio::test]
async fn agents_read_what_flows_say_and_stop_only_their_own() {
    let e = env(two_agents()).await;
    let mut cassee = outil("Bavard", vec![resultat("{{ entree.rien }}")]);
    cassee["description"] = json!("Dit rien");
    e.flux(cassee);
    let id = e.flux(outil("Long", vec![dort("Dort")]));
    let dit = e.ok("a1", "lister_flux", json!({})).await;
    assert!(dit.contains("- Bavard : Dit rien Se lance par"), "{dit}");
    assert!(!dit.contains("Hors service"), "{dit}");
    let dit = e.ok("a1", "lire_flux", json!({ "nom": "Bavard" })).await;
    assert!(
        dit.contains("Vérification :\n- À regarder : « Résultat »"),
        "{dit}"
    );
    let dit = e
        .ok("a1", "lire_flux", json!({ "nom": "modele:avis-croises" }))
        .await;
    assert!(dit.contains("\"nom\": \"Avis croisés\""), "{dit}");

    let appel = e.fails("a1", "lancer_flux", json!({ "nom": "Long" }));
    let essais = async {
        let sien = e.une_execution(&id).await;
        let humain = e.lancer(&id, json!({})).await;
        for (agent, x) in [("a2", &sien), ("a1", &humain)] {
            let dit = e
                .fails(agent, "arreter_execution", json!({ "execution": x }))
                .await;
            assert!(dit.starts_with("Seul l'humain arrête"), "{dit}");
        }
        e.ok("a1", "arreter_execution", json!({ "execution": sien }))
            .await;
    };
    let (dit, ()) = tokio::join!(appel, essais);
    assert_eq!(dit, "Le flux « Long » a été arrêté.");

    for (nom, geste, attendu) in [
        ("Muet", resultat(""), "Le flux « Muet » a fini."),
        ("Non", refus("pas ça"), "Le flux « Non » a refusé : pas ça"),
        (
            "Raté",
            etape("Script", "script", json!({ "code": "exit 3" })),
            "Le flux « Raté » a échoué. « Script »",
        ),
    ] {
        e.flux(outil(nom, vec![geste]));
        let dit = e.tool("a1", "lancer_flux", json!({ "nom": nom })).await.0;
        assert!(dit.starts_with(attendu), "{dit}");
    }
}

#[tokio::test]
async fn a_flow_called_by_an_agent_of_a_flow_is_its_child_and_stops_with_it() {
    let e = env_mcp(two_agents()).await;
    let bas = e.flux(outil("Bas", vec![dort("Dort")]));
    let haut = e.flux(suite(
        "Haut",
        json!({}),
        vec![demande(
            "Appelle",
            "Critique",
            r#"outil:json lancer_flux {"nom": "Bas"}"#,
        )],
    ));
    let x = e.lancer(&haut, json!({})).await;
    let y = e.une_execution(&bas).await;
    assert_eq!(e.recit(&y).await["parent"], json!(x));
    // Un sous-flux s'arrête avec celui qui l'appelle.
    let dessus = e.flux(suite(
        "Dessus",
        json!({}),
        vec![etape("Appel", "sous_flux", json!({ "flux": "Bas" }))],
    ));
    let z = e.lancer(&dessus, json!({})).await;
    let mut enfant = None;
    for _ in 0..200 {
        let toutes = e.connues(&bas).await;
        enfant = toutes.iter().find(|r| r["parent"] == json!(z)).cloned();
        if enfant.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let enfant = enfant.expect("le sous-flux est parti");
    e.arreter(&z).await;
    let r = e.fini(enfant["id"].as_str().unwrap()).await;
    assert_eq!(r["etat"], "arretee");
}

#[tokio::test]
async fn steps_take_what_they_are_given_or_all_the_context() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("sous/la.txt", "ici");
    let vide = e.poser_note("root", "");
    e.ok(
        "a1",
        "creer_carte",
        json!({ "titre": "Carte", "html": "<p></p>" }),
    )
    .await;
    let carte = e.salle().read(|d| {
        let ids = ops::elements_of(d, "root");
        ids.into_iter().find(|id| *id != vide).unwrap()
    });
    e.salle()
        .edit(&humain(), "état", |d| {
            binome_core::cartes::ecrire_etat(d, &carte, "n", Some(&json!(3)))
        })
        .unwrap();
    let mene = |nom: &str, etapes: Vec<Value>| e.mener(suite(nom, json!({}), etapes), json!({}));
    let r = mene(
        "Lit",
        vec![
            etape(
                "Dossier",
                "script",
                json!({ "dossier": "/sous/", "entree": " ", "code": "cat la.txt >&2; test -e la.txt && cat" }),
            ),
            etape("Note", "lire", json!({ "element": vide })),
            etape("Carte", "lire", json!({ "element": carte })),
            etape(
                "Ajout",
                "afficher",
                json!({ "element": vide, "ajouter": true, "titre": "Titre", "texte": "un" }),
            ),
        ],
    )
    .await;
    assert_eq!(r["etat"], "reussie", "{r}");
    assert!(
        passage(&r, "Dossier")["sortie"]["entree"].is_object(),
        "{r}"
    );
    assert_eq!(passage(&r, "Note")["sortie"].get("etat"), None);
    assert_eq!(passage(&r, "Carte")["sortie"]["etat"], json!({ "n": 3 }));
    let texte = e
        .salle()
        .read(|d| ops::element_info(d, &vide).unwrap().text);
    assert_eq!(texte, "Titre\n\nun");

    e.flux(suite(
        "Fond",
        json!({ "champs": [{ "nom": "x", "facultatif": true }] }),
        vec![resultat("x={{ entree.x }}")],
    ));
    e.flux(suite("Refuse", json!({}), vec![refus("trop tard")]));
    let appel = |flux: &str, entree: &str| {
        let p = json!({ "flux": flux, "entree": entree });
        vec![etape("Appel", "sous_flux", p)]
    };
    let r = mene("Sans", appel("Fond", "")).await;
    assert_eq!(r["etat"], "reussie", "{r}");
    let r = mene("Avec", appel("Fond", r#"{"x": "é"}"#)).await;
    assert_eq!(r["sortie"], "x=é", "{r}");
    let r = mene("Non", appel("Refuse", "")).await;
    assert_eq!(
        r["erreur"],
        "« Appel » : Le flux « Refuse » a refusé : trop tard"
    );
}

#[tokio::test]
async fn a_step_tries_again_as_many_times_as_asked() {
    let e = env(two_agents()).await;
    let geste = json!({ "essais": 3, "code": "echo x >> essais; exit 1" });
    let r = e
        .mener(
            suite("Têtu", json!({}), vec![etape("Rate", "script", geste)]),
            json!({}),
        )
        .await;
    assert_eq!(r["etat"], "echouee");
    assert_eq!(e.lire_fichier("essais").unwrap(), "x\nx\nx\n");
}

#[tokio::test]
async fn a_flow_follows_the_agents_of_the_project() {
    let e = env(two_agents()).await;
    let etapes = |f: &str| -> Vec<String> {
        let f = e.doc(|d| binome_flux::doc::trouver(d, f).unwrap()).flux;
        f.noeuds
            .iter()
            .filter(|n| n.sorte == binome_flux::Sorte::Agent)
            .map(|n| n.texte("agent").to_string())
            .collect()
    };
    let deux = suite(
        "Deux",
        json!({}),
        vec![
            demande("Un", "critique", "dis:oui"),
            etape("Deux", "agent", json!({ "consigne": "dis:non" })),
        ],
    );
    let id = e.flux(deux);
    // Rien n'a changé : le flux non plus.
    e.put_project(json!({ "agents": two_agents() })).await;
    assert_eq!(etapes(&id), ["critique", ""]);

    // Renommé, son agent garde l'étape ; celle qui n'en a pas prend le premier.
    let apres = [agent("a1", "Assistant"), agent("a2", "Architecte")];
    assert_eq!(
        e.put_project(json!({ "agents": apres })).await.status(),
        200
    );
    assert_eq!(etapes(&id), ["Architecte", "Assistant"]);
    let h = e.quiet().await;
    assert!(texts(&h, "Binome").is_empty(), "{h}");

    // Parti, il laisse son étape : l'humain le lit, et choisit.
    e.put_project(json!({ "agents": [agent("a1", "Assistant")] }))
        .await;
    assert_eq!(etapes(&id), ["Architecte", "Assistant"]);
    let h = e.quiet().await;
    let dits = texts(&h, "Binome");
    assert_eq!(dits.len(), 1, "{dits:?}");
    assert!(dits[0].contains("« Deux » (Un)"), "{dits:?}");

    // Un autre changement, sans départ, ne le répète pas.
    e.put_project(json!({ "agents": [agent("a1", "Zoé")] }))
        .await;
    assert_eq!(etapes(&id), ["Architecte", "Zoé"]);
    let h = e.quiet().await;
    assert_eq!(texts(&h, "Binome").len(), 1, "{h}");
}
