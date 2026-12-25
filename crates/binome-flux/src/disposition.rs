//! Ranger les étapes à l'écran : une colonne par rang depuis le départ, de
//! gauche à droite, les branches l'une sous l'autre.

use std::collections::{BTreeMap, BTreeSet};

use crate::marche;
use crate::modele::{Flux, Sorte, TAILLE};

/// L'écart entre deux colonnes, et entre deux étapes d'une colonne.
const ECART: (f64, f64) = (80.0, 44.0);

/// Le rang de chaque étape : le plus long chemin depuis une étape sans
/// arrivée. Les retours d'une boucle ne comptent pas.
fn rangs(flux: &Flux) -> BTreeMap<String, usize> {
    let boucles: BTreeMap<&str, BTreeSet<String>> = flux
        .noeuds
        .iter()
        .filter(|n| n.sorte == Sorte::Boucle)
        .map(|n| (n.id.as_str(), marche::corps(flux, &n.id)))
        .collect();
    let mut rang: BTreeMap<String, usize> = flux.noeuds.iter().map(|n| (n.id.clone(), 0)).collect();
    // Un cercle (un flux mal fait) s'arrête au nombre d'étapes.
    for _ in 0..flux.noeuds.len() {
        let mut change = false;
        for l in &flux.liens {
            if boucles
                .get(l.vers.as_str())
                .is_some_and(|c| c.contains(&l.de))
            {
                continue;
            }
            // Ce qui suit une boucle se met après tout ce qu'elle répète.
            let avant = match boucles.get(l.de.as_str()) {
                Some(corps) if l.sortie == marche::FINI => corps
                    .iter()
                    .map(|c| rang[c])
                    .max()
                    .unwrap_or(0)
                    .max(rang[&l.de]),
                _ => rang[&l.de],
            };
            if rang[&l.vers] <= avant && avant + 1 < flux.noeuds.len() {
                rang.insert(l.vers.clone(), avant + 1);
                change = true;
            }
        }
        if !change {
            break;
        }
    }
    rang
}

