//! Cartes HTML/JS (chantier 4a, `docs/cartes.md`) : les outils MCP des
//! cartes, leur historique, leurs erreurs, leurs droits (réseau, écriture hors
//! de la carte, demander à un agent) et l'origine des cartes. Toujours le faux
//! harness de `chat.rs`.

use binome_core::loro::{ExportMode, LoroDoc};
use binome_core::protocol::Frame;

use super::*;

/// Une carte simple créée par `a1` : son id.
async fn carte(e: &Env, args: Value) -> String {
    let text = e.ok("a1", "creer_carte", args).await;
    second_word(&text)
}

fn simple() -> Value {
    json!({ "titre": "Compteur", "html": "<p id=\"n\">0</p>", "css": "p { margin: 0 }", "js": "binome.etat.lire();", "x": 0, "y": 0 })
}

impl Env {
    /// Une requête HTTP authentifiée vers l'API des cartes du projet.
    fn cartes_url(&self, carte: &str, rest: &str) -> String {
        format!(
            "http://{}/api/projects/{}/cartes/{carte}{rest}",
            self.host, self.project
        )
    }

    async fn post_carte(&self, carte: &str, rest: &str, body: Value) -> reqwest::Response {
        http()
            .post(self.cartes_url(carte, rest))
            .header("x-binome-token", TOKEN)
            .json(&body)
            .send()
            .await
            .unwrap()
    }

    async fn get_carte(&self, carte: &str, rest: &str) -> reqwest::Response {
        http()
            .get(self.cartes_url(carte, rest))
            .header("x-binome-token", TOKEN)
            .send()
            .await
            .unwrap()
    }

    /// La carte telle que le document la garde.
    fn lue(&self, id: &str) -> binome_core::cartes::Carte {
        self.doc(|d| binome_core::cartes::lire(d, id).unwrap())
    }

    /// Le JSON d'un élément du document.
    pub(super) fn element_json(&self, id: &str) -> Value {
        self.doc(|d| serde_json::to_value(d.get_deep_value()).unwrap())["elements"][id].clone()
    }

    /// Démarre l'origine des cartes : son adresse.
    /// La politique de la page de Binome (`chemin`) sur les cadres.
    async fn cadres_permis(&self, chemin: &str) -> String {
        let r = http()
            .get(format!("http://{}{chemin}", self.host))
            .send()
            .await
            .unwrap();
        assert_eq!(r.headers()["x-frame-options"], "DENY", "{chemin}");
        r.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .to_string()
    }

    pub(super) async fn cartes_origine(&self) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
        tokio::spawn(binome_server::serve_cards(listener, self.state.clone()));
        host
    }

    /// Les messages du fil écrits par Binome qui contiennent `text`.
    async fn system_messages(&self, text: &str) -> Vec<Value> {
        messages(&self.history().await)
            .into_iter()
            .filter(|m| m["authorKind"] == "system" && m["text"].as_str().unwrap().contains(text))
            .collect()
    }
}

/// Envoie au moteur une modification de l'humain, faite sur sa copie.
async fn human_edit(e: &Env, c: &mut Client, f: impl FnOnce(&LoroDoc)) {
    let doc = LoroDoc::new();
    doc.import(&e.state.room(&e.project).unwrap().snapshot().unwrap())
        .unwrap();
    let before = doc.oplog_vv();
    f(&doc);
    doc.commit();
    let update = doc.export(ExportMode::updates(&before)).unwrap();
    c.ws.send(Message::Binary(Frame::Update(update).encode().into()))
        .await
        .unwrap();
}

/// Attend que `ok` soit vrai de l'état de la salle.
pub(super) async fn wait_for(what: &str, mut ok: impl FnMut() -> bool) {
    for _ in 0..100 {
        if ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{what}");
}

fn is_permission(v: &Value) -> bool {
    v["type"] == "permission"
}

// --- Créer, lire, modifier ---------------------------------------------------

#[tokio::test]
async fn an_agent_creates_a_card_that_everyone_sees() {
    let e = env(two_agents()).await;
    let text = e.ok("a1", "creer_carte", simple()).await;
    let id = second_word(&text);
    assert_eq!(
        text,
        format!("Carte {id} créée sur « Canevas principal » en (0, 0).")
    );
    let el = e.element_json(&id);
    assert_eq!(el["kind"], "carte");
    assert_eq!(el["text"], "Compteur");
    assert_eq!(el["html"], "<p id=\"n\">0</p>");
    assert_eq!(el["css"], "p { margin: 0 }");
    assert_eq!(el["js"], "binome.etat.lire();");
    assert_eq!(el["manifeste"], json!({}));
    assert_eq!(el["etat"], json!({}));
    assert_eq!(el["createur"], "a1");
    assert_eq!(
        (el["w"].clone(), el["h"].clone()),
        (json!(360.0), json!(240.0))
    );
    assert_eq!(e.journal_tail().summary, "carte créée");
    assert_eq!(e.journal_tail().actor_name, "Assistant");
    // lire_canevas la liste comme les autres éléments.
    let canvas = e.ok("a1", "lire_canevas", json!({})).await;
    assert!(
        canvas.contains(&format!("- carte {id} en (0, 0), 360×240 : Compteur")),
        "{canvas}"
    );
    // Sans x ni y, à droite du contenu ; css et js facultatifs.
    let text = e
        .ok(
            "a2",
            "creer_carte",
            json!({ "titre": "Deux", "html": "<p>2</p>", "largeur": 100, "hauteur": 50 }),
        )
        .await;
    let deux = second_word(&text);
    assert!(text.ends_with("en (400, 0)."), "{text}");
    let el = e.element_json(&deux);
    assert_eq!(
        (el["css"].clone(), el["js"].clone()),
        (json!(""), json!(""))
    );
    assert_eq!(
        (el["w"].clone(), el["h"].clone()),
        (json!(100.0), json!(50.0))
    );
    assert_eq!(el["createur"], "a2");
}

#[tokio::test]
async fn creating_a_card_checks_its_arguments() {
    let e = env(two_agents()).await;
    assert_eq!(
        e.fails("a1", "creer_carte", json!({ "html": "x" })).await,
        "Argument « titre » manquant ou invalide (texte attendu)."
    );
    assert_eq!(
        e.fails("a1", "creer_carte", json!({ "titre": "t" })).await,
        "Argument « html » manquant ou invalide (texte attendu)."
    );
    assert_eq!(
        e.fails(
            "a1",
            "creer_carte",
            json!({ "titre": "t", "html": "x", "js": 3 })
        )
        .await,
        "Argument « js » invalide (texte attendu)."
    );
    assert_eq!(
        e.fails(
            "a1",
            "creer_carte",
            json!({ "titre": "t", "html": "x", "largeur": 10 })
        )
        .await,
        "La largeur et la hauteur doivent faire au moins 20 pixels."
    );
    assert_eq!(
        e.fails(
            "a1",
            "creer_carte",
            json!({ "titre": "t", "html": "x", "manifeste": { "lire": [] } })
        )
        .await,
        "Clé inconnue dans le manifeste : « lire ». Clés possibles : lit, modifie, reseau, bibliotheques, crates, publie, ecoute, tunnels, fichiers, fichiersEcrits, apercu, navigateur, code, terminal, fichier, connaissances, methodes, recherche, qualite, equipe, tournoi, croquis, image, memoire, flux, editeurFlux, textes, backend."
    );
    assert!(
        e.fails(
            "a1",
            "creer_carte",
            json!({ "titre": "t", "html": "x", "canevas": "Nulle part" })
        )
        .await
        .starts_with("Canevas introuvable")
    );
    assert_eq!(e.doc(|d| binome_core::ops::elements_of(d, "root").len()), 0);
}

#[tokio::test]
async fn a_card_is_read_with_its_code_and_its_state() {
    let e = env(two_agents()).await;
    let id = carte(
        &e,
        json!({ "titre": "Météo", "html": "<p>x</p>", "js": "go()", "manifeste": { "lit": ["n1"] }, "x": 5, "y": 6 }),
    )
    .await;
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": id, "etat": { "ville": "Lyon" } }),
    )
    .await;
    assert_eq!(
        e.ok("a2", "lire_carte", json!({ "id": id })).await,
        format!(
            "Carte « Météo » ({id}) sur « Canevas principal » en (5, 6), 360×240, créée par Assistant.\nManifeste : {{\"lit\":[\"n1\"]}}\nRéseau : aucun\nErreurs : 0\nVersion : 1 (historique_carte pour les autres)\nÉtat : {{\"ville\":\"Lyon\"}}\n--- html ---\n<p>x</p>\n--- css ---\n\n--- js ---\ngo()"
        )
    );
    let note = second_word(
        &e.ok(
            "a1",
            "ajouter_note",
            json!({ "texte": "n", "x": 900, "y": 0 }),
        )
        .await,
    );
    assert_eq!(
        e.fails("a1", "lire_carte", json!({ "id": note })).await,
        format!("« {note} » n'est pas une carte. Utilise lire_canevas pour voir les ids.")
    );
    assert_eq!(
        e.fails("a1", "lire_carte", json!({ "id": "absent" })).await,
        "« absent » n'est pas une carte. Utilise lire_canevas pour voir les ids."
    );
}

