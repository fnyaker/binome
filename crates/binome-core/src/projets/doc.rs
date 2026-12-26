//! Les modèles de projet dans le document : poser ce qui manque, et retenir ce
//! que le projet a reçu.
//!
//! ```text
//! modeleDeProjet : Map { id, nom, version, options: [référence],
//!                  autres?: { <id d'un autre modèle>: [référence] } }
//! ```

use std::collections::BTreeMap;

use loro::{LoroDoc, LoroValue};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{ModeleDeProjet, en_plus, meme_nom};
use crate::modeles::{self, CadreDeModele, CarteDeModele, Contenu, Modele, Niveau};
use crate::ops::ElementInfo;
use crate::schema::{MODELE_DE_PROJET, kind};
use crate::{CoreError, Result, ops, places};

/// Ce qu'un projet a reçu.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recu {
    /// Le modèle du projet : celui de sa création, sinon le premier dont il a
    /// reçu une option.
    pub id: String,
    pub nom: String,
    pub version: u32,
    #[serde(default)]
    pub options: Vec<String>,
    /// Les options prises à d'autres modèles, par id de modèle.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub autres: BTreeMap<String, Vec<String>>,
}

impl Recu {
    /// Les options reçues de ce modèle.
    pub fn options_de(&self, modele: &str) -> &[String] {
        if self.id == modele {
            return &self.options;
        }
        self.autres.get(modele).map_or(&[], Vec::as_slice)
    }
}

/// Ce que le projet a reçu ; `None` : créé vierge, ou avant les modèles.
pub fn recu(doc: &LoroDoc) -> Option<Recu> {
    // Lire ne crée pas la table dans un projet qui n'en a pas.
    match doc.get_value() {
        LoroValue::Map(m) if m.contains_key(MODELE_DE_PROJET) => {}
        _ => return None,
    }
    let v = serde_json::to_value(doc.get_map(MODELE_DE_PROJET).get_deep_value()).ok()?;
    serde_json::from_value(v).ok()
}

/// Les options de ce modèle que le projet a déjà.
pub fn posees(doc: &LoroDoc, modele: &str) -> Vec<String> {
    recu(doc).map_or_else(Vec::new, |r| r.options_de(modele).to_vec())
}

/// Retient que le projet a reçu ces options de ce modèle.
pub fn retenir(doc: &LoroDoc, modele: &ModeleDeProjet, options: &[String]) -> Result<()> {
    let mut r = recu(doc).unwrap_or_else(|| Recu {
        id: modele.id.clone(),
        ..Default::default()
    });
    let liste = if r.id == modele.id {
        r.nom = modele.nom.clone();
        r.version = modele.version;
        &mut r.options
    } else {
        r.autres.entry(modele.id.clone()).or_default()
    };
    for o in options {
        if !liste.contains(o) {
            liste.push(o.clone());
        }
    }
    ecrire_recu(doc, &r)
}

/// Range ce que le projet a reçu (création, import d'un projet).
pub fn ecrire_recu(doc: &LoroDoc, r: &Recu) -> Result<()> {
    let table = doc.get_map(MODELE_DE_PROJET);
    if let Some(champs) = json!(r).as_object() {
        for (cle, v) in champs {
            table.insert(cle, LoroValue::from(v.clone()))?;
        }
    }
    Ok(())
}

/// Range dans le projet les cartes faites maison dont ce contenu se sert, et
/// rend les modèles de cartes à employer pour le poser. Un id que le projet
/// (ou Binome) emploie pour autre chose ne s'écrase pas : la carte en prend
/// un autre.
pub fn installer(
    doc: &LoroDoc,
    contenu: &mut Contenu,
    siens: &[Modele],
) -> Result<Vec<(Niveau, Modele)>> {
    let livres = modeles::livres().iter().cloned();
    let mut liste: Vec<_> = livres.map(|m| (Niveau::Livre, m)).collect();
    let du_projet = modeles::du_projet(doc);
    let mut noms: Vec<(&str, String)> = Vec::new();
    for m in siens.iter().filter(|m| emploie(contenu, &m.id)) {
        let mut n = 1;
        let (neuf, deja_la) = loop {
            let id = if n == 1 {
                m.id.clone()
            } else {
                format!("{}-{n}", m.id)
            };
            let candidat = Modele { id, ..m.clone() };
            let la = du_projet.iter().find(|x| x.id == candidat.id);
            let pris = la.is_some_and(|x| *x != candidat)
                || liste.iter().any(|(_, x)| x.id == candidat.id);
            if !pris {
                break (candidat, la.is_some());
            }
            n += 1;
        };
        if !deja_la {
            modeles::enregistrer(doc, &neuf)?;
        }
        noms.push((&m.id, neuf.id.clone()));
        liste.push((Niveau::Projet, neuf));
    }
    renommer(contenu, &noms);
    Ok(liste)
}

/// Ce contenu pose-t-il une carte de ce modèle ?
pub fn emploie(c: &Contenu, id: &str) -> bool {
    c.cartes.iter().any(|x| x.modele == id)
        || c.canevas.iter().any(|s| emploie(&s.contenu, id))
        || c.cadres.iter().any(|x| emploie(&x.contenu, id))
}

