//! La ligne du temps (docs/reperes.md § 5) : les moments du journal, le
//! canevas à l'un d'eux, et le retour à cet état.

use binome_core::loro::{ExportMode, Frontiers, ID, LoroDoc};
use binome_core::schema::ROOT_CANVAS;
use binome_core::{Actor, ActorKind, cartes as c, ops};
use reqwest::Method;

use super::*;

fn acteur(nom: &str, kind: ActorKind) -> Actor {
    Actor {
        id: nom.to_lowercase(),
        name: nom.into(),
        kind,
    }
}

/// Le navigateur d'un humain, qui écrit au clavier et à la souris.
struct Navigateur(LoroDoc);

impl Navigateur {
    fn ecrire(&self, e: &Env, geste: Option<&str>, f: impl FnOnce(&LoroDoc)) {
        let room = e.state.room(&e.project).unwrap();
        self.0.import(&room.snapshot().unwrap()).unwrap();
        let avant = self.0.oplog_vv();
        f(&self.0);
        if let Some(g) = geste {
            self.0.set_next_commit_message(g);
        }
        self.0.commit();
        let maj = self.0.export(ExportMode::updates(&avant)).unwrap();
        room.apply_remote(7, &acteur("Maître", ActorKind::Human), &maj)
            .unwrap();
    }
}

impl Env {
    async fn moments(&self, methode: Method, reste: &str, corps: Value) -> (u16, Value) {
        let url = format!(
            "http://{}/api/projects/{}/moments{reste}",
            self.host, self.project
        );
        let r = http()
            .request(methode, url)
            .header("x-binome-token", TOKEN)
            .json(&corps)
            .send()
            .await
            .unwrap();
        let statut = r.status().as_u16();
        let texte = r.text().await.unwrap();
        let v = serde_json::from_str(&texte).unwrap_or(Value::String(texte));
        (statut, v)
    }

    async fn frise(&self, requete: &str) -> Value {
        let (statut, v) = self.moments(Method::GET, requete, json!({})).await;
        assert_eq!(statut, 200, "{v}");
        v
    }

    fn agent_ecrit<T>(
        &self,
        resume: &str,
        f: impl FnOnce(&LoroDoc) -> binome_core::Result<T>,
    ) -> T {
        let room = self.state.room(&self.project).unwrap();
        room.edit(&acteur("Claude", ActorKind::Agent), resume, f)
            .unwrap()
    }

    fn textes(&self, canevas: &str) -> Vec<String> {
        self.doc(|d| {
            let l = binome_core::places::elements_in_reading_order(d, canevas);
            l.into_iter().map(|e| e.text).collect()
        })
    }
}

fn dits(page: &Value) -> Vec<&str> {
    let l = page["moments"].as_array().unwrap();
    l.iter().map(|m| m["resume"].as_str().unwrap()).collect()
}

fn id(page: &Value, resume: &str) -> i64 {
    let l = page["moments"].as_array().unwrap();
    let m = l.iter().rfind(|m| m["resume"] == resume);
    m.unwrap_or_else(|| panic!("{resume} : {page}"))["id"]
        .as_i64()
        .unwrap()
}

/// `(texte, marque)` de chaque élément, triés.
fn marques(vue: &Value) -> Vec<(&str, Option<&str>)> {
    let l = vue["elements"].as_array().unwrap();
    let mut l: Vec<_> = l
        .iter()
        .map(|e| (e["texte"].as_str().unwrap(), e["marque"].as_str()))
        .collect();
    l.sort();
    l
}

fn version(v: &Value) -> Frontiers {
    let ids = v.as_array().unwrap().iter().map(|i| {
        let pair = i["peer"].as_str().unwrap().parse().unwrap();
        ID::new(pair, i["counter"].as_i64().unwrap() as i32)
    });
    Frontiers::from_iter(ids)
}

