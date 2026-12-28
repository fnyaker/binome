//! Rejouer une exécution, repartir d'une étape, avancer pas à pas : ce qui agit
//! ne se refait que si l'humain le demande.

use super::*;

/// Un script qui note qu'il est passé, dans le dossier du projet.
fn note(nom: &str, dit: &str) -> Value {
    let code = format!("echo x >> {}.log; echo {dit}", nom.to_lowercase());
    etape(
        nom,
        "script",
        json!({ "code": code, "entree": "{{ precedent }}" }),
    )
}

impl Env {
    async fn relancer(&self, execution: &str, voulu: Value) -> (u16, Value) {
        let chemin = format!("flux/executions/{execution}/relancer");
        self.flux_api("POST", &chemin, voulu).await
    }

    async fn rejouer(&self, execution: &str, voulu: Value) -> String {
        let (statut, r) = self.relancer(execution, voulu).await;
        assert_eq!(statut, 200, "{r}");
        r["execution"].as_str().unwrap().to_string()
    }

    async fn avancer(&self, execution: &str, voulu: Value) -> u16 {
        let chemin = format!("flux/executions/{execution}/avancer");
        self.flux_api("POST", &chemin, voulu).await.0
    }

    async fn en_pause(&self, execution: &str, nom: &str) -> Value {
        self.recit_ou(execution, nom, |r| passage(r, nom)["etat"] == "pause")
            .await
    }

    /// Combien de fois l'étape a vraiment agi.
    fn passages(&self, nom: &str) -> usize {
        let l = self.lire_fichier(&format!("{}.log", nom.to_lowercase()));
        l.unwrap_or_default().lines().count()
    }
}

fn id_de(r: &Value, nom: &str) -> Value {
    let noeuds = r["definition"]["noeuds"].as_array().unwrap();
    noeuds.iter().find(|n| n["nom"] == nom).unwrap()["id"].clone()
}

#[tokio::test]
async fn a_run_is_played_again_without_acting_twice() {
    let e = env(two_agents()).await;
    let f = e.flux(suite(
        "Chaîne",
        json!({ "champs": [{ "nom": "quoi" }] }),
        vec![
            etape("Un", "script", json!({ "code": "echo x >> un.log; cat", "entree": "{{ entree.quoi }} {{ entree.declencheur }}" })),
            note("Deux", "deux"),
            resultat("{{ un.sortie }}, {{ deux.sortie }}"),
        ],
    ));
    // Ce qui l'a lancée ne se dicte pas.
    let entree = json!({ "quoi": "eau", "declencheur": "apres_commit" });
    let premiere = e.lancer(&f, entree).await;
    let r = e.fini(&premiere).await;
    assert_eq!(r["sortie"], "eau main, deux", "{r}");

    // La même entrée : chaque étape rend ce qu'elle avait donné.
    let x = e.rejouer(&premiere, json!({})).await;
    let r2 = e.fini(&x).await;
    assert_eq!(r2["sortie"], r["sortie"]);
    assert_eq!(r2["rejoue"], json!({ "execution": premiere }));
    assert_eq!(r2["entree"], r["entree"]);
    assert_eq!(passage(&r2, "Un")["repris"], true);
    assert_eq!((e.passages("un"), e.passages("deux")), (1, 1));
    // « Refaire aussi » : tout agit de nouveau.
    let x = e.rejouer(&premiere, json!({ "effets": true })).await;
    let r2 = e.fini(&x).await;
    assert!(passage(&r2, "Un").get("repris").is_none());
    assert_eq!((e.passages("un"), e.passages("deux")), (2, 2));

    // Repartir de la deuxième : elle seule agit, la première est gardée.
    let deux = id_de(&r, "Deux");
    let x = e.rejouer(&premiere, json!({ "depuis": deux })).await;
    let r2 = e.fini(&x).await;
    assert_eq!(r2["sortie"], r["sortie"], "{r2}");
    assert_eq!(r2["rejoue"]["depuis"], deux);
    assert_eq!(passage(&r2, "Un")["repris"], true);
    assert_eq!((e.passages("un"), e.passages("deux")), (2, 3));

    // Refaite pas à pas, elle attend avant chaque étape.
    let x = e
        .rejouer(&premiere, json!({ "effets": true, "pas": true }))
        .await;
    e.en_pause(&x, "Un").await;
    assert_eq!(e.passages("un"), 2);
    assert_eq!(e.avancer(&x, json!({ "tout": true })).await, 204);
    assert_eq!(e.fini(&x).await["sortie"], r["sortie"]);

    let (statut, dit) = e.relancer(&premiere, json!({ "depuis": "x" })).await;
    assert_eq!(
        (statut, dit),
        (409, json!("Cette étape n'existe plus dans le flux."))
    );
    assert_eq!(e.relancer("x", json!({})).await.0, 409);
}

