use loro::LoroDoc;
use serde_json::Map;

use super::*;
use crate::cartes::{self, Manifest};
use crate::modeles::{Boite, Genre};
use crate::ops;
use crate::places::elements_in_reading_order;
use crate::schema::{self, ROOT_CANVAS};

fn projet() -> LoroDoc {
    let doc = LoroDoc::new();
    ops::init_project(&doc, "p").unwrap();
    doc
}

fn livre(id: &str) -> &'static ModeleDeProjet {
    livres().iter().find(|m| m.id == id).unwrap()
}

fn textes(l: &[&str]) -> Vec<String> {
    l.iter().map(|t| t.to_string()).collect()
}

fn toutes(m: &ModeleDeProjet) -> Vec<String> {
    m.chaque().into_iter().map(|(r, ..)| r).collect()
}

/// Pose un contenu comme le fait le moteur.
fn poser(doc: &LoroDoc, m: &ModeleDeProjet, options: &[String], depart: bool) -> Vec<String> {
    let mut contenu = m.composer(options, depart).contenu;
    let modeles = installer(doc, &mut contenu, &m.modeles).unwrap();
    completer(doc, ROOT_CANVAS, &contenu, &modeles, None).unwrap()
}

/// Un petit modèle avec une option, sa sous-option et une carte faite maison.
fn petit() -> Value {
    json!({
        "id": "petit", "nom": "Petit", "version": 2, "description": "D.",
        "contenu": { "notes": ["But"], "cartes": [{ "modele": "kanban", "titre": "T" }] },
        "options": [
            { "id": "a", "nom": "Option A", "coche": true,
              "contenu": { "canevas": [{ "nom": "Atelier", "contenu": {
                  "notes": ["Ici"], "cartes": [{ "modele": "maison", "titre": "M" }] } }] },
              "agents": [{ "nom": "Aide", "consigne": "Aide-moi." }], "flux": ["f1"],
              "options": [
                  { "id": "b", "nom": "Sous B", "coche": true,
                    "contenu": { "canevas": [{ "nom": " atelier ", "contenu": {
                        "notes": ["Ici", "Là"],
                        "cartes": [{ "modele": "maison", "titre": "M" }, { "modele": "maison", "titre": "N" }] } }] },
                    "flux": ["f2"] },
                  { "id": "c", "nom": "Sous C" }
              ] },
            { "id": "z", "nom": "Option Z",
              "options": [{ "id": "y", "nom": "Sous Y", "coche": true }] }
        ],
        "modeles": [{ "id": "maison", "nom": "Maison", "version": 1, "html": "<p>m</p>" }]
    })
}

fn lu(v: Value) -> ModeleDeProjet {
    ModeleDeProjet::lire(&v).unwrap()
}

/// Les titres d'un plan, sous-canevas compris.
fn titres(p: &Plan) -> Value {
    p.boites
        .iter()
        .map(|b| match &b.plan {
            Some(dedans) => json!({ &b.titre: titres(dedans) }),
            None => json!(b.titre),
        })
        .collect()
}

/// Le canevas posé, comme un plan : sa preuve.
fn relu(doc: &LoroDoc, canevas: &str, attendu: &Plan) {
    let mut la = elements_in_reading_order(doc, canevas);
    assert_eq!(la.len(), attendu.boites.len());
    for b in &attendu.boites {
        let i = la
            .iter()
            .position(|e| (e.x, e.y, e.w, e.h) == (b.x, b.y, b.w, b.h) && e.text == b.titre)
            .unwrap_or_else(|| panic!("rien à la place de {b:?}"));
        let e = la.remove(i);
        let genre = match e.kind.as_str() {
            "note" => Genre::Note,
            "carte" => Genre::Carte,
            "cadre" => Genre::Cadre,
            _ => Genre::Canevas,
        };
        assert_eq!(genre, b.genre);
        assert_eq!(modeles::lien(doc, &e.id).map(|l| l.id), b.modele);
        assert_eq!(e.target.is_some(), b.plan.is_some());
        if let (Some(cible), Some(p)) = (&e.target, &b.plan) {
            relu(doc, cible, p);
        }
    }
}

// --- Les modèles livrés -------------------------------------------------------

#[test]
fn the_shipped_models_are_the_four_of_the_documentation() {
    let precochees: Vec<(&str, Vec<String>, usize)> = livres()
        .iter()
        .map(|m| (m.id.as_str(), m.precochees(), m.chaque().len()))
        .collect();
    assert_eq!(
        precochees,
        [
            ("logiciel", textes(&["code", "apercu", "architecture"]), 8),
            (
                "hardware",
                textes(&["electronique", "mecanique", "firmware"]),
                7
            ),
            ("jeu-video", textes(&["conception", "code"]), 4),
            (
                "apprentissage",
                textes(&[
                    "plan",
                    "comprendre",
                    "comprendre/explications",
                    "comprendre/essaie",
                ]),
                10,
            ),
        ]
    );
    for m in livres() {
        assert_eq!(&lu(json!(m)), m);
        assert!(!m.description.is_empty() && m.modeles.is_empty());
        for (r, o, _) in m.chaque() {
            assert!(!o.description.is_empty(), "{r}");
            // Une option apporte quelque chose, un agent en plus se choisit.
            let c = m.composer(std::slice::from_ref(&r), false);
            assert!(
                c.contenu != Contenu::default()
                    || !c.agents.is_empty()
                    || !c.flux.is_empty()
                    || !c.reglages.est_vide(),
                "{r}"
            );
            assert!(
                !o.coche || (o.agents.is_empty() && o.flux.is_empty()),
                "{r}"
            );
        }
    }
}

#[test]
fn every_shipped_model_lays_out_exactly_its_preview() {
    for m in ["fr", "en"].into_iter().flat_map(livres_en) {
        for options in [toutes(m), vec![], m.precochees()] {
            let doc = projet();
            let ids = poser(&doc, m, &options, true);
            let plan = m.apercu(&options).unwrap();
            assert_eq!(ids.len(), plan.boites.len());
            relu(&doc, ROOT_CANVAS, &plan);
            // Tout y est : rien à compléter.
            assert_eq!(poser(&doc, m, &options, true), Vec::<String>::new());
        }
    }
}

#[test]
fn a_simulation_goes_into_the_canvas_of_its_option() {
    let m = livre("hardware");
    let t = |o: &[&str]| titres(&m.apercu(&textes(o)).unwrap());
    let base = "À écrire en premier : ce que fait l'appareil, où il sert, sa taille, son alimentation et son budget.";
    assert_eq!(t(&[]), json!([base, "Tâches", "Exigences"]));
    let avec = t(&["electronique", "electronique/rf"]);
    let (note, rf) = (
        &avec[1]["Électronique"][0],
        &avec[1]["Électronique"][1]["RF"],
    );
    assert_eq!(
        avec[1],
        json!({ "Électronique": [note, { "RF": rf }, "Schéma", "Circuit", "Nomenclature",
            "Consommation", "Courant par bloc"] })
    );
    assert_eq!(
        (&rf[1], &rf[2]),
        (&json!("Paramètres S"), &json!("Paramètres RF"))
    );
}

