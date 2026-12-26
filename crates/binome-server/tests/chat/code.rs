//! La carte Code (chantier 7, `docs/code.md`), Git à part : les tours des
//! agents deviennent des versions, l'humain lit, écrit, revient et propose.

use super::fichiers::json_de;
use super::recettes::{etat, sur_le_pc};
use super::securite::app_approval;
use super::*;

impl Env {
    pub(super) async fn code_api(
        &self,
        methode: &str,
        reste: &str,
        corps: Option<Value>,
    ) -> (u16, String) {
        let url = format!(
            "http://{}/api/projects/{}/code/{reste}",
            self.host, self.project
        );
        let mut r = http()
            .request(methode.parse().unwrap(), url)
            .header("x-binome-token", TOKEN);
        if let Some(corps) = corps {
            r = r.json(&corps);
        }
        let r = r.send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    pub(super) async fn code_get(&self, reste: &str) -> Value {
        let (statut, corps) = self.code_api("GET", reste, None).await;
        assert_eq!(statut, 200, "{reste} : {corps}");
        json_de(&corps)
    }

    /// Les versions, la plus récente d'abord : « auteur : titre [fichiers] ».
    pub(super) async fn versions(&self) -> Vec<String> {
        let v = self.code_get("versions").await;
        let mot = |v: &Value| v.as_str().unwrap().to_string();
        v.as_array()
            .unwrap()
            .iter()
            .map(|v| {
                let f: Vec<String> = v["fichiers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|c| {
                        format!(
                            "{} {} +{} -{}",
                            mot(&c["genre"]),
                            mot(&c["chemin"]),
                            c["plus"],
                            c["moins"]
                        )
                    })
                    .collect();
                format!(
                    "{} : {} [{}]",
                    mot(&v["auteur"]["nom"]),
                    mot(&v["titre"]),
                    f.join(", ")
                )
            })
            .collect()
    }

    pub(super) fn lu(&self, chemin: &str) -> Option<String> {
        std::fs::read_to_string(self.travail().join(chemin)).ok()
    }

    /// Attend un message de l'agent dans cet état ; rend ce message.
    pub(super) async fn tour_fini(
        &self,
        c: &mut Client,
        agent: &'static str,
        statut: &'static str,
    ) -> Value {
        c.expect("la fin du tour", is_message(agent, statut)).await["message"].clone()
    }
}

#[tokio::test]
async fn a_turn_becomes_a_version_with_the_files_it_cited() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("src/a.rs", "un\n");
    e.ecrire_fichier("lu.txt", "lu\n");
    let mut c = e.join("Maître").await;
    c.say("code:lit lu.txt\necrit src/a.rs deux\\n\nmuet b b\\n")
        .await;
    let vus = c
        .until("la fin du tour", is_message("Assistant", "done"))
        .await;
    let versions: Vec<&Value> = vus.iter().filter(|v| v["type"] == "code").collect();
    assert_eq!(
        versions,
        [&json!({
            "type": "code", "fichiers": ["b", "src/a.rs"],
            "versions": true, "git": false, "propositions": false
        })],
        "la version est là avant la fin du message"
    );
    let message = &vus.last().unwrap()["message"];
    let cites: Vec<&Value> = message["activities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| &a["files"])
        .collect();
    assert_eq!(cites, [&json!(["lu.txt"]), &json!(["src/a.rs"])]);
    assert_eq!(
        e.versions().await,
        ["Assistant : code:lit lu.txt [cree b +1 -0, modifie src/a.rs +1 -1]"]
    );
    let v = e.code_get("versions?chemin=b&limite=1").await[0].clone();
    assert_eq!(v["message"], message["id"]);
    assert_eq!(
        v["auteur"],
        json!({ "sorte": "agent", "id": "a1", "nom": "Assistant" })
    );
    let paire = e
        .code_get(&format!("versions/{}/fichier?chemin=src/a.rs", v["id"]))
        .await;
    assert_eq!(
        paire,
        json!({ "avant": "un\n", "apres": "deux\n", "garde": true })
    );
    let f = e.code_get("fichier?chemin=src/a.rs").await;
    assert_eq!(f["dernier"]["nom"], "Assistant");
    // Revenir en arrière, sur tout.
    let (statut, corps) = e
        .code_api(
            "POST",
            &format!("versions/{}/annuler", v["id"]),
            Some(json!({ "chemins": null, "nom": "Maître" })),
        )
        .await;
    assert_eq!(statut, 200);
    assert_eq!(
        json_de(&corps),
        json!({ "faits": ["b", "src/a.rs"], "refuses": [] })
    );
    assert_eq!(e.lu("src/a.rs").unwrap(), "un\n");
    assert_eq!(e.lu("b"), None);
}

