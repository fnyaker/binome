//! Effacer un fond uni. Seul part ce qui touche les bords : le blanc d'un œil
//! reste. Les pixels mêlés au fond, sur le contour, perdent sa couleur.

use std::collections::VecDeque;

use image::{Rgba, RgbaImage};

/// Jusqu'où un contour se mêle au fond, en pixels.
const CONTOUR: u32 = 2;

fn ecart(a: Rgba<u8>, b: [u8; 3]) -> u8 {
    let c = |i: usize| a.0[i].abs_diff(b[i]);
    c(0).max(c(1)).max(c(2))
}

/// Les pixels du bord, chacun une fois ou deux.
fn bords(l: u32, h: u32) -> impl Iterator<Item = (u32, u32)> {
    let couchees = (0..l).flat_map(move |x| [(x, 0), (x, h - 1)]);
    couchees.chain((0..h).flat_map(move |y| [(0, y), (l - 1, y)]))
}

/// La couleur du milieu des bords : un objet qui les touche ne compte pas.
fn du_bord(image: &RgbaImage) -> Option<[u8; 3]> {
    let (l, h) = image.dimensions();
    let mut canaux: [Vec<u8>; 3] = Default::default();
    for (x, y) in bords(l, h) {
        let p = image.get_pixel(x, y);
        if p.0[3] > 127 {
            for (c, o) in canaux.iter_mut().zip(p.0) {
                c.push(o);
            }
        }
    }
    if canaux[0].is_empty() {
        return None;
    }
    Some(canaux.map(|mut c| {
        c.sort_unstable();
        c[c.len() / 2]
    }))
}

/// Les voisins de (x, y), à `r` pixels au plus.
fn autour(x: u32, y: u32, r: u32, (l, h): (u32, u32)) -> impl Iterator<Item = (u32, u32)> {
    let ys = y.saturating_sub(r)..=(y + r).min(h - 1);
    ys.flat_map(move |j| (x.saturating_sub(r)..=(x + r).min(l - 1)).map(move |i| (i, j)))
}