/// Les cartes d'un contenu, avec les notes de leur canevas.
fn cartes_de(c: &Contenu) -> Vec<(&CarteDeModele, String)> {
    let mut out: Vec<_> = c.cartes.iter().map(|x| (x, c.notes.join("\n"))).collect();
    out.extend(c.canevas.iter().flat_map(|s| cartes_de(&s.contenu)));
    out
}

fn manifeste(c: &CarteDeModele) -> Manifest {
    let m = modeles::livres().iter().find(|m| m.id == c.modele).unwrap();
    let v = modeles::verifier(&m.parametres, &Map::new(), &c.parametres).unwrap();
    m.manifeste(&v).unwrap()
}

#[test]
fn the_cards_of_a_shipped_model_are_really_linked() {
    for m in ["fr", "en"].into_iter().flat_map(livres_en) {
        // Chaque option seule (avec celle dont elle dépend), et toutes ensemble.
        let mut choix = vec![toutes(m)];
        for (r, _, parent) in m.chaque() {
            choix.push(
                parent
                    .map(|p| p.id.clone())
                    .into_iter()
                    .chain([r])
                    .collect(),
            );
        }
        for options in choix {
            let c = m.composer(&options, true).contenu;
            let cartes = cartes_de(&c);
            let publies: Vec<_> = cartes
                .iter()
                .flat_map(|(x, _)| manifeste(x).publie)
                .filter(|s| s.nom != "projet/selection" && s.nom != "projet/fichier")
                .collect();
            for (x, notes) in &cartes {
                let Some(sujet) = x.parametres.get("ecoute").and_then(Value::as_str) else {
                    continue;
                };
                match publies.iter().filter(|p| p.nom == sujet).count() {
                    // Rien ne le publie : la note dit de le demander à l'agent.
                    0 => assert!(notes.contains(sujet), "{} : {sujet}", x.titre),
                    n => assert_eq!(n, 1, "{sujet}"),
                }
                let ecoute = manifeste(x).ecoute.into_iter().find(|s| s.nom == sujet);
                for p in publies.iter().filter(|p| p.nom == sujet) {
                    let attendu = ecoute.as_ref().and_then(|e| e.schema.clone());
                    assert!(attendu.is_none() || attendu == p.schema, "{sujet}");
                }
            }
            // Un sujet publié a sa carte pour l'écouter.
            for p in &publies {
                let ecoute = |(x, _): &&(&CarteDeModele, String)| {
                    x.parametres.get("ecoute") == Some(&json!(p.nom))
                };
                assert_eq!(cartes.iter().filter(ecoute).count(), 1, "{}", p.nom);
            }
        }
    }
}

#[test]
fn the_shipped_rows_and_notes_fit_their_cards() {
    fn parcourir(c: &Contenu, racine: bool) {
        // Une note posée fait 220 sur 140 : au-delà, elle déborde.
        for n in &c.notes {
            assert!(n.chars().count() <= 150, "{} : {n}", n.chars().count());
        }
        assert!(!c.notes.is_empty() || c.cartes.is_empty() || !racine);
        for x in c.cartes.iter().filter(|x| x.modele == "tableau") {
            let m = modeles::livres()
                .iter()
                .find(|m| m.id == "tableau")
                .unwrap();
            let v = modeles::verifier(&m.parametres, &Map::new(), &x.parametres).unwrap();
            for (cle, ligne) in &x.etat {
                assert!(cle.starts_with("ligne:"), "{cle}");
                let valeurs = ligne["valeurs"].as_object().unwrap();
                for col in v["colonnes"].as_array().unwrap() {
                    let valeur = &valeurs[col["id"].as_str().unwrap()];
                    assert_eq!(valeur.is_number(), col["sorte"] == "nombre", "{ligne}");
                }
                assert_eq!(valeurs.len(), v["colonnes"].as_array().unwrap().len());
            }
        }
        // Un graphique ne trace pas une table vide : elle part avec des lignes.
        for x in &c.cartes {
            let publie = x.parametres.get("publie");
            let trace = c
                .cartes
                .iter()
                .any(|g| g.modele == "graphique" && g.parametres.get("ecoute") == publie);
            if x.modele == "tableau" && publie.is_some() && trace {
                assert!(!x.etat.is_empty(), "{}", x.titre);
            }
        }
        c.canevas.iter().for_each(|s| parcourir(&s.contenu, racine));
    }
    for m in ["fr", "en"].into_iter().flat_map(livres_en) {
        parcourir(&m.contenu, true);
        for (_, o, _) in m.chaque() {
            parcourir(&o.contenu, true);
        }
    }
}

// --- Choisir et composer ------------------------------------------------------

#[test]
fn options_are_chosen_in_the_order_of_the_model() {
    let m = lu(petit());
    assert_eq!(toutes(&m), ["a", "a/b", "a/c", "z", "z/y"]);
    // Sous Y est cochée, mais pas son option.
    assert_eq!(m.precochees(), ["a", "a/b"]);
    let choisir = |v: &[&str], deja: &[&str]| m.choisir(&textes(v), &textes(deja));
    assert_eq!(
        choisir(&["z", "a/b", "a", "a"], &[]).unwrap(),
        ["a", "a/b", "z"]
    );
    assert_eq!(choisir(&["a/b"], &["a"]).unwrap(), ["a/b"]);
    assert_eq!(
        choisir(&["a/b"], &["z"]).unwrap_err(),
        "« Sous B » demande l'option « Option A » (a)."
    );
    assert_eq!(
        choisir(&["a", "b"], &[]).unwrap_err(),
        "Option inconnue : « b ». Options de « Petit » : a, a/b, a/c, z, z/y."
    );
    let nu = lu(json!({ "id": "nu", "nom": "Nu", "version": 1 }));
    assert_eq!(
        nu.choisir(&textes(&["x"]), &[]).unwrap_err(),
        "Option inconnue : « x ». Options de « Nu » : aucune."
    );
    assert!(m.apercu(&textes(&["a/b"])).is_err());
}

