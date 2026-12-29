//! Les langues du moteur (voir `docs/langues.md`). Le français est écrit dans
//! le code, avec [`tr!`], [`trn!`] ou [`texte!`] ; les autres langues sont des
//! catalogues, `langues/<code>.json`, dont les clés sont ces textes français.
//!
//! Binome parle une langue à la fois, posée au démarrage et au changement du
//! réglage. Tant que rien n'est posé, c'est le français du code.

pub mod donnees;

use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};

pub use binome_langue_macro::{texte, tr, trn};
use serde_json::Value;

/// Une langue proposée.
pub struct Langue {
    pub code: &'static str,
    /// Son nom, dans cette langue.
    pub nom: &'static str,
    catalogue: &'static str,
    /// La forme (`Intl.PluralRules`) qui va avec un nombre entier.
    accord: fn(u64) -> &'static str,
}

/// Combien de langues.
const NOMBRE: usize = 2;

/// Les langues, celle par défaut d'abord. En ajouter une : son catalogue ici et
/// dans `web/src/langues`, et sa ligne.
pub static LANGUES: [Langue; NOMBRE] = [
    Langue {
        code: "en",
        nom: "English",
        catalogue: include_str!("../langues/en.json"),
        accord: |n| if n == 1 { "one" } else { "other" },
    },
    Langue {
        code: "fr",
        nom: "Français",
        catalogue: "{}",
        accord: |n| if n < 2 { "one" } else { "other" },
    },
];

type Catalogue = HashMap<String, Value>;

/// Un catalogue illisible arrêterait Binome : `tests/catalogues.rs` les lit tous.
static CATALOGUES: LazyLock<Vec<Catalogue>> = LazyLock::new(|| {
    LANGUES
        .iter()
        .map(|l| serde_json::from_str(l.catalogue).expect("catalogue de langue illisible"))
        .collect()
});

const FRANCAIS: usize = 1;
static ACTIVE: AtomicUsize = AtomicUsize::new(FRANCAIS);

/// La langue que parle Binome.
pub fn langue() -> &'static Langue {
    &LANGUES[ACTIVE.load(Ordering::Relaxed)]
}

fn rang(code: &str) -> Option<usize> {
    LANGUES.iter().position(|l| l.code == code)
}

/// Vrai pour une langue proposée.
pub fn connue(code: &str) -> bool {
    rang(code).is_some()
}

/// Change la langue de Binome ; `false`, et rien ne change, si elle est inconnue.
pub fn choisir(code: &str) -> bool {
    let trouvee = rang(code);
    if let Some(i) = trouvee {
        ACTIVE.store(i, Ordering::Relaxed);
    }
    trouvee.is_some()
}

/// La traduction de `cle`, `None` si elle n'en a pas (toujours en français).
pub fn traduit(cle: &str) -> Option<&'static str> {
    traduit_en(langue().code, cle)
}

/// Comme [`traduit`], dans une langue donnée.
pub fn traduit_en(code: &str, cle: &str) -> Option<&'static str> {
    CATALOGUES[rang(code)?].get(cle)?.as_str()
}

/// La traduction de `cle` accordée avec `n`.
pub fn accorde(cle: &str, n: u64) -> Option<&'static str> {
    accorde_en(langue().code, cle, n)
}

/// Comme [`accorde`], dans une langue donnée.
pub fn accorde_en(code: &str, cle: &str, n: u64) -> Option<&'static str> {
    let i = rang(code)?;
    choisir_forme(CATALOGUES[i].get(cle)?, (LANGUES[i].accord)(n))
}

fn choisir_forme<'a>(traduction: &'a Value, forme: &str) -> Option<&'a str> {
    traduction
        .get(forme)
        .or_else(|| traduction.get("other"))?
        .as_str()
}

