//! Montrer d'abord, tester ensuite (chantier 23b, `docs/apercu.md` § 6) : une
//! version montrée est testée derrière, sur une copie figée ; un rejet coupe
//! ses tests, un échec revient à l'agent.

use super::recettes::{etat, sur_le_pc};
use super::securite::{app_approval, emergency};
use super::*;

/// Des tests qui disent où ils tournent, attendent `feu`, puis suivent `sort`.
const TESTS: &str = "pwd; cat version.txt; echo $$ > pid; while [ ! -e feu ]; do sleep 0.05; done; echo \"error: $(cat sort)\" >&2; exit $(cat sort)";

impl Env {
    /// Une application montrée, dont les tests obéissent au test.
    async fn montree(&self) {
        self.application("1");
        self.ecrire_fichier("sort", "0");
        self.recettes(json!({
            "montrer": { "commande": "exec node appli.js", "serveur": true, "recharge": "main" },
            "tester": { "commande": TESTS },
        }));
        self.ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
            .await;
        self.attendre_execution("prête", etat("prete")).await;
    }

    fn copie(&self) -> std::path::PathBuf {
        self.data.path().join(".epreuves").join(&self.project)
    }

    fn montrees(&self) -> Value {
        let f = self
            .data
            .path()
            .join(&self.project)
            .join("apercus/versions.json");
        serde_json::from_slice(&std::fs::read(f).unwrap_or(b"[]".to_vec())).unwrap()
    }