#[test]
fn canvases_of_the_same_name_are_one_and_a_card_is_not_repeated() {
    let m = lu(petit());
    let c = m.composer(&textes(&["a", "a/b"]), true);
    assert_eq!(c.contenu.notes, ["But"]);
    assert_eq!(c.contenu.cartes.len(), 1);
    assert_eq!(c.contenu.canevas.len(), 1);
    let atelier = &c.contenu.canevas[0];
    assert_eq!(atelier.nom, "Atelier");
    assert_eq!(atelier.contenu.notes, ["Ici", "Là"]);
    let titres: Vec<_> = atelier.contenu.cartes.iter().map(|c| &c.titre).collect();
    assert_eq!(titres, ["M", "N"]);
    assert_eq!(c.agents[0].nom, "Aide");
    assert_eq!(c.flux, ["f1", "f2"]);

    let sans = m.composer(&textes(&["a"]), false);
    assert!(sans.contenu.notes.is_empty() && sans.contenu.cartes.is_empty());
    assert_eq!(sans.contenu.canevas[0].contenu.cartes.len(), 1);
    assert_eq!(sans.flux, ["f1"]);
}

#[test]
fn only_what_is_the_same_everywhere_counts_as_the_same_card() {
    let carte = |modele: &str, titre: &str, fichier: &str| -> CarteDeModele {
        serde_json::from_value(
            json!({ "modele": modele, "titre": titre, "parametres": { "fichier": fichier } }),
        )
        .unwrap()
    };
    let contenu = |cartes: Vec<CarteDeModele>| Contenu {
        cartes,
        ..Default::default()
    };
    let un = carte("tableau", "T", "a.csv");
    for (autre, n) in [
        (un.clone(), 1),
        (carte("graphique", "T", "a.csv"), 2),
        (carte("tableau", "U", "a.csv"), 2),
        (carte("tableau", "T", "b.csv"), 2),
    ] {
        let mut c = contenu(vec![un.clone()]);
        fusionner(&mut c, &contenu(vec![autre]));
        assert_eq!(c.cartes.len(), n);
    }
    // Deux cartes jumelles voulues ensemble restent deux.
    let mut c = Contenu::default();
    fusionner(&mut c, &contenu(vec![un.clone(), un.clone()]));
    assert_eq!(c.cartes.len(), 2);
    fusionner(&mut c, &contenu(vec![un.clone(), un.clone(), un]));
    assert_eq!(c.cartes.len(), 3);
}

// --- Lire ---------------------------------------------------------------------

#[test]
fn an_unusable_model_is_refused_with_its_reason() {
    let refus = |f: &dyn Fn(&mut Value)| {
        let mut v = petit();
        f(&mut v);
        ModeleDeProjet::lire(&v).unwrap_err()
    };
    let long = |n: usize| json!("é".repeat(n));
    let id = "Id invalide : « ../x » (minuscules, chiffres et tirets).";
    let option = |cle: &'static str, v: Value| refus(&move |m| m["options"][0][cle] = v.clone());
    assert!(refus(&|m| m["droits"] = json!(1)).starts_with("Modèle de projet illisible"));
    assert!(option("reseau", json!("open")).starts_with("Modèle de projet illisible"));
    // Un agent ne porte aucun réglage.
    assert!(
        option("agents", json!([{ "nom": "A", "network": "unlimited" }]))
            .starts_with("Modèle de projet illisible")
    );
    assert_eq!(refus(&|m| m["id"] = json!("../x")), id);
    assert!(refus(&|m| m["id"] = json!("")).starts_with("Id invalide"));
    assert_eq!(option("id", json!("../x")), id);
    assert_eq!(
        refus(&|m| m["nom"] = json!(" ")),
        "Un modèle de projet : un nom de 1 à 60 caractères."
    );
    assert_eq!(
        option("nom", long(61)),
        "Une option : un nom de 1 à 60 caractères."
    );
    assert_eq!(
        option("agents", json!([{ "nom": "" }])),
        "Un agent : un nom de 1 à 60 caractères."
    );
    assert_eq!(
        option("agents", json!([{ "nom": "A", "consigne": long(4001) }])),
        "La consigne d'un agent fait 4000 caractères au plus."
    );
    let description = "Une description fait 500 caractères au plus.";
    assert_eq!(refus(&|m| m["description"] = long(501)), description);
    assert_eq!(option("description", long(501)), description);
    assert_eq!(
        refus(&|m| m["options"][0]["options"][0]["options"] = json!([{ "id": "x", "nom": "X" }])),
        "« Sous B » : un seul niveau de sous-options."
    );
    assert_eq!(
        refus(&|m| m["options"][1]["id"] = json!("a")),
        "Deux options s'appellent « a »."
    );
    assert_eq!(
        refus(&|m| m["modeles"][0]["id"] = json!("autre")),
        "Modèle introuvable : « maison »."
    );
    assert!(refus(&|m| m["modeles"][0]["manifeste"] = json!({ "x": 1 })).contains("manifeste"));
    let double = refus(&|m| {
        let x = m["modeles"][0].clone();
        m["modeles"].as_array_mut().unwrap().push(x);
    });
    assert_eq!(double, "Modèle de carte invalide : « maison ».");
    assert_eq!(
        refus(&|m| m["modeles"][0]["canevas"] = json!({})),
        "Modèle de carte invalide : « maison »."
    );
    assert_eq!(
        refus(&|m| m["contenu"]["canevas"] = json!([{ "nom": " " }])),
        "Un sous-canevas a un nom."
    );
    assert!(
        refus(&|m| m["contenu"]["cartes"][0]["parametres"] = json!({ "x": 1 }))
            .starts_with("Paramètre inconnu")
    );

    // Pile aux limites, tout passe.
    let mut v = petit();
    v["nom"] = long(60);
    v["description"] = long(500);
    v["options"][0]["agents"][0]["consigne"] = long(4000);
    lu(v);
}

#[test]
fn a_model_is_neither_too_big_nor_too_deep() {
    let mut v = petit();
    // Avec les notes ajoutées : 1 carte, et 2 + 1 + 4 + 1 éléments des options.
    v["contenu"]["notes"] = json!(vec!["x"; 991]);
    lu(v.clone());
    v["contenu"]["notes"] = json!(vec!["x"; 992]);
    assert_eq!(
        ModeleDeProjet::lire(&v).unwrap_err(),
        "Un modèle de projet pose 1000 éléments au plus."
    );
    let profond = |n: usize| {
        (0..n).fold(
            json!({}),
            |c, _| json!({ "canevas": [{ "nom": "C", "contenu": c }] }),
        )
    };
    let mut v = petit();
    v["options"][1]["contenu"] = profond(10);
    lu(v.clone());
    v["options"][1]["contenu"] = profond(11);
    assert_eq!(
        ModeleDeProjet::lire(&v).unwrap_err(),
        "Au plus 10 canevas l'un dans l'autre."
    );
}

// --- Poser et retenir ---------------------------------------------------------

