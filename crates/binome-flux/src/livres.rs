//! Les flux livrés avec Binome : des points de départ à copier dans un projet.

use serde_json::Value;

use crate::modele::{Flux, Sorte};

/// Chaque flux livré : son id et son contenu.
const LIVRES: [(&str, &str); 17] = [
    (
        "ecrire-puis-critiquer",
        include_str!("../livres/ecrire-puis-critiquer.json"),
    ),
    ("avis-croises", include_str!("../livres/avis-croises.json")),
    // Chercher sur le web (voir `docs/recherche.md`).
    (
        "recherche-approfondie",
        include_str!("../livres/recherche-approfondie.json"),
    ),
    (
        "tester-puis-corriger",
        include_str!("../livres/tester-puis-corriger.json"),
    ),
    (
        "relire-les-reponses",
        include_str!("../livres/relire-les-reponses.json"),
    ),
    (
        "relire-avant-push",
        include_str!("../livres/relire-avant-push.json"),
    ),
    (
        "un-autre-regard",
        include_str!("../livres/un-autre-regard.json"),
    ),
    (
        "point-du-matin",
        include_str!("../livres/point-du-matin.json"),
    ),
    ("departager", include_str!("../livres/departager.json")),
    (
        "juges-avant-de-finir",
        include_str!("../livres/juges-avant-de-finir.json"),
    ),
    (
        "verifier-apres-un-commit",
        include_str!("../livres/verifier-apres-un-commit.json"),
    ),
    (
        "compiler-puis-montrer",
        include_str!("../livres/compiler-puis-montrer.json"),
    ),
    (
        "deployer-puis-demander-l-avis",
        include_str!("../livres/deployer-puis-demander-l-avis.json"),
    ),
    // Apprendre, l'humain en juge (voir `docs/apprentissage.md`).
    ("debat", include_str!("../livres/debat.json")),
    ("pre-mortem", include_str!("../livres/pre-mortem.json")),
    (
        "retrospective",
        include_str!("../livres/retrospective.json"),
    ),
    (
        "quiz-apres-un-commit",
        include_str!("../livres/quiz-apres-un-commit.json"),
    ),
];

/// Les flux livrés, dans l'ordre où on les propose.
pub fn livres() -> Vec<(&'static str, Flux)> {
    LIVRES
        .iter()
        .filter_map(|(id, texte)| {
            let v: Value = serde_json::from_str(texte).ok()?;
            Some((*id, Flux::lire(&v).ok()?))
        })
        .collect()
}

/// Un flux copié marche tout de suite : une étape sans agent, ou dont l'agent
/// n'est pas dans le projet, reçoit le premier d'`agents`.
pub fn confier(flux: &mut Flux, agents: &[String]) {
    let Some(premier) = agents.first() else {
        return;
    };
    for n in &mut flux.noeuds {
        let agent = n.texte("agent").to_lowercase();
        let connu = agents.iter().any(|a| a.to_lowercase() == agent);
        if n.sorte == Sorte::Agent && n.texte("harness").is_empty() && !connu {
            n.params.insert("agent".into(), premier.as_str().into());
        }
    }
}

/// Retire ce qui ne vaut que dans son projet : les éléments du canevas que des
/// étapes lisent ou écrivent, et les déclencheurs qui en suivent un.
pub fn detacher(flux: &mut Flux) {
    for n in &mut flux.noeuds {
        // Un gabarit se remplit pendant l'exécution : il reste.
        if !n.texte("element").contains("{{") {
            n.params.remove("element");
        }
        if let Some(Value::Array(l)) = n.params.get_mut("declencheurs") {
            l.retain(|d| d["genre"] != "element");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verifier::{Projet, verifier};
    use serde_json::json;

    #[test]
    fn every_shipped_flow_works_once_given_an_agent() {
        let tous = livres();
        assert_eq!(tous.len(), LIVRES.len());
        let projet = Projet {
            agents: vec!["Assistant".into()],
            flux: vec![],
        };
        for (id, mut flux) in tous {
            assert_eq!(flux.slug(), id);
            assert!(!flux.description.is_empty());
            assert!(!verifier(&flux, &projet).is_empty(), "il manque l'agent");
            confier(&mut flux, &["Assistant".into()]);
            assert_eq!(verifier(&flux, &projet), [], "{id}");
        }
    }

    #[test]
    fn an_agent_of_the_project_is_kept() {
        let mut f = Flux::lire(&json!({ "nom": "f", "noeuds": [
            { "nom": "a", "sorte": "agent", "params": { "agent": "Zoé" } },
            { "nom": "b", "sorte": "agent", "params": { "harness": "opencode" } },
            { "nom": "c", "sorte": "agent" }, { "nom": "d", "sorte": "script" }] }))
        .unwrap();
        let agents = |f: &Flux| -> Vec<String> {
            f.noeuds.iter().map(|n| n.texte("agent").into()).collect()
        };
        confier(&mut f, &[]);
        assert_eq!(agents(&f), ["Zoé", "", "", ""]);
        confier(&mut f, &["Assistant".into(), "ZOÉ".into()]);
        assert_eq!(agents(&f), ["Zoé", "", "Assistant", ""]);
        // Copié dans un projet sans Zoé.
        confier(&mut f, &["Léo".into(), "assistant".into()]);
        assert_eq!(agents(&f), ["Léo", "", "Assistant", ""]);
    }

    #[test]
    fn a_flow_leaves_what_belongs_to_its_project() {
        let mut f = Flux::lire(&json!({ "nom": "f", "noeuds": [
            { "nom": "d", "sorte": "depart", "params": { "declencheurs": [
                { "genre": "element", "element": "e1" }, { "genre": "commande" }] } },
            { "nom": "a", "sorte": "lire", "params": { "element": "e1" } },
            { "nom": "b", "sorte": "lire", "params": { "element": "{{ entree.element }}" } },
            { "nom": "c", "sorte": "afficher", "params": { "element": "e1", "texte": "x" } }] }))
        .unwrap();
        detacher(&mut f);
        let params: Vec<Value> = f.noeuds.iter().map(|n| json!(n.params)).collect();
        assert_eq!(
            params,
            [
                json!({ "declencheurs": [{ "genre": "commande" }] }),
                json!({}),
                json!({ "element": "{{ entree.element }}" }),
                json!({ "texte": "x" }),
            ]
        );
    }
}