/// Un texte marqué par [`texte!`], ou toute clé du catalogue, dans la langue de
/// Binome ; sans traduction, le français, sans la précision après `||`.
pub fn dire(cle: &'static str) -> &'static str {
    traduit(cle).unwrap_or_else(|| lisible(cle))
}

fn lisible(cle: &str) -> &str {
    cle.split("||").next().unwrap_or_default()
}

/// Met chaque valeur à la place de son nom entre accolades. Une valeur qui
/// contient elle-même des accolades reste telle quelle.
pub fn poser(texte: &str, valeurs: &[(&str, String)]) -> String {
    let mut sortie = String::new();
    let mut reste = texte;
    while let Some(i) = reste.find('{') {
        sortie.push_str(&reste[..i]);
        let suite = &reste[i..];
        let trouvee = valeurs.iter().find(|(nom, _)| {
            suite[1..].starts_with(nom) && suite[1 + nom.len()..].starts_with('}')
        });
        reste = match trouvee {
            Some((nom, valeur)) => {
                sortie.push_str(valeur);
                &suite[nom.len() + 2..]
            }
            None => {
                sortie.push('{');
                &suite[1..]
            }
        };
    }
    sortie + reste
}

/// La langue proposée que préfère un navigateur, d'après son en-tête
/// `Accept-Language` ; `None` s'il n'en demande aucune que Binome parle.
pub fn preferee(entete: &str) -> Option<&'static str> {
    let mut mieux: Option<(f32, &'static str)> = None;
    for demande in entete.split(',') {
        let mut parties = demande.split(';').map(str::trim);
        let langue = parties.next().unwrap_or_default().to_ascii_lowercase();
        let principale = langue.split('-').next().unwrap_or_default();
        let poids = parties
            .find_map(|p| p.strip_prefix("q="))
            .map_or(Some(1.0), |q| q.parse::<f32>().ok())
            .unwrap_or(0.0);
        // À poids égal, la première demandée l'emporte.
        if let Some(i) = rang(principale)
            && poids > mieux.map_or(0.0, |m| m.0)
        {
            mieux = Some((poids, LANGUES[i].code));
        }
    }
    mieux.map(|m| m.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_langues_connues_se_choisissent() {
        assert_eq!(langue().nom, "Français");
        assert!(connue("en") && connue("fr"));
        assert!(!connue("") && !connue("tlh"));
        assert!(!choisir("tlh"));
        assert!(choisir("fr"));
        assert_eq!(langue().code, "fr");
    }

    #[test]
    fn les_valeurs_prennent_leur_place() {
        let v = [("nom", "{0}".to_string()), ("0", "deux".to_string())];
        assert_eq!(poser("{0} pour {nom}, {0}", &v), "deux pour {0}, deux");
        assert_eq!(
            poser("{ {autre} {nomme} {nom", &v),
            "{ {autre} {nomme} {nom"
        );
        assert_eq!(poser("été", &v), "été");
    }

    #[test]
    fn la_forme_suit_le_nombre_et_la_langue() {
        let accord = |code: &str, n| (LANGUES[rang(code).unwrap()].accord)(n);
        assert_eq!(
            [0, 1, 2].map(|n| accord("en", n)),
            ["other", "one", "other"]
        );
        assert_eq!([0, 1, 2].map(|n| accord("fr", n)), ["one", "one", "other"]);
        let formes = serde_json::json!({ "one": "un", "other": "des" });
        assert_eq!(choisir_forme(&formes, "one"), Some("un"));
        assert_eq!(choisir_forme(&formes, "few"), Some("des"));
        assert_eq!(choisir_forme(&Value::Null, "one"), None);
    }

    #[test]
    fn sans_traduction_le_francais_reste() {
        assert_eq!(traduit("Jamais traduit"), None);
        assert_eq!(traduit_en("en", "Jamais traduit"), None);
        assert_eq!(accorde_en("en", "{n} jamais traduit", 2), None);
        assert_eq!(dire("Passé||verbe"), "Passé");
    }

    #[test]
    fn le_navigateur_dit_sa_langue() {
        for (entete, attendue) in [
            ("fr-FR,fr;q=0.9,en-US;q=0.8,en;q=0.7", Some("fr")),
            ("en-US,en;q=0.9,fr;q=0.8", Some("en")),
            ("de-DE,de;q=0.9,fr;q=0.5,en;q=0.4", Some("fr")),
            ("en;q=0.4, FR ; q=0.5", Some("fr")),
            ("fr,en", Some("fr")),
            ("en,fr", Some("en")),
            ("de,*;q=0.5", None),
            ("fr;q=0", None),
            ("fr;q=beaucoup,en;q=0.1", Some("en")),
            ("fro", None),
            ("", None),
        ] {
            assert_eq!(preferee(entete), attendue, "{entete}");
        }
    }
}