#[test]
fn an_option_added_later_completes_what_is_there() {
    let m = lu(petit());
    let doc = projet();
    poser(&doc, &m, &textes(&["a"]), true);
    let atelier = ops::canvases(&doc)
        .into_iter()
        .find(|(_, nom, _)| nom == "Atelier")
        .unwrap()
        .0;
    let avant = elements_in_reading_order(&doc, &atelier);
    let ids = poser(&doc, &m, &textes(&["a/b"]), false);
    let titres: Vec<String> = ids
        .iter()
        .map(|i| ops::element_info(&doc, i).unwrap().text)
        .collect();
    assert_eq!(titres, ["Là", "N"]);
    // « Là » et « N » s'ajoutent, sous ce qui est là ou à côté, sans rien couvrir.
    assert_eq!(ids.len(), 2);
    let apres = elements_in_reading_order(&doc, &atelier);
    assert_eq!(apres.len(), avant.len() + 2);
    for (i, a) in apres.iter().enumerate() {
        for b in &apres[..i] {
            let boite = |e: &ops::ElementInfo| (e.x, e.y, e.w, e.h);
            assert!(!crate::places::se_touchent(boite(a), boite(b), 40.0));
        }
    }
    assert_eq!(ops::canvases(&doc).len(), 2);

    // Une carte réglée depuis est toujours là ; une carte retirée manque.
    let titre = |t: &str| {
        let l = elements_in_reading_order(&doc, &atelier);
        l.into_iter().find(|e| e.text == t).unwrap().id
    };
    cartes::ecrire_valeur(&doc, &titre("M"), "parametres", Some(&json!({ "x": 1 }))).unwrap();
    ops::delete_element(&doc, &titre("N")).unwrap();
    let remises = poser(&doc, &m, &textes(&["a", "a/b"]), false);
    assert_eq!(remises, [titre("N")]);

    // Sans son portail, l'ancien sous-canevas n'est plus là pour l'humain.
    let portail = elements_in_reading_order(&doc, ROOT_CANVAS)
        .into_iter()
        .find(|e| e.target.is_some())
        .unwrap();
    ops::delete_element(&doc, &portail.id).unwrap();
    assert_eq!(poser(&doc, &m, &textes(&["a"]), false).len(), 1);
    assert_eq!(ops::canvases(&doc).len(), 3);
}

#[test]
fn a_free_card_with_the_same_title_does_not_count() {
    let m = lu(petit());
    let doc = projet();
    let vide = cartes::Code::default();
    let cadre = (0.0, 0.0, 50.0, 50.0);
    cartes::creer(
        &doc,
        ROOT_CANVAS,
        cadre,
        "T",
        &vide,
        &Manifest::default(),
        None,
    )
    .unwrap();
    ops::create_note(&doc, ROOT_CANVAS, 0.0, 100.0, "But").unwrap();
    // Un portail vers un canevas d'ailleurs, du même nom, non plus.
    let (ailleurs, _) = ops::create_subcanvas(&doc, ROOT_CANVAS, "X", 0.0, 300.0).unwrap();
    let (loin, _) = ops::create_subcanvas(&doc, &ailleurs, "Atelier", 0.0, 0.0).unwrap();
    let p = ops::create_element(&doc, ROOT_CANVAS, "portal", 0.0, 600.0, 9.0, 9.0, "").unwrap();
    ops::marquer(&doc, &p, "target", &loin).unwrap();
    let ids = poser(&doc, &m, &textes(&["a"]), true);
    let textes: Vec<String> = ids
        .iter()
        .map(|i| ops::element_info(&doc, i).unwrap().text)
        .collect();
    assert_eq!(textes, ["Atelier", "T"]);
    // Le nouveau portail se pose à l'écart de tout, comme la carte.
    let boites = elements_in_reading_order(&doc, ROOT_CANVAS);
    for i in &ids {
        let a = ops::element_info(&doc, i).unwrap();
        for b in boites.iter().filter(|b| b.id != a.id) {
            let boite = |e: &ops::ElementInfo| (e.x, e.y, e.w, e.h);
            assert!(!crate::places::se_touchent(boite(&a), boite(b), 40.0));
        }
    }
    assert!(ops::elements_of(&doc, &loin).is_empty());
}

#[test]
fn a_home_made_card_never_replaces_another_model() {
    let m = lu(petit());
    let doc = projet();
    let ids = |doc: &LoroDoc| -> Vec<String> {
        modeles::du_projet(doc).into_iter().map(|m| m.id).collect()
    };
    // Rien ne s'en sert : il n'entre pas dans le projet.
    poser(&doc, &m, &[], true);
    assert_eq!(ids(&doc), Vec::<String>::new());
    let mut autre = m.modeles[0].clone();
    autre.html = "<p>autre</p>".into();
    modeles::enregistrer(&doc, &autre).unwrap();
    poser(&doc, &m, &textes(&["a"]), false);
    assert_eq!(ids(&doc), ["maison", "maison-2"]);
    assert_eq!(modeles::du_projet(&doc)[0], autre);
    // Le même se retrouve, et ses cartes avec.
    assert_eq!(
        poser(&doc, &m, &textes(&["a"]), false),
        Vec::<String>::new()
    );
    assert_eq!(ids(&doc).len(), 2);

    // Une carte du même modèle sous un autre titre n'est pas la même.
    let mut v = petit();
    v["contenu"]["cartes"][0]["titre"] = json!("U");
    let posees = poser(&doc, &lu(v), &[], true);
    assert_eq!(posees.len(), 1);
    assert_eq!(ops::element_info(&doc, &posees[0]).unwrap().text, "U");

    // Un nom de modèle livré ne se prend pas.
    let mut v = petit();
    v["modeles"][0]["id"] = json!("tableau");
    v["options"][0]["contenu"]["canevas"][0]["contenu"]["cartes"][0]["modele"] = json!("tableau");
    v["options"][0]["options"] = json!([]);
    let doc = projet();
    let m = lu(v);
    let portail = poser(&doc, &m, &textes(&["a"]), false).remove(0);
    let canevas = ops::element_info(&doc, &portail).unwrap().target.unwrap();
    let carte = &elements_in_reading_order(&doc, &canevas)[1];
    let l = modeles::lien(&doc, &carte.id).unwrap();
    assert_eq!((l.id.as_str(), l.niveau), ("tableau-2", Niveau::Projet));
    assert_eq!(cartes::lire(&doc, &carte.id).unwrap().code.html, "<p>m</p>");
}

