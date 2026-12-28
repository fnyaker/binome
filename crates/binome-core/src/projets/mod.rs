//! Les modèles de projet à cocher (voir `docs/modeles-de-projet.md`) : un
//! contenu de départ, et des options qui en ajoutent. Ils ne posent que des
//! cartes venues de modèles ([`crate::modeles`]).

mod capture;
mod doc;
mod livres;

use std::collections::HashSet;

use binome_langue::tr;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub use capture::{Titre, capturer};
pub use doc::{Recu, completer, ecrire_recu, emploie, installer, posees, recu, renommer, retenir};
pub use livres::{livres, livres_en};

use crate::apprentissage::Reglages;
use crate::modeles::{
    self, CadreDeModele, CarteDeModele, Contenu, Modele, Niveau, Plan, SousCanevas, identifiant,
};

/// Un nom fait 60 caractères au plus, une description 500, la consigne d'un
/// agent 4000.
pub const MAX_NOM: usize = 60;
const MAX_DESCRIPTION: usize = 500;
const MAX_CONSIGNE: usize = 4000;
/// Au plus autant d'éléments dans un modèle, toutes options comprises.
const MAX_ELEMENTS: usize = 1000;
/// Au plus autant de canevas l'un dans l'autre.
const MAX_PROFONDEUR: usize = 10;

/// Un modèle de projet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModeleDeProjet {
    pub id: String,
    pub nom: String,
    pub version: u32,
    #[serde(default)]
    pub description: String,
    /// Ce qu'il pose toujours.
    #[serde(default)]
    pub contenu: Contenu,
    #[serde(default)]
    pub options: Vec<OptionDeProjet>,
    /// Les cartes faites maison dont il se sert, et les flux que ses options
    /// ajoutent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modeles: Vec<Modele>,
}

/// Une case à cocher ; une sous-option demande son option.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionDeProjet {
    pub id: String,
    pub nom: String,
    #[serde(default)]
    pub description: String,
    /// Cochée au départ.
    #[serde(default)]
    pub coche: bool,
    #[serde(default)]
    pub contenu: Contenu,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<AgentDeModele>,
    /// Les ids des flux qu'elle ajoute : ceux du modèle, sinon ceux livrés avec
    /// Binome.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flux: Vec<String>,
    /// Les réglages d'apprentissage qu'elle allume, si le projet n'en a pas dit
    /// autre chose.
    #[serde(default, skip_serializing_if = "Reglages::est_vide")]
    pub reglages: Reglages,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<OptionDeProjet>,
}

/// Un agent qu'une option ajoute : son nom et son rôle, jamais un droit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentDeModele {
    pub nom: String,
    #[serde(default)]
    pub consigne: String,
}

/// Ce que donnent les options choisies, réuni.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Composition {
    pub contenu: Contenu,
    pub agents: Vec<AgentDeModele>,
    pub flux: Vec<String>,
    pub reglages: Reglages,
}

fn verifier_nom(quoi: &str, nom: &str) -> Result<(), String> {
    if nom.trim().is_empty() || nom.chars().count() > MAX_NOM {
        return Err(tr!("{quoi} : un nom de 1 à {MAX_NOM} caractères."));
    }
    Ok(())
}

fn verifier_description(texte: &str) -> Result<(), String> {
    if texte.chars().count() > MAX_DESCRIPTION {
        return Err(tr!(
            "Une description fait {MAX_DESCRIPTION} caractères au plus."
        ));
    }
    Ok(())
}

fn verifier_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id != identifiant(id) {
        return Err(tr!(
            "Id invalide : « {id} » (minuscules, chiffres et tirets)."
        ));
    }
    Ok(())
}

/// Vérifie la forme d'un contenu ; rend son nombre d'éléments.
fn mesurer(c: &Contenu, profondeur: usize) -> Result<usize, String> {
    if profondeur > MAX_PROFONDEUR {
        return Err(tr!("Au plus {MAX_PROFONDEUR} canevas l'un dans l'autre."));
    }
    let mut n = c.notes.len() + c.cartes.len() + c.canevas.len();
    for s in &c.canevas {
        if s.nom.trim().is_empty() {
            return Err(tr!("Un sous-canevas a un nom.").into());
        }
        n += mesurer(&s.contenu, profondeur + 1)?;
    }
    for cadre in &c.cadres {
        n += 1 + mesurer(&cadre.contenu, profondeur)?;
    }
    Ok(n)
}

