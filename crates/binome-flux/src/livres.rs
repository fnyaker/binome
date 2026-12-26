//! Les flux livrés avec Binome : des points de départ à copier dans un projet.

use serde_json::Value;

use crate::modele::{Flux, Sorte};

/// Chaque flux livré : son id et son contenu.
const LIVRES: [(&str, &str); 10] = [
    (
        "ecrire-puis-critiquer",
        include_str!("../livres/ecrire-puis-critiquer.json"),
    ),
    ("avis-croises", include_str!("../livres/avis-croises.json")),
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

/// Donne l'agent `agent` aux étapes qui n'en ont pas : un flux copié marche
/// tout de suite.
pub fn confier(flux: &mut Flux, agent: &str) {
    for n in &mut flux.noeuds {
        if n.sorte == Sorte::Agent && n.texte("agent").is_empty() && n.texte("harness").is_empty() {
            n.params.insert("agent".into(), agent.into());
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
            confier(&mut flux, "Assistant");
            assert_eq!(verifier(&flux, &projet), [], "{id}");
        }
    }

    #[test]
    fn a_chosen_agent_is_kept() {
        let mut f = Flux::lire(&json!({ "nom": "f", "noeuds": [
            { "nom": "a", "sorte": "agent", "params": { "agent": "Zoé" } },
            { "nom": "b", "sorte": "agent", "params": { "harness": "opencode" } },
            { "nom": "c", "sorte": "agent" }, { "nom": "d", "sorte": "script" }] }))
        .unwrap();
        confier(&mut f, "Assistant");
        let agents: Vec<&str> = f.noeuds.iter().map(|n| n.texte("agent")).collect();
        assert_eq!(agents, ["Zoé", "", "Assistant", ""]);
    }
}
