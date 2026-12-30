//! Les modèles de cartes et de canevas (voir `docs/modeles.md`).
//!
//! Une carte créée d'après un modèle en est une copie : son code peut changer
//! sans toucher au modèle. Trois niveaux : livrés avec Binome, communs à tous
//! les projets (fichiers), du projet (dans son document).

mod doc;
mod langues;
mod livres;
mod parametres;
mod taches;

use binome_langue::tr;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub(crate) use doc::fusionner;
pub use doc::{
    Boite, Copie, Genre, Lien, Plan, appliquer, composer, confier, creer_canevas, creer_carte,
    du_projet, effacer, enregistrer, est_a_marquer, intacte, lien, livree, marquer, plan, valeurs,
};
pub use livres::{livres, livres_en, module_livre};
pub use parametres::{Choix, Parametre, Sorte, identifiant, reporter, reprendre, verifier};
pub use taches::{
    Arrivee, Demande, Prise, Statut, Taches, a_donner, a_une_file, arrivees, prendre, prise,
    rendre, taches,
};

use crate::cartes::{Champ, Code, Manifest};
use crate::fichiers::Motif;

/// Taille maximale du code d'un modèle enregistré.
const MAX_CODE: usize = 1 << 20;

/// D'où vient un modèle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Niveau {
    Livre,
    /// D'un plugin allumé dans le projet (`docs/plugins.md`) ; l'id du modèle
    /// est `plugin:id`.
    Plugin,
    Commun,
    Projet,
}

impl Niveau {
    pub fn libelle(self) -> &'static str {
        match self {
            Niveau::Livre => tr!("livré"),
            Niveau::Plugin => tr!("d'un plugin"),
            Niveau::Commun => tr!("commun à tous les projets"),
            Niveau::Projet => tr!("du projet"),
        }
    }
}

/// Un modèle : une carte, un canevas avec ses cartes et ses sous-canevas, ou un
/// flux de travail.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Modele {
    pub id: String,
    pub nom: String,
    pub version: u32,
    #[serde(default)]
    pub description: String,
    /// Comment un agent s'en sert (l'état, les gestes) : lue par `lire_modele`
    /// et `lire_carte`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub aide: String,
    #[serde(default = "largeur")]
    pub largeur: f64,
    #[serde(default = "hauteur")]
    pub hauteur: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parametres: Vec<Parametre>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub html: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub css: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub js: String,
    /// Son module Rust (docs/rust.md).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rust: String,
    /// Son back-end (docs/back-end.md).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub backend: String,
    /// Le manifeste, où `{{parametre}}` prend sa valeur.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub manifeste: Value,
    /// Un modèle de canevas : ce qu'il pose. Il n'a alors ni code ni paramètre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canevas: Option<Contenu>,
    /// Un modèle de flux de travail (`docs/flux.md`) : sa définition, et rien
    /// d'autre. `binome-flux` la lit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flux: Option<Value>,
}

fn largeur() -> f64 {
    crate::cartes::LARGEUR
}

fn hauteur() -> f64 {
    crate::cartes::HAUTEUR
}

/// Ce qu'un modèle de canevas pose, de gauche à droite.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contenu {
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(default)]
    pub cartes: Vec<CarteDeModele>,
    #[serde(default)]
    pub canevas: Vec<SousCanevas>,
    /// Sous le reste ; un cadre n'en contient pas d'autre.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cadres: Vec<CadreDeModele>,
}

