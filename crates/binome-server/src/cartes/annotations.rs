//! Les annotations que l'humain pose sur un fichier (docs/fichier.md § 3 et
//! 4) : les agents les lisent et y répondent. Elles vivent dans l'état de sa
//! carte Fichier, sous `annotation:<id>`.

use std::collections::BTreeSet;

use binome_core::fichiers::Chemin;
use binome_core::loro::LoroDoc;
use binome_core::{CoreError, bus, cartes};
use binome_langue::tr;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::chat::now_rfc3339;
use crate::fichiers::Racines;
use crate::mcp::{opt_text_arg, text_arg};
use crate::room::Room;

const PREFIXE: &str = "annotation:";
/// Une réponse, en caractères.
const MAX_REPONSE: usize = 4000;
/// Au plus autant d'annotations par lecture.
const MAX_LUES: usize = 50;

pub(crate) fn tool_list() -> Vec<Value> {
    vec![
        json!({
            "name": "annotations",
            "description": tr!("Lit ce que l'humain a annoté sur les fichiers du projet, dans leurs cartes Fichier : la remarque, sa place (page, zone, lignes, instant), l'extrait et les réponses. Seulement celles qui sont ouvertes, sauf demande contraire."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "chemin": { "type": "string", "description": tr!("Un fichier seulement (docs/rapport.pdf). Absent : tous.") },
                    "toutes": { "type": "boolean", "description": tr!("true : aussi les résolues.") }
                }
            }
        }),
        json!({
            "name": "repondre_annotation",
            "description": tr!("Répond à une annotation de l'humain, la marque résolue, ou les deux."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": tr!("L'id donné par annotations.") },
                    "message": { "type": "string", "description": tr!("Ta réponse, 4000 caractères au plus.") },
                    "resoudre": { "type": "boolean", "description": tr!("true : la remarque est traitée ; false : la rouvre.") }
                },
                "required": ["id"]
            }
        }),
    ]
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Place {
    page: Option<f64>,
    zone: Option<[f64; 4]>,
    lignes: Option<[f64; 2]>,
    instant: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct Reponse {
    auteur: String,
    quand: String,
    texte: String,
}

/// Une annotation, telle que l'interface l'écrit.
#[derive(Debug, Deserialize)]
struct Annotation {
    chemin: String,
    auteur: String,
    quand: String,
    texte: String,
    #[serde(default)]
    ou: Place,
    #[serde(default)]
    extrait: String,
    etat: String,
    #[serde(default)]
    reponses: Vec<Reponse>,
}

/// Des secondes, comme un lecteur les montre : `1:24`, `1:02:03`.
fn instant(s: f64) -> String {
    let s = s.max(0.0) as u64;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

impl Place {
    /// `, page 3, zone x 10 %…`, vide pour tout le fichier.
    fn texte(&self) -> String {
        let mut o = String::new();
        if let Some(p) = self.page {
            o += &tr!(", page {p}");
        }
        if let Some(z) = self.zone {
            let [x, y, l, h] = z.map(|n| (n * 100.0).round());
            o += &tr!(", zone x {x} %, y {y} %, largeur {l} %, hauteur {h} %");
        }
        match self.lignes {
            Some([a, b]) if a == b => o += &tr!(", ligne {a}"),
            Some([a, b]) => o += &tr!(", lignes {a} à {b}"),
            None => {}
        }
        if let Some(i) = self.instant {
            o += &tr!(", à {}", instant(i));
        }
        o
    }
}

/// Un texte de plusieurs lignes, chacune derrière `marge`.
fn retrait(texte: &str, marge: &str) -> String {
    texte.replace('\n', &format!("\n{marge}"))
}

impl Annotation {
    fn resolue(&self) -> bool {
        self.etat == "resolue"
    }

    fn montre(&self, id: &str) -> String {
        let mut o = tr!(
            "- {id}, {}{}, par {} ({}), {}\n  {}",
            self.chemin,
            self.ou.texte(),
            self.auteur,
            self.quand,
            if self.resolue() {
                tr!("résolue")
            } else {
                tr!("ouverte")
            },
            retrait(&self.texte, "  ")
        );
        if !self.extrait.is_empty() {
            o += &tr!("\n  Extrait :\n  > {}", retrait(&self.extrait, "  > "));
        }
        if !self.reponses.is_empty() {
            o += tr!("\n  Réponses :");
        }
        for r in &self.reponses {
            let texte = retrait(&r.texte, "    ");
            o += &tr!("\n  - {} ({}) : {texte}", r.auteur, r.quand);
        }
        o
    }
}

/// Une annotation trouvée dans une carte.
struct Trouvee {
    carte: String,
    id: String,
    chemin: String,
    brute: Value,
    lue: Annotation,
}

/// Les annotations des cartes Fichier que ces racines laissent voir, de la
/// plus ancienne à la plus récente. Ce que l'interface n'a pas écrit s'ignore.
fn trouver(doc: &LoroDoc, racines: &Racines) -> Vec<Trouvee> {
    let mut o = Vec::new();
    for c in bus::cartes_du_projet(doc) {
        if !c.manifeste.fichier {
            continue;
        }
        for (cle, brute) in c.etat {
            let Some(id) = cle.strip_prefix(PREFIXE) else {
                continue;
            };
            let Ok(lue) = Annotation::deserialize(&brute) else {
                continue;
            };
            let Ok(chemin) = Chemin::lire(&lue.chemin) else {
                continue;
            };
            if racines.racine(&chemin.racine).is_err() {
                continue;
            }
            o.push(Trouvee {
                carte: c.element.id.clone(),
                id: id.to_string(),
                chemin: chemin.texte(),
                brute,
                lue,
            });
        }
    }
    o.sort_by(|a, b| (&a.lue.quand, &a.id).cmp(&(&b.lue.quand, &b.id)));
    o
}

fn oui_ou_non(args: &Value, cle: &str) -> Result<Option<bool>, String> {
    match args.get(cle) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(tr!("Argument « {cle} » invalide (true ou false).")),
    }
}

fn lire(room: &Room, agent_id: &str, args: &Value) -> Result<String, String> {
    let toutes = oui_ou_non(args, "toutes")?.unwrap_or(false);
    let racines = room.racines_de(Some(agent_id))?;
    let chemin = match opt_text_arg(args, "chemin")? {
        None => None,
        Some(c) => {
            let c = Chemin::lire(c)?;
            racines.racine(&c.racine)?;
            Some(c.texte())
        }
    };
    let mut vues = BTreeSet::new();
    let lues: Vec<String> = room
        .read(|doc| trouver(doc, &racines))
        .into_iter()
        .filter(|t| toutes || !t.lue.resolue())
        .filter(|t| chemin.as_ref().is_none_or(|c| *c == t.chemin))
        // Une carte copiée porte les mêmes.
        .filter(|t| vues.insert(t.id.clone()))
        .map(|t| t.lue.montre(&t.id))
        .collect();
    if lues.is_empty() {
        return Ok(match (toutes, chemin) {
            (true, None) => tr!("Aucune annotation.").into(),
            (false, None) => tr!("Aucune annotation ouverte.").into(),
            (true, Some(c)) => tr!("Aucune annotation sur « {c} »."),
            (false, Some(c)) => tr!("Aucune annotation ouverte sur « {c} »."),
        });
    }
    let reste = lues.len().saturating_sub(MAX_LUES);
    let mut o = lues[..lues.len() - reste].join("\n");
    if reste > 0 {
        o += &tr!(
            "\n({reste} de plus : demande un seul fichier avec chemin, ou résous celles qui sont traitées.)"
        );
    }
    Ok(o)
}

fn repondre(room: &Room, agent_id: &str, args: &Value) -> Result<String, String> {
    let id = text_arg(args, "id")?;
    let id = id.strip_prefix(PREFIXE).unwrap_or(id);
    let message = opt_text_arg(args, "message")?.map(str::trim);
    let resoudre = oui_ou_non(args, "resoudre")?;
    match message {
        Some("") => return Err(tr!("La réponse est vide.").into()),
        Some(m) if m.chars().count() > MAX_REPONSE => {
            return Err(tr!("Une réponse fait {MAX_REPONSE} caractères au plus."));
        }
        None if resoudre.is_none() => {
            return Err(tr!("Donne « message » ou « resoudre ».").into());
        }
        _ => {}
    }
    let (_, acteur) = room.chat().caller(agent_id)?;
    let racines = room.racines_de(Some(agent_id))?;
    let ici = |doc: &LoroDoc| -> Vec<Trouvee> {
        let mut t = trouver(doc, &racines);
        t.retain(|t| t.id == id);
        t
    };
    let trouvees = room.read(ici);
    let Some(chemin) = trouvees.first().map(|t| t.chemin.clone()) else {
        return Err(tr!(
            "Annotation introuvable : « {id} ». annotations donne leurs ids."
        ));
    };
    let reponse =
        message.map(|m| json!({ "auteur": acteur.name, "quand": now_rfc3339(), "texte": m }));
    room.edit(&acteur, tr!("réponse à une annotation"), |doc| {
        for mut t in ici(doc) {
            if let Some(r) = &reponse {
                match t.brute["reponses"].as_array_mut() {
                    Some(l) => l.push(r.clone()),
                    None => t.brute["reponses"] = json!([r]),
                }
            }
            if let Some(oui) = resoudre {
                t.brute["etat"] = json!(if oui { "resolue" } else { "ouverte" });
            }
            let cle = format!("{PREFIXE}{id}");
            cartes::ecrire_etat(doc, &t.carte, &cle, Some(&t.brute))?;
        }
        Ok::<_, CoreError>(())
    })
    .map_err(|e| tr!("Réponse impossible : {e}"))?;
    Ok(match resoudre {
        Some(true) => tr!("L'annotation {id} de {chemin} est résolue."),
        Some(false) => tr!("L'annotation {id} de {chemin} est ouverte."),
        None => tr!("Réponse ajoutée à l'annotation {id} de {chemin}."),
    })
}

/// Exécute l'outil s'il est d'ici.
pub(crate) fn call(
    room: &Room,
    agent_id: &str,
    nom: &str,
    args: &Value,
) -> Option<Result<String, String>> {
    match nom {
        "annotations" => Some(lire(room, agent_id, args)),
        "repondre_annotation" => Some(repondre(room, agent_id, args)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_reads_like_the_file_shows_it() {
        let texte = |v: Value| Place::deserialize(v).unwrap().texte();
        assert_eq!(texte(json!({})), "");
        assert_eq!(texte(json!({ "page": 2 })), ", page 2");
        assert_eq!(
            texte(json!({ "zone": [0, 0.5, 1, 0.004] })),
            ", zone x 0 %, y 50 %, largeur 100 %, hauteur 0 %"
        );
        assert_eq!(texte(json!({ "lignes": [3, 3] })), ", ligne 3");
        assert_eq!(texte(json!({ "lignes": [3, 4] })), ", lignes 3 à 4");
        for (s, t) in [
            (0.0, "0:00"),
            (59.9, "0:59"),
            (60.0, "1:00"),
            (3599.0, "59:59"),
            (3600.0, "1:00:00"),
            (3723.0, "1:02:03"),
            (-1.0, "0:00"),
        ] {
            assert_eq!(texte(json!({ "instant": s })), format!(", à {t}"));
        }
    }

    #[test]
    fn a_text_of_several_lines_stays_under_its_note() {
        let a = Annotation::deserialize(json!({
            "chemin": "a", "auteur": "M", "quand": "q", "texte": "un\ndeux", "etat": "ouverte",
            "reponses": [{ "auteur": "A", "quand": "r", "texte": "x\ny" }]
        }))
        .unwrap();
        assert_eq!(
            a.montre("n"),
            "- n, a, par M (q), ouverte\n  un\n  deux\n  Réponses :\n  - A (r) : x\n    y"
        );
    }
}
