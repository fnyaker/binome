//! Les gestes d'un agent (`docs/hublot.md`, § 4) : la suite est vérifiée en
//! entier, puis dépliée en pas élémentaires que le programme n'a qu'à suivre.

use serde_json::{Map, Value};

use crate::extrait;
use crate::messages::Bouton;
use crate::touches::{Touche, combinaison, keysym_du_caractere};

/// Un pas élémentaire.
#[derive(Clone, Debug, PartialEq)]
pub enum Pas {
    Souris {
        x: u16,
        y: u16,
    },
    Bouton {
        bouton: Bouton,
        bas: bool,
    },
    /// En crans ; vers le bas et la droite : positif.
    Molette {
        dx: f64,
        dy: f64,
    },
    Touche {
        touche: Touche,
        bas: bool,
    },
    Texte(String),
    /// En millisecondes.
    Attendre(u64),
}

const GESTES_MAX: usize = 50;
const DUREE_MAX_MS: u64 = 30_000;
const CARACTERES_MAX: usize = 10_000;

/// Entre deux gestes : l'application réagit au premier avant le second.
const ENTRE_GESTES: Pas = Pas::Attendre(50);
/// La souris est arrivée : l'application survole ce qui est dessous.
const SURVOL: Pas = Pas::Attendre(20);
/// Le temps qu'un bouton ou une touche reste enfoncé.
const APPUI: Pas = Pas::Attendre(20);
/// Entre les clics d'un double clic.
const ENTRE_CLICS: Pas = Pas::Attendre(60);
/// Entre deux crans de la molette.
const ENTRE_CRANS: Pas = Pas::Attendre(10);
/// En glissant : après avoir saisi, et avant de lâcher.
const SAISIE: Pas = Pas::Attendre(50);
/// Entre deux positions du glissement.
const GLISSEMENT: Pas = Pas::Attendre(10);
const POSITIONS: i32 = 10;

/// Chaque action et ses champs.
const ACTIONS: &[(&str, &[&str])] = &[
    ("mouse_move", &["coordinate"]),
    ("left_click", &["coordinate", "text"]),
    ("right_click", &["coordinate", "text"]),
    ("middle_click", &["coordinate", "text"]),
    ("double_click", &["coordinate", "text"]),
    ("triple_click", &["coordinate", "text"]),
    ("left_mouse_down", &["coordinate"]),
    ("left_mouse_up", &["coordinate"]),
    ("left_click_drag", &["start_coordinate", "coordinate"]),
    (
        "scroll",
        &["coordinate", "scroll_direction", "scroll_amount"],
    ),
    ("key", &["text"]),
    ("hold_key", &["text", "duration"]),
    ("type", &["text"]),
    ("wait", &["duration"]),
];

/// Les actions qu'un agent peut demander.
pub fn noms() -> impl Iterator<Item = &'static str> {
    ACTIONS.iter().map(|(nom, _)| *nom)
}

/// Vérifie toute la suite pour un écran de cette taille, puis la déplie. Une
/// faute refuse tout, avec un message qui dit quel geste corriger et comment.
///
/// La durée compte les pauses, pas le temps de taper un [`Pas::Texte`], que
/// seul le programme connaît.
pub fn preparer(gestes: &Value, largeur: u16, hauteur: u16) -> Result<Vec<Pas>, String> {
    let gestes = gestes
        .as_array()
        .ok_or("Les gestes sont une liste : [{ \"action\": … }, …].")?;
    if gestes.is_empty() {
        return Err("Aucun geste à faire.".into());
    }
    if gestes.len() > GESTES_MAX {
        return Err(format!(
            "{} gestes : {GESTES_MAX} gestes au plus par demande.",
            gestes.len()
        ));
    }
    let mut suite: Vec<Pas> = Vec::new();
    for (i, geste) in gestes.iter().enumerate() {
        let pas = deplier(geste, (largeur, hauteur)).map_err(|e| format!("Geste {}{e}", i + 1))?;
        // Une attente demandée suffit à séparer ses voisins.
        let attente = |p: Option<&Pas>| matches!(p, None | Some(Pas::Attendre(_)));
        if !attente(suite.last()) && !attente(pas.first()) {
            suite.push(ENTRE_GESTES);
        }
        suite.extend(pas);
    }
    let duree: u64 = suite
        .iter()
        .map(|p| if let Pas::Attendre(ms) = p { *ms } else { 0 })
        .sum();
    if duree > DUREE_MAX_MS {
        return Err(format!(
            "La suite dure {:.1} secondes, pauses comprises : 30 secondes au plus. La couper en plusieurs demandes.",
            duree as f64 / 1000.0
        ));
    }
    Ok(suite)
}

