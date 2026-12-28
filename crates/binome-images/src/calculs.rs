//! Les calculs, pixel par pixel. Une couleur transparente ne déteint jamais :
//! ce qui mélange des voisins pèse chacun par son opacité.

use image::imageops::{self, FilterType};
use image::{Rgba, RgbaImage};
use rayon::prelude::*;

use crate::zone::Pixels;

/// La clarté d'une couleur, de 0 à 1.
fn clarte([r, v, b]: [f32; 3]) -> f32 {
    0.299 * r + 0.587 * v + 0.114 * b
}

fn octet(v: f32) -> u8 {
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Change la couleur de chaque pixel d'une zone ; l'opacité reste.
fn couleurs(image: &mut RgbaImage, z: Pixels, f: impl Fn([f32; 3]) -> [f32; 3] + Sync) {
    lignes(image, z, |_, ligne| {
        for p in ligne.as_chunks_mut::<4>().0 {
            let c = f([p[0], p[1], p[2]].map(|o| f32::from(o) / 255.0));
            for (o, v) in p.iter_mut().zip(c) {
                *o = octet(v);
            }
        }
    });
}

/// Les lignes d'une zone, chacune avec son rang dans l'image.
fn lignes(image: &mut RgbaImage, z: Pixels, f: impl Fn(usize, &mut [u8]) + Sync) {
    let large = image.width() as usize * 4;
    let (x, l) = (z.x as usize * 4, z.l as usize * 4);
    let debut = z.y as usize;
    image
        .par_chunks_exact_mut(large)
        .enumerate()
        .skip(debut)
        .take(z.h as usize)
        .for_each(|(y, ligne)| f(y, &mut ligne[x..x + l]));
}

/// Les quatre réglages de lumière, de −1 à 1.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Lumiere {
    pub exposition: f32,
    pub contraste: f32,
    pub ombres: f32,
    pub hautes: f32,
}

pub(crate) fn lumiere(image: &mut RgbaImage, z: Pixels, r: Lumiere) {
    // Deux diaphragmes au plus, sur la lumière et non sur sa valeur codée.
    let gain = (r.exposition * 2.0).exp2();
    let lineaire = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let code = |v: f32| {
        if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    };
    // Une valeur n'a que 256 cas.
    let table: Vec<f32> = (0..=255u8)
        .map(|o| {
            let v = f32::from(o) / 255.0;
            let v = if r.exposition == 0.0 {
                v
            } else {
                code((lineaire(v) * gain).min(1.0))
            };
            (0.5 + (v - 0.5) * (1.0 + r.contraste)).clamp(0.0, 1.0)
        })
        .collect();
    // Ces forces gardent l'ordre des clartés : jamais d'image en négatif.
    let ombres = r.ombres.max(2.0 * r.ombres);
    let hautes = r.hautes.min(2.0 * r.hautes);
    couleurs(image, z, |c| {
        let c = c.map(|v| table[usize::from(octet(v))]);
        let l = clarte(c);
        let plus = ombres * l * (1.0 - l).powi(2) + hautes * l * l * (1.0 - l);
        c.map(|v| v + plus)
    });
}

/// `saturation` et `temperature`, de −1 à 1.
pub(crate) fn teintes(image: &mut RgbaImage, z: Pixels, saturation: f32, temperature: f32) {
    let chaud = 0.25 * temperature;
    couleurs(image, z, |[r, v, b]| {
        let c = [r * (1.0 + chaud), v, b * (1.0 - chaud)];
        let l = clarte(c);
        c.map(|v| l + (v - l) * (1.0 + saturation))
    });
}

/// `t` de 0 (`a`) à 1 (`b`).
pub(crate) fn meler(a: Rgba<u8>, b: Rgba<u8>, t: f32) -> Rgba<u8> {
    if t >= 1.0 {
        return b;
    }
    let (pa, pb) = (f32::from(a.0[3]) * (1.0 - t), f32::from(b.0[3]) * t);
    let somme = pa + pb;
    if somme == 0.0 {
        return a;
    }
    let mut out = [0; 4];
    for i in 0..3 {
        out[i] = ((f32::from(a.0[i]) * pa + f32::from(b.0[i]) * pb) / somme).round() as u8;
    }
    out[3] = somme.round() as u8;
    Rgba(out)
}

