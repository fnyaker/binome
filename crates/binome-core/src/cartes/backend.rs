//! La clé `backend` du manifeste : le programme de la carte, dans son propre
//! conteneur (voir `docs/back-end.md` § 1).

use binome_machines::{Choix, Vie};
use serde_json::{Map, Value, json};

/// Ce qui tourne.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Programme {
    /// Le code est dans la carte, avec la bibliothèque de Binome.
    Python,
    JavaScript,
    /// Une image d'ailleurs ; sans commande, son programme à elle.
    Image {
        image: String,
        commande: Vec<String>,
    },
}

/// Le dossier du projet, sur `/projet`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AccesProjet {
    #[default]
    Aucun,
    Lire,
    Ecrire,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backend {
    pub programme: Programme,
    pub vie: Vie,
    pub reseau: bool,
    pub projet: AccesProjet,
    pub machine: Choix,
}

const CLES: &str = "langage, image, commande, vie, reseau, projet, machine";
const LANGAGES: &str = "manifeste.backend.langage vaut python ou javascript.";
const ARGUMENTS_MAX: usize = 100;

impl Backend {
    pub fn lire(v: &Value) -> Result<Backend, String> {
        let o = v
            .as_object()
            .ok_or("manifeste.backend doit être un objet : { \"langage\": \"python\" }.")?;
        if let Some(autre) = o.keys().find(|c| !CLES.split(", ").any(|x| x == *c)) {
            return Err(format!(
                "Clé inconnue dans manifeste.backend : « {autre} ». Clés possibles : {CLES}."
            ));
        }
        Ok(Backend {
            programme: programme(o)?,
            vie: match mot(o, "vie")? {
                None | Some("vue") => Vie::Vue,
                Some("ouverte") => Vie::Ouverte,
                Some("toujours") => Vie::Toujours,
                _ => return Err("manifeste.backend.vie vaut vue, ouverte ou toujours.".into()),
            },
            reseau: match o.get("reseau") {
                None => false,
                Some(v) => v
                    .as_bool()
                    .ok_or("manifeste.backend.reseau vaut true ou false.")?,
            },
            projet: match mot(o, "projet")? {
                None | Some("aucun") => AccesProjet::Aucun,
                Some("lire") => AccesProjet::Lire,
                Some("ecrire") => AccesProjet::Ecrire,
                _ => return Err("manifeste.backend.projet vaut aucun, lire ou ecrire.".into()),
            },
            machine: Choix::try_from(mot(o, "machine")?.unwrap_or("auto").to_string())
                .map_err(|e| format!("manifeste.backend.machine : {e}."))?,
        })
    }

    /// Sans ce qui vaut sa valeur de départ.
    pub fn json(&self) -> Value {
        let mut o = Map::new();
        match &self.programme {
            Programme::Python => o.insert("langage".into(), json!("python")),
            Programme::JavaScript => o.insert("langage".into(), json!("javascript")),
            Programme::Image { image, commande } => {
                if !commande.is_empty() {
                    o.insert("commande".into(), json!(commande));
                }
                o.insert("image".into(), json!(image))
            }
        };
        if self.vie != Vie::Vue {
            o.insert("vie".into(), json!(self.vie));
        }
        if self.reseau {
            o.insert("reseau".into(), json!(true));
        }
        match self.projet {
            AccesProjet::Aucun => {}
            AccesProjet::Lire => {
                o.insert("projet".into(), json!("lire"));
            }
            AccesProjet::Ecrire => {
                o.insert("projet".into(), json!("ecrire"));
            }
        }
        if self.machine != Choix::Auto {
            o.insert("machine".into(), json!(self.machine));
        }
        Value::Object(o)
    }

    /// Le code est-il dans la carte ?
    pub fn a_son_code(&self) -> bool {
        !matches!(self.programme, Programme::Image { .. })
    }

    /// Ce que l'humain doit permettre avant un lancement, un mot par droit. Un
    /// accord gardé vaut pour ces mots-là : une autre image en demande un autre.
    pub fn droits(&self) -> Vec<String> {
        let mut droits = Vec::new();
        if let Programme::Image { image, .. } = &self.programme {
            droits.push(format!("image:{image}"));
        }
        if self.reseau {
            droits.push("reseau".into());
        }
        match self.projet {
            AccesProjet::Aucun => {}
            AccesProjet::Lire => droits.push("projet:lire".into()),
            AccesProjet::Ecrire => droits.push("projet:ecrire".into()),
        }
        if self.vie == Vie::Toujours {
            droits.push("toujours".into());
        }
        droits
    }
}

fn mot<'a>(o: &'a Map<String, Value>, cle: &str) -> Result<Option<&'a str>, String> {
    match o.get(cle) {
        None => Ok(None),
        Some(v) => v
            .as_str()
            .map(Some)
            .ok_or_else(|| format!("manifeste.backend.{cle} doit être un texte.")),
    }
}

