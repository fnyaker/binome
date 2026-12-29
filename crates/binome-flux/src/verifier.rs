//! Vérifier un flux avant de le lancer : ce qui l'empêche de marcher, et ce
//! qui surprendrait. Chaque problème dit l'étape et le réglage en cause.

use std::collections::BTreeSet;

use binome_core::recettes::est_nom;
use binome_langue::tr;
use serde::Serialize;
use serde_json::Value;

use crate::modele::{Champ, ERREUR, Flux, Noeud, RUST, SORTIE, Sorte, Type};
use crate::{condition, declencheurs, gabarit, marche, recettes};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Probleme {
    /// L'étape en cause ; absente : le flux entier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub noeud: Option<String>,
    /// Le réglage en cause.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub champ: Option<&'static str>,
    pub texte: String,
    /// `false` : un simple avis, le flux peut partir.
    pub grave: bool,
}

/// Ce que le projet offre, pour dire ce qui n'existe pas. Vide : pas vérifié.
#[derive(Debug, Clone, Default)]
pub struct Projet {
    pub agents: Vec<String>,
    pub flux: Vec<String>,
}

struct Avis<'a> {
    flux: &'a Flux,
    out: Vec<Probleme>,
}

impl Avis<'_> {
    fn dire(
        &mut self,
        n: Option<&Noeud>,
        champ: Option<&'static str>,
        grave: bool,
        texte: impl Into<String>,
    ) {
        self.out.push(Probleme {
            noeud: n.map(|n| n.id.clone()),
            champ,
            texte: texte.into(),
            grave,
        });
    }

    fn erreur(&mut self, n: &Noeud, champ: &'static str, texte: impl Into<String>) {
        self.dire(Some(n), Some(champ), true, texte);
    }
}

/// Tous les problèmes du flux, les graves d'abord.
pub fn verifier(flux: &Flux, projet: &Projet) -> Vec<Probleme> {
    let mut a = Avis {
        flux,
        out: Vec::new(),
    };
    a.graphe();
    for n in &flux.noeuds {
        a.nom(n);
        a.reglages(n, projet);
        a.gabarits(n);
    }
    a.out.sort_by_key(|p| !p.grave);
    a.out
}

/// Les seuls problèmes qui empêchent de lancer, en une phrase chacun.
pub fn bloquants(flux: &Flux, projet: &Projet) -> Vec<String> {
    verifier(flux, projet)
        .into_iter()
        .filter(|p| p.grave)
        .map(|p| match p.noeud.and_then(|id| flux.noeud(&id)) {
            Some(n) if !n.nom.is_empty() => format!("« {} » : {}", n.nom, p.texte),
            _ => p.texte,
        })
        .collect()
}