#[tokio::test]
async fn a_card_is_changed_by_targeted_replacements() {
    let e = env(two_agents()).await;
    let id = carte(&e, simple()).await;
    assert_eq!(
        e.ok(
            "a2",
            "modifier_carte",
            json!({ "id": id, "remplacements": [
                { "avant": ">0<", "après": ">zéro<" },
                { "champ": "css", "avant": "margin: 0", "apres": "margin: var(--space-8)" }
            ] }),
        )
        .await,
        format!("Carte {id} modifiée.")
    );
    let c = e.lue(&id);
    assert_eq!(c.code.html, "<p id=\"n\">zéro</p>");
    assert_eq!(c.code.css, "p { margin: var(--space-8) }");
    assert_eq!(e.journal_tail().summary, "carte modifiée");
    assert_eq!(e.journal_tail().actor_name, "Critique");
    // Rien d'appliqué si un remplacement échoue.
    assert_eq!(
        e.fails(
            "a1",
            "modifier_carte",
            json!({ "id": id, "remplacements": [
                { "avant": "zéro", "après": "un" },
                { "avant": "absent", "après": "x" }
            ] }),
        )
        .await,
        "Remplacement 2 : « avant » est introuvable dans html, css et js."
    );
    assert_eq!(e.lue(&id).code.html, "<p id=\"n\">zéro</p>");
    // Titre, état et manifeste.
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": id, "titre": "Total", "etat": { "n": 3, "vieux": 1 }, "manifeste": { "bibliotheques": ["d3"] } }),
    )
    .await;
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": id, "etat": { "vieux": null } }),
    )
    .await;
    let c = e.lue(&id);
    assert_eq!(c.element.text, "Total");
    assert_eq!(Value::Object(c.etat), json!({ "n": 3 }));
    assert_eq!(c.manifeste.bibliotheques, ["d3"]);
}

/// Le dictionnaire d'une carte ne remplit pas ce que lit un agent, et ne se perd
/// pas quand il change autre chose.
#[tokio::test]
async fn the_translations_of_a_card_are_summed_up_and_kept() {
    let e = env(two_agents()).await;
    let textes = json!({ "en": { "Ajouter": "Add", "Retirer": "Remove" } });
    let id = carte(
        &e,
        json!({ "titre": "t", "html": "x", "manifeste": { "lit": ["n1"], "textes": textes } }),
    )
    .await;
    let lue = e.ok("a1", "lire_carte", json!({ "id": id })).await;
    assert!(lue.contains("Manifeste : {\"lit\":[\"n1\"]}\n"), "{lue}");
    assert!(lue.contains("Textes traduits : en (2)"), "{lue}");
    assert!(!lue.contains("Remove"), "{lue}");
    let changer = async |manifeste: Value| {
        e.ok(
            "a1",
            "modifier_carte",
            json!({ "id": id, "manifeste": manifeste }),
        )
        .await;
        e.lue(&id).manifeste.json()
    };
    assert_eq!(changer(json!({})).await, json!({ "textes": textes }));
    let neufs = json!({ "textes": { "en": { "Ajouter": "Add it" } } });
    assert_eq!(changer(neufs.clone()).await, neufs);
    assert_eq!(changer(json!({ "textes": {} })).await, json!({}));
}

#[tokio::test]
async fn modifying_a_card_checks_its_arguments() {
    let e = env(two_agents()).await;
    let id = carte(&e, simple()).await;
    let fails = |args: Value| e.fails("a1", "modifier_carte", args);
    assert_eq!(
        fails(json!({ "id": id })).await,
        "Rien à modifier : donne remplacements, titre, manifeste, etat ou parametres."
    );
    assert_eq!(
        fails(json!({ "id": id, "etat": [1] })).await,
        "Argument « etat » invalide (objet { clé: valeur } attendu)."
    );
    assert_eq!(
        fails(json!({ "id": id, "remplacements": "tout" })).await,
        "Argument « remplacements » invalide (liste de { champ?, avant, après } attendue)."
    );
    assert_eq!(
        fails(json!({ "id": id, "manifeste": { "reseau": ["ftp://x"] } })).await,
        "Origine invalide : « ftp://x » (http://hôte ou https://hôte, port facultatif, ou *)."
    );
    assert_eq!(
        fails(json!({ "id": id, "titre": 3 })).await,
        "Argument « titre » invalide (texte attendu)."
    );
    assert_eq!(
        fails(json!({ "id": "absent", "titre": "x" })).await,
        "« absent » n'est pas une carte. Utilise lire_canevas pour voir les ids."
    );
}

