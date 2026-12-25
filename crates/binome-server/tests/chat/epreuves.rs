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
