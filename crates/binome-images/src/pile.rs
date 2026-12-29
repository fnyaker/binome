//! La pile d'opérations (docs/images.md § 2) : lue d'un JSON que l'humain ou un
//! agent a écrit, donc vérifiée champ par champ, puis appliquée dans l'ordre.

use binome_langue::tr;
use image::{RgbaImage, imageops};
use serde_json::{Map, Value};

use crate::calculs::{self, Lumiere};
use crate::fichier::trop_grande;
use crate::fond;
use crate::zone::Zone;

/// Une pile plus longue est refusée.
pub const MAX_OPERATIONS: usize = 50;
/// Le plus grand côté d'une image redimensionnée.
const MAX_COTE: f64 = 10_000.0;
/// Ce qui passe pour la couleur du fond, sans autre précision.
const TOLERANCE: f64 = 15.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sens {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Operation {
    Recadrer(Zone),
    /// En degrés, dans le sens des aiguilles d'une montre.
    Tourner(f64),
    Retourner(Sens),
    Redimensionner {
        largeur: Option<u32>,
        hauteur: Option<u32>,
    },
    Lumiere(Lumiere, Zone),
    Couleurs {
        saturation: f32,
        temperature: f32,
        zone: Zone,
    },
    Nettete(f32, Zone),
    Flou(f32, Zone),
    Cacher([u8; 3], Zone),
    FondTransparent {
        couleur: Option<[u8; 3]>,
        tolerance: f32,
    },
    FondUni([u8; 3]),
}

/// Les noms, comme le JSON les écrit.
const NOMS: &str = "recadrer, tourner, retourner, redimensionner, lumiere, couleurs, nettete, flou, cacher, fondTransparent, fondUni";

/// `[x, y, largeur, hauteur]`, de 0 à 1.
pub fn lire_zone(v: &Value) -> Result<Zone, String> {
    let faux = || tr!("« zone » est [x, y, largeur, hauteur], de 0 à 1.").to_string();
    let n: Vec<f64> = v
        .as_array()
        .ok_or_else(faux)?
        .iter()
        .filter_map(Value::as_f64)
        .collect();
    let [x, y, largeur, hauteur] = n[..] else {
        return Err(faux());
    };
    // De quoi absorber un arrondi : 0,7 + 0,3 dépasse un peu 1.
    let entre = |debut: f64, taille: f64| {
        (0.0..=1.0).contains(&debut) && taille > 0.0 && debut + taille <= 1.001
    };
    if v.as_array().is_some_and(|a| a.len() != 4) || !entre(x, largeur) || !entre(y, hauteur) {
        return Err(faux());
    }
    Ok(Zone {
        x,
        y,
        largeur,
        hauteur,
    })
}

/// Les champs d'une opération ; ceux qu'on n'a pas lus sont une erreur.
struct Champs<'a> {
    m: &'a Map<String, Value>,
    lus: Vec<&'static str>,
}

