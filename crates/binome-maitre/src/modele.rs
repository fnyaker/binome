//! Un modèle de conteneur : ce que l'humain ou un agent choisit, modifie et
//! réutilise, écrit à la main ou lu d'un `devcontainer.json`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::projet::DOSSIER;
use crate::sous::{Montage, Source, SousConteneur};

/// D'où vient l'image d'un modèle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Origine {
    Image(String),
    /// Une image à fabriquer. Les chemins partent du dossier du projet.
    #[serde(rename_all = "camelCase")]
    Fabrique {
        fichier: String,
        contexte: String,
        #[serde(default)]
        arguments: BTreeMap<String, String>,
        #[serde(default)]
        etape: Option<String>,
    },
    /// Un service d'un fichier Compose, vérifié à part (docs/services.md).
    #[serde(rename_all = "camelCase")]
    Compose {
        fichiers: Vec<String>,
        service: String,
        /// Ceux à lancer avec lui ; vide : tous.
        #[serde(default)]
        services: Vec<String>,
    },
}

/// Quand une commande d'un modèle se lance, dans cet ordre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Moment {
    /// Une fois, à la création du conteneur.
    Creation,
    /// À chaque démarrage.
    Demarrage,
    /// Quand quelqu'un ou un agent s'y met.
    Arrivee,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Etape {
    pub moment: Moment,
    /// Le programme et ses arguments.
    pub programme: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Modele {
    /// L'id d'un modèle livré (l'interface traduit son nom), ou le nom donné.
    pub nom: String,
    pub origine: Origine,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Les ports de l'application, à montrer dans la carte Aperçu.
    #[serde(default)]
    pub ports: Vec<u16>,
    #[serde(default)]
    pub utilisateur: Option<String>,
    /// Où le projet est monté, et le dossier de départ.
    #[serde(default = "dossier_du_projet")]
    pub dossier: String,
    /// Les volumes gardés : nom, chemin dans le conteneur.
    #[serde(default)]
    pub volumes: BTreeMap<String, String>,
    #[serde(default)]
    pub etapes: Vec<Etape>,
}

fn dossier_du_projet() -> String {
    DOSSIER.into()
}

impl Modele {
    pub fn nouveau(nom: &str, origine: Origine) -> Self {
        Modele {
            nom: nom.into(),
            origine,
            env: BTreeMap::new(),
            ports: vec![],
            utilisateur: None,
            dossier: dossier_du_projet(),
            volumes: BTreeMap::new(),
            etapes: vec![],
        }
    }

    /// Le sous-conteneur `nom` de ce modèle, avec `image` : celle d'
    /// [`Origine::Image`], ou celle qui vient d'être fabriquée.
    pub fn sous_conteneur(&self, nom: &str, image: &str) -> SousConteneur {
        let mut montages = vec![Montage {
            source: Source::Projet,
            cible: self.dossier.clone(),
            ecriture: true,
        }];
        montages.extend(self.volumes.iter().map(|(nom, cible)| Montage {
            source: Source::Volume(nom.clone()),
            cible: cible.clone(),
            ecriture: true,
        }));
        SousConteneur {
            montages,
            env: self.env.iter().map(|(n, v)| format!("{n}={v}")).collect(),
            dossier_de_travail: Some(self.dossier.clone()),
            utilisateur: self.utilisateur.clone(),
            ..SousConteneur::nouveau(nom, image)
        }
    }

    /// Les programmes à lancer à ce moment, dans l'ordre.
    pub fn programmes(&self, moment: Moment) -> impl Iterator<Item = &[String]> {
        self.etapes
            .iter()
            .filter(move |e| e.moment == moment)
            .map(|e| e.programme.as_slice())
    }
}

/// Les modèles livrés, sur les images que Microsoft tient à jour pour les
/// `devcontainer.json`. L'interface donne leur nom dans la langue de l'humain.
pub fn livres() -> Vec<Modele> {
    [
        ("base", "base:trixie"),
        ("node", "javascript-node:24"),
        ("python", "python:3.14"),
        ("rust", "rust:1"),
        ("go", "go:1"),
    ]
    .into_iter()
    .map(|(nom, image)| {
        let image = format!("mcr.microsoft.com/devcontainers/{image}");
        Modele::nouveau(nom, Origine::Image(image))
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::essais::{ligne, podman};
    use crate::{mots, sous};

    #[test]
    fn a_model_becomes_a_sub_container() {
        let mut m = Modele::nouveau("node", Origine::Image("node:24".into()));
        m.env.insert("A".into(), "1".into());
        m.volumes.insert("cache".into(), "/cache".into());
        m.utilisateur = Some("node".into());
        m.dossier = "/travail".into();
        let s = m.sous_conteneur("atelier", "node:24");
        let l = ligne(&sous::lancer(&podman(), "p1", &s, true).unwrap());
        assert!(
            l.ends_with(
                "--name atelier -i --rm --network none -v /projet:/travail \
                 -v v-cache:/cache -w /travail -u node -e A=1 node:24"
            ),
            "{l}"
        );
    }

    #[test]
    fn steps_run_at_their_moment() {
        let etape = |moment, mot: &str| Etape {
            moment,
            programme: mots([mot]).to_vec(),
        };
        let mut m = livres().remove(0);
        m.etapes = vec![
            etape(Moment::Creation, "a"),
            etape(Moment::Demarrage, "b"),
            etape(Moment::Creation, "c"),
        ];
        let lus: Vec<_> = m.programmes(Moment::Creation).collect();
        assert_eq!(lus, [mots(["a"]), mots(["c"])]);
        assert_eq!(m.programmes(Moment::Arrivee).count(), 0);
    }

    #[test]
    fn a_model_is_kept_as_json() {
        for m in livres() {
            let texte = serde_json::to_string(&m).unwrap();
            assert_eq!(serde_json::from_str::<Modele>(&texte).unwrap(), m);
        }
        // Ce qui manque prend sa valeur d'origine.
        let m: Modele = serde_json::from_str(
            r#"{"nom":"x","origine":{"fabrique":{"fichier":"Dockerfile","contexte":"."}}}"#,
        )
        .unwrap();
        assert_eq!(m.dossier, "/projet");
        assert!(matches!(m.origine, Origine::Fabrique { etape: None, .. }));
    }

    #[test]
    fn the_shipped_models_have_their_own_names() {
        let noms: Vec<String> = livres().into_iter().map(|m| m.nom).collect();
        assert_eq!(noms, ["base", "node", "python", "rust", "go"]);
    }
}
