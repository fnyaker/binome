//! Les versions d'un flux : qui, quand, quoi ; comparer, revenir, borner.

use super::*;

/// Un peu plus que le calme de l'éditeur.
const CALME: Duration = Duration::from_millis(500);

fn autre() -> Actor {
    Actor {
        id: "h2".into(),
        name: "Second".into(),
        ..humain()
    }
}

fn dit(texte: &str) -> Value {
    suite("Dit", json!({}), vec![resultat(texte)])
}

impl Env {
    fn changer(&self, qui: &Actor, id: &str, v: &Value) {
        let flux = Flux::lire(v).unwrap();
        self.salle()
            .edit(qui, "flux", |d| doc::remplacer(d, id, &flux))
            .unwrap();
    }

    async fn versions_de(&self, id: &str) -> Vec<Value> {
        let (statut, l) = self
            .flux_api("GET", &format!("flux/{id}/versions"), Value::Null)
            .await;
        assert_eq!(statut, 200, "{l}");
        l.as_array().unwrap().clone()
    }

    fn valeur(&self, id: &str) -> String {
        let f = self.salle().read(|d| doc::trouver(d, id)).unwrap();
        let r = f.flux.nomme("Résultat").unwrap();
        r.texte("valeur").to_string()
    }

    async fn revenir(&self, id: &str, n: u32) -> (u16, Value) {
        let chemin = format!("flux/{id}/versions/{n}/retour");
        self.flux_api("POST", &chemin, json!(humain())).await
    }
}