impl<'a> Champs<'a> {
    fn prendre(&mut self, nom: &'static str) -> Option<&'a Value> {
        self.lus.push(nom);
        self.m.get(nom).filter(|v| !v.is_null())
    }

    fn nombre(&mut self, nom: &'static str, min: f64, max: f64) -> Result<Option<f64>, String> {
        let Some(v) = self.prendre(nom) else {
            return Ok(None);
        };
        let n = v.as_f64().filter(|n| (min..=max).contains(n));
        n.map(Some)
            .ok_or_else(|| tr!("« {nom} » est un nombre de {min} à {max}."))
    }

    fn demande(&mut self, nom: &'static str, min: f64, max: f64) -> Result<f64, String> {
        self.nombre(nom, min, max)?
            .ok_or_else(|| tr!("« {nom} » manque."))
    }

    /// De −100 à 100, rendu de −1 à 1 ; absent : 0.
    fn reglage(&mut self, nom: &'static str) -> Result<f32, String> {
        Ok((self.nombre(nom, -100.0, 100.0)?.unwrap_or(0.0) / 100.0) as f32)
    }

    fn zone(&mut self) -> Result<Option<Zone>, String> {
        self.prendre("zone").map(lire_zone).transpose()
    }

    fn zone_ou_tout(&mut self) -> Result<Zone, String> {
        Ok(self.zone()?.unwrap_or(Zone::TOUT))
    }

    fn zone_demandee(&mut self) -> Result<Zone, String> {
        self.zone()?.ok_or_else(|| tr!("« zone » manque.").into())
    }

    fn couleur(&mut self) -> Result<Option<[u8; 3]>, String> {
        let Some(v) = self.prendre("couleur") else {
            return Ok(None);
        };
        let hexa = v.as_str().and_then(|t| t.strip_prefix('#'));
        hexa.filter(|t| t.len() == 6 && t.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|t| u32::from_str_radix(t, 16).ok())
            .map(|n| Some([(n >> 16) as u8, (n >> 8) as u8, n as u8]))
            .ok_or_else(|| tr!("« couleur » s'écrit #rrvvbb.").into())
    }
}

/// `None` : elle est masquée, donc vérifiée mais pas appliquée.
fn lire_operation(v: &Value) -> Result<Option<Operation>, String> {
    let m = v
        .as_object()
        .ok_or(tr!("Une opération est un objet JSON."))?;
    let mut c = Champs {
        m,
        lus: vec!["op", "id"],
    };
    let masquee = c.prendre("masquee") == Some(&Value::Bool(true));
    let nom = m.get("op").and_then(Value::as_str).unwrap_or_default();
    let op = match nom {
        "recadrer" => Operation::Recadrer(c.zone_demandee()?),
        "tourner" => Operation::Tourner(c.demande("degres", -180.0, 180.0)?),
        "retourner" => match c.prendre("sens").and_then(Value::as_str) {
            Some("horizontal") => Operation::Retourner(Sens::Horizontal),
            Some("vertical") => Operation::Retourner(Sens::Vertical),
            _ => return Err(tr!("« sens » est horizontal ou vertical.").into()),
        },
        "redimensionner" => {
            let mut cote = |nom| -> Result<Option<u32>, String> {
                Ok(c.nombre(nom, 1.0, MAX_COTE)?.map(|n| n.round() as u32))
            };
            let (largeur, hauteur) = (cote("largeur")?, cote("hauteur")?);
            if largeur.is_none() && hauteur.is_none() {
                return Err(tr!("donne « largeur », « hauteur » ou les deux.").into());
            }
            Operation::Redimensionner { largeur, hauteur }
        }
        "lumiere" => {
            let r = Lumiere {
                exposition: c.reglage("exposition")?,
                contraste: c.reglage("contraste")?,
                ombres: c.reglage("ombres")?,
                hautes: c.reglage("hautesLumieres")?,
            };
            Operation::Lumiere(r, c.zone_ou_tout()?)
        }
        "couleurs" => Operation::Couleurs {
            saturation: c.reglage("saturation")?,
            temperature: c.reglage("temperature")?,
            zone: c.zone_ou_tout()?,
        },
        "nettete" => Operation::Nettete(c.demande("force", 0.0, 100.0)? as f32, c.zone_ou_tout()?),
        "flou" => Operation::Flou(c.demande("force", 0.0, 100.0)? as f32, c.zone_ou_tout()?),
        "cacher" => Operation::Cacher(c.couleur()?.unwrap_or_default(), c.zone_demandee()?),
        "fondTransparent" => Operation::FondTransparent {
            couleur: c.couleur()?,
            tolerance: c.nombre("tolerance", 0.0, 100.0)?.unwrap_or(TOLERANCE) as f32,
        },
        "fondUni" => Operation::FondUni(c.couleur()?.ok_or(tr!("« couleur » manque."))?),
        _ => return Err(tr!("« op » est l'une de : {NOMS}.")),
    };
    if let Some(autre) = m.keys().find(|k| !c.lus.contains(&k.as_str())) {
        return Err(tr!("champ inconnu pour {nom} : « {autre} »."));
    }
    Ok((!masquee).then_some(op))
}

/// Une pile écrite en JSON ; l'erreur dit laquelle est fausse. Une opération
/// masquée est laissée de côté.
pub fn lire_pile(v: &Value) -> Result<Vec<Operation>, String> {
    let liste = match v {
        Value::Null => return Ok(Vec::new()),
        Value::Array(l) => l,
        _ => return Err(tr!("« operations » est une liste.").into()),
    };
    if liste.len() > MAX_OPERATIONS {
        return Err(tr!("{MAX_OPERATIONS} opérations au plus."));
    }
    let lues = liste
        .iter()
        .enumerate()
        .map(|(i, v)| lire_operation(v).map_err(|e| tr!("Opération {} : {e}", i + 1)));
    Ok(lues
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .collect())
}

/// Applique la pile, dans l'ordre.
pub fn appliquer(mut image: RgbaImage, pile: &[Operation]) -> Result<RgbaImage, String> {
    for op in pile {
        image = une(image, op)?;
    }
    Ok(image)
}

fn une(mut image: RgbaImage, op: &Operation) -> Result<RgbaImage, String> {
    let taille = image.dimensions();
    match op {
        Operation::Recadrer(z) => {
            let z = z.pixels(taille);
            return Ok(imageops::crop_imm(&image, z.x, z.y, z.l, z.h).to_image());
        }
        Operation::Tourner(d) => return Ok(calculs::tourner(&image, *d)),
        Operation::Retourner(Sens::Horizontal) => imageops::flip_horizontal_in_place(&mut image),
        Operation::Retourner(Sens::Vertical) => imageops::flip_vertical_in_place(&mut image),
        Operation::Redimensionner { largeur, hauteur } => {
            let (l, h) = (f64::from(taille.0), f64::from(taille.1));
            let suivre = |voulu: u32, de: f64, autre: f64| {
                ((f64::from(voulu) * autre / de).round() as u32).max(1)
            };
            let (nl, nh) = match (*largeur, *hauteur) {
                (Some(a), Some(b)) => (a, b),
                (Some(a), None) => (a, suivre(a, l, h)),
                (None, Some(b)) => (suivre(b, h, l), b),
                (None, None) => taille,
            };
            trop_grande(nl.into(), nh.into())?;
            return Ok(calculs::redimensionner(&image, nl, nh));
        }
        Operation::Lumiere(r, z) => calculs::lumiere(&mut image, z.pixels(taille), *r),
        Operation::Couleurs {
            saturation,
            temperature,
            zone,
        } => calculs::teintes(&mut image, zone.pixels(taille), *saturation, *temperature),
        Operation::Nettete(f, z) => calculs::nettete(&mut image, z.pixels(taille), *f),
        Operation::Flou(f, z) => calculs::flou(&mut image, z.pixels(taille), *f),
        Operation::Cacher(c, z) => calculs::remplir(&mut image, z.pixels(taille), *c),
        Operation::FondTransparent { couleur, tolerance } => {
            fond::effacer(&mut image, *couleur, *tolerance);
        }
        Operation::FondUni(c) => calculs::poser_sur(&mut image, *c),
    }
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use serde_json::json;

    fn faire(image: RgbaImage, pile: Value) -> RgbaImage {
        appliquer(image, &lire_pile(&pile).unwrap()).unwrap()
    }

    fn faux(op: Value) -> String {
        lire_pile(&json!([op])).unwrap_err()
    }

    /// Chaque pixel dit où il était.
    fn carte(l: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(l, h, |x, y| Rgba([x as u8, y as u8, 100, 255]))
    }

    #[test]
    fn a_stack_applies_in_order() {
        let i = faire(
            carte(100, 50),
            json!([
                { "op": "recadrer", "zone": [0.5, 0, 0.5, 1] },
                { "op": "retourner", "sens": "horizontal" },
                { "op": "retourner", "sens": "vertical" },
                { "op": "tourner", "degres": 90 },
            ]),
        );
        assert_eq!(i.dimensions(), (50, 50));
        // Le coin en haut à gauche vient du bas de l'image retournée.
        assert_eq!(i.get_pixel(0, 0).0[..2], [99, 0]);
        assert_eq!(i.get_pixel(49, 49).0[..2], [50, 49]);
        assert_eq!(faire(carte(4, 4), json!(null)), carte(4, 4));
    }

    #[test]
    fn each_operation_reaches_its_computation() {
        let gris = RgbaImage::from_pixel(20, 20, Rgba([128, 128, 128, 255]));
        let p = |op: Value, x: u32| faire(gris.clone(), json!([op])).get_pixel(x, 10).0;
        let zone = json!([0, 0, 0.5, 1]);
        let l = |c: &str| p(json!({ "op": "lumiere", c: 50, "zone": zone }), 2)[0];
        assert_eq!(l("exposition"), 176);
        assert_eq!(l("contraste"), 128);
        assert!(l("ombres") > 128 && l("hautesLumieres") > 128);
        assert_ne!(l("ombres"), l("hautesLumieres"));
        assert_eq!(
            p(
                json!({ "op": "lumiere", "exposition": 50, "zone": zone }),
                12
            )[0],
            128
        );
        let chaud = json!({ "op": "couleurs", "temperature": 100, "zone": zone });
        assert_eq!(p(chaud.clone(), 2), [160, 128, 96, 255]);
        assert_eq!(p(chaud, 12), [128, 128, 128, 255]);
        let deux = json!({ "op": "couleurs", "temperature": 100, "saturation": -100 });
        let [r, v, b, _] = p(deux, 2);
        assert!(r == v && v == b);
        let cache = json!({ "op": "cacher", "zone": zone });
        assert_eq!(
            (p(cache.clone(), 9), p(cache, 10)),
            ([0, 0, 0, 255], [128, 128, 128, 255])
        );
        let rouge = json!({ "op": "cacher", "zone": zone, "couleur": "#Ff0102" });
        assert_eq!(p(rouge, 0), [255, 1, 2, 255]);
        assert_eq!(p(json!({ "op": "fondTransparent" }), 0), [0; 4]);
        let autre = json!({ "op": "fondTransparent", "couleur": "#ffffff", "tolerance": 10 });
        assert_eq!(p(autre, 0)[3], 255);
        let pile = json!([{ "op": "fondTransparent" }, { "op": "fondUni", "couleur": "#0a0b0c" }]);
        assert_eq!(faire(gris, pile).get_pixel(3, 3).0, [10, 11, 12, 255]);
        let bord = RgbaImage::from_fn(20, 20, |x, _| {
            Rgba([if x < 10 { 50 } else { 200 }, 0, 0, 255])
        });
        let r = |op: &str| {
            let i = faire(bord.clone(), json!([{ "op": op, "force": 60 }]));
            i.get_pixel(10, 10).0[0]
        };
        assert!(r("nettete") > 200 && r("flou") < 200);
    }

    #[test]
    fn a_size_keeps_the_proportions() {
        let t = |op: Value| faire(carte(60, 30), json!([op])).dimensions();
        assert_eq!(
            t(json!({ "op": "redimensionner", "largeur": 20 })),
            (20, 10)
        );
        assert_eq!(
            t(json!({ "op": "redimensionner", "hauteur": 60 })),
            (120, 60)
        );
        assert_eq!(
            t(json!({ "op": "redimensionner", "largeur": 7, "hauteur": 9.4 })),
            (7, 9)
        );
        assert_eq!(t(json!({ "op": "redimensionner", "largeur": 1 })), (1, 1));
        let trop = json!([{ "op": "redimensionner", "largeur": 10000, "hauteur": 10000 }]);
        let e = appliquer(carte(2, 2), &lire_pile(&trop).unwrap()).unwrap_err();
        assert!(e.starts_with("Image trop grande"), "{e}");
    }

    #[test]
    fn a_hidden_operation_is_checked_but_not_applied() {
        let op =
            |m: Value| json!([{ "op": "fondUni", "couleur": "#000000", "masquee": m, "id": "a" }]);
        assert!(lire_pile(&op(json!(true))).unwrap().is_empty());
        assert_eq!(lire_pile(&op(json!(false))).unwrap().len(), 1);
        assert!(faux(json!({ "op": "fondUni", "masquee": true })).contains("couleur"));
    }

    #[test]
    fn a_wrong_operation_says_which_and_why() {
        let bonne = json!({ "op": "fondTransparent" });
        let e = lire_pile(&json!([bonne, { "op": "flou" }])).unwrap_err();
        assert_eq!(e, "Opération 2 : « force » manque.");
        for (op, attendu) in [
            (json!(3), "Une opération est un objet JSON."),
            (json!({}), "« op » est l'une de : recadrer"),
            (json!({ "op": "magie" }), "« op » est l'une de : recadrer"),
            (json!({ "op": "recadrer" }), "« zone » manque."),
            (json!({ "op": "cacher" }), "« zone » manque."),
            (
                json!({ "op": "tourner", "degres": 181 }),
                "« degres » est un nombre de -180 à 180.",
            ),
            (
                json!({ "op": "tourner", "degres": "x" }),
                "« degres » est un nombre",
            ),
            (
                json!({ "op": "retourner" }),
                "« sens » est horizontal ou vertical.",
            ),
            (json!({ "op": "redimensionner" }), "donne « largeur »"),
            (
                json!({ "op": "redimensionner", "largeur": 0 }),
                "« largeur » est un nombre de 1 à 10000.",
            ),
            (
                json!({ "op": "lumiere", "ombres": -101 }),
                "« ombres » est un nombre de -100 à 100.",
            ),
            (
                json!({ "op": "flou", "force": -1 }),
                "« force » est un nombre de 0 à 100.",
            ),
            (
                json!({ "op": "fondUni", "couleur": "rouge" }),
                "« couleur » s'écrit #rrvvbb.",
            ),
            (
                json!({ "op": "fondUni", "couleur": "#12345" }),
                "« couleur » s'écrit #rrvvbb.",
            ),
            (
                json!({ "op": "fondUni", "couleur": "#+12345" }),
                "« couleur » s'écrit #rrvvbb.",
            ),
            (
                json!({ "op": "flou", "force": 1, "rayon": 2 }),
                "champ inconnu pour flou : « rayon ».",
            ),
        ] {
            let e = faux(op.clone());
            assert!(
                e.starts_with(&format!("Opération 1 : {attendu}")),
                "{op} : {e}"
            );
        }
        assert_eq!(
            lire_pile(&json!({})).unwrap_err(),
            "« operations » est une liste."
        );
        let n = |n| lire_pile(&Value::Array(vec![bonne.clone(); n]));
        assert_eq!(n(50).unwrap().len(), 50);
        assert_eq!(n(51).unwrap_err(), "50 opérations au plus.");
    }

    #[test]
    fn a_zone_is_four_parts_of_the_image() {
        assert!(lire_zone(&json!([0.7, 0, 0.3, 1])).is_ok());
        for z in [
            json!("x"),
            json!([0, 0, 1]),
            json!([0, 0, 1, 1, 1]),
            json!([0, 0, 1, 1, "x"]),
            json!([0, 0, 0, 1]),
            json!([0, 0, 1, 0]),
            json!([-0.1, 0, 0.5, 1]),
            json!([0, 1.1, 0.5, 0.1]),
            json!([0.6, 0, 0.5, 1]),
            json!([0, 0.6, 1, 0.5]),
            json!([10, 10, 50, 50]),
        ] {
            assert!(lire_zone(&z).is_err(), "{z}");
        }
    }
}
