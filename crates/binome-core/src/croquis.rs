//! La carte Croquis (`docs/reperes.md` § 6) : ce que porte sa feuille, lu
//! dans son état, dit en mots pour un agent, et ce qu'un agent y dessine.
//!
//! Chaque trait est une clé `trait:<id>` de l'état : `{ forme, couleur,
//! epaisseur, ordre, auteur, … }`, puis `points` (stylo), `x`, `y`, `x2`, `y2`
//! (ligne, flèche), `x`, `y`, `largeur`, `hauteur` (rectangle, ellipse) ou `x`,
//! `y`, `texte`. L'interface les écrit et les lit de même (`web/src/croquis.ts`).

use std::collections::HashSet;

use binome_langue::{tr, trn};
use serde_json::{Map, Value, json};

use crate::new_id;

/// La feuille.
pub const LARGEUR: f64 = 1200.0;
pub const HAUTEUR: f64 = 800.0;
/// Ce que garde une feuille, et ce qu'un agent dessine d'un coup.
pub const MAX_TRAITS: usize = 5000;
pub const MAX_PAR_APPEL: usize = 500;
const MAX_POINTS: usize = 2000;
const MAX_TEXTE: usize = 500;
/// Au plus autant de formes dites en mots.
const MAX_DITES: usize = 200;

const PREFIXE: &str = "trait:";
const COULEURS: [&str; 5] = ["encre", "rouge", "bleu", "vert", "ambre"];
pub const FORMES: [&str; 5] = ["ligne", "fleche", "rectangle", "ellipse", "texte"];

type Point = (f64, f64);

#[derive(Debug, Clone, PartialEq)]
pub enum Forme {
    Stylo(Vec<Point>),
    Ligne(Point, Point),
    Fleche(Point, Point),
    /// Le coin en haut à gauche, la largeur et la hauteur.
    Rectangle(Point, Point),
    Ellipse(Point, Point),
    Texte(Point, String),
}

/// Un trait de la feuille, vérifié.
#[derive(Debug, Clone, PartialEq)]
pub struct Trait {
    pub id: String,
    pub forme: Forme,
    pub couleur: &'static str,
    pub epais: bool,
    pub ordre: f64,
    pub auteur: String,
}

/// Une valeur connue de la liste, sinon la première.
fn parmi(v: &Value) -> &'static str {
    COULEURS.into_iter().find(|c| v == c).unwrap_or(COULEURS[0])
}

/// Un nombre sur la feuille ou tout près (`taille` : son côté).
fn place(n: f64, taille: f64) -> Option<f64> {
    (-taille..=2.0 * taille).contains(&n).then_some(n)
}

/// Les points d'un trait de stylo : `x,y` ou `x,y,pression`, séparés par des
/// espaces.
fn points(texte: &str) -> Option<Vec<Point>> {
    let lire = |p: &str| {
        let mut n = p.split(',').map(|n| n.parse::<f64>().ok());
        Some((place(n.next()??, LARGEUR)?, place(n.next()??, HAUTEUR)?))
    };
    let l: Vec<Point> = texte
        .split(' ')
        .take(MAX_POINTS + 1)
        .map(lire)
        .collect::<Option<_>>()?;
    (l.len() <= MAX_POINTS).then_some(l)
}

fn forme(v: &Value) -> Option<Forme> {
    let n = |cle: &str, taille: f64| place(v[cle].as_f64()?, taille);
    let coin = || Some((n("x", LARGEUR)?, n("y", HAUTEUR)?));
    let bout = || Some((n("x2", LARGEUR)?, n("y2", HAUTEUR)?));
    let taille = || {
        let t = (n("largeur", LARGEUR)?, n("hauteur", HAUTEUR)?);
        (t.0 > 0.0 && t.1 > 0.0).then_some(t)
    };
    Some(match v["forme"].as_str()? {
        "stylo" => Forme::Stylo(points(v["points"].as_str()?)?),
        "ligne" => Forme::Ligne(coin()?, bout()?),
        "fleche" => Forme::Fleche(coin()?, bout()?),
        "rectangle" => Forme::Rectangle(coin()?, taille()?),
        "ellipse" => Forme::Ellipse(coin()?, taille()?),
        "texte" => {
            let t = v["texte"].as_str()?;
            let bon = !t.trim().is_empty() && t.chars().count() <= MAX_TEXTE;
            Forme::Texte(coin()?, bon.then(|| t.to_string())?)
        }
        _ => return None,
    })
}

/// Les traits de la feuille, du fond au devant. Ce qui n'en est pas un
/// s'ignore : l'état d'une carte s'écrit de partout.
pub fn lire(etat: &Map<String, Value>) -> Vec<Trait> {
    let mut l: Vec<Trait> = etat
        .iter()
        .filter_map(|(cle, v)| {
            Some(Trait {
                id: cle.strip_prefix(PREFIXE)?.to_string(),
                forme: forme(v)?,
                couleur: parmi(&v["couleur"]),
                epais: v["epaisseur"] == "epais",
                ordre: v["ordre"].as_f64().unwrap_or_default(),
                auteur: v["auteur"].as_str().unwrap_or_default().to_string(),
            })
        })
        .collect();
    l.sort_by(|a, b| a.ordre.total_cmp(&b.ordre).then_with(|| a.id.cmp(&b.id)));
    l.truncate(MAX_TRAITS);
    l
}