#[tokio::test]
async fn the_past_of_a_canvas_is_listed_shown_and_taken_back() {
    let e = env(two_agents()).await;
    let nav = Navigateur(LoroDoc::new());
    let mut a = String::new();
    nav.ecrire(&e, Some("nouvelle note"), |d| {
        a = ops::create_note(d, ROOT_CANVAS, 0.0, 0.0, "a").unwrap();
    });
    // Une frappe : une seule entrée, dite une fois.
    for texte in ["ab", "abc"] {
        nav.ecrire(&e, None, |d| ops::set_element_text(d, &a, texte).unwrap());
    }
    let carte = e.agent_ecrit("carte créée", |d| {
        let mut code = c::Code::default();
        *code.champ_mut(c::Champ::Js) = "alert('le code')".into();
        let manifeste = c::Manifest::default();
        let cadre = (300.0, 0.0, 200.0, 100.0);
        let id = c::creer(d, ROOT_CANVAS, cadre, "Compteur", &code, &manifeste, None)?;
        c::ecrire_etat(d, &id, "n", Some(&json!("dans l'état")))?;
        Ok(id)
    });
    let (sous, _) = e.agent_ecrit("sous-canevas créé", |d| {
        ops::create_subcanvas(d, ROOT_CANVAS, "Détails", 0.0, 400.0)
    });
    e.agent_ecrit("note ailleurs", |d| {
        ops::create_note(d, &sous, 0.0, 0.0, "x")
    });
    nav.ecrire(&e, Some("suppression"), |d| {
        ops::delete_element(d, &a).unwrap();
        ops::move_element(d, &carte, 9.0, 9.0).unwrap();
    });
    e.agent_ecrit("section", |d| ops::create_section(d, "S", 0.0));

    // Tout le projet, puis un canevas : seulement ce qui l'a touché.
    let tout = e.frise("").await;
    assert_eq!(
        dits(&tout),
        [
            "création du projet",
            "nouvelle note",
            "édition",
            "carte créée",
            "sous-canevas créé",
            "note ailleurs",
            "suppression",
            "section"
        ]
    );
    assert_eq!(
        (tout["avant"].clone(), tout["perdus"].clone()),
        (json!(null), json!(false))
    );
    let page = e.frise("?canevas=root").await;
    assert_eq!(
        dits(&page),
        [
            "nouvelle note",
            "édition",
            "carte créée",
            "sous-canevas créé",
            "suppression"
        ]
    );
    let m = &page["moments"][0];
    assert_eq!(
        (&m["auteur"], &m["auteurId"], &m["sorte"], &m["elements"]),
        (
            &json!("Maître"),
            &json!("maître"),
            &json!("human"),
            &json!([a])
        )
    );
    assert_eq!(page["moments"][2]["sorte"], "agent");
    let mut touches = [a.clone(), carte.clone()];
    touches.sort();
    assert_eq!(page["moments"][4]["elements"], json!(touches));
    assert_eq!(
        dits(&e.frise(&format!("?canevas={sous}")).await),
        ["note ailleurs"]
    );

    // Par pages, du plus récent au plus ancien.
    let fin = e.frise("?limite=3").await;
    assert_eq!(dits(&fin), ["note ailleurs", "suppression", "section"]);
    let avant = fin["avant"].as_i64().unwrap();
    assert_eq!(avant, id(&fin, "note ailleurs"));
    let suite = e.frise(&format!("?limite=5&avant={avant}")).await;
    assert_eq!(dits(&suite)[4], "sous-canevas créé");
    assert_eq!(suite["avant"], json!(null));
    // Une page où rien ne concerne ce canevas en fait lire une autre.
    let un = e.frise("?limite=1&canevas=root").await;
    assert_eq!(dits(&un), ["suppression"]);

    // Le canevas d'alors, et ce que ce moment y a fait.
    let voir = |m: i64, canevas: &str| {
        let route = format!("/{m}?canevas={canevas}");
        let e = &e;
        async move { e.moments(Method::GET, &route, json!({})).await }
    };
    let (statut, vue) = voir(id(&page, "édition"), ROOT_CANVAS).await;
    assert_eq!(statut, 200, "{vue}");
    assert_eq!(marques(&vue), [("abc", Some("change"))]);
    assert_eq!(vue["canevas"], "Canevas principal");
    assert_eq!(vue["reste"], 0);
    let (_, vue) = voir(id(&page, "carte créée"), ROOT_CANVAS).await;
    assert_eq!(marques(&vue), [("Compteur", Some("neuf")), ("abc", None)]);
    let creee = vue["elements"].as_array().unwrap();
    let creee = creee.iter().find(|e| e["id"] == carte.as_str()).unwrap();
    assert_eq!(
        creee,
        &json!({
            "id": carte, "genre": "carte", "x": 300.0, "y": 0.0, "w": 200.0, "h": 100.0,
            "texte": "Compteur", "cible": null, "modele": null, "marque": "neuf"
        }),
        "ni code, ni état, ni manifeste"
    );
    let (_, vue) = voir(id(&page, "suppression"), ROOT_CANVAS).await;
    assert_eq!(
        marques(&vue),
        [
            ("Compteur", Some("change")),
            ("Détails", None),
            ("abc", Some("parti"))
        ]
    );
    let (statut, vue) = voir(id(&page, "nouvelle note"), &sous).await;
    assert_eq!(
        (statut, &vue["canevas"], &vue["elements"]),
        (200, &json!(null), &json!([]))
    );
    let (statut, dit) = voir(9_999, ROOT_CANVAS).await;
    assert_eq!((statut, dit), (404, json!("Ce moment n'existe pas.")));
    assert_eq!(voir(-1, ROOT_CANVAS).await.0, 404);
    assert_eq!(
        voir(i64::MAX, ROOT_CANVAS).await.0,
        404,
        "pas de débordement"
    );

    // Reprendre : la note revient, le sous-canevas s'en va ; cela s'annule.
    let reprendre = |m: i64, canevas: &str| {
        let corps = json!({ "canevas": canevas, "nom": "Maître" });
        let e = &e;
        async move {
            e.moments(Method::POST, &format!("/{m}/reprendre"), corps)
                .await
        }
    };
    let la = id(&page, "carte créée");
    let (statut, dit) = reprendre(la, &sous).await;
    assert_eq!(
        (statut, dit),
        (409, json!("Ce canevas n'existait pas encore à ce moment."))
    );
    assert_eq!(reprendre(la, "absent").await.0, 404);
    assert_eq!(reprendre(9_999, ROOT_CANVAS).await.0, 404);
    let (statut, repris) = reprendre(la, ROOT_CANVAS).await;
    assert_eq!(statut, 200, "{repris}");
    let mut rendus: Vec<_> = repris["elements"].as_array().unwrap().clone();
    rendus.sort_by_key(|v| v.to_string());
    assert_eq!(json!(rendus), json!(touches));
    assert_eq!(e.textes(ROOT_CANVAS), ["abc", "Compteur"]);
    e.doc(|d| assert!(ops::canvas_name(d, &sous).is_err()));
    let retablie = e.doc(|d| c::lire(d, &carte).unwrap());
    assert_eq!(retablie.code.champ(c::Champ::Js), "alert('le code')");
    let page = e.frise("?canevas=root").await;
    let dernier = page["moments"].as_array().unwrap().last().unwrap();
    assert_eq!(
        (&dernier["resume"], &dernier["auteur"], &dernier["sorte"]),
        (
            &json!("retour à un moment passé"),
            &json!("Maître"),
            &json!("human")
        )
    );
    let annule = e.doc(|d| d.fork());
    let diff = annule
        .diff(&version(&repris["apres"]), &version(&repris["avant"]))
        .unwrap();
    annule.apply_diff(diff).unwrap();
    assert_eq!(ops::elements_of(&annule, ROOT_CANVAS).len(), 2);
    assert_eq!(ops::canvas_name(&annule, &sous).unwrap(), "Détails");

    // Y revenir encore ne change rien, et n'écrit rien au journal.
    let (statut, dit) = reprendre(la, ROOT_CANVAS).await;
    assert_eq!(
        (statut, dit),
        (409, json!("Le canevas est déjà comme à ce moment."))
    );
    assert_eq!(
        dits(&e.frise("?canevas=root").await).len(),
        dits(&page).len()
    );
}

