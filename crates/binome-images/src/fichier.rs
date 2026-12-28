//! Des octets à l'image, et retour.

use std::io::Cursor;

use image::codecs::{jpeg::JpegEncoder, png::PngEncoder, webp::WebPEncoder};
use image::metadata::Orientation;
use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageReader, Limits, RgbaImage,
};

use crate::calculs;

/// Un fichier plus gros ne se lit pas.
pub const MAX_OCTETS: usize = 50 * 1024 * 1024;
/// Une image plus grande non plus, et aucune opération n'en fait une.
pub const MAX_PIXELS: u64 = 50_000_000;

/// Une image lue : droite, en 8 bits par couleur.
#[derive(Debug, Clone)]
pub struct Lue {
    pub image: RgbaImage,
    /// Son profil de couleur, s'il vaut encore pour ces pixels.
    pub profil: Option<Vec<u8>>,
}

/// Un format écrit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Png,
    /// De 1 à 100.
    Jpeg(u8),
    Webp,
}

impl Format {
    /// D'après l'extension du nom ; `qualite` ne sert qu'à un JPEG.
    pub fn de(nom: &str, qualite: u8) -> Result<Format, String> {
        let extension = nom.rsplit_once('.').map(|(_, e)| e.to_lowercase());
        match extension.as_deref() {
            Some("png") => Ok(Format::Png),
            Some("jpg" | "jpeg") => Ok(Format::Jpeg(qualite.clamp(1, 100))),
            Some("webp") => Ok(Format::Webp),
            _ => Err(format!(
                "« {nom} » : une image s'écrit en .png, .jpg ou .webp."
            )),
        }
    }
}

pub(crate) fn trop_grande(largeur: u64, hauteur: u64) -> Result<(), String> {
    if largeur * hauteur > MAX_PIXELS {
        return Err(format!(
            "Image trop grande : {largeur} × {hauteur} pixels, {} millions au plus.",
            MAX_PIXELS / 1_000_000
        ));
    }
    Ok(())
}

/// Les profils ICC disent leurs couleurs aux octets 16 à 19. Un profil de gris
/// ou de quadrichromie ne vaut plus une fois les pixels en rouge, vert, bleu.
fn profil_utile(profil: Vec<u8>) -> Option<Vec<u8>> {
    (profil.get(16..20) == Some(b"RGB ")).then_some(profil)
}

/// Lit une image, dans le bon sens.
pub fn lire(octets: &[u8]) -> Result<Lue, String> {
    if octets.len() > MAX_OCTETS {
        return Err("Image trop lourde : 50 Mio au plus.".into());
    }
    let illisible = |e: image::ImageError| format!("Cette image ne se lit pas : {e}.");
    let mut lecteur = ImageReader::new(Cursor::new(octets))
        .with_guessed_format()
        .map_err(|e| format!("Cette image ne se lit pas : {e}."))?;
    if lecteur.format().is_none() {
        return Err("Ce fichier n'est pas une image PNG, JPEG, WebP, GIF, BMP ou TIFF.".into());
    }
    let mut bornes = Limits::default();
    bornes.max_alloc = Some(MAX_PIXELS * 16);
    lecteur.limits(bornes);
    let mut decodeur = lecteur.into_decoder().map_err(illisible)?;
    let (l, h) = decodeur.dimensions();
    trop_grande(l.into(), h.into())?;
    // Une métadonnée abîmée n'empêche pas de voir l'image.
    let orientation = decodeur.orientation().unwrap_or(Orientation::NoTransforms);
    let profil = decodeur.icc_profile().ok().flatten();
    let mut image = DynamicImage::from_decoder(decodeur).map_err(illisible)?;
    image.apply_orientation(orientation);
    Ok(Lue {
        image: image.into_rgba8(),
        profil: profil.and_then(profil_utile),
    })
}