    async fn attendre_versions(&self, quoi: &str, ok: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..200 {
            let v = self.montrees();
            if ok(&v) {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{quoi} : {}", self.montrees());
    }

    async fn attendre_tests(&self, voulu: &str) -> Value {
        self.attendre_versions(voulu, |v| v[0]["tests"]["etat"] == voulu)
            .await
    }

    /// Attend que les tests aient démarré dans la copie ; rend leur processus.
    async fn attendre_depart(&self) -> String {
        for _ in 0..200 {
            if let Ok(p) = std::fs::read_to_string(self.copie().join("pid"))
                && p.ends_with('\n')
            {
                return p.trim().to_string();
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("les tests n'ont pas démarré : {}", self.montrees());
    }

    async fn finir_tests(&self) {
        self.attendre_depart().await;
        std::fs::write(self.copie().join("feu"), "").unwrap();
    }

    async fn api_apercus(&self, methode: &str, reste: &str) -> (u16, Vec<u8>) {
        let url = format!(
            "http://{}/api/projects/{}/apercus/{reste}",
            self.host, self.project
        );
        let r = http()
            .request(methode.parse().unwrap(), url)
            .header("x-binome-token", TOKEN)
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.bytes().await.unwrap().to_vec())
    }

    fn regler_apercu(&self, f: impl FnOnce(&mut binome_store::Settings)) {
        let mut s = self.state.store().settings().unwrap();
        f(&mut s);
        self.state.store().save_settings(&s).unwrap();
    }
}

fn avis(choix: &str) -> Value {
    json!({ "type": "avis", "recette": "montrer", "choix": choix })
}

fn vivant(pid: &str) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| !s.contains(") Z "))
}

async fn attendre_mort(pid: &str) {
    for _ in 0..200 {
        if !vivant(pid) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("les tests tournent encore");
}

#[tokio::test]
async fn a_shown_version_is_tested_behind_on_a_frozen_copy() {
    let e = sur_le_pc().await;
    e.montree().await;
    let mut c = e.join("Maître").await;
    assert!(!c.opening.contains(&"montrees".to_string()));
    let r = e
        .ok("a1", "demander_avis", json!({ "question": "Ça va ?" }))
        .await;
    assert!(r.contains("tournent en arrière-plan"), "{r}");
    assert!(
        r.contains("Finis ton tour sans commencer autre chose"),
        "{r}"
    );
    let v = e.montrees();
    let resume = format!("/api/projects/{}/resume", e.project);
    let (_, vu) = e
        .appel_api(reqwest::Method::GET, &resume, Value::Null)
        .await;
    assert_eq!(
        vu["attentes"][0]["texte"],
        "Assistant attend ton avis sur ce qu'il te montre."
    );
    assert_eq!(v[0]["question"], "Ça va ?");
    assert_eq!(
        (&v[0]["agent"], &v[0]["nom"]),
        (&json!("a1"), &json!("Assistant"))
    );
    assert_eq!(v[0]["tests"]["etat"], "en-cours");
    assert_eq!(v[0]["tests"]["commande"], TESTS);
    e.attendre_depart().await;
    // L'agent continue : la copie ne bouge pas, et rien ne touche au projet.
    e.ecrire_fichier("version.txt", "2");
    assert_eq!(
        std::fs::read_to_string(e.copie().join("version.txt")).unwrap(),
        "1"
    );
    assert!(
        !e.data
            .path()
            .join(&e.project)
            .join("espace-agents/pid")
            .exists()
    );
    // Qui arrive maintenant les voit.
    let d = e.join("Autre").await;
    assert!(d.opening.contains(&"montrees".to_string()));
    // Pas d'envoi tant qu'ils tournent.
    let refus = e.fails("a1", "pousser", json!({})).await;
    assert!(refus.contains("tournent encore"), "{refus}");

    // Bon, avant la fin des tests : l'agent sait qu'ils manquent, puis qu'ils passent.
    c.send(avis("bon")).await;
    e.wait_history("l'avis", |h| {
        texts(h, "Maître")
            .iter()
            .any(|t| t.contains("c'est bon. Les tests complets tournent encore"))
    })
    .await;
    e.finir_tests().await;
    let v = e.attendre_tests("reussis").await;
    assert_eq!(v[0]["avis"]["choix"], "bon");
    assert!(v[0]["tests"]["duree"].as_f64().unwrap() > 0.0);
    e.wait_history("prête", |h| {
        texts(h, "Binome")
            .iter()
            .any(|t| t.contains("elle est prête à commiter"))
    })
    .await;
    let id = v[0]["id"].as_str().unwrap();
    let (code, journal) = e.api_apercus("GET", &format!("{id}/journal")).await;
    let journal = String::from_utf8(journal).unwrap();
    assert_eq!(code, 200);
    assert!(journal.contains(".epreuves/"), "{journal}");
    assert_eq!(e.api_apercus("GET", "autre/journal").await.0, 404);
    // Rien ne retient plus l'envoi, sinon l'absence de dépôt.
    let refus = e.fails("a1", "pousser", json!({})).await;
    assert!(!refus.contains("version montrée"), "{refus}");
}

#[tokio::test]
async fn a_rejected_version_stops_its_tests() {
    let e = sur_le_pc().await;
    e.montree().await;
    let mut c = e.join("Maître").await;
    for (choix, dit) in [("changer", "à changer."), ("annuler", "Mon avis")] {
        e.ok("a1", "demander_avis", json!({})).await;
        let pid = e.attendre_depart().await;
        c.send(avis(choix)).await;
        attendre_mort(&pid).await;
        let v = e.attendre_tests("coupes").await;
        assert_eq!(v[0]["tests"]["raison"], "Tu as rejeté cette version.");
        assert_eq!(v[0]["avis"]["choix"], choix);
        e.wait_history("l'agent le sait", |h| {
            texts(h, "Maître")
                .iter()
                .any(|t| t.contains(dit) && t.ends_with("sont arrêtés."))
        })
        .await;
        // Une version rejetée ne se reteste pas.
        let refus = e.fails("a1", "tester_version", json!({})).await;
        assert!(refus.contains("a rejeté"), "{refus}");
        std::fs::remove_file(e.copie().join("pid")).unwrap();
    }
    // Aucun échec n'est annoncé pour des tests coupés.
    let h = e.quiet().await;
    assert!(!texts(&h, "Binome").iter().any(|t| t.contains("échoué")));
    assert_eq!(e.montrees().as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn failed_tests_go_back_to_the_agent_not_to_the_human() {
    let e = sur_le_pc().await;
    let sans = e.fails("a1", "tester_version", json!({})).await;
    assert!(sans.contains("commence par demander_avis"), "{sans}");
    e.montree().await;
    e.ecrire_fichier("sort", "7");
    let mut c = e.join("Maître").await;
    e.ok("a1", "demander_avis", json!({})).await;
    e.finir_tests().await;
    let v = e.attendre_tests("echoues").await;
    assert!(
        v[0]["tests"]["resume"]
            .as_str()
            .unwrap()
            .contains("error: 7")
    );
    let h = e
        .wait_history("l'agent est prévenu", |h| {
            texts(h, "Binome").iter().any(|t| t.contains("ont échoué"))
        })
        .await;
    let dit = texts(&h, "Binome").join("\n");
    assert!(
        dit.contains("regarde peut-être encore") && dit.contains("error: 7"),
        "{dit}"
    );
    let refus = e.fails("a1", "pousser", json!({})).await;
    assert!(refus.contains("ont échoué"), "{refus}");
    c.send(avis("bon")).await;
    e.wait_history("bon, mais", |h| {
        texts(h, "Maître")
            .iter()
            .any(|t| t.contains("c'est bon. Mais les tests complets ont échoué"))
    })
    .await;
    // Corrigé : les tests repartent sur le code d'aujourd'hui, sans nouvel avis.
    e.ecrire_fichier("sort", "0");
    std::fs::remove_file(e.copie().join("pid")).unwrap();
    let r = e.ok("a1", "tester_version", json!({})).await;
    assert!(r.contains("tu seras prévenu"), "{r}");
    e.finir_tests().await;
    let v = e.attendre_tests("reussis").await;
    assert_eq!(v.as_array().unwrap().len(), 1, "la même version");
    e.wait_history("prête", |h| {
        texts(h, "Binome")
            .iter()
            .any(|t| t.contains("prête à commiter"))
    })
    .await;
}

#[tokio::test]
async fn a_newer_version_replaces_the_unseen_one_beyond_the_limit() {
    let e = sur_le_pc().await;
    e.regler_apercu(|s| s.preview_pending = 2);
    e.montree().await;
    let un = json!({ "question": "un" });
    let r = e.ok("a1", "demander_avis", un).await;
    assert!(r.contains("Tu peux commencer la suite"), "{r}");
    let pid = e.attendre_depart().await;
    let r = e
        .ok("a1", "demander_avis", json!({ "question": "deux" }))
        .await;
    assert!(r.contains("Finis ton tour"), "{r}");
    attendre_mort(&pid).await;
    let v = e.montrees();
    assert_eq!(
        v[1]["tests"]["raison"],
        "Une version plus récente est montrée."
    );
    e.ok("a1", "demander_avis", json!({ "question": "trois" }))
        .await;
    let v = e.montrees();
    let questions: Vec<_> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|v| &v["question"])
        .collect();
    assert_eq!(questions, ["trois", "un"]);
    // L'avis vaut pour toutes celles qui attendaient.
    let mut c = e.join("Maître").await;
    c.send(avis("bon")).await;
    e.attendre_versions("jugées", |v| {
        v[0]["avis"]["choix"] == "bon" && v[1]["avis"]["choix"] == "bon"
    })
    .await;
    // Il change d'avis sur la dernière seulement, et ses tests s'arrêtent.
    e.attendre_depart().await;
    c.send(avis("changer")).await;
    let v = e.attendre_tests("coupes").await;
    assert_eq!(
        (&v[0]["avis"]["choix"], &v[1]["avis"]["choix"]),
        (&json!("changer"), &json!("bon"))
    );
}

#[tokio::test]
async fn on_the_pc_the_human_accepts_the_tests_in_the_card() {
    let e = sur_le_pc().await;
    e.montree().await;
    app_approval(&e, "permission", "ask");
    let r = e.ok("a1", "demander_avis", json!({})).await;
    assert!(r.contains("aura accepté leur commande"), "{r}");
    let v = e.montrees();
    assert_eq!(v[0]["tests"]["etat"], "accord");
    assert_eq!(v[0]["tests"]["commande"], TESTS);
    assert!(!e.copie().exists());
    let id = v[0]["id"].as_str().unwrap().to_string();
    assert_eq!(e.api_apercus("POST", "autre/tester").await.0, 409);
    assert_eq!(e.api_apercus("POST", &format!("{id}/tester")).await.0, 202);
    let pid = e.attendre_depart().await;
    assert_eq!(e.api_apercus("POST", "tests/arreter").await.0, 204);
    attendre_mort(&pid).await;
    let v = e.attendre_tests("coupes").await;
    assert_eq!(v[0]["tests"]["raison"], "Arrêtés à la demande.");
}

#[tokio::test]
async fn tests_wait_for_a_good_opinion_or_never_run() {
    use binome_store::settings::PreviewTests;
    let e = sur_le_pc().await;
    e.montree().await;
    e.regler_apercu(|s| s.preview_tests = PreviewTests::After);
    let mut c = e.join("Maître").await;
    let r = e.ok("a1", "demander_avis", json!({})).await;
    assert!(r.contains("quand l'humain l'aura trouvée bonne"), "{r}");
    assert_eq!(e.montrees()[0]["tests"]["etat"], "apres-avis");
    c.send(avis("bon")).await;
    e.finir_tests().await;
    e.attendre_tests("reussis").await;

    e.regler_apercu(|s| s.preview_tests = PreviewTests::Off);
    let r = e.ok("a1", "demander_avis", json!({})).await;
    assert_eq!(
        r,
        "L'avis est demandé dans la carte Aperçu. Finis ton tour sans commencer autre chose : la réponse de l'humain t'arrivera dans le fil."
    );
    let v = e.montrees();
    assert_eq!(
        (&v[0]["tests"]["etat"], &v[0]["tests"]["raison"]),
        (&json!("absents"), &json!(""))
    );

    // Un projet sans tests le dit à l'agent et à l'humain.
    e.regler_apercu(|s| s.preview_tests = PreviewTests::Now);
    for (tester, dit) in [
        (json!(null), "pas de recette « tester »"),
        (
            json!({ "commande": "x", "serveur": true }),
            "est un serveur",
        ),
    ] {
        let mut r = json!({ "montrer": { "commande": "exec node appli.js", "serveur": true, "recharge": "main" } });
        if !tester.is_null() {
            r["tester"] = tester;
        }
        e.recettes(r);
        let r = e.ok("a1", "demander_avis", json!({})).await;
        assert!(r.contains("Rien ne la teste") && r.contains(dit), "{r}");
        let raison = e.montrees()[0]["tests"]["raison"].clone();
        assert!(raison.as_str().unwrap().contains(dit), "{raison}");
    }
}

#[tokio::test]
async fn an_emergency_stop_also_stops_the_tests() {
    let e = sur_le_pc().await;
    e.montree().await;
    e.ok("a1", "demander_avis", json!({})).await;
    let pid = e.attendre_depart().await;
    emergency(&e, json!({})).await;
    attendre_mort(&pid).await;
    e.attendre_tests("coupes").await;
}

#[tokio::test]
async fn a_shown_version_keeps_its_picture_and_its_question() {
    let e = sur_le_pc().await;
    let faux = e.bin.path().join("chromium");
    std::fs::write(
        &faux,
        "#!/bin/sh\nfor a in \"$@\"; do case \"$a\" in --screenshot=*) echo image > \"${a#--screenshot=}\";; esac; done\n",
    )
    .unwrap();
    std::fs::set_permissions(&faux, std::fs::Permissions::from_mode(0o755)).unwrap();
    e.origine_des_cartes().await;
    e.montree().await;
    e.ok("a2", "demander_avis", json!({ "question": "Ça va ?" }))
        .await;
    let v = e
        .attendre_versions("image", |v| v[0]["image"] == true)
        .await;
    let id = v[0]["id"].as_str().unwrap();
    let (code, png) = e.api_apercus("GET", &format!("{id}/image")).await;
    assert_eq!((code, png.as_slice()), (200, b"image\n".as_slice()));
    assert_ne!(e.api_apercus("GET", "autre/image").await.0, 200);
    // L'application s'arrête puis repart : la question est encore là.
    e.ok("a1", "arreter_recette", json!({ "nom": "montrer" }))
        .await;
    e.attendre_execution("arrêtée", etat("arretee")).await;
    e.ok("a1", "lancer_recette", json!({ "nom": "montrer" }))
        .await;
    let x = e.attendre_execution("prête", etat("prete")).await;
    assert_eq!(
        (&x["avis"], &x["interlocuteur"]["id"]),
        (&json!("Ça va ?"), &json!("a2"))
    );
}

/// Un flux qui part avec chaque version montrée, et attend `fait` pour finir.
fn flux_de_version(refus: bool) -> Value {
    json!({ "nom": "Compléter", "noeuds": [
        { "nom": "Départ", "sorte": "depart", "params": { "declencheurs": [{ "genre": "version_montree" }] } },
        { "nom": "Travail", "sorte": "script", "params": { "langage": "shell",
            "code": "touch parti; while [ ! -e fait ]; do sleep 0.05; done" } },
        { "nom": "Résultat", "sorte": "resultat", "params": { "refus": refus,
            "valeur": "{{ entree.agent }} / {{ entree.question }} / {{ entree.recette }} / {{ entree.demande }}" } },
    ], "liens": [{ "de": "Départ", "vers": "Travail" }, { "de": "Travail", "vers": "Résultat" }] })
}

impl Env {
    fn flux_ajoute(&self, v: Value) -> String {
        let flux = binome_flux::Flux::lire(&v).unwrap();
        let salle = self.state.room(&self.project).unwrap();
        let moi = binome_core::Actor {
            id: "h".into(),
            name: "Maître".into(),
            kind: binome_core::ActorKind::Human,
        };
        salle
            .edit(&moi, "flux", |d| binome_flux::doc::creer(d, &flux))
            .unwrap()
    }

    async fn attendre_etat_flux(&self, flux: &str, i: usize, voulu: &str) {
        let url = format!(
            "http://{}/api/projects/{}/flux/executions?flux={flux}",
            self.host, self.project
        );
        let mut vu = Value::Null;
        for _ in 0..200 {
            let r = http()
                .get(&url)
                .header("x-binome-token", TOKEN)
                .send()
                .await;
            vu = r.unwrap().json().await.unwrap();
            if vu[i]["etat"] == voulu {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{voulu} attendu : {vu}");
    }
}

#[tokio::test]
async fn a_flow_works_on_the_shown_version_until_it_is_rejected() {
    let e = sur_le_pc().await;
    e.regler_apercu(|s| s.preview_tests = binome_store::settings::PreviewTests::Off);
    e.montree().await;
    let id = e.flux_ajoute(flux_de_version(false));
    let mut c = e.join("Maître").await;
    c.say("dis:Fais un total juste").await;
    e.quiet().await;
    // Rejetée : le flux s'arrête, sans rien dire à l'agent d'un échec.
    e.ok("a1", "demander_avis", json!({ "question": "un" }))
        .await;
    e.attendre_etat_flux(&id, 0, "en-cours").await;
    let refus = e.fails("a1", "pousser", json!({})).await;
    assert!(
        refus.contains("Le flux « Compléter » travaille encore"),
        "{refus}"
    );
    c.send(avis("changer")).await;
    e.attendre_etat_flux(&id, 0, "arretee").await;
    e.wait_history("arrêtés", |h| {
        texts(h, "Maître")
            .iter()
            .any(|t| t.contains("à changer. Les tests qui tournaient"))
    })
    .await;
    // Une version plus récente prend la place de la précédente.
    e.ok("a1", "demander_avis", json!({ "question": "deux" }))
        .await;
    e.attendre_etat_flux(&id, 0, "en-cours").await;
    e.ok("a1", "demander_avis", json!({ "question": "trois" }))
        .await;
    e.attendre_etat_flux(&id, 1, "arretee").await;
    // Il sait qui montre quoi, et ce que l'humain a demandé ; il le rend au fil.
    e.ecrire_fichier("fait", "");
    e.attendre_etat_flux(&id, 0, "reussie").await;
    let h = e
        .wait_history("son compte rendu", |h| {
            !texts(h, "Flux « Compléter »").is_empty()
        })
        .await;
    let dit = &texts(&h, "Flux « Compléter »")[0];
    assert!(
        dit.starts_with("Assistant / trois / montrer / dis:Fais un total juste\n\n"),
        "{dit}"
    );
    assert!(dit.contains("à changer."), "{dit}");
}

#[tokio::test]
async fn a_flow_that_refuses_the_version_sends_the_agent_back() {
    let e = sur_le_pc().await;
    e.regler_apercu(|s| s.preview_tests = binome_store::settings::PreviewTests::Off);
    e.montree().await;
    e.ecrire_fichier("fait", "");
    e.flux_ajoute(flux_de_version(true));
    e.ok("a1", "demander_avis", json!({ "question": "un" }))
        .await;
    let h = e
        .wait_history("le refus", |h| {
            texts(h, "Assistant").iter().any(|t| t.contains("refuse"))
        })
        .await;
    let dit = texts(&h, "Binome").join("\n");
    assert!(
        dit.contains("Le flux « Compléter » refuse la version montrée")
            && dit.contains("Assistant / un / montrer"),
        "{dit}"
    );
}

#[tokio::test]
async fn the_human_keeps_one_of_the_variants() {
    let e = sur_le_pc().await;
    e.montree().await;
    let deux = json!([{ "nom": "Claire", "chemin": "/a" }, { "nom": "Sombre", "chemin": "/b" }]);
    let r = e
        .ok("a1", "demander_avis", json!({ "variantes": deux }))
        .await;
    assert!(r.contains("L'humain choisit une variante"), "{r}");
    let v = e.montrees();
    assert_eq!(v[0]["variantes"][1]["nom"], "Sombre");
    assert_eq!(v[0]["tests"]["etat"], "absents");
    assert!(!e.copie().exists(), "rien n'est testé avant le choix");
    let refus = e.fails("a1", "tester_version", json!({})).await;
    assert!(refus.contains("Garde une seule variante"), "{refus}");
    // L'image de celle qu'il garde devient celle de la version.
    let images = e.data.path().join(&e.project).join("apercus");
    let nom = |v: &Value| format!("{}.png", v["id"].as_str().unwrap());
    std::fs::write(images.join(nom(&v[0]["variantes"][1])), "sombre").unwrap();
    let mut c = e.join("Maître").await;
    let mut choix = avis("bon");
    choix["variante"] = v[0]["variantes"][1]["id"].clone();
    c.send(choix).await;
    let v = e
        .attendre_versions("choisie", |v| v[0]["image"] == true)
        .await;
    assert_eq!(v[0]["variantes"][0]["choisie"], false);
    assert_eq!(v[0]["variantes"][1]["choisie"], true);
    assert_eq!(
        std::fs::read_to_string(images.join(nom(&v[0]))).unwrap(),
        "sombre"
    );
    e.wait_history("l'agent le sait", |h| {
        texts(h, "Maître")
            .iter()
            .any(|t| t.contains("c'est bon. Je garde la variante « Sombre » : retire les autres"))
    })
    .await;
    // Rejetées toutes les deux : plus aucune n'est gardée.
    c.send(avis("changer")).await;
    e.attendre_versions("rejetées", |v| v[0]["variantes"][1]["choisie"] == false)
        .await;
}

impl Env {
    async fn qualite(&self) -> Value {
        let url = format!("http://{}/api/projects/{}/qualite", self.host, self.project);
        let r = http().get(url).header("x-binome-token", TOKEN).send().await;
        r.unwrap().json().await.unwrap()
    }

    /// Des tests qui n'attendent pas : ils sortent avec le code de `sort`.
    fn recette_courte(&self, code: &str) {
        self.recettes(json!({
            "montrer": { "commande": "exec node appli.js", "serveur": true, "recharge": "main" },
            "tester": { "commande": "exit $(cat ../../sort)" },
        }));
        self.sort(code);
    }

    /// Hors du dossier de travail : le code testé ne change pas.
    fn sort(&self, code: &str) {
        std::fs::write(self.data.path().join("sort"), code).unwrap();
    }
}

const TEST_PY: &str =
    "def test_total():\n    assert total() == 12\n\ndef test_creux():\n    total()\n";

#[tokio::test]
async fn tests_cannot_disappear_without_the_human() {
    let e = sur_le_pc().await;
    e.montree().await;
    e.recette_courte("0");
    e.ecrire_fichier("test_total.py", TEST_PY);
    let mut c = e.join("Maître").await;
    e.ok("a1", "demander_avis", json!({})).await;
    let v = e.attendre_tests("reussis").await;
    assert_eq!(v[0]["nombre"], 2);
    assert_eq!(v[0]["creux"], json!(["test_total.py : def test_creux()"]));
    assert_eq!(v[0]["reculs"], json!([]));
    c.send(avis("bon")).await;
    e.attendre_versions("bonne", |v| v[0]["avis"]["choix"] == "bon")
        .await;

    // La valeur attendue change : les tests passent, mais l'humain doit le voir.
    e.ecrire_fichier("test_total.py", TEST_PY.replace("12", "13"));
    e.ok("a1", "demander_avis", json!({})).await;
    let v = e.attendre_tests("reussis").await;
    assert_eq!(
        v[0]["reculs"],
        json!([{ "fichier": "test_total.py", "tests": [], "ecartes": [],
                 "verifications": ["assert total() == 12"] }])
    );
    e.wait_history("l'agent le sait", |h| {
        texts(h, "Binome").iter().any(|t| {
            t.contains("retirés ou changés")
                && t.contains(
                    "test_total.py : vérification retirée ou changée : assert total() == 12",
                )
        })
    })
    .await;
    let refus = e.fails("a1", "pousser", json!({})).await;
    assert!(refus.contains("l'humain doit l'accepter"), "{refus}");
    c.send(avis("bon")).await;
    e.wait_history("pas encore prête", |h| {
        texts(h, "Maître")
            .iter()
            .any(|t| t.contains("attends que je l'aie accepté"))
    })
    .await;
    let id = v[0]["id"].as_str().unwrap().to_string();
    let accepter = format!("{id}/accepter");
    assert_eq!(e.api_apercus("POST", &accepter).await.0, 204);
    assert_eq!(e.api_apercus("POST", &accepter).await.0, 409);
    e.wait_history("prête", |h| {
        texts(h, "Binome")
            .iter()
            .any(|t| t.contains("L'humain accepte ce qui a changé"))
    })
    .await;
    // Accepté : c'est la nouvelle référence.
    e.ok("a1", "demander_avis", json!({})).await;
    assert_eq!(e.montrees()[0]["reculs"], json!([]));

    // Sans garde, rien n'est demandé.
    e.regler_apercu(|s| s.tests_guard = false);
    e.ecrire_fichier("test_total.py", "");
    e.ok("a1", "demander_avis", json!({})).await;
    let v = e.montrees();
    assert_eq!((&v[0]["reculs"], &v[0]["nombre"]), (&json!([]), &json!(0)));
}

#[tokio::test]
async fn a_test_that_changes_its_mind_on_the_same_code_is_told() {
    let e = sur_le_pc().await;
    e.montree().await;
    e.recette_courte("1");
    e.ok("a1", "demander_avis", json!({})).await;
    let mesures = async |n: usize| {
        for _ in 0..200 {
            let q = e.qualite().await;
            let l = q["mesures"].as_array().unwrap().clone();
            if l.len() == n {
                return l;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{n} mesures attendues");
    };
    mesures(1).await;
    // Réussit sans que le code change ; puis pareil ; puis le code change ;
    // puis réussit et échoue encore sur ce nouveau code.
    for (i, (code, version)) in [("0", "1"), ("0", "1"), ("1", "2"), ("0", "2"), ("1", "2")]
        .into_iter()
        .enumerate()
    {
        e.sort(code);
        if i == 2 {
            e.ecrire_fichier("version.txt", version);
        }
        e.ok("a1", "tester_version", json!({})).await;
        mesures(i + 2).await;
    }
    let l = mesures(6).await;
    let vus: Vec<_> = l.iter().map(|m| (&m["etat"], &m["instable"])).collect();
    let (oui, non) = (json!("reussis"), json!("echoues"));
    assert_eq!(
        vus,
        [
            (&non, &json!(false)),
            (&oui, &json!(true)),
            (&oui, &json!(false)),
            (&non, &json!(false)),
            (&oui, &json!(true)),
            (&non, &json!(true)),
        ]
    );
    assert_eq!(e.montrees()[0]["tests"]["instables"], true);
    e.wait_history("instable", |h| {
        texts(h, "Binome").iter().any(|t| {
            t.starts_with("Ces mêmes tests ont donné un autre résultat") && t.contains("ont échoué")
        })
    })
    .await;
}

#[tokio::test]
async fn a_reported_bug_first_becomes_a_failing_test() {
    let e = sur_le_pc().await;
    e.montree().await;
    e.recette_courte("0");
    let bon = json!({ "test": "test_total.py", "genre": "limites" });
    let refus = e.fails("a1", "noter_bug", bon.clone()).await;
    assert!(refus.contains("n'a pas signalé de bug"), "{refus}");
    e.ok("a1", "demander_avis", json!({})).await;
    let mut c = e.join("Maître").await;
    let mut faux = avis("changer");
    faux["texte"] = json!(" Le total est faux. ");
    faux["bug"] = json!(true);
    c.send(faux).await;
    e.wait_history("le test d'abord", |h| {
        texts(h, "Maître").iter().any(|t| {
            t.contains("C'est un bug : écris d'abord un test qui échoue")
                && t.ends_with("Le total est faux.")
        })
    })
    .await;
    let q = e.qualite().await;
    assert_eq!(q["bugs"][0]["resume"], "Le total est faux.");
    assert_eq!(q["bugs"][0]["genre"], "inconnu");
    for faux in [
        json!({ "test": "t", "genre": "inconnu" }),
        json!({ "test": "t" }),
        json!({ "test": " ", "genre": "autre" }),
        json!({ "genre": "autre" }),
    ] {
        e.fails("a1", "noter_bug", faux).await;
    }
    e.ok("a1", "noter_bug", bon.clone()).await;
    let mut autre = bon;
    autre["resume"] = json!("Un autre");
    e.ok("a1", "noter_bug", autre).await;
    let q = e.qualite().await;
    let bugs = q["bugs"].as_array().unwrap();
    let vus: Vec<_> = bugs.iter().map(|b| (&b["resume"], &b["test"])).collect();
    let test = json!("test_total.py");
    assert_eq!(
        vus,
        [
            (&json!("Le total est faux."), &test),
            (&json!("Un autre"), &test)
        ]
    );
    assert_eq!(bugs[0]["genre"], "limites");
}

impl Env {
    /// Un petit calcul dans Git, dont les tests n'en regardent qu'une moitié ;
    /// ils tournent sans fin si « boucle » vaut faux.
    async fn calcul(&self) {
        self.montree().await;
        self.recettes(json!({
            "montrer": { "commande": "exec node appli.js", "serveur": true, "recharge": "main" },
            "tester": { "commande": "[ ! -e ../../lent ] || sleep 60; cat calcul.py >> ../../vus; grep -q 'age >= 18' calcul.py" },
        }));
        self.ecrire_fichier("calcul.py", "total = a - b\n");
        for args in [
            "init -q",
            "add .",
            "-c user.name=T -c user.email=t@example.org commit -qm un",
        ] {
            let ok = std::process::Command::new("git")
                .args(args.split(' '))
                .current_dir(self.travail())
                .status()
                .unwrap();
            assert!(ok.success());
        }
        self.ecrire_fichier(
            "calcul.py",
            "total = a - b\nmajeur = age >= 18\nremise = prix * 2\n",
        );
        self.ok("a1", "demander_avis", json!({})).await;
    }

    async fn attendre_detection(&self, etat: &str) -> Value {
        let v = self
            .attendre_versions(etat, |v| v[0]["detection"]["etat"] == etat)
            .await;
        v[0]["detection"].clone()
    }

    async fn eprouver(&self) -> (u16, String) {
        let v = self.montrees();
        let (s, o) = self
            .api_apercus(
                "POST",
                &format!("{}/eprouver", v[0]["id"].as_str().unwrap()),
            )
            .await;
        (s, String::from_utf8(o).unwrap())
    }
}

#[tokio::test]
async fn small_defects_tell_what_the_tests_miss() {
    let e = sur_le_pc().await;
    let mut c = e.join("Maître").await;
    e.calcul().await;
    e.attendre_tests("reussis").await;
    c.send(avis("bon")).await;
    e.attendre_versions("bonne", |v| v[0]["avis"]["choix"] == "bon")
        .await;
    // Sur le PC, rien ne part sans l'humain.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(e.montrees()[0]["detection"], Value::Null);

    assert_eq!(e.eprouver().await.0, 202);
    let d = e.attendre_detection("finie").await;
    assert_eq!((&d["prevus"], &d["essayes"]), (&json!(2), &json!(2)));
    assert_eq!(
        d["survivants"],
        json!([{ "fichier": "calcul.py", "ligne": 3,
                 "avant": "remise = prix * 2", "apres": "remise = prix / 2" }])
    );
    e.wait_history("l'agent le sait", |h| {
        texts(h, "Binome").iter().any(|t| {
            t.contains("- calcul.py ligne 3 : `remise = prix * 2` devenu `remise = prix / 2`")
        })
    })
    .await;
    // Un défaut à la fois, et la copie est remise en état ; le projet n'a pas bougé.
    let vus = std::fs::read_to_string(e.data.path().join("vus")).unwrap();
    let calcul =
        |a: &str, b: &str| format!("total = a - b\nmajeur = age {a} 18\nremise = prix {b} 2\n");
    assert_eq!(
        vus,
        calcul(">=", "*") + &calcul(">", "*") + &calcul(">=", "/")
    );
    for dossier in [e.copie(), e.travail()] {
        assert_eq!(
            std::fs::read_to_string(dossier.join("calcul.py")).unwrap(),
            calcul(">=", "*")
        );
    }
    let q = e.qualite().await;
    assert_eq!(
        (&q["mesures"][0]["defauts"], &q["mesures"][0]["survivants"]),
        (&json!(2), &json!(1))
    );

    // Une recette changée ne part pas ainsi.
    e.recette_courte("0");
    let (s, refus) = e.eprouver().await;
    assert!(s == 409 && refus.contains("a changé"), "{refus}");
    assert_eq!(e.api_apercus("POST", "inconnue/eprouver").await.0, 409);
}

#[tokio::test]
async fn a_newer_version_stops_the_defects() {
    let e = sur_le_pc().await;
    e.calcul().await;
    e.attendre_tests("reussis").await;
    let lent = e.data.path().join("lent");
    std::fs::write(&lent, "").unwrap();
    assert_eq!(e.eprouver().await.0, 202);
    let (s, refus) = e.eprouver().await;
    assert!(s == 409 && refus.contains("déjà"), "{refus}");
    e.attendre_versions("partie", |v| v[0]["detection"]["prevus"] == 2)
        .await;
    assert_eq!(e.api_apercus("POST", "tests/arreter").await.0, 204);
    let d = e.attendre_detection("coupee").await;
    assert_eq!(d["essayes"], 0);
    std::fs::remove_file(lent).unwrap();
    // La suivante repart d'un code sain, et sans l'ancien résultat.
    e.ok("a1", "tester_version", json!({})).await;
    let v = e.attendre_tests("reussis").await;
    assert_eq!(v[0]["detection"], Value::Null);
}

#[tokio::test]
async fn without_changed_lines_nothing_is_tried() {
    let e = sur_le_pc().await;
    e.montree().await;
    e.recette_courte("0");
    e.ok("a1", "demander_avis", json!({})).await;
    e.attendre_tests("reussis").await;
    assert_eq!(e.eprouver().await.0, 202);
    let d = e.attendre_detection("absente").await;
    assert!(d["raison"].as_str().unwrap().contains("Git"), "{d}");
}

#[tokio::test]
async fn in_a_container_a_good_version_is_tried_by_itself() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let mut c = e.join("Maître").await;
    e.calcul().await;
    e.attendre_tests("reussis").await;
    // Pas avant l'avis : une version rejetée n'en vaut pas la peine.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(e.montrees()[0]["detection"], Value::Null);
    c.send(avis("bon")).await;
    let d = e.attendre_detection("finie").await;
    assert_eq!(d["survivants"].as_array().unwrap().len(), 1);
    // Corrigée, elle est encore bonne : ses tests finis, l'essai suit.
    e.ok("a1", "tester_version", json!({})).await;
    e.attendre_versions("relancés", |v| v[0]["detection"].is_null())
        .await;
    e.attendre_detection("finie").await;

    e.regler_apercu(|s| s.defect_minutes = 0);
    e.ok("a1", "tester_version", json!({})).await;
    e.attendre_versions("relancés", |v| v[0]["detection"].is_null())
        .await;
    e.attendre_tests("reussis").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(e.montrees()[0]["detection"], Value::Null);
    // À la demande, avec le temps d'usine.
    assert_eq!(e.eprouver().await.0, 202);
    e.attendre_detection("finie").await;
}

const PANIER: &str = "function total(prix, n) {
  return prix * n;
}
function remise(t) {
  if (t >= 100) {
    return t - 10;
  }
  return t;
}
function livrable(t, stock) {
  return t > 0 && stock;
}
module.exports = { total, remise, livrable };
";
const TESTS_FAIBLES: &str = "const test = require('node:test');
const assert = require('node:assert');
const { total, remise, livrable } = require('./panier.js');
test('total', () => {
  assert.equal(total(10, 1), 10);
});
test('remise', () => {
  assert.equal(remise(200), 190);
});
test('livrable', () => {
  livrable(1, true);
});
";
const TESTS_FORTS: &str = "const test = require('node:test');
const assert = require('node:assert');
const { total, remise, livrable } = require('./panier.js');
test('total', () => {
  assert.equal(total(10, 1), 10);
  assert.equal(total(10, 3), 30);
});
test('remise', () => {
  assert.equal(remise(200), 190);
  assert.equal(remise(100), 90);
  assert.equal(remise(99), 99);
});
test('livrable', () => {
  assert.equal(livrable(1, true), true);
  assert.equal(livrable(0, true), false);
  assert.equal(livrable(1, false), false);
});
";

/// Le projet d'exemple du chantier 25 : cinq bugs connus, des tests faibles,
/// puis des tests forts.
#[tokio::test]
async fn the_chain_finds_the_known_bugs_of_a_sample_project() {
    let e = sur_le_pc().await;
    e.montree().await;
    e.recettes(json!({
        "montrer": { "commande": "exec node appli.js", "serveur": true, "recharge": "main" },
        "tester": { "commande": "node panier.test.js" },
    }));
    let init = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(e.travail())
        .status();
    assert!(init.unwrap().success());
    e.ecrire_fichier("panier.js", PANIER);
    e.ecrire_fichier("panier.test.js", TESTS_FAIBLES);
    // Seul le panier est à éprouver.
    std::fs::write(e.travail().join(".git/info/exclude"), "appli.js\n").unwrap();
    let survivants = |d: &Value| -> Vec<String> {
        let l = d["survivants"].as_array().unwrap().iter();
        let mut l: Vec<String> = l
            .map(|s| s["apres"].as_str().unwrap().to_string())
            .collect();
        l.sort();
        l
    };

    e.ok("a1", "demander_avis", json!({})).await;
    let v = e.attendre_tests("reussis").await;
    assert_eq!(v[0]["creux"].as_array().unwrap().len(), 1);
    assert_eq!(e.eprouver().await.0, 202);
    let d = e.attendre_detection("finie").await;
    assert_eq!(d["essayes"], 5);
    assert_eq!(
        survivants(&d),
        [
            "if (t > 100) {",
            "return prix / n;",
            "return t > 0 || stock;",
            "return t >= 0 && stock;"
        ]
    );

    e.ecrire_fichier("panier.test.js", TESTS_FORTS);
    e.ok("a1", "tester_version", json!({})).await;
    let v = e.attendre_tests("reussis").await;
    assert_eq!(v[0]["creux"], json!([]));
    assert_eq!(e.eprouver().await.0, 202);
    let d = e.attendre_detection("finie").await;
    assert_eq!((&d["essayes"], survivants(&d).len()), (&json!(5), 0));
}

#[tokio::test]
async fn nothing_to_try_is_only_said_when_asked() {
    let e = env_container(two_agents(), ContainerPref::Auto, &["podman"]).await;
    let mut c = e.join("Maître").await;
    e.montree().await;
    e.recettes(json!({
        "montrer": { "commande": "exec node appli.js", "serveur": true, "recharge": "main" },
        "tester": { "commande": "true" },
    }));
    // D'abord sans Git, puis sans ligne de code changée.
    for raison in ["Git", "Rien à essayer"] {
        e.ok("a1", "demander_avis", json!({})).await;
        e.attendre_tests("reussis").await;
        c.send(avis("bon")).await;
        e.attendre_versions("bonne", |v| v[0]["avis"]["choix"] == "bon")
            .await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(e.montrees()[0]["detection"], Value::Null, "{raison}");
        assert_eq!(e.eprouver().await.0, 202);
        let d = e.attendre_detection("absente").await;
        assert!(d["raison"].as_str().unwrap().contains(raison), "{d}");
        let git = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(e.travail())
            .status();
        assert!(git.unwrap().success());
        std::fs::write(e.travail().join(".git/info/exclude"), "appli.js\n").unwrap();
    }
}

#[tokio::test]
async fn the_tests_of_the_changed_files_come_first() {
    let e = sur_le_pc().await;
    e.montree().await;
    let recettes = |vite: &str| {
        json!({
            "montrer": { "commande": "exec node appli.js", "serveur": true, "recharge": "main" },
            "tester-vite": { "commande": vite },
            "tester": { "commande": "echo tout >> ../../ordre" },
        })
    };
    let git = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(e.travail())
        .status();
    assert!(git.unwrap().success());
    e.recettes(recettes("echo \"$FICHIERS\" >> ../../ordre"));
    e.ok("a1", "demander_avis", json!({})).await;
    let v = e.attendre_tests("reussis").await;
    let ordre = || std::fs::read_to_string(e.data.path().join("ordre")).unwrap();
    assert_eq!(ordre(), "appli.js\ntout\n");
    // L'humain lit les deux commandes, pas la liste des fichiers.
    let commande = v[0]["tests"]["commande"].as_str().unwrap().to_string();
    assert!(commande.contains("tout") && commande.contains("$FICHIERS"));
    assert!(!commande.contains("export"));
    // Un échec rapide n'attend pas le reste.
    e.recettes(recettes("echo 'error: vite' >&2; exit 1"));
    e.ok("a1", "tester_version", json!({})).await;
    let v = e.attendre_tests("echoues").await;
    assert!(v[0]["tests"]["resume"].as_str().unwrap().contains("vite"));
    assert_eq!(ordre(), "appli.js\ntout\n");
}

#[tokio::test]
async fn a_tester_works_in_its_own_copy() {
    let e = sur_le_pc().await;
    e.regler_apercu(|s| s.preview_tests = binome_store::settings::PreviewTests::Off);
    e.montree().await;
    let id = e.flux_ajoute(json!({ "nom": "Regard", "noeuds": [
        { "nom": "Départ", "sorte": "depart", "params": { "declencheurs": [{ "genre": "version_montree" }] } },
        { "nom": "Testeur", "sorte": "agent", "params": { "agent": "Assistant", "copie": true,
            "consigne": "code:ecrit test_a.py assert\\n" } },
    ], "liens": [{ "de": "Départ", "vers": "Testeur" }] }));
    e.ok("a1", "demander_avis", json!({})).await;
    e.attendre_etat_flux(&id, 0, "reussie").await;
    // Son travail attend d'être relu : le projet n'a pas bougé.
    assert!(!e.travail().join("test_a.py").exists());
    let copies = e.code_get("copies").await;
    assert_eq!(copies[0]["nom"], "Testeur", "{copies}");
    assert_eq!(copies[0]["fichiers"][0]["chemin"], "test_a.py");
}

/// Le flux livré, dont l'agent testeur répond `reponse`.
fn un_autre_regard(reponse: &str) -> Value {
    let livre = binome_flux::livres::livres()
        .into_iter()
        .find(|(id, _)| *id == "un-autre-regard");
    let mut flux = livre.unwrap().1;
    binome_flux::livres::confier(&mut flux, &["Assistant".into()]);
    let testeur = flux.noeuds.iter_mut().find(|n| n.nom == "Testeur").unwrap();
    assert!(testeur.case("neuf") && testeur.case("copie"));
    let consigne = testeur.texte("consigne").to_string();
    assert!(consigne.contains("{{ entree.demande }}"), "{consigne}");
    let dit = format!("dis:{reponse}");
    testeur.params.insert("consigne".into(), json!(dit));
    flux.json()
}

#[tokio::test]
async fn the_shipped_tester_sends_bugs_to_the_author_and_examples_to_the_human() {
    for (bugs, a_corriger) in [("Le total oublie la TVA", true), ("", false)] {
        let e = sur_le_pc().await;
        e.regler_apercu(|s| s.preview_tests = binome_store::settings::PreviewTests::Off);
        e.montree().await;
        let reponse = json!({ "exemples": "Deux cafés font 4 euros", "bugs": bugs });
        let id = e.flux_ajoute(un_autre_regard(&reponse.to_string()));
        e.ok("a1", "demander_avis", json!({})).await;
        e.attendre_etat_flux(&id, 0, if a_corriger { "refusee" } else { "reussie" })
            .await;
        if a_corriger {
            e.wait_history("le bug", |h| h.to_string().contains(bugs))
                .await;
        } else {
            let h = e
                .wait_history("les exemples", |h| {
                    h.to_string()
                        .contains("Deux cafés font 4 euros\\n\\nSes tests")
                })
                .await;
            assert!(!h.to_string().contains("Corrige le code"), "{h}");
        }
    }
}

#[tokio::test]
async fn an_opinion_after_the_tests_says_it_is_ready_and_a_failed_start_is_told() {
    let e = sur_le_pc().await;
    e.montree().await;
    let mut c = e.join("Maître").await;
    e.ok("a1", "demander_avis", json!({})).await;
    e.finir_tests().await;
    e.attendre_tests("reussis").await;
    c.send(avis("bon")).await;
    e.wait_history("prête", |h| {
        texts(h, "Maître").iter().any(|t| {
            t.ends_with("c'est bon. Les tests complets ont réussi : elle est prête à commiter.")
        })
    })
    .await;
    // Plus de place pour la copie : l'agent qui a demandé les tests le sait.
    let copies = e.data.path().join(".epreuves");
    std::fs::remove_dir_all(&copies).unwrap();
    std::fs::write(&copies, "").unwrap();
    e.ok("a1", "tester_version", json!({})).await;
    e.attendre_tests("absents").await;
    e.wait_history("pas partis", |h| {
        texts(h, "Binome")
            .iter()
            .any(|t| t.starts_with("Les tests complets n'ont pas pu partir : "))
    })
    .await;
}

#[tokio::test]
async fn a_flow_with_nothing_to_say_stays_silent_and_a_failure_is_told() {
    let e = sur_le_pc().await;
    e.regler_apercu(|s| s.preview_tests = binome_store::settings::PreviewTests::Off);
    e.montree().await;
    let flux = |nom: &str, code: &str| {
        json!({ "nom": nom, "noeuds": [
            { "nom": "Départ", "sorte": "depart", "params": { "declencheurs": [{ "genre": "version_montree" }] } },
            { "nom": "Travail", "sorte": "script", "params": { "langage": "shell", "code": code } },
        ], "liens": [{ "de": "Départ", "vers": "Travail" }] })
    };
    let muet = e.flux_ajoute(flux("Muet", "true"));
    e.ok("a1", "demander_avis", json!({})).await;
    e.attendre_etat_flux(&muet, 0, "reussie").await;
    e.flux_ajoute(flux("Cassé", "echo perdu; exit 3"));
    e.ok("a1", "demander_avis", json!({})).await;
    let h = e
        .wait_history("l'échec", |h| {
            texts(h, "Binome")
                .iter()
                .any(|t| t.contains("Le flux « Cassé » a échoué."))
        })
        .await;
    for nom in ["Flux « Muet »", "Flux « Cassé »"] {
        assert_eq!(texts(&h, nom), [""; 0]);
    }
}