#[test]
fn a_project_remembers_what_it_received() {
    let doc = projet();
    let avant = doc.get_deep_value();
    assert_eq!(recu(&doc), None);
    assert_eq!(posees(&doc, "petit"), Vec::<String>::new());
    assert_eq!(doc.get_deep_value(), avant, "lire n'écrit rien");

    let m = lu(petit());
    retenir(&doc, &m, &textes(&["a"])).unwrap();
    let mut neuf = m.clone();
    neuf.version = 3;
    neuf.nom = "Petit neuf".into();
    retenir(&doc, &neuf, &textes(&["a", "z"])).unwrap();
    retenir(&doc, livre("logiciel"), &textes(&["code"])).unwrap();
    retenir(&doc, livre("logiciel"), &textes(&["apercu", "code"])).unwrap();
    let v = serde_json::to_value(doc.get_deep_value()).unwrap();
    assert_eq!(
        v[schema::MODELE_DE_PROJET],
        json!({ "id": "petit", "nom": "Petit neuf", "version": 3, "options": ["a", "z"],
            "autres": { "logiciel": ["code", "apercu"] } })
    );
    assert_eq!(posees(&doc, "petit"), ["a", "z"]);
    assert_eq!(posees(&doc, "logiciel"), ["code", "apercu"]);
    assert_eq!(posees(&doc, "hardware"), Vec::<String>::new());
    // Un modèle sans option choisie est retenu aussi.
    let doc = projet();
    retenir(&doc, &m, &[]).unwrap();
    assert_eq!(
        json!(recu(&doc)),
        json!({ "id": "petit", "nom": "Petit", "version": 2, "options": [] })
    );
}

// --- Garder un projet ---------------------------------------------------------

/// Un contenu dont chaque carte a toutes ses valeurs.
fn regle(c: &Contenu) -> Contenu {
    let mut c = c.clone();
    for x in &mut c.cartes {
        let m = modeles::livres().iter().find(|m| m.id == x.modele).unwrap();
        x.parametres = modeles::verifier(&m.parametres, &Map::new(), &x.parametres).unwrap();
    }
    for s in &mut c.canevas {
        s.contenu = regle(&s.contenu);
    }
    c
}

const TITRE: Titre = Titre {
    id: "garde",
    nom: "Gardé",
    description: "D",
    version: 4,
};

fn vus(doc: &LoroDoc) -> Vec<(Niveau, Modele)> {
    let livres = modeles::livres().iter().map(|m| (Niveau::Livre, m.clone()));
    let siens = modeles::du_projet(doc)
        .into_iter()
        .map(|m| (Niveau::Projet, m));
    livres.chain(siens).collect()
}

#[test]
fn a_kept_project_gives_back_the_same_project() {
    for m in livres() {
        let doc = projet();
        poser(&doc, m, &toutes(m), true);
        let garde = capturer(&doc, &vus(&doc), vec![], &TITRE, true).unwrap();
        assert_eq!((garde.id.as_str(), garde.version), ("garde", 4));
        assert_eq!(
            (garde.nom.as_str(), garde.description.as_str()),
            ("Gardé", "D")
        );
        assert!(garde.modeles.is_empty());
        // Chaque sous-canevas du premier niveau est une option cochée.
        let attendu = m.composer(&toutes(m), true).contenu;
        let noms: Vec<&String> = garde.options.iter().map(|o| &o.nom).collect();
        assert_eq!(
            noms,
            attendu.canevas.iter().map(|s| &s.nom).collect::<Vec<_>>()
        );
        assert_eq!(garde.precochees().len(), noms.len());
        let tout = garde.composer(&garde.precochees(), true);
        assert_eq!(regle(&tout.contenu), regle(&attendu));
        assert!(tout.agents.is_empty() && tout.flux.is_empty());
        // Sans l'état : les mêmes cartes, vides.
        let nu = capturer(&doc, &vus(&doc), vec![], &TITRE, false).unwrap();
        assert_eq!(
            nu.apercu(&nu.precochees()),
            garde.apercu(&garde.precochees())
        );
        let contenu = nu.composer(&nu.precochees(), true).contenu;
        assert!(cartes_de(&contenu).iter().all(|(c, _)| c.etat.is_empty()));
    }
}

#[test]
fn the_flows_of_a_kept_project_are_options_to_tick() {
    let doc = projet();
    carte_libre(&doc, 0.0, "Tri", "<p>", json!({}));
    let flux =
        |id: &str, nom: &str, dit: &str| Modele::de_flux((id, nom, dit), 1, json!({ "nom": nom }));
    let long = "n".repeat(MAX_NOM);
    let siens = vec![
        flux("tri", "Tri", "Range."),
        flux("long", &long, &"d".repeat(MAX_DESCRIPTION + 1)),
    ];
    let garde = capturer(&doc, &vus(&doc), siens, &TITRE, false).unwrap();
    // La carte faite maison s'appelle déjà « tri ».
    let ids: Vec<&str> = garde.modeles.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["tri", "tri-2", "long"]);
    let options: Vec<Value> = garde
        .options
        .iter()
        .map(|o| json!([o.id, o.coche, o.flux]))
        .collect();
    assert_eq!(
        json!(options),
        json!([
            ["flux-tri-2", false, ["tri-2"]],
            ["flux-long", false, ["long"]]
        ])
    );
    assert_eq!(garde.options[0].nom, "Flux « Tri »");
    assert_eq!(garde.options[0].description, "Range.");
    assert_eq!(garde.options[1].nom.chars().count(), MAX_NOM);
    assert_eq!(
        garde.options[1].description.chars().count(),
        MAX_DESCRIPTION
    );
    // Un flux n'est pas une carte à poser.
    let cartes = garde.modeles_de_cartes();
    assert!(cartes.iter().all(|(_, m)| m.flux.is_none()));
    assert!(
        cartes
            .iter()
            .any(|(n, m)| *n == Niveau::Projet && m.id == "tri")
    );
    assert_eq!(
        garde.composer(&textes(&["flux-tri-2"]), false).flux,
        ["tri-2"]
    );
}

#[test]
fn a_flow_and_a_canvas_never_share_the_id_of_an_option() {
    let doc = projet();
    ops::create_subcanvas(&doc, ROOT_CANVAS, "Flux tri", 0.0, 0.0).unwrap();
    let flux = Modele::de_flux(("tri", "Tri", ""), 1, json!({ "nom": "Tri" }));
    let garde = capturer(&doc, &vus(&doc), vec![flux], &TITRE, false).unwrap();
    let ids: Vec<&str> = garde.options.iter().map(|o| o.id.as_str()).collect();
    assert_eq!(ids, ["flux-tri", "flux-tri-2"]);
}

fn carte_libre(doc: &LoroDoc, y: f64, titre: &str, html: &str, manifeste: Value) -> String {
    let code = cartes::Code {
        html: html.into(),
        ..Default::default()
    };
    let m = Manifest::lire(&manifeste).unwrap();
    cartes::creer(
        doc,
        ROOT_CANVAS,
        (0.0, y, 300.0, 200.0),
        titre,
        &code,
        &m,
        Some("a1"),
    )
    .unwrap()
}

