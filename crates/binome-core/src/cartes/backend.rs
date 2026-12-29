//! La clé `backend` du manifeste : le programme de la carte, dans son propre
//! conteneur (voir `docs/back-end.md` § 1).

use binome_langue::{dire, texte, tr};
use binome_machines::{Choix, Vie};
use serde_json::{Map, Value, json};

use crate::recettes::est_paquet;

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
    /// Le bureau de Binome (voir `docs/hublot.md` § 5).
    Hublot {
        /// Vide : rien ne s'ouvre.
        depart: String,
        /// Triés, sans doublon.
        paquets: Vec<String>,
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
    /// En minutes ; `None` : ce que choisit Binome.
    pub veille: Option<u32>,
    pub reseau: bool,
    pub projet: AccesProjet,
    pub machine: Choix,
}

const CLES: &str = "langage, image, commande, hublot, vie, veille, reseau, projet, machine";
const LANGAGES: &str = texte!("manifeste.backend.langage vaut python ou javascript.");
const ARGUMENTS_MAX: usize = 100;
/// Un jour.
const VEILLE_MAX: u32 = 1440;
const VEILLE: u32 = 2;
/// Un bureau garde ses fenêtres pendant qu'un agent réfléchit.
const VEILLE_HUBLOT: u32 = 30;
/// Le tunnel par où passe l'écran d'un bureau.
pub const ECRAN: &str = "ecran";
const DEPART: &str = "foot";
const DEPART_MAX: usize = 1000;
const PAQUETS_MAX: usize = 50;

