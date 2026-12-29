//! Les cadres du canevas (voir `docs/reperes.md` § 3) : un titre et un fond qui
//! groupent des éléments. Un élément appartient à un cadre par son champ
//! `cadre`, jamais un cadre dans un cadre. Un champ qui ne mène plus à un cadre
//! du même canevas ne compte pas : effacer un cadre pendant qu'un autre humain y
//! dépose une carte ne la perd donc jamais.
//!
//! `web/src/cadres.ts` suit les mêmes règles.

use std::collections::BTreeSet;

use binome_langue::tr;
use loro::{LoroDoc, LoroMap, LoroValue, ValueOrContainer};

use crate::ops::{self, ElementInfo, string_of};
use crate::places::{self, Boite};
use crate::schema::{self, kind};
use crate::{CoreError, Result};

/// La hauteur du titre d'un cadre : tout ce qu'il montre une fois plié.
pub const TETE: f64 = 44.0;
/// Ce qui reste entre le bord d'un cadre et ce qu'il contient.
pub const MARGE: f64 = 24.0;
/// La taille d'un cadre vide.
pub const VIDE: (f64, f64) = (480.0, 320.0);

const CADRE: &str = "cadre";
const PLIE: &str = "plie";

/// Le cadre où est cet élément, s'il existe encore sur le même canevas.
pub(crate) fn cadre_de(doc: &LoroDoc, e: &LoroMap) -> Option<String> {
    let id = string_of(e, CADRE)?;
    let cadre = ops::element(doc, &id).ok()?;
    let bon = string_of(e, "kind").as_deref() != Some(kind::CADRE)
        && string_of(&cadre, "kind").as_deref() == Some(kind::CADRE)
        && string_of(&cadre, "canvas") == string_of(e, "canvas");
    bon.then_some(id)
}

pub(crate) fn est_plie(e: &LoroMap) -> bool {
    matches!(
        e.get(PLIE),
        Some(ValueOrContainer::Value(LoroValue::Bool(true)))
    )
}

/// L'élément `id` s'il est un cadre.
fn cadre(doc: &LoroDoc, id: &str) -> Result<ElementInfo> {
    let e = ops::element_info(doc, id)?;
    if e.kind == kind::CADRE {
        Ok(e)
    } else {
        Err(CoreError::NotFound(format!("cadre {id}")))
    }
}

/// Ce que contient un cadre, dans l'ordre de lecture.
pub fn contenu(doc: &LoroDoc, id: &str) -> Vec<ElementInfo> {
    let Ok(cadre) = cadre(doc, id) else {
        return Vec::new();
    };
    let mut l = places::elements_in_reading_order(doc, &cadre.canvas);
    l.retain(|e| e.cadre.as_deref() == Some(id));
    l
}

/// Fait entrer un élément dans un cadre, ou l'en sort (`None`).
pub(crate) fn mettre(doc: &LoroDoc, id: &str, cadre: Option<&str>) -> Result<()> {
    let e = ops::element(doc, id)?;
    if string_of(&e, CADRE).as_deref() == cadre {
        return Ok(());
    }
    match cadre {
        Some(c) => e.insert(CADRE, c)?,
        None => e.delete(CADRE)?,
    }
    Ok(())
}

/// Le cadre où tombe un élément : le sien s'il y est encore, sinon celui de
/// devant parmi ceux, dépliés, qui contiennent son centre.
fn sous(doc: &LoroDoc, e: &ElementInfo) -> Option<String> {
    let centre = (e.x + e.w / 2.0, e.y + e.h / 2.0);
    let contient = |c: &ElementInfo| {
        centre.0 >= c.x && centre.0 < c.x + c.w && centre.1 >= c.y && centre.1 < c.y + c.h
    };
    if let Some(sien) = &e.cadre
        && ops::element_info(doc, sien).is_ok_and(|c| contient(&c))
    {
        return Some(sien.clone());
    }
    let elements = doc.get_map(schema::ELEMENTS);
    let mut dessous: Vec<(f64, String)> = Vec::new();
    elements.for_each(|id, v| {
        if let ValueOrContainer::Container(c) = v
            && let Ok(m) = c.into_map()
            && string_of(&m, "kind").as_deref() == Some(kind::CADRE)
            && string_of(&m, "canvas").as_deref() == Some(e.canvas.as_str())
            && !est_plie(&m)
            && ops::element_info(doc, id).is_ok_and(|c| contient(&c))
        {
            dessous.push((ops::number_of(&m, "z"), id.to_string()));
        }
    });
    dessous.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    dessous.pop().map(|(_, id)| id)
}

/// Un élément qu'on vient de poser ou de déplacer entre dans le cadre où il
/// tombe, et sort de celui qu'il quitte.
pub fn rejoindre(doc: &LoroDoc, id: &str) -> Result<()> {
    let e = ops::element_info(doc, id)?;
    if e.kind == kind::CADRE {
        return Ok(());
    }
    mettre(doc, id, sous(doc, &e).as_deref())
}

