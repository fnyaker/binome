//! Les flux livrés avec Binome : des points de départ à copier dans un projet.

use binome_core::modeles::identifiant;
use binome_langue::donnees::{self, Textes};
use serde_json::Value;

use crate::modele::{Flux, Noeud, Sorte};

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

/// `(flux, langue, catalogue)` (voir `docs/langues.md` § 5).
const TRADUCTIONS: [(&str, &str, &str); 17] = [
    (
        "ecrire-puis-critiquer",
        "en",
        include_str!("../livres/en/ecrire-puis-critiquer.json"),
    ),
    (
        "avis-croises",
        "en",
        include_str!("../livres/en/avis-croises.json"),
    ),
    (
        "tester-puis-corriger",
        "en",
        include_str!("../livres/en/tester-puis-corriger.json"),
    ),
    (
        "relire-les-reponses",
        "en",
        include_str!("../livres/en/relire-les-reponses.json"),
    ),
    (
        "relire-avant-push",
        "en",
        include_str!("../livres/en/relire-avant-push.json"),
    ),
    (
        "un-autre-regard",
        "en",
        include_str!("../livres/en/un-autre-regard.json"),
    ),
    (
        "point-du-matin",
        "en",
        include_str!("../livres/en/point-du-matin.json"),
    ),
    (
        "departager",
        "en",
        include_str!("../livres/en/departager.json"),
    ),
    (
        "juges-avant-de-finir",
        "en",
        include_str!("../livres/en/juges-avant-de-finir.json"),
    ),
    (
        "verifier-apres-un-commit",
        "en",
        include_str!("../livres/en/verifier-apres-un-commit.json"),
    ),
    (
        "compiler-puis-montrer",
        "en",
        include_str!("../livres/en/compiler-puis-montrer.json"),
    ),
    (
        "deployer-puis-demander-l-avis",
        "en",
        include_str!("../livres/en/deployer-puis-demander-l-avis.json"),
    ),
    ("debat", "en", include_str!("../livres/en/debat.json")),
    (
        "pre-mortem",
        "en",
        include_str!("../livres/en/pre-mortem.json"),
    ),
    (
        "retrospective",
        "en",
        include_str!("../livres/en/retrospective.json"),
    ),
    (
        "quiz-apres-un-commit",
        "en",
        include_str!("../livres/en/quiz-apres-un-commit.json"),
    ),
    (
        "recherche-approfondie",
        "en",
        include_str!("../livres/en/recherche-approfondie.json"),
    ),
];

/// Les flux livrés dans la langue de Binome, dans l'ordre où on les propose.
pub fn livres() -> Vec<(&'static str, Flux)> {
    livres_en(binome_langue::langue().code)
}

/// Les mêmes dans la langue `code`. L'id ne change pas.
pub fn livres_en(code: &str) -> Vec<(&'static str, Flux)> {
    LIVRES
        .iter()
        .filter_map(|(id, texte)| {
            let mut v: Value = serde_json::from_str(texte).ok()?;
            if let Some((.., json)) = TRADUCTIONS.iter().find(|(i, c, _)| i == id && *c == code) {
                traduire(&mut v, &donnees::catalogue(json));
            }
            Some((*id, Flux::lire(&v).ok()?))
        })
        .collect()
}

/// Traduit un flux. Le nom d'une étape la désigne aussi dans les gabarits
/// (« Camp A » : `{{ camp-a.sortie }}`) : ils suivent sa traduction.
fn traduire(flux: &mut Value, textes: &Textes) {
    let etapes: Vec<(String, String)> = flux["noeuds"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| {
            let nom = n["nom"].as_str()?;
            let traduit = textes.get(nom)?.as_str()?;
            Some((identifiant(nom), identifiant(traduit)))
        })
        .collect();
    donnees::traduire(flux, "", textes);
    renommer(flux, &etapes);
}