/// Pose l'image sur une couleur unie.
pub(crate) fn poser_sur(image: &mut RgbaImage, couleur: [u8; 3]) {
    let [r, v, b] = couleur;
    image.par_chunks_exact_mut(4).for_each(|p| {
        let t = f32::from(p[3]) / 255.0;
        for (o, f) in p.iter_mut().zip([r, v, b]) {
            *o = (f32::from(*o) * t + f32::from(f) * (1.0 - t)).round() as u8;
        }
        p[3] = 255;
    });
}

pub(crate) fn remplir(image: &mut RgbaImage, z: Pixels, [r, v, b]: [u8; 3]) {
    lignes(image, z, |_, ligne| {
        for p in ligne.as_chunks_mut::<4>().0 {
            p.copy_from_slice(&[r, v, b, 255]);
        }
    });
}

/// Fait `f` sur une image où chaque couleur pèse son opacité.
fn pesee(image: &RgbaImage, f: impl FnOnce(&RgbaImage) -> RgbaImage) -> RgbaImage {
    if image.pixels().all(|p| p.0[3] == 255) {
        return f(image);
    }
    let mut p = image.clone();
    p.par_chunks_exact_mut(4).for_each(|p| {
        let a = u32::from(p[3]);
        for o in &mut p[..3] {
            *o = ((u32::from(*o) * a + 127) / 255) as u8;
        }
    });
    let mut out = f(&p);
    out.par_chunks_exact_mut(4).for_each(|p| {
        let a = u32::from(p[3]);
        for o in &mut p[..3] {
            *o = (u32::from(*o) * 255 + a / 2)
                .checked_div(a)
                .unwrap_or(0)
                .min(255) as u8;
        }
    });
    out
}

pub(crate) fn redimensionner(image: &RgbaImage, l: u32, h: u32) -> RgbaImage {
    if image.dimensions() == (l, h) {
        return image.clone();
    }
    pesee(image, |i| imageops::resize(i, l, h, FilterType::Lanczos3))
}

fn brouiller(image: &RgbaImage, sigma: f32) -> RgbaImage {
    pesee(image, |i| imageops::fast_blur(i, sigma))
}

/// `force` : en millièmes du plus grand côté.
pub(crate) fn flou(image: &mut RgbaImage, z: Pixels, force: f32) {
    if force == 0.0 {
        return;
    }
    let sigma = force / 1000.0 * image.width().max(image.height()) as f32;
    let brouillee = brouiller(image, sigma);
    let large = image.width() as usize * 4;
    let x = z.x as usize * 4;
    lignes(image, z, |y, ligne| {
        let debut = y * large + x;
        ligne.copy_from_slice(&brouillee.as_raw()[debut..debut + ligne.len()]);
    });
}

/// Accentue ce qui diffère d'une version floue ; `force` de 0 à 100.
pub(crate) fn nettete(image: &mut RgbaImage, z: Pixels, force: f32) {
    let sigma = (image.width().max(image.height()) as f32 / 2000.0).max(0.8);
    let brouillee = brouiller(image, sigma);
    // Passée par les mêmes arrondis : ils ne s'accentuent pas.
    let nette = pesee(image, RgbaImage::clone);
    let large = image.width() as usize * 4;
    let x = z.x as usize * 4;
    let k = force / 50.0;
    lignes(image, z, |y, ligne| {
        let debut = y * large + x;
        let ici = debut..debut + ligne.len();
        let (nette, douce) = (&nette.as_raw()[ici.clone()], &brouillee.as_raw()[ici]);
        for (i, o) in ligne.iter_mut().enumerate().filter(|(i, _)| i % 4 != 3) {
            let detail = f32::from(nette[i]) - f32::from(douce[i]);
            *o = (f32::from(*o) + detail * k).round() as u8;
        }
    });
}

