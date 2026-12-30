//! Le dossier d'un fil (docs/partage-fils.md), de bout en bout : son travail
//! entre dans le projet à la fin de chaque tour, et celui des autres y arrive.

use super::fils::{du_nom, etat, fil};
use super::recettes::sur_le_pc;
use super::*;

impl Env {
    pub(crate) fn dossier_fil(&self, id: &str) -> PathBuf {
        self.data.path().join(&self.project).join("fils").join(id)
    }

    /// Ce que contient ce fichier dans le dossier d'un fil.
    fn lu_dans(&self, id: &str, nom: &str) -> Option<String> {
        std::fs::read_to_string(self.dossier_fil(id).join(nom)).ok()
    }

    /// Attend que ce fichier, écrit en entier, soit dans le dossier d'un fil.
    async fn arrive_dans(&self, id: &str, nom: &str) {
        for _ in 0..500 {
            if self.lu_dans(id, nom).is_some_and(|t| t.ends_with('\n')) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("{nom} n'arrive pas");
    }
}

/// L'humain écrit dans un fil ; attend la fin du tour de Critique.
async fn dans(c: &mut Client, id: &str, texte: &str) {
    c.say_in(id, texte).await;
    c.expect("Critique finit", is_done_in("Critique", id.to_string()))
        .await;
}

#[tokio::test]
async fn a_thread_works_in_its_folder_and_shares_at_each_turn() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("a.txt", "un\n");
    let mut c = e.join("Maître").await;
    let un = fil(&mut c, "Un", &["a2"]).await;
    let deux = fil(&mut c, "Deux", &["a2"]).await;
    c.say_in(&un, "code:ecrit b.txt b\\n\nattend b.fini").await;
    // Tant qu'il travaille, le projet n'en voit rien.
    e.arrive_dans(&un, "b.txt").await;
    assert_eq!(e.lu_dans(&un, "b.txt").as_deref(), Some("b\n"));
    assert_eq!(e.lu("b.txt"), None);
    std::fs::write(e.dossier_fil(&un).join("b.fini"), "").unwrap();
    let fait = c
        .expect("il finit", is_done_in("Critique", un.clone()))
        .await;
    assert_eq!(e.lu("b.txt").as_deref(), Some("b\n"));
    // La version est la sienne, avec sa réponse.
    let v = e.versions().await;
    assert!(
        v.contains(
            &"Critique : code:ecrit b.txt b\\n [cree b.fini +0 -0, cree b.txt +1 -0]".to_string()
        ),
        "{v:?}"
    );
    let v = e.code_get("versions").await;
    let b = v
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["message"] == fait["message"]["id"]);
    assert!(b.is_some(), "{v}");

    // L'autre fil le reçoit, et l'apprend.
    dans(&mut c, &deux, "un mot").await;
    assert_eq!(e.lu_dans(&deux, "b.txt").as_deref(), Some("b\n"));
    dans(&mut c, &un, "code:ecrit c.txt c\\n").await;
    dans(&mut c, &deux, "encore").await;
    let recus = e.prompts_of("Critique").concat();
    assert!(
        recus.contains(
            &"Message de Binome : le travail des autres est arrivé dans ton dossier : c.txt."
                .to_string()
        ),
        "{recus:?}"
    );
    let consigne = recus.iter().find(|b| b.starts_with("Tu es l'agent"));
    assert!(
        consigne.unwrap().contains("dans le dossier de ce fil"),
        "{consigne:?}"
    );
    // Dans le fil principal, on travaille dans le projet.
    c.say("code:ecrit d.txt d\\n").await;
    c.expect("il finit", is_done_in("Assistant", "fil".into()))
        .await;
    assert_eq!(e.lu("d.txt").as_deref(), Some("d\n"));
}

/// Un travail coupé en route n'est pas à partager : il attend le tour qui le finit.
#[tokio::test]
async fn a_failed_turn_shares_nothing_yet() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let un = fil(&mut c, "Un", &["a2"]).await;
    c.say_in(&un, "code:ecrit b.txt b\\n\nechoue").await;
    c.expect("il échoue", |v| {
        v["type"] == "message"
            && v["message"]["channel"] == *un
            && v["message"]["status"] == "error"
    })
    .await;
    assert_eq!(e.lu_dans(&un, "b.txt").as_deref(), Some("b\n"));
    assert_eq!(e.lu("b.txt"), None);
    dans(&mut c, &un, "un mot").await;
    assert_eq!(e.lu("b.txt").as_deref(), Some("b\n"));
}