/// Les textes de la feuille, un par ligne : ce qui s'y cherche.
pub fn textes(traits: &[Trait]) -> String {
    let l: Vec<&str> = traits
        .iter()
        .filter_map(|t| match &t.forme {
            Forme::Texte(_, texte) => Some(texte.as_str()),
            _ => None,
        })
        .collect();
    l.join("\n")
}

fn dire((x, y): Point) -> String {
    format!("({}, {})", x.round() as i64, y.round() as i64)
}

impl Trait {
    fn dire(&self) -> String {
        let quoi = match &self.forme {
            Forme::Stylo(l) => {
                let (de, a) = (l[0], l[l.len() - 1]);
                let bord =
                    |f: fn(f64, f64) -> f64| l.iter().fold(de, |b, p| (f(b.0, p.0), f(b.1, p.1)));
                let (haut, bas) = (bord(f64::min), bord(f64::max));
                let taille = (bas.0 - haut.0).max(bas.1 - haut.1);
                if taille < 8.0 {
                    tr!("point en {}", dire(de))
                } else if (a.0 - de.0).hypot(a.1 - de.1) < taille / 5.0 {
                    tr!("tracé fermé autour de {} à {}", dire(haut), dire(bas))
                } else {
                    tr!(
                        "tracé libre de {} à {}, dans la zone {} à {}",
                        dire(de),
                        dire(a),
                        dire(haut),
                        dire(bas)
                    )
                }
            }
            Forme::Ligne(de, a) => tr!("ligne de {} à {}", dire(*de), dire(*a)),
            Forme::Fleche(de, a) => tr!("flèche de {} vers {}", dire(*de), dire(*a)),
            Forme::Rectangle(c, t) => {
                tr!(
                    "rectangle de {} à {}",
                    dire(*c),
                    dire((c.0 + t.0, c.1 + t.1))
                )
            }
            Forme::Ellipse(c, t) => {
                tr!("ellipse de {} à {}", dire(*c), dire((c.0 + t.0, c.1 + t.1)))
            }
            Forme::Texte(ou, t) => {
                tr!("texte « {} » en {}", t.replace('\n', " / "), dire(*ou))
            }
        };
        let couleur = match self.couleur {
            "encre" => String::new(),
            c => format!(", {c}"),
        };
        let mut trait_ = format!("{quoi}{couleur}");
        if self.epais {
            trait_ = tr!("{trait_}, épais");
        }
        format!("- {trait_} [{}]", self.id)
    }
}

/// La feuille en mots, pour un agent qui ne voit pas les images. `fond` :
/// l'image montrée sous le dessin.
pub fn decrire(traits: &[Trait], fond: &str) -> String {
    let feuille = if fond.is_empty() {
        tr!("Feuille de {LARGEUR} × {HAUTEUR}, x vers la droite, y vers le bas")
    } else {
        tr!("Feuille de {LARGEUR} × {HAUTEUR}, x vers la droite, y vers le bas, sur l'image {fond}")
    };
    if traits.is_empty() {
        return tr!("{feuille}. Rien n'y est dessiné.");
    }
    let mut o = trn!(
        traits.len(),
        "{feuille}. {n} forme, du fond au devant :",
        "{feuille}. {n} formes, du fond au devant :"
    );
    for t in traits.iter().take(MAX_DITES) {
        o += &format!("\n{}", t.dire());
    }
    if let Some(reste) = traits.len().checked_sub(MAX_DITES + 1) {
        let reste = &traits[traits.len() - reste - 1..];
        // Ce qui est écrit compte plus que le reste.
        let t = textes(reste);
        o += &if t.is_empty() {
            tr!("\n({} de plus.)", reste.len())
        } else {
            tr!("\n({} de plus.) Leurs textes :\n{t}", reste.len())
        };
    }
    o
}

// ---- Ce qu'un agent dessine ------------------------------------------------

