use super::super::actions::Base;
use super::super::banc::Banc;
use super::super::propositions::Demande;
use super::*;

fn note(chemin: &str, genre: Genre, dehors: bool) -> Note {
    Note {
        chemin: chemin.into(),
        genre,
        dehors,
    }
}

#[test]
fn an_agent_reads_a_short_list() {
    assert_eq!(avis(&[]), None);
    assert_eq!(
        avis(&[
            note("a", Genre::Modifie, false),
            note("b", Genre::Cree, true),
            note("c", Genre::Supprime, false),
        ])
        .unwrap(),
        "[Binome] Fichiers changés par l'humain depuis ton dernier tour (relis-les avant d'y toucher) :\n- a (modifié)\n- b (créé, hors de Binome)\n- c (supprimé)"
    );
    let n = |n: usize| -> Vec<Note> {
        (0..n)
            .map(|i| note(&i.to_string(), Genre::Cree, false))
            .collect()
    };
    assert_eq!(liste(&n(50)).lines().count(), 50);
    let longue = liste(&n(52));
    assert_eq!(longue.lines().count(), 51);
    assert!(longue.ends_with("\n- … et 2 autres"));
}

#[tokio::test]
async fn the_tools_answer() {
    let b = Banc::new();
    let dire =
        async |outil: &str, args: Value| call(&b.code, ("x", "X"), outil, &args).await.unwrap();
    assert!(
        call(&b.code, ("x", "X"), "autre", &json!({}))
            .await
            .is_none()
    );
    let rien = json!({});
    assert_eq!(
        dire("fichiers_modifies_par_humain", rien.clone())
            .await
            .unwrap(),
        "L'humain n'a changé aucun fichier depuis ton tour précédent."
    );
    b.code.nouveautes("x");
    b.code.enregistrer("a", "un\n", None, "Zoé").unwrap();
    b.code.nouveautes("x");
    assert_eq!(
        dire("fichiers_modifies_par_humain", rien.clone())
            .await
            .unwrap(),
        "- a (créé)"
    );
    assert_eq!(
        dire("propositions", rien.clone()).await.unwrap(),
        "Aucune proposition n'attend ta réponse."
    );
    let base = Base {
        texte: "un\n".into(),
        empreinte: b.code.fichier("a").unwrap().empreinte,
    };
    let proposer = |agent| {
        let d = Demande {
            chemin: "a",
            base: Some(&base),
            texte: "deux\n",
            commentaire: "Mieux.",
            agent: (agent, "X"),
            nom: "Zoé",
        };
        b.code.proposer(&d).unwrap().0.id
    };
    let (id, autre) = (proposer("x"), proposer("y"));
    assert_eq!(
        dire("propositions", rien.clone()).await.unwrap(),
        format!("n° {id} : a (+1 −1) Mieux.\n@@ -1 +1 @@\n-un\n+deux\n")
    );
    let outil = "repondre_proposition";
    assert_eq!(
        dire(outil, rien).await.unwrap_err(),
        "Argument manquant : id."
    );
    let e = dire(outil, json!({ "id": id, "decision": "oui" })).await;
    assert_eq!(e.unwrap_err(), "« decision » vaut appliquer ou refuser.");
    let e = dire(outil, json!({ "id": autre, "decision": "refuser" })).await;
    assert!(e.unwrap_err().contains("autre agent"));
    let r = dire(
        outil,
        json!({ "id": id, "decision": "appliquer", "message": "Oui." }),
    )
    .await;
    assert_eq!(
        r.unwrap(),
        format!("Proposition n° {id} appliquée : « a » est à jour, relis-le avant d'y toucher.")
    );
    assert_eq!(b.lire("a").unwrap(), "deux\n");
    let id = proposer("x");
    let r = dire(outil, json!({ "id": id, "decision": "refuser" })).await;
    assert_eq!(r.unwrap(), format!("Proposition n° {id} refusée."));
}