#[tokio::test]
async fn a_conflict_goes_back_to_its_author_before_the_answer_leaves() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("a.txt", "un\n");
    let mut c = e.join("Maître").await;
    let un = fil(&mut c, "Un", &["a2"]).await;
    dans(&mut c, &un, "un mot").await;
    c.say_in(&un, "code:ecrit a.txt lui\\n\nattend fini").await;
    for _ in 0..500 {
        if e.lu_dans(&un, "a.txt").as_deref() == Some("lui\n") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    e.ecrire_fichier("a.txt", "moi\n");
    std::fs::write(e.dossier_fil(&un).join("fini"), "").unwrap();
    c.expect("le conflit", |v| {
        v["type"] == "message"
            && v["message"]["channel"] == *un
            && v["message"]["authorKind"] == "system"
    })
    .await;
    // Il y revient ; les marques restent, son travail n'entre pas.
    c.expect("il y revient", is_done_in("Critique", un.clone()))
        .await;
    let h = e.quiet().await;
    assert_eq!(e.lu("a.txt").as_deref(), Some("moi\n"));
    let ici = e.lu_dans(&un, "a.txt").unwrap();
    assert!(ici.contains("<<<<<<<") && ici.contains("lui") && ici.contains("moi"));
    let dits: Vec<String> = in_channel(&h, &un)
        .into_iter()
        .filter(|(qui, _)| qui == "Binome")
        .map(|(_, t)| t)
        .collect();
    assert_eq!(dits.len(), 2, "{dits:?}");
    assert!(dits[0].starts_with("@Critique "), "{dits:?}");
    assert!(dits[0].contains("a.txt"), "{dits:?}");
    assert!(
        dits[1].starts_with("Le travail de « Critique » n'est pas encore entré dans le projet"),
        "{dits:?}"
    );
    // Réglé, il entre.
    dans(&mut c, &un, "code:ecrit a.txt nous\\n").await;
    assert_eq!(e.lu("a.txt").as_deref(), Some("nous\n"));
}

/// Un document se dépose depuis le dossier du fil, et s'y copie.
#[tokio::test]
async fn a_document_leaves_from_the_folder_of_its_thread_and_comes_back_there() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("a.txt", "un\n");
    let mut c = e.join("Maître").await;
    let un = fil(&mut c, "Un", &["a2"]).await;
    let la = format!("a2&fil={un}");
    dans(&mut c, &un, "un mot").await;
    std::fs::write(e.dossier_fil(&un).join("mesures.csv"), "1;2\n").unwrap();
    let depose = e
        .ok(&la, "deposer_document", json!({ "chemin": "mesures.csv" }))
        .await;
    let depose: Value = serde_json::from_str(&depose).unwrap();
    let copie = json!({ "document": depose["document"], "copier": "copie.csv" });
    let dit = e.ok(&la, "lire_document", copie).await;
    let chemin = dit.split(" : ").nth(1).unwrap();
    let chemin = chemin.split(" (").next().unwrap();
    assert_eq!(e.lu_dans(&un, chemin).as_deref(), Some("1;2\n"), "{dit}");
    // Le projet le reçoit avec le reste, à la fin du tour.
    assert_eq!(e.lu(chemin), None);
}

#[tokio::test]
async fn a_tool_on_the_project_shares_first() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("a.txt", "un\n");
    let mut c = e.join("Maître").await;
    let un = fil(&mut c, "Un", &["a2"]).await;
    let la = format!("a2&fil={un}");
    // Rien n'y a encore tourné : il n'a pas de dossier.
    let dans_le_projet =
        "Tu travailles directement dans le projet : il n'y a rien à partager.".to_string();
    assert_eq!(e.fails(&la, "partager", json!({})).await, dans_le_projet);
    dans(&mut c, &un, "un mot").await;
    std::fs::write(e.dossier_fil(&un).join("a.txt"), "deux\n").unwrap();
    // Sa session fermée, le dossier est toujours le sien.
    let salle = e.state.room(&e.project).unwrap();
    salle.chat().fermer_les_sessions_au_repos(Duration::ZERO);
    assert_eq!(
        e.ok(&la, "partager", json!({})).await,
        "Ton travail est dans le projet : a.txt."
    );
    assert_eq!(e.lu("a.txt").as_deref(), Some("deux\n"));
    assert_eq!(
        e.ok(&la, "partager", json!({})).await,
        "Rien à partager : le projet a déjà tout ton travail."
    );
    e.ecrire_fichier("b.txt", "b\n");
    assert_eq!(
        e.ok(&la, "partager", json!({})).await,
        "Le travail des autres est arrivé dans ton dossier : b.txt."
    );
    std::fs::write(e.dossier_fil(&un).join("a.txt"), "trois\n").unwrap();
    // Il échoue ici, mais voit d'abord le travail du fil.
    e.tool(&la, "montrer_fichier", json!({ "chemin": "a.txt" }))
        .await;
    assert_eq!(e.lu("a.txt").as_deref(), Some("trois\n"));
    // Un conflit se dit avant.
    std::fs::write(e.dossier_fil(&un).join("a.txt"), "ici\n").unwrap();
    e.ecrire_fichier("a.txt", "la\n");
    let refus = e
        .fails(&la, "montrer_fichier", json!({ "chemin": "a.txt" }))
        .await;
    assert!(refus.contains("marques"), "{refus}");
    // Hors d'un fil, il n'y a rien à partager.
    let list = json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/list" });
    let ici = tool_names(&e.rpc("a2", list.clone()).await);
    assert!(!ici.contains(&"partager".to_string()));
    assert!(tool_names(&e.rpc(&la, list).await).contains(&"partager".to_string()));
    assert_eq!(e.fails("a2", "partager", json!({})).await, dans_le_projet);
}