fn programme(o: &Map<String, Value>) -> Result<Programme, String> {
    let Some(image) = mot(o, "image")? else {
        if o.contains_key("commande") {
            return Err("manifeste.backend.commande ne va qu'avec image.".into());
        }
        return match mot(o, "langage")? {
            Some("python") => Ok(Programme::Python),
            Some("javascript") => Ok(Programme::JavaScript),
            _ => Err(LANGAGES.into()),
        };
    };
    if o.contains_key("langage") {
        return Err("manifeste.backend prend langage ou image, pas les deux.".into());
    }
    // Elle finit dans les arguments du moteur de conteneurs.
    let permis = |c: char| c.is_ascii_alphanumeric() || "./:_-@".contains(c);
    let debut = image.starts_with(|c: char| c.is_ascii_alphanumeric());
    if !debut || image.len() > 255 || !image.chars().all(permis) {
        return Err(format!("manifeste.backend.image refusée : « {image} »."));
    }
    let refus = || {
        format!(
            "manifeste.backend.commande est une liste de {ARGUMENTS_MAX} textes au plus, le programme d'abord."
        )
    };
    let commande: Vec<String> = match o.get("commande") {
        None => Vec::new(),
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| refus())?,
    };
    let vide = commande.first().is_some_and(String::is_empty);
    if vide || commande.len() > ARGUMENTS_MAX || commande.iter().any(|a| a.contains('\0')) {
        return Err(refus());
    }
    Ok(Programme::Image {
        image: image.into(),
        commande,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lu(v: Value) -> Backend {
        Backend::lire(&v).unwrap()
    }

    #[test]
    fn a_short_backend_takes_the_safest_choices() {
        let b = lu(json!({ "langage": "python" }));
        assert_eq!(
            b,
            Backend {
                programme: Programme::Python,
                vie: Vie::Vue,
                reseau: false,
                projet: AccesProjet::Aucun,
                machine: Choix::Auto,
            }
        );
        assert!(b.droits().is_empty() && b.a_son_code());
        let dit = json!({ "langage": "python", "vie": "vue", "reseau": false, "projet": "aucun", "machine": "auto" });
        assert_eq!(lu(dit).json(), json!({ "langage": "python" }));
    }

    #[test]
    fn a_full_backend_reads_back_and_names_its_rights() {
        for (v, droits) in [
            (
                json!({ "langage": "javascript", "vie": "ouverte", "projet": "lire" }),
                vec!["projet:lire"],
            ),
            (
                json!({ "image": "ghcr.io/a/b_c:1@sha256:ab", "commande": ["serveur", ""], "vie": "toujours",
                        "reseau": true, "projet": "ecrire", "machine": "seulement:pc" }),
                vec![
                    "image:ghcr.io/a/b_c:1@sha256:ab",
                    "reseau",
                    "projet:ecrire",
                    "toujours",
                ],
            ),
            (json!({ "image": "nginx" }), vec!["image:nginx"]),
        ] {
            let b = lu(v.clone());
            assert_eq!(b.json(), v);
            assert_eq!(b.droits(), droits);
            assert_eq!(b.a_son_code(), v.get("langage").is_some());
        }
    }

    #[test]
    fn a_wrong_backend_says_what_is_wrong() {
        let long = "a".repeat(256);
        for (v, dit) in [
            (json!("python"), "un objet"),
            (json!({}), "langage vaut"),
            (json!({ "langage": "php" }), "langage vaut"),
            (json!({ "langage": 1 }), "langage doit être un texte"),
            (
                json!({ "langage": "python", "droits": 1 }),
                "« droits ». Clés possibles : langage, image",
            ),
            (json!({ "langage": "python", "vie": "tour" }), "vie vaut"),
            (
                json!({ "langage": "python", "reseau": "oui" }),
                "reseau vaut",
            ),
            (
                json!({ "langage": "python", "projet": "tout" }),
                "projet vaut",
            ),
            (
                json!({ "langage": "python", "machine": "pc" }),
                "choix de machine inconnu",
            ),
            (
                json!({ "langage": "python", "commande": ["a"] }),
                "ne va qu'avec image",
            ),
            (json!({ "langage": "python", "image": "a" }), "pas les deux"),
            (json!({ "image": "--privileged" }), "refusée"),
            (json!({ "image": "" }), "refusée"),
            (json!({ "image": "a b" }), "refusée"),
            (json!({ "image": long }), "refusée"),
            (json!({ "image": "a", "commande": "sh" }), "une liste"),
            (json!({ "image": "a", "commande": [""] }), "une liste"),
            (json!({ "image": "a", "commande": ["a\0"] }), "une liste"),
            (
                json!({ "image": "a", "commande": vec!["a"; 101] }),
                "une liste",
            ),
        ] {
            let e = Backend::lire(&v).unwrap_err();
            assert!(e.contains(dit), "{v} : {e}");
        }
        assert!(Backend::lire(&json!({ "image": &long[1..], "commande": vec!["a"; 100] })).is_ok());
    }
}