impl OptionDeProjet {
    fn verifier(&self) -> Result<(), String> {
        verifier_id(&self.id)?;
        verifier_nom(tr!("Une option"), &self.nom)?;
        verifier_description(&self.description)?;
        for a in &self.agents {
            verifier_nom(tr!("Un agent"), &a.nom)?;
            if a.consigne.chars().count() > MAX_CONSIGNE {
                return Err(tr!(
                    "La consigne d'un agent fait {MAX_CONSIGNE} caractères au plus."
                ));
            }
        }
        Ok(())
    }
}

impl ModeleDeProjet {
    /// Un modèle lisible et utilisable, ou pourquoi il ne l'est pas : toutes
    /// ses cartes existent et leurs paramètres sont bons.
    pub fn lire(v: &Value) -> Result<ModeleDeProjet, String> {
        let m: ModeleDeProjet = serde_json::from_value(v.clone())
            .map_err(|e| tr!("Modèle de projet illisible : {e}"))?;
        verifier_id(&m.id)?;
        verifier_nom(tr!("Un modèle de projet"), &m.nom)?;
        verifier_description(&m.description)?;
        let mut vues = HashSet::new();
        let mut elements = mesurer(&m.contenu, 0)?;
        for (reference, o, _) in m.chaque() {
            o.verifier()?;
            if reference.contains('/') && !o.options.is_empty() {
                return Err(tr!("« {} » : un seul niveau de sous-options.", o.nom));
            }
            elements += mesurer(&o.contenu, 0)?;
            if !vues.insert(reference.clone()) {
                return Err(tr!("Deux options s'appellent « {reference} »."));
            }
        }
        if elements > MAX_ELEMENTS {
            return Err(tr!(
                "Un modèle de projet pose {MAX_ELEMENTS} éléments au plus."
            ));
        }
        let mut ids = HashSet::new();
        for x in &m.modeles {
            Modele::lire(&json!(x))?;
            if x.canevas.is_some() || !ids.insert(&x.id) {
                return Err(tr!("Modèle de carte invalide : « {} ».", x.id));
            }
        }
        let modeles = m.modeles_de_cartes();
        modeles::plan(&m.contenu, &modeles)?;
        for (_, o, _) in m.chaque() {
            modeles::plan(&o.contenu, &modeles)?;
        }
        Ok(m)
    }

    /// Les modèles de cartes qu'il emploie : ceux livrés et les siens.
    pub fn modeles_de_cartes(&self) -> Vec<(Niveau, Modele)> {
        let livres = modeles::livres().iter().map(|m| (Niveau::Livre, m.clone()));
        let cartes = self.modeles.iter().filter(|m| m.flux.is_none());
        let siens = cartes.map(|m| (Niveau::Projet, m.clone()));
        livres.chain(siens).collect()
    }

    /// Chaque option et sous-option, dans l'ordre : sa référence
    /// (`electronique/rf`), elle-même, et l'option dont elle dépend.
    pub fn chaque(&self) -> Vec<(String, &OptionDeProjet, Option<&OptionDeProjet>)> {
        let mut out = Vec::new();
        for o in &self.options {
            out.push((o.id.clone(), o, None));
            for s in &o.options {
                out.push((format!("{}/{}", o.id, s.id), s, Some(o)));
            }
        }
        out
    }

    /// Les options cochées au départ.
    pub fn precochees(&self) -> Vec<String> {
        self.chaque()
            .into_iter()
            .filter(|(_, o, parent)| o.coche && parent.is_none_or(|p| p.coche))
            .map(|(reference, ..)| reference)
            .collect()
    }

    /// Les options voulues, vérifiées et dans l'ordre du modèle. `deja` : celles
    /// que le projet a, dont une sous-option peut dépendre.
    pub fn choisir(&self, voulues: &[String], deja: &[String]) -> Result<Vec<String>, String> {
        let toutes = self.chaque();
        if let Some(x) = voulues
            .iter()
            .find(|v| !toutes.iter().any(|(r, ..)| r == *v))
        {
            let noms: Vec<&str> = toutes.iter().map(|(r, ..)| r.as_str()).collect();
            return Err(if noms.is_empty() {
                tr!(
                    "Option inconnue : « {x} ». Options de « {} » : aucune.",
                    self.nom
                )
            } else {
                tr!(
                    "Option inconnue : « {x} ». Options de « {} » : {}.",
                    self.nom,
                    noms.join(", ")
                )
            });
        }
        let mut out = Vec::new();
        for (reference, o, parent) in toutes {
            if !voulues.contains(&reference) {
                continue;
            }
            if let Some(p) = parent
                && !voulues.contains(&p.id)
                && !deja.contains(&p.id)
            {
                return Err(tr!(
                    "« {} » demande l'option « {} » ({}).",
                    o.nom,
                    p.nom,
                    p.id
                ));
            }
            out.push(reference);
        }
        Ok(out)
    }

