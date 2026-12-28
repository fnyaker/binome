//! Une partie d'image : `[x, y, largeur, hauteur]`, de 0 à 1. Et l'aller-retour
//! d'une zone chez un modèle (docs/images.md § 4) : il reçoit un carré autour
//! d'elle, et rien ne change en dehors.

use image::{Rgba, RgbaImage};

use crate::calculs;

/// Le côté du carré envoyé à un modèle : la taille que tous connaissent.
pub const COTE_MODELE: u32 = 1024;
/// Le bord fondu, au plus, en pixels.
const FONDU_MAX: f32 = 32.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zone {
    pub x: f64,
    pub y: f64,
    pub largeur: f64,
    pub hauteur: f64,
}

/// La même, en pixels : au moins un, jamais hors de l'image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pixels {
    pub(crate) x: u32,
    pub(crate) y: u32,
    pub(crate) l: u32,
    pub(crate) h: u32,
}

impl Zone {
    pub const TOUT: Zone = Zone {
        x: 0.0,
        y: 0.0,
        largeur: 1.0,
        hauteur: 1.0,
    };

    pub(crate) fn pixels(&self, (l, h): (u32, u32)) -> Pixels {
        let cote = |debut: f64, taille: f64, n: u32| {
            let a = ((debut * f64::from(n)).round() as u32).min(n - 1);
            let b = (((debut + taille) * f64::from(n)).round() as u32).clamp(a + 1, n);
            (a, b - a)
        };
        let (x, l) = cote(self.x, self.largeur, l);
        let (y, h) = cote(self.y, self.hauteur, h);
        Pixels { x, y, l, h }
    }
}

/// Le carré qu'un modèle reçoit ; il peut dépasser d'une image trop étroite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cadre {
    x: i64,
    y: i64,
    cote: u32,
    zone: Pixels,
}

impl Cadre {
    /// La zone et la moitié d'elle autour, au moins 512 pixels si l'image les
    /// a ; l'image entière si la zone n'entre pas dans un carré.
    pub fn autour(image: &RgbaImage, zone: Zone) -> Cadre {
        let (l, h) = image.dimensions();
        let zone = zone.pixels((l, h));
        let grand = zone.l.max(zone.h);
        let petit = l.min(h);
        let cote = if grand > petit {
            l.max(h)
        } else {
            (grand + grand / 2).max(512).min(petit)
        };
        let debut = |z: u32, taille: u32, n: u32| {
            let (n, cote) = (i64::from(n), i64::from(cote));
            match n - cote {
                manque @ ..0 => manque / 2,
                libre => (i64::from(z) + i64::from(taille) / 2 - cote / 2).clamp(0, libre),
            }
        };
        Cadre {
            x: debut(zone.x, zone.l, l),
            y: debut(zone.y, zone.h, h),
            cote,
            zone,
        }
    }

    /// La zone dans ce carré : à dire au modèle qui ne prend pas de masque.
    pub fn zone(&self) -> Zone {
        let part = |de: i64, n: u32| (de as f64 / f64::from(n)).clamp(0.0, 1.0);
        Zone {
            x: part(i64::from(self.zone.x) - self.x, self.cote),
            y: part(i64::from(self.zone.y) - self.y, self.cote),
            largeur: part(i64::from(self.zone.l), self.cote),
            hauteur: part(i64::from(self.zone.h), self.cote),
        }
    }

    /// Ce carré, à la taille du modèle. Hors de l'image, son bord se répète.
    pub fn extraire(&self, image: &RgbaImage) -> RgbaImage {
        let (l, h) = image.dimensions();
        let ici =
            |debut: i64, i: u32, n: u32| (debut + i64::from(i)).clamp(0, i64::from(n) - 1) as u32;
        let carre = RgbaImage::from_fn(self.cote, self.cote, |i, j| {
            *image.get_pixel(ici(self.x, i, l), ici(self.y, j, h))
        });
        calculs::redimensionner(&carre, COTE_MODELE, COTE_MODELE)
    }

    /// Le masque : la zone est transparente pour OpenAI, blanche pour les
    /// serveurs qui lisent un masque en gris.
    pub fn masque(&self) -> RgbaImage {
        let k = f64::from(COTE_MODELE) / f64::from(self.cote);
        let entre = |i: u32, debut: i64, z: u32, taille: u32| {
            let p = f64::from(i) + 0.5;
            let a = (i64::from(z) - debut) as f64 * k;
            p > a && p < a + f64::from(taille) * k
        };
        RgbaImage::from_fn(COTE_MODELE, COTE_MODELE, |i, j| {
            let dedans = entre(i, self.x, self.zone.x, self.zone.l)
                && entre(j, self.y, self.zone.y, self.zone.h);
            Rgba(if dedans {
                [255, 255, 255, 0]
            } else {
                [0, 0, 0, 255]
            })
        })
    }