#[tokio::test]
async fn unfinished_work_of_another_member_stays_out_of_the_project() {
    let mut agents = two_agents();
    agents[1]["maxInstances"] = json!(1);
    let e = env(agents).await;
    let mut c = e.join("Maître").await;
    let un = fil(&mut c, "Un", &["a1", "a2"]).await;
    let deux = fil(&mut c, "Deux", &["a2"]).await;
    c.say_in(&un, "un mot").await;
    c.expect("Critique", is_done_in("Critique", un.clone()))
        .await;
    e.quiet().await;
    // Critique est pris ailleurs : Assistant commence seul.
    c.say_in(&deux, "code:ecrit pris p\\n\nattend libre").await;
    e.arrive_dans(&deux, "pris").await;
    e.ecrire_fichier("neuf", "n\n");
    c.say_in(&un, "code:ecrit x x\\n\nattend fini").await;
    e.arrive_dans(&un, "x").await;
    // Ce qui se passe dans un autre fil ne l'empêche pas de recevoir.
    assert_eq!(e.lu_dans(&un, "neuf").as_deref(), Some("n\n"));
    std::fs::write(e.dossier_fil(&deux).join("libre"), "").unwrap();
    e.wait_history("Critique le rejoint", |h| {
        etat(h, "a2", &un).0 == "thinking"
            && e.prompts_of("Critique")
                .concat()
                .iter()
                .any(|b| b.contains("attend fini"))
    })
    .await;
    assert_eq!(e.lu("pris").as_deref(), Some("p\n"));
    assert_eq!(e.lu("x"), None);
    std::fs::write(e.dossier_fil(&un).join("fini"), "").unwrap();
    e.quiet().await;
    assert_eq!(e.lu("x").as_deref(), Some("x\n"));
}

#[tokio::test]
async fn what_the_human_changes_meanwhile_is_not_said_to_be_of_the_thread() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("a.txt", "un\n");
    let mut c = e.join("Maître").await;
    let un = fil(&mut c, "Un", &["a2"]).await;
    c.say_in(&un, "code:ecrit b.txt b\\n\nattend fini").await;
    e.arrive_dans(&un, "b.txt").await;
    e.ecrire_fichier("a.txt", "moi\n");
    std::fs::write(e.dossier_fil(&un).join("fini"), "").unwrap();
    c.expect("il finit", is_done_in("Critique", un.clone()))
        .await;
    e.quiet().await;
    let v = e.versions().await;
    let siennes: Vec<_> = v.iter().filter(|v| v.starts_with("Critique")).collect();
    assert_eq!(siennes.len(), 1, "{v:?}");
    assert!(!siennes[0].contains("a.txt"), "{v:?}");
}

#[tokio::test]
async fn an_agent_is_told_once_what_does_not_leave_its_folder() {
    let e = env(two_agents()).await;
    let mut c = e.join("Maître").await;
    let un = fil(&mut c, "Un", &["a2"]).await;
    let prepare = |vues: &[Value]| {
        vues.iter()
            .any(|v| v["detail"] == "Préparation du dossier de ce fil…")
    };
    c.say_in(&un, "un mot").await;
    let vues = c
        .until("il finit", is_done_in("Critique", un.clone()))
        .await;
    assert!(prepare(&vues), "{vues:?}");
    e.quiet().await;
    std::os::unix::fs::symlink("/etc", e.dossier_fil(&un).join("dehors")).unwrap();
    c.say_in(&un, "deux mots").await;
    let vues = c
        .until("il finit", is_done_in("Critique", un.clone()))
        .await;
    assert!(!prepare(&vues), "il est déjà là");
    dans(&mut c, &un, "trois mots").await;
    dans(&mut c, &un, "quatre mots").await;
    let recus = e.prompts_of("Critique").concat();
    let dits: Vec<_> = recus
        .iter()
        .filter(|b| b.contains("restent dans le dossier"))
        .collect();
    assert_eq!(dits.len(), 1, "{recus:?}");
    assert!(dits[0].ends_with(": dehors."), "{dits:?}");
}