impl Backend {
    pub fn lire(v: &Value) -> Result<Backend, String> {
        let o = v.as_object().ok_or(tr!(
            "manifeste.backend doit être un objet : {{ \"langage\": \"python\" }}."
        ))?;
        if let Some(autre) = o.keys().find(|c| !CLES.split(", ").any(|x| x == *c)) {
            return Err(tr!(
                "Clé inconnue dans manifeste.backend : « {autre} ». Clés possibles : {CLES}."
            ));
        }
        Ok(Backend {
            programme: programme(o)?,
            vie: match mot(o, "vie")? {
                None | Some("vue") => Vie::Vue,
                Some("ouverte") => Vie::Ouverte,
                Some("toujours") => Vie::Toujours,
                _ => return Err(tr!("manifeste.backend.vie vaut vue, ouverte ou toujours.").into()),
            },
            veille: match o.get("veille") {
                None => None,
                Some(v) => {
                    let minutes = v.as_u64().and_then(|n| u32::try_from(n).ok());
                    let bon = minutes.filter(|n| (1..=VEILLE_MAX).contains(n));
                    Some(bon.ok_or(tr!(
                        "manifeste.backend.veille est un nombre de minutes, de 1 à 1440."
                    ))?)
                }
            },
            reseau: match o.get("reseau") {
                None => false,
                Some(v) => v
                    .as_bool()
                    .ok_or(tr!("manifeste.backend.reseau vaut true ou false."))?,
            },
            projet: match mot(o, "projet")? {
                None | Some("aucun") => AccesProjet::Aucun,
                Some("lire") => AccesProjet::Lire,
                Some("ecrire") => AccesProjet::Ecrire,
                _ => return Err(tr!("manifeste.backend.projet vaut aucun, lire ou ecrire.").into()),
            },
            machine: Choix::try_from(mot(o, "machine")?.unwrap_or("auto").to_string())
                .map_err(|e| tr!("manifeste.backend.machine : {e}."))?,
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
            Programme::Hublot { depart, paquets } => {
                let mut h = Map::new();
                if depart != DEPART {
                    h.insert("depart".into(), json!(depart));
                }
                if !paquets.is_empty() {
                    h.insert("paquets".into(), json!(paquets));
                }
                o.insert("hublot".into(), Value::Object(h))
            }
        };
        if self.vie != Vie::Vue {
            o.insert("vie".into(), json!(self.vie));
        }
        if let Some(minutes) = self.veille {
            o.insert("veille".into(), json!(minutes));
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
        matches!(self.programme, Programme::Python | Programme::JavaScript)
    }

    pub fn est_hublot(&self) -> bool {
        matches!(self.programme, Programme::Hublot { .. })
    }

    /// Les minutes sans usage après lesquelles il s'arrête.
    pub fn veille(&self) -> u32 {
        self.veille.unwrap_or(match self.programme {
            Programme::Hublot { .. } => VEILLE_HUBLOT,
            _ => VEILLE,
        })
    }

    /// Ce que l'humain doit permettre avant un lancement, un mot par droit. Un
    /// accord gardé vaut pour ces mots-là : une autre image en demande un autre.
    pub fn droits(&self) -> Vec<String> {
        let mut droits = Vec::new();
        match &self.programme {
            Programme::Image { image, .. } => droits.push(format!("image:{image}")),
            Programme::Hublot { paquets, .. } if !paquets.is_empty() => {
                droits.push(format!("paquets:{}", paquets.join(" ")));
            }
            _ => {}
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
            .ok_or_else(|| tr!("manifeste.backend.{cle} doit être un texte.")),
    }
}

fn hublot(v: &Value) -> Result<Programme, String> {
    let o = v.as_object().ok_or(tr!(
        "manifeste.backend.hublot est un objet : {{ \"depart\": \"foot\", \"paquets\": [] }}."
    ))?;
    if let Some(autre) = o
        .keys()
        .find(|c| !["depart", "paquets"].contains(&c.as_str()))
    {
        return Err(tr!(
            "Clé inconnue dans manifeste.backend.hublot : « {autre} ». Clés possibles : depart, paquets."
        ));
    }
    let depart = match o.get("depart") {
        None => DEPART,
        Some(v) => v
            .as_str()
            .filter(|t| t.chars().count() <= DEPART_MAX && !t.contains('\0'))
            .ok_or(tr!(
                "manifeste.backend.hublot.depart est une commande de 1000 caractères au plus."
            ))?,
    };
    let mut paquets: Vec<String> = match o.get("paquets") {
        None => Vec::new(),
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| {
            tr!("manifeste.backend.hublot.paquets est une liste de paquets Debian.")
        })?,
    };
    if let Some(p) = paquets.iter().find(|p| !est_paquet(p)) {
        return Err(tr!("Paquet Debian refusé : « {p} »."));
    }
    paquets.sort();
    paquets.dedup();
    if paquets.len() > PAQUETS_MAX {
        return Err(tr!("{PAQUETS_MAX} paquets au plus dans un bureau."));
    }
    Ok(Programme::Hublot {
        depart: depart.into(),
        paquets,
    })
}

fn programme(o: &Map<String, Value>) -> Result<Programme, String> {
    if let Some(v) = o.get("hublot") {
        if ["langage", "image", "commande"]
            .iter()
            .any(|c| o.contains_key(*c))
        {
            return Err(
                tr!("manifeste.backend.hublot va sans langage, ni image, ni commande.").into(),
            );
        }
        return hublot(v);
    }
    let Some(image) = mot(o, "image")? else {
        if o.contains_key("commande") {
            return Err(tr!("manifeste.backend.commande ne va qu'avec image.").into());
        }
        return match mot(o, "langage")? {
            Some("python") => Ok(Programme::Python),
            Some("javascript") => Ok(Programme::JavaScript),
            _ => Err(dire(LANGAGES).into()),
        };
    };
    if o.contains_key("langage") {
        return Err(tr!("manifeste.backend prend langage ou image, pas les deux.").into());
    }
    // Elle finit dans les arguments du moteur de conteneurs.
    let permis = |c: char| c.is_ascii_alphanumeric() || "./:_-@".contains(c);
    let debut = image.starts_with(|c: char| c.is_ascii_alphanumeric());
    if !debut || image.len() > 255 || !image.chars().all(permis) {
        return Err(tr!("manifeste.backend.image refusée : « {image} »."));
    }
    let refus = || {
        tr!(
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
                veille: None,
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
    fn a_desktop_is_a_backend_of_binome() {
        let b = lu(json!({ "hublot": {} }));
        assert!(b.est_hublot() && !b.a_son_code());
        assert_eq!((b.veille(), b.droits().len()), (30, 0));
        assert_eq!(b.json(), json!({ "hublot": {} }));
        let v =
            json!({ "hublot": { "depart": "", "paquets": ["gimp", "apt", "gimp"] }, "veille": 5 });
        let b = lu(v);
        assert_eq!(
            b.programme,
            Programme::Hublot {
                depart: "".into(),
                paquets: vec!["apt".into(), "gimp".into()]
            }
        );
        assert_eq!(b.droits(), ["paquets:apt gimp"]);
        assert_eq!(b.veille(), 5);
        assert_eq!(
            b.json(),
            json!({ "hublot": { "depart": "", "paquets": ["apt", "gimp"] }, "veille": 5 })
        );
        let b = lu(json!({ "langage": "python" }));
        assert!(!b.est_hublot());
        assert_eq!(b.veille(), 2);
        assert_eq!(
            lu(json!({ "langage": "python", "veille": 1440 })).veille(),
            1440
        );

        let noms = |n: usize| (0..n).map(|i| format!("p{i:02}")).collect::<Vec<_>>();
        let h = |v: Value| Backend::lire(&json!({ "hublot": v }));
        assert!(h(json!({ "paquets": noms(50), "depart": "é".repeat(1000) })).is_ok());
        for (v, dit) in [
            (json!(true), "hublot est un objet"),
            (
                json!({ "taille": 1 }),
                "« taille ». Clés possibles : depart, paquets",
            ),
            (json!({ "depart": 1 }), "une commande de 1000"),
            (
                json!({ "depart": "é".repeat(1001) }),
                "une commande de 1000",
            ),
            (json!({ "depart": "a\0" }), "une commande de 1000"),
            (json!({ "paquets": "gimp" }), "liste de paquets"),
            (json!({ "paquets": ["--yes"] }), "« --yes »"),
            (json!({ "paquets": noms(51) }), "50 paquets au plus"),
        ] {
            let e = h(v.clone()).unwrap_err();
            assert!(e.contains(dit), "{v} : {e}");
        }
        for cle in ["langage", "image", "commande"] {
            let e = Backend::lire(&json!({ "hublot": {}, cle: "a" })).unwrap_err();
            assert!(e.contains("va sans langage"), "{e}");
        }
        for v in [json!(0), json!(1441), json!(1.5), json!("2")] {
            let e = Backend::lire(&json!({ "hublot": {}, "veille": v })).unwrap_err();
            assert!(e.contains("nombre de minutes"), "{e}");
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