/// Un cadre et ce qu'il groupe (voir `docs/reperes.md` § 3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CadreDeModele {
    pub titre: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plie: bool,
    #[serde(default)]
    pub contenu: Contenu,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CarteDeModele {
    pub modele: String,
    pub titre: String,
    #[serde(default)]
    pub parametres: Map<String, Value>,
    #[serde(default)]
    pub etat: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SousCanevas {
    pub nom: String,
    #[serde(default)]
    pub contenu: Contenu,
}

impl Modele {
    /// Un modèle fait de la définition d'un flux.
    pub fn de_flux(
        (id, nom, description): (&str, &str, &str),
        version: u32,
        flux: Value,
    ) -> Modele {
        Modele {
            id: id.into(),
            nom: nom.into(),
            version,
            description: description.into(),
            aide: String::new(),
            largeur: largeur(),
            hauteur: hauteur(),
            parametres: Vec::new(),
            html: String::new(),
            css: String::new(),
            js: String::new(),
            rust: String::new(),
            backend: String::new(),
            manifeste: Value::Null,
            canevas: None,
            flux: Some(flux),
        }
    }

    pub fn code(&self) -> Code {
        Code {
            html: self.html.clone(),
            css: self.css.clone(),
            js: self.js.clone(),
            rust: self.rust.clone(),
            backend: self.backend.clone(),
        }
    }

    /// Le manifeste d'une carte avec ces valeurs.
    pub fn manifeste(&self, valeurs: &Map<String, Value>) -> Result<Manifest, String> {
        Manifest::lire(&reporter(&self.manifeste, valeurs))
    }

    /// Un modèle lisible et utilisable, ou pourquoi il ne l'est pas.
    pub fn lire(v: &Value) -> Result<Modele, String> {
        let m: Modele =
            serde_json::from_value(v.clone()).map_err(|e| tr!("Modèle illisible : {e}"))?;
        if m.id.is_empty() || m.id != identifiant(&m.id) {
            return Err(tr!(
                "Id de modèle invalide : « {} » (minuscules, chiffres et tirets).",
                m.id
            ));
        }
        if m.nom.trim().is_empty() {
            return Err(tr!("Un modèle a un nom.").into());
        }
        if let Some(f) = &m.flux {
            let autre = Modele {
                flux: None,
                ..Modele::de_flux((&m.id, &m.nom, &m.description), m.version, Value::Null)
            };
            if !f.is_object()
                || (Modele {
                    flux: None,
                    ..m.clone()
                }) != autre
            {
                return Err(tr!("Un modèle de flux n'a que sa définition.").into());
            }
            if f.to_string().len() > MAX_CODE {
                return Err(tr!("Un modèle de flux fait 1 Mio au plus.").into());
            }
        }
        let code = m.code();
        if Champ::TOUS
            .iter()
            .map(|c| code.champ(*c).len())
            .sum::<usize>()
            > MAX_CODE
        {
            return Err(tr!("Le code d'un modèle fait 1 Mio au plus.").into());
        }
        for p in m.parametres.iter().filter(|p| !p.motif.is_empty()) {
            Motif::lire(&p.motif).map_err(|e| tr!("Paramètre « {} » : {e}", p.nom))?;
        }
        let valeurs = verifier(&m.parametres, &Map::new(), &Map::new())?;
        m.manifeste(&valeurs)?;
        Ok(m)
    }
}

/// Une empreinte courte du code (FNV-1a, 64 bits) : elle dit si une carte a
/// été changée depuis son modèle. Ce n'est pas une protection.
pub fn empreinte(code: &Code) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for c in Champ::TOUS {
        let texte = code.champ(c);
        // Sans eux, les empreintes déjà gardées valent toujours. Chacun a sa
        // marque : le même texte dans l'un ou dans l'autre n'est pas pareil.
        let fin = if c == Champ::Backend { 1 } else { 0 };
        if c.facultatif() && texte.is_empty() {
            continue;
        }
        for octet in texte.bytes().chain([fin]) {
            h = (h ^ u64::from(octet)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("{h:016x}")
}

/// Le modèle `id` : celui du projet passe avant le commun, celui
/// d'un plugin, puis le livré.
pub fn trouver<'a>(modeles: &'a [(Niveau, Modele)], id: &str) -> Option<&'a (Niveau, Modele)> {
    [
        Niveau::Projet,
        Niveau::Commun,
        Niveau::Plugin,
        Niveau::Livre,
    ]
    .into_iter()
    .find_map(|n| modeles.iter().find(|(m, x)| *m == n && x.id == id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn minimal(id: &str) -> Value {
        json!({ "id": id, "nom": "N", "version": 1 })
    }

    #[test]
    fn a_model_is_read_with_its_defaults() {
        let m = Modele::lire(&minimal("mon-modele")).unwrap();
        assert_eq!((m.largeur, m.hauteur), (360.0, 240.0));
        assert_eq!(m.manifeste(&Map::new()).unwrap(), Manifest::default());
        assert_eq!(Modele::lire(&serde_json::to_value(&m).unwrap()).unwrap(), m);
    }

    #[test]
    fn an_unusable_model_is_refused() {
        let avec = |cle: &str, v: Value| {
            let mut m = minimal("m");
            m[cle] = v;
            Modele::lire(&m).unwrap_err()
        };
        assert!(avec("inconnu", json!(1)).starts_with("Modèle illisible"));
        assert!(avec("id", json!("")).starts_with("Id de modèle invalide"));
        assert!(avec("id", json!("../x")).starts_with("Id de modèle invalide"));
        assert_eq!(avec("nom", json!("  ")), "Un modèle a un nom.");
        assert!(avec("manifeste", json!({ "x": 1 })).contains("manifeste"));
        assert!(
            avec(
                "parametres",
                json!([{ "nom": "n", "libelle": "N", "sorte": "nombre", "defaut": "x" }])
            )
            .contains("nombre attendu")
        );
        assert!(
            avec(
                "parametres",
                json!([{ "nom": "f", "libelle": "F", "sorte": "fichier", "motif": "../*" }])
            )
            .starts_with("Paramètre « f » : ")
        );
        let mut m = minimal("m");
        m["html"] = json!("a".repeat(MAX_CODE - 2));
        m["css"] = json!("b");
        m["js"] = json!("c");
        assert!(Modele::lire(&m).is_ok());
        m["rust"] = json!("r");
        assert!(Modele::lire(&m).is_err());
        m["js"] = json!("");
        assert!(Modele::lire(&m).is_ok());
        m["rust"] = json!("");
        m["js"] = json!("c");
        m["backend"] = json!("b");
        assert!(Modele::lire(&m).is_err());
        m["backend"] = json!("");
        m["js"] = json!("cd");
        assert_eq!(
            Modele::lire(&m).unwrap_err(),
            "Le code d'un modèle fait 1 Mio au plus."
        );
    }

    #[test]
    fn a_flow_model_holds_a_flow_and_nothing_else() {
        let m = Modele::de_flux(("tri", "Tri", "Range."), 2, json!({ "nom": "Tri" }));
        assert_eq!(
            (m.id.as_str(), m.nom.as_str(), m.version),
            ("tri", "Tri", 2)
        );
        assert_eq!(
            json!(m),
            json!({ "id": "tri", "nom": "Tri", "version": 2, "description": "Range.",
                    "largeur": 360.0, "hauteur": 240.0, "flux": { "nom": "Tri" } })
        );
        assert_eq!(Modele::lire(&json!(m)), Ok(m.clone()));
        let refus = |cle: &str, v: Value| {
            let mut x = json!(m);
            x[cle] = v;
            Modele::lire(&x).unwrap_err()
        };
        for (cle, v) in [
            ("html", json!("<p>")),
            ("canevas", json!({})),
            ("manifeste", json!({ "fichiers": [] })),
            ("flux", json!("x")),
        ] {
            assert_eq!(refus(cle, v), "Un modèle de flux n'a que sa définition.");
        }
        let avec = |n: usize| json!({ "x": "a".repeat(n - r#"{"x":""}"#.len()) });
        let mut x = json!(m);
        x["flux"] = avec(MAX_CODE);
        assert!(Modele::lire(&x).is_ok());
        assert_eq!(
            refus("flux", avec(MAX_CODE + 1)),
            "Un modèle de flux fait 1 Mio au plus."
        );
    }

    #[test]
    fn the_manifest_takes_the_values() {
        let mut m = Modele::lire(&minimal("m")).unwrap();
        m.manifeste = json!({ "fichiers": ["{{f}}"] });
        let v = json!({ "f": "a.csv" }).as_object().unwrap().clone();
        assert_eq!(
            m.manifeste(&v).unwrap().json(),
            json!({ "fichiers": ["a.csv"] })
        );
        let v = json!({ "f": "../a" }).as_object().unwrap().clone();
        assert!(m.manifeste(&v).is_err());
    }

    #[test]
    fn a_fingerprint_changes_with_any_field() {
        let c = |h: &str, s: &str, j: &str| {
            empreinte(&Code {
                html: h.into(),
                css: s.into(),
                js: j.into(),
                ..Code::default()
            })
        };
        // Valeur de référence : elle est gardée dans les documents.
        assert_eq!(c("", "", ""), "d94d12186c0f2fb7");
        assert_eq!(c("<p>é</p>", "b{}", "1;"), "5c224c4c130fdd38");
        assert_eq!(c("a", "b", "c"), c("a", "b", "c"));
        assert_ne!(c("ab", "", ""), c("a", "b", ""));
        assert_ne!(c("a", "", ""), c("a", "", "x"));
        let rust = Code {
            rust: "r".into(),
            ..Code::default()
        };
        assert_ne!(empreinte(&rust), c("", "", ""));
        let backend = Code {
            backend: "r".into(),
            ..Code::default()
        };
        assert_ne!(empreinte(&backend), c("", "", ""));
        assert_ne!(empreinte(&backend), empreinte(&rust));
    }

    #[test]
    fn the_closest_level_wins() {
        let m = |id: &str| Modele::lire(&minimal(id)).unwrap();
        let liste = vec![
            (Niveau::Livre, m("a")),
            (Niveau::Livre, m("b")),
            (Niveau::Commun, m("a")),
            (Niveau::Commun, m("c")),
            (Niveau::Projet, m("a")),
            (Niveau::Plugin, m("b")),
            (Niveau::Plugin, m("c")),
        ];
        let n = |id: &str| trouver(&liste, id).map(|(n, _)| *n);
        assert_eq!(n("a"), Some(Niveau::Projet));
        assert_eq!(n("b"), Some(Niveau::Plugin));
        assert_eq!(n("c"), Some(Niveau::Commun));
        assert_eq!(n("d"), None);
        assert_eq!(Niveau::Livre.libelle(), "livré");
        assert_eq!(Niveau::Plugin.libelle(), "d'un plugin");
        assert_eq!(Niveau::Commun.libelle(), "commun à tous les projets");
        assert_eq!(Niveau::Projet.libelle(), "du projet");
    }
}