#[test]
fn the_cards_written_in_the_project_come_along_without_their_rights() {
    let doc = projet();
    let m = json!({ "reseau": ["https://meteo.fr"], "lit": ["e1"], "modifie": ["e2"] });
    let libre = carte_libre(&doc, 0.0, "Météo", "<p>1</p>", m);
    let accord = json!(["https://meteo.fr"]);
    cartes::ecrire_valeur(&doc, &libre, "reseauAccorde", Some(&accord)).unwrap();
    // La même, sous un autre titre ; une autre, sous le même ; une sans titre.
    carte_libre(
        &doc,
        300.0,
        "Copie",
        "<p>1</p>",
        json!({ "reseau": ["https://meteo.fr"] }),
    );
    carte_libre(&doc, 600.0, "Météo", "<p>2</p>", json!({}));
    carte_libre(&doc, 900.0, " ", "<p>3</p>", json!({}));
    carte_libre(&doc, 1200.0, "Tableau", "<p>4</p>", json!({}));
    let question = json!({ "demandeFlux": { "execution": "e", "etape": "s" } });
    carte_libre(&doc, 1500.0, "Question", "", question);
    let garde = capturer(&doc, &vus(&doc), vec![], &TITRE, false).unwrap();
    let cartes: Vec<_> = garde
        .contenu
        .cartes
        .iter()
        .map(|c| (c.modele.as_str(), c.titre.as_str()))
        .collect();
    assert_eq!(
        cartes,
        [
            ("meteo", "Météo"),
            ("meteo", "Copie"),
            ("meteo-2", "Météo"),
            ("carte", ""),
            // « tableau » est un modèle livré.
            ("tableau-2", "Tableau")
        ]
    );
    assert_eq!(garde.modeles.len(), 4);
    assert_eq!(
        garde.modeles[0].manifeste,
        json!({ "reseau": ["https://meteo.fr"] })
    );
    assert_eq!(garde.modeles[2].nom, "Carte");

    // Reposée ailleurs, elle redemande son réseau.
    let doc = projet();
    let ids = poser(&doc, &garde, &[], true);
    let c = cartes::lire(&doc, &ids[0]).unwrap();
    assert_eq!((c.code.html.as_str(), c.element.w), ("<p>1</p>", 300.0));
    assert_eq!(c.manifeste.reseau, ["https://meteo.fr"]);
    assert_eq!((c.accorde, c.refuse, c.createur), (None, None, None));
}

#[test]
fn a_changed_card_keeps_its_parameters_and_its_code() {
    let doc = projet();
    let livre = vus(&doc)
        .into_iter()
        .find(|(_, m)| m.id == "tableau")
        .unwrap();
    let poser = |fichier: &str, titre: &str| {
        let v = json!({ "fichier": fichier }).as_object().unwrap().clone();
        let copie = modeles::composer(&livre, &v).unwrap();
        let y = ops::elements_of(&doc, ROOT_CANVAS).len() as f64 * 500.0;
        modeles::creer_carte(&doc, ROOT_CANVAS, (0.0, y, 9.0, 9.0), titre, &copie, None).unwrap()
    };
    poser("a.csv", "Intacte");
    let code = poser("b.csv", "Code changé");
    let mut c = cartes::lire(&doc, &code).unwrap();
    c.code.js = "autre()".into();
    cartes::remettre(&doc, &code, &c.code).unwrap();
    let droit = poser("c.csv", "Droit en plus");
    let mut m = cartes::lire(&doc, &droit).unwrap().manifeste.json();
    m["fichiers"] = json!(["c.csv", "plus.txt"]);
    cartes::ecrire_valeur(&doc, &droit, "manifeste", Some(&m)).unwrap();
    let lit = poser("d.csv", "Lit une note");
    let mut m = cartes::lire(&doc, &lit).unwrap().manifeste.json();
    m["lit"] = json!(["e1"]);
    cartes::ecrire_valeur(&doc, &lit, "manifeste", Some(&m)).unwrap();

    let garde = capturer(&doc, &vus(&doc), vec![], &TITRE, false).unwrap();
    let c = json!(garde.contenu.cartes);
    assert_eq!(c[0]["modele"], "tableau");
    assert_eq!(c[0]["parametres"], json!({ "fichier": "a.csv" }));
    assert_eq!(c[1]["modele"], "code-change");
    assert_eq!(c[2]["modele"], "droit-en-plus");
    assert_eq!(
        (&c[3]["modele"], &c[3]["parametres"]["fichier"]),
        (&json!("tableau"), &json!("d.csv"))
    );

    let neuf = projet();
    let ids = self::poser(&neuf, &garde, &[], true);
    let lue = |i: usize| cartes::lire(&neuf, &ids[i]).unwrap();
    assert_eq!(lue(1).code.js, "autre()");
    assert_eq!(modeles::valeurs(&neuf, &ids[1])["fichier"], "b.csv");
    assert_eq!(lue(1).manifeste.json()["fichiers"], json!(["b.csv"]));
    assert_eq!(
        lue(2).manifeste.json()["fichiers"],
        json!(["plus.txt", "c.csv"])
    );
    // Ses réglages marchent encore : un autre fichier remplace le sien.
    let m = vus(&neuf)
        .into_iter()
        .find(|(_, m)| m.id == "droit-en-plus")
        .unwrap();
    let v = json!({ "fichier": "e.csv" }).as_object().unwrap().clone();
    modeles::appliquer(&neuf, &ids[2], &m, &v, false).unwrap();
    assert_eq!(
        lue(2).manifeste.json()["fichiers"],
        json!(["e.csv", "plus.txt"])
    );
}

#[test]
fn a_shared_model_follows_the_kept_project() {
    let doc = projet();
    let commun =
        Modele::lire(&json!({ "id": "horloge", "nom": "Horloge", "version": 5, "html": "<p>h" }))
            .unwrap();
    let copie = (Niveau::Commun, commun.clone());
    let c = modeles::composer(&copie, &Map::new()).unwrap();
    modeles::creer_carte(&doc, ROOT_CANVAS, (0.0, 0.0, 9.0, 9.0), "H", &c, None).unwrap();
    let mut tous = vus(&doc);
    tous.push(copie.clone());
    let garde = capturer(&doc, &tous, vec![], &TITRE, false).unwrap();
    assert_eq!(garde.modeles, std::slice::from_ref(&commun));
    // Effacé depuis, la carte se garde quand même.
    let garde = capturer(&doc, &vus(&doc), vec![], &TITRE, false).unwrap();
    assert_eq!(
        (garde.modeles[0].id.as_str(), garde.modeles[0].html.as_str()),
        ("h", "<p>h")
    );
}