/// Fait employer à ce contenu d'autres ids de modèles : `(vieux, neuf)`.
pub fn renommer(c: &mut Contenu, noms: &[(&str, String)]) {
    for carte in &mut c.cartes {
        if let Some((_, neuf)) = noms.iter().find(|(vieux, _)| *vieux == carte.modele) {
            carte.modele = neuf.clone();
        }
    }
    for s in &mut c.canevas {
        renommer(&mut s.contenu, noms);
    }
    for x in &mut c.cadres {
        renommer(&mut x.contenu, noms);
    }
}

/// Pose sur `canevas` ce qui y manque de `contenu`, d'un bloc, à une place
/// libre ; un sous-canevas du même nom reçoit lui-même ce qui lui manque. Une
/// carte est là si une carte du même modèle porte ce titre, même réglée
/// autrement depuis. Ce qui manque à un cadre du même titre vient dans un
/// nouveau : celui qui est là garde sa taille. Rend les ids des éléments posés.
pub fn completer(
    doc: &LoroDoc,
    canevas: &str,
    contenu: &Contenu,
    modeles: &[(Niveau, Modele)],
    createur: Option<&str>,
) -> Result<Vec<String>> {
    let la = places::elements_in_reading_order(doc, canevas);
    // Un cadre du modèle n'a que ce qui est dans ceux du même titre ; hors
    // cadre, ce que l'humain a rangé depuis dans un cadre compte aussi.
    let mut manque = manquants(doc, canevas, &la.iter().collect::<Vec<_>>(), contenu);
    for c in &contenu.cadres {
        let memes: Vec<&str> = la
            .iter()
            .filter(|e| e.kind == kind::CADRE && meme_nom(&e.text, &c.titre))
            .map(|e| e.id.as_str())
            .collect();
        let dedans: Vec<&ElementInfo> = la
            .iter()
            .filter(|e| e.cadre.as_deref().is_some_and(|c| memes.contains(&c)))
            .collect();
        let reste = manquants(doc, canevas, &dedans, &c.contenu);
        manque.deja.extend(reste.deja);
        if memes.is_empty() || reste.contenu != Contenu::default() {
            manque.contenu.cadres.push(CadreDeModele {
                contenu: reste.contenu,
                ..c.clone()
            });
        }
    }
    let plan = modeles::plan(&manque.contenu, modeles).map_err(CoreError::Refus)?;
    let coin = places::place(doc, canevas, None, None, (plan.largeur, plan.hauteur));
    let mut ids = modeles::creer_canevas(doc, canevas, coin, &manque.contenu, modeles, createur)
        .map_err(CoreError::Refus)?;
    for (id, contenu) in manque.deja {
        ids.extend(completer(doc, &id, contenu, modeles, createur)?);
    }
    Ok(ids)
}

/// Ce qui manque d'un contenu, et les sous-canevas déjà là, à compléter.
struct Manque<'a> {
    contenu: Contenu,
    deja: Vec<(String, &'a Contenu)>,
}

/// Ce que ces éléments n'ont pas de `contenu`, ses cadres à part.
fn manquants<'a>(
    doc: &LoroDoc,
    canevas: &str,
    la: &[&ElementInfo],
    contenu: &'a Contenu,
) -> Manque<'a> {
    let mut notes = Vec::new();
    let mut cartes = Vec::new();
    let mut portails = Vec::new();
    for e in la {
        match (e.kind.as_str(), &e.target) {
            (kind::NOTE, _) => notes.push(e.text.clone()),
            (kind::CARTE, _) => {
                if let Some(l) = modeles::lien(doc, &e.id) {
                    cartes.push((l.id, e.text.clone()));
                }
            }
            (_, Some(cible)) => portails.extend(sous_canevas(doc, canevas, cible)),
            _ => {}
        }
    }
    let pareille = |(modele, titre): &(String, String), c: &CarteDeModele| {
        *modele == c.modele && *titre == c.titre
    };
    let mut deja = Vec::new();
    let mut neufs = Vec::new();
    for s in &contenu.canevas {
        match portails.iter().find(|(_, nom)| meme_nom(nom, &s.nom)) {
            Some((id, _)) => deja.push((id.clone(), &s.contenu)),
            None => neufs.push(s.clone()),
        }
    }
    Manque {
        contenu: Contenu {
            notes: en_plus(&notes, &contenu.notes, |a, b| a == b)
                .into_iter()
                .cloned()
                .collect(),
            cartes: en_plus(&cartes, &contenu.cartes, pareille)
                .into_iter()
                .cloned()
                .collect(),
            canevas: neufs,
            cadres: Vec::new(),
        },
        deja,
    }
}

/// L'id et le nom du canevas qu'ouvre un portail, s'il est bien dans `parent`.
pub(super) fn sous_canevas(doc: &LoroDoc, parent: &str, cible: &str) -> Option<(String, String)> {
    let dedans = ops::canvas_parent(doc, cible).ok()?.as_deref() == Some(parent);
    dedans
        .then(|| ops::canvas_name(doc, cible).ok())
        .flatten()
        .map(|nom| (cible.to_string(), nom))
}