#[tokio::test]
async fn an_archived_project_shows_its_past_but_does_not_go_back() {
    let e = env(two_agents()).await;
    let a = e.agent_ecrit("note", |d| ops::create_note(d, ROOT_CANVAS, 0.0, 0.0, "a"));
    e.agent_ecrit("départ", |d| ops::delete_element(d, &a));
    e.put_project(json!({ "agents": two_agents(), "archived": true }))
        .await;
    let page = e.frise("?canevas=root").await;
    assert_eq!(dits(&page), ["note", "départ"]);
    let m = id(&page, "note");
    let (statut, vue) = e.moments(Method::GET, &format!("/{m}"), json!({})).await;
    assert_eq!((statut, marques(&vue)), (200, vec![("a", Some("neuf"))]));
    let (statut, dit) = e
        .moments(
            Method::POST,
            &format!("/{m}/reprendre"),
            json!({ "canevas": ROOT_CANVAS }),
        )
        .await;
    assert_eq!(statut, 403);
    assert_eq!(
        dit,
        "Ce projet est archivé ou en lecture seule : le passé s'y regarde, sans y revenir."
    );
    assert!(e.textes(ROOT_CANVAS).is_empty());
}

#[tokio::test]
async fn a_secret_written_in_the_past_stays_masked() {
    let e = env(two_agents()).await;
    e.memory_vault();
    let corps = json!({ "name": "CLE", "value": "valeur-secrete" });
    assert_eq!(e.secrets(Method::PUT, corps).await.0, 200);
    let long = format!("valeur-secrete {}", "é".repeat(5_000));
    e.agent_ecrit("note valeur-secrete", |d| {
        ops::create_note(d, ROOT_CANVAS, 0.0, 0.0, &long)
    });
    let page = e.frise("?canevas=root").await;
    assert_eq!(dits(&page), ["note [secret CLE]"]);
    let m = id(&page, "note [secret CLE]");
    let (_, vue) = e.moments(Method::GET, &format!("/{m}"), json!({})).await;
    let texte = vue["elements"][0]["texte"].as_str().unwrap();
    assert!(texte.starts_with("[secret CLE] éé"));
    assert_eq!(texte.chars().count(), 4_000, "un texte démesuré est coupé");
}