impl Avis<'_> {
    fn graphe(&mut self) {
        let flux = self.flux;
        let departs: Vec<&Noeud> = flux
            .noeuds
            .iter()
            .filter(|n| n.sorte == Sorte::Depart)
            .collect();
        let Some(depart) = departs.first() else {
            return self.dire(None, None, true, tr!("Il manque l'étape de départ."));
        };
        for n in &departs[1..] {
            self.dire(
                Some(n),
                None,
                true,
                tr!("Un flux n'a qu'une étape de départ."),
            );
        }
        if flux.arrivants(&depart.id).next().is_some() {
            self.dire(
                Some(depart),
                None,
                true,
                tr!("Aucun lien ne peut revenir au départ."),
            );
        }
        if flux.partants(&depart.id).next().is_none() {
            self.dire(
                Some(depart),
                None,
                true,
                tr!("Relie le départ à une première étape."),
            );
        }
        if let Some(l) = marche::cercle(flux) {
            let nom = |id: &str| flux.noeud(id).map_or(String::new(), |n| n.nom.clone());
            let texte = tr!(
                "Le lien de « {} » vers « {} » tourne en rond : passe par une étape « Boucle ».",
                nom(&l.de),
                nom(&l.vers)
            );
            self.dire(flux.noeud(&l.de), None, true, texte);
        }
        let mut vus = BTreeSet::new();
        let mut pile = vec![depart.id.as_str()];
        while let Some(id) = pile.pop() {
            if vus.insert(id) {
                pile.extend(flux.partants(id).map(|l| l.vers.as_str()));
            }
        }
        for n in &flux.noeuds {
            if !vus.contains(n.id.as_str()) && n.sorte != Sorte::Depart {
                self.dire(
                    Some(n),
                    None,
                    false,
                    tr!("Rien ne mène à cette étape : elle ne s'exécutera pas."),
                );
            }
        }
    }

    fn nom(&mut self, n: &Noeud) {
        let slug = n.slug();
        if slug.is_empty() {
            return self.dire(
                Some(n),
                Some("nom"),
                true,
                tr!("Donne un nom à cette étape."),
            );
        }
        if [gabarit::ENTREE, gabarit::PRECEDENT].contains(&slug.as_str()) {
            return self.dire(
                Some(n),
                Some("nom"),
                true,
                tr!(
                    "« {} » a déjà un sens dans un flux : choisis un autre nom.",
                    n.nom
                ),
            );
        }
        if self
            .flux
            .nomme(&n.nom)
            .is_some_and(|autre| autre.id != n.id)
        {
            self.dire(
                Some(n),
                Some("nom"),
                true,
                tr!("Une autre étape s'appelle déjà « {} ».", n.nom),
            );
        }
    }

    fn requis(&mut self, n: &Noeud, champ: &'static str, texte: &str) {
        let vide = match n.params.get(champ) {
            None | Some(Value::Null) => true,
            Some(Value::String(t)) => t.trim().is_empty(),
            _ => false,
        };
        if vide {
            self.erreur(n, champ, texte);
        }
    }

    fn reglages(&mut self, n: &Noeud, projet: &Projet) {
        self.champs(n);
        match n.sorte {
            Sorte::Depart => {
                for d in declencheurs::lire(self.flux) {
                    if let Err(e) = d {
                        self.erreur(n, "declencheurs", e);
                    }
                }
            }
            Sorte::Agent => {
                self.requis(n, "consigne", tr!("Écris ce que l'agent doit faire."));
                let agent = n.texte("agent");
                if agent.is_empty() && n.texte("harness").is_empty() {
                    self.erreur(
                        n,
                        "agent",
                        tr!("Choisis un agent du projet, ou un agent jetable et son programme."),
                    );
                }
                let connu = |a: &String| a.to_lowercase() == agent.to_lowercase();
                if !agent.is_empty()
                    && !projet.agents.is_empty()
                    && !projet.agents.iter().any(connu)
                {
                    self.erreur(n, "agent", tr!("Le projet n'a pas d'agent « {agent} »."));
                }
                if agent.is_empty() && !n.texte("role").is_empty() {
                    self.erreur(
                        n,
                        "role",
                        tr!("Un rôle se donne à un agent du projet : choisis-en un."),
                    );
                }
            }
            Sorte::Modele => {
                self.requis(n, "texte", tr!("Écris ce que le modèle doit lire."));
                if n.texte("serveur").is_empty() && n.texte("harness").is_empty() {
                    self.erreur(n, "modele", tr!("Choisis un modèle."));
                }
            }
            Sorte::Script => {
                let langage = n.texte("langage");
                if [recettes::IMAGE, recettes::SERVICES].contains(&langage) {
                    if let Err(e) = recettes::une(n.texte("code")) {
                        self.erreur(n, "code", e);
                    }
                    return;
                }
                self.requis(n, "code", tr!("Écris le script."));
                if langage == recettes::LANGAGE {
                    if let Err(e) = recettes::lire(n.texte("code")) {
                        self.erreur(n, "code", e);
                    }
                } else if !["", "shell", "python", "javascript", RUST].contains(&langage) {
                    self.erreur(n, "langage", tr!("Langage inconnu : « {langage} ». Possibles : shell, python, javascript, rust, recette, image, services."));
                }
            }
            Sorte::Afficher => self.requis(n, "texte", tr!("Écris ce qu'il faut afficher.")),
            Sorte::Lire => {
                let donnes = ["element", "document", "fichier"].map(|c| !n.texte(c).is_empty());
                if donnes.iter().filter(|d| **d).count() != 1 {
                    self.erreur(n, "element", tr!("Choisis ce qu'il faut lire : un élément du canevas, un document ou un fichier."));
                }
            }
            Sorte::Publier => {
                self.requis(n, "sujet", tr!("Choisis le sujet de l'événement."));
            }
            Sorte::Saisie => {
                if n.champs().is_empty() {
                    self.erreur(n, "champs", tr!("Ajoute au moins un champ à remplir."));
                }
            }
            Sorte::Validation => {
                self.requis(n, "texte", tr!("Écris ce que tu dois accepter ou refuser."));
                let apercu = n.texte("apercu");
                if !apercu.is_empty() && !apercu.contains("{{") && !est_nom(apercu) {
                    self.erreur(
                        n,
                        "apercu",
                        tr!("« {apercu} » n'est pas un nom de recette, comme « montrer »."),
                    );
                }
            }
            Sorte::Condition => {
                self.tests(n);
                if n.liste("tests").is_empty() {
                    self.erreur(n, "tests", tr!("Ajoute au moins un test."));
                }
            }
            Sorte::Boucle => {
                self.tests(n);
                let corps = marche::corps(self.flux, &n.id);
                if corps.is_empty() {
                    self.dire(
                        Some(n),
                        None,
                        true,
                        tr!("Relie la sortie « encore » à ce qu'il faut répéter."),
                    );
                } else if !self.flux.arrivants(&n.id).any(|l| corps.contains(&l.de)) {
                    self.dire(Some(n), None, false, tr!("Rien ne revient à la boucle : elle ne fera qu'un tour. Relie la dernière étape du tour à la boucle."));
                }
            }
            Sorte::SousFlux => {
                self.requis(n, "flux", tr!("Choisis le flux à lancer."));
                let nom = n.texte("flux");
                let pareil = |a: &str| {
                    binome_core::modeles::identifiant(a) == binome_core::modeles::identifiant(nom)
                };
                if !nom.is_empty() {
                    if pareil(&self.flux.nom) {
                        self.erreur(n, "flux", tr!("Un flux ne peut pas se lancer lui-même."));
                    } else if !projet.flux.is_empty() && !projet.flux.iter().any(|f| pareil(f)) {
                        self.erreur(n, "flux", tr!("Le projet n'a pas de flux « {nom} »."));
                    }
                }
            }
            Sorte::Reunir | Sorte::Resultat => {}
        }
    }

    fn champs(&mut self, n: &Noeud) {
        let mut noms = BTreeSet::new();
        for v in n.liste("champs") {
            let Ok(c) = serde_json::from_value::<Champ>(v.clone()) else {
                self.erreur(n, "champs", tr!("Un champ est mal écrit : il faut nom, type (texte, texte_long, nombre, case, choix, liste, json), aide, facultatif et choix."));
                continue;
            };
            let bon = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
            if c.nom.is_empty() || !c.nom.chars().all(bon) {
                self.erreur(n, "champs", tr!("Le nom de champ « {} » doit être fait de lettres, de chiffres et de « _ ».", c.nom));
            } else if !noms.insert(c.nom.clone()) {
                self.erreur(n, "champs", tr!("Deux champs s'appellent « {} ».", c.nom));
            }
            if c.sorte == Type::Choix && c.choix.iter().all(|c| c.trim().is_empty()) {
                self.erreur(n, "champs", tr!("Le champ « {} » n'a aucun choix.", c.nom));
            }
        }
    }

    fn tests(&mut self, n: &Noeud) {
        match condition::lire(n.liste("tests")) {
            Err(e) => self.erreur(n, "tests", e),
            Ok(tests) => {
                if tests
                    .iter()
                    .any(|t| t.test.attend() && gabarit::en_texte(&t.attendu).trim().is_empty())
                {
                    self.erreur(n, "tests", tr!("Il manque la valeur à comparer."));
                }
            }
        }
    }

    /// Les valeurs citées existent-elles, et viennent-elles d'avant ?
    fn gabarits(&mut self, n: &Noeud) {
        // Le code d'un script n'est pas un gabarit : il lit son entrée.
        for (cle, v) in n.params.iter().filter(|(c, _)| *c != "code") {
            let champ = n.sorte.parametres().iter().find(|p| *p == cle).copied();
            let citations = match gabarit::citations(v) {
                Ok(c) => c,
                Err(e) => {
                    self.dire(Some(n), champ, true, e);
                    continue;
                }
            };
            for c in citations {
                if let Some((grave, texte)) = self.citation(n, &c) {
                    self.dire(Some(n), champ, grave, texte);
                }
            }
        }
    }

    fn citation(&self, n: &Noeud, chemin: &[String]) -> Option<(bool, String)> {
        let cite = format!("{{{{ {} }}}}", chemin.join("."));
        let premier = binome_core::modeles::identifiant(&chemin[0]);
        if premier == gabarit::PRECEDENT {
            return None;
        }
        if premier == gabarit::ENTREE {
            let champ = chemin.get(1)?;
            let declare = self.flux.entree().iter().any(|c| c.nom == *champ);
            let apporte = declencheurs::du_flux(self.flux)
                .iter()
                .any(|d| d.apporte().contains(&champ.as_str()));
            return (!declare && !apporte && champ != "declencheur").then(|| {
                (
                    false,
                    tr!("{cite} : le départ ne demande pas « {champ} », la valeur sera vide."),
                )
            });
        }
        let Some(source) = self.flux.nomme(&chemin[0]) else {
            return Some((
                true,
                tr!("{cite} : aucune étape ne s'appelle « {} ».", chemin[0]),
            ));
        };
        match chemin.get(1).map(String::as_str) {
            Some(SORTIE) => {}
            Some(ERREUR) => return None,
            _ => {
                return Some((
                    true,
                    tr!(
                        "{cite} : écris « {}.sortie » (ou « {}.erreur »).",
                        chemin[0],
                        chemin[0]
                    ),
                ));
            }
        }
        // Dans une boucle, une étape vient aussi avant elle-même.
        if !self.precede(&source.id, &n.id) {
            return Some((
                false,
                tr!(
                    "{cite} : « {} » ne s'exécute pas avant cette étape, la valeur sera vide.",
                    source.nom
                ),
            ));
        }
        let champs = source.champs();
        let voulu = chemin.get(2)?;
        (!champs.is_empty() && !champs.iter().any(|c| c.nom == *voulu)).then(|| {
            (
                false,
                tr!("{cite} : « {} » ne donne pas « {voulu} ».", source.nom),
            )
        })
    }

    fn precede(&self, avant: &str, apres: &str) -> bool {
        let mut vus = BTreeSet::new();
        let mut pile = vec![avant];
        while let Some(id) = pile.pop() {
            for l in self.flux.partants(id) {
                if l.vers == apres {
                    return true;
                }
                if vus.insert(l.vers.as_str()) {
                    pile.push(&l.vers);
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn projet() -> Projet {
        Projet {
            agents: vec!["Critique".into()],
            flux: vec!["Autre".into()],
        }
    }

    fn dits(v: Value) -> Vec<String> {
        let f = Flux::lire(&v).unwrap();
        verifier(&f, &projet())
            .into_iter()
            .map(|p| {
                let nom = p
                    .noeud
                    .and_then(|id| Some(f.noeud(&id)?.nom.clone()))
                    .unwrap_or_default();
                let g = if p.grave { "" } else { "avis " };
                format!("{g}{nom}/{} : {}", p.champ.unwrap_or(""), p.texte)
            })
            .collect()
    }

    /// Un flux « d → e → z » dont `e` est l'étape donnée.
    fn avec(e: Value) -> Vec<String> {
        let mut e = e;
        e["nom"] = json!("e");
        dits(json!({ "nom": "f", "liens": [{ "de": "d", "vers": "e" }],
            "noeuds": [{ "nom": "d", "sorte": "depart", "params": {
                "champs": [{ "nom": "x" }], "declencheurs": [{ "genre": "avant_push" }] } }, e] }))
    }

    #[test]
    fn a_good_flow_has_no_problem() {
        assert_eq!(
            dits(json!({ "nom": "f",
                "noeuds": [
                    { "nom": "d", "sorte": "depart", "params": { "champs": [{ "nom": "x" }] } },
                    { "nom": "b", "sorte": "boucle", "params": { "tours": 3, "tests": [
                        { "valeur": "{{ j.sortie.ok }}", "test": "est_vrai" }] } },
                    { "nom": "a", "sorte": "agent", "params": { "agent": "critique",
                        "consigne": "{{ entree.x }} {{ precedent }} {{ j.sortie.ok }} {{ j.erreur }} {{ entree.declencheur }}" } },
                    { "nom": "j", "sorte": "modele", "params": { "serveur": "s", "modele": "m", "texte": "{{ a.sortie }}",
                        "champs": [{ "nom": "ok", "type": "case" }] } },
                    { "nom": "s", "sorte": "sous_flux", "params": { "flux": "autre" } },
                    { "nom": "z", "sorte": "resultat", "params": { "valeur": "{{ a.sortie.nimporte }}" } }
                ],
                "liens": [
                    { "de": "d", "vers": "b" }, { "de": "b", "vers": "a" }, { "de": "a", "vers": "j" },
                    { "de": "j", "vers": "b" }, { "de": "b", "sortie": "fini", "vers": "s" }, { "de": "s", "vers": "z" }
                ] })),
            [""; 0]
        );
    }

    #[test]
    fn the_shape_of_the_flow_is_checked() {
        assert_eq!(
            dits(json!({ "nom": "f" })),
            ["/ : Il manque l'étape de départ."]
        );
        assert_eq!(
            dits(json!({ "nom": "f",
                "noeuds": [{ "nom": "d", "sorte": "depart" }, { "nom": "e", "sorte": "depart" },
                    { "nom": "r", "sorte": "reunir" }, { "nom": "s", "sorte": "reunir" }],
                "liens": [{ "de": "r", "vers": "s" }, { "de": "s", "vers": "r" }, { "de": "s", "vers": "d" }] })),
            [
                "e/ : Un flux n'a qu'une étape de départ.",
                "d/ : Aucun lien ne peut revenir au départ.",
                "d/ : Relie le départ à une première étape.",
                "r/ : Le lien de « r » vers « s » tourne en rond : passe par une étape « Boucle ».",
                "avis r/ : Rien ne mène à cette étape : elle ne s'exécutera pas.",
                "avis s/ : Rien ne mène à cette étape : elle ne s'exécutera pas.",
            ]
        );
    }

    #[test]
    fn names_are_given_once_and_not_reserved() {
        let noms = |a: &str, b: &str| {
            dits(
                json!({ "nom": "f", "liens": [{ "de": "d", "vers": "i1" }, { "de": "d", "vers": "i2" }],
                "noeuds": [{ "nom": "d", "sorte": "depart" }, { "id": "i1", "nom": a, "sorte": "reunir" },
                    { "id": "i2", "nom": b, "sorte": "reunir" }] }),
            )
        };
        assert_eq!(noms("a", "b"), [""; 0]);
        assert_eq!(noms("a", "?"), ["?/nom : Donne un nom à cette étape."]);
        assert_eq!(
            noms("L'été", "l ete"),
            ["l ete/nom : Une autre étape s'appelle déjà « l ete »."]
        );
        assert_eq!(
            noms("Entrée", "b"),
            ["Entrée/nom : « Entrée » a déjà un sens dans un flux : choisis un autre nom."]
        );
        assert_eq!(noms("a", "precedent").len(), 1);
    }

    #[test]
    fn each_kind_says_what_it_lacks() {
        for (e, dit) in [
            (
                json!({ "sorte": "agent", "params": { "agent": "Critique" } }),
                "e/consigne : Écris ce que l'agent doit faire.",
            ),
            (
                json!({ "sorte": "agent", "params": { "consigne": "x" } }),
                "e/agent : Choisis un agent du projet, ou un agent jetable et son programme.",
            ),
            (
                json!({ "sorte": "agent", "params": { "consigne": "x", "agent": "Zoé" } }),
                "e/agent : Le projet n'a pas d'agent « Zoé ».",
            ),
            (
                json!({ "sorte": "agent", "params": { "consigne": "x", "harness": "opencode", "role": "Chercheur" } }),
                "e/role : Un rôle se donne à un agent du projet : choisis-en un.",
            ),
            (
                json!({ "sorte": "modele", "params": { "texte": "x" } }),
                "e/modele : Choisis un modèle.",
            ),
            (
                json!({ "sorte": "modele", "params": { "serveur": "x" } }),
                "e/texte : Écris ce que le modèle doit lire.",
            ),
            (
                json!({ "sorte": "script", "params": { "code": " " } }),
                "e/code : Écris le script.",
            ),
            (
                json!({ "sorte": "script", "params": { "code": "x", "langage": "cobol" } }),
                "e/langage : Langage inconnu : « cobol ». Possibles : shell, python, javascript, rust, recette, image, services.",
            ),
            (
                json!({ "sorte": "script", "params": { "code": "a\nb", "langage": "services" } }),
                "e/code : Une seule recette de services à la fois.",
            ),
            (
                json!({ "sorte": "validation", "params": { "texte": "Bon ?", "apercu": "La page" } }),
                "e/apercu : « La page » n'est pas un nom de recette, comme « montrer ».",
            ),
            (
                json!({ "sorte": "script", "params": { "code": "deployer", "langage": "recette" } }),
                "e/code : « deployer » publie le projet : elle ne se lance pas depuis un flux.",
            ),
            (
                json!({ "sorte": "afficher" }),
                "e/texte : Écris ce qu'il faut afficher.",
            ),
            (
                json!({ "sorte": "lire" }),
                "e/element : Choisis ce qu'il faut lire : un élément du canevas, un document ou un fichier.",
            ),
            (
                json!({ "sorte": "lire", "params": { "element": "a", "fichier": "b" } }),
                "e/element : Choisis ce qu'il faut lire : un élément du canevas, un document ou un fichier.",
            ),
            (
                json!({ "sorte": "publier" }),
                "e/sujet : Choisis le sujet de l'événement.",
            ),
            (
                json!({ "sorte": "saisie" }),
                "e/champs : Ajoute au moins un champ à remplir.",
            ),
            (
                json!({ "sorte": "validation", "params": { "texte": null } }),
                "e/texte : Écris ce que tu dois accepter ou refuser.",
            ),
            (
                json!({ "sorte": "condition" }),
                "e/tests : Ajoute au moins un test.",
            ),
            (
                json!({ "sorte": "condition", "params": { "tests": [{ "test": "est", "attendu": " " }] } }),
                "e/tests : Il manque la valeur à comparer.",
            ),
            (
                json!({ "sorte": "boucle" }),
                "e/ : Relie la sortie « encore » à ce qu'il faut répéter.",
            ),
            (
                json!({ "sorte": "sous_flux" }),
                "e/flux : Choisis le flux à lancer.",
            ),
            (
                json!({ "sorte": "sous_flux", "params": { "flux": "F" } }),
                "e/flux : Un flux ne peut pas se lancer lui-même.",
            ),
            (
                json!({ "sorte": "sous_flux", "params": { "flux": "rien" } }),
                "e/flux : Le projet n'a pas de flux « rien ».",
            ),
        ] {
            assert_eq!(avec(e), [dit]);
        }
        for bon in [
            json!({ "sorte": "agent", "params": { "consigne": "x", "harness": "opencode" } }),
            json!({ "sorte": "agent", "params": { "consigne": "x", "agent": "Critique", "role": "Chercheur" } }),
            json!({ "sorte": "modele", "params": { "texte": "x", "harness": "opencode" } }),
            json!({ "sorte": "script", "params": { "code": "echo '{{'", "langage": "shell" } }),
            json!({ "sorte": "script", "params": { "code": "tester?", "langage": "recette" } }),
            json!({ "sorte": "script", "params": { "langage": "image" } }),
            json!({ "sorte": "script", "params": { "code": "boutique", "langage": "services" } }),
            json!({ "sorte": "validation", "params": { "texte": "Bon ?", "apercu": "montrer" } }),
            json!({ "sorte": "validation", "params": { "texte": "Bon ?", "apercu": "{{ entree.x }}" } }),
            json!({ "sorte": "script", "params": { "code": "fn main() {}", "langage": "rust", "crates": ["glam"] } }),
            json!({ "sorte": "lire", "params": { "document": "x" } }),
            json!({ "sorte": "condition", "params": { "tests": [{ "test": "est_vide" }] } }),
        ] {
            assert_eq!(avec(bon), [""; 0]);
        }
        let e = avec(json!({ "sorte": "condition", "params": { "tests": [{}] } }));
        assert!(
            e[0].starts_with("e/tests : Le test 1 est mal écrit"),
            "{e:?}"
        );
    }

    #[test]
    fn a_loop_that_never_comes_back_is_told() {
        let e = dits(json!({ "nom": "f",
            "noeuds": [{ "nom": "d", "sorte": "depart" }, { "nom": "b", "sorte": "boucle" }, { "nom": "x", "sorte": "reunir" }],
            "liens": [{ "de": "d", "vers": "b" }, { "de": "b", "vers": "x" }] }));
        assert!(
            e.len() == 1 && e[0].starts_with("avis b/ : Rien ne revient à la boucle"),
            "{e:?}"
        );
    }

    #[test]
    fn unknown_names_are_not_checked_without_a_project() {
        let f = Flux::lire(&json!({ "nom": "f", "liens": [{ "de": "d", "vers": "a" }, { "de": "a", "vers": "s" }], "noeuds": [
            { "nom": "d", "sorte": "depart" },
            { "nom": "a", "sorte": "agent", "params": { "agent": "Zoé", "consigne": "x" } },
            { "nom": "s", "sorte": "sous_flux", "params": { "flux": "rien" } }] })).unwrap();
        assert_eq!(verifier(&f, &Projet::default()), []);
        assert_eq!(
            bloquants(&f, &projet()),
            [
                "« a » : Le projet n'a pas d'agent « Zoé ».",
                "« s » : Le projet n'a pas de flux « rien »."
            ]
        );
        let mut sans_nom = f.clone();
        sans_nom.noeuds[1].nom.clear();
        let l = bloquants(&sans_nom, &projet());
        assert!(l.iter().all(|t| !t.contains("«  »")), "{l:?}");
        assert_eq!(
            bloquants(&Flux::default(), &projet()),
            ["Il manque l'étape de départ."]
        );
    }

    #[test]
    fn triggers_and_fields_are_checked() {
        let e = dits(
            json!({ "nom": "f", "liens": [{ "de": "d", "vers": "e" }], "noeuds": [
            { "nom": "d", "sorte": "depart", "params": { "declencheurs": [{ "genre": "minuteur" }, { "genre": "outil" }] } },
            { "nom": "e", "sorte": "saisie", "params": { "champs": [
                { "nom": "a b" }, { "nom": "" }, { "nom": "n°1" }, { "nom": "é_1-x" }, { "nom": "é_1-x" },
                { "nom": "c", "type": "choix", "choix": [" "] }, { "x": 1 }] } }] }),
        );
        assert_eq!(e.len(), 7, "{e:#?}");
        assert!(e[0].starts_with("d/declencheurs : Un minuteur a besoin"));
        assert!(e[1].starts_with("e/champs : Le nom de champ « a b »"));
        assert_eq!(e[4], "e/champs : Deux champs s'appellent « é_1-x ».");
        assert_eq!(e[5], "e/champs : Le champ « c » n'a aucun choix.");
        assert!(e[6].starts_with("e/champs : Un champ est mal écrit"));
    }

    #[test]
    fn cited_values_must_exist_and_come_before() {
        let cite = |t: &str| {
            dits(json!({ "nom": "f",
                "noeuds": [
                    { "nom": "d", "sorte": "depart", "params": { "champs": [{ "nom": "x" }], "declencheurs": [{ "genre": "avant_push" }] } },
                    { "nom": "j", "sorte": "saisie", "params": { "champs": [{ "nom": "ok" }] } },
                    { "nom": "e", "sorte": "afficher", "params": { "texte": t } },
                    { "nom": "p", "sorte": "reunir" }],
                "liens": [{ "de": "d", "vers": "j" }, { "de": "j", "vers": "e" }, { "de": "e", "vers": "p" }] }))
        };
        for bon in [
            "{{ entree }}",
            "{{ entree.x }}",
            "{{ entree.branche }}",
            "{{ J.sortie }}",
            "{{ j.sortie.ok }}",
            "{{ d.sortie.x }}",
        ] {
            assert_eq!(cite(bon), [""; 0], "{bon}");
        }
        for (t, dit) in [
            (
                "{{ x",
                "e/texte : Des accolades « {{ » ne sont pas refermées.",
            ),
            (
                "{{ k.sortie }}",
                "e/texte : {{ k.sortie }} : aucune étape ne s'appelle « k ».",
            ),
            (
                "{{ j }}",
                "e/texte : {{ j }} : écris « j.sortie » (ou « j.erreur »).",
            ),
            (
                "{{ j.ok }}",
                "e/texte : {{ j.ok }} : écris « j.sortie » (ou « j.erreur »).",
            ),
            (
                "{{ entree.y }}",
                "avis e/texte : {{ entree.y }} : le départ ne demande pas « y », la valeur sera vide.",
            ),
            (
                "{{ j.sortie.ko }}",
                "avis e/texte : {{ j.sortie.ko }} : « j » ne donne pas « ko ».",
            ),
            (
                "{{ p.sortie }}",
                "avis e/texte : {{ p.sortie }} : « p » ne s'exécute pas avant cette étape, la valeur sera vide.",
            ),
            (
                "{{ e.sortie }}",
                "avis e/texte : {{ e.sortie }} : « e » ne s'exécute pas avant cette étape, la valeur sera vide.",
            ),
        ] {
            assert_eq!(cite(t), [dit]);
        }
    }
}
