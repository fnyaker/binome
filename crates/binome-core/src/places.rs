//! Où poser sur un canevas : l'ordre de lecture, et la première place libre.

use loro::LoroDoc;

use crate::ops::{self, ElementInfo};

/// Espace laissé entre le contenu et un élément placé automatiquement.
const GAP: f64 = 40.0;
/// Largeur d'une rangée d'éléments placés automatiquement : au-delà, on passe
/// à la ligne.
const RANGEE: f64 = 1600.0;

/// Les éléments d'un canevas dans l'ordre de lecture : y, puis x.
pub fn elements_in_reading_order(doc: &LoroDoc, canvas: &str) -> Vec<ElementInfo> {
    let mut infos: Vec<ElementInfo> = ops::elements_of(doc, canvas)
        .iter()
        .filter_map(|id| ops::element_info(doc, id).ok())
        .collect();
    infos.sort_by(|a, b| {
        a.y.total_cmp(&b.y)
            .then(a.x.total_cmp(&b.x))
            .then_with(|| a.id.cmp(&b.id))
    });
    infos
}

/// Où poser un élément de taille `(w, h)` : `x` et `y` donnés sont gardés tels
/// quels ; ce qui manque est la première place libre, en ordre de lecture,
/// dans des rangées de [`RANGEE`] pixels qui partent du coin du contenu. Seul
/// un `x` et un `y` donnés ensemble peuvent recouvrir un élément (les
/// outils le disent alors à l'agent). Un canevas vide donne (0, 0).
pub fn place(
    doc: &LoroDoc,
    canvas: &str,
    x: Option<f64>,
    y: Option<f64>,
    (w, h): (f64, f64),
) -> (f64, f64) {
    let la = elements_in_reading_order(doc, canvas);
    let bord = |f: fn(&ElementInfo) -> f64| la.iter().map(f).reduce(f64::min).unwrap_or(0.0);
    let (gauche, haut) = (bord(|e| e.x), bord(|e| e.y));
    // Une place collée au contenu commence à son coin, à droite d'un élément
    // ou sous lui.
    let candidats = |donne: Option<f64>, debut: f64, fin: fn(&ElementInfo) -> f64| {
        let mut l = donne.map_or_else(
            || {
                let apres = la.iter().map(|e| fin(e) + GAP);
                std::iter::once(debut).chain(apres).collect()
            },
            |v| vec![v],
        );
        l.sort_by(f64::total_cmp);
        l.dedup();
        l
    };
    let xs = candidats(x, gauche, |e| e.x + e.w);
    let ys = candidats(y, haut, |e| e.y + e.h);
    let tient = |cx: f64| x.is_some() || y.is_some() || cx == gauche || cx + w <= gauche + RANGEE;
    let libre = |cx: f64, cy: f64| {
        la.iter()
            .all(|e| !se_touchent((cx, cy, w, h), (e.x, e.y, e.w, e.h), GAP))
    };
    ys.iter()
        .flat_map(|&cy| xs.iter().map(move |&cx| (cx, cy)))
        .find(|&(cx, cy)| tient(cx) && libre(cx, cy))
        // Une place donnée en entier est gardée, même occupée.
        .unwrap_or((xs[0], ys[0]))
}

