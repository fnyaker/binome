//! Les cadres et le rangement (chantier 18b, `docs/reperes.md` § 2 et 3) :
//! outils des agents et route de l'humain. Toujours le faux harness de
//! `chat.rs`.

use binome_core::loro::{Frontiers, ID, LoroDoc};
use binome_core::{cadres, ops};

use super::*;

impl Env {
    async fn ranger(&self, corps: Value) -> (u16, Value) {
        let r = http()
            .post(format!(
                "http://{}/api/projects/{}/ranger",
                self.host, self.project
            ))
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

    async fn note_en(&self, x: i32, y: i32) -> String {
        let args = json!({ "texte": "n", "x": x, "y": y });
        second_word(&self.ok("a1", "ajouter_note", args).await)
    }

    fn coin(&self, id: &str) -> (f64, f64) {
        let e = self.element(id);
        (e.x, e.y)
    }

    fn dedans(&self, cadre: &str) -> Vec<String> {
        let l = self.doc(|d| cadres::contenu(d, cadre));
        l.into_iter().map(|e| e.id).collect()
    }
}

#[tokio::test]
async fn an_agent_groups_elements_in_a_frame() {
    let e = env(two_agents()).await;
    let (a, b) = (e.note_en(0, 0).await, e.note_en(300, 0).await);
    let dit = e
        .ok(
            "a1",
            "creer_cadre",
            json!({ "titre": " Idées ", "elements": [a, b] }),
        )
        .await;
    let f = second_word(&dit);
    assert_eq!(
        dit,
        format!(
            "Cadre {f} créé sur « Canevas principal » avec 2 éléments : en (-24, -68), 568×232."
        )
    );
    assert_eq!(e.element(&f).text, "Idées");
    let j = e.journal_tail();
    assert_eq!(
        (j.actor_id.as_str(), j.summary.as_str()),
        ("a1", "cadre ajouté")
    );

    // Une note posée dedans y entre ; déplacer le cadre emporte tout.
    let c = e.note_en(0, 10).await;
    assert_eq!(e.dedans(&f).len(), 3);
    e.ok("a1", "modifier_element", json!({ "id": f, "x": 976 }))
        .await;
    assert_eq!((e.coin(&a), e.coin(&c)), ((1000.0, 0.0), (1000.0, 10.0)));
    e.ok("a1", "modifier_element", json!({ "id": c, "y": 900 }))
        .await;
    assert_eq!(e.element(&c).cadre, None);

    let dit = e
        .ok(
            "a2",
            "modifier_cadre",
            json!({ "id": f, "titre": "Tri", "plie": true, "ajouter": [c], "retirer": [a] }),
        )
        .await;
    assert_eq!(
        dit,
        format!("Cadre {f} modifié : « Tri », 2 éléments, plié, en (976, -68), 568×396.")
    );
    assert_eq!(e.dedans(&f), [b.clone(), c.clone()]);
    assert_eq!(e.journal_tail().summary, "cadre modifié");
    assert!(
        e.ok("a1", "lire_canevas", json!({}))
            .await
            .contains(&format!("568×396, 2 éléments, plié : Tri\n"))
    );
    let dit = e
        .ok("a1", "modifier_cadre", json!({ "id": f, "plie": false }))
        .await;
    assert!(dit.contains("« Tri », 2 éléments, en"), "{dit}");

    // Un cadre vide sur un canevas nommé.
    e.ok("a1", "creer_sous_canevas", json!({ "nom": "Détails" }))
        .await;
    let dit = e
        .ok(
            "a1",
            "creer_cadre",
            json!({ "titre": "V", "canevas": "détails" }),
        )
        .await;
    assert!(
        dit.ends_with("sur « Détails » avec 0 élément : en (0, 0), 480×320."),
        "{dit}"
    );
    // Sans canevas, celui des éléments.
    let n = json!({ "texte": "là", "canevas": "Détails", "y": 900 });
    let n = second_word(&e.ok("a1", "ajouter_note", n).await);
    let dit = e
        .ok(
            "a1",
            "creer_cadre",
            json!({ "titre": "W", "elements": [n] }),
        )
        .await;
    assert!(dit.contains("sur « Détails » avec 1 élément"), "{dit}");
}

#[tokio::test]
async fn a_bad_frame_request_says_why_and_writes_nothing() {
    let e = env(two_agents()).await;
    let a = e.note_en(0, 0).await;
    let f = second_word(
        &e.ok(
            "a1",
            "creer_cadre",
            json!({ "titre": "F", "elements": [a] }),
        )
        .await,
    );
    e.ok("a1", "creer_sous_canevas", json!({ "nom": "S" }))
        .await;
    let loin = json!({ "texte": "x", "canevas": "S" });
    let loin = second_word(&e.ok("a1", "ajouter_note", loin).await);
    let avant = e.doc(|d| d.get_deep_value());
    let inconnu = "Élément introuvable : « absent ». Utilise lire_canevas pour voir les ids.";
    for (outil, args, dit) in [
        (
            "creer_cadre",
            json!({ "titre": "G", "elements": ["absent"] }),
            inconnu.to_string(),
        ),
        (
            "creer_cadre",
            json!({ "titre": "G", "elements": [f] }),
            format!("Un cadre n'entre pas dans un autre cadre ({f})."),
        ),
        (
            "creer_cadre",
            json!({ "titre": "G", "elements": [a], "canevas": "S" }),
            format!("L'élément {a} n'est pas sur le canevas du cadre."),
        ),
        (
            "creer_cadre",
            json!({ "titre": "G", "elements": "a" }),
            "Argument « elements » invalide (liste d'ids attendue).".into(),
        ),
        (
            "creer_cadre",
            json!({ "titre": "G", "elements": [1] }),
            "Argument « elements » invalide (liste d'ids attendue).".into(),
        ),
        (
            "creer_cadre",
            json!({ "titre": "G", "elements": vec!["x"; 501] }),
            "Argument « elements » : 500 éléments au plus par appel.".into(),
        ),
        (
            "modifier_cadre",
            json!({ "id": f }),
            "Rien à modifier : donne titre, plie, ajouter ou retirer.".into(),
        ),
        (
            "modifier_cadre",
            json!({ "id": f, "plie": "oui" }),
            "Argument « plie » invalide (vrai ou faux attendu).".into(),
        ),
        (
            "modifier_cadre",
            json!({ "id": a, "plie": true }),
            format!("L'élément {a} n'est pas un cadre."),
        ),
        (
            "modifier_cadre",
            json!({ "id": "absent", "plie": true }),
            inconnu.into(),
        ),
        (
            "modifier_cadre",
            json!({ "id": f, "ajouter": ["absent"] }),
            inconnu.into(),
        ),
        (
            "modifier_cadre",
            json!({ "id": f, "retirer": ["absent"] }),
            inconnu.into(),
        ),
        (
            "modifier_cadre",
            json!({ "id": f, "titre": "Z", "ajouter": [loin] }),
            format!("L'élément {loin} n'est pas sur le canevas du cadre."),
        ),
        (
            "modifier_cadre",
            json!({ "id": f, "titre": "Z", "retirer": [loin] }),
            format!("L'élément {loin} n'est pas dans ce cadre."),
        ),
        (
            "ranger",
            json!({ "cadre": f, "elements": [a] }),
            "Donne un cadre, des éléments ou un canevas, un seul des trois.".into(),
        ),
        (
            "ranger",
            json!({ "cadre": a }),
            format!("L'élément {a} n'est pas un cadre."),
        ),
        ("ranger", json!({ "elements": ["absent"] }), inconnu.into()),
        (
            "ranger",
            json!({ "canevas": "nulle part" }),
            "Canevas introuvable : « nulle part ». Utilise lister_canevas pour voir les canevas."
                .into(),
        ),
    ] {
        assert_eq!(
            e.fails("a1", outil, args.clone()).await,
            dit,
            "{outil} {args}"
        );
    }
    assert_eq!(e.doc(|d| d.get_deep_value()), avant);
    // Pile à la limite, l'appel passe.
    let ids = vec![a.clone(); 500];
    e.ok("a1", "ranger", json!({ "elements": ids })).await;
}

#[tokio::test]
async fn agents_and_the_human_tidy_the_canvas() {
    let e = env(two_agents()).await;
    let (a, b, c) = (
        e.note_en(0, 0).await,
        e.note_en(700, 30).await,
        e.note_en(90, 400).await,
    );
    let ranger = |args: Value| e.ok("a1", "ranger", args);
    assert_eq!(
        ranger(json!({ "elements": [a, b] })).await,
        "Rangé : 1 élément déplacé."
    );
    assert_eq!(e.coin(&b), (244.0, 0.0));
    assert_eq!(
        ranger(json!({ "elements": [a, b] })).await,
        "Tout est déjà rangé."
    );
    assert_eq!(e.coin(&c), (90.0, 400.0));

    // L'humain range tout ; ce que la route rend l'annule d'un geste.
    let d = e.note_en(1000, 900).await;
    let (statut, r) = e.ranger(json!({ "canevas": "root" })).await;
    assert_eq!(statut, 200, "{r}");
    assert_eq!(r["elements"], json!([c, d]));
    assert_eq!((e.coin(&c), e.coin(&d)), ((488.0, 0.0), (732.0, 0.0)));
    let j = e.journal_tail();
    assert_eq!(
        (j.actor_id.as_str(), j.summary.as_str()),
        ("humain", "rangement")
    );
    let versions = |v: &Value| -> Frontiers {
        let l = v.as_array().unwrap().iter();
        l.map(|v| {
            let peer = v["peer"].as_str().unwrap().parse().unwrap();
            ID::new(peer, v["counter"].as_i64().unwrap() as i32)
        })
        .collect()
    };
    let copie = LoroDoc::new();
    e.doc(|d| copie.import(&d.export(binome_core::loro::ExportMode::Snapshot).unwrap()))
        .unwrap();
    let diff = copie
        .diff(&versions(&r["apres"]), &versions(&r["avant"]))
        .unwrap();
    copie.apply_diff(diff).unwrap();
    let la = ops::element_info(&copie, &c).unwrap();
    assert_eq!((la.x, la.y), (90.0, 400.0));

    // Un cadre se range et se serre.
    let f = json!({ "titre": "F", "elements": [a, b] });
    let f = second_word(&e.ok("a1", "creer_cadre", f).await);
    e.ok(
        "a1",
        "modifier_element",
        json!({ "id": f, "largeur": 900, "hauteur": 900 }),
    )
    .await;
    let (statut, r) = e.ranger(json!({ "cadre": f })).await;
    assert_eq!((statut, &r["elements"]), (200, &json!([])));
    assert_eq!((e.element(&f).w, e.element(&f).h), (512.0, 232.0));

    let (statut, r) = e.ranger(json!({ "cadre": a })).await;
    assert_eq!(statut, 400);
    assert!(r.to_string().contains("n'est pas un cadre"), "{r}");
    // Projet archivé : rien ne se range.
    let corps = json!({ "agents": two_agents(), "archived": true });
    assert!(e.put_project(corps).await.status().is_success());
    assert_eq!(e.ranger(json!({})).await.0, 403);
}