/// L'image en octets. Un JPEG n'a pas de transparence : elle devient blanche.
pub fn ecrire(image: &RgbaImage, profil: Option<&[u8]>, format: Format) -> Result<Vec<u8>, String> {
    let mut octets = Vec::new();
    let (l, h) = image.dimensions();
    let opaque = image.pixels().all(|p| p.0[3] == 255);
    let fait = match format {
        Format::Jpeg(_) => {
            let mut plate = image.clone();
            calculs::poser_sur(&mut plate, [255; 3]);
            sans_alpha(plate)
        }
        _ if opaque => sans_alpha(image.clone()),
        _ => (image.as_raw().clone(), ExtendedColorType::Rgba8),
    };
    let (pixels, couleurs) = fait;
    let profil = profil.map(<[u8]>::to_vec);
    fn coder(
        mut codeur: impl ImageEncoder,
        profil: Option<Vec<u8>>,
        (pixels, l, h, couleurs): (&[u8], u32, u32, ExtendedColorType),
    ) -> image::ImageResult<()> {
        if let Some(p) = profil {
            // Tous les formats écrits savent le garder.
            let _ = codeur.set_icc_profile(p);
        }
        codeur.write_image(pixels, l, h, couleurs)
    }
    let quoi = (pixels.as_slice(), l, h, couleurs);
    match format {
        Format::Png => coder(PngEncoder::new(&mut octets), profil, quoi),
        Format::Jpeg(q) => coder(JpegEncoder::new_with_quality(&mut octets, q), profil, quoi),
        Format::Webp => coder(WebPEncoder::new_lossless(&mut octets), profil, quoi),
    }
    .map_err(|e| format!("Image impossible à écrire : {e}."))?;
    Ok(octets)
}

fn sans_alpha(image: RgbaImage) -> (Vec<u8>, ExtendedColorType) {
    let pixels = image.pixels().flat_map(|p| [p.0[0], p.0[1], p.0[2]]);
    (pixels.collect(), ExtendedColorType::Rgb8)
}