/// Numéro, auteur et résumé de chaque version.
fn dits(l: &[Value]) -> Vec<(u64, &str, &str)> {
    l.iter()
        .map(|v| {
            (
                v["n"].as_u64().unwrap(),
                v["actorName"].as_str().unwrap(),
                v["summary"].as_str().unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn each_author_makes_a_version_and_any_comes_back() {
    let e = env(two_agents()).await;
    let id = e.flux(dit("un"));
    tokio::time::sleep(CALME).await;
    assert_eq!(dits(&e.versions_de(&id).await), [(1, "Maître", "création")]);
    // Le même humain, peu après : la même version. Un autre : la sienne, même
    // sans attendre le calme.
    e.changer(&humain(), &id, &dit("deux"));
    e.changer(&autre(), &id, &dit("trois"));
    let quoi = "« Résultat » : valeur";
    let l = e.versions_de(&id).await;
    assert_eq!(
        dits(&l),
        [(2, "Second", quoi), (1, "Maître", "création")],
        "{l:?}"
    );
    e.changer(&autre(), &id, &dit("quatre"));
    assert_eq!(e.versions_de(&id).await.len(), 2);
    // Bouger une étape n'en fait pas une.
    let mut bouge = dit("quatre");
    for (i, n) in bouge["noeuds"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        n["x"] = json!(i * 900);
        n["y"] = json!(7);
    }
    e.changer(&humain(), &id, &bouge);
    assert_eq!(e.versions_de(&id).await.len(), 2);

    // Comparer : le flux d'alors, et ce qui a changé depuis.
    let (statut, v) = e
        .flux_api("GET", &format!("flux/{id}/versions/1"), Value::Null)
        .await;
    assert_eq!(statut, 200, "{v}");
    assert_eq!(v["version"]["n"], 1);
    assert_eq!(v["flux"]["noeuds"].as_array().unwrap().len(), 2);
    assert_eq!(
        v["ecarts"],
        json!([{ "quoi": quoi, "avant": "deux", "apres": "quatre" }])
    );

    // Revenir est une version de plus, que la suite ne recouvre pas.
    assert_eq!(e.revenir(&id, 1).await.0, 204);
    assert_eq!(e.valeur(&id), "deux");
    let l = e.versions_de(&id).await;
    assert_eq!(dits(&l)[0], (3, "Maître", "retour à la version 1"));
    e.changer(&humain(), &id, &dit("cinq"));
    let l = e.versions_de(&id).await;
    assert_eq!(dits(&l)[0], (4, "Maître", quoi));
    // Défait aussitôt : la version s'efface.
    e.changer(&humain(), &id, &dit("deux"));
    assert_eq!(e.versions_de(&id).await.len(), 3);

    assert_eq!(e.revenir(&id, 9).await, (409, json!("Pas de version 9.")));
    for chemin in [format!("flux/{id}/versions/9"), "flux/x/versions".into()] {
        assert_eq!(e.flux_api("GET", &chemin, Value::Null).await.0, 404);
    }
}

#[tokio::test]
async fn the_version_of_an_agent_still_waits_for_the_human() {
    let e = env(two_agents()).await;
    let ecrit = json!({ "flux": dit("agent") });
    e.ok("a1", "creer_flux", ecrit).await;
    let id = e.salle().read(|d| doc::trouver(d, "Dit")).unwrap().id;
    let l = e.versions_de(&id).await;
    assert_eq!(dits(&l), [(1, "Assistant", "création")]);
    assert_eq!(
        (&l[0]["agent"], &l[0]["aValider"]),
        (&json!(true), &json!(true))
    );
    // Chaque écriture d'un agent compte.
    e.ok(
        "a1",
        "modifier_flux",
        json!({ "nom": "Dit", "flux": dit("encore") }),
    )
    .await;
    assert_eq!(e.versions_de(&id).await.len(), 2);
    // Validée : la version le retient ; l'autre, non.
    let valider = format!("flux/{id}/valider");
    assert_eq!(e.flux_api("POST", &valider, json!(humain())).await.0, 204);
    let l = e.versions_de(&id).await;
    assert_eq!(
        (&l[0]["aValider"], &l[1]["aValider"]),
        (&json!(false), &json!(true))
    );
    e.revenir(&id, 1).await;
    let f = e.salle().read(|d| doc::trouver(d, &id)).unwrap();
    assert!(f.a_valider, "l'humain n'a jamais accepté celle-là");
    assert_eq!(
        (f.auteur_nom.as_str(), e.valeur(&id).as_str()),
        ("Assistant", "agent")
    );
    e.revenir(&id, 2).await;
    let f = e.salle().read(|d| doc::trouver(d, &id)).unwrap();
    assert!(!f.a_valider);
}

/// Validé puis modifié avant que rien ne soit rangé : la version de l'agent
/// garde l'accord de l'humain, y revenir ne le redemande pas.
#[tokio::test]
async fn an_accepted_version_stays_accepted_when_a_change_follows_at_once() {
    let e = env(two_agents()).await;
    let ecrit = json!({ "flux": dit("agent") });
    e.ok("a1", "creer_flux", ecrit).await;
    let id = e.salle().read(|d| doc::trouver(d, "Dit")).unwrap().id;
    let valider = format!("flux/{id}/valider");
    assert_eq!(e.flux_api("POST", &valider, json!(humain())).await.0, 204);
    e.changer(&humain(), &id, &dit("humain"));
    let l = e.versions_de(&id).await;
    let quoi = "« Résultat » : valeur";
    assert_eq!(
        dits(&l),
        [(2, "Maître", quoi), (1, "Assistant", "création")]
    );
    assert_eq!(l[1]["aValider"], json!(false));
    e.revenir(&id, 1).await;
    let f = e.salle().read(|d| doc::trouver(d, &id)).unwrap();
    assert!(!f.a_valider, "l'humain l'avait acceptée");
}

#[tokio::test]
async fn old_versions_leave_and_a_flow_from_before_keeps_its_state() {
    let e = env(two_agents()).await;
    let store = e.state.store();
    let mut s = store.settings().unwrap();
    s.flow_versions = 2;
    store.save_settings(&s).unwrap();
    let id = e.flux(dit("un"));
    assert_eq!(e.versions_de(&id).await.len(), 1);
    // Ses versions perdues (un flux d'avant elles) : son état est gardé avant
    // le premier changement.
    store
        .journal(&e.project)
        .unwrap()
        .flux_version_oublier(&id, 1)
        .unwrap();
    e.changer(&humain(), &id, &dit("deux"));
    let l = e.versions_de(&id).await;
    let quoi = "« Résultat » : valeur";
    assert_eq!(dits(&l), [(2, "Maître", quoi), (1, "", "état d'avant")]);
    e.changer(&autre(), &id, &dit("trois"));
    let l = e.versions_de(&id).await;
    assert_eq!(dits(&l), [(3, "Second", quoi), (2, "Maître", quoi)]);
    // Le nom d'alors est pris : le flux garde le sien.
    let mut autre_nom = dit("trois");
    autre_nom["nom"] = json!("Nouveau");
    e.changer(&humain(), &id, &autre_nom);
    e.versions_de(&id).await;
    e.flux(dit("homonyme"));
    assert_eq!(e.revenir(&id, 3).await.0, 204);
    let f = e.salle().read(|d| doc::trouver(d, &id)).unwrap();
    assert_eq!(f.flux.nom, "Nouveau");
}

#[tokio::test]
async fn coming_back_also_gives_the_name_back() {
    let e = env(two_agents()).await;
    let id = e.flux(dit("un"));
    e.versions_de(&id).await;
    let mut voisin = dit("à côté");
    voisin["nom"] = json!("Voisin");
    e.flux(voisin);
    let mut renomme = dit("un");
    renomme["nom"] = json!("Nouveau");
    e.changer(&autre(), &id, &renomme);
    assert_eq!(e.versions_de(&id).await.len(), 2);
    assert_eq!(e.revenir(&id, 1).await.0, 204);
    let f = e.salle().read(|d| doc::trouver(d, &id)).unwrap();
    assert_eq!(f.flux.nom, "Dit");
}

#[tokio::test]
async fn a_flow_corrected_before_its_approval_stays_the_one_of_its_agent() {
    let e = env(two_agents()).await;
    e.ok("a1", "creer_flux", json!({ "flux": dit("agent") }))
        .await;
    let id = e.salle().read(|d| doc::trouver(d, "Dit")).unwrap().id;
    e.changer(&humain(), &id, &dit("corrigé"));
    e.changer(&autre(), &id, &dit("encore"));
    let l = e.versions_de(&id).await;
    assert_eq!(
        (&l[1]["agent"], &l[1]["aValider"]),
        (&json!(false), &json!(true))
    );
    assert_eq!(e.revenir(&id, 2).await.0, 204);
    let f = e.salle().read(|d| doc::trouver(d, &id)).unwrap();
    assert!(f.a_valider);
    assert_eq!(
        (f.auteur.as_deref(), e.valeur(&id).as_str()),
        (Some("a1"), "corrigé"),
        "c'est lui qui saura que l'humain accepte"
    );
}

#[tokio::test]
async fn after_a_restart_a_change_is_told_from_what_was_there() {
    let e = env(two_agents()).await;
    let id = e.flux(dit("un"));
    e.versions_de(&id).await;
    let store = Store::open(e.data.path()).unwrap();
    store
        .save_snapshot(&e.project, &e.salle().read(|d| d.fork()))
        .unwrap();
    let encore = AppState::new(store.clone(), TOKEN);
    let salle = encore.room(&e.project).unwrap();
    let flux = Flux::lire(&dit("deux")).unwrap();
    salle
        .edit(&autre(), "flux", |d| doc::remplacer(d, &id, &flux))
        .unwrap();
    let journal = store.journal(&e.project).unwrap();
    let mut l = Vec::new();
    for _ in 0..200 {
        l = journal.flux_versions(&id).unwrap();
        if l.len() > 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let dits: Vec<&str> = l.iter().map(|v| v.summary.as_str()).collect();
    assert_eq!(dits, ["« Résultat » : valeur", "création"]);
}
