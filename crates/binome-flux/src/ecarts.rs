//! Ce qui change entre deux états d'un flux, étape par étape et réglage par
//! réglage : pour nommer une version, et pour en comparer deux. La place des
//! étapes à l'écran ne compte pas.

use std::collections::BTreeSet;

use serde::Serialize;
use serde_json::Value;

use crate::gabarit::en_texte;
use crate::modele::{Flux, Lien, Noeud, SORTIE};

/// Une différence, dite à l'humain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Ecart {
    pub quoi: String,
    /// La valeur d'avant et celle d'après, quand elles se lisent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avant: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apres: Option<String>,
}

impl Ecart {
    fn dit(quoi: String) -> Ecart {
        Ecart {
            quoi,
            avant: None,
            apres: None,
        }
    }
}

/// Une différence entre deux valeurs ; rien si elles sont les mêmes.
fn valeur(out: &mut Vec<Ecart>, quoi: &str, avant: Option<&Value>, apres: Option<&Value>) {
    let vide = |v: &&Value| !v.is_null();
    let (avant, apres) = (avant.filter(vide), apres.filter(vide));
    if avant != apres {
        out.push(Ecart {
            quoi: quoi.to_string(),
            avant: avant.map(en_texte),
            apres: apres.map(en_texte),
        });
    }
}

fn etape(out: &mut Vec<Ecart>, a: &Noeud, b: &Noeud) {
    if a.nom != b.nom {
        out.push(Ecart::dit(format!("« {} » s'appelle « {} »", a.nom, b.nom)));
    }
    if a.sorte != b.sorte {
        out.push(Ecart::dit(format!("« {} » change de sorte", b.nom)));
    }
    let cles: BTreeSet<&String> = a.params.keys().chain(b.params.keys()).collect();
    for cle in cles {
        let quoi = format!("« {} » : {}", b.nom, cle.replace('_', " "));
        valeur(out, &quoi, a.params.get(cle), b.params.get(cle));
    }
}

/// Le lien, dit avec les noms de `flux`.
fn lien(flux: &Flux, l: &Lien) -> String {
    let nom = |id: &str| flux.noeud(id).map_or("?", |n| n.nom.as_str()).to_string();
    let sortie = match l.sortie.as_str() {
        SORTIE => String::new(),
        s => format!(" ({s})"),
    };
    format!("« {} »{sortie} vers « {} »", nom(&l.de), nom(&l.vers))
}

fn ajoutes<'a>(avant: &Flux, apres: &'a Flux) -> Vec<&'a Lien> {
    let pareil = |a: &Lien, b: &Lien| (&a.de, &a.sortie, &a.vers) == (&b.de, &b.sortie, &b.vers);
    let neuf = |l: &&Lien| !avant.liens.iter().any(|a| pareil(a, l));
    apres.liens.iter().filter(neuf).collect()
}

/// Tout ce qui a changé d'`avant` à `apres`. Une étape se reconnaît à son id.
pub fn ecarts(avant: &Flux, apres: &Flux) -> Vec<Ecart> {
    let mut out = Vec::new();
    let texte = |t: &str| Some(Value::from(t)).filter(|_| !t.is_empty());
    for (quoi, a, b) in [
        ("nom", &avant.nom, &apres.nom),
        ("description", &avant.description, &apres.description),
    ] {
        valeur(&mut out, quoi, texte(a).as_ref(), texte(b).as_ref());
    }
    for b in &apres.noeuds {
        match avant.noeud(&b.id) {
            Some(a) => etape(&mut out, a, b),
            None => out.push(Ecart::dit(format!("étape « {} » ajoutée", b.nom))),
        }
    }
    for a in &avant.noeuds {
        if apres.noeud(&a.id).is_none() {
            out.push(Ecart::dit(format!("étape « {} » retirée", a.nom)));
        }
    }
    for l in ajoutes(avant, apres) {
        out.push(Ecart::dit(format!("lien ajouté : {}", lien(apres, l))));
    }
    for l in ajoutes(apres, avant) {
        out.push(Ecart::dit(format!("lien retiré : {}", lien(avant, l))));
    }
    out
}

/// Les écarts en une ligne : le premier, et combien d'autres.
pub fn resume(ecarts: &[Ecart]) -> String {
    match ecarts {
        [] => String::new(),
        [seul] => seul.quoi.clone(),
        [premier, _] => format!("{}, et un autre changement", premier.quoi),
        [premier, reste @ ..] => format!("{}, et {} autres changements", premier.quoi, reste.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn flux() -> Flux {
        Flux::lire(&json!({
            "nom": "F",
            "noeuds": [
                { "id": "d", "nom": "Départ", "sorte": "depart" },
                { "id": "a", "nom": "Avis", "sorte": "agent", "params": { "consigne": "lis", "neuf": true } },
                { "id": "r", "nom": "Fin", "sorte": "resultat" },
            ],
            "liens": [
                { "id": "1", "de": "d", "vers": "a" },
                { "id": "2", "de": "a", "vers": "r" },
            ],
        }))
        .unwrap()
    }

    fn dits(a: &Flux, b: &Flux) -> Vec<String> {
        ecarts(a, b).into_iter().map(|e| e.quoi).collect()
    }

    #[test]
    fn a_step_that_only_moves_changes_nothing() {
        let mut b = flux();
        b.noeuds[1].x += 40.0;
        b.liens[0].id = "autre".into();
        b.noeuds[1].params.insert("effort".into(), Value::Null);
        assert_eq!(ecarts(&flux(), &b), []);
        assert_eq!(resume(&[]), "");
    }

    #[test]
    fn each_change_says_what_it_was_and_what_it_is() {
        let mut b = flux();
        b.nom = "G".into();
        b.description = "Relit".into();
        b.noeuds[1].params.insert("consigne".into(), json!("relis"));
        b.noeuds[1].params.remove("neuf");
        b.noeuds[1].params.insert("un_seul".into(), json!(2));
        let e = |quoi: &str, a: Option<&str>, b: Option<&str>| Ecart {
            quoi: quoi.into(),
            avant: a.map(String::from),
            apres: b.map(String::from),
        };
        assert_eq!(
            ecarts(&flux(), &b),
            [
                e("nom", Some("F"), Some("G")),
                e("description", None, Some("Relit")),
                e("« Avis » : consigne", Some("lis"), Some("relis")),
                e("« Avis » : neuf", Some("true"), None),
                e("« Avis » : un seul", None, Some("2")),
            ]
        );
    }

    #[test]
    fn steps_and_links_come_and_go() {
        let a = flux();
        let mut b = flux();
        b.noeuds[1].nom = "Juge".into();
        b.noeuds[1].sorte = crate::Sorte::Modele;
        b.noeuds[2].id = "n".into();
        b.noeuds[2].nom = "Bilan".into();
        b.liens[1].vers = "n".into();
        b.liens[1].sortie = "erreur".into();
        assert_eq!(
            dits(&a, &b),
            [
                "« Avis » s'appelle « Juge »",
                "« Juge » change de sorte",
                "étape « Bilan » ajoutée",
                "étape « Fin » retirée",
                "lien ajouté : « Juge » (erreur) vers « Bilan »",
                "lien retiré : « Avis » vers « Fin »",
            ]
        );
    }

    #[test]
    fn a_summary_names_the_first_change_and_counts_the_rest() {
        let n = |n: usize| resume(&vec![Ecart::dit("nom".into()); n]);
        assert_eq!(n(1), "nom");
        assert_eq!(n(2), "nom, et un autre changement");
        assert_eq!(n(4), "nom, et 3 autres changements");
    }
}