#[tokio::test]
async fn the_folder_of_a_closed_thread_goes_and_comes_back() {
    let e = env(two_agents()).await;
    e.ecrire_fichier("a.txt", "un\n");
    let mut c = e.join("Maître").await;
    let un = fil(&mut c, "Un", &["a2"]).await;
    c.say_in(&un, "code:ecrit a.txt pas fini\\n\nattend jamais")
        .await;
    for _ in 0..500 {
        if e.lu_dans(&un, "a.txt").as_deref() == Some("pas fini\n") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    c.send(json!({ "type": "closeChannel", "channel": un, "closed": true }))
        .await;
    for _ in 0..500 {
        if !e.dossier_fil(&un).exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!e.dossier_fil(&un).exists());
    assert_eq!(e.lu("a.txt").as_deref(), Some("un\n"), "un tour pas fini");
    assert_eq!(du_nom(&e.history().await, "Un")["closed"], true);
    // Rouvert, il reprend où il en était.
    dans(&mut c, &un, "un mot").await;
    assert_eq!(e.lu_dans(&un, "a.txt").as_deref(), Some("pas fini\n"));
}

#[tokio::test]
async fn a_project_can_keep_everyone_in_its_folder() {
    let mut agents = two_agents();
    agents[1]["workspace"] = json!("project");
    let e = env(agents).await;
    let mut c = e.join("Maître").await;
    let un = fil(&mut c, "Un", &["a2"]).await;
    dans(&mut c, &un, "code:ecrit a.txt a\\n").await;
    assert_eq!(e.lu("a.txt").as_deref(), Some("a\n"));
    assert!(!e.dossier_fil(&un).exists());
}

#[tokio::test]
async fn recipes_of_a_thread_run_in_its_folder() {
    let e = sur_le_pc().await;
    let recettes = r#"{ "version": 1, "recettes": { "tester": { "commande": "cat a" } } }"#;
    e.ecrire_fichier(".binome/recettes.json", recettes);
    e.ecrire_fichier("a", "projet\n");
    let mut c = e.join("Maître").await;
    let un = fil(&mut c, "Un", &["a2"]).await;
    dans(&mut c, &un, "un mot").await;
    std::fs::write(e.dossier_fil(&un).join("a"), "fil\n").unwrap();
    let la = format!("a2&fil={un}");
    let dit = e
        .ok(&la, "lancer_recette", json!({ "nom": "tester" }))
        .await;
    assert!(dit.starts_with("« tester · Un » a réussi"), "{dit}");
    let lu = e
        .ok(&la, "lire_journal", json!({ "recette": "tester · Un" }))
        .await;
    assert_eq!(lu.lines().last(), Some("fil"));
}

#[tokio::test]
async fn a_closed_thread_stops_the_recipes_of_its_folder() {
    let e = sur_le_pc().await;
    let recettes = r#"{ "version": 1, "recettes": { "long": { "commande": "echo $$ > pid; sleep 300 & wait" } } }"#;
    e.ecrire_fichier(".binome/recettes.json", recettes);
    let mut c = e.join("Maître").await;
    let un = fil(&mut c, "Un", &["a2"]).await;
    dans(&mut c, &un, "un mot").await;
    let long = json!({ "nom": "long", "attendre": 0 });
    e.ok(&format!("a2&fil={un}"), "lancer_recette", long).await;
    e.arrive_dans(&un, "pid").await;
    c.send(json!({ "type": "closeChannel", "channel": un, "closed": true }))
        .await;
    e.attendre_execution("arrêtée", super::recettes::etat("arretee"))
        .await;
}

#[tokio::test]
async fn without_its_folder_a_thread_works_in_the_project() {
    let e = env(two_agents()).await;
    // Le dépôt commun ne peut pas se faire.
    std::fs::write(e.data.path().join(".partage"), "").unwrap();
    let mut c = e.join("Maître").await;
    let un = fil(&mut c, "Un", &["a2"]).await;
    dans(&mut c, &un, "code:ecrit a.txt a\\n").await;
    dans(&mut c, &un, "un mot").await;
    assert_eq!(e.lu("a.txt").as_deref(), Some("a\n"));
    let h = e.quiet().await;
    let dits = in_channel(&h, &un);
    let dits: Vec<_> = dits.iter().filter(|(qui, _)| qui == "Binome").collect();
    assert_eq!(dits.len(), 1, "{dits:?}");
    assert!(
        dits[0].1.starts_with("Ce fil n'a pas pu avoir son dossier"),
        "{dits:?}"
    );
}