#[tokio::test]
async fn a_stopped_or_failed_turn_keeps_its_version() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("code:ecrit a a\\n\nattend jamais").await;
    c.expect("il a écrit", |v| v["type"] == "activity").await;
    c.send(json!({ "type": "stop", "agentId": "a1" })).await;
    e.tour_fini(&mut c, "Assistant", "cancelled").await;
    assert_eq!(
        e.versions().await,
        ["Assistant : code:ecrit a a\\n [cree a +1 -0]"]
    );
    c.say("code:ecrit b b\\n\nechoue").await;
    e.tour_fini(&mut c, "Assistant", "error").await;
    assert_eq!(
        e.versions().await[0],
        "Assistant : code:ecrit b b\\n [cree b +1 -0]"
    );
}

#[tokio::test]
async fn two_agents_at_work_each_get_their_files() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.say("code:ecrit a a\\n\nattend stop-a\n@Assistant").await;
    c.expect("le premier a écrit", |v| v["type"] == "activity")
        .await;
    c.say("code:ecrit b b\\n\nmuet partage p\\n\nattend stop-b\n@Critique")
        .await;
    c.expect("le second a écrit", |v| {
        v["type"] == "activity" && v["activity"]["files"] == json!(["b"])
    })
    .await;
    for _ in 0..100 {
        if e.lu("partage").is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    e.ecrire_fichier("stop-a", "");
    e.tour_fini(&mut c, "Assistant", "done").await;
    let v = e.versions().await;
    assert_eq!(
        v,
        [
            "Plusieurs agents : Pendant plusieurs tours [cree partage +1 -0, cree stop-a +0 -0]",
            "Assistant : code:ecrit a a\\n [cree a +1 -0]"
        ]
    );
    e.ecrire_fichier("stop-b", "");
    e.tour_fini(&mut c, "Critique", "done").await;
    assert_eq!(
        e.versions().await[0],
        "Critique : code:ecrit b b\\n [cree b +1 -0, cree stop-b +0 -0]"
    );
}

#[tokio::test]
async fn the_human_saves_and_the_agent_is_told() {
    let e = env_mcp(vec![agent("a1", "Assistant")]).await;
    let mut c = e.join("Maître").await;
    c.say("bonjour").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    let (statut, corps) = e
        .code_api(
            "PUT",
            "fichier",
            Some(json!({ "chemin": "src/a.rs", "texte": "un\n", "base": null, "nom": "Maître" })),
        )
        .await;
    assert_eq!(statut, 200, "{corps}");
    let un = json_de(&corps)["empreinte"].clone();
    assert_eq!(
        e.versions().await,
        ["Maître : Crée a.rs [cree src/a.rs +1 -0]"]
    );
    // Le fichier existe déjà : la carte reçoit de quoi montrer les deux.
    let corps = json!({ "chemin": "src/a.rs", "texte": "x\n", "base": null, "nom": "Maître" });
    let (statut, corps) = e.code_api("PUT", "fichier", Some(corps)).await;
    assert_eq!(statut, 409);
    let conflit = json_de(&corps);
    assert_eq!(conflit["disque"]["texte"], "un\n");
    assert_eq!(conflit["disque"]["empreinte"], un);
    assert_eq!(conflit["disque"]["sorte"], "texte");
    assert_eq!(conflit["fusion"]["conflits"], 1);
    c.say("encore").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    let prompts = e.prompts_of("Assistant");
    assert!(prompts[0][0].contains("carte Code"), "{}", prompts[0][0]);
    assert_eq!(prompts[0].len(), 2, "rien à dire au premier tour");
    assert_eq!(
        prompts[1][0],
        "[Binome] Fichiers changés par l'humain depuis ton dernier tour (relis-les avant d'y toucher) :\n- src/a.rs (créé)"
    );
    let r = e.ok("a1", "fichiers_modifies_par_humain", json!({})).await;
    assert_eq!(r, "- src/a.rs (créé)");
    c.say("fin").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    assert_eq!(e.prompts_of("Assistant")[2].len(), 1);
}

