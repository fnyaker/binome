//! Ce qui lance un flux, en plus du bouton : une liste dans son étape de
//! départ.

use binome_langue::tr;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::modele::Flux;

/// Un minuteur ne part pas plus souvent.
pub const MINUTES_MIN: u32 = 1;
const JOUR: u32 = 24 * 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "genre", rename_all = "snake_case", deny_unknown_fields)]
pub enum Declencheur {
    /// `/nom` dans le fil.
    Commande {},
    /// Un outil `flux_nom` que les agents appellent.
    Outil {},
    /// Un agent finit son tour ; un refus le remet au travail, au plus
    /// `renvois` fois.
    FinDeTour {
        /// Le nom de l'agent ; vide : tous.
        #[serde(default)]
        agent: String,
        #[serde(default = "renvois")]
        renvois: u32,
    },
    /// Avant d'envoyer du code sur un dépôt distant ; un refus bloque l'envoi.
    AvantPush {},
    /// Un agent montre une version de l'application à l'humain ; un rejet
    /// arrête le flux.
    VersionMontree {},
    /// Un commit vient d'être fait dans le dépôt du projet.
    ApresCommit {},
    /// Un appel HTTP à l'adresse secrète du flux ; elle n'est jamais dans le
    /// document.
    AppelExterieur {},
    /// Toutes les `minutes`, ou à `heure` (« 07:30 »), certains jours (1 lundi
    /// à 7 dimanche ; vide : tous).
    Minuteur {
        #[serde(default)]
        minutes: Option<u32>,
        #[serde(default)]
        heure: Option<String>,
        #[serde(default)]
        jours: Vec<u8>,
    },
    /// Un événement sur le bus des cartes.
    Evenement { sujet: String },
    /// L'humain ou un agent change un élément du canevas.
    Element { element: String },
    /// Un fichier du dossier de travail change (un motif, « src/**/*.rs »).
    Fichier { motif: String },
}

fn renvois() -> u32 {
    2
}

impl Declencheur {
    /// Ce que chacun apporte dans `entree`, en plus des champs du flux.
    pub fn apporte(&self) -> &'static [&'static str] {
        match self {
            Declencheur::Commande {} | Declencheur::Outil {} => &["agent"],
            Declencheur::FinDeTour { .. } => &["agent", "demande", "reponse"],
            Declencheur::AvantPush {} => &[
                "agent", "depot", "distant", "branche", "commits", "fichiers", "diff",
            ],
            Declencheur::VersionMontree {} => {
                &["agent", "version", "recette", "question", "demande"]
            }
            Declencheur::ApresCommit {} => &[
                "agent", "auteur", "commit", "titre", "message", "branche", "fichiers", "diff",
            ],
            Declencheur::AppelExterieur {} => &["corps"],
            Declencheur::Minuteur { .. } => &["date"],
            Declencheur::Evenement { .. } => &["sujet", "donnees", "auteur"],
            Declencheur::Element { .. } => &["element", "titre", "texte"],
            Declencheur::Fichier { .. } => &["fichiers"],
        }
    }

    /// Peut-il partir sans que personne ne le demande ?
    pub fn automatique(&self) -> bool {
        !matches!(self, Declencheur::Commande {} | Declencheur::Outil {})
    }

    fn defaut(&self) -> Option<String> {
        match self {
            Declencheur::Minuteur {
                minutes: Some(m),
                heure: None,
                ..
            } if *m >= MINUTES_MIN => None,
            Declencheur::Minuteur {
                minutes: None,
                heure: Some(h),
                jours,
            } => (minute_du_jour(h).is_none() || jours.iter().any(|j| !(1..=7).contains(j))).then(
                || tr!("L'heure s'écrit « 07:30 », les jours de 1 (lundi) à 7 (dimanche).").into(),
            ),
            Declencheur::Minuteur { .. } => {
                Some(tr!("Un minuteur a besoin d'un nombre de minutes, ou d'une heure.").into())
            }
            Declencheur::Evenement { sujet } if sujet.trim().is_empty() => {
                Some(tr!("Choisis le sujet que le flux écoute.").into())
            }
            Declencheur::Element { element } if element.trim().is_empty() => {
                Some(tr!("Choisis l'élément que le flux surveille.").into())
            }
            Declencheur::Fichier { motif } => binome_core::fichiers::Motif::lire(motif)
                .err()
                .map(|e| e.to_string()),
            _ => None,
        }
    }
}