/// Tourne dans le sens des aiguilles d'une montre. Un quart de tour est
/// exact ; le reste recadre au plus grand rectangle sans coin vide.
pub(crate) fn tourner(image: &RgbaImage, degres: f64) -> RgbaImage {
    let quarts = (degres / 90.0).round();
    let droite = match (quarts as i32).rem_euclid(4) {
        1 => imageops::rotate90(image),
        2 => imageops::rotate180(image),
        3 => imageops::rotate270(image),
        _ => image.clone(),
    };
    let reste = (degres - quarts * 90.0).to_radians();
    if reste == 0.0 {
        return droite;
    }
    let (l, h) = droite.dimensions();
    let (nl, nh) = dedans(f64::from(l), f64::from(h), reste.abs());
    let (sin, cos) = reste.sin_cos();
    let centre = |n: u32| f64::from(n) / 2.0;
    let mut out = RgbaImage::new(nl, nh);
    let large = nl as usize * 4;
    out.par_chunks_exact_mut(large)
        .enumerate()
        .for_each(|(j, ligne)| {
            let dy = j as f64 + 0.5 - centre(nh);
            for (i, p) in ligne.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let dx = i as f64 + 0.5 - centre(nl);
                let x = cos * dx + sin * dy + centre(l) - 0.5;
                let y = cos * dy - sin * dx + centre(h) - 0.5;
                p.copy_from_slice(&entre(&droite, x, y));
            }
        });
    out
}

/// Le plus grand rectangle droit dans un rectangle tourné de `a` (de 0 à 45°).
fn dedans(l: f64, h: f64, a: f64) -> (u32, u32) {
    let (sin, cos) = a.sin_cos();
    let (long, court) = (l.max(h), l.min(h));
    let (nl, nh) = if court <= 2.0 * sin * cos * long {
        let x = court / 2.0;
        if l >= h {
            (x / sin, x / cos)
        } else {
            (x / cos, x / sin)
        }
    } else {
        let double = cos * cos - sin * sin;
        ((l * cos - h * sin) / double, (h * cos - l * sin) / double)
    };
    let entier = |n: f64| (n + 1e-6).floor().max(1.0) as u32;
    (entier(nl), entier(nh))
}

