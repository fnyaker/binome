use serde_json::{Value, json};

use super::super::banc::{Banc, dit, refus};
use super::*;

fn base(texte: &str) -> Base {
    Base {
        texte: texte.into(),
        empreinte: binome_store::versions::empreinte(texte.as_bytes()),
    }
}

fn proposer(b: &Banc, chemin: &str, de: Option<&str>, texte: &str) -> (Proposition, String) {
    let de = de.map(base);
    let d = Demande {
        chemin,
        base: de.as_ref(),
        texte,
        commentaire: " Plus clair. ",
        agent: ("x", "Œil"),
        nom: "Zoé",
    };
    b.code.proposer(&d).unwrap()
}

fn dite() -> Value {
    json!({ "type": "code", "fichiers": [], "versions": false, "git": false, "propositions": true })
}

#[test]
fn a_proposal_is_sent_with_its_difference() {
    let b = Banc::new();
    b.poser("a", "un\n");
    let (p, message) = proposer(&b, "/projet/a", Some("un\n"), "deux\n");
    assert_eq!(b.annonces(), [dite()]);
    assert_eq!((p.plus, p.moins, p.chemin.as_str()), (1, 1, "a"));
    assert_eq!(p.etat, EtatProposition::Attente);
    assert_eq!(p.commentaire, "Plus clair.");
    assert_eq!(
        message,
        format!(
            "@Œil Je te propose un changement dans `a` (proposition n° {0}).\n\nPlus clair.\n\n```diff\n@@ -1 +1 @@\n-un\n+deux\n```\n\nRéponds avec l'outil repondre_proposition : id {0}, decision « appliquer » (Binome l'écrit dans le fichier) ou « refuser », et un mot d'explication.",
            p.id
        )
    );
    assert_eq!(b.code.propositions().unwrap(), [p]);
    assert_eq!(b.lire("a").unwrap(), "un\n");
    let (_, message) = proposer(&b, "n", None, "```\n");
    assert!(message.starts_with("@Œil Je te propose de créer `n`"));
    assert!(message.contains("\n````diff\n@@"));
    assert!(message.contains("+```\n````\n"));
}

#[test]
fn an_accepted_proposal_is_merged_in_the_name_of_the_human() {
    let b = Banc::new();
    let depart = "1\n2\n3\n4\n5\n";
    b.poser("a", depart);
    let (p, _) = proposer(&b, "a", Some(depart), "un\n2\n3\n4\n5\n");
    b.poser("a", "1\n2\n3\n4\ncinq\n");
    b.annonces();
    let r = b
        .code
        .repondre("x", p.id, Decision::Appliquer, " Oui. ")
        .unwrap();
    assert_eq!(r.etat, EtatProposition::Appliquee);
    assert_eq!(r.reponse.as_deref(), Some("Oui."));
    assert_eq!(b.lire("a").unwrap(), "un\n2\n3\n4\ncinq\n");
    assert_eq!(
        b.dites()[0],
        "Zoé : Proposition appliquée : a [modifie a +1 -1]"
    );
    assert_eq!(b.annonces(), [dit(&["a"]), dite()]);
    let rangee = b.code.propositions().unwrap().remove(0);
    assert_eq!(rangee.etat, EtatProposition::Appliquee);
    assert_eq!(rangee.reponse.as_deref(), Some("Oui."));
    let e = refus(b.code.repondre("x", p.id, Decision::Refuser, ""));
    assert!(e.1.contains("n'attend plus"));
    let (p, _) = proposer(&b, "n", None, "n\n");
    b.code.repondre("x", p.id, Decision::Appliquer, "").unwrap();
    assert_eq!(b.lire("n").unwrap(), "n\n");
}

#[test]
fn a_proposal_overtaken_waits() {
    let b = Banc::new();
    b.poser("a", "un\n");
    let (p, _) = proposer(&b, "a", Some("un\n"), "deux\n");
    b.poser("a", "trois\n");
    let e = refus(b.code.repondre("x", p.id, Decision::Appliquer, ""));
    assert!(e.1.contains("la proposition attend toujours"), "{}", e.1);
    assert_eq!(b.lire("a").unwrap(), "trois\n");
    let r = b.code.repondre("x", p.id, Decision::Refuser, " ").unwrap();
    assert_eq!((r.etat, r.reponse), (EtatProposition::Refusee, None));
    assert_eq!(b.lire("a").unwrap(), "trois\n");
}

#[test]
fn only_its_agent_answers_a_proposal() {
    let b = Banc::new();
    let (p, _) = proposer(&b, "a", None, "a\n");
    let e = refus(b.code.repondre("y", p.id, Decision::Appliquer, ""));
    assert!(e.1.contains("autre agent"));
    let e = refus(b.code.repondre("x", p.id + 1, Decision::Appliquer, ""));
    assert_eq!(e.0, 404);
    assert_eq!(b.lire("a"), None);
}

#[test]
fn a_proposal_is_withdrawn_then_erased() {
    let b = Banc::new();
    let (p, _) = proposer(&b, "a", None, "a\n");
    b.annonces();
    b.code.retirer_proposition(p.id).unwrap();
    assert_eq!(b.annonces(), [dite()]);
    let etat = b.code.propositions().unwrap()[0].etat;
    assert_eq!(etat, EtatProposition::Retiree);
    b.code.retirer_proposition(p.id).unwrap();
    assert!(b.code.propositions().unwrap().is_empty());
    assert_eq!(refus(b.code.retirer_proposition(p.id)).0, 404);
}

#[test]
fn a_proposal_that_cannot_be_applied_is_refused_at_once() {
    let b = Banc::new();
    let essayer = |chemin: &str, de: &str, texte: &str| {
        let d = Demande {
            chemin,
            base: Some(&base(de)),
            texte,
            commentaire: "",
            agent: ("x", "X"),
            nom: "Z",
        };
        refus(b.code.proposer(&d)).0
    };
    let long = "a".repeat(1024 * 1024 + 1);
    assert_eq!(essayer("a", "a", "a"), 400);
    assert_eq!(essayer("/dossiers/Lus/a", "a", "b"), 403);
    assert_eq!(essayer("a", "a", &long), 413);
    assert_eq!(essayer("a", &long, "a"), 413);
    b.regler(|e| e.refus = Some("archivé".into()));
    assert_eq!(essayer("a", "a", "b"), 403);
    assert!(b.annonces().is_empty());
}

#[test]
fn texts_are_cut() {
    assert_eq!(couper(" ééé ", 2), "éé");
    assert_eq!(couper(" ééé ", 3), "ééé");
}