#[tokio::test]
async fn the_routes_list_search_rename_delete_and_show_images() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("src/a.rs", "Bouton\n");
    e.ecrire_fichier("i.svg", "<svg/>");
    let d = e.code_get("dossier").await;
    assert_eq!(d["tronque"], false);
    assert_eq!(
        d["entrees"][0],
        json!({ "nom": "src", "chemin": "src", "dossier": true, "ecriture": true, "taille": 0, "sorte": null })
    );
    assert_eq!(d["entrees"][1]["sorte"], "image");
    let r = e.code_get("chercher?q=bouton").await;
    assert_eq!(
        r["lignes"],
        json!([{ "chemin": "src/a.rs", "ligne": 1, "texte": "Bouton" }])
    );
    for casse in ["true", "1"] {
        let r = e
            .code_get(&format!("chercher?q=bouton&casse={casse}"))
            .await;
        assert_eq!(r["lignes"], json!([]));
    }
    let url = format!(
        "http://{}/api/projects/{}/code/image?chemin=i.svg&token={TOKEN}",
        e.host, e.project
    );
    let r = http().get(url).send().await.unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["content-type"], "image/svg+xml");
    assert_eq!(r.headers()["x-content-type-options"], "nosniff");
    let csp = r.headers()["content-security-policy"].to_str().unwrap();
    assert!(csp.starts_with("sandbox; default-src 'none'"), "{csp}");
    let corps = json!({ "de": "src/a.rs", "vers": "src/b.rs", "nom": "M" });
    assert_eq!(e.code_api("POST", "renommer", Some(corps)).await.0, 204);
    let (statut, _) = e
        .code_api("DELETE", "fichier?chemin=src/b.rs&nom=M", None)
        .await;
    assert_eq!(statut, 204);
    assert_eq!(e.lu("src/b.rs"), None);
    let (statut, corps) = e.code_api("GET", "fichier?chemin=src/b.rs", None).await;
    assert_eq!(
        (statut, corps.as_str()),
        (404, "Fichier introuvable : « src/b.rs ».")
    );
    // Un grand fichier passe ; sans jeton, rien ne passe.
    let grand = "\n".repeat(1024 * 1024);
    let base = json!({ "texte": grand, "empreinte": "autre" });
    let corps = json!({ "chemin": "grand", "texte": grand, "base": base });
    assert_eq!(e.code_api("PUT", "fichier", Some(corps)).await.0, 409);
    let url = format!("http://{}/api/projects/{}/code/dossier", e.host, e.project);
    assert_eq!(http().get(url).send().await.unwrap().status(), 401);
    let url = format!("http://{}/api/projects/rien/code/dossier", e.host);
    let r = http().get(url).header("x-binome-token", TOKEN).send();
    assert_eq!(r.await.unwrap().status(), 404);
}