/// Les relâchements de ce qui est encore tenu après ces pas, le dernier enfoncé
/// d'abord. À appeler avec les pas vraiment faits, que la suite soit finie ou
/// coupée.
pub fn relacher(faits: &[Pas]) -> Vec<Pas> {
    let mut tenus: Vec<Pas> = Vec::new();
    for pas in faits {
        let (relache, bas) = match *pas {
            Pas::Bouton { bouton, bas } => (Pas::Bouton { bouton, bas: false }, bas),
            Pas::Touche { touche, bas } => (Pas::Touche { touche, bas: false }, bas),
            _ => continue,
        };
        tenus.retain(|t| *t != relache);
        if bas {
            tenus.push(relache);
        }
    }
    tenus.reverse();
    tenus
}

/// Les pas d'un geste. L'erreur se lit derrière « Geste 3 ».
fn deplier(geste: &Value, ecran: (u16, u16)) -> Result<Vec<Pas>, String> {
    let noms = || noms().collect::<Vec<_>>().join(", ");
    let (Some(champs), Some(action)) = (geste.as_object(), geste["action"].as_str()) else {
        return Err(format!(
            " : il faut un objet avec « action », parmi {}.",
            noms()
        ));
    };
    let Some((action, connus)) = ACTIONS.iter().find(|(nom, _)| *nom == action) else {
        return Err(format!(
            " : action inconnue « {} ». Actions possibles : {}.",
            extrait(action),
            noms()
        ));
    };
    let inconnu = champs
        .keys()
        .find(|c| *c != "action" && !connus.contains(&c.as_str()));
    match inconnu {
        Some(champ) => Err(format!(
            "champ inconnu « {} ». Champs possibles : {}.",
            extrait(champ),
            connus.join(", ")
        )),
        None => Geste { champs, ecran }.pas(action),
    }
    .map_err(|e| format!(" ({action}) : {e}"))
}

/// Un geste dont l'action et les noms de champs sont connus.
struct Geste<'a> {
    champs: &'a Map<String, Value>,
    ecran: (u16, u16),
}

