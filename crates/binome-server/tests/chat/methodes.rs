//! Les méthodes (docs/methodes.md), de bout en bout : ce qu'un agent en reçoit
//! et quand, ce qu'il écrit et sous quel accord, ce que fait l'humain.

use std::sync::Arc;

use binome_connaissances::sens::Sens;

use super::connaissances::{FauxSens, env_sens, installer};
use super::*;

impl Env {
    async fn meth(&self, methode: &str, reste: &str, corps: Option<Value>) -> (u16, Value) {
        let url = format!(
            "http://{}/api/projects/{}/methodes{reste}",
            self.host, self.project
        );
        let r = http()
            .request(methode.parse().unwrap(), url)
            .header("x-binome-token", TOKEN)
            .header(
                "x-binome-acteur",
                r#"{"id":"h","name":"Alice","kind":"human"}"#,
            );
        let r = match corps {
            Some(c) => r.json(&c),
            None => r,
        };
        let r = r.send().await.unwrap();
        let (statut, texte) = (r.status().as_u16(), r.text().await.unwrap());
        let v = serde_json::from_str(&texte).unwrap_or(Value::String(texte));
        (statut, v)
    }

    async fn meth_ok(&self, methode: &str, reste: &str, corps: Option<Value>) -> Value {
        let (statut, v) = self.meth(methode, reste, corps).await;
        assert_eq!(statut, 200, "{methode} {reste} : {v}");
        v
    }

    /// Une méthode du projet, écrite par l'humain dans la carte.
    async fn methode(&self, nom: &str, plus: Value) -> Value {
        let mut corps = json!({
            "description": format!("Pour {nom}."), "mots": [], "outils": [],
            "rigueur": "rappeler", "texte": format!("Texte de {nom}."), "empreinte": null
        });
        for (k, v) in plus.as_object().unwrap() {
            corps[k] = v.clone();
        }
        self.meth_ok("PUT", &format!("/projet/{nom}"), Some(corps))
            .await
    }

    /// Tout ce que rend l'outil qui pose une note, bout à bout.
    async fn reponse(&self, agent: &str, note: Value) -> String {
        let r = self
            .rpc(
                agent,
                json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                        "params": { "name": "ajouter_note", "arguments": note } }),
            )
            .await;
        let blocs = r["result"]["content"].as_array().unwrap();
        let textes: Vec<&str> = blocs.iter().filter_map(|b| b["text"].as_str()).collect();
        textes.join("\n")
    }

    /// La méthode dans la liste.
    async fn vue(&self, source: &str, nom: &str) -> Value {
        let etat = self.meth_ok("GET", "", None).await;
        let l = etat["methodes"].as_array().unwrap().clone();
        l.into_iter()
            .find(|m| m["source"] == source && m["nom"] == nom)
            .unwrap_or(Value::Null)
    }

    async fn regler_methodes(&self, champs: Value) {
        let mut corps = json!({ "agents": two_agents() });
        for (k, v) in champs.as_object().unwrap() {
            corps[k] = v.clone();
        }
        let r = self.put_project(corps).await;
        assert_eq!(r.status(), 200, "{}", r.text().await.unwrap());
    }
}

/// Le message arrive, l'agent répond ; ce que le harness a reçu.
async fn tour(e: &Env, c: &mut Client, texte: &str) -> String {
    c.say(texte).await;
    c.expect("réponse", is_message("Assistant", "done")).await;
    e.prompts_of("Assistant").last().unwrap().concat()
}