/// L'image, `cote` pixels au plus de côté ; jamais agrandie.
pub fn reduire(image: &RgbaImage, cote: u32) -> RgbaImage {
    let (l, h) = image.dimensions();
    let grand = l.max(h);
    if grand <= cote {
        return image.clone();
    }
    let a = |n: u32| (u64::from(n) * u64::from(cote) / u64::from(grand)).max(1) as u32;
    calculs::redimensionner(image, a(l), a(h))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn damier() -> RgbaImage {
        RgbaImage::from_fn(6, 4, |x, y| Rgba([x as u8 * 40, y as u8 * 60, 90, 255]))
    }

    /// Un segment EXIF qui ne dit que l'orientation, posé après l'en-tête.
    fn avec_orientation(jpeg: &[u8], sens: u8) -> Vec<u8> {
        let mut exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
        exif.extend([sens, 0, 0, 0, 0, 0, 0, 0]);
        let mut out = jpeg[..2].to_vec();
        out.extend([0xff, 0xe1]);
        out.extend((exif.len() as u16 + 2).to_be_bytes());
        out.extend(exif);
        out.extend(&jpeg[2..]);
        out
    }

    fn profil(couleurs: &[u8; 4]) -> Vec<u8> {
        let mut p = vec![0; 128];
        p[16..20].copy_from_slice(couleurs);
        p
    }

    #[test]
    fn lossless_formats_come_back_the_same_with_their_profile() {
        let mut trouee = damier();
        trouee.put_pixel(2, 2, Rgba([10, 20, 30, 77]));
        for image in [damier(), trouee] {
            for format in [Format::Png, Format::Webp] {
                let p = profil(b"RGB ");
                let lue = lire(&ecrire(&image, Some(&p), format).unwrap()).unwrap();
                assert_eq!(lue.image, image, "{format:?}");
                assert_eq!(lue.profil, Some(p), "{format:?}");
                let sans = lire(&ecrire(&image, None, format).unwrap()).unwrap();
                assert_eq!(sans.profil, None);
            }
        }
        assert_eq!(profil_utile(profil(b"GRAY")), None);
        assert_eq!(profil_utile(vec![1; 19]), None);
    }

    #[test]
    fn an_opaque_image_is_written_without_transparency() {
        let png = ecrire(&damier(), None, Format::Png).unwrap();
        assert_eq!(png[25], 2, "rouge, vert, bleu");
        let mut trouee = damier();
        trouee.put_pixel(0, 0, Rgba([0; 4]));
        assert_eq!(ecrire(&trouee, None, Format::Png).unwrap()[25], 6);
    }

    #[test]
    fn a_jpeg_turns_what_is_transparent_white_and_keeps_its_profile() {
        let vide = RgbaImage::new(16, 16);
        let p = profil(b"RGB ");
        let jpeg = ecrire(&vide, Some(&p), Format::Jpeg(90)).unwrap();
        let lue = lire(&jpeg).unwrap();
        assert!(lue.image.pixels().all(|p| p.0 == [255; 4]));
        assert_eq!(lue.profil, Some(p));
        let bruit = RgbaImage::from_fn(64, 64, |x, y| {
            let v = (x * 7919 + y * 104_729) as u8;
            Rgba([v, v.wrapping_mul(31), v.wrapping_mul(17), 255])
        });
        let poids = |q| ecrire(&bruit, None, Format::Jpeg(q)).unwrap().len();
        assert!(poids(20) < poids(90));
    }

    #[test]
    fn a_photo_is_put_upright() {
        // À gauche noir, à droite blanc.
        let couchee = RgbaImage::from_fn(32, 16, |x, _| {
            Rgba(if x < 16 { [0, 0, 0, 255] } else { [255; 4] })
        });
        let jpeg = ecrire(&couchee, None, Format::Jpeg(95)).unwrap();
        // 6 : un quart de tour à droite pour la redresser.
        let droite = lire(&avec_orientation(&jpeg, 6)).unwrap().image;
        assert_eq!(droite.dimensions(), (16, 32));
        assert!(droite.get_pixel(8, 2).0[0] < 20 && droite.get_pixel(8, 29).0[0] > 235);
    }

    #[test]
    fn what_is_not_a_usable_image_says_why() {
        let e = |o: &[u8]| lire(o).unwrap_err();
        assert!(e(b"bonjour").starts_with("Ce fichier n'est pas une image PNG"));
        let png = ecrire(&damier(), None, Format::Png).unwrap();
        assert!(e(&png[..40]).starts_with("Cette image ne se lit pas : "));
        assert_eq!(
            e(&vec![0; MAX_OCTETS + 1]),
            "Image trop lourde : 50 Mio au plus."
        );
        assert!(!e(&vec![0; MAX_OCTETS]).contains("lourde"));
        assert_eq!(MAX_OCTETS, 52_428_800);
        assert!(trop_grande(10_000, 5_000).is_ok());
        assert_eq!(
            trop_grande(10_000, 5_001).unwrap_err(),
            "Image trop grande : 10000 × 5001 pixels, 50 millions au plus."
        );
        // L'en-tête suffit : rien n'est décompressé.
        let mut geante = png;
        geante[16..20].copy_from_slice(&60_000u32.to_be_bytes());
        geante[20..24].copy_from_slice(&60_000u32.to_be_bytes());
        assert!(lire(&geante).is_err());
    }

    #[test]
    fn a_format_comes_from_the_name() {
        assert_eq!(Format::de("a/b.PNG", 90), Ok(Format::Png));
        assert_eq!(Format::de("b.jpg", 0), Ok(Format::Jpeg(1)));
        assert_eq!(Format::de("b.jpeg", 200), Ok(Format::Jpeg(100)));
        assert_eq!(Format::de("b.webp", 90), Ok(Format::Webp));
        for nom in ["b.gif", "png", ""] {
            let e = Format::de(nom, 90).unwrap_err();
            assert!(e.contains(".png, .jpg ou .webp"), "{e}");
        }
    }

    #[test]
    fn a_preview_only_gets_smaller() {
        let i = RgbaImage::from_pixel(400, 100, Rgba([9, 8, 7, 255]));
        assert_eq!(reduire(&i, 200).dimensions(), (200, 50));
        assert_eq!(reduire(&i, 2).dimensions(), (2, 1));
        assert_eq!(reduire(&i, 400), i);
        assert_eq!(reduire(&i, 900).dimensions(), (400, 100));
    }
}
