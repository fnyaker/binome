//! La carte Croquis (docs/reperes.md § 6) : ce qu'un agent y dessine, y efface
//! et en lit, et la feuille en mots que l'interface joint à un message.

use super::*;

impl Env {
    async fn croquis(&self, parametres: Value) -> String {
        let args = json!({ "modele": "croquis", "titre": "Plan", "parametres": parametres });
        let texte = self.ok("a1", "creer_carte", args).await;
        texte.split_whitespace().nth(1).unwrap().to_string()
    }

    async fn dessiner(&self, agent: &str, args: Value) -> String {
        self.ok(agent, "dessiner_croquis", args).await
    }

    async fn mots(&self, carte: &str) -> (u16, String) {
        let url = format!(
            "http://{}/api/projects/{}/cartes/{carte}/croquis",
            self.host, self.project
        );
        let r = http()
            .get(url)
            .header("x-binome-token", TOKEN)
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    fn feuille(&self, carte: &str) -> serde_json::Map<String, Value> {
        self.doc(|doc| binome_core::cartes::lire(doc, carte).unwrap().etat)
    }
}

const VIDE: &str = "Feuille de 1200 × 800, x vers la droite, y vers le bas. Rien n'y est dessiné.";

#[tokio::test]
async fn an_agent_draws_reads_and_erases() {
    let e = env(two_agents()).await;
    let id = e.croquis(json!({})).await;
    let lu = e.ok("a1", "lire_carte", json!({ "id": id })).await;
    assert!(lu.contains(&format!("\nÉtat : {VIDE}\n")), "{lu}");

    let formes = json!([
        { "forme": "rectangle", "x": 100, "y": 100, "largeur": 200, "hauteur": 80, "couleur": "bleu" },
        { "forme": "texte", "x": 120, "y": 120, "texte": "Serveur" },
    ]);
    let dit = e
        .dessiner("a1", json!({ "carte": id, "traits": formes }))
        .await;
    assert!(
        dit.starts_with(&format!("« Plan » ({id}) : 2 formes dessinées ("))
            && dit.ends_with("). La feuille en porte 2."),
        "{dit}"
    );
    assert_eq!(e.journal_tail().summary, "croquis dessiné");
    assert_eq!(e.journal_tail().actor_id, "a1");
    let feuille = e.feuille(&id);
    assert_eq!(feuille.len(), 2);
    assert!(feuille.keys().all(|c| c.starts_with("trait:")));
    let lu = e.ok("a2", "lire_carte", json!({ "id": id })).await;
    assert!(
        lu.contains("- rectangle de (100, 100) à (300, 180), bleu ["),
        "{lu}"
    );
    assert!(!lu.contains("trait:"), "{lu}");

    // Un autre agent n'efface pas ce qui n'est pas de lui, sauf à le nommer.
    let refus = e
        .fails(
            "a2",
            "dessiner_croquis",
            json!({ "carte": id, "effacer": true }),
        )
        .await;
    assert!(refus.contains("rien dessiné"), "{refus}");
    let texte = feuille.iter().find(|(_, v)| v["forme"] == "texte").unwrap();
    let nomme = json!({ "carte": id, "effacer": [texte.0], "traits": [{ "forme": "ligne", "x": 0, "y": 0, "x2": 9, "y2": 9 }] });
    let dit = e.dessiner("a2", nomme).await;
    assert!(
        dit.contains(" : 1 forme effacée, 1 forme dessinée (")
            && dit.ends_with("). La feuille en porte 2."),
        "{dit}"
    );
    let dit = e
        .dessiner("a1", json!({ "carte": id, "effacer": true }))
        .await;
    assert_eq!(
        dit,
        format!("« Plan » ({id}) : 1 forme effacée. La feuille en porte 1.")
    );
    let reste = e.feuille(&id);
    assert_eq!(reste.values().next().unwrap()["auteur"], "a2");
}

#[tokio::test]
async fn a_wrong_drawing_changes_nothing() {
    let e = env(two_agents()).await;
    let id = e.croquis(json!({})).await;
    let note = e.ok("a1", "ajouter_note", json!({ "texte": "x" })).await;
    let note = note.split_whitespace().nth(1).unwrap();
    let carte = e
        .ok("a1", "creer_carte", json!({ "titre": "C", "html": "x" }))
        .await;
    let carte = carte.split_whitespace().nth(1).unwrap();
    let bon = json!({ "forme": "ligne", "x": 0, "y": 0, "x2": 9, "y2": 9 });
    for (args, attendu) in [
        (json!({ "traits": [bon] }), "« carte »"),
        (json!({ "carte": note, "traits": [bon] }), note),
        (
            json!({ "carte": carte, "traits": [bon] }),
            "n'est pas un croquis",
        ),
        (json!({ "carte": id }), "Rien à faire"),
        (
            json!({ "carte": id, "traits": [bon, { "forme": "ligne", "x": 0, "y": 0, "x2": 9, "y2": 999 }] }),
            "Forme 2 : « y2 »",
        ),
    ] {
        let refus = e.fails("a1", "dessiner_croquis", args.clone()).await;
        assert!(refus.contains(attendu), "{args} : {refus}");
    }
    assert!(e.feuille(&id).is_empty());

    e.archiver().await;
    let refus = e
        .fails(
            "a1",
            "dessiner_croquis",
            json!({ "carte": id, "traits": [bon] }),
        )
        .await;
    assert!(refus.contains("archivé"), "{refus}");
}

#[tokio::test]
async fn the_interface_reads_the_sheet_in_words() {
    let e = env(two_agents()).await;
    let id = e.croquis(json!({ "fond": "plan.png" })).await;
    let (statut, corps) = e.mots(&id).await;
    assert_eq!(statut, 200);
    let corps: Value = serde_json::from_str(&corps).unwrap();
    assert_eq!(
        corps["texte"],
        "Feuille de 1200 × 800, x vers la droite, y vers le bas, sur l'image plan.png. Rien n'y est dessiné."
    );
    // Le fond donne ce fichier à la carte, et rien d'autre.
    let m = e.doc(|doc| binome_core::cartes::lire(doc, &id).unwrap().manifeste);
    assert_eq!(
        m.json(),
        json!({ "croquis": true, "fichiers": ["plan.png"] })
    );
    let note = e
        .ok("a1", "creer_carte", json!({ "titre": "C", "html": "x" }))
        .await;
    let note = note.split_whitespace().nth(1).unwrap();
    let pas_un = (400, "Cette carte n'est pas un croquis.".to_string());
    assert_eq!(e.mots(note).await, pas_un);
    let absente = (404, "Carte introuvable : « zz ».".to_string());
    assert_eq!(e.mots("zz").await, absente);
}