/// `couleur` absente : celle des bords ; `tolerance` de 0 à 100.
pub(crate) fn effacer(image: &mut RgbaImage, couleur: Option<[u8; 3]>, tolerance: f32) {
    let Some(fond) = couleur.or_else(|| du_bord(image)) else {
        return;
    };
    let (l, h) = image.dimensions();
    let seuil = (tolerance * 2.55).round() as u8;
    let rang = |x: u32, y: u32| (y * l + x) as usize;
    let mut parti = vec![false; (l * h) as usize];
    let mut file = VecDeque::new();
    let voir = |parti: &mut Vec<bool>, file: &mut VecDeque<_>, x, y| {
        let p = *image.get_pixel(x, y);
        if !parti[rang(x, y)] && (p.0[3] == 0 || ecart(p, fond) <= seuil) {
            parti[rang(x, y)] = true;
            file.push_back((x, y));
        }
    };
    for (x, y) in bords(l, h) {
        voir(&mut parti, &mut file, x, y);
    }
    while let Some((x, y)) = file.pop_front() {
        for (i, j) in autour(x, y, 1, (l, h)) {
            // Par les côtés seulement : un trait en biais retient le fond.
            if i == x || j == y {
                voir(&mut parti, &mut file, i, j);
            }
        }
    }
    let avant = image.clone();
    for (x, y, p) in image.enumerate_pixels_mut() {
        if parti[rang(x, y)] {
            *p = Rgba([0; 4]);
            continue;
        }
        let touche = autour(x, y, CONTOUR, (l, h)).any(|(i, j)| parti[rang(i, j)]);
        if !touche {
            continue;
        }
        // Le voisin le plus loin du fond montre la vraie couleur de l'objet.
        let plein = autour(x, y, CONTOUR, (l, h))
            .filter(|&(i, j)| !parti[rang(i, j)])
            .map(|(i, j)| ecart(*avant.get_pixel(i, j), fond))
            .max()
            .unwrap_or(0);
        let part = f32::from(ecart(*p, fond)) / f32::from(plein.max(1));
        if part >= 1.0 {
            continue;
        }
        for (o, f) in p.0.iter_mut().zip(fond) {
            let v = (f32::from(*o) - f32::from(f) * (1.0 - part)) / part.max(0.01);
            *o = v.round().clamp(0.0, 255.0) as u8;
        }
        p.0[3] = (f32::from(p.0[3]) * part).round() as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLANC: Rgba<u8> = Rgba([250, 250, 250, 255]);
    const BLEU: Rgba<u8> = Rgba([0, 0, 200, 255]);

    /// Un carré bleu sur un fond presque blanc, troué au milieu.
    fn objet() -> RgbaImage {
        RgbaImage::from_fn(30, 20, |x, y| {
            let carre = (8..22).contains(&x) && (4..16).contains(&y);
            let trou = (14..16).contains(&x) && (9..11).contains(&y);
            if carre && !trou {
                BLEU
            } else {
                Rgba([250 - (x % 3) as u8, 250, 250, 255])
            }
        })
    }

    #[test]
    fn the_plain_background_goes_and_the_inside_stays() {
        let mut i = objet();
        effacer(&mut i, None, 15.0);
        for (x, y, p) in i.enumerate_pixels() {
            let carre = (8..22).contains(&x) && (4..16).contains(&y);
            let trou = (14..16).contains(&x) && (9..11).contains(&y);
            match (carre, trou) {
                (false, _) => assert_eq!(p.0, [0; 4], "{x} {y}"),
                (true, false) => assert_eq!(*p, BLEU, "{x} {y}"),
                (true, true) => assert_eq!(p.0[3], 255, "{x} {y}"),
            }
        }
    }

    #[test]
    fn an_object_in_the_corner_is_not_the_background() {
        // Une barre rouge coupe le fond blanc en deux, un bout dans le coin.
        let mut i = RgbaImage::from_pixel(9, 9, Rgba([255; 4]));
        for y in 0..9 {
            i.put_pixel(4, y, Rgba([255, 0, 0, 255]));
        }
        for y in 0..3 {
            i.put_pixel(0, y, Rgba([255, 0, 0, 255]));
        }
        assert_eq!(du_bord(&i), Some([255; 3]));
        effacer(&mut i, None, 10.0);
        for (x, y, p) in i.enumerate_pixels() {
            let objet = x == 4 || (x == 0 && y < 3);
            assert_eq!(p.0[3] > 0, objet, "{x} {y}");
        }
        // Ce qui se voit à moitié ou moins ne dit pas la couleur du fond.
        let voile = |a| du_bord(&RgbaImage::from_pixel(3, 3, Rgba([9, 9, 9, a])));
        assert_eq!((voile(127), voile(128)), (None, Some([9; 3])));
    }

    #[test]
    fn the_tolerance_says_what_is_background() {
        let mut i = objet();
        effacer(&mut i, Some([250; 3]), 0.0);
        assert_eq!(i.get_pixel(0, 0).0[3], 0);
        assert_ne!(i.get_pixel(1, 1).0[3], 0, "249 n'est pas 250");
        let mut i = objet();
        effacer(&mut i, Some([250; 3]), 100.0);
        assert!(i.pixels().all(|p| p.0[3] == 0));
        // Une autre couleur que celle des bords : rien ne part.
        let mut i = objet();
        effacer(&mut i, Some([0, 0, 200]), 10.0);
        assert_eq!(i, objet());
    }

    #[test]
    fn a_mixed_edge_loses_the_color_of_the_background() {
        // Entre le fond et l'objet, un pixel à moitié de chaque.
        let mut i = RgbaImage::from_fn(12, 12, |x, _| match x {
            0..5 => BLANC,
            5 => Rgba([125, 125, 225, 255]),
            _ => BLEU,
        });
        effacer(&mut i, Some([250; 3]), 10.0);
        assert_eq!(i.get_pixel(4, 6).0, [0; 4]);
        assert_eq!(i.get_pixel(5, 6).0, [0, 0, 200, 128]);
        assert_eq!(*i.get_pixel(6, 6), BLEU);
    }

    #[test]
    fn the_background_does_not_leak_through_a_diagonal() {
        let mut i = RgbaImage::from_fn(9, 9, |x, y| if x + y == 8 { BLEU } else { BLANC });
        // Le coin en bas à droite est fermé par des bords bleus.
        for n in 0..9 {
            i.put_pixel(n, 8, BLEU);
            i.put_pixel(8, n, BLEU);
        }
        effacer(&mut i, Some([250; 3]), 10.0);
        assert_eq!(i.get_pixel(1, 1).0[3], 0);
        assert_ne!(i.get_pixel(6, 6).0[3], 0);
    }

    #[test]
    fn an_image_already_without_background_is_left_alone() {
        let mut vide = RgbaImage::new(5, 5);
        effacer(&mut vide, None, 15.0);
        assert_eq!(vide, RgbaImage::new(5, 5));
        // Le transparent du bord laisse passer jusqu'au fond qui reste.
        let mut i = objet();
        for x in 0..30 {
            i.put_pixel(x, 0, Rgba([9, 9, 9, 0]));
        }
        effacer(&mut i, Some([250; 3]), 15.0);
        assert_eq!(i.get_pixel(3, 3).0, [0; 4]);
        assert_eq!(*i.get_pixel(10, 6), BLEU);
    }
}