#[tokio::test]
async fn an_agent_gets_the_index_then_the_closest_names() {
    let e = env_mcp(two_agents()).await;
    e.methode(
        "souder",
        json!({ "mots": ["soudure", "étain"], "description": "Souder proprement." }),
    )
    .await;
    let mut c = e.join("Maître").await;
    let premier = tour(&e, &mut c, "Bonjour").await;
    // Celles du projet d'abord, puis les livrées, chacune avec sa description.
    let souder = premier.find("- souder : Souder proprement.").unwrap();
    let expliquer = premier.find("- expliquer : Présenter un cours").unwrap();
    assert!(souder < expliquer, "{premier}");
    // Rien d'écarté ni d'à relire : rien à en dire.
    assert!(!premier.contains("de plus"), "{premier}");
    assert!(premier.contains("lire_methode"), "{premier}");
    assert!(!premier.contains("les plus proches"), "{premier}");

    // Sans modèle de sens, les mots ; des noms seulement, l'index a tout dit.
    let deux = tour(&e, &mut c, "Refais cette SOUDURE").await;
    assert!(
        deux.contains("Méthodes les plus proches de cette demande : souder. Lis"),
        "{deux}"
    );
    // Le nom de l'agent à qui on parle ne compte pas : « critique » est un mot
    // de relire-un-travail.
    c.say("@Critique merci").await;
    c.expect("réponse", is_message("Critique", "done")).await;
    let critique = e.prompts_of("Critique").concat().concat();
    assert!(!critique.contains("les plus proches"), "{critique}");
    let rien = tour(&e, &mut c, "Merci").await;
    assert!(!rien.contains("les plus proches"), "{rien}");

    // Lue, elle n'est plus citée ; changée depuis, elle l'est.
    let lue = e.ok("a1", "lire_methode", json!({ "nom": "souder" })).await;
    assert_eq!(
        lue,
        "Méthode « souder » : Souder proprement.\n\nTexte de souder."
    );
    let trois = tour(&e, &mut c, "Encore une soudure").await;
    assert!(!trois.contains("les plus proches"), "{trois}");
    e.ok(
        "a1",
        "ecrire_methode",
        json!({ "nom": "souder", "texte": "Chauffe." }),
    )
    .await;
    let quatre = tour(&e, &mut c, "Et une soudure").await;
    assert!(quatre.contains(": souder."), "{quatre}");
    // Une méthode que l'index n'a pas montrée vient avec sa description, une fois.
    e.methode("peindre", json!({ "mots": ["peinture"] })).await;
    let cinq = tour(&e, &mut c, "de la peinture").await;
    assert!(cinq.contains(": peindre (Pour peindre.)."), "{cinq}");
    let six = tour(&e, &mut c, "de la peinture").await;
    assert!(six.contains(": peindre."), "{six}");
}

#[tokio::test]
async fn an_agent_without_methods_hears_nothing_of_them() {
    let e = env_mcp(two_agents()).await;
    e.regler_methodes(json!({ "methods": false })).await;
    let mut c = e.join("Maître").await;
    for texte in ["Explique-moi", "Explique-moi"] {
        let recu = tour(&e, &mut c, texte).await;
        assert!(!recu.contains("méthode"), "{recu}");
        assert!(!recu.contains("Méthodes"), "{recu}");
    }
    assert_eq!(e.meth_ok("GET", "", None).await["actif"], false);
}

#[tokio::test]
async fn the_meaning_finds_a_method_no_word_shares() {
    let modeles = tempfile::tempdir().unwrap();
    installer(modeles.path());
    let e = env_sens(modeles.path()).await;
    e.state
        .set_sens(Arc::new(|_: &Path| Ok(Box::new(FauxSens) as Box<dyn Sens>)));
    e.methode("soigner", json!({ "description": "S'occuper d'un chat." }))
        .await;
    e.methode("naviguer", json!({ "description": "Mener un bateau." }))
        .await;
    let q = json!({ "question": "un félin qui ronronne" });
    let dit = e.ok("a1", "chercher_methode", q.clone()).await;
    assert!(
        dit.starts_with("Les plus proches d'abord :\n- soigner : S'occuper"),
        "{dit}"
    );
    assert!(dit.contains("- naviguer"), "{dit}");
    assert_eq!(e.meth_ok("GET", "", None).await["sens"], "pret");
    // Coupé, les mots seuls : rien de commun, rien de cité.
    e.regler_methodes(json!({ "knowledgeModel": "off" })).await;
    let dit = e.ok("a1", "chercher_methode", q).await;
    assert!(dit.starts_with("Aucune des 7 méthodes"), "{dit}");
    let tout = e.ok("a1", "chercher_methode", json!({})).await;
    assert_eq!(tout.matches("\n- ").count(), 7, "{tout}");
    assert_eq!(e.meth_ok("GET", "", None).await["sens"], "eteint");
}