/// Déplace un élément ; un cadre emporte son contenu, un autre élément change
/// de cadre s'il tombe ailleurs.
pub fn deplacer(doc: &LoroDoc, id: &str, x: f64, y: f64) -> Result<()> {
    let e = ops::element_info(doc, id)?;
    for dedans in contenu(doc, id) {
        ops::move_element(doc, &dedans.id, dedans.x + x - e.x, dedans.y + y - e.y)?;
    }
    ops::move_element(doc, id, x, y)?;
    rejoindre(doc, id)
}

pub fn plier(doc: &LoroDoc, id: &str, plie: bool) -> Result<()> {
    cadre(doc, id)?;
    let e = ops::element(doc, id)?;
    if plie {
        e.insert(PLIE, true)?;
    } else if est_plie(&e) {
        e.delete(PLIE)?;
    }
    Ok(())
}

/// La plus petite boîte autour de plusieurs.
fn autour(boites: impl IntoIterator<Item = Boite>) -> Option<Boite> {
    boites.into_iter().reduce(|a, b| {
        let (x, y) = (a.0.min(b.0), a.1.min(b.1));
        let droite = (a.0 + a.2).max(b.0 + b.2);
        let bas = (a.1 + a.3).max(b.1 + b.3);
        (x, y, droite - x, bas - y)
    })
}

/// La boîte d'un cadre serré autour de ce contenu.
fn serre(elements: &[ElementInfo]) -> Option<Boite> {
    let (x, y, w, h) = autour(elements.iter().map(ElementInfo::boite))?;
    Some((
        x - MARGE,
        y - TETE - MARGE,
        w + 2.0 * MARGE,
        h + TETE + 2.0 * MARGE,
    ))
}

fn poser_boite(doc: &LoroDoc, id: &str, (x, y, w, h): Boite) -> Result<()> {
    ops::move_element(doc, id, x, y)?;
    ops::resize_element(doc, id, w, h)
}

/// Serre un cadre autour de son contenu ; vide, il ne change pas.
pub fn ajuster(doc: &LoroDoc, id: &str) -> Result<()> {
    match serre(&contenu(doc, id)) {
        Some(b) => poser_boite(doc, id, b),
        None => Ok(()),
    }
}

/// Agrandit un cadre jusqu'à tenir tout son contenu, sans jamais le rétrécir.
fn contenir(doc: &LoroDoc, id: &str) -> Result<()> {
    let la = cadre(doc, id)?.boite();
    match autour([la].into_iter().chain(serre(&contenu(doc, id)))) {
        Some(b) if b != la => poser_boite(doc, id, b),
        _ => Ok(()),
    }
}

/// Ces éléments, s'ils peuvent tous entrer dans un cadre de ce canevas. Se
/// vérifie avant d'écrire quoi que ce soit.
fn admis(doc: &LoroDoc, canevas: &str, ids: &[String]) -> Result<Vec<ElementInfo>> {
    let mut l = Vec::new();
    for id in ids {
        let e = ops::element_info(doc, id)?;
        if e.kind == kind::CADRE {
            return Err(CoreError::Refus(tr!(
                "Un cadre n'entre pas dans un autre cadre ({id})."
            )));
        }
        if e.canvas != canevas {
            return Err(CoreError::Refus(tr!(
                "L'élément {id} n'est pas sur le canevas du cadre."
            )));
        }
        l.push(e);
    }
    Ok(l)
}

/// Crée un cadre autour de ces éléments d'un même canevas, qui y entrent ;
/// sans élément, un cadre vide à la première place libre. Rend son id.
pub fn creer(doc: &LoroDoc, canevas: &str, titre: &str, elements: &[String]) -> Result<String> {
    let dedans = admis(doc, canevas, elements)?;
    let (x, y, w, h) = serre(&dedans).unwrap_or_else(|| {
        let (x, y) = places::place(doc, canevas, None, None, VIDE);
        (x, y, VIDE.0, VIDE.1)
    });
    let id = ops::create_element(doc, canevas, kind::CADRE, x, y, w, h, titre)?;
    for e in elements {
        mettre(doc, e, Some(&id))?;
    }
    Ok(id)
}

/// Fait entrer ces éléments dans un cadre. Ceux qui sont ailleurs viennent en
/// rangées sous ce qu'il contient, et il s'agrandit pour les tenir.
pub fn ajouter(doc: &LoroDoc, id: &str, elements: &[String]) -> Result<()> {
    let c = cadre(doc, id)?;
    let deja = contenu(doc, id);
    let mut ailleurs = Vec::new();
    for e in admis(doc, &c.canvas, elements)? {
        mettre(doc, &e.id, Some(id))?;
        if !contient_en_entier(c.boite(), e.boite()) {
            ailleurs.push(e);
        }
    }
    let ailleurs = places::lecture(ailleurs);
    let haut = c.y + TETE + MARGE;
    let y = deja
        .iter()
        .map(|e| e.y + e.h + places::ECART)
        .fold(haut, f64::max);
    ecrire_rangees(
        doc,
        &ailleurs,
        (c.x + MARGE, y),
        c.w - 2.0 * MARGE,
        // Un élément entré sans bouger garde sa place.
        &contenu(doc, id)
            .iter()
            .filter(|e| !ailleurs.iter().any(|a| a.id == e.id))
            .map(ElementInfo::boite)
            .collect::<Vec<_>>(),
    )?;
    contenir(doc, id)
}