#[tokio::test]
async fn a_card_that_writes_its_own_colors_is_flagged() {
    let e = env(two_agents()).await;
    let text = e
        .ok(
            "a1",
            "creer_carte",
            json!({ "titre": "Rouge", "html": "<p>x</p>", "css": "p { color: #ff0000; background: black }" }),
        )
        .await;
    let id = second_word(&text);
    assert!(
        text.ends_with(" Attention : la carte écrit ses propres couleurs (#ff0000, black) ; prends les jetons de /binome.css (var(--accent-surface), var(--text)…) ou binome.theme.couleur()."),
        "{text}"
    );
    assert_eq!(
        e.element_json(&id)["couleursPropres"],
        json!(["#ff0000", "black"])
    );
    assert!(
        e.ok("a1", "lire_carte", json!({ "id": id }))
            .await
            .contains("\nCouleurs propres : #ff0000, black\n")
    );
    // Le titre seul ne touche pas au code : pas d'avertissement.
    assert_eq!(
        e.ok(
            "a1",
            "modifier_carte",
            json!({ "id": id, "titre": "Rouge vif" })
        )
        .await,
        format!("Carte {id} modifiée.")
    );
    // Le code change mais garde ses couleurs : l'avertissement revient.
    let text = e
        .ok(
            "a1",
            "modifier_carte",
            json!({ "id": id, "remplacements": [{ "avant": "<p>x</p>", "après": "<p>y</p>" }] }),
        )
        .await;
    assert!(text.ends_with("ou binome.theme.couleur()."), "{text}");
    // Corrigée, la marque s'en va.
    let text = e
        .ok(
            "a1",
            "modifier_carte",
            json!({ "id": id, "remplacements": [{ "avant": "#ff0000; background: black", "après": "var(--danger)" }] }),
        )
        .await;
    assert_eq!(text, format!("Carte {id} modifiée."));
    assert!(e.element_json(&id).get("couleursPropres").is_none());
}

#[tokio::test]
async fn a_human_edit_of_the_code_is_analysed_too() {
    let e = env(two_agents()).await;
    let id = carte(&e, simple()).await;
    let mut c = e.join("Maître").await;
    let card = id.clone();
    human_edit(&e, &mut c, move |d| {
        binome_core::cartes::texte(d, &card, binome_core::cartes::Champ::Css)
            .unwrap()
            .insert(0, "b { color: teal } ")
            .unwrap();
    })
    .await;
    wait_for("couleurs repérées", || {
        e.element_json(&id)["couleursPropres"] == json!(["teal"])
    })
    .await;
    let versions = e.ok("a1", "historique_carte", json!({ "id": id })).await;
    assert!(
        versions.starts_with("- v2, ")
            && versions.contains(", Maître : modifiée par l'humain\n- v1, "),
        "{versions}"
    );
}

#[tokio::test]
async fn an_archived_project_refuses_card_writes() {
    let e = env(two_agents()).await;
    let id = carte(&e, simple()).await;
    let res = e
        .put_project(json!({ "agents": two_agents(), "archived": true }))
        .await;
    assert!(res.status().is_success());
    for (tool, args) in [
        ("creer_carte", simple()),
        ("modifier_carte", json!({ "id": id, "titre": "x" })),
        ("revenir_carte", json!({ "id": id, "version": 1 })),
    ] {
        assert_eq!(
            e.fails("a1", tool, args).await,
            "Le projet est archivé : il est en lecture seule pour les agents.",
            "{tool}"
        );
    }
    // La lecture reste.
    e.ok("a1", "lire_carte", json!({ "id": id })).await;
    e.ok("a1", "erreurs_carte", json!({ "id": id })).await;
    e.ok("a1", "historique_carte", json!({ "id": id })).await;
}

// --- Historique -----------------------------------------------------------------

#[tokio::test]
async fn every_change_of_the_code_is_a_version_one_can_go_back_to() {
    let e = env(two_agents()).await;
    let id = carte(&e, simple()).await;
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": id, "remplacements": [{ "champ": "js", "avant": "lire", "après": "casse" }] }),
    )
    .await;
    // Un changement de l'état ou du titre n'est pas une version.
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": id, "etat": { "a": 1 }, "titre": "Autre" }),
    )
    .await;
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": id, "manifeste": { "lit": ["x"] } }),
    )
    .await;
    let h = e.ok("a1", "historique_carte", json!({ "id": id })).await;
    let lines: Vec<&str> = h.lines().collect();
    assert_eq!(lines.len(), 3, "{h}");
    assert!(
        lines[0].starts_with("- v3, ") && lines[0].ends_with(", Assistant : manifeste"),
        "{h}"
    );
    assert!(
        lines[1].ends_with(", Assistant : remplacements (js)"),
        "{h}"
    );
    assert!(lines[2].ends_with(", Assistant : création"), "{h}");
    assert_eq!(
        lines[2].len(),
        "- v1, 2026-12-21 10:04, Assistant : création".len()
    );

    assert_eq!(
        e.ok("a2", "revenir_carte", json!({ "id": id, "version": 1 }))
            .await,
        format!("Carte {id} revenue à la version 1.")
    );
    let c = e.lue(&id);
    assert_eq!(c.code.js, "binome.etat.lire();");
    assert_eq!(c.manifeste, binome_core::cartes::Manifest::default());
    let h = e.ok("a1", "historique_carte", json!({ "id": id })).await;
    assert!(
        h.starts_with("- v4, ")
            && h.lines()
                .next()
                .unwrap()
                .ends_with(", Critique : retour à la version 1"),
        "{h}"
    );
    assert_eq!(
        e.fails("a1", "revenir_carte", json!({ "id": id, "version": 9 }))
            .await,
        "La carte n'a pas de version 9 : vois historique_carte."
    );
    assert_eq!(
        e.fails("a1", "revenir_carte", json!({ "id": id, "version": "un" }))
            .await,
        "Argument « version » invalide (entier attendu)."
    );

    // Par HTTP pour l'interface.
    let liste: Value = e.get_carte(&id, "/versions").await.json().await.unwrap();
    assert_eq!(liste.as_array().unwrap().len(), 4);
    assert_eq!(liste[0]["n"], 4);
    assert_eq!(liste[0]["actorName"], "Critique");
    assert_eq!(liste[3]["summary"], "création");
    let v2: Value = e.get_carte(&id, "/versions/2").await.json().await.unwrap();
    assert_eq!(v2["js"], "binome.etat.casse();");
    assert_eq!(e.get_carte(&id, "/versions/12").await.status(), 404);
    let res = e.post_carte(&id, "/versions/2/retour", json!({})).await;
    assert_eq!(res.status(), 200);
    assert_eq!(e.lue(&id).code.js, "binome.etat.casse();");
    assert_eq!(e.journal_tail().actor_kind, "human");
    assert_eq!(e.journal_tail().actor_name, "Humain");
    // Le nom de l'humain, s'il est donné et non vide.
    e.post_carte(&id, "/versions/3/retour", json!({ "nom": "Alice" }))
        .await;
    assert_eq!(e.journal_tail().actor_name, "Alice");
    e.post_carte(&id, "/versions/2/retour", json!({ "nom": "  " }))
        .await;
    assert_eq!(e.journal_tail().actor_name, "Humain");
    assert_eq!(
        e.post_carte(&id, "/versions/77/retour", json!({}))
            .await
            .status(),
        404
    );
    assert_eq!(e.get_carte("absente", "/versions").await.status(), 404);
}