#[tokio::test]
async fn a_step_that_would_act_on_something_else_waits_for_the_human() {
    let e = env(two_agents()).await;
    let mut v = suite(
        "Reprise",
        json!({}),
        vec![
            etape(
                "Un",
                "script",
                json!({ "code": "echo x >> un.log; [ -e pret ] && echo bon" }),
            ),
            note("Deux", "deux"),
        ],
    );
    let f = e.flux(v.clone());
    let premiere = e.lancer(&f, json!({})).await;
    let r = e.fini(&premiere).await;
    assert_eq!(r["etat"], "echouee");
    // Elle a déjà agi, et raté : la refaire se demande.
    let x = e.rejouer(&premiere, json!({})).await;
    let r2 = e.en_pause(&x, "Un").await;
    assert_eq!(r2["etat"], "en-cours");
    assert_eq!(e.passages("un"), 1);
    e.salle_fichier("un.log").await;
    let dossier = e.travail();
    std::fs::write(dossier.join("pret"), "").unwrap();
    assert_eq!(e.avancer(&x, json!({ "etape": "autre" })).await, 409);
    assert_eq!(
        e.avancer(&x, json!({ "etape": id_de(&r, "Un") })).await,
        204
    );
    // La suivante n'avait jamais joué : elle part d'elle-même.
    let r2 = e.fini(&x).await;
    assert_eq!(
        (r2["etat"].as_str(), e.passages("deux")),
        (Some("reussie"), 1)
    );
    assert_eq!(e.avancer(&x, json!({})).await, 409, "elle est finie");

    // Le flux a changé depuis : l'étape recevrait autre chose.
    v["noeuds"][2]["params"]["entree"] = json!("autre");
    let flux = Flux::lire(&v).unwrap();
    e.salle()
        .edit(&humain(), "flux", |d| doc::remplacer(d, &f, &flux))
        .unwrap();
    let y = e.rejouer(&x, json!({})).await;
    let r3 = e.en_pause(&y, "Deux").await;
    assert_eq!(passage(&r3, "Un")["repris"], true);
    assert_eq!(passage(&r3, "Deux")["entree"]["entree"], "autre");
    // Arrêtée là, elle n'a pas joué.
    e.flux_api("POST", &format!("flux/executions/{y}/arreter"), json!({}))
        .await;
    let r3 = e.fini(&y).await;
    assert!(
        r3["etapes"]
            .get(id_de(&r, "Deux").as_str().unwrap())
            .is_none()
    );
    assert_eq!(e.passages("deux"), 1);
}

#[tokio::test]
async fn a_flow_goes_step_by_step_and_leaves_its_place_meanwhile() {
    let e = env(two_agents()).await;
    let store = e.state.store();
    let mut s = store.settings().unwrap();
    s.flow_limit = 1;
    store.save_settings(&s).unwrap();
    let f = e.flux(suite(
        "Pas",
        json!({}),
        vec![
            note("Un", "un"),
            note("Deux", "deux"),
            note("Trois", "trois"),
            resultat("{{ precedent }}"),
        ],
    ));
    let chemin = format!("flux/{f}/lancer");
    let r = e
        .flux_api("POST", &chemin, json!({ "entree": {}, "pas": true }))
        .await
        .1;
    let x = r["execution"].as_str().unwrap();
    e.en_pause(x, "Un").await;
    assert_eq!(e.passages("un"), 0, "elle montre son entrée d'abord");
    assert_eq!(e.relancer(x, json!({})).await.0, 409, "elle tourne encore");
    // Un autre flux passe pendant ce temps.
    let r = e
        .mener(suite("Autre", json!({}), vec![resultat("ok")]), json!({}))
        .await;
    assert_eq!(r["etat"], "reussie");
    assert_eq!(e.avancer(x, json!({})).await, 204);
    let r = e.en_pause(x, "Deux").await;
    assert_eq!(passage(&r, "Un")["sortie"], "un");
    assert_eq!(passage(&r, "Deux")["entree"]["entree"], "un");
    assert_eq!((e.passages("un"), e.passages("deux")), (1, 0));
    // Dérouler le reste sans plus attendre.
    assert_eq!(e.avancer(x, json!({ "tout": true })).await, 204);
    assert_eq!(e.fini(x).await["sortie"], "trois");
}

#[tokio::test]
async fn a_loop_is_played_again_turn_by_turn_and_a_secret_never_is() {
    let e = env(two_agents()).await;
    let mut v = suite(
        "Tours",
        json!({}),
        vec![
            etape("Boucle", "boucle", json!({ "liste": "a\nb\nc" })),
            etape(
                "Tour",
                "script",
                json!({ "code": "echo x >> tour.log; cat", "entree": "{{ boucle.sortie.element }}" }),
            ),
            resultat("{{ boucle.sortie.resultats }}"),
        ],
    );
    relier(
        &mut v,
        &[
            ("Départ", "sortie", "Boucle"),
            ("Boucle", "encore", "Tour"),
            ("Tour", "sortie", "Boucle"),
            ("Boucle", "fini", "Résultat"),
        ],
    );
    let f = e.flux(v);
    let premiere = e.lancer(&f, json!({})).await;
    let r = e.fini(&premiere).await;
    assert_eq!(r["sortie"], json!(["a", "b", "c"]));
    let x = e.rejouer(&premiere, json!({})).await;
    assert_eq!(e.fini(&x).await["sortie"], r["sortie"]);
    assert_eq!(e.passages("tour"), 3);
    let (statut, dit) = e
        .relancer(&premiere, json!({ "depuis": id_de(&r, "Tour") }))
        .await;
    assert_eq!(statut, 409);
    assert!(
        dit.as_str().unwrap().contains("repars de la boucle"),
        "{dit}"
    );

    // Une entrée trop longue n'est pas gardée entière : pas de rejeu.
    let f = e.flux(suite("Long", json!({}), vec![resultat("ok")]));
    let long = e.lancer(&f, json!({ "x": "a".repeat(1_100_000) })).await;
    e.fini(&long).await;
    let (statut, dit) = e.relancer(&long, json!({})).await;
    assert_eq!(statut, 409);
    assert!(dit.as_str().unwrap().contains("L'entrée gardée"), "{dit}");
    let court = e.lancer(&f, json!({ "x": "a".repeat(200_000) })).await;
    e.fini(&court).await;
    assert_eq!(e.relancer(&court, json!({})).await.0, 200);
}