    /// L'image, sa zone remplacée par celle du carré rendu, d'un bord fondu.
    pub fn recoller(&self, image: &RgbaImage, rendu: &RgbaImage) -> RgbaImage {
        let rendu = calculs::redimensionner(rendu, self.cote, self.cote);
        let (l, h) = image.dimensions();
        let z = self.zone;
        let fondu = (z.l.min(z.h) as f32 / 16.0).min(FONDU_MAX);
        // La distance au bord de la zone ; le bord de l'image n'en est pas un.
        let poids = |i: u32, debut: u32, taille: u32, n: u32| {
            let avant = if debut == 0 {
                f32::MAX
            } else {
                (i - debut) as f32 + 0.5
            };
            let apres = if debut + taille == n {
                f32::MAX
            } else {
                (debut + taille - i) as f32 - 0.5
            };
            (avant.min(apres) / fondu).min(1.0)
        };
        let mut out = image.clone();
        for y in z.y..z.y + z.h {
            for x in z.x..z.x + z.l {
                let t = poids(x, z.x, z.l, l).min(poids(y, z.y, z.h, h));
                let n = rendu.get_pixel(
                    (i64::from(x) - self.x) as u32,
                    (i64::from(y) - self.y) as u32,
                );
                let p = out.get_pixel_mut(x, y);
                *p = calculs::meler(*p, *n, t);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(x: f64, y: f64, largeur: f64, hauteur: f64) -> Zone {
        Zone {
            x,
            y,
            largeur,
            hauteur,
        }
    }

    fn cadre(l: u32, h: u32, z: Zone) -> (i64, i64, u32) {
        let c = Cadre::autour(&RgbaImage::new(l, h), z);
        (c.x, c.y, c.cote)
    }

    #[test]
    fn a_zone_in_pixels_stays_in_the_image() {
        let p = |z: Zone, d| {
            let p = z.pixels(d);
            (p.x, p.y, p.l, p.h)
        };
        assert_eq!(p(Zone::TOUT, (30, 20)), (0, 0, 30, 20));
        assert_eq!(p(zone(0.1, 0.5, 0.2, 0.25), (100, 40)), (10, 20, 20, 10));
        assert_eq!(p(zone(1.0, 1.0, 0.0, 0.0), (100, 40)), (99, 39, 1, 1));
        assert_eq!(p(zone(0.5, 0.5, 0.0, 0.0), (100, 40)), (50, 20, 1, 1));
        assert_eq!(p(zone(0.9, 0.9, 0.5, 0.5), (10, 10)), (9, 9, 1, 1));
    }

    #[test]
    fn a_model_receives_a_square_around_the_zone() {
        // 600 pixels de zone : 900 de côté, centré.
        assert_eq!(
            cadre(3000, 2000, zone(0.4, 0.4, 0.2, 0.1)),
            (1050, 450, 900)
        );
        // Une petite zone garde de quoi comprendre autour d'elle.
        assert_eq!(cadre(3000, 2000, zone(0.0, 0.0, 0.01, 0.01)), (0, 0, 512));
        assert_eq!(
            cadre(3000, 2000, zone(0.99, 0.99, 0.01, 0.01)),
            (2488, 1488, 512)
        );
        // Une petite image donne ce qu'elle a.
        assert_eq!(cadre(300, 200, zone(0.5, 0.5, 0.1, 0.1)), (65, 0, 200));
        assert_eq!(cadre(300, 200, zone(0.0, 0.0, 0.5, 1.0)), (0, 0, 200));
        // Une zone plus longue que le petit côté : tout, avec des marges.
        assert_eq!(cadre(300, 200, Zone::TOUT), (0, -50, 300));
        assert_eq!(cadre(200, 300, Zone::TOUT), (-50, 0, 300));
    }

    #[test]
    fn the_zone_is_told_inside_its_square() {
        let z = |l, h, z| {
            let z = Cadre::autour(&RgbaImage::new(l, h), z).zone();
            [z.x, z.y, z.largeur, z.hauteur]
        };
        let neuviemes = [1.5, 3.5, 6.0, 2.0].map(|n: f64| n / 9.0);
        assert_eq!(z(3000, 2000, zone(0.4, 0.4, 0.2, 0.1)), neuviemes);
        // Une image large flotte au milieu de son carré.
        assert_eq!(z(300, 200, Zone::TOUT), [0.0, 1.0 / 6.0, 1.0, 2.0 / 3.0]);
    }

    #[test]
    fn the_margins_repeat_the_edge() {
        let i = RgbaImage::from_fn(200, 100, |_, y| {
            Rgba([if y < 50 { 0 } else { 200 }, 0, 0, 255])
        });
        let e = Cadre::autour(&i, Zone::TOUT).extraire(&i);
        assert_eq!(e.dimensions(), (1024, 1024));
        assert_eq!(e.get_pixel(500, 3).0, [0, 0, 0, 255]);
        assert_eq!(e.get_pixel(500, 1020).0, [200, 0, 0, 255]);
        let c = Cadre::autour(&i, zone(0.0, 0.0, 0.25, 0.5));
        let e = c.extraire(&i);
        assert_eq!(e.get_pixel(0, 400).0[0], 0);
        assert_eq!(e.get_pixel(0, 700).0[0], 200);
    }

    #[test]
    fn the_mask_opens_the_zone_for_both_kinds_of_servers() {
        let i = RgbaImage::new(1024, 1024);
        let m = Cadre::autour(&i, zone(0.25, 0.5, 0.75, 0.5)).masque();
        let (ouvert, ferme) = (Rgba([255, 255, 255, 0]), Rgba([0, 0, 0, 255]));
        assert_eq!(m.dimensions(), (1024, 1024));
        for (x, y, attendu) in [
            (256, 512, ouvert),
            (1023, 1023, ouvert),
            (255, 700, ferme),
            (700, 511, ferme),
        ] {
            assert_eq!(*m.get_pixel(x, y), attendu, "{x} {y}");
        }
        // Un point du masque à moitié dans la zone reste fermé.
        let part = |n: f64| n / 2048.0;
        let z = zone(part(301.0), part(301.0), part(1400.0), part(1400.0));
        let m = Cadre::autour(&RgbaImage::new(2048, 2048), z).masque();
        let ouverts = (0..1024).filter(|x| m.get_pixel(*x, 500) == &ouvert);
        assert_eq!(ouverts.collect::<Vec<_>>(), (151..850).collect::<Vec<_>>());
        // Dans une image large, la bande ouverte est au milieu du carré.
        let m = Cadre::autour(&RgbaImage::new(200, 100), Zone::TOUT).masque();
        let ouverts = (0..1024).filter(|y| m.get_pixel(9, *y) == &ouvert);
        assert_eq!(ouverts.collect::<Vec<_>>(), (256..768).collect::<Vec<_>>());
    }

    #[test]
    fn nothing_changes_outside_the_zone() {
        let i = RgbaImage::from_fn(640, 480, |x, y| Rgba([x as u8, y as u8, 3, 255]));
        let c = Cadre::autour(&i, zone(0.25, 0.25, 0.5, 0.5));
        let rouge = RgbaImage::from_pixel(1024, 1024, Rgba([255, 0, 0, 255]));
        let out = c.recoller(&i, &rouge);
        for (x, y, p) in out.enumerate_pixels() {
            if !((160..480).contains(&x) && (120..360).contains(&y)) {
                assert_eq!(p, i.get_pixel(x, y), "{x} {y}");
            }
        }
        assert_eq!(out.get_pixel(320, 240).0, [255, 0, 0, 255]);
        // Le bord se fond, sur un seizième de la zone (15 pixels).
        let bleu = |x: u32| out.get_pixel(x, 240).0[2];
        assert_eq!(bleu(160), 3);
        assert!(out.get_pixel(167, 240).0[1] > 100 && out.get_pixel(167, 240).0[1] < 140);
        assert_eq!(out.get_pixel(175, 240).0[1], 0);
        assert_eq!(out.get_pixel(464, 240).0[1], 0);
        assert!(out.get_pixel(479, 240).0[1] > 200);
        // Autant d'un bord que de l'autre.
        let noire = RgbaImage::from_pixel(640, 480, Rgba([0, 0, 0, 255]));
        let out = c.recoller(&noire, &rouge);
        for i in 0..20 {
            let [a, b, haut, bas] = [
                (160 + i, 240),
                (479 - i, 240),
                (320, 120 + i),
                (320, 359 - i),
            ]
            .map(|(x, y)| out.get_pixel(x, y).0[0]);
            assert_eq!((a, haut), (b, bas), "{i}");
        }
    }

    #[test]
    fn the_edge_of_the_image_does_not_fade() {
        let i = RgbaImage::from_pixel(300, 200, Rgba([0, 0, 0, 255]));
        let blanc = RgbaImage::from_pixel(64, 64, Rgba([255; 4]));
        let tout = Cadre::autour(&i, Zone::TOUT).recoller(&i, &blanc);
        assert!(tout.pixels().all(|p| p.0 == [255; 4]));
        // Un grand bord fondu s'arrête à 32 pixels.
        let i = RgbaImage::from_pixel(1200, 1200, Rgba([0, 0, 0, 255]));
        let c = Cadre::autour(&i, zone(0.0, 0.0, 0.9, 0.9)).recoller(&i, &blanc);
        assert_eq!(c.get_pixel(0, 0).0, [255; 4]);
        assert_eq!(c.get_pixel(1047, 500).0, [255; 4]);
        assert!(c.get_pixel(1050, 500).0[0] < 255);
    }
}