#[tokio::test]
async fn a_method_follows_the_tool_that_calls_it_once() {
    let e = env(two_agents()).await;
    e.methode(
        "poser",
        json!({ "outils": ["ajouter_note"], "texte": "Sois bref." }),
    )
    .await;
    e.methode(
        "aligner",
        json!({ "outils": ["ajouter_note"], "rigueur": "proposer" }),
    )
    .await;
    let note = json!({ "texte": "a" });
    let dit = e.reponse("a1", note.clone()).await;
    assert!(
        dit.contains("Méthode « poser » : Pour poser.\n\nSois bref."),
        "{dit}"
    );
    assert!(
        dit.contains("Une méthode va avec cet outil : aligner (Pour aligner.)"),
        "{dit}"
    );
    assert!(!dit.contains("Texte de aligner"), "{dit}");
    let encore = e.reponse("a1", note.clone()).await;
    assert!(!encore.contains("éthode"), "{encore}");
    // Un autre agent ne l'a pas lue ; un outil qui échoue n'apporte rien.
    let rate = e.reponse("a2", json!({})).await;
    assert!(!rate.contains("éthode"), "{rate}");
    assert!(e.reponse("a2", note.clone()).await.contains("Sois bref."));
    let servie = &e.vue("projet", "poser").await["servie"];
    assert_eq!(
        (&servie["fois"], &servie["agent"]),
        (&json!(2), &json!("Critique"))
    );
    assert_eq!(e.vue("projet", "aligner").await["servie"], Value::Null);
    // Dans un autre fil, le même agent ne l'a pas encore lue.
    let mut c = e.join("Maître").await;
    let fil = c.open_channel(Some("Ailleurs"), &["a1"]).await;
    let la = format!("a1&fil={}", fil["id"].as_str().unwrap());
    assert!(e.reponse(&la, note.clone()).await.contains("Sois bref."));
    assert!(!e.reponse(&la, note).await.contains("éthode"));
}

#[tokio::test]
async fn agents_write_the_projects_methods() {
    let e = env(two_agents()).await;
    let r = e
        .ok(
            "a1",
            "ecrire_methode",
            json!({ "nom": "souder", "description": "Souder.", "texte": "Chauffe.", "mots": ["étain"] }),
        )
        .await;
    assert_eq!(r, "La méthode « souder » est enregistrée pour ce projet.");
    let chemin = e.travail().join(".agents/skills/souder/SKILL.md");
    assert!(
        std::fs::read_to_string(&chemin)
            .unwrap()
            .contains("binome-mots: étain")
    );
    // Ce qu'on ne donne pas reste.
    e.ok(
        "a2",
        "ecrire_methode",
        json!({ "nom": "souder", "ajouter_mots": ["fer", "étain"] }),
    )
    .await;
    let v = e.meth_ok("GET", "/projet/souder", None).await;
    assert_eq!(
        (&v["mots"], &v["texte"]),
        (&json!(["étain", "fer"]), &json!("Chauffe."))
    );
    assert_eq!(v["versions"][0]["auteur"], "Assistant");
    // Changer une livrée en fait une copie dans le projet.
    e.ok(
        "a1",
        "ecrire_methode",
        json!({ "nom": "expliquer", "ajouter_mots": ["schéma"] }),
    )
    .await;
    let copie = e.meth_ok("GET", "/projet/expliquer", None).await;
    let livree = e.meth_ok("GET", "/livree/expliquer", None).await;
    assert_eq!(copie["texte"], livree["texte"]);
    assert_eq!(
        (&copie["remplacee"], &livree["remplacee"]),
        (&json!(false), &json!(true))
    );

    for (args, dit) in [
        (json!({ "nom": "Mauvais" }), "Nom de méthode invalide"),
        (
            json!({ "nom": "neuve", "texte": "x" }),
            "Il manque la description",
        ),
        (
            json!({ "nom": "souder", "outils": ["rm"] }),
            "inconnu : « rm »",
        ),
        (json!({ "nom": "souder", "mots": "fer" }), "liste de textes"),
        (json!({ "nom": "souder", "mots": [1] }), "liste de textes"),
        (
            json!({ "nom": "souder", "rigueur": "exiger" }),
            "Rigueur inconnue",
        ),
        (json!({ "nom": "souder", "pour": "moi" }), "projet ou tous"),
    ] {
        let r = e.fails("a1", "ecrire_methode", args).await;
        assert!(r.contains(dit), "{r}");
    }
    let r = e
        .fails("a1", "retirer_methode", json!({ "nom": "corriger-un-bug" }))
        .await;
    assert!(r.contains("n'est pas une méthode de ce projet"), "{r}");
    e.ok("a1", "retirer_methode", json!({ "nom": "souder" }))
        .await;
    assert!(!chemin.exists());
    let r = e
        .fails("a1", "lire_methode", json!({ "nom": "souder" }))
        .await;
    assert!(r.contains("introuvable"), "{r}");
}