#[tokio::test]
async fn a_proposal_reaches_its_agent_who_accepts_it() {
    let e = env_mcp(two_agents()).await;
    e.ecrire_fichier("a", "un\n");
    let empreinte = e.code_get("fichier?chemin=a").await["empreinte"].clone();
    let corps = |agent: &str| {
        json!({
            "chemin": "a", "base": { "texte": "un\n", "empreinte": empreinte },
            "texte": "deux\n", "commentaire": "Mieux.", "agent": agent, "nom": "Maître"
        })
    };
    let (statut, texte) = e.code_api("POST", "propositions", Some(corps("a9"))).await;
    assert_eq!(statut, 400, "{texte}");
    let (statut, texte) = e.code_api("POST", "propositions", Some(corps("a2"))).await;
    assert_eq!(statut, 200, "{texte}");
    let p = json_de(&texte);
    let id = p["id"].as_i64().unwrap();
    assert_eq!(p["etat"], "attente");
    assert!(p.get("texte").is_none());
    let h = e
        .wait_history("l'agent l'a reçue", |h| texts(h, "Critique").len() == 1)
        .await;
    assert_eq!(texts(&h, "Assistant"), Vec::<String>::new());
    let dit = &texts(&h, "Maître")[0];
    assert!(dit.starts_with("@Critique Je te propose un changement dans `a`"));
    assert!(dit.contains("-un\n+deux"), "{dit}");
    let refus = e
        .fails(
            "a1",
            "repondre_proposition",
            json!({ "id": id, "decision": "appliquer" }),
        )
        .await;
    assert!(refus.contains("autre agent"), "{refus}");
    e.ok(
        "a2",
        "repondre_proposition",
        json!({ "id": id, "decision": "appliquer", "message": "Bien vu." }),
    )
    .await;
    assert_eq!(e.lu("a").unwrap(), "deux\n");
    let liste = e.code_get("propositions").await;
    assert_eq!(liste[0]["etat"], "appliquee");
    assert_eq!(liste[0]["reponse"], "Bien vu.");
    let (statut, _) = e
        .code_api("DELETE", &format!("propositions/{id}"), None)
        .await;
    assert_eq!(statut, 204);
    assert_eq!(e.code_get("propositions").await, json!([]));
}

#[tokio::test]
async fn undoing_from_the_preview_puts_the_files_back() {
    let e = sur_le_pc().await;
    e.application("1");
    e.ecrire_fichier("autre", "un\n");
    e.ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
        .await;
    e.attendre_execution("prête", etat("prete")).await;
    let mut c = e.join("Maître").await;
    c.say("code:ecrit version.txt 2\\n\necrit autre deux\\n")
        .await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    e.ecrire_fichier("autre", "trois\n");
    let annuler =
        json!({ "type": "avis", "recette": "montrer", "choix": "annuler", "texte": "Trop vif." });
    c.send(annuler.clone()).await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    assert_eq!(e.lu("version.txt").unwrap(), "1");
    assert_eq!(e.lu("autre").unwrap(), "trois\n");
    let h = e.history().await;
    assert_eq!(
        texts(&h, "Maître").last().unwrap(),
        "@Assistant Mon avis sur l'aperçu : ton dernier changement est annulé. Binome a remis comme avant : version.txt. Laissé tel quel, à remettre toi-même : autre (il a changé depuis, au même endroit). Relis ces fichiers avant d'y toucher, et ne refais pas ce changement.\n\nTrop vif."
    );
    // Son dernier tour n'a rien changé : c'est à lui d'annuler.
    c.send(annuler).await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    let h = e.history().await;
    let dit = texts(&h, "Maître").pop().unwrap();
    assert!(dit.contains("annule ton dernier changement"), "{dit}");
    // Un avis favorable laisse tout en place.
    c.say("code:ecrit version.txt 3").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    c.send(json!({ "type": "avis", "recette": "montrer", "choix": "bon", "texte": "" }))
        .await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    assert_eq!(e.lu("version.txt").unwrap(), "3");
}

#[tokio::test]
async fn a_code_card_follows_the_disk() {
    let e = env(two_agents()).await;
    app_approval(&e, "delete", "auto");
    e.ecrire_fichier("src/a", "un\n");
    let r = e.ok("a1", "creer_carte", json!({ "modele": "code" })).await;
    let id = r.split_whitespace().nth(1).unwrap().to_string();
    let mut c = e.join("Maître").await;
    let mut n = 0;
    // La surveillance démarre en arrière-plan.
    let vu = loop {
        n += 1;
        e.ecrire_fichier("src/a", format!("{n}\n"));
        let attente = c.until("le fichier change", |v| v["type"] == "code");
        if let Ok(vus) = tokio::time::timeout(Duration::from_secs(1), attente).await {
            break vus.last().unwrap().clone();
        }
        assert!(n < 5, "rien n'est annoncé");
    };
    assert_eq!(
        vu,
        json!({ "type": "code", "fichiers": ["src/a"], "versions": false, "git": false, "propositions": false })
    );
    // Sans carte, plus rien ne se surveille.
    e.ok("a1", "supprimer_element", json!({ "id": id })).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let mut c = e.join("Autre").await;
    e.ecrire_fichier("src/a", "fin\n");
    let attente = c.until("rien", |v| v["type"] == "code");
    let rien = tokio::time::timeout(Duration::from_millis(1500), attente).await;
    assert!(rien.is_err(), "{rien:?}");
}

