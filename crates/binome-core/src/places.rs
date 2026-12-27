//! Où poser sur un canevas : l'ordre de lecture, et la première place libre.

use loro::LoroDoc;

use crate::ops::{self, ElementInfo};

/// Espace laissé entre le contenu et un élément placé automatiquement.
const GAP: f64 = 40.0;
/// Largeur d'une rangée d'éléments placés automatiquement : au-delà, on passe
/// à la ligne.
pub(crate) const RANGEE: f64 = 1600.0;
/// Espace laissé entre deux éléments qu'on range (celui de `web/src/place.ts`).
pub(crate) const ECART: f64 = 24.0;

/// Une boîte `(x, y, largeur, hauteur)`.
pub type Boite = (f64, f64, f64, f64);

/// Des éléments posés à la main, dans l'ordre où on les lit : ce qui commence
/// dans la moitié haute du premier de la rangée en fait partie, puis de gauche
/// à droite.
pub(crate) fn lecture(mut l: Vec<ElementInfo>) -> Vec<ElementInfo> {
    l.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    let mut rangees: Vec<(f64, Vec<ElementInfo>)> = Vec::new();
    for e in l {
        match rangees.last_mut() {
            Some((milieu, rangee)) if e.y < *milieu => rangee.push(e),
            _ => rangees.push((e.y + e.h / 2.0, vec![e])),
        }
    }
    for (_, rangee) in &mut rangees {
        rangee.sort_by(|a, b| {
            a.x.total_cmp(&b.x)
                .then(a.y.total_cmp(&b.y))
                .then_with(|| a.id.cmp(&b.id))
        });
    }
    rangees.into_iter().flat_map(|(_, r)| r).collect()
}

/// Les places d'éléments de ces tailles, en rangées de `largeur` au plus à
/// partir de `coin`, sans toucher les `autres`. Un élément plus large qu'une
/// rangée a la sienne.
pub(crate) fn rangees(
    tailles: &[(f64, f64)],
    coin: (f64, f64),
    largeur: f64,
    autres: &[Boite],
) -> Vec<(f64, f64)> {
    let (mut x, mut y) = coin;
    // Le bas de la rangée : du plus haut de ses éléments ; tant qu'elle est
    // vide, du premier de ceux qui l'ont empêchée d'en recevoir.
    let mut bas: Option<f64> = None;
    let mut gene = f64::INFINITY;
    let mut places = Vec::with_capacity(tailles.len());
    // Une rangée passe chacun des autres une fois au plus, et une rangée restée
    // vide descend sous l'un d'eux pour de bon : ce nombre d'essais suffit.
    let essais = (autres.len() + 2).pow(2);
    for &(w, h) in tailles {
        for _ in 0..essais {
            if x > coin.0 && x + w > coin.0 + largeur {
                (x, y) = (coin.0, bas.unwrap_or(gene) + ECART);
                (bas, gene) = (None, f64::INFINITY);
            }
            let Some(o) = autres
                .iter()
                .find(|&&o| se_touchent((x, y, w, h), o, ECART))
            else {
                break;
            };
            x = o.0 + o.2 + ECART;
            gene = gene.min(o.1 + o.3);
        }
        places.push((x, y));
        bas = Some(bas.map_or(y + h, |b| b.max(y + h)));
        x += w + ECART;
    }
    places
}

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
pub fn se_touchent(a: Boite, b: Boite, ecart: f64) -> bool {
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
    fn hand_laid_elements_are_read_row_by_row() {
        let doc = project();
        let e =
            |x, y, h| ops::element_info(&doc, &poser(&doc, ROOT_CANVAS, (x, y, 50.0, h))).unwrap();
        // « b » commence un peu plus haut que « a », dans la même rangée ; « c »
        // commence pile à la moitié de « b » : c'est la suivante.
        let (a, b, c, d) = (
            e(0.0, 9.0, 80.0),
            e(100.0, 0.0, 40.0),
            e(-50.0, 20.0, 10.0),
            e(60.0, 19.0, 10.0),
        );
        let ids = |l: Vec<ElementInfo>| l.into_iter().map(|e| e.id).collect::<Vec<_>>();
        let attendu = [&a, &d, &b, &c].map(|e| e.id.clone());
        assert_eq!(ids(lecture(vec![a, b, c, d])), attendu);
        // Au même endroit, l'ordre reste le même d'une fois à l'autre.
        let (m, n) = (e(0.0, 0.0, 9.0), e(0.0, 0.0, 9.0));
        let tries = if m.id < n.id { [&m, &n] } else { [&n, &m] }.map(|e| e.id.clone());
        assert_eq!(ids(lecture(vec![m.clone(), n.clone()])), tries);
        assert_eq!(ids(lecture(vec![n, m])), tries);
        assert!(lecture(Vec::new()).is_empty());
    }

    #[test]
    fn rows_fill_their_width_and_go_around_what_stays() {
        let trois = [(100.0, 50.0), (100.0, 80.0), (100.0, 20.0)];
        let r = |largeur, autres: &[Boite]| rangees(&trois, (10.0, 5.0), largeur, autres);
        // Deux par rangée, pile ; un pixel de moins, un seul.
        assert_eq!(r(224.0, &[]), [(10.0, 5.0), (134.0, 5.0), (10.0, 109.0)]);
        assert_eq!(r(223.0, &[]), [(10.0, 5.0), (10.0, 79.0), (10.0, 183.0)]);
        // Plus large qu'une rangée : sa propre rangée, sans boucler.
        assert_eq!(
            rangees(&[(900.0, 10.0), (5.0, 5.0)], (0.0, 0.0), 100.0, &[]),
            [(0.0, 0.0), (0.0, 34.0)]
        );
        // Un élément en place au milieu : on le saute.
        assert_eq!(
            r(500.0, &[(134.0, 0.0, 50.0, 30.0)]),
            [(10.0, 5.0), (208.0, 5.0), (332.0, 5.0)]
        );
        // Deux éléments barrent la rangée : elle reprend sous le moins bas.
        assert_eq!(
            r(224.0, &[(0.0, 0.0, 60.0, 90.0), (90.0, 0.0, 200.0, 40.0)]),
            [(84.0, 64.0), (10.0, 138.0), (134.0, 138.0)]
        );
        assert!(rangees(&[], (0.0, 0.0), 10.0, &[]).is_empty());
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
