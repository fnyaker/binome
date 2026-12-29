//! Un agent dans sa copie de travail (`docs/copies.md`), de bout en bout :
//! ce qu'il écrit ne touche pas au projet tant que personne ne l'a repris.

use super::fichiers::json_de;
use super::recettes::sur_le_pc;
use super::securite::app_approval;
use super::*;

/// Les deux agents, le premier dans sa copie.
fn un_en_copie() -> Vec<Value> {
    let mut agents = two_agents();
    agents[0]["workspace"] = json!("copy");
    agents
}

impl Env {
    async fn copies(&self) -> Vec<Value> {
        self.code_get("copies").await.as_array().unwrap().clone()
    }

    /// Un geste de l'humain sur la copie de `a1`.
    async fn sur_copie(&self, methode: &str, reste: &str, corps: Value) -> (u16, String) {
        self.code_api(methode, &format!("copies/a1{reste}"), Some(corps))
            .await
    }

    fn dossier_copie(&self) -> PathBuf {
        let projet = self.data.path().join(&self.project);
        projet.join("copies/a1/travail")
    }

    /// Attend que l'agent ne travaille plus.
    async fn au_repos(&self) {
        for _ in 0..200 {
            if self.copies().await.iter().all(|c| c["occupe"] == false) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("l'agent travaille encore");
    }
}

#[tokio::test]
async fn an_agent_in_its_copy_gives_its_work_back_once_accepted() {
    let e = env(un_en_copie()).await;
    e.ecrire_fichier("a.txt", "un\n");
    let mut c = e.join("Maître").await;
    c.say("code:ecrit a.txt deux\\n\necrit b.txt b\\n").await;
    let prepare = c.expect("la copie", is_state("a1", "starting")).await;
    assert_eq!(prepare["detail"], "Préparation de sa copie de travail…");
    let fait = e.tour_fini(&mut c, "Assistant", "done").await;
    assert_eq!(e.lu("a.txt").unwrap(), "un\n");
    assert_eq!(e.lu("b.txt"), None);
    assert!(e.versions().await.is_empty());
    // Ces fichiers ne sont pas ceux du projet : rien à ouvrir d'ici.
    let actes = fait["activities"].as_array().unwrap();
    assert!(actes.iter().all(|a| a.get("files").is_none()), "{actes:?}");
    let consigne = e.prompts_of("Assistant")[0][0].clone();
    assert!(consigne.contains("dans ta propre copie"), "{consigne}");
    e.au_repos().await;
    let copies = e.copies().await;
    assert_eq!(copies.len(), 1);
    let copie = &copies[0];
    assert_eq!(
        (&copie["id"], &copie["nom"]),
        (&json!("a1"), &json!("Assistant"))
    );
    assert_eq!(copie["vivant"], true);
    assert_eq!(
        copie["fichiers"],
        json!([
            { "chemin": "a.txt", "genre": "modifie", "plus": 1, "moins": 1, "garde": true },
            { "chemin": "b.txt", "genre": "cree", "plus": 1, "moins": 0, "garde": true }
        ])
    );
    // Ce qui n'agit que sur le projet n'est pas proposé, ni accepté.
    let outils = async |agent: &str| -> Vec<String> {
        let demande = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
        let tous = e.rpc(agent, demande).await["result"]["tools"].clone();
        let noms = tous.as_array().unwrap().iter();
        noms.map(|t| t["name"].as_str().unwrap().to_string())
            .collect()
    };
    let hors_copie = [
        "commiter",
        "pousser",
        "recuperer",
        "demander_avis",
        "tester_version",
        "diagnostics",
    ];
    let en_copie = ["etat_copie", "mettre_a_jour_copie", "rendre_copie"];
    let mut attendus = outils("a2").await;
    assert!(hors_copie.iter().all(|n| attendus.contains(&n.to_string())));
    attendus.retain(|n| !hors_copie.contains(&n.as_str()));
    attendus.extend(en_copie.map(String::from));
    assert_eq!(outils("a1").await, attendus);

    let etat = e.ok("a1", "etat_copie", json!({})).await;
    assert!(etat.starts_with("Changé dans ta copie :\n- a.txt (modifié, +1 −1)"));

    // L'humain lit ce qui revient, et refuse d'abord.
    let rendre = || e.tool("a1", "rendre_copie", json!({ "resume": "Fini" }));
    for (choix, erreur) in [("refuser", true), ("autoriser", false)] {
        let ((texte, est_erreur), ()) = tokio::join!(rendre(), async {
            let p = c.expect("la demande", |v| v["type"] == "permission").await;
            assert_eq!(p["kind"], "merge");
            assert_eq!(p["title"], "Assistant rend son travail : Fini");
            assert_eq!(
                p["detail"],
                "- a.txt (modifié, +1 −1)\n- b.txt (créé, +1 −0)"
            );
            assert_eq!(e.lu("b.txt"), None);
            c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": choix }))
                .await;
        });
        assert_eq!(est_erreur, erreur, "{texte}");
        let attendu = if erreur {
            "Ton travail reste dans ta copie"
        } else {
            "en une version que l'humain peut annuler : a.txt, b.txt."
        };
        assert!(texte.contains(attendu), "{texte}");
    }
    assert_eq!(e.lu("a.txt").unwrap(), "deux\n");
    assert_eq!(
        e.versions().await,
        ["Assistant : Fini [modifie a.txt +1 -1, cree b.txt +1 -0]"]
    );
    let version = e.code_get("versions").await[0].clone();
    assert_eq!(version["message"], fait["id"]);
    let rien = e
        .fails("a1", "rendre_copie", json!({ "resume": "Encore" }))
        .await;
    assert_eq!(rien, "Rien à reprendre : la copie n'a rien changé.");
}

#[tokio::test]
async fn an_agent_only_asks_for_what_can_be_taken() {
    let e = env(un_en_copie()).await;
    app_approval(&e, "merge", "auto");
    e.ecrire_fichier("a", "un\n");
    let mut c = e.join("Maître").await;
    c.say("code:ecrit a moi\\n\necrit b b\\n").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    e.ecrire_fichier("a", "lui\n");
    let rendre = |fichiers: Value| {
        let args = json!({ "resume": "Fini", "fichiers": fichiers });
        e.tool("a1", "rendre_copie", args)
    };
    let (texte, erreur) = rendre(Value::Null).await;
    assert!(
        erreur && texte.contains("au même endroit depuis : a."),
        "{texte}"
    );
    let (texte, erreur) = rendre(json!(["./b"])).await;
    assert!(!erreur, "{texte}");
    assert_eq!(e.lu("b").unwrap(), "b\n");
    let maj = e.ok("a1", "mettre_a_jour_copie", json!({})).await;
    assert!(
        maj.contains("conflits marqués dans ces fichiers : a."),
        "{maj}"
    );
    let vide = e
        .fails("a1", "rendre_copie", json!({ "resume": " " }))
        .await;
    assert!(vide.starts_with("Dis en une phrase"));
}

#[tokio::test]
async fn the_human_takes_updates_and_erases_a_copy() {
    let e = env(un_en_copie()).await;
    e.ecrire_fichier("a", "un\n");
    let mut c = e.join("Maître").await;
    c.say("code:ecrit a deux\\n\necrit n n\\n").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    e.au_repos().await;
    let paire = e.code_get("copies/a1/fichier?chemin=a").await;
    assert_eq!(
        paire,
        json!({ "avant": "un\n", "apres": "deux\n", "garde": true })
    );
    let vieux = json!({ "chemins": null, "sceau": "autre" });
    assert_eq!(e.sur_copie("POST", "/reprendre", vieux).await.0, 409);
    let sceau = e.copies().await[0]["sceau"].clone();
    let corps = json!({ "chemins": ["a"], "sceau": sceau });
    let (statut, faits) = e.sur_copie("POST", "/reprendre", corps).await;
    assert_eq!((statut, json_de(&faits)), (200, json!(["a"])));
    assert_eq!(e.lu("a").unwrap(), "deux\n");
    assert_eq!(
        e.versions().await,
        ["Assistant : Repris depuis sa copie [modifie a +1 -1]"]
    );
    e.ecrire_fichier("p", "p\n");
    let (statut, fait) = e.sur_copie("POST", "/mettre-a-jour", json!({})).await;
    assert_eq!(
        (statut, json_de(&fait)),
        (
            200,
            json!({ "repris": ["p"], "conflits": [], "gardes": [] })
        )
    );
    // L'agent l'apprend à son prochain tour, dans la même session.
    c.say("code:attend feu").await;
    c.expect("il travaille", is_state("a1", "thinking")).await;
    assert_eq!(e.copies().await[0]["occupe"], true);
    let (statut, texte) = e.sur_copie("DELETE", "", json!({})).await;
    assert_eq!(statut, 409);
    assert!(
        texte.starts_with("Assistant travaille dans cette copie"),
        "{texte}"
    );
    let tout = json!({ "chemins": null });
    assert_eq!(e.sur_copie("POST", "/reprendre", tout).await.0, 409);
    assert_eq!(
        e.sur_copie("POST", "/mettre-a-jour", json!({})).await.0,
        409
    );
    std::fs::write(e.dossier_copie().join("feu"), "").unwrap();
    e.tour_fini(&mut c, "Assistant", "done").await;
    let prompts = e.prompts_of("Assistant");
    assert_eq!(prompts.len(), 2);
    assert_eq!(
        prompts[1][0],
        "[Binome] L'humain a repris dans le projet, depuis ta copie : a.\nTa copie est à jour avec le projet.\nRepris du projet, relis-les avant d'y toucher : p."
    );
    e.au_repos().await;
    assert_eq!(e.sur_copie("DELETE", "", json!({})).await.0, 204);
    assert!(e.copies().await.is_empty());
    // Refaite, elle relance sa session.
    let avant = e.sessions().len();
    c.say("code:lit a").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    assert_eq!(e.sessions().len(), avant + 1);
    assert_eq!(std::fs::read_dir(e.dossier_copie()).unwrap().count(), 2);
}

#[tokio::test]
async fn what_happened_to_a_copy_is_told_again_after_a_crash() {
    let e = env(un_en_copie()).await;
    let mut c = e.join("Maître").await;
    c.say("code:ecrit a un\\n").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    e.au_repos().await;
    e.ecrire_fichier("p", "p\n");
    let (statut, _) = e.sur_copie("POST", "/mettre-a-jour", json!({})).await;
    assert_eq!(statut, 200);
    c.say("plante:temoin").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    let dit = e.prompts_of("Assistant").pop().unwrap().join("\n");
    assert!(dit.contains("Un premier essai de ce tour"), "{dit}");
    assert!(dit.contains("Repris du projet, relis-les"), "{dit}");
}

#[tokio::test]
async fn a_copy_with_work_outlives_its_agent() {
    let e = env(un_en_copie()).await;
    e.ecrire_fichier("a", "un\n");
    let mut c = e.join("Maître").await;
    c.say("code:lit a").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    e.au_repos().await;
    // Intacte, elle part dès qu'elle ne sert plus.
    e.set_agents(two_agents()).await;
    for _ in 0..200 {
        if e.copies().await.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(e.copies().await.is_empty());
    e.set_agents(un_en_copie()).await;
    c.say("code:ecrit a deux\\n").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    e.au_repos().await;
    e.set_agents(vec![agent("a2", "Critique")]).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let copie = e.copies().await[0].clone();
    assert_eq!(
        (&copie["vivant"], &copie["nom"]),
        (&json!(false), &json!("Assistant"))
    );
    let tout = json!({ "chemins": null, "sceau": copie["sceau"] });
    assert_eq!(e.sur_copie("POST", "/reprendre", tout).await.0, 200);
    assert_eq!(e.lu("a").unwrap(), "deux\n");
}

#[tokio::test]
async fn a_closed_thread_lets_go_of_a_copy_without_work() {
    let e = env(un_en_copie()).await;
    e.ecrire_fichier("a", "un\n");
    let mut c = e.join("Maître").await;
    let lu = c.open_channel(Some("Lecture"), &["a1"]).await;
    let ecrit = c.open_channel(Some("Écriture"), &["a1"]).await;
    for (fil, texte) in [(&lu, "code:lit a"), (&ecrit, "code:ecrit a deux\\n")] {
        c.say_in(fil["id"].as_str().unwrap(), texte).await;
        e.tour_fini(&mut c, "Assistant", "done").await;
    }
    e.au_repos().await;
    assert_eq!(e.copies().await.len(), 2);
    for fil in [&lu, &ecrit] {
        c.send(json!({ "type": "closeChannel", "channel": fil["id"], "closed": true }))
            .await;
    }
    for _ in 0..200 {
        if e.copies().await.len() < 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // Celle où il a écrit attend d'être relue.
    let reste = e.copies().await;
    assert_eq!(reste.len(), 1, "{reste:?}");
    let cle = format!("a1@{}", ecrit["id"].as_str().unwrap());
    assert_eq!(reste[0]["id"], cle);
}

#[tokio::test]
async fn an_agent_in_its_copy_has_other_tools() {
    let e = env(un_en_copie()).await;
    let outils = async |agent: &str| {
        let demande = json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/list" });
        tool_names(&e.rpc(agent, demande).await)
    };
    let (en_copie, ordinaire) = (outils("a1").await, outils("a2").await);
    for nom in ["etat_copie", "mettre_a_jour_copie", "rendre_copie"] {
        assert!(en_copie.iter().any(|n| n == nom), "{nom}");
        assert!(!ordinaire.iter().any(|n| n == nom), "{nom}");
        let refus = e.fails("a2", nom, json!({ "resume": "x" })).await;
        assert!(refus.contains("tu n'as pas de copie"), "{refus}");
    }
    for nom in ["commiter", "pousser", "recuperer", "demander_avis"] {
        assert!(!en_copie.iter().any(|n| n == nom), "{nom}");
        assert!(ordinaire.iter().any(|n| n == nom), "{nom}");
        let refus = e.fails("a1", nom, json!({ "message": "x" })).await;
        assert!(refus.starts_with("Tu travailles dans ta propre copie"));
    }
}

#[tokio::test]
async fn recipes_run_in_the_copy_beside_those_of_the_project() {
    let e = sur_le_pc().await;
    e.set_agents(un_en_copie()).await;
    let recettes = r#"{ "version": 1, "recettes": {
        "tester": { "commande": "cat a" }, "deployer": { "commande": "true" } } }"#;
    e.ecrire_fichier(".binome/recettes.json", recettes);
    e.ecrire_fichier("a", "projet\n");
    let mut c = e.join("Maître").await;
    c.say("code:ecrit a copie\\n").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    let lancer = |agent: &'static str| e.ok(agent, "lancer_recette", json!({ "nom": "tester" }));
    let dit = lancer("a1").await;
    assert!(dit.starts_with("« tester · Assistant » a réussi"), "{dit}");
    lancer("a2").await;
    let journal = async |agent: &str, recette: &str| {
        let lu = e
            .ok(agent, "lire_journal", json!({ "recette": recette }))
            .await;
        lu.lines().last().unwrap().to_string()
    };
    assert_eq!(journal("a1", "tester").await, "copie");
    assert_eq!(journal("a1", "tester · Assistant").await, "copie");
    assert_eq!(journal("a2", "tester").await, "projet");
    let liste = e.ok("a1", "lister_recettes", json!({})).await;
    assert!(liste.contains("« tester · Assistant » a réussi"), "{liste}");
    let refus = e
        .fails("a1", "lancer_recette", json!({ "nom": "deployer" }))
        .await;
    assert!(refus.contains("part du projet"), "{refus}");
}

#[tokio::test]
async fn what_runs_in_a_copy_stops_with_it() {
    let e = sur_le_pc().await;
    let mut agents = un_en_copie();
    agents[1]["workspace"] = json!("copy");
    e.set_agents(agents.clone()).await;
    let recettes =
        r#"{ "version": 1, "recettes": { "tester": { "commande": "touch parti; sleep 300" } } }"#;
    e.ecrire_fichier(".binome/recettes.json", recettes);
    let copies = e.data.path().join(&e.project).join("copies");
    let lancer = |agent: &'static str| e.ok(agent, "lancer_recette", json!({ "nom": "tester" }));
    let partie = async |agent: &str| {
        let temoin = copies.join(agent).join("travail/parti");
        for _ in 0..400 {
            if temoin.exists() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("la recette de {agent} n'est pas partie");
    };
    let mut c = e.join("Maître").await;
    c.say("code:ecrit a copie\\n").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    c.say("@Critique code:ecrit a copie\\n").await;
    e.tour_fini(&mut c, "Critique", "done").await;
    e.au_repos().await;

    // Le premier quitte sa copie : ce qu'il y lançait s'arrête, et rien d'autre.
    let mut autre = std::pin::pin!(lancer("a2"));
    let suite = async {
        let (dit, ()) = tokio::join!(lancer("a1"), async {
            partie("a1").await;
            partie("a2").await;
            agents[0]["workspace"] = json!("shared");
            e.set_agents(agents.clone()).await;
        });
        dit
    };
    let dit = tokio::select! {
        dit = suite => dit,
        dit = &mut autre => panic!("l'autre s'est arrêtée : {dit}"),
    };
    assert!(dit.contains("a été arrêtée"), "{dit}");
    // Un arrêt de trop finirait presque en même temps : lui laisser le temps.
    let ensuite = tokio::time::timeout(Duration::from_secs(1), &mut autre).await;
    assert!(ensuite.is_err(), "l'autre s'est arrêtée : {ensuite:?}");

    // Une copie effacée arrête aussi ce qui y tourne.
    let (dit, fait) = tokio::join!(autre, e.code_api("DELETE", "copies/a2", Some(json!({}))));
    assert_eq!(fait.0, 204, "{}", fait.1);
    assert!(dit.contains("a été arrêtée"), "{dit}");
}
