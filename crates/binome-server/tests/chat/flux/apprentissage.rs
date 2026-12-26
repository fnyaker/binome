//! Les flux livrés pour apprendre (docs/apprentissage.md), menés contre le faux
//! harness.

use super::livres::livre;
use super::*;

const PLAIDOIRIE: &str =
    r#"{"these": "Un RC", "arguments": "Simple\nPas cher", "faille": "Bruit"}"#;

impl Env {
    async fn debattre(&self, carte: &str, entree: Value) -> (u16, Value) {
        let corps = json!({ "nom": "Débat", "entree": entree });
        let (statut, r) = self
            .flux_api("POST", &format!("cartes/{carte}/flux"), corps)
            .await;
        match r["execution"].as_str() {
            Some(id) => (statut, self.fini(id).await),
            None => (statut, r),
        }
    }

    fn etat_du_debat(&self, carte: &str) -> Value {
        json!(self.doc(|d| binome_core::cartes::lire(d, carte).unwrap().etat))
    }

    fn notes(&self) -> Vec<String> {
        self.doc(|d| {
            ops::elements_of(d, "root")
                .iter()
                .filter_map(|id| ops::element_info(d, id).ok())
                .filter(|i| i.kind == "note")
                .map(|i| i.text)
                .collect()
        })
    }
}

#[tokio::test]
async fn a_debate_starts_from_its_card_and_fills_it() {
    let e = env(two_agents()).await;
    let carte = second_word(
        &e.ok("a1", "creer_carte", json!({ "modele": "debat" }))
            .await,
    );
    // Le faux harness répète sa consigne jusqu'à « Contexte joint » : la question
    // porte donc la réponse.
    let question = |camp: &str| json!(format!("{camp}\n\nContexte joint :"));
    let entree = |repliques: bool| json!({ "question": question(PLAIDOIRIE), "position_a": "", "position_b": "", "repliques": repliques, "carte": carte });

    // Le projet n'a pas ce flux : la carte livrée lance celui de Binome.
    let (statut, r) = e.debattre(&carte, entree(false)).await;
    assert_eq!((statut, &r["etat"]), (200, &json!("reussie")), "{r}");
    let camp = serde_json::from_str::<Value>(PLAIDOIRIE).unwrap();
    assert_eq!(
        e.etat_du_debat(&carte),
        json!({ "debat:arguments": [camp, camp] })
    );
    assert_eq!(e.notes(), Vec::<String>::new());

    // Avec des répliques, chacun a lu l'autre.
    let mut avec = entree(true);
    avec["question"] = question(&PLAIDOIRIE.replace('{', r#"{"texte": "Je réplique", "#));
    let (_, r) = e.debattre(&carte, avec).await;
    assert_eq!(r["etat"], "reussie", "{r}");
    let repliques = &e.etat_du_debat(&carte)["debat:repliques"];
    assert_eq!(repliques.as_array().unwrap().len(), 2, "{repliques}");
    assert_eq!(repliques[0]["texte"], "Je réplique");

    // Un agent a changé le code de la carte : elle n'a plus que les flux du projet.
    e.ok(
        "a1",
        "modifier_carte",
        json!({ "id": carte, "remplacements": [{ "champ": "html", "avant": "Lancer le débat", "après": "Partir" }] }),
    )
    .await;
    let (statut, r) = e.debattre(&carte, entree(false)).await;
    assert!(statut >= 400, "{r}");
    assert!(
        r.as_str().unwrap().contains("n'a pas de flux « Débat »"),
        "{r}"
    );
}

#[tokio::test]
async fn the_debate_of_the_project_comes_first() {
    let e = env(two_agents()).await;
    let carte = second_word(
        &e.ok("a1", "creer_carte", json!({ "modele": "debat" }))
            .await,
    );
    e.flux(suite("Débat", json!({}), vec![resultat("le mien")]));
    let (_, r) = e.debattre(&carte, json!({})).await;
    assert_eq!(r["sortie"], "le mien", "{r}");
}

#[tokio::test]
async fn a_debate_without_a_card_leaves_a_note() {
    let e = env(two_agents()).await;
    let f = livre("debat", &[("Camp A", PLAIDOIRIE), ("Camp B", PLAIDOIRIE)]);
    let r = e.mener(f, json!({ "question": "RC ou LC ?" })).await;
    assert_eq!(r["etat"], "reussie", "{r}");
    let notes = e.notes();
    assert_eq!(notes.len(), 1);
    assert!(
        notes[0].starts_with(
            "Débat : RC ou LC ?\n\n**A. Un RC**\nSimple\nPas cher\nAurait tort si : Bruit"
        ),
        "{}",
        notes[0]
    );
}

#[tokio::test]
async fn a_pre_mortem_waits_for_the_human() {
    let e = env(two_agents()).await;
    let causes = r#"{"causes": "Le quartz ne démarre pas", "premier_pas": "Un essai sur plaque"}"#;
    for (accepte, etat, debut) in [
        (true, "reussie", "L'humain donne son feu vert. Doucement"),
        (
            false,
            "refusee",
            "L'humain ne veut pas commencer ainsi. Doucement",
        ),
    ] {
        let id = e.flux(livre("pre-mortem", &[("Causes", causes)]));
        let x = e.lancer(&id, json!({ "tache": "Router la carte" })).await;
        let r = e
            .recit_ou(&x, "attente de l'humain", |r| r["demandes"].is_array())
            .await;
        let etape = r["demandes"][0]["etape"].as_str().unwrap().to_string();
        let valeur = json!({ "accepte": accepte, "commentaire": "Doucement" });
        let (statut, dit) = e.repondre(&x, &etape, valeur).await;
        assert!(statut < 300, "{dit}");
        let r = e.fini(&x).await;
        assert_eq!(r["etat"], etat, "{r}");
        let sortie = r["sortie"].as_str().unwrap();
        assert!(sortie.starts_with(debut), "{sortie}");
        assert!(sortie.contains("Le quartz ne démarre pas"), "{sortie}");
    }
    assert!(e.notes()[0].starts_with("Pré-mortem : Router la carte\n\nLe quartz"));
}

#[tokio::test]
async fn each_look_back_adds_to_the_same_note() {
    let e = env(two_agents()).await;
    let bilan = |s: &str| {
        let dit = json!({ "seance": s, "marche": "La LED", "coince": "Le bus", "appris": "Le pull-up", "suite": "Mesurer" });
        livre("retrospective", &[("Bilan", &dit.to_string())])
    };
    let id = e.flux(bilan("Lundi"));
    let x = e.lancer(&id, json!({})).await;
    let r = e.fini(&x).await;
    assert_eq!(r["sortie"], "La prochaine fois : Mesurer", "{r}");
    let x = e.lancer(&id, json!({})).await;
    e.fini(&x).await;
    let notes = e.notes();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].starts_with("Rétrospectives\n"), "{}", notes[0]);
    assert_eq!(notes[0].matches("**Lundi**").count(), 2, "{}", notes[0]);
}