fn contient_en_entier(a: Boite, b: Boite) -> bool {
    b.0 >= a.0 && b.1 >= a.1 && b.0 + b.2 <= a.0 + a.2 && b.1 + b.3 <= a.1 + a.3
}

/// Rend des éléments au canevas, sans les bouger.
pub fn retirer(doc: &LoroDoc, elements: &[String]) -> Result<()> {
    elements.iter().try_for_each(|id| mettre(doc, id, None))
}

/// Ce qu'on range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quoi<'a> {
    /// Tout un canevas : ses cadres d'un bloc, leur contenu avec eux.
    Canevas(&'a str),
    /// Le contenu d'un cadre, qui se serre autour.
    Cadre(&'a str),
    /// Ces éléments, chacun parmi ceux de son cadre.
    Elements(&'a [String]),
}

/// Range en rangées, dans l'ordre de lecture, sans changer de taille ni couvrir
/// ce qui reste en place. Rend les ids de ce qui a bougé.
pub fn ranger(doc: &LoroDoc, quoi: Quoi) -> Result<Vec<String>> {
    match quoi {
        Quoi::Canevas(canevas) => {
            let mut libres = places::elements_in_reading_order(doc, canevas);
            libres.retain(|e| e.cadre.is_none());
            ranger_groupe(doc, libres, &[], places::RANGEE)
        }
        Quoi::Cadre(id) => {
            let c = cadre(doc, id)?;
            let coin = (c.x + MARGE, c.y + TETE + MARGE);
            let dedans = places::lecture(contenu(doc, id));
            let bouges = ecrire_rangees(doc, &dedans, coin, c.w - 2.0 * MARGE, &[])?;
            ajuster(doc, id)?;
            Ok(bouges)
        }
        Quoi::Elements(ids) => {
            // Un groupe par canevas et par cadre : rien n'en sort.
            let ensemble =
                |a: &ElementInfo, b: &ElementInfo| a.canvas == b.canvas && a.cadre == b.cadre;
            let mut vus = BTreeSet::new();
            let mut groupes: Vec<Vec<ElementInfo>> = Vec::new();
            for id in ids {
                let e = ops::element_info(doc, id)?;
                let avec_son_cadre = e.cadre.as_ref().is_some_and(|c| ids.contains(c));
                if avec_son_cadre || !vus.insert(id) {
                    continue;
                }
                match groupes.iter_mut().find(|g| ensemble(&g[0], &e)) {
                    Some(g) => g.push(e),
                    None => groupes.push(vec![e]),
                }
            }
            let mut bouges = Vec::new();
            for groupe in groupes {
                let (canevas, cadre) = (groupe[0].canvas.clone(), groupe[0].cadre.clone());
                let autres: Vec<Boite> = places::elements_in_reading_order(doc, &canevas)
                    .iter()
                    .filter(|e| ensemble(&groupe[0], e) && !groupe.iter().any(|g| g.id == e.id))
                    .map(ElementInfo::boite)
                    .collect();
                let largeur = match &cadre {
                    Some(id) => {
                        let c = self::cadre(doc, id)?;
                        let gauche = groupe.iter().map(|e| e.x).fold(f64::INFINITY, f64::min);
                        c.x + c.w - MARGE - gauche
                    }
                    None => places::RANGEE,
                };
                bouges.extend(ranger_groupe(doc, groupe, &autres, largeur)?);
                if let Some(id) = &cadre {
                    contenir(doc, id)?;
                }
            }
            Ok(bouges)
        }
    }
}

/// Range un groupe à partir de son coin.
fn ranger_groupe(
    doc: &LoroDoc,
    groupe: Vec<ElementInfo>,
    autres: &[Boite],
    largeur: f64,
) -> Result<Vec<String>> {
    let Some((x, y, ..)) = autour(groupe.iter().map(ElementInfo::boite)) else {
        return Ok(Vec::new());
    };
    ecrire_rangees(doc, &places::lecture(groupe), (x, y), largeur, autres)
}

/// Écrit la place des éléments mis en rangées ; un cadre emporte son contenu.
fn ecrire_rangees(
    doc: &LoroDoc,
    elements: &[ElementInfo],
    coin: (f64, f64),
    largeur: f64,
    autres: &[Boite],
) -> Result<Vec<String>> {
    let tailles: Vec<_> = elements.iter().map(|e| (e.w, e.h)).collect();
    let mut bouges = Vec::new();
    for (e, (x, y)) in elements
        .iter()
        .zip(places::rangees(&tailles, coin, largeur, autres))
    {
        if (e.x, e.y) == (x, y) {
            continue;
        }
        for dedans in contenu(doc, &e.id) {
            ops::move_element(doc, &dedans.id, dedans.x + x - e.x, dedans.y + y - e.y)?;
        }
        ops::move_element(doc, &e.id, x, y)?;
        bouges.push(e.id.clone());
    }
    Ok(bouges)
}

#[cfg(test)]
mod tests;