#[tokio::test]
async fn in_a_container_the_paths_are_those_of_the_project() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let p = e.bin.path().join("opencode");
    let script = std::fs::read_to_string(&p).unwrap();
    let script = script.replacen("\nexec ", "\nexport BINOME_FAUX_RACINE=/projet\nexec ", 1);
    std::fs::write(&p, script).unwrap();
    let mut c = e.join("Maître").await;
    c.say("code:ecrit src/a a\\n").await;
    let m = e.tour_fini(&mut c, "Assistant", "done").await;
    assert_eq!(m["activities"][0]["files"], json!(["src/a"]));
    assert_eq!(
        e.versions().await,
        ["Assistant : code:ecrit src/a a\\n [cree src/a +1 -0]"]
    );
    // Un lien posé par l'agent ne mène nulle part.
    std::os::unix::fs::symlink("/etc", e.travail().join("etc")).unwrap();
    let (statut, _) = e.code_api("GET", "fichier?chemin=etc/hostname", None).await;
    assert_eq!(statut, 403);
}

#[tokio::test]
async fn an_archived_project_is_read_only() {
    let e = env_mcp(two_agents()).await;
    e.ecrire_fichier("a", "un\n");
    let r = http()
        .put(format!(
            "http://{}/api/projects/{}/settings",
            e.host, e.project
        ))
        .header("x-binome-token", TOKEN)
        .json(&json!({ "agents": two_agents(), "archived": true }))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success());
    let corps = json!({ "chemin": "b", "texte": "b", "base": null });
    let (statut, texte) = e.code_api("PUT", "fichier", Some(corps)).await;
    assert_eq!(statut, 403);
    assert!(texte.starts_with("Ce projet est archivé"), "{texte}");
    let f = e.code_get("fichier?chemin=a").await;
    assert_eq!(
        (&f["texte"], &f["ecriture"]),
        (&json!("un\n"), &json!(false))
    );
    let refus = e
        .fails(
            "a1",
            "repondre_proposition",
            json!({ "id": 1, "decision": "refuser" }),
        )
        .await;
    assert!(refus.contains("archivé"), "{refus}");
}

#[tokio::test]
async fn the_room_for_versions_is_a_setting() {
    let e = env(two_agents()).await;
    let regler = async |n: Value| {
        let url = format!("http://{}/api/projects/{}/settings", e.host, e.project);
        let corps = json!({ "agents": two_agents(), "codeHistory": n });
        let r = http().put(url).header("x-binome-token", TOKEN).json(&corps);
        r.send().await.unwrap().status().as_u16()
    };
    assert_eq!(regler(json!(100_001)).await, 400);
    assert_eq!(regler(json!(0)).await, 200);
    let mut c = e.join("Maître").await;
    c.say("code:ecrit a a\\n").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    assert_eq!(e.versions().await, Vec::<String>::new());
    assert_eq!(regler(json!(10)).await, 200);
    c.say("code:ecrit a b\\n").await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    assert_eq!(e.versions().await.len(), 1);
}

#[tokio::test]
async fn a_passage_of_code_is_attached_by_its_address() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    c.send(json!({
        "type": "say", "channel": "fil", "text": "Explique",
        "context": [{ "kind": "code", "id": "src/a.rs:L1-2", "title": "src/a.rs:L1-2", "text": "fn a()" }]
    }))
    .await;
    e.tour_fini(&mut c, "Assistant", "done").await;
    let prompt = e.prompts_of("Assistant")[0].last().unwrap().clone();
    assert!(
        prompt.ends_with("Contexte joint :\n- code « src/a.rs:L1-2 » :\nfn a()"),
        "{prompt}"
    );
}