#[test]
fn a_plugin_model_becomes_an_ordinary_one_in_a_kept_project() {
    let doc = projet();
    let mut m =
        Modele::lire(&json!({ "id": "carte", "nom": "Météo", "version": 5, "html": "<p>m" }))
            .unwrap();
    m.id = "meteo:carte".into();
    m.manifeste = json!({ "plugin": "meteo" });
    let copie = (Niveau::Plugin, m);
    let c = modeles::composer(&copie, &Map::new()).unwrap();
    modeles::creer_carte(&doc, ROOT_CANVAS, (0.0, 0.0, 9.0, 9.0), "H", &c, None).unwrap();
    let mut tous = vus(&doc);
    tous.push(copie.clone());
    let garde = capturer(&doc, &tous, vec![], &TITRE, false).unwrap();
    assert_eq!(garde.modeles[0].id, "carte");
    assert_eq!(garde.modeles[0].manifeste["plugin"], "meteo");
    assert!(Modele::lire(&json!(garde.modeles[0])).is_ok());
}

#[test]
fn two_canvases_with_the_same_name_stay_two() {
    let doc = projet();
    let sous = |nom: &str, x: f64| {
        ops::create_subcanvas(&doc, ROOT_CANVAS, nom, x, 0.0)
            .unwrap()
            .0
    };
    let a = sous("Essais", 0.0);
    sous("essais", 300.0);
    sous("Essais 2", 600.0);
    sous(" !", 900.0);
    let long = "n".repeat(80);
    sous(&long, 1200.0);
    // Deux noms différents, un même identifiant.
    sous("?", 1500.0);
    let (dedans, _) = ops::create_subcanvas(&doc, &a, "Dedans", 0.0, 0.0).unwrap();
    ops::create_note(&doc, &dedans, 0.0, 0.0, " au fond ").unwrap();
    ops::create_note(&doc, &dedans, 0.0, 200.0, "  ").unwrap();
    // Un second portail vers le même canevas, et un vers un canevas d'ailleurs.
    for cible in [&a, &dedans] {
        let p = ops::create_element(&doc, ROOT_CANVAS, "portal", 0.0, 900.0, 9.0, 9.0, "").unwrap();
        ops::marquer(&doc, &p, "target", cible).unwrap();
    }
    let garde = capturer(&doc, &vus(&doc), vec![], &TITRE, false).unwrap();
    let noms: Vec<(&str, &str)> = garde
        .options
        .iter()
        .map(|o| (o.id.as_str(), o.contenu.canevas[0].nom.as_str()))
        .collect();
    let id40 = "n".repeat(40);
    assert_eq!(
        noms,
        [
            ("essais", "Essais"),
            ("essais-2", "essais 2"),
            ("essais-2-2", "Essais 2 2"),
            ("canevas", "!"),
            (id40.as_str(), long.as_str()),
            ("canevas-2", "?")
        ]
    );
    assert_eq!(garde.options[4].nom.len(), 60);
    let fond = &garde.options[0].contenu.canevas[0].contenu.canevas[0];
    assert_eq!(
        (fond.nom.as_str(), &fond.contenu.notes),
        ("Dedans", &vec!["au fond".to_string()])
    );
    let plan = garde.apercu(&garde.precochees()).unwrap();
    let canevas = |b: &&Boite| b.genre == Genre::Canevas;
    assert_eq!(plan.boites.iter().filter(canevas).count(), 6);
}

#[test]
fn a_canvas_without_a_name_gets_one() {
    let doc = projet();
    ops::create_subcanvas(&doc, ROOT_CANVAS, " ", 0.0, 0.0).unwrap();
    let garde = capturer(&doc, &vus(&doc), vec![], &TITRE, false).unwrap();
    assert_eq!(
        (garde.options[0].id.as_str(), garde.options[0].nom.as_str()),
        ("canevas", "Canevas")
    );
}

// --- Les cadres ----------------------------------------------------------------

/// Un modèle dont le contenu a un cadre, et une option qui le complète.
fn encadre() -> Value {
    let mut v = petit();
    v["contenu"]["cadres"] = json!([{ "titre": "Idées", "plie": true, "contenu": {
        "notes": ["Un"], "cartes": [{ "modele": "maison", "titre": "M" }] } }]);
    v["options"][1]["contenu"] = json!({ "cadres": [
        { "titre": " idées ", "contenu": { "notes": ["Un", "Deux"],
          "canevas": [{ "nom": "Fond", "contenu": { "notes": ["Loin"] } }] } },
        { "titre": "Vide" }] });
    v
}

#[test]
fn a_model_poses_its_frames_with_their_content() {
    let m = lu(encadre());
    assert_eq!(lu(json!(m)), m);
    let c = m.composer(&textes(&["z"]), true).contenu;
    let cadres: Vec<_> = c
        .cadres
        .iter()
        .map(|x| (x.titre.as_str(), x.plie))
        .collect();
    assert_eq!(cadres, [("Idées", true), ("Vide", false)]);
    assert_eq!(c.cadres[0].contenu.notes, ["Un", "Deux"]);
    let doc = projet();
    let ids = poser(&doc, &m, &textes(&["z"]), true);
    // La note, le tableau ; le cadre et ses quatre ; le cadre vide.
    assert_eq!(ids.len(), 8);
    let la = elements_in_reading_order(&doc, ROOT_CANVAS);
    let e = |titre: &str| la.iter().find(|e| e.text == titre).unwrap();
    let cadre = e("Idées");
    assert_eq!((cadre.kind.as_str(), cadre.plie), ("cadre", true));
    let dedans: Vec<_> = la
        .iter()
        .filter(|x| x.cadre.as_ref() == Some(&cadre.id))
        .collect();
    let titres: Vec<_> = dedans.iter().map(|x| x.text.as_str()).collect();
    assert_eq!(titres, ["Un", "Deux", "Fond", "M"]);
    assert_eq!(
        (e("But").cadre.as_ref(), e("Vide").cadre.as_ref()),
        (None, None)
    );
    // Serré autour de son contenu, et rien ne se touche hors du cadre.
    crate::cadres::ajuster(&doc, &cadre.id).unwrap();
    let serre = ops::element_info(&doc, &cadre.id).unwrap();
    // Un portail est 20 pixels moins large que sa place.
    assert_eq!((serre.x, serre.y, serre.w + 20.0, serre.h), cadre.boite());
    assert_eq!((e("Vide").w, e("Vide").h), crate::cadres::VIDE);
    let libres: Vec<_> = la.iter().filter(|x| x.cadre.is_none()).collect();
    assert_eq!(libres.len(), 4);
    for (i, a) in libres.iter().enumerate() {
        for b in &libres[..i] {
            assert!(!crate::places::se_touchent(a.boite(), b.boite(), 40.0));
        }
    }
    // L'aperçu montre la même chose.
    let plan = m.apercu(&textes(&["z"])).unwrap();
    let b = plan.boites.iter().find(|b| b.titre == "Idées").unwrap();
    assert_eq!(
        (b.genre, b.plie, b.w, b.h),
        (Genre::Cadre, true, cadre.w, cadre.h)
    );
    assert_eq!(b.plan.as_ref().unwrap().boites.len(), 4);
    assert_eq!(json!(b)["plie"], true);
    assert_eq!(json!(plan.boites[0]).get("plie"), None);
}

