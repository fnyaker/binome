//! Apprendre en travaillant (`docs/apprentissage.md`) : la consigne des agents,
//! et une carte qui garde une décision dans la mémoire du projet.

use binome_core::memoire::{self, Souvenir};

use super::*;

const ESSAIE: &str = "Essaie d'abord : Maître veut chercher avant toi.";

impl Env {
    /// Ce qu'un agent lit avec ce message.
    async fn lu_par(&self, c: &mut Client, nom: &'static str, dit: &str) -> String {
        c.say(dit).await;
        c.expect("réponse", is_message(nom, "done")).await;
        self.prompts_of(nom).last().unwrap().join("\n")
    }

    async fn carte_retient(&self, carte: &str, corps: Value) -> (u16, String) {
        let url = format!(
            "http://{}/api/projects/{}/cartes/{carte}/retenir",
            self.host, self.project
        );
        let r = http()
            .post(url)
            .header("x-binome-token", TOKEN)
            .json(&corps)
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    fn memoire(&self) -> Vec<Souvenir> {
        self.doc(memoire::souvenirs)
    }

    async fn poser_carte(&self, args: Value) -> String {
        second_word(&self.ok("a1", "creer_carte", args).await)
    }
}

#[tokio::test]
async fn an_agent_teaches_only_as_much_as_it_is_asked() {
    let mut discret = agent("a2", "Critique");
    discret["explainLevel"] = json!("off");
    let agents = vec![agent("a1", "Assistant"), discret];
    let e = env(agents.clone()).await;
    let mut c = e.join("Maître").await;
    let lu = e.lu_par(&mut c, "Assistant", "bonjour").await;
    for mot in ["Explications :", "Essaie d'abord", "Confiance :"] {
        assert!(!lu.contains(mot), "éteint au départ : {lu}");
    }

    // Allumé pour le projet : dit au message suivant, une fois.
    e.put_project(json!({ "agents": agents, "explainLevel": "beginner", "tryFirst": true }))
        .await;
    let lu = e.lu_par(&mut c, "Assistant", "encore").await;
    assert!(lu.contains("Ta façon de travailler a changé"), "{lu}");
    assert!(lu.contains("Maître débute. Explique chaque choix"), "{lu}");
    assert!(lu.contains(ESSAIE), "{lu}");
    assert!(!lu.contains("Confiance :"), "{lu}");
    let lu = e.lu_par(&mut c, "Assistant", "et puis").await;
    assert!(!lu.contains(ESSAIE), "{lu}");

    // L'agent a son propre niveau.
    let lu = e.lu_par(&mut c, "Critique", "@Critique bonjour").await;
    assert!(
        lu.contains(ESSAIE) && !lu.contains("Explications :"),
        "{lu}"
    );
}

#[tokio::test]
async fn a_shipped_card_writes_in_the_memory_when_the_human_decides() {
    let e = env(two_agents()).await;
    let carte = e.poser_carte(json!({ "modele": "debat" })).await;
    let note = json!({ "titre": "Décision : filtre", "texte": "Un RC suffit" });
    let (statut, r) = e.carte_retient(&carte, note).await;
    assert_eq!(statut, 200, "{r}");
    let id = serde_json::from_str::<Value>(&r).unwrap()["id"].clone();
    let l = e.memoire();
    assert_eq!(l.len(), 1);
    assert_eq!(id, l[0].id.as_str());
    assert_eq!(
        (l[0].titre.as_str(), l[0].texte.as_str(), l[0].epingle),
        ("Décision : filtre", "Un RC suffit", false)
    );
    assert_eq!(l[0].auteur, "carte « Débat »");
    assert_eq!(e.journal_tail().actor_id, format!("carte:{carte}"));

    // Changer d'avis corrige la même note.
    let change = json!({ "id": id, "titre": "Décision : filtre", "texte": "Un LC" });
    assert_eq!(e.carte_retient(&carte, change.clone()).await.0, 200);
    let l = e.memoire();
    assert_eq!((l.len(), l[0].texte.as_str()), (1, "Un LC"));

    // Ce qui ne s'écrit pas le dit, et ne change rien.
    let (statut, r) = e
        .carte_retient(&carte, json!({ "titre": "x", "texte": " " }))
        .await;
    assert_eq!(
        (statut, r.as_str()),
        (400, "Il manque le texte de la note.")
    );
    let absente = json!({ "id": "absente", "titre": "x", "texte": "y" });
    let (statut, r) = e.carte_retient(&carte, absente).await;
    assert_eq!(statut, 400);
    assert!(r.starts_with("Note introuvable"), "{r}");
    e.state
        .room(&e.project)
        .unwrap()
        .edit(&binome_core::Actor::system(), "épingle", |d| {
            let note = memoire::Note {
                id: id.as_str(),
                titre: "Décision : filtre",
                texte: "Un LC",
                epingle: Some(true),
                auteur: "Maître",
                quand: "2026-01-01T00:00:00Z",
            };
            memoire::retenir(d, &note, false)
        })
        .unwrap();
    let (statut, r) = e.carte_retient(&carte, change).await;
    assert_eq!(statut, 400);
    assert!(r.contains("épinglée par l'humain"), "{r}");

    let archive = json!({ "agents": two_agents(), "archived": true });
    assert!(e.put_project(archive).await.status().is_success());
    let (statut, r) = e
        .carte_retient(&carte, json!({ "titre": "x", "texte": "y" }))
        .await;
    assert_eq!(statut, 403);
    assert!(r.starts_with("Le projet est archivé"), "{r}");
    assert_eq!(e.memoire().len(), 1);
}

#[tokio::test]
async fn a_card_written_by_an_agent_asks_before_it_writes_in_the_memory() {
    let e = env(two_agents()).await;
    let corps = json!({ "titre": "Note", "texte": "Contenu" });
    let sans = e.poser_carte(json!({ "titre": "Sans", "html": "x" })).await;
    assert_eq!(
        e.carte_retient(&sans, corps.clone()).await,
        (
            403,
            "La carte n'a pas le droit d'écrire dans la mémoire du projet : ajoute « memoire » à son manifeste."
                .into()
        )
    );

    // Un débat dont l'agent a changé le code n'est plus une carte livrée.
    let changee = e.poser_carte(json!({ "modele": "debat" })).await;
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": changee, "remplacements": [{ "champ": "html", "avant": "Lancer le débat", "après": "Partir" }] }),
    )
    .await;
    let mut c = e.join("Maître").await;
    for (choix, statut, notes) in [("refuser", 403, 0), ("autoriser", 200, 1)] {
        let (r, ()) = tokio::join!(e.carte_retient(&changee, corps.clone()), async {
            let p = c.expect("demande", |v| v["type"] == "permission").await;
            assert_eq!(p["kind"], "card");
            assert_eq!(
                p["title"],
                "La carte « Débat » veut écrire dans la mémoire du projet"
            );
            assert_eq!(p["detail"], "Note\n\nContenu");
            assert!(e.memoire().is_empty(), "rien avant l'accord");
            c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": choix }))
                .await;
        });
        assert_eq!(r.0, statut, "{}", r.1);
        assert_eq!(e.memoire().len(), notes);
    }
}

#[tokio::test]
async fn a_decision_never_keeps_a_secret() {
    let e = env(two_agents()).await;
    e.memory_vault();
    let secret = json!({ "name": "JETON", "value": "sk-apprendre-0123456789" });
    assert_eq!(e.secrets(reqwest::Method::PUT, secret).await.0, 200);
    let carte = e.poser_carte(json!({ "modele": "debat" })).await;
    let note =
        json!({ "titre": "sk-apprendre-0123456789", "texte": "clé sk-apprendre-0123456789" });
    assert_eq!(e.carte_retient(&carte, note).await.0, 200);
    let l = e.memoire();
    assert_eq!(
        (l[0].titre.as_str(), l[0].texte.as_str()),
        ("[secret JETON]", "clé [secret JETON]")
    );
}