#[tokio::test]
async fn the_history_can_be_turned_off_for_the_project() {
    let e = env(two_agents()).await;
    let res = e
        .put_project(json!({ "agents": two_agents(), "cardHistory": false }))
        .await;
    assert!(res.status().is_success());
    let id = carte(&e, simple()).await;
    assert_eq!(
        e.ok("a1", "historique_carte", json!({ "id": id })).await,
        "Historique désactivé dans les réglages du projet."
    );
    assert!(
        !e.ok("a1", "lire_carte", json!({ "id": id }))
            .await
            .contains("Version :")
    );
    assert_eq!(
        e.fails("a1", "revenir_carte", json!({ "id": id, "version": 1 }))
            .await,
        "La carte n'a pas de version 1 : vois historique_carte."
    );
    // Un agent ne peut pas le régler pour lui.
    let mut agents = two_agents();
    agents[0]["cardHistory"] = json!(true);
    let res = e.put_project(json!({ "agents": agents })).await;
    assert_eq!(res.status(), 400);
}

// --- Erreurs ------------------------------------------------------------------

#[tokio::test]
async fn the_creator_hears_of_the_first_error_and_reads_the_others() {
    let e = env(two_agents()).await;
    let id = carte(&e, simple()).await;
    assert_eq!(
        e.ok("a2", "erreurs_carte", json!({ "id": id })).await,
        "Aucune erreur depuis la dernière modification."
    );
    let erreur = json!({ "message": "TypeError: x is undefined", "champ": "js", "ligne": 12, "colonne": 5, "pile": "TypeError: x is undefined\n    at draw (carte:14:3)\n    at carte:20:1" });
    for _ in 0..3 {
        let res = e.post_carte(&id, "/erreurs", erreur.clone()).await;
        assert_eq!(res.status(), 204);
    }
    e.post_carte(
        &id,
        "/erreurs",
        json!({ "message": "La carte ne répondait plus.", "champ": "page" }),
    )
    .await;
    let told = e
        .wait_history("l'agent est prévenu", |h| {
            messages(h).iter().any(|m| {
                m["authorKind"] == "system" && m["text"].as_str().unwrap().contains("a une erreur")
            })
        })
        .await;
    let told: Vec<Value> = messages(&told)
        .into_iter()
        .filter(|m| {
            m["authorKind"] == "system" && m["text"].as_str().unwrap().contains("a une erreur")
        })
        .collect();
    assert_eq!(told.len(), 1, "une seule fois : {told:#?}");
    assert_eq!(
        told[0]["text"],
        format!(
            "@Assistant La carte « Compteur » ({id}) a une erreur : TypeError: x is undefined (js ligne 12). Lis le détail avec erreurs_carte et corrige-la avec modifier_carte."
        )
    );
    assert_eq!(
        e.ok("a2", "erreurs_carte", json!({ "id": id })).await,
        "- js ligne 12, colonne 5 (×3) : TypeError: x is undefined\n    at draw (carte:14:3)\n- page : La carte ne répondait plus."
    );
    assert!(
        e.ok("a1", "lire_carte", json!({ "id": id }))
            .await
            .contains("\nErreurs : 2 (erreurs_carte pour le détail)\n")
    );
    // Une modification du code vide la liste ; la prochaine erreur prévient à nouveau.
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": id, "remplacements": [{ "avant": "lire", "après": "lire " }] }),
    )
    .await;
    assert_eq!(
        e.ok("a2", "erreurs_carte", json!({ "id": id })).await,
        "Aucune erreur depuis la dernière modification."
    );
    e.post_carte(
        &id,
        "/erreurs",
        json!({ "message": "SyntaxError", "champ": "html", "ligne": 2 }),
    )
    .await;
    e.wait_history("prévenu deux fois", |h| {
        messages(h)
            .iter()
            .filter(|m| {
                m["authorKind"] == "system" && m["text"].as_str().unwrap().contains("a une erreur")
            })
            .count()
            == 2
    })
    .await;
    assert_eq!(
        e.system_messages("SyntaxError (html ligne 2)").await.len(),
        1
    );
}

#[tokio::test]
async fn errors_are_checked_kept_bounded_and_a_human_card_tells_nobody() {
    let e = env(two_agents()).await;
    let id = carte(&e, simple()).await;
    assert_eq!(
        e.post_carte(&id, "/erreurs", json!({ "ligne": 1 }))
            .await
            .status(),
        400
    );
    assert_eq!(
        e.post_carte("absente", "/erreurs", json!({ "message": "x" }))
            .await
            .status(),
        404
    );
    for i in 0..60 {
        e.post_carte(&id, "/erreurs", json!({ "message": format!("erreur {i}") }))
            .await;
    }
    let list = e.ok("a1", "erreurs_carte", json!({ "id": id })).await;
    assert_eq!(list.lines().count(), 50, "{list}");
    assert!(
        list.starts_with("- erreur 10\n"),
        "les plus anciennes partent : {list}"
    );
    // Un message trop long est coupé.
    e.post_carte(&id, "/erreurs", json!({ "message": "é".repeat(3000) }))
        .await;
    let list = e.ok("a1", "erreurs_carte", json!({ "id": id })).await;
    assert!(
        list.ends_with(&format!("- {}…", "é".repeat(1000))),
        "{}",
        &list[list.len() - 20..]
    );

    // Une carte de l'humain : personne n'est prévenu.
    let mut c = e.join("Maître").await;
    human_edit(&e, &mut c, |d| {
        binome_core::cartes::creer(
            d,
            "root",
            (0.0, 500.0, 100.0, 100.0),
            "Humaine",
            &binome_core::cartes::Code::default(),
            &binome_core::cartes::Manifest::default(),
            None,
        )
        .unwrap();
    })
    .await;
    let trouver = || {
        e.doc(|d| {
            binome_core::ops::elements_of(d, "root")
                .into_iter()
                .find(|i| binome_core::ops::element_info(d, i).unwrap().text == "Humaine")
        })
    };
    wait_for("la carte de l'humain arrive", || trouver().is_some()).await;
    let humaine = trouver().unwrap();
    e.post_carte(&humaine, "/erreurs", json!({ "message": "Oups" }))
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(e.system_messages("Humaine").await.is_empty());
    assert_eq!(
        e.ok("a1", "erreurs_carte", json!({ "id": humaine })).await,
        "- Oups"
    );
}