#[test]
fn what_a_frame_lacks_comes_in_a_new_one() {
    let m = lu(encadre());
    let doc = projet();
    poser(&doc, &m, &textes(&["z"]), true);
    assert!(poser(&doc, &m, &textes(&["z"]), true).is_empty());
    let la = elements_in_reading_order(&doc, ROOT_CANVAS);
    let e = |titre: &str| la.iter().find(|e| e.text == titre).unwrap();
    ops::delete_element(&doc, &e("Un").id).unwrap();
    // Le sous-canevas du cadre est là : il se complète sur place.
    let fond = e("Fond").target.clone().unwrap();
    let loin = ops::elements_of(&doc, &fond).remove(0);
    ops::delete_element(&doc, &loin).unwrap();
    // Rangée dans un autre cadre, une note libre n'est pas répétée.
    crate::cadres::ajouter(&doc, &e("Vide").id, &[e("But").id.clone()]).unwrap();
    let ids = poser(&doc, &m, &textes(&["z"]), true);
    let poses: Vec<_> = ids
        .iter()
        .map(|i| ops::element_info(&doc, i).unwrap())
        .collect();
    let titres: Vec<_> = poses.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(titres, ["Un", "Idées", "Loin"]);
    assert_eq!(poses[0].cadre, Some(poses[1].id.clone()));
    assert_ne!(poses[1].id, e("Idées").id);
}

#[test]
fn only_a_frame_stands_for_a_frame() {
    let contenu: Contenu =
        serde_json::from_value(json!({ "cadres": [{ "titre": "Idées" }] })).unwrap();
    let doc = projet();
    // Ni une note du même texte, ni un cadre d'un autre titre.
    ops::create_note(&doc, ROOT_CANVAS, 0.0, 0.0, "Idées").unwrap();
    crate::cadres::creer(&doc, ROOT_CANVAS, "Autre", &[]).unwrap();
    let completer = || completer(&doc, ROOT_CANVAS, &contenu, &[], None).unwrap();
    let ids = completer();
    assert_eq!(ids.len(), 1);
    let e = ops::element_info(&doc, &ids[0]).unwrap();
    assert_eq!((e.kind.as_str(), e.text.as_str()), ("cadre", "Idées"));
    assert!(completer().is_empty());
}

#[test]
fn canvases_of_the_same_name_are_one_in_a_new_frame_too() {
    let de: Contenu = serde_json::from_value(json!({ "cadres": [{ "titre": "F", "contenu": {
        "canevas": [
            { "nom": "Atelier", "contenu": { "notes": ["Ici"] } },
            { "nom": " atelier ", "contenu": { "notes": ["Là"] } }
        ] } }] }))
    .unwrap();
    let mut c = Contenu::default();
    fusionner(&mut c, &de);
    let canevas = &c.cadres[0].contenu.canevas;
    assert_eq!(canevas.len(), 1);
    assert_eq!(canevas[0].contenu.notes, ["Ici", "Là"]);
}

#[test]
fn frames_are_checked_and_counted_like_the_rest() {
    let refus = |f: &dyn Fn(&mut Value)| {
        let mut v = encadre();
        f(&mut v);
        ModeleDeProjet::lire(&v).unwrap_err()
    };
    assert_eq!(
        refus(&|m| m["contenu"]["cadres"][0]["contenu"]["cadres"] = json!([{ "titre": "X" }])),
        "Un cadre n'entre pas dans un autre cadre."
    );
    let nom = "Un sous-canevas a un nom.";
    let sans = json!([{ "nom": "" }]);
    assert_eq!(
        refus(&|m| m["contenu"]["cadres"][0]["contenu"]["canevas"] = sans.clone()),
        nom
    );
    // 1 carte, 1 cadre et ses 2 ; 2 cadres, 3 et 1 ; et les 8 de `petit`.
    let mut v = encadre();
    v["contenu"]["notes"] = json!(vec!["x"; 982]);
    lu(v.clone());
    v["contenu"]["notes"] = json!(vec!["x"; 983]);
    assert_eq!(
        ModeleDeProjet::lire(&v).unwrap_err(),
        "Un modèle de projet pose 1000 éléments au plus."
    );
    // Une carte faite maison employée dans un cadre entre dans le projet, sous
    // un autre nom si le sien est pris.
    let m = lu(encadre());
    let doc = projet();
    let autre = Modele {
        html: "autre".into(),
        ..m.modeles[0].clone()
    };
    modeles::enregistrer(&doc, &autre).unwrap();
    poser(&doc, &m, &[], true);
    let la = elements_in_reading_order(&doc, ROOT_CANVAS);
    let carte = la.iter().find(|e| e.text == "M").unwrap();
    assert_eq!(modeles::lien(&doc, &carte.id).unwrap().id, "maison-2");
}

#[test]
fn a_kept_project_keeps_its_frames() {
    let doc = projet();
    poser(&doc, &lu(encadre()), &textes(&["a", "z"]), true);
    let garde = capturer(&doc, &vus(&doc), vec![], &TITRE, false).unwrap();
    // Le sous-canevas du cadre y reste ; « Atelier », libre, est une option.
    let options: Vec<_> = garde.options.iter().map(|o| o.nom.as_str()).collect();
    assert_eq!(options, ["Atelier"]);
    let c = &garde.contenu;
    assert_eq!(c.notes, ["But"]);
    let cadres: Vec<_> = c
        .cadres
        .iter()
        .map(|x| (x.titre.as_str(), x.plie))
        .collect();
    assert_eq!(cadres, [("Idées", true), ("Vide", false)]);
    let idees = &c.cadres[0].contenu;
    assert_eq!(idees.notes, ["Un", "Deux"]);
    assert_eq!(idees.cartes[0].titre, "M");
    assert_eq!(idees.canevas[0].contenu.notes, ["Loin"]);
    // Reposé ailleurs, le même projet.
    let doc2 = projet();
    poser(&doc2, &garde, &textes(&["atelier"]), true);
    let vu = |d: &LoroDoc| {
        let la = elements_in_reading_order(d, ROOT_CANVAS);
        let nom = |c: &Option<String>| {
            c.as_ref()
                .map(|c| la.iter().find(|e| e.id == *c).unwrap().text.clone())
        };
        let mut l: Vec<_> = la
            .iter()
            .map(|e| (e.text.clone(), nom(&e.cadre), e.plie))
            .collect();
        l.sort();
        l
    };
    assert_eq!(vu(&doc2), vu(&doc));
}