/// « 07:30 » → 450.
fn minute_du_jour(h: &str) -> Option<u32> {
    let (h, m) = h.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// Dans combien de minutes un minuteur part, s'il est `jour` (1 lundi) et la
/// `minute` du jour. Jamais zéro : celui qui vient de partir attend le suivant.
pub fn prochain(d: &Declencheur, jour: u8, minute: u32) -> Option<u32> {
    let Declencheur::Minuteur {
        minutes,
        heure,
        jours,
    } = d
    else {
        return None;
    };
    if d.defaut().is_some() {
        return None;
    }
    if let Some(m) = minutes {
        return Some(*m);
    }
    let voulue = minute_du_jour(heure.as_deref()?)?;
    (0..=7u32)
        .map(|n| (n, (u32::from(jour) - 1 + n) % 7 + 1))
        .filter(|(_, j)| jours.is_empty() || jours.iter().any(|v| u32::from(*v) == *j))
        .map(|(n, _)| n * JOUR + voulue)
        .find(|m| *m > minute)
        .map(|m| m - minute)
}

/// Les déclencheurs du flux ; ceux qui sont mal écrits sont ignorés.
pub fn du_flux(flux: &Flux) -> Vec<Declencheur> {
    lire(flux).into_iter().filter_map(Result::ok).collect()
}

/// Chaque déclencheur du flux, ou ce qui ne va pas.
pub fn lire(flux: &Flux) -> Vec<Result<Declencheur, String>> {
    let Some(depart) = flux.depart() else {
        return Vec::new();
    };
    depart
        .liste("declencheurs")
        .iter()
        .map(|v: &Value| {
            let d: Declencheur = serde_json::from_value(v.clone()).map_err(|_| {
                tr!(
                    "Déclencheur mal écrit : {v}. Possibles : {}.",
                    json!([
                        { "genre": "commande" }, { "genre": "outil" },
                        { "genre": "fin_de_tour", "agent": "", "renvois": 2 },
                        { "genre": "avant_push" }, { "genre": "version_montree" },
                        { "genre": "apres_commit" },
                        { "genre": "appel_exterieur" },
                        { "genre": "minuteur", "minutes": 30 },
                        { "genre": "minuteur", "heure": "07:30", "jours": [1] },
                        { "genre": "evenement", "sujet": "projet/x" },
                        { "genre": "element", "element": "<id>" },
                        { "genre": "fichier", "motif": "src/**" }
                    ])
                )
            })?;
            match d.defaut() {
                None => Ok(d),
                Some(e) => Err(e),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lus(liste: Value) -> Vec<Result<Declencheur, String>> {
        let flux = json!({ "nom": "f", "noeuds": [
            { "nom": "d", "sorte": "depart", "params": { "declencheurs": liste } }] });
        lire(&Flux::lire(&flux).unwrap())
    }

    #[test]
    fn the_well_written_ones_are_read() {
        let l = lus(json!([
            { "genre": "commande" }, { "genre": "outil" }, { "genre": "avant_push" },
            { "genre": "fin_de_tour" }, { "genre": "version_montree" }, { "genre": "minuteur", "minutes": 1 },
            { "genre": "minuteur", "heure": "23:59", "jours": [1, 7] },
            { "genre": "evenement", "sujet": "a" }, { "genre": "element", "element": "e" },
            { "genre": "fichier", "motif": "src/*.rs" }, { "genre": "apres_commit" },
            { "genre": "appel_exterieur" }
        ]));
        let l: Vec<_> = l.into_iter().map(Result::unwrap).collect();
        assert_eq!(
            l[3],
            Declencheur::FinDeTour {
                agent: "".into(),
                renvois: 2
            }
        );
        let auto: Vec<bool> = l.iter().map(Declencheur::automatique).collect();
        assert_eq!(
            auto,
            [
                false, false, true, true, true, true, true, true, true, true, true, true
            ]
        );
        for d in &l {
            assert!(
                !d.apporte().is_empty() && !d.apporte().contains(&""),
                "{d:?}"
            );
        }
        assert!(l[2].apporte().contains(&"diff") && l[3].apporte().contains(&"reponse"));
        assert!(l[4].apporte().contains(&"demande"));
        assert!(l[10].apporte().contains(&"commit"));
    }

    #[test]
    fn the_others_say_what_is_missing() {
        for (d, dit) in [
            (json!({ "genre": "lune" }), "mal écrit"),
            (json!({ "genre": "commande", "x": 1 }), "mal écrit"),
            (json!({ "genre": "minuteur" }), "nombre de minutes"),
            (
                json!({ "genre": "minuteur", "minutes": 0 }),
                "nombre de minutes",
            ),
            (
                json!({ "genre": "minuteur", "minutes": 5, "heure": "07:30" }),
                "nombre de minutes",
            ),
            (json!({ "genre": "minuteur", "heure": "24:00" }), "07:30"),
            (json!({ "genre": "minuteur", "heure": "10:60" }), "07:30"),
            (json!({ "genre": "minuteur", "heure": "dix" }), "07:30"),
            (
                json!({ "genre": "minuteur", "heure": "10:00", "jours": [8] }),
                "07:30",
            ),
            (json!({ "genre": "evenement", "sujet": " " }), "sujet"),
            (json!({ "genre": "element", "element": "" }), "élément"),
            (json!({ "genre": "fichier", "motif": "../x" }), "."),
        ] {
            let e = lus(json!([d])).remove(0).unwrap_err();
            assert!(e.contains(dit), "{e}");
        }
    }

    #[test]
    fn a_flow_keeps_only_the_good_ones() {
        let flux = json!({ "nom": "f", "noeuds": [{ "nom": "d", "sorte": "depart",
            "params": { "declencheurs": [{ "genre": "commande" }, { "genre": "x" }] } }] });
        assert_eq!(
            du_flux(&Flux::lire(&flux).unwrap()),
            [Declencheur::Commande {}]
        );
        assert_eq!(du_flux(&Flux::default()), []);
    }

    #[test]
    fn a_timer_knows_when_it_goes_next() {
        let m = |v: Value| lus(json!([v])).remove(0).unwrap();
        assert_eq!(
            prochain(&m(json!({ "genre": "minuteur", "minutes": 30 })), 1, 5),
            Some(30)
        );
        let matin = m(json!({ "genre": "minuteur", "heure": "07:30" }));
        assert_eq!(prochain(&matin, 3, 449), Some(1));
        assert_eq!(prochain(&matin, 3, 450), Some(JOUR), "il vient de partir");
        assert_eq!(prochain(&matin, 7, 600), Some(JOUR - 150));
        let lundi = m(json!({ "genre": "minuteur", "heure": "07:30", "jours": [1] }));
        assert_eq!(prochain(&lundi, 1, 0), Some(450));
        assert_eq!(prochain(&lundi, 1, 450), Some(7 * JOUR));
        assert_eq!(prochain(&lundi, 7, 450), Some(JOUR));
        assert_eq!(prochain(&lundi, 2, 450), Some(6 * JOUR));
        assert_eq!(prochain(&Declencheur::Commande {}, 1, 0), None);
        let casse = Declencheur::Minuteur {
            minutes: None,
            heure: None,
            jours: vec![],
        };
        assert_eq!(prochain(&casse, 1, 0), None);
    }
}