    /// Réunit ces options (déjà vérifiées par [`ModeleDeProjet::choisir`]), à la
    /// suite du contenu du modèle si `depart`.
    pub fn composer(&self, options: &[String], depart: bool) -> Composition {
        let mut c = Composition::default();
        if depart {
            fusionner(&mut c.contenu, &self.contenu);
        }
        for (reference, o, _) in self.chaque() {
            if options.contains(&reference) {
                fusionner(&mut c.contenu, &o.contenu);
                c.agents.extend(o.agents.iter().cloned());
                c.flux.extend(o.flux.iter().cloned());
                c.reglages.completer(&o.reglages);
            }
        }
        c
    }

    /// L'aperçu d'un projet créé avec ces options.
    pub fn apercu(&self, options: &[String]) -> Result<Plan, String> {
        let options = self.choisir(options, &[])?;
        let contenu = self.composer(&options, true).contenu;
        modeles::plan(&contenu, &self.modeles_de_cartes())
    }
}

/// `base`, puis `base-2`, `base-3`… : les noms à essayer, en nombre fini.
fn essais(base: &str, entre: &str) -> impl Iterator<Item = String> {
    let suivants = (2..1000).map(move |n| format!("{base}{entre}{n}"));
    std::iter::once(base.to_string()).chain(suivants)
}

/// Deux noms de canevas (ou de cadres) qui n'en font qu'un.
fn meme_nom(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn meme_carte(a: &CarteDeModele, b: &CarteDeModele) -> bool {
    (&a.modele, &a.titre, &a.parametres) == (&b.modele, &b.titre, &b.parametres)
}

/// Ce que `voulus` a de plus que `la` ; chacun de `la` n'en remplace qu'un.
fn en_plus<'a, T, U>(la: &[U], voulus: &'a [T], pareils: impl Fn(&U, &T) -> bool) -> Vec<&'a T> {
    let mut la: Vec<&U> = la.iter().collect();
    voulus
        .iter()
        .filter(|v| match la.iter().position(|a| pareils(a, v)) {
            Some(i) => {
                la.remove(i);
                false
            }
            None => true,
        })
        .collect()
}

/// Ajoute un contenu à un autre : deux sous-canevas du même nom, ou deux cadres
/// du même titre, n'en font qu'un ; une carte ou une note déjà là n'est pas répétée.
fn fusionner(dans: &mut Contenu, de: &Contenu) {
    let notes = en_plus(&dans.notes, &de.notes, |a, b| a == b);
    let cartes = en_plus(&dans.cartes, &de.cartes, meme_carte);
    let (notes, cartes): (Vec<_>, Vec<_>) = (
        notes.into_iter().cloned().collect(),
        cartes.into_iter().cloned().collect(),
    );
    dans.notes.extend(notes);
    dans.cartes.extend(cartes);
    for s in &de.canevas {
        let i = match dans.canevas.iter().position(|c| meme_nom(&c.nom, &s.nom)) {
            Some(i) => i,
            None => {
                dans.canevas.push(SousCanevas {
                    nom: s.nom.clone(),
                    contenu: Contenu::default(),
                });
                dans.canevas.len() - 1
            }
        };
        fusionner(&mut dans.canevas[i].contenu, &s.contenu);
    }
    for c in &de.cadres {
        let la = dans
            .cadres
            .iter()
            .position(|x| meme_nom(&x.titre, &c.titre));
        let i = la.unwrap_or_else(|| {
            dans.cadres.push(CadreDeModele {
                contenu: Contenu::default(),
                ..c.clone()
            });
            dans.cadres.len() - 1
        });
        fusionner(&mut dans.cadres[i].contenu, &c.contenu);
    }
}

#[cfg(test)]
mod tests;