#[tokio::test]
async fn an_error_of_a_card_whose_creator_left_tells_nobody() {
    let e = env(two_agents()).await;
    let id = carte(&e, simple()).await;
    // Le créateur (a1) quitte le projet : seul Critique reste.
    let res = e
        .put_project(json!({ "agents": [two_agents()[1].clone()] }))
        .await;
    assert!(res.status().is_success());
    let res = e
        .post_carte(&id, "/erreurs", json!({ "message": "Oups" }))
        .await;
    assert_eq!(res.status(), 204);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(e.system_messages("Compteur").await.is_empty());
}

// --- Réseau -----------------------------------------------------------------------

#[tokio::test]
async fn a_card_that_wants_the_network_waits_for_the_human() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let args = json!({ "titre": "Météo", "html": "<p>x</p>", "manifeste": { "reseau": ["https://api.exemple.fr/v1"] } });
    let text = e.ok("a1", "creer_carte", args.clone()).await;
    let id = second_word(&text);
    assert!(
        text.ends_with(
            " Elle demande le réseau (https://api.exemple.fr) : l'humain doit l'accorder."
        ),
        "{text}"
    );
    let p = c.expect("demande du réseau", is_permission).await;
    assert_eq!(p["kind"], "network");
    assert_eq!(p["agentId"], "a1");
    assert_eq!(
        p["title"],
        "La carte « Météo » demande le réseau : https://api.exemple.fr"
    );
    assert!(
        e.ok("a1", "lire_carte", json!({ "id": id }))
            .await
            .contains("\nRéseau : demandé (https://api.exemple.fr)\n")
    );
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
        .await;
    wait_for("réseau accordé", || {
        e.element_json(&id)["reseauAccorde"] == json!(["https://api.exemple.fr"])
    })
    .await;
    assert!(
        e.ok("a1", "lire_carte", json!({ "id": id }))
            .await
            .contains("\nRéseau : accordé (https://api.exemple.fr)\n")
    );

    // Refusé : plus redemandé pour ces origines.
    let refusee = second_word(&e.ok("a1", "creer_carte", args).await);
    let p = c.expect("deuxième demande", is_permission).await;
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": null }))
        .await;
    wait_for("réseau refusé", || {
        e.element_json(&refusee)["reseauRefuse"] == json!(["https://api.exemple.fr"])
    })
    .await;
    assert!(e.element_json(&refusee).get("reseauAccorde").is_none());
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": refusee, "titre": "Encore" }),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        e.quiet().await["permissions"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    // Un manifeste qui change redemande.
    let text = e
        .ok(
            "a1",
            "modifier_carte",
            json!({ "id": refusee, "manifeste": { "reseau": ["https://autre.fr"] } }),
        )
        .await;
    assert!(text.ends_with("l'humain doit l'accorder."), "{text}");
    let p = c.expect("troisième demande", is_permission).await;
    assert_eq!(
        p["title"],
        "La carte « Encore » demande le réseau : https://autre.fr"
    );
}

#[tokio::test]
async fn a_withdrawn_network_request_is_not_a_refusal() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let id = second_word(
        &e.ok(
            "a1",
            "creer_carte",
            json!({ "titre": "Météo", "html": "x", "manifeste": { "reseau": ["https://api.exemple.fr"] } }),
        )
        .await,
    );
    let p = c.expect("demande du réseau", is_permission).await;
    // Arrêt d'urgence : la demande est retirée, sans réponse de l'humain.
    c.send(json!({ "type": "emergencyStop" })).await;
    let done = c.expect("retirée", |v| v["type"] == "permissionDone").await;
    assert_eq!(done["requestId"], p["requestId"]);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let el = e.element_json(&id);
    assert!(el.get("reseauRefuse").is_none(), "{el}");
    assert!(el.get("reseauAccorde").is_none(), "{el}");
    // Elle sera redemandée au prochain changement de son code.
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": id, "remplacements": [{ "avant": "x", "après": "y" }] }),
    )
    .await;
    c.expect("redemandée", is_permission).await;
}