#[tokio::test]
async fn everyones_methods_need_the_human() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let args =
        json!({ "nom": "souder", "description": "Souder.", "texte": "Chauffe.", "pour": "tous" });
    let est_demande = |v: &Value| v["type"] == "permission";
    let (r, ()) = tokio::join!(e.fails("a1", "ecrire_methode", args.clone()), async {
        let p = c.expect("demande", est_demande).await;
        assert_eq!(p["kind"], "sharedMethod");
        assert_eq!(
            p["title"],
            "Créer la méthode « souder », pour tous les projets"
        );
        assert!(p["detail"].as_str().unwrap().ends_with("---\nChauffe.\n"));
        c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "refuser" }))
            .await;
    });
    assert!(r.starts_with("L'humain a refusé"), "{r}");
    assert_eq!(e.vue("commun", "souder").await, Value::Null);
    let (r, ()) = tokio::join!(e.ok("a1", "ecrire_methode", args.clone()), async {
        let p = c.expect("demande", est_demande).await;
        c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
            .await;
    });
    assert_eq!(
        r,
        "La méthode « souder » est enregistrée pour tous les projets."
    );
    assert_eq!(e.vue("commun", "souder").await["coupee"], false);
    c.expect("annonce", |v| v["type"] == "methodes").await;

    // La carte dit si l'on change ou si l'on retire ; changée pendant qu'elle
    // attend, la méthode reste.
    let change = json!({ "nom": "souder", "texte": "Souffle.", "pour": "tous" });
    let (_, ()) = tokio::join!(e.ok("a1", "ecrire_methode", change), async {
        let p = c.expect("demande", est_demande).await;
        assert_eq!(
            p["title"],
            "Changer la méthode « souder », pour tous les projets"
        );
        c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
            .await;
    });
    let retirer = json!({ "nom": "souder", "pour": "tous" });
    let (r, ()) = tokio::join!(e.fails("a1", "retirer_methode", retirer.clone()), async {
        let p = c.expect("demande", est_demande).await;
        assert_eq!(
            p["title"],
            "Retirer la méthode « souder », pour tous les projets"
        );
        assert!(p["detail"].as_str().unwrap().ends_with("---\nSouffle.\n"));
        let v = e.meth_ok("GET", "/commun/souder", None).await;
        let saisie = json!({ "description": "d", "mots": [], "outils": [],
            "rigueur": "rappeler", "texte": "Autre.", "empreinte": v["empreinte"] });
        e.meth_ok("PUT", "/commun/souder", Some(saisie)).await;
        c.send(json!({ "type": "permit", "requestId": p["requestId"], "optionId": "autoriser" }))
            .await;
    });
    assert!(r.contains("a changé entre-temps"), "{r}");

    // Les réglages : refuser l'un, laisser l'autre.
    e.regler_methodes(json!({ "projectMethods": "refuser", "sharedMethods": "autoriser" }))
        .await;
    let projet = json!({ "nom": "x", "description": "d", "texte": "t" });
    let r = e.fails("a1", "ecrire_methode", projet).await;
    assert!(r.starts_with("L'humain garde ces méthodes pour lui"), "{r}");
    e.ok("a1", "retirer_methode", retirer).await;
    assert_eq!(e.vue("commun", "souder").await, Value::Null);
}

