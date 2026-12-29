//! Les images jointes aux messages (voir `docs/captures.md`) : leur type se lit
//! dans leur contenu, jamais dans leur nom ni dans ce qu'annonce l'expéditeur.

use binome_langue::tr;

/// Un type d'image accepté : ceux que les modèles lisent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sorte {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl Sorte {
    pub const TOUTES: [Sorte; 4] = [Sorte::Png, Sorte::Jpeg, Sorte::Gif, Sorte::Webp];

    pub fn mime(self) -> &'static str {
        match self {
            Sorte::Png => "image/png",
            Sorte::Jpeg => "image/jpeg",
            Sorte::Gif => "image/gif",
            Sorte::Webp => "image/webp",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Sorte::Png => "png",
            Sorte::Jpeg => "jpg",
            Sorte::Gif => "gif",
            Sorte::Webp => "webp",
        }
    }
}

/// Le type d'une image d'après ses premiers octets, ou pourquoi elle est
/// refusée. Un SVG l'est toujours : c'est un document qui peut porter du code.
pub fn reconnaitre(octets: &[u8]) -> Result<Sorte, String> {
    match octets {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => return Ok(Sorte::Png),
        [0xff, 0xd8, 0xff, ..] => return Ok(Sorte::Jpeg),
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => return Ok(Sorte::Gif),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => {
            return Ok(Sorte::Webp);
        }
        _ => {}
    }
    let debut = String::from_utf8_lossy(&octets[..octets.len().min(1024)]).to_lowercase();
    Err(if debut.contains("<svg") {
        tr!("Image SVG refusée : elle peut contenir du code. Convertis-la en PNG.").into()
    } else {
        tr!("Ce fichier n'est pas une image PNG, JPEG, GIF ou WebP.").into()
    })
}

/// Au plus autant de caractères dans le nom d'une image.
const MAX_NOM: usize = 100;

/// Le nom d'une image, pour l'affichage et pour l'agent : sans dossier ni
/// caractère de contrôle, jamais vide.
pub fn nom_propre(nom: &str) -> String {
    let nom: String = nom
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NOM)
        .collect();
    match nom.trim() {
        "" => "image".into(),
        nom => nom.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_type_comes_from_the_content() {
        let cas: [(&[u8], Sorte); 5] = [
            (b"\x89PNG\r\n\x1a\nsuite", Sorte::Png),
            (b"\xff\xd8\xff\xe0", Sorte::Jpeg),
            (b"GIF87a", Sorte::Gif),
            (b"GIF89a..", Sorte::Gif),
            (b"RIFF\x01\x02\x03\x04WEBPVP8 ", Sorte::Webp),
        ];
        for (octets, sorte) in cas {
            assert_eq!(reconnaitre(octets), Ok(sorte));
        }
        // Un autre RIFF (un son), un début tronqué, un texte, rien.
        for octets in [
            &b"RIFF\x01\x02\x03\x04WAVEfmt "[..],
            b"\x89PNG",
            b"bonjour",
            b"",
        ] {
            let e = reconnaitre(octets).unwrap_err();
            assert!(e.contains("PNG, JPEG, GIF ou WebP"), "{e}");
        }
    }

    #[test]
    fn an_svg_is_refused_and_told_why() {
        for svg in [
            "<svg xmlns='http://www.w3.org/2000/svg'><script/></svg>",
            "<?xml version='1.0'?>\n<!-- x -->\n<SVG/>",
        ] {
            let e = reconnaitre(svg.as_bytes()).unwrap_err();
            assert!(e.contains("SVG refusée"), "{e}");
        }
    }

    #[test]
    fn each_type_has_its_mime_and_extension() {
        let tous: Vec<_> = Sorte::TOUTES
            .iter()
            .map(|s| (s.mime(), s.extension()))
            .collect();
        assert_eq!(
            tous,
            [
                ("image/png", "png"),
                ("image/jpeg", "jpg"),
                ("image/gif", "gif"),
                ("image/webp", "webp"),
            ]
        );
    }

    #[test]
    fn a_name_is_short_and_has_no_folder() {
        assert_eq!(nom_propre("capture 1.png"), "capture 1.png");
        assert_eq!(nom_propre("../../etc/a\n.png"), "a.png");
        assert_eq!(nom_propre("C:\\photos\\b.jpg"), "b.jpg");
        assert_eq!(nom_propre(" \t"), "image");
        assert_eq!(nom_propre("dossier/"), "image");
        assert_eq!(nom_propre(&"é".repeat(200)), "é".repeat(100));
    }
}