impl Geste<'_> {
    fn pas(&self, action: &str) -> Result<Vec<Pas>, String> {
        match action {
            "mouse_move" => self.position("coordinate").map(|(x, y)| souris(x, y)),
            "right_click" => self.clics(Bouton::Droit, 1),
            "middle_click" => self.clics(Bouton::Milieu, 1),
            "left_click" => self.clics(Bouton::Gauche, 1),
            "double_click" => self.clics(Bouton::Gauche, 2),
            "triple_click" => self.clics(Bouton::Gauche, 3),
            "left_mouse_down" => self.bouton_gauche(true),
            "left_mouse_up" => self.bouton_gauche(false),
            "left_click_drag" => self.glisser(),
            "scroll" => self.defiler(),
            "key" => Ok(tenir(&self.touches()?, vec![APPUI])),
            "hold_key" => Ok(tenir(&self.touches()?, vec![self.duree()?])),
            "type" => self.taper(),
            // La table n'a plus que « wait ».
            _ => Ok(vec![self.duree()?]),
        }
    }

    /// Le champ, s'il est là. Les modèles écrivent aussi `null` pour rien.
    fn champ(&self, nom: &str) -> Option<&Value> {
        self.champs.get(nom).filter(|v| !v.is_null())
    }

    fn texte(&self) -> Result<&str, String> {
        self.champ("text")
            .and_then(Value::as_str)
            .ok_or_else(|| "« text » doit être un texte.".into())
    }

    fn touches(&self) -> Result<Vec<Touche>, String> {
        combinaison(self.texte()?)
    }

    fn duree(&self) -> Result<Pas, String> {
        self.champ("duration")
            .and_then(Value::as_f64)
            .filter(|d| (0.0..=10.0).contains(d))
            .map(|d| Pas::Attendre((d * 1000.0).round() as u64))
            .ok_or_else(|| "« duration » est un nombre de secondes, de 0 à 10.".into())
    }

    fn position(&self, champ: &str) -> Result<(u16, u16), String> {
        let point = match self.champ(champ).and_then(Value::as_array) {
            Some(p) if p.len() == 2 => p[0].as_f64().zip(p[1].as_f64()),
            _ => None,
        };
        let (x, y) = point.ok_or_else(|| {
            format!("« {champ} » doit être [x, y], deux nombres en points de l'écran.")
        })?;
        let (x, y) = (x.round(), y.round());
        let (largeur, hauteur) = self.ecran;
        let dedans = |n: f64, max: u16| (0.0..f64::from(max)).contains(&n);
        if dedans(x, largeur) && dedans(y, hauteur) {
            Ok((x as u16, y as u16))
        } else {
            Err(format!(
                "« {champ} » [{x}, {y}] est hors de l'écran, qui fait {largeur} par {hauteur}."
            ))
        }
    }

    /// Amener la souris, si le geste dit où.
    fn approche(&self) -> Result<Vec<Pas>, String> {
        if self.champ("coordinate").is_none() {
            return Ok(Vec::new());
        }
        let (x, y) = self.position("coordinate")?;
        Ok(vec![Pas::Souris { x, y }, SURVOL])
    }

    fn bouton_gauche(&self, bas: bool) -> Result<Vec<Pas>, String> {
        let mut pas = self.approche()?;
        pas.push(bouton(Bouton::Gauche, bas));
        Ok(pas)
    }

    fn clics(&self, b: Bouton, fois: usize) -> Result<Vec<Pas>, String> {
        let tenues = match self.champ("text") {
            Some(_) => self.touches()?,
            None => Vec::new(),
        };
        let clic = [bouton(b, true), APPUI, bouton(b, false)];
        let clics = vec![clic.as_slice(); fois].join(&ENTRE_CLICS);
        let mut pas = self.approche()?;
        pas.extend(tenir(&tenues, clics));
        Ok(pas)
    }

    fn glisser(&self) -> Result<Vec<Pas>, String> {
        let (x0, y0) = self.position("start_coordinate")?;
        let (x1, y1) = self.position("coordinate")?;
        // Beaucoup d'applications ne voient un glissement que si la souris passe
        // vraiment par le chemin.
        let entre = |de: u16, a: u16, i: i32| {
            let (de, a) = (i32::from(de), i32::from(a));
            (de + (a - de) * i / POSITIONS) as u16
        };
        let chemin: Vec<_> = (1..=POSITIONS)
            .map(|i| souris(entre(x0, x1, i), entre(y0, y1, i)))
            .collect();
        let mut pas = souris(x0, y0);
        pas.extend([SURVOL, bouton(Bouton::Gauche, true), SAISIE]);
        pas.extend(chemin.join(&GLISSEMENT));
        pas.extend([SAISIE, bouton(Bouton::Gauche, false)]);
        Ok(pas)
    }

    fn defiler(&self) -> Result<Vec<Pas>, String> {
        let direction = self.champ("scroll_direction").and_then(Value::as_str);
        let (dx, dy) = match direction {
            Some("up") => (0.0, -1.0),
            Some("down") => (0.0, 1.0),
            Some("left") => (-1.0, 0.0),
            Some("right") => (1.0, 0.0),
            _ => return Err("« scroll_direction » doit être up, down, left ou right.".into()),
        };
        let crans = self
            .champ("scroll_amount")
            .and_then(Value::as_f64)
            .filter(|n| (1.0..=100.0).contains(n) && n.fract() == 0.0)
            .ok_or("« scroll_amount » est un nombre entier de crans, de 1 à 100.")?;
        let cran = [Pas::Molette { dx, dy }];
        let mut pas = self.approche()?;
        pas.extend(vec![cran.as_slice(); crans as usize].join(&ENTRE_CRANS));
        Ok(pas)
    }

    fn taper(&self) -> Result<Vec<Pas>, String> {
        let texte = self.texte()?;
        if texte.is_empty() {
            return Err("« text » est vide.".into());
        }
        if texte.chars().count() > CARACTERES_MAX {
            return Err("« text » : 10 000 caractères au plus.".into());
        }
        if let Some(c) = texte.chars().find(|c| keysym_du_caractere(*c).is_none()) {
            return Err(format!(
                "« text » contient un caractère de contrôle, U+{:04X}, qui ne se tape pas. Pour une touche, utiliser l'action key.",
                u32::from(c)
            ));
        }
        Ok(vec![Pas::Texte(texte.to_owned())])
    }
}

fn souris(x: u16, y: u16) -> Vec<Pas> {
    vec![Pas::Souris { x, y }]
}

fn bouton(bouton: Bouton, bas: bool) -> Pas {
    Pas::Bouton { bouton, bas }
}

/// Fait `pendant` en tenant ces touches, relâchées dans l'ordre inverse.
fn tenir(touches: &[Touche], pendant: Vec<Pas>) -> Vec<Pas> {
    let pas = |bas| move |&touche: &Touche| Pas::Touche { touche, bas };
    let mut suite: Vec<_> = touches.iter().map(pas(true)).collect();
    suite.extend(pendant);
    suite.extend(touches.iter().rev().map(pas(false)));
    suite
}