/// La couleur entre quatre pixels.
fn entre(image: &RgbaImage, x: f64, y: f64) -> [u8; 4] {
    let (l, h) = image.dimensions();
    let pres = |v: f64, n: u32| v.clamp(0.0, f64::from(n - 1)) as u32;
    let (fx, fy) = ((x - x.floor()) as f32, (y - y.floor()) as f32);
    let mut somme = [0.0f32; 4];
    for (dx, px) in [(0.0, 1.0 - fx), (1.0, fx)] {
        for (dy, py) in [(0.0, 1.0 - fy), (1.0, fy)] {
            let p = image.get_pixel(pres(x.floor() + dx, l), pres(y.floor() + dy, h));
            let a = f32::from(p.0[3]) * px * py;
            for (s, o) in somme.iter_mut().zip(p.0) {
                *s += f32::from(o) * a;
            }
            // La quatrième somme est celle des opacités, pas de leurs carrés.
            somme[3] += a - f32::from(p.0[3]) * a;
        }
    }
    let a = somme[3];
    if a <= 0.0 {
        return [0; 4];
    }
    let c = |i: usize| (somme[i] / a).round() as u8;
    [c(0), c(1), c(2), a.round() as u8]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Zone;

    fn unie(p: [u8; 4]) -> RgbaImage {
        RgbaImage::from_pixel(8, 8, Rgba(p))
    }

    fn tout(i: &RgbaImage) -> Pixels {
        Zone::TOUT.pixels(i.dimensions())
    }

    fn eclairer(v: u8, r: Lumiere) -> u8 {
        let mut i = unie([v, v, v, 90]);
        let z = tout(&i);
        lumiere(&mut i, z, r);
        assert_eq!(i.get_pixel(0, 0).0[3], 90, "l'opacité reste");
        i.get_pixel(7, 7).0[0]
    }

    fn reglage(exposition: f32, contraste: f32, ombres: f32, hautes: f32) -> Lumiere {
        Lumiere {
            exposition,
            contraste,
            ombres,
            hautes,
        }
    }

    #[test]
    fn a_colour_weighs_its_opacity() {
        let copie = |p: [u8; 4]| pesee(&RgbaImage::from_pixel(1, 1, Rgba(p)), RgbaImage::clone);
        assert_eq!(copie([3, 3, 3, 100]).get_pixel(0, 0).0, [3, 3, 3, 100]);
        // Aucun pixel n'est opaque : le presque invisible ne teinte pas l'autre.
        let deux = RgbaImage::from_fn(2, 1, |x, _| {
            Rgba([[200, 0, 0, 250], [0, 0, 200, 5]][x as usize])
        });
        let [r, _, b, _] = redimensionner(&deux, 1, 1).get_pixel(0, 0).0;
        assert!(r > 180 && b < 20, "{r} {b}");
    }

    #[test]
    fn a_neutral_setting_changes_nothing() {
        for v in 0..=255 {
            assert_eq!(eclairer(v, Lumiere::default()), v);
        }
        let mut i = RgbaImage::from_fn(16, 16, |x, y| Rgba([x as u8 * 16, y as u8 * 16, 77, 200]));
        let (avant, z) = (i.clone(), tout(&i));
        teintes(&mut i, z, 0.0, 0.0);
        nettete(&mut i, z, 0.0);
        flou(&mut i, z, 0.0);
        assert_eq!(i, avant);
    }

    #[test]
    fn light_follows_the_stops() {
        // Un diaphragme de plus double la lumière : 128 (21,6 %) devient 43,2 %.
        assert_eq!(eclairer(128, reglage(0.5, 0.0, 0.0, 0.0)), 176);
        assert_eq!(eclairer(128, reglage(-0.5, 0.0, 0.0, 0.0)), 92);
        assert_eq!(eclairer(250, reglage(1.0, 0.0, 0.0, 0.0)), 255);
        assert_eq!(eclairer(5, reglage(0.5, 0.0, 0.0, 0.0)), 10);
        assert_eq!(eclairer(0, reglage(1.0, 0.0, 0.0, 0.0)), 0);
    }

    #[test]
    fn contrast_turns_around_the_middle() {
        assert_eq!(eclairer(100, reglage(0.0, 0.5, 0.0, 0.0)), 86);
        assert_eq!(eclairer(155, reglage(0.0, 0.5, 0.0, 0.0)), 169);
        assert_eq!(eclairer(20, reglage(0.0, -1.0, 0.0, 0.0)), 128);
        assert_eq!(eclairer(20, reglage(0.0, 1.0, 0.0, 0.0)), 0);
    }

    #[test]
    fn shadows_and_highlights_only_touch_their_side() {
        let ombres = |v, f| i32::from(eclairer(v, reglage(0.0, 0.0, f, 0.0))) - i32::from(v);
        let hautes = |v, f| i32::from(eclairer(v, reglage(0.0, 0.0, 0.0, f))) - i32::from(v);
        assert_eq!((ombres(0, 1.0), hautes(255, -1.0)), (0, 0));
        assert_eq!((ombres(85, 1.0), ombres(85, -1.0)), (76, -38));
        assert_eq!((hautes(170, -1.0), hautes(170, 1.0)), (-76, 38));
        assert_eq!(hautes(170, -0.5), -38);
        assert!(ombres(230, 1.0) <= 5 && hautes(25, -1.0) >= -5);
        for f in [-1.0, 1.0] {
            for r in [reglage(0.0, 0.0, f, 0.0), reglage(0.0, 0.0, 0.0, f)] {
                let v: Vec<u8> = (0..=255).map(|v| eclairer(v, r)).collect();
                assert!(v.is_sorted(), "{r:?}");
            }
        }
    }

    #[test]
    fn colors_fade_deepen_and_warm() {
        let teinter = |p: [u8; 4], s, t| {
            let mut i = unie(p);
            let z = tout(&i);
            teintes(&mut i, z, s, t);
            i.get_pixel(3, 3).0
        };
        // 0,299 × 200 + 0,587 × 100 + 0,114 × 50.
        assert_eq!(teinter([200, 100, 50, 9], -1.0, 0.0), [124, 124, 124, 9]);
        assert_eq!(teinter([140, 120, 100, 255], 1.0, 0.0), [156, 116, 76, 255]);
        assert_eq!(teinter([100, 100, 100, 255], 0.0, 1.0), [125, 100, 75, 255]);
        assert_eq!(
            teinter([100, 100, 100, 255], 0.0, -1.0),
            [75, 100, 125, 255]
        );
    }

    #[test]
    fn a_zone_limits_a_setting() {
        let mut i = RgbaImage::from_pixel(10, 10, Rgba([200, 0, 0, 255]));
        let z = Pixels {
            x: 2,
            y: 3,
            l: 4,
            h: 5,
        };
        remplir(&mut i, z, [1, 2, 3]);
        for (x, y, p) in i.enumerate_pixels() {
            let dedans = (2..6).contains(&x) && (3..8).contains(&y);
            assert_eq!(
                p.0,
                if dedans {
                    [1, 2, 3, 255]
                } else {
                    [200, 0, 0, 255]
                }
            );
        }
    }

    #[test]
    fn each_point_of_a_zone_takes_its_own_blur() {
        // Rien ne se répète : un point pris ailleurs se verrait.
        let image = RgbaImage::from_fn(60, 40, |x, y| {
            Rgba([(x * 4) as u8, (y * 6) as u8, ((x * y) % 251) as u8, 255])
        });
        let z = Pixels {
            x: 7,
            y: 5,
            l: 30,
            h: 20,
        };
        let dedans = |x: u32, y: u32| (7..37).contains(&x) && (5..25).contains(&y);
        let mut brouillee = image.clone();
        flou(&mut brouillee, z, 50.0);
        let reference = imageops::fast_blur(&image, 3.0);
        let mut nette = image.clone();
        nettete(&mut nette, z, 25.0);
        let douce = imageops::fast_blur(&image, 0.8);
        for (x, y, p) in image.enumerate_pixels() {
            let (b, n) = (brouillee.get_pixel(x, y), nette.get_pixel(x, y));
            if !dedans(x, y) {
                assert_eq!((b, n), (p, p), "{x} {y}");
                continue;
            }
            assert_eq!(b, reference.get_pixel(x, y), "{x} {y}");
            for c in 0..3 {
                let (o, d) = (f32::from(p[c]), f32::from(douce.get_pixel(x, y)[c]));
                assert_eq!(n[c], (o + (o - d) * 0.5).round() as u8, "{x} {y}");
            }
            assert_eq!(n[3], 255);
        }
        // L'opacité ne s'accentue pas.
        let voile = RgbaImage::from_fn(20, 20, |x, _| Rgba([90, 90, 90, (x * 12) as u8]));
        let mut nette = voile.clone();
        let z = tout(&voile);
        nettete(&mut nette, z, 100.0);
        assert!(
            nette
                .pixels()
                .zip(voile.pixels())
                .all(|(n, v)| n[3] == v[3])
        );
    }

    #[test]
    fn a_blur_spreads_and_stays_in_its_zone() {
        let moitie = RgbaImage::from_fn(100, 40, |x, _| {
            Rgba([if x < 50 { 0 } else { 200 }, 0, 0, 255])
        });
        let mut i = moitie.clone();
        let z = Pixels {
            x: 0,
            y: 10,
            l: 100,
            h: 10,
        };
        flou(&mut i, z, 50.0);
        let r = |x, y| i.get_pixel(x, y).0[0];
        assert_eq!((r(0, 15), r(99, 15)), (0, 200));
        assert!((60..=140).contains(&r(50, 15)), "{}", r(50, 15));
        assert!(r(46, 15) > 10 && r(54, 15) < 190);
        for y in [9, 20] {
            assert_eq!((r(49, y), r(50, y)), (0, 200));
        }
        // La force se compte sur le plus grand côté : de même debout.
        let mut debout = imageops::rotate90(&moitie);
        let z = tout(&debout);
        flou(&mut debout, z, 50.0);
        assert!((60..=140).contains(&debout.get_pixel(20, 50).0[0]));
    }

    #[test]
    fn what_is_transparent_does_not_bleed() {
        // Rouge opaque à gauche, vert invisible à droite.
        let i = RgbaImage::from_fn(40, 40, |x, _| {
            Rgba(if x < 20 {
                [200, 0, 0, 255]
            } else {
                [0, 255, 0, 0]
            })
        });
        let mut b = i.clone();
        let z = tout(&b);
        flou(&mut b, z, 50.0);
        let grande = redimensionner(&i, 80, 80);
        let penchee = tourner(&i, 10.0);
        for image in [b, grande, penchee] {
            let visibles = image.pixels().filter(|p| p.0[3] > 30);
            assert!(visibles.clone().count() > 100);
            for p in visibles {
                assert!(p.0[1] <= 4 && p.0[0] >= 190, "{p:?}");
            }
        }
    }

    #[test]
    fn sharpening_widens_an_edge() {
        let mut i = RgbaImage::from_fn(20, 20, |x, _| {
            Rgba([if x < 10 { 80 } else { 160 }, 50, 50, 70])
        });
        let z = Pixels {
            x: 0,
            y: 0,
            l: 20,
            h: 10,
        };
        nettete(&mut i, z, 50.0);
        let p = |x, y| i.get_pixel(x, y).0;
        assert!(p(9, 5)[0] < 75 && p(10, 5)[0] > 165);
        assert_eq!((p(2, 5), p(17, 5)), ([80, 50, 50, 70], [160, 50, 50, 70]));
        assert_eq!((p(9, 15)[0], p(10, 15)[0]), (80, 160));
    }

    #[test]
    fn quarter_turns_are_exact() {
        let i = RgbaImage::from_fn(3, 2, |x, y| Rgba([x as u8, y as u8, 0, 255]));
        let coin = |d| {
            let t = tourner(&i, d);
            (
                t.dimensions(),
                t.get_pixel(0, 0).0[0],
                t.get_pixel(0, 0).0[1],
            )
        };
        assert_eq!(coin(0.0), ((3, 2), 0, 0));
        assert_eq!(coin(90.0), ((2, 3), 0, 1));
        assert_eq!(coin(-90.0), ((2, 3), 2, 0));
        assert_eq!(coin(180.0), ((3, 2), 2, 1));
        assert_eq!(coin(-180.0), ((3, 2), 2, 1));
    }

    #[test]
    fn a_small_angle_crops_without_an_empty_corner() {
        assert_eq!(dedans(100.0, 100.0, 0.0), (100, 100));
        assert_eq!(dedans(1000.0, 500.0, 10f64.to_radians()), (955, 339));
        assert_eq!(dedans(500.0, 1000.0, 10f64.to_radians()), (339, 955));
        assert_eq!(dedans(1000.0, 100.0, 30f64.to_radians()), (100, 57));
        assert_eq!(dedans(100.0, 1000.0, 30f64.to_radians()), (57, 100));
        // De part et d'autre du seuil entre les deux formes : 86,6 pour 100 à 30°.
        assert_eq!(dedans(100.0, 80.0, 30f64.to_radians()), (80, 46));
        assert_eq!(dedans(100.0, 87.0, 30f64.to_radians()), (86, 50));
        let blanche = RgbaImage::from_pixel(120, 80, Rgba([255; 4]));
        for d in [-40.0, -3.0, 7.5, 44.0, 95.0, 170.0] {
            let t = tourner(&blanche, d);
            assert!(t.pixels().all(|p| p.0 == [255; 4]), "{d}");
        }
        // Autour du centre exact : un dégradé se relit sans décalage.
        let i = RgbaImage::from_fn(60, 41, |x, y| Rgba([(x * 4) as u8, (y * 6) as u8, 0, 255]));
        let t = tourner(&i, 20.0);
        let (sin, cos) = 20f64.to_radians().sin_cos();
        let (l, h) = (f64::from(t.width()), f64::from(t.height()));
        for (x, y, p) in t.enumerate_pixels() {
            let (dx, dy) = (f64::from(x) + 0.5 - l / 2.0, f64::from(y) + 0.5 - h / 2.0);
            let rouge = 4.0 * (cos * dx + sin * dy + 29.5);
            let vert = 6.0 * (cos * dy - sin * dx + 20.0);
            assert!((f64::from(p[0]) - rouge).abs() <= 1.0, "{x} {y}");
            assert!((f64::from(p[1]) - vert).abs() <= 1.0, "{x} {y}");
        }
        // Dans le sens des aiguilles : un point en haut part à droite.
        let mut i = RgbaImage::from_pixel(101, 101, Rgba([0, 0, 0, 255]));
        for x in 49..52 {
            for y in 19..22 {
                i.put_pixel(x, y, Rgba([255; 4]));
            }
        }
        let t = tourner(&i, 30.0);
        let (l, h) = t.dimensions();
        let (x, y, _) = t.enumerate_pixels().max_by_key(|p| p.2.0[0]).unwrap();
        assert!(
            (13..=17).contains(&(x as i64 - i64::from(l / 2))),
            "{x} / {l}"
        );
        assert!(
            (24..=28).contains(&(i64::from(h / 2) - y as i64)),
            "{y} / {h}"
        );
    }

    #[test]
    fn between_pixels_is_their_mean() {
        let i = RgbaImage::from_fn(2, 2, |x, y| Rgba([x as u8 * 100, y as u8 * 200, 0, 255]));
        assert_eq!(entre(&i, 0.0, 0.0), [0, 0, 0, 255]);
        assert_eq!(entre(&i, 0.25, 0.5), [25, 100, 0, 255]);
        assert_eq!(entre(&i, 5.0, -3.0), [100, 0, 0, 255]);
        assert_eq!(entre(&unie([9, 9, 9, 0]), 1.5, 1.5), [0; 4]);
    }

    #[test]
    fn mixing_weighs_the_opacity() {
        let (a, b) = (Rgba([100, 0, 0, 255]), Rgba([200, 0, 0, 255]));
        assert_eq!(meler(a, b, 0.0), a);
        assert_eq!(meler(a, b, 0.25).0, [125, 0, 0, 255]);
        assert_eq!(meler(a, b, 1.0), b);
        assert_eq!(meler(a, Rgba([0, 9, 0, 0]), 0.5).0, [100, 0, 0, 128]);
        let vide = Rgba([1, 2, 3, 0]);
        assert_eq!(meler(vide, Rgba([4, 5, 6, 0]), 0.5), vide);
    }

    #[test]
    fn a_plain_background_fills_the_holes() {
        let mut i = RgbaImage::from_fn(2, 1, |x, _| {
            Rgba([200, 100, 0, if x == 0 { 0 } else { 51 }])
        });
        poser_sur(&mut i, [0, 0, 250]);
        assert_eq!(i.get_pixel(0, 0).0, [0, 0, 250, 255]);
        assert_eq!(i.get_pixel(1, 0).0, [40, 20, 200, 255]);
    }

    #[test]
    fn resizing_keeps_a_plain_color() {
        let r = redimensionner(&unie([10, 200, 30, 100]), 3, 21);
        assert_eq!(r.dimensions(), (3, 21));
        assert!(
            r.pixels()
                .all(|p| p.0[3] == 100 && p.0[1].abs_diff(200) <= 2)
        );
    }
}