#[tokio::test]
async fn what_a_page_and_a_moment_give_back_is_bounded() {
    let e = env(two_agents()).await;
    e.agent_ecrit("beaucoup", |d| {
        for i in 0..2_003 {
            ops::create_note(d, ROOT_CANVAS, i as f64, 0.0, "")?;
        }
        Ok(())
    });
    for i in 0..3 {
        e.agent_ecrit(&format!("n{i}"), |d| ops::create_section(d, "S", 0.0));
    }
    let page = e.frise("?limite=0").await;
    assert_eq!(dits(&page), ["n2"], "un moment au moins");
    let page = e.frise("?limite=99999").await;
    assert_eq!(dits(&page).len(), 5);
    let m = &page["moments"][1];
    assert_eq!(m["elements"].as_array().unwrap().len(), 100);
    let route = format!("/{}", m["id"]);
    let (_, vue) = e.moments(Method::GET, &route, json!({})).await;
    assert_eq!(vue["elements"].as_array().unwrap().len(), 2_000);
    assert_eq!(vue["reste"], 3);
}

#[tokio::test]
async fn a_long_journal_is_read_by_pieces() {
    let e = env(two_agents()).await;
    e.agent_ecrit("note", |d| ops::create_note(d, ROOT_CANVAS, 0.0, 0.0, "a"));
    {
        let journal = e.state.store().journal(&e.project).unwrap();
        for _ in 0..1_005 {
            journal.append(&Actor::system(), "ailleurs", &[]).unwrap();
        }
    }
    // Rien de ce canevas parmi les mille derniers : la suite se demande.
    let page = e.frise("?canevas=root&limite=500").await;
    assert!(dits(&page).is_empty());
    let avant = page["avant"].as_i64().unwrap();
    assert_eq!(avant, 8, "2 + 1005 entrées, les mille dernières relues");
    let page = e.frise(&format!("?canevas=root&avant={avant}")).await;
    assert_eq!(dits(&page), ["note"]);
    assert_eq!(page["avant"], json!(null));
}