#[tokio::test]
async fn the_network_follows_the_canvas_and_the_project() {
    let e = env(two_agents()).await;
    let sub = e
        .ok("a1", "creer_sous_canevas", json!({ "nom": "Libre" }))
        .await;
    let sub = sub
        .split("(id ")
        .nth(1)
        .unwrap()
        .split(')')
        .next()
        .unwrap()
        .to_string();
    let mut c = e.join("Maître").await;
    let s = sub.clone();
    human_edit(&e, &mut c, move |d| {
        let m = d
            .get_map("canvases")
            .get(&s)
            .unwrap()
            .into_container()
            .unwrap()
            .into_map()
            .unwrap();
        m.insert("cardNetwork", "all").unwrap();
    })
    .await;
    wait_for("canevas réglé", || {
        e.doc(|d| binome_core::cartes::mode_canevas(d, &sub))
            == Some(binome_core::cartes::CardNetwork::All)
    })
    .await;
    let reseau = json!({ "reseau": ["https://a.fr"] });
    let text = e
        .ok(
            "a1",
            "creer_carte",
            json!({ "titre": "L", "html": "x", "canevas": "Libre", "manifeste": reseau }),
        )
        .await;
    assert!(
        text.ends_with(" Elle a le réseau : ce canevas le donne à toutes ses cartes."),
        "{text}"
    );
    let id = second_word(&text);
    assert!(
        e.ok("a1", "lire_carte", json!({ "id": id }))
            .await
            .contains("\nRéseau : libre sur ce canevas (https://a.fr)\n")
    );
    // Le projet ferme le réseau des cartes : rien n'est demandé.
    let res = e
        .put_project(json!({ "agents": two_agents(), "cardNetwork": "none" }))
        .await;
    assert!(res.status().is_success());
    let text = e
        .ok(
            "a1",
            "creer_carte",
            json!({ "titre": "F", "html": "x", "manifeste": reseau }),
        )
        .await;
    assert!(
        text.ends_with(" Le réseau des cartes est fermé sur ce canevas : elle n'y aura pas accès."),
        "{text}"
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        e.quiet().await["permissions"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn an_automatic_network_approval_grants_at_once() {
    let e = env(two_agents()).await;
    let res = e
        .put_project(json!({ "agents": two_agents(), "approvals": { "network": "auto" } }))
        .await;
    assert!(res.status().is_success());
    let id = carte(
        &e,
        json!({ "titre": "A", "html": "x", "manifeste": { "reseau": ["*"] } }),
    )
    .await;
    wait_for("accordé seul", || {
        e.element_json(&id)["reseauAccorde"] == json!(["*"])
    })
    .await;
}

// --- Écrire hors de la carte, demander à un agent ----------------------------

#[tokio::test]
async fn a_card_changes_an_element_of_its_manifest_with_the_human_s_approval() {
    let e = env(two_agents()).await;
    let note = second_word(
        &e.ok(
            "a1",
            "ajouter_note",
            json!({ "texte": "avant", "x": 0, "y": 500 }),
        )
        .await,
    );
    let autre = second_word(
        &e.ok(
            "a1",
            "ajouter_note",
            json!({ "texte": "autre", "x": 300, "y": 500 }),
        )
        .await,
    );
    let id = carte(
        &e,
        json!({ "titre": "Pilote", "html": "x", "manifeste": { "modifie": [note] } }),
    )
    .await;
    let mut c = e.join("Maître").await;
    let url = e.cartes_url(&id, "/modifier");
    let body = json!({ "element": note, "champs": { "texte": "après", "x": 10, "largeur": 250 } });
    let pending = tokio::spawn(async move {
        http()
            .post(url)
            .header("x-binome-token", TOKEN)
            .json(&body)
            .send()
            .await
            .unwrap()
    });
    let p = c.expect("demande d'écriture", is_permission).await;
    assert_eq!(p["kind"], "card");
    assert_eq!(p["agentId"], "a1");
    assert_eq!(
        p["title"],
        format!("La carte « Pilote » veut modifier la note « avant » ({note})")
    );
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
        .await;
    let res = pending.await.unwrap();
    assert_eq!(res.status(), 204);
    let n = e.element(&note);
    assert_eq!((n.text.as_str(), n.x, n.y), ("après", 10.0, 500.0));
    // Seule la largeur change : la hauteur reste.
    let avant = e.element(&autre);
    assert_eq!((n.w, n.h), (250.0, avant.h));
    let tail = e.journal_tail();
    assert_eq!(tail.actor_id, format!("carte:{id}"));
    assert_eq!(tail.actor_name, "carte « Pilote »");
    assert_eq!(tail.summary, "élément modifié par une carte");

    // Hors du manifeste, ou un champ inconnu : refusé sans rien demander.
    let res = e
        .post_carte(
            &id,
            "/modifier",
            json!({ "element": autre, "champs": { "texte": "x" } }),
        )
        .await;
    assert_eq!(res.status(), 403);
    assert_eq!(
        res.text().await.unwrap(),
        format!(
            "La carte n'a pas le droit de modifier « {autre} » : ajoute-le à manifeste.modifie."
        )
    );
    let res = e
        .post_carte(
            &id,
            "/modifier",
            json!({ "element": note, "champs": { "html": "x" } }),
        )
        .await;
    assert_eq!(res.status(), 400);
    assert_eq!(
        res.text().await.unwrap(),
        "Champ inconnu : « html » (texte, x, y, largeur ou hauteur)."
    );
    let res = e
        .post_carte(
            &id,
            "/modifier",
            json!({ "element": note, "champs": { "largeur": 5 } }),
        )
        .await;
    assert_eq!(res.status(), 400);
    let res = e
        .post_carte(&id, "/modifier", json!({ "element": note, "champs": {} }))
        .await;
    assert_eq!(res.status(), 400);
    // Une carte ne modifie pas une autre carte par là.
    let cible = carte(
        &e,
        json!({ "titre": "Cible", "html": "x", "x": 0, "y": 900 }),
    )
    .await;
    let id2 = carte(
        &e,
        json!({ "titre": "P2", "html": "x", "manifeste": { "modifie": [cible] } }),
    )
    .await;
    let res = e
        .post_carte(
            &id2,
            "/modifier",
            json!({ "element": cible, "champs": { "texte": "x" } }),
        )
        .await;
    assert_eq!(res.status(), 403);
    assert_eq!(
        res.text().await.unwrap(),
        "Une carte ne modifie pas une autre carte."
    );

    // L'humain refuse.
    let url = e.cartes_url(&id, "/modifier");
    let body = json!({ "element": note, "champs": { "texte": "refusé" } });
    let pending = tokio::spawn(async move {
        http()
            .post(url)
            .header("x-binome-token", TOKEN)
            .json(&body)
            .send()
            .await
            .unwrap()
    });
    let p = c.expect("deuxième demande", is_permission).await;
    c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": null }))
        .await;
    let res = pending.await.unwrap();
    assert_eq!(res.status(), 403);
    assert!(res.text().await.unwrap().starts_with("L'humain a refusé"));
    assert_eq!(e.element(&note).text, "après");
}

#[tokio::test]
async fn a_card_asks_an_agent_a_question() {
    let e = env(two_agents()).await;
    let id = carte(&e, simple()).await;
    let res = e
        .post_carte(&id, "/demander", json!({ "question": "Combien ?" }))
        .await;
    assert_eq!(res.status(), 204);
    let h = e
        .wait_history("la question part", |h| {
            messages(h)
                .iter()
                .any(|m| m["text"] == "[carte « Compteur »] Combien ?")
        })
        .await;
    let m = messages(&h)
        .into_iter()
        .find(|m| m["text"] == "[carte « Compteur »] Combien ?")
        .unwrap();
    assert_eq!(m["authorName"], "carte « Compteur »");
    assert_eq!(m["authorId"], format!("carte:{id}"));
    assert_eq!(m["authorKind"], "system");
    // Le créateur la reçoit (le faux harness lui répond).
    e.wait_history("le créateur répond", |h| {
        messages(h).iter().any(|m| m["authorName"] == "Assistant")
    })
    .await;
    // Un autre agent, nommé.
    e.post_carte(
        &id,
        "/demander",
        json!({ "question": "Et toi ?", "agent": "critique" }),
    )
    .await;
    e.wait_history("Critique répond", |h| {
        messages(h).iter().any(|m| m["authorName"] == "Critique")
    })
    .await;
    let res = e
        .post_carte(
            &id,
            "/demander",
            json!({ "question": "?", "agent": "Personne" }),
        )
        .await;
    assert_eq!(res.status(), 400);
    assert_eq!(res.text().await.unwrap(), "Agent inconnu : « Personne ».");
    assert_eq!(
        e.post_carte(&id, "/demander", json!({ "question": "  " }))
            .await
            .status(),
        400
    );
    assert_eq!(
        e.post_carte(&id, "/demander", json!({ "question": "x".repeat(4001) }))
            .await
            .status(),
        400
    );
    // Cinq par minute au plus (deux déjà) : 4000 caractères passent encore,
    // et un agent vide revient au créateur.
    for d in [
        json!({ "question": "x".repeat(4000) }),
        json!({ "question": "encore", "agent": "  " }),
        json!({ "question": "encore" }),
    ] {
        assert_eq!(e.post_carte(&id, "/demander", d).await.status(), 204);
    }
    let res = e
        .post_carte(&id, "/demander", json!({ "question": "trop" }))
        .await;
    assert_eq!(res.status(), 429);
    assert_eq!(
        res.text().await.unwrap(),
        "Trop de demandes : 5 par minute au plus."
    );
}

// --- Origine des cartes -----------------------------------------------------------

#[tokio::test]
async fn the_card_origin_serves_the_page_with_a_strict_policy() {
    let e = env(two_agents()).await;
    let id = carte(&e, json!({ "titre": "Page", "html": "<p>Bonjour</p>", "js": "go();", "manifeste": { "bibliotheques": ["d3"] } })).await;
    // Sans origine des cartes démarrée : 503.
    assert_eq!(
        e.get_carte(&id, "/adresse?hote=127.0.0.1").await.status(),
        503
    );
    let origine = e.cartes_origine().await;
    let port = origine.split(':').nth(1).unwrap().to_string();
    let a: Value = e
        .get_carte(&id, "/adresse?hote=127.0.0.1&theme=papier")
        .await
        .json()
        .await
        .unwrap();
    let adresse = a["adresse"].as_str().unwrap().to_string();
    // Le réseau de la carte, pour son en-tête.
    assert_eq!(a["reseau"], json!({ "sorte": "aucun", "origines": [] }));
    assert!(
        adresse.starts_with(&format!("http://localhost:{port}/c/"))
            && adresse.ends_with("?theme=papier"),
        "l'autre nom de la machine : {adresse}"
    );
    let a2: Value = e
        .get_carte(&id, "/adresse?hote=localhost")
        .await
        .json()
        .await
        .unwrap();
    let autre = a2["adresse"].as_str().unwrap();
    assert!(
        autre.starts_with(&format!("http://127.0.0.1:{port}/c/")),
        "{autre}"
    );
    assert_eq!(
        adresse.split("/c/").nth(1).unwrap().split('?').next(),
        autre.split("/c/").nth(1),
        "le même billet pour la même carte"
    );
    assert_eq!(
        e.get_carte("absente", "/adresse?hote=localhost")
            .await
            .status(),
        404
    );

    // La page, par l'origine des cartes (nom local exigé).
    let billet = autre.split("/c/").nth(1).unwrap();
    // Figée, elle repart sous un nom à elle, donc dans son processus.
    let seule: Value = e
        .get_carte(&id, "/adresse?hote=localhost&gels=2")
        .await
        .json()
        .await
        .unwrap();
    let nom = format!("carte-{billet}-2.localhost:{port}");
    assert_eq!(seule["adresse"], format!("http://{nom}/c/{billet}"));
    let sous = |hote: String| {
        http()
            .get(format!("http://{origine}/c/{billet}"))
            .header("host", hote)
    };
    let page = sous(nom.clone()).send().await.unwrap();
    assert_eq!(page.status(), 200);
    let csp = page.headers()["content-security-policy"].to_str().unwrap();
    assert!(csp.contains(&format!("img-src http://{nom} ")), "{csp}");
    let dehors = sous(nom.clone()).header("x-forwarded-for", "10.0.0.9");
    assert_eq!(dehors.send().await.unwrap().status(), 403);
    for faux in [
        format!("carte-{billet}-2.localhost.mal.exemple"),
        "carte-a.b.localhost".into(),
        "x-a.localhost".into(),
    ] {
        assert_eq!(
            sous(faux.clone()).send().await.unwrap().status(),
            403,
            "{faux}"
        );
    }
    let page = http()
        .get(format!("http://{origine}/c/{billet}?theme=papier"))
        .header("host", format!("localhost:{port}"))
        .send()
        .await
        .unwrap();
    assert_eq!(page.status(), 200);
    let h = page.headers().clone();
    assert_eq!(h["cache-control"], "no-store");
    assert_eq!(h["x-content-type-options"], "nosniff");
    assert_eq!(h["referrer-policy"], "no-referrer");
    assert!(h["content-type"].to_str().unwrap().starts_with("text/html"));
    let csp = h["content-security-policy"].to_str().unwrap().to_string();
    assert!(
        csp.starts_with(
            "default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval' http://localhost:"
        ),
        "{csp}"
    );
    assert!(
        csp.contains("connect-src http://localhost:") && csp.contains("/d/; form-action"),
        "{csp}"
    );
    // WebRTC ne passe pas par la CSP : aucune connexion hors de l'origine.
    assert_eq!(h["connection-allowlist"], "(response-origin)");
    let body = page.text().await.unwrap();
    assert!(body.contains("data-theme=\"papier\""), "{body}");
    assert!(body.contains("<p>Bonjour</p>"));
    assert!(body.contains("<script src=\"/bibliotheques/d3.js\"></script>"));
    assert!(body.contains("\ngo();\n"));

    // Un thème inconnu : le système décide.
    let body = http()
        .get(format!("http://{origine}/c/{billet}?theme=rouge"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(body.contains("<html lang=\"fr\" data-carte>"), "{body}");

    // Avec le réseau accordé, la CSP l'ouvre.
    e.state
        .room(&e.project)
        .unwrap()
        .edit(&binome_core::Actor::system(), "test", |d| {
            binome_core::cartes::ecrire_valeur(
                d,
                &id,
                "manifeste",
                Some(&json!({ "reseau": ["https://a.fr"] })),
            )?;
            binome_core::cartes::ecrire_valeur(
                d,
                &id,
                "reseauAccorde",
                Some(&json!(["https://a.fr"])),
            )
        })
        .unwrap();
    let csp = http()
        .get(format!("http://{origine}/c/{billet}"))
        .send()
        .await
        .unwrap()
        .headers()["content-security-policy"]
        .to_str()
        .unwrap()
        .to_string();
    assert!(
        csp.contains(&format!("connect-src http://{origine}/d/ https://a.fr;")),
        "{csp}"
    );
    let a: Value = e
        .get_carte(&id, "/adresse?hote=localhost")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        a["reseau"],
        json!({ "sorte": "accorde", "origines": ["https://a.fr"] })
    );

    // Les connexions suivent les origines accordées.
    let page = http()
        .get(format!("http://{origine}/c/{billet}"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        page.headers()["connection-allowlist"],
        r#"(response-origin "https://a.fr")"#
    );

    // Rien d'autre : ni API, ni billet inconnu, ni hôte étranger.
    let get = |path: &str| {
        let url = format!("http://{origine}{path}");
        async move { http().get(url).send().await.unwrap().status().as_u16() }
    };
    assert_eq!(get("/c/inconnu").await, 404);
    assert_eq!(get("/api/projects").await, 404);
    assert_eq!(get("/api/health").await, 404);
    assert_eq!(get(&format!("/ws/projects/{}", e.project)).await, 404);
    assert_eq!(get("/index.html").await, 404);
    assert_eq!(get("/bibliotheques/inconnue.js").await, 404);
    let foreign = http()
        .get(format!("http://{origine}/c/{billet}"))
        .header("host", "evil.example")
        .send()
        .await
        .unwrap();
    assert_eq!(foreign.status(), 403);
    // Une carte supprimée : son billet ne sert plus rien.
    e.state
        .room(&e.project)
        .unwrap()
        .edit(&binome_core::Actor::system(), "test", |d| {
            binome_core::ops::delete_element(d, &id)
        })
        .unwrap();
    assert_eq!(get(&format!("/c/{billet}")).await, 404);
}

#[tokio::test]
async fn the_network_state_of_a_card_is_named_for_the_interface() {
    use binome_core::cartes::Reseau;
    let o = || vec!["https://a.fr".to_string()];
    for (reseau, sorte) in [
        (Reseau::Aucun, "aucun"),
        (Reseau::Ferme, "ferme"),
        (Reseau::Libre(o()), "libre"),
        (Reseau::Accorde(o()), "accorde"),
        (Reseau::Demande(o()), "demande"),
        (Reseau::Refuse(o()), "refuse"),
    ] {
        let origines = if sorte == "aucun" || sorte == "ferme" {
            json!([])
        } else {
            json!(["https://a.fr"])
        };
        assert_eq!(
            binome_server::reseau_json(&reseau),
            json!({ "sorte": sorte, "origines": origines })
        );
    }
}

#[tokio::test]
async fn the_interface_checks_a_manifest_with_the_engine() {
    let e = env(two_agents()).await;
    let url = format!("http://{}/api/cartes/manifeste", e.host);
    let post = |body: Value| {
        let url = url.clone();
        async move {
            http()
                .post(url)
                .header("x-binome-token", TOKEN)
                .json(&body)
                .send()
                .await
                .unwrap()
        }
    };
    let res = post(json!({ "manifeste": { "reseau": ["HTTPS://Exemple.fr/v1", "https://exemple.fr"], "lit": [] } })).await;
    assert_eq!(res.status(), 200);
    assert_eq!(
        res.json::<Value>().await.unwrap(),
        json!({ "manifeste": { "reseau": ["https://exemple.fr"] } })
    );
    let res = post(json!({ "manifeste": { "lire": [] } })).await;
    assert_eq!(res.status(), 400);
    assert_eq!(
        res.text().await.unwrap(),
        "Clé inconnue dans le manifeste : « lire ». Clés possibles : lit, modifie, reseau, bibliotheques, crates, publie, ecoute, tunnels, fichiers, fichiersEcrits, apercu, navigateur, code, terminal, fichier, connaissances, methodes, recherche, qualite, equipe, tournoi, croquis, image, memoire, flux, editeurFlux, textes, backend."
    );
    let res = post(json!({})).await;
    assert_eq!(res.status(), 200);
    assert_eq!(
        res.json::<Value>().await.unwrap(),
        json!({ "manifeste": {} })
    );
    // Sans jeton : refusé.
    let res = http().post(&url).json(&json!({})).send().await.unwrap();
    assert_eq!(res.status(), 401);
}

/// Les fichiers statiques de l'origine des cartes viennent de `web/dist`
/// (construit avant les tests, comme en CI).
#[tokio::test]
async fn the_card_origin_serves_the_theme_the_bridge_and_the_libraries() {
    let e = env(two_agents()).await;
    let origine = e.cartes_origine().await;
    let get = |path: String| {
        let url = format!("http://{origine}{path}");
        async move { http().get(url).send().await.unwrap() }
    };
    let dist = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/dist/assets");
    let fichiers: Vec<String> = std::fs::read_dir(&dist)
        .expect("web/dist construit (npm run build)")
        .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    let police = fichiers.iter().find(|f| f.ends_with(".woff2")).unwrap();
    let script = fichiers.iter().find(|f| f.ends_with(".js")).unwrap();
    for (path, mime) in [
        ("/binome.css".to_string(), "text/css"),
        ("/pont.js".to_string(), "text/javascript"),
        ("/bibliotheques/d3.js".to_string(), "text/javascript"),
        ("/bibliotheques/chart.js".to_string(), "text/javascript"),
        ("/bibliotheques/trois.js".to_string(), "text/javascript"),
        ("/bibliotheques/occt.js".to_string(), "text/javascript"),
        (
            "/bibliotheques/occt-import-js.js".to_string(),
            "text/javascript",
        ),
        (
            "/bibliotheques/occt-import-js.wasm".to_string(),
            "application/wasm",
        ),
        (format!("/assets/{police}"), "font/woff2"),
    ] {
        let r = get(path.clone()).await;
        assert_eq!(r.status(), 200, "{path}");
        let h = r.headers();
        assert_eq!(h["access-control-allow-origin"], "*", "{path}");
        assert_eq!(h["x-content-type-options"], "nosniff", "{path}");
        assert_eq!(h["cache-control"], "no-cache", "{path}");
        assert!(
            h["content-type"].to_str().unwrap().starts_with(mime),
            "{path} : {:?}",
            h["content-type"]
        );
        assert!(!r.bytes().await.unwrap().is_empty(), "{path}");
    }
    // Rien d'autre de l'interface : ni ses scripts, ni un chemin détourné.
    assert_eq!(get(format!("/assets/{script}")).await.status(), 404);
    assert_eq!(get("/assets/absente.woff2".into()).await.status(), 404);
    assert_eq!(
        get("/assets/..%2Findex.html.woff2".into()).await.status(),
        404
    );
    assert_eq!(get("/bibliotheques/d3.min.js".into()).await.status(), 404);
    // Chaque bibliothèque est bien la sienne.
    for nom in ["d3.js", "chart.js"] {
        let attendu = std::fs::read(dist.join("../bibliotheques").join(nom)).unwrap();
        let r = get(format!("/bibliotheques/{nom}")).await;
        assert!(r.bytes().await.unwrap() == attendu, "{nom}");
    }
}

/// Une carte qui change sa propre adresse ferait sortir ce qu'elle a lu : la
/// page de Binome ne laisse ses cadres aller que sur l'origine des cartes. Et
/// aucune page, même du même site (un aperçu), ne met Binome dans un cadre :
/// elle y détournerait les clics de l'humain.
#[tokio::test]
async fn the_page_only_frames_the_origin_of_the_cards() {
    let e = env(two_agents()).await;
    for chemin in ["/", "/index.html", "/projet/x"] {
        assert_eq!(
            e.cadres_permis(chemin).await,
            "frame-src 'none'; object-src 'none'; frame-ancestors 'none'"
        );
    }
    let origine = e.cartes_origine().await;
    let port = origine.split(':').nth(1).unwrap();
    // Le port est connu dès que l'origine répond.
    http()
        .get(format!("http://{origine}/c/x"))
        .send()
        .await
        .unwrap();
    for chemin in ["/", "/index.html", "/projet/x"] {
        assert_eq!(
            e.cadres_permis(chemin).await,
            format!(
                "frame-src http://localhost:{port} http://127.0.0.1:{port} http://*.localhost:{port}; object-src 'none'; frame-ancestors 'none'"
            )
        );
    }
    // Les cartes, elles, se montrent dans l'interface.
    let pont = http().get(format!("http://{origine}/pont.js"));
    let pont = pont.send().await.unwrap();
    assert!(!pont.headers().contains_key("x-frame-options"));
}