/// Dans chaque gabarit, l'étape prend son nouveau nom.
fn renommer(v: &mut Value, etapes: &[(String, String)]) {
    match v {
        Value::String(t) => {
            let mut morceaux = t.split("{{");
            let mut out = morceaux.next().unwrap_or_default().to_string();
            for m in morceaux {
                let dedans = m.trim_start();
                let fin = dedans
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                    .unwrap_or(dedans.len());
                let (etape, suite) = dedans.split_at(fin);
                let nom = etapes.iter().find(|(avant, _)| avant == etape);
                out.push_str("{{");
                out.push_str(&m[..m.len() - dedans.len()]);
                out.push_str(nom.map_or(etape, |(_, apres)| apres));
                out.push_str(suite);
            }
            *t = out;
        }
        Value::Array(l) => l.iter_mut().for_each(|x| renommer(x, etapes)),
        Value::Object(o) => o.values_mut().for_each(|x| renommer(x, etapes)),
        _ => {}
    }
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

/// Donne le premier d'`agents` aux étapes qui n'en nomment aucun.
pub fn confier_les_vides(flux: &mut Flux, agents: &[String]) {
    let Some(premier) = agents.first() else {
        return;
    };
    for n in &mut flux.noeuds {
        let vide = n.texte("agent").is_empty() && n.texte("harness").is_empty();
        if n.sorte == Sorte::Agent && vide {
            n.params.insert("agent".into(), premier.as_str().into());
        }
    }
}

/// Suit les agents qui ont changé de nom (ancien, nouveau) : une étape et un
/// départ nomment leur agent. Rend `true` si le flux a changé.
pub fn renommer_agents(flux: &mut Flux, noms: &[(String, String)]) -> bool {
    let nouveau = |vieux: &str| -> Option<Value> {
        let vieux = vieux.trim().to_lowercase();
        let (_, apres) = noms
            .iter()
            .find(|(a, _)| a.trim().to_lowercase() == vieux)?;
        Some(apres.as_str().into())
    };
    let mut change = false;
    for n in &mut flux.noeuds {
        if let Some(nom) = nouveau(n.texte("agent")) {
            n.params.insert("agent".into(), nom);
            change = true;
        }
        let Some(Value::Array(departs)) = n.params.get_mut("declencheurs") else {
            continue;
        };
        for d in departs {
            if let Some(nom) = d["agent"].as_str().and_then(nouveau) {
                d["agent"] = nom;
                change = true;
            }
        }
    }
    change
}

/// Les étapes qui n'ont plus d'agent dans le projet, par leur nom.
pub fn sans_agent(flux: &Flux, agents: &[String]) -> Vec<String> {
    let absente = |n: &&Noeud| {
        let agent = n.texte("agent").to_lowercase();
        n.sorte == Sorte::Agent
            && n.texte("harness").is_empty()
            && !agents.iter().any(|a| a.to_lowercase() == agent)
    };
    let noeuds = flux.noeuds.iter().filter(absente);
    noeuds.map(|n| n.nom.clone()).collect()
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
        let projet = Projet {
            agents: vec!["Assistant".into()],
            flux: vec![],
        };
        for code in ["fr", "en"] {
            let tous = livres_en(code);
            assert_eq!(tous.len(), LIVRES.len());
            for (id, mut flux) in tous {
                assert!(code != "fr" || flux.slug() == id);
                assert!(!flux.description.is_empty());
                assert!(!verifier(&flux, &projet).is_empty(), "il manque l'agent");
                confier(&mut flux, &["Assistant".into()]);
                assert_eq!(verifier(&flux, &projet), [], "{code} {id}");
            }
        }
        let noms =
            |l: Vec<(&str, Flux)>| -> Vec<String> { l.into_iter().map(|(_, f)| f.nom).collect() };
        assert_eq!(noms(livres()), noms(livres_en("fr")));
        assert_eq!(livres_en("en")[1].1.nom, "Two opinions");
    }

    #[test]
    fn every_shipped_text_has_its_translation() {
        let mut fautes = Vec::new();
        for (id, texte) in LIVRES {
            let v: Value = serde_json::from_str(texte).unwrap();
            for (_, langue, json) in TRADUCTIONS.iter().filter(|t| t.0 == id) {
                let fichier = format!("crates/binome-flux/livres/{langue}/{id}.json");
                let textes: Textes = serde_json::from_str(json).expect(&fichier);
                fautes.extend(donnees::fautes(&v, "", &[], &textes, &fichier));
            }
            assert!(TRADUCTIONS.iter().any(|t| t.0 == id), "{id}");
        }
        assert!(fautes.is_empty(), "{}", fautes.join("\n"));
    }

    #[test]
    fn templates_follow_the_name_of_their_step() {
        let mut v = json!({
            "nom": "Débat",
            "noeuds": [
                { "nom": "Camp A", "params": { "consigne": "Lis {{ camp-a.sortie }}" } },
                { "nom": "Fin", "params": { "valeur": "{{camp-a.sortie.x}} {{ entree.camp-a }} {{ fin }} {{ camp-ab }}" } }],
            "liens": [{ "de": "Camp A", "vers": "Fin" }]
        });
        let textes = json!({
            "Débat": "Debate", "Camp A": "Side A", "Lis {{ camp-a.sortie }}": "Read {{ camp-a.sortie }}"
        });
        traduire(&mut v, textes.as_object().unwrap());
        assert_eq!(
            v,
            json!({
                "nom": "Debate",
                "noeuds": [
                    { "nom": "Side A", "params": { "consigne": "Read {{ side-a.sortie }}" } },
                    { "nom": "Fin", "params": { "valeur": "{{side-a.sortie.x}} {{ entree.camp-a }} {{ fin }} {{ camp-ab }}" } }],
                "liens": [{ "de": "Side A", "vers": "Fin" }]
            })
        );
    }

    #[test]
    fn a_flow_follows_an_agent_that_changes_its_name() {
        let mut f = Flux::lire(&json!({ "nom": "f", "noeuds": [
            { "nom": "d", "sorte": "depart", "params": { "declencheurs": [
                { "genre": "fin_de_tour", "agent": "Zoé" }, { "genre": "commande" },
                { "genre": "fin_de_tour", "agent": "" }] } },
            { "nom": "a", "sorte": "agent", "params": { "agent": "zoé" } },
            { "nom": "b", "sorte": "agent", "params": { "agent": "Max" } },
            { "nom": "c", "sorte": "agent" }] }))
        .unwrap();
        let noms = |l: &[(&str, &str)]| -> Vec<(String, String)> {
            l.iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect()
        };
        let avant = f.clone();
        assert!(!renommer_agents(&mut f, &noms(&[("Léa", "Luc")])));
        assert_eq!(f, avant);
        // Deux agents échangent leurs noms : chacun garde ses étapes.
        assert!(renommer_agents(
            &mut f,
            &noms(&[("Zoé", "Max"), ("Max", "Zoé")])
        ));
        let agents: Vec<&str> = f.noeuds.iter().map(|n| n.texte("agent")).collect();
        assert_eq!(agents, ["", "Max", "Zoé", ""]);
        let departs = f.noeuds[0].params["declencheurs"].clone();
        assert_eq!(departs[0]["agent"], "Max");
        assert_eq!(departs[1], json!({ "genre": "commande" }));
        assert_eq!(departs[2]["agent"], "");
        // Un départ seul suffit à le changer.
        f.noeuds.truncate(1);
        assert!(renommer_agents(&mut f, &noms(&[("max", "Léa")])));
        assert_eq!(f.noeuds[0].params["declencheurs"][0]["agent"], "Léa");
    }

    #[test]
    fn only_a_step_without_any_agent_gets_the_first_one() {
        let mut f = Flux::lire(&json!({ "nom": "f", "noeuds": [
            { "nom": "a", "sorte": "agent", "params": { "agent": "Parti" } },
            { "nom": "b", "sorte": "agent", "params": { "harness": "opencode" } },
            { "nom": "c", "sorte": "agent" }, { "nom": "d", "sorte": "script" }] }))
        .unwrap();
        let agents = |f: &Flux| -> Vec<String> {
            f.noeuds.iter().map(|n| n.texte("agent").into()).collect()
        };
        confier_les_vides(&mut f, &[]);
        assert_eq!(agents(&f), ["Parti", "", "", ""]);
        confier_les_vides(&mut f, &["Zoé".into(), "Max".into()]);
        assert_eq!(agents(&f), ["Parti", "", "Zoé", ""]);
    }

    #[test]
    fn the_steps_without_an_agent_are_named() {
        let f = Flux::lire(&json!({ "nom": "f", "noeuds": [
            { "nom": "a", "sorte": "agent", "params": { "agent": "Zoé" } },
            { "nom": "b", "sorte": "agent", "params": { "harness": "opencode" } },
            { "nom": "c", "sorte": "agent" }, { "nom": "d", "sorte": "script" }] }))
        .unwrap();
        assert_eq!(sans_agent(&f, &["ZOÉ".into()]), ["c"]);
        assert_eq!(sans_agent(&f, &["Max".into()]), ["a", "c"]);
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