#[tokio::test]
async fn an_history_that_loro_trimmed_says_so() {
    let mut e = env(two_agents()).await;
    // Un projet dont l'instantané ne garde que la fin de son histoire.
    let store = e.state.store().clone();
    let projet = store.create_project("Allégé").unwrap().id;
    let doc = store.load_doc(&projet).unwrap();
    let journal = store.journal(&projet).unwrap();
    let mut debut = None;
    for t in ["un", "deux", "trois"] {
        let avant = doc.oplog_vv();
        ops::create_note(&doc, ROOT_CANVAS, 0.0, 0.0, t).unwrap();
        doc.commit();
        let maj = doc.export(ExportMode::updates(&avant)).unwrap();
        journal.append(&Actor::system(), t, &maj).unwrap();
        if t == "deux" {
            debut = Some(doc.oplog_frontiers());
        }
    }
    let court = LoroDoc::new();
    let coupe = ExportMode::shallow_snapshot(debut.as_ref().unwrap());
    court.import(&doc.export(coupe).unwrap()).unwrap();
    store.save_snapshot(&projet, &court).unwrap();
    e.project = projet;

    let page = e.frise("").await;
    assert_eq!(dits(&page), ["deux", "trois"]);
    assert_eq!(
        (page["perdus"].clone(), page["avant"].clone()),
        (json!(true), json!(null))
    );
    let voir = |m: i64| {
        let e = &e;
        async move { e.moments(Method::GET, &format!("/{m}"), json!({})).await }
    };
    let trois = id(&page, "trois");
    assert_eq!(
        marques(&voir(trois).await.1),
        [("deux", None), ("trois", Some("neuf")), ("un", None)]
    );
    // Le premier moment gardé n'a rien à quoi se comparer.
    assert_eq!(
        marques(&voir(trois - 1).await.1),
        [("deux", None), ("un", None)]
    );
    let (statut, dit) = voir(trois - 2).await;
    assert_eq!((statut, dit), (409, json!(binome_core::moments::PERDU)));
}

#[tokio::test]
async fn a_folded_frame_shows_its_title_only() {
    let e = env(two_agents()).await;
    let nav = Navigateur(LoroDoc::new());
    let (mut a, mut cadre) = (String::new(), String::new());
    nav.ecrire(&e, Some("cadre"), |d| {
        a = ops::create_note(d, ROOT_CANVAS, 0.0, 0.0, "dedans").unwrap();
        cadre =
            binome_core::cadres::creer(d, ROOT_CANVAS, "Idées", std::slice::from_ref(&a)).unwrap();
    });
    nav.ecrire(&e, Some("plié"), |d| {
        binome_core::cadres::plier(d, &cadre, true).unwrap();
    });
    nav.ecrire(&e, Some("effacée"), |d| {
        ops::delete_element(d, &a).unwrap()
    });
    let page = e.frise("?canevas=root").await;
    let vue = async |resume: &str| {
        e.frise(&format!("/{}?canevas=root", id(&page, resume)))
            .await
    };
    let v = vue("cadre").await;
    assert_eq!(
        marques(&v),
        [("Idées", Some("neuf")), ("dedans", Some("neuf"))]
    );
    // Le contenu ne s'en va pas : il se plie.
    let v = vue("plié").await;
    assert_eq!(marques(&v), [("Idées", Some("change"))]);
    assert_eq!(v["elements"][0]["h"], 44.0);
    // Partie de l'intérieur d'un cadre plié : rien ne se voyait, rien ne part.
    let v = vue("effacée").await;
    assert_eq!(marques(&v), [("Idées", None)]);
}

#[tokio::test]
async fn a_page_says_how_much_it_has_received_from_a_browser() {
    let e = env(two_agents()).await;
    let nav = Navigateur(LoroDoc::new());
    nav.ecrire(&e, Some("nouvelle note"), |d| {
        ops::create_note(d, ROOT_CANVAS, 0.0, 0.0, "a").unwrap();
    });
    let pair = nav.0.peer_id();
    let ecrits = nav.0.oplog_vv().get(&pair).copied().unwrap();
    assert!(ecrits > 0);
    let page = e
        .frise(&format!("?canevas={ROOT_CANVAS}&pair={pair}"))
        .await;
    assert_eq!(page["recus"], ecrits);
    assert_eq!(dits(&page).last(), Some(&"nouvelle note"));
    // Un navigateur qui n'a rien écrit, ou une demande qui n'en nomme aucun.
    assert_eq!(e.frise("?pair=12").await["recus"], 0);
    assert_eq!(e.frise("").await["recus"], Value::Null);
}