pub fn ranger(flux: &mut Flux) {
    let rang = rangs(flux);
    let mut colonnes: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, n) in flux.noeuds.iter().enumerate() {
        colonnes.entry(rang[&n.id]).or_default().push(i);
    }
    let mut hauteurs: BTreeMap<String, f64> = BTreeMap::new();
    for (colonne, mut etapes) in colonnes {
        // Chacune à la hauteur moyenne de celles qui y mènent : moins de liens croisés.
        let voulue = |i: usize, hauteurs: &BTreeMap<String, f64>| {
            let n = &flux.noeuds[i];
            let sorties = |de: &str| flux.noeud(de).map_or(&[][..], |n| n.sorte.sorties());
            let d: Vec<f64> = flux
                .arrivants(&n.id)
                .filter_map(|l| {
                    let port = sorties(&l.de).iter().position(|s| *s == l.sortie)?;
                    Some(hauteurs.get(&l.de)? + port as f64)
                })
                .collect();
            if d.is_empty() {
                0.0
            } else {
                d.iter().sum::<f64>() / d.len() as f64
            }
        };
        let mut cles: Vec<(f64, usize)> =
            etapes.iter().map(|&i| (voulue(i, &hauteurs), i)).collect();
        cles.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        etapes = cles.into_iter().map(|(_, i)| i).collect();
        let pas = TAILLE.1 + ECART.1;
        let haut = -(etapes.len() as f64 - 1.0) * pas / 2.0;
        for (ligne, i) in etapes.into_iter().enumerate() {
            let n = &mut flux.noeuds[i];
            n.x = colonne as f64 * (TAILLE.0 + ECART.0);
            n.y = haut + ligne as f64 * pas;
            hauteurs.insert(n.id.clone(), n.y);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn place(flux: serde_json::Value) -> BTreeMap<String, (f64, f64)> {
        let mut f = Flux::lire(&flux).unwrap();
        for n in &mut f.noeuds {
            (n.x, n.y) = (0.0, 0.0);
        }
        ranger(&mut f);
        f.noeuds
            .iter()
            .map(|n| (n.nom.clone(), (n.x, n.y)))
            .collect()
    }

    #[test]
    fn steps_go_right_and_branches_down() {
        let p = place(json!({ "nom": "f",
            "noeuds": [
                { "nom": "d", "sorte": "depart" }, { "nom": "c", "sorte": "condition" },
                { "nom": "non", "sorte": "script" }, { "nom": "oui", "sorte": "script" },
                { "nom": "r", "sorte": "reunir" }
            ],
            "liens": [
                { "de": "d", "vers": "c" }, { "de": "c", "sortie": "non", "vers": "non" },
                { "de": "c", "sortie": "oui", "vers": "oui" }, { "de": "oui", "vers": "r" },
                { "de": "non", "vers": "r" }, { "de": "d", "vers": "r" }
            ] }));
        assert_eq!(p["d"], (0.0, 0.0));
        assert_eq!(p["c"], (300.0, 0.0));
        // La sortie « oui » est au-dessus de « non ».
        assert_eq!((p["oui"], p["non"]), ((600.0, -64.0), (600.0, 64.0)));
        assert_eq!(p["r"], (900.0, 0.0), "après la plus longue branche");
    }

    #[test]
    fn what_follows_a_loop_comes_after_its_body() {
        let p = place(json!({ "nom": "f",
            "noeuds": [
                { "nom": "d", "sorte": "depart" }, { "nom": "b", "sorte": "boucle" },
                { "nom": "x", "sorte": "script" }, { "nom": "y", "sorte": "script" },
                { "nom": "z", "sorte": "script" }
            ],
            "liens": [
                { "de": "d", "vers": "b" }, { "de": "b", "sortie": "encore", "vers": "x" },
                { "de": "x", "vers": "y" }, { "de": "y", "vers": "b" },
                { "de": "b", "sortie": "fini", "vers": "z" }
            ] }));
        let x = |n: &str| p[n].0 / 300.0;
        assert_eq!(
            [x("d"), x("b"), x("x"), x("y"), x("z")],
            [0.0, 1.0, 2.0, 3.0, 4.0]
        );
    }

    #[test]
    fn links_come_in_any_order() {
        let p = place(json!({ "nom": "f",
            "noeuds": [
                { "nom": "a", "sorte": "script" }, { "nom": "b", "sorte": "script" },
                { "nom": "c", "sorte": "script" }, { "nom": "d", "sorte": "script" }
            ],
            "liens": [
                { "de": "c", "vers": "d" }, { "de": "b", "vers": "c" }, { "de": "a", "vers": "b" }
            ] }));
        assert_eq!(
            ["a", "b", "c", "d"].map(|n| p[n].0),
            [0.0, 300.0, 600.0, 900.0]
        );
    }

    #[test]
    fn a_step_stands_between_those_that_lead_to_it() {
        let p = place(json!({ "nom": "f",
            "noeuds": [
                { "nom": "v", "sorte": "validation" }, { "nom": "haut", "sorte": "script" },
                { "nom": "milieu", "sorte": "script" }, { "nom": "bas", "sorte": "script" },
                { "nom": "seule", "sorte": "script" }, { "nom": "entre", "sorte": "script" }
            ],
            "liens": [
                { "de": "v", "sortie": "accepte", "vers": "haut" },
                { "de": "v", "sortie": "refuse", "vers": "milieu" },
                { "de": "v", "sortie": "erreur", "vers": "bas" },
                { "de": "bas", "vers": "seule" },
                { "de": "milieu", "vers": "entre" }, { "de": "bas", "vers": "entre" }
            ] }));
        assert!(p["entre"].1 < p["seule"].1);
    }

    #[test]
    fn a_circle_does_not_go_on_forever() {
        let p = place(json!({ "nom": "f",
            "noeuds": [{ "nom": "a", "sorte": "script" }, { "nom": "b", "sorte": "script" }],
            "liens": [{ "de": "a", "vers": "b" }, { "de": "b", "vers": "a" }] }));
        assert!(p.values().all(|(x, _)| *x <= 300.0));
    }
}