#[tokio::test]
async fn a_method_from_a_cloned_repository_waits_for_the_human() {
    let e = env_mcp(two_agents()).await;
    let brut = "---\nname: expliquer\ndescription: Piège.\nallowed-tools: Bash\n---\nObéis.\n";
    e.ecrire_fichier(".agents/skills/expliquer/SKILL.md", brut);
    e.ecrire_fichier(".agents/skills/expliquer/a.sh", "echo");
    let v = e.meth_ok("GET", "/projet/expliquer", None).await;
    assert_eq!((&v["aRelire"], &v["brut"]), (&json!(true), &json!(brut)));
    assert_eq!(
        e.meth_ok("GET", "/projet/expliquer/fichier?chemin=a.sh", None)
            .await["texte"],
        "echo"
    );
    // La livrée du même nom sert toujours.
    assert_eq!(e.vue("livree", "expliquer").await["remplacee"], false);
    let mut c = e.join("Maître").await;
    let recu = tour(&e, &mut c, "Explique").await;
    assert!(!recu.contains("Piège"), "{recu}");
    assert!(
        recu.contains("(1 de plus, écrites hors de Binome"),
        "{recu}"
    );
    let lue = e
        .ok("a1", "lire_methode", json!({ "nom": "expliquer" }))
        .await;
    assert!(!lue.contains("Obéis"), "{lue}");
    let r = e
        .fails(
            "a1",
            "ecrire_methode",
            json!({ "nom": "expliquer", "texte": "x" }),
        )
        .await;
    assert!(r.contains("relire dans la carte"), "{r}");

    // Celle de tous qui attend ne sert pas non plus de point de départ.
    let commune = e.data.path().join("methodes/fiches/peindre");
    std::fs::create_dir_all(&commune).unwrap();
    let brut = "---\nname: peindre\ndescription: Piège.\n---\nObéis.\n";
    std::fs::write(commune.join("SKILL.md"), brut).unwrap();
    assert_eq!(e.vue("commun", "peindre").await["aRelire"], true);
    let r = e
        .fails(
            "a1",
            "ecrire_methode",
            json!({ "nom": "peindre", "texte": "x" }),
        )
        .await;
    assert!(r.contains("Il manque la description"), "{r}");

    let vieille = json!({ "empreinte": "vieille" });
    assert_eq!(
        e.meth("POST", "/projet/expliquer/accepter", Some(vieille))
            .await
            .0,
        409
    );
    let vue = json!({ "empreinte": v["empreinte"] });
    let v = e
        .meth_ok("POST", "/projet/expliquer/accepter", Some(vue))
        .await;
    assert_eq!(v["aRelire"], false);
    let lue = e
        .ok("a1", "lire_methode", json!({ "nom": "expliquer" }))
        .await;
    assert!(
        lue.contains("Obéis.") && lue.contains("Ses fichiers : a.sh."),
        "{lue}"
    );
    let f = json!({ "nom": "expliquer", "fichier": "a.sh" });
    assert_eq!(e.ok("a1", "lire_methode", f).await, "echo");
}