/// Une forme demandée par un agent, vérifiée : ses champs connus seulement.
fn demandee(v: &Value) -> Result<Map<String, Value>, String> {
    let forme = v["forme"].as_str().unwrap_or_default().replace('è', "e");
    if !FORMES.contains(&forme.as_str()) {
        return Err(tr!("« forme » attendue parmi {}.", FORMES.join(", ")));
    }
    let mut o = Map::from_iter([("forme".to_string(), json!(forme))]);
    let mut nombre = |cle: &str, min: f64, max: f64| {
        let n = v[cle].as_f64().filter(|n| (min..=max).contains(n));
        let n = n.ok_or_else(|| tr!("« {cle} » attendu, de {min} à {max}."))?;
        // Au dixième : la feuille ne montre pas mieux.
        o.insert(cle.into(), json!((n * 10.0).round() / 10.0));
        Ok::<_, String>(n)
    };
    let x = nombre("x", 0.0, LARGEUR)?;
    let y = nombre("y", 0.0, HAUTEUR)?;
    match forme.as_str() {
        "ligne" | "fleche" => {
            let a = (nombre("x2", 0.0, LARGEUR)?, nombre("y2", 0.0, HAUTEUR)?);
            if (a.0 - x).hypot(a.1 - y) < 1.0 {
                return Err(tr!("ses deux bouts sont au même endroit.").into());
            }
        }
        "texte" => {
            let t = v["texte"].as_str().map(str::trim).unwrap_or_default();
            if t.is_empty() || t.chars().count() > MAX_TEXTE {
                return Err(tr!("« texte » attendu, {MAX_TEXTE} caractères au plus."));
            }
            o.insert("texte".into(), json!(t));
        }
        _ => {
            let l = nombre("largeur", 1.0, LARGEUR)?;
            let h = nombre("hauteur", 1.0, HAUTEUR)?;
            if x + l > LARGEUR || y + h > HAUTEUR {
                return Err(tr!("il dépasse de la feuille ({LARGEUR} × {HAUTEUR})."));
            }
        }
    }
    for (cle, connues) in [("couleur", &COULEURS[..]), ("epaisseur", &["fin", "epais"])] {
        let lue = match &v[cle] {
            Value::Null => connues[0].to_string(),
            c => c.as_str().unwrap_or_default().replace('é', "e"),
        };
        if !connues.contains(&lue.as_str()) {
            return Err(tr!("« {cle} » attendue parmi {}.", connues.join(", ")));
        }
        o.insert(cle.into(), json!(lue));
    }
    Ok(o)
}

/// Ce qu'un appel change dans l'état de la carte.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// Les ids effacés.
    pub efface: Vec<String>,
    /// Les ids dessinés et leur valeur, du fond au devant.
    pub ajoute: Vec<(String, Value)>,
    /// Ce que porte la feuille ensuite.
    pub total: usize,
}

pub fn cle(id: &str) -> String {
    format!("{PREFIXE}{id}")
}

/// Vérifie ce qu'un agent demande : tout, ou rien. `effacer` : `true` pour ce
/// que `auteur` a dessiné, ou une liste d'ids.
pub fn planifier(
    actuels: &[Trait],
    traits: &Value,
    effacer: &Value,
    auteur: &str,
) -> Result<Plan, String> {
    let vide = vec![];
    let formes = match traits {
        Value::Null => &vide,
        Value::Array(l) => l,
        _ => return Err(tr!("Argument « traits » invalide (une liste de formes).").into()),
    };
    if formes.len() > MAX_PAR_APPEL {
        return Err(tr!(
            "{MAX_PAR_APPEL} formes au plus par appel : fais-en plusieurs."
        ));
    }
    let faux = tr!("Argument « effacer » invalide (true, ou une liste d'ids).");
    let efface: Vec<String> = match effacer {
        Value::Null | Value::Bool(false) => vec![],
        Value::Bool(true) => {
            let miens = actuels.iter().filter(|t| t.auteur == auteur);
            miens.map(|t| t.id.clone()).collect()
        }
        Value::Array(l) => {
            let mut vus = HashSet::new();
            let mut ids = Vec::new();
            for id in l {
                let id = id.as_str().ok_or(faux)?;
                let id = id.strip_prefix(PREFIXE).unwrap_or(id);
                if !actuels.iter().any(|t| t.id == id) {
                    return Err(tr!(
                        "Forme introuvable : « {id} ». lire_carte donne leurs ids."
                    ));
                }
                if vus.insert(id) {
                    ids.push(id.to_string());
                }
            }
            ids
        }
        _ => return Err(faux.into()),
    };
    if formes.is_empty() && efface.is_empty() {
        return match effacer {
            Value::Bool(true) => Err(tr!("Tu n'as rien dessiné ici : rien à effacer.").into()),
            _ => Err(tr!("Rien à faire : donne « traits », « effacer », ou les deux.").into()),
        };
    }
    let total = actuels.len() - efface.len() + formes.len();
    if total > MAX_TRAITS {
        return Err(tr!(
            "La feuille porterait {total} formes ; {MAX_TRAITS} au plus. Effaces-en, ou prends une autre carte Croquis."
        ));
    }
    let depart = actuels.last().map_or(0.0, |t| t.ordre) + 1.0;
    let mut ajoute = Vec::new();
    for (i, v) in formes.iter().enumerate() {
        let mut t = demandee(v).map_err(|e| format!("Forme {} : {e}", i + 1))?;
        t.insert("ordre".into(), json!(depart + i as f64));
        t.insert("auteur".into(), json!(auteur));
        ajoute.push((new_id(), Value::Object(t)));
    }
    Ok(Plan {
        efface,
        ajoute,
        total,
    })
}

#[cfg(test)]
#[path = "croquis/tests.rs"]
mod tests;