/// Deux boîtes `(x, y, l, h)` sont à moins de `ecart` l'une de l'autre.
pub fn se_touchent(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64), ecart: f64) -> bool {
    a.0 < b.0 + b.2 + ecart
        && b.0 < a.0 + a.2 + ecart
        && a.1 < b.1 + b.3 + ecart
        && b.1 < a.1 + a.3 + ecart
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::ROOT_CANVAS;

    fn project() -> LoroDoc {
        let doc = LoroDoc::new();
        ops::init_project(&doc, "p").unwrap();
        doc
    }

    const TAILLE: (f64, f64) = (100.0, 50.0);

    fn poser(doc: &LoroDoc, canvas: &str, (x, y, w, h): (f64, f64, f64, f64)) -> String {
        ops::create_element(doc, canvas, "note", x, y, w, h, "n").unwrap()
    }

    #[test]
    fn a_free_spot_is_the_first_one_in_reading_order() {
        let doc = project();
        let libre = |x, y| place(&doc, ROOT_CANVAS, x, y, TAILLE);
        assert_eq!(libre(None, None), (0.0, 0.0));
        poser(&doc, ROOT_CANVAS, (10.0, 20.0, 100.0, 50.0));
        // À droite, à 40 pixels.
        assert_eq!(libre(None, None), (150.0, 20.0));
        // Un trou trop étroit ne sert pas ; assez large, si.
        poser(&doc, ROOT_CANVAS, (289.0, 20.0, 100.0, 50.0));
        assert_eq!(libre(None, None), (429.0, 20.0));
        assert_eq!(
            place(&doc, ROOT_CANVAS, None, None, (99.0, 50.0)),
            (150.0, 20.0)
        );
        // Un x ou un y donné seul est gardé, et ne recouvre rien.
        assert_eq!(libre(Some(-5.0), None), (-5.0, 110.0));
        assert_eq!(libre(None, Some(30.0)), (429.0, 30.0));
        // Sous le contenu, le bord gauche est libre.
        assert_eq!(libre(None, Some(500.0)), (10.0, 500.0));
        // Donnés tous les deux, ils sont gardés, même occupés.
        assert_eq!(libre(Some(11.0), Some(21.0)), (11.0, 21.0));
        // Un autre canevas ne compte pas.
        let (sub, _) = ops::create_subcanvas(&doc, ROOT_CANVAS, "S", 0.0, 0.0).unwrap();
        assert_eq!(place(&doc, &sub, None, None, TAILLE), (0.0, 0.0));
        assert_eq!(place(&doc, &sub, Some(9.0), None, TAILLE), (9.0, 0.0));
    }

    #[test]
    fn a_full_row_goes_on_below() {
        let doc = project();
        let note = (220.0, 140.0);
        for _ in 0..8 {
            let (x, y) = place(&doc, ROOT_CANVAS, None, None, note);
            poser(&doc, ROOT_CANVAS, (x, y, note.0, note.1));
        }
        let mut places: Vec<_> = elements_in_reading_order(&doc, ROOT_CANVAS)
            .iter()
            .map(|e| (e.x, e.y))
            .collect();
        // Six par rangée : la sixième finit à 1520, la septième dépasserait 1600.
        assert_eq!(
            places.split_off(5),
            [(1300.0, 0.0), (0.0, 180.0), (260.0, 180.0)]
        );
        // Un élément plus large qu'une rangée va au début de la suivante.
        assert_eq!(
            place(&doc, ROOT_CANVAS, None, None, (2000.0, 10.0)),
            (0.0, 360.0)
        );
        // Une rangée se remplit jusqu'à son bord, compris.
        assert_eq!(
            place(&doc, ROOT_CANVAS, None, None, (1080.0, 10.0)),
            (520.0, 180.0)
        );
        // Une hauteur donnée n'a pas de bord droit.
        assert_eq!(
            place(&doc, ROOT_CANVAS, None, Some(0.0), note),
            (1560.0, 0.0)
        );
    }

    #[test]
    fn boxes_touch_when_closer_than_the_gap() {
        let a = (0.0, 0.0, 10.0, 10.0);
        for (b, attendu) in [
            ((9.0, 9.0, 5.0, 5.0), true),
            ((10.0, 0.0, 5.0, 5.0), false),
            ((-5.0, 0.0, 5.0, 5.0), false),
            ((0.0, 10.0, 5.0, 5.0), false),
            ((0.0, -5.0, 5.0, 5.0), false),
        ] {
            assert_eq!(se_touchent(a, b, 0.0), attendu, "{b:?}");
            assert_eq!(se_touchent(b, a, 0.0), attendu, "{b:?}");
            assert!(se_touchent(a, b, 1.0), "{b:?}");
        }
    }
}