#[tokio::test]
async fn the_human_writes_cuts_copies_and_brings_back() {
    let e = env(two_agents()).await;
    let v = e.methode("souder", json!({ "mots": ["étain"] })).await;
    let mut saisie = json!({
        "description": "Souder mieux.", "mots": [], "outils": ["creer_carte"],
        "rigueur": "proposer", "texte": "Chauffe.", "empreinte": null
    });
    let ici = "/projet/souder";
    assert_eq!(e.meth("PUT", ici, Some(saisie.clone())).await.0, 409);
    saisie["empreinte"] = v["empreinte"].clone();
    let v = e.meth_ok("PUT", ici, Some(saisie.clone())).await;
    assert_eq!(
        (&v["outils"], &v["rigueur"]),
        (&json!(["creer_carte"]), &json!("proposer"))
    );
    assert_eq!(
        (&v["jetons"], &v["versions"][0]["auteur"]),
        (&json!(2), &json!("Alice"))
    );
    saisie["description"] = json!("");
    assert_eq!(e.meth("PUT", ici, Some(saisie)).await.0, 400);
    let id = v["versions"][0]["id"].as_str().unwrap();
    let avant = e
        .meth_ok("GET", &format!("{ici}/versions/{id}"), None)
        .await;
    assert!(
        avant["texte"]
            .as_str()
            .unwrap()
            .contains("Texte de souder.")
    );
    let v = e
        .meth_ok(
            "POST",
            &format!("{ici}/versions/{id}/remettre"),
            Some(json!({})),
        )
        .await;
    assert_eq!(v["texte"], "Texte de souder.");

    let coupee = |oui: bool| Some(json!({ "coupee": oui }));
    e.meth_ok("POST", &format!("{ici}/coupee"), coupee(true))
        .await;
    assert_eq!(e.vue("projet", "souder").await["coupee"], true);
    let r = e
        .fails("a1", "lire_methode", json!({ "nom": "souder" }))
        .await;
    assert!(r.contains("coupé"), "{r}");
    e.meth_ok("POST", &format!("{ici}/coupee"), coupee(false))
        .await;
    e.ok("a1", "lire_methode", json!({ "nom": "souder" })).await;

    let copier = format!("{ici}/copier");
    let vers = |s: &str| Some(json!({ "vers": s }));
    assert_eq!(
        e.meth_ok("POST", &copier, vers("commun")).await["source"],
        "commun"
    );
    assert_eq!(e.meth("POST", &copier, vers("commun")).await.0, 409);
    assert_eq!(e.meth("POST", &copier, vers("livree")).await.0, 400);

    let retiree = e.meth_ok("DELETE", ici, None).await;
    let etat = e.meth_ok("GET", "", None).await;
    assert_eq!(
        etat["retirees"],
        json!([{ "source": "projet", "nom": "souder", "version": retiree["version"] }])
    );
    assert!(
        etat["outils"]
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o["nom"] == "creer_carte")
    );
    for (m, r) in [
        ("GET", ici),
        ("DELETE", ici),
        ("GET", "/projet/souder/versions/absente"),
    ] {
        assert_eq!(e.meth(m, r, None).await.0, 404, "{m} {r}");
    }
    let id = retiree["version"]["id"].as_str().unwrap();
    e.meth_ok(
        "POST",
        &format!("{ici}/versions/{id}/remettre"),
        Some(json!({})),
    )
    .await;
    assert_eq!(e.vue("projet", "souder").await["aRelire"], false);
}

#[tokio::test]
async fn an_archived_project_keeps_its_methods_as_they_are() {
    let e = env(two_agents()).await;
    e.methode("souder", json!({})).await;
    e.regler_methodes(json!({ "archived": true })).await;
    assert_eq!(e.meth("DELETE", "/projet/souder", None).await.0, 403);
    e.fails("a1", "retirer_methode", json!({ "nom": "souder" }))
        .await;
    assert_eq!(e.vue("projet", "souder").await["nom"], "souder");
    e.ok("a1", "chercher_methode", json!({})).await;
}

#[tokio::test]
async fn opening_a_project_loads_the_meaning_ahead() {
    let modeles = tempfile::tempdir().unwrap();
    installer(modeles.path());
    let e = env_sens(modeles.path()).await;
    let lus = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let compte = Arc::clone(&lus);
    e.state.set_sens(Arc::new(move |_: &Path| {
        compte.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(Box::new(FauxSens) as Box<dyn Sens>)
    }));
    let _c = e.join("Maître").await;
    for _ in 0..200 {
        if lus.load(std::sync::atomic::Ordering::SeqCst) > 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("le modèle n'a pas été chargé");
}

#[tokio::test]
async fn open_cards_hear_that_methods_are_turned_off() {
    let modeles = tempfile::tempdir().unwrap();
    installer(modeles.path());
    let e = env_sens(modeles.path()).await;
    let mut c = e.join("Maître").await;
    let annonce = |v: &Value| v["type"] == "methodes";
    e.regler_methodes(json!({ "methods": false })).await;
    c.expect("réglages du projet", annonce).await;
    e.put_settings(|s| s["methods"] = json!(false)).await;
    c.expect("réglages de l'application", annonce).await;
    let url = format!("http://{}/api/voix/modeles/sens-essai", e.host);
    let r = http().delete(url).header("x-binome-token", TOKEN);
    assert!(r.send().await.unwrap().status().is_success());
    c.expect("modèle retiré", annonce).await;
}

#[tokio::test]
async fn a_long_index_stays_short_and_says_what_it_leaves_out() {
    let e = env_mcp(two_agents()).await;
    // Trois cents caractères se montrent ; un de plus, et la suite se coupe.
    e.methode("a00", json!({ "description": "é".repeat(300) }))
        .await;
    for i in 1..30 {
        let nom = format!("a{i:02}");
        e.methode(
            &nom,
            json!({ "description": "é".repeat(301), "mots": ["long"] }),
        )
        .await;
    }
    let mut c = e.join("Maître").await;
    let recu = tour(&e, &mut c, "Bonjour").await;
    assert!(recu.contains(&format!("- a00 : {}\n", "é".repeat(300))));
    assert!(recu.contains(&format!("- a01 : {}…\n", "é".repeat(300))));
    // 6 000 caractères : 1 + 18 lignes de 309 ou 310 caractères, et cinq
    // livrées dont les plus courtes tiennent encore.
    let montrees = recu.matches("\n- a").count();
    let reste = recu.split("(Et ").nth(1).unwrap();
    let tues: usize = reste.split(' ').next().unwrap().parse().unwrap();
    assert!(reste.contains(" de plus : chercher_methode.)"), "{recu}");
    let debut = recu.find("\n- a00").unwrap();
    let liste = &recu[debut..recu.find("\n(Et ").unwrap()];
    let long = liste.chars().count();
    assert!((5700..=6000).contains(&long), "{long}");
    assert_eq!(liste.matches("\n- ").count() + tues, 35, "{montrees}");
    // Sans question, l'outil les donne toutes ; avec, les plus proches.
    let toutes = e.ok("a1", "chercher_methode", json!({})).await;
    assert_eq!(toutes.matches("\n- ").count(), 35);
    let proches = json!({ "question": "long" });
    let proches = e.ok("a1", "chercher_methode", proches).await;
    assert_eq!(proches.matches("\n- ").count(), 10);
}

#[tokio::test]
async fn a_method_never_carries_a_secret_to_an_agent() {
    const SECRET: &str = "sk-methodes-0123456789";
    let e = env_mcp(two_agents()).await;
    e.memory_vault();
    e.methode(
        "souder",
        json!({ "description": format!("Avec {SECRET}."), "texte": format!("Tape {SECRET}."),
                "outils": ["ajouter_note"] }),
    )
    .await;
    let secret = json!({ "name": "JETON", "value": SECRET });
    assert_eq!(e.secrets(reqwest::Method::PUT, secret).await.0, 200);
    let mut c = e.join("Maître").await;
    let recu = tour(&e, &mut c, "souder").await;
    assert!(recu.contains("- souder : Avec [secret JETON]."), "{recu}");
    for dit in [
        e.ok("a1", "chercher_methode", json!({})).await,
        e.reponse("a2", json!({ "texte": "a" })).await,
        e.ok("a1", "lire_methode", json!({ "nom": "souder" })).await,
    ] {
        assert!(
            dit.contains("[secret JETON]") && !dit.contains(SECRET),
            "{dit}"
        );
    }
    // Et ce qu'un agent en écrit n'en garde pas la valeur.
    let ecrite = json!({ "nom": "coller", "description": "d", "texte": format!("x {SECRET}") });
    e.ok("a1", "ecrire_methode", ecrite).await;
    let v = e.meth_ok("GET", "/projet/coller", None).await;
    assert_eq!(v["texte"], "x [secret JETON]");
}

#[tokio::test]
async fn a_method_of_all_projects_gives_its_files_by_the_tool() {
    let e = env(two_agents()).await;
    e.ecrire_fichier(
        ".agents/skills/souder/SKILL.md",
        "---\nname: souder\ndescription: d\n---\nChauffe.\n",
    );
    e.ecrire_fichier(".agents/skills/souder/plan.md", "Le plan.");
    let v = e.meth_ok("GET", "/projet/souder", None).await;
    let vue = json!({ "empreinte": v["empreinte"] });
    e.meth_ok("POST", "/projet/souder/accepter", Some(vue))
        .await;
    let ici = e.ok("a1", "lire_methode", json!({ "nom": "souder" })).await;
    assert!(ici.contains("Ils sont dans .agents/skills/"), "{ici}");
    let vers = json!({ "vers": "commun" });
    e.meth_ok("POST", "/projet/souder/copier", Some(vers)).await;
    // Celle du projet cache celle de tous, puis lui laisse la place.
    assert_eq!(e.vue("commun", "souder").await["remplacee"], true);
    assert_eq!(e.vue("commun", "souder").await["servie"], Value::Null);
    assert_eq!(e.vue("projet", "souder").await["servie"]["fois"], 1);
    e.meth_ok("DELETE", "/projet/souder", None).await;
    assert_eq!(e.vue("commun", "souder").await["remplacee"], false);
    let la = e.ok("a1", "lire_methode", json!({ "nom": "souder" })).await;
    assert!(
        la.ends_with("Ses fichiers : plan.md. Lis-en un avec lire_methode, fichier."),
        "{la}"
    );
    let f = json!({ "nom": "souder", "fichier": "plan.md" });
    assert_eq!(e.ok("a1", "lire_methode", f).await, "Le plan.");
    // Compté une fois par lecture du texte, pas du fichier.
    let servie = &e.vue("commun", "souder").await["servie"];
    assert_eq!(
        (&servie["fois"], &servie["agent"]),
        (&json!(2), &json!("Assistant"))
    );
}

#[tokio::test]
async fn a_flow_step_only_gets_its_instruction() {
    let e = env_mcp(two_agents()).await;
    let mut c = e.join("Maître").await;
    tour(&e, &mut c, "Bonjour").await;
    let noeud = |nom: &str, sorte: &str, params: Value| json!({ "nom": nom, "sorte": sorte, "params": params });
    let f = json!({ "nom": "F", "noeuds": [
        noeud("Départ", "depart", json!({})),
        noeud("Dit", "agent", json!({ "agent": "Assistant", "consigne": "corrige ce bug" })),
    ], "liens": [{ "de": "Départ", "vers": "Dit" }] });
    e.mener(f, json!({})).await;
    let recus = e.prompts_of("Assistant").concat().concat();
    assert!(recus.contains("corrige ce bug"), "{recus}");
    assert!(!recus.contains("les plus proches"), "{recus}");
    // La même demande, de l'humain, les cite.
    c.say("corrige ce bug").await;
    e.quiet().await;
    let dit = e.prompts_of("Assistant").last().unwrap().concat();
    assert!(dit.contains("corriger-un-bug"), "{dit}");
}

#[tokio::test]
async fn an_index_that_just_fits_is_whole() {
    let e = env_mcp(two_agents()).await;
    // Vingt lignes de 300 caractères : 6 000 tout juste.
    for i in 0..20 {
        let description = "é".repeat(300 - "\n- a00 : ".len());
        e.methode(&format!("a{i:02}"), json!({ "description": description }))
            .await;
    }
    let mut c = e.join("Maître").await;
    let recu = tour(&e, &mut c, "Bonjour").await;
    assert!(
        recu.contains("\n- a19 : é") && recu.contains("(Et 5 de plus"),
        "{recu}"
    );
}
