//! Le canevas tel qu'il était (docs/reperes.md § 5) : relire l'historique
//! Loro, dire ce que chaque moment a touché, remettre un canevas dans un état
//! passé.
//!
//! La relecture se fait dans une copie du document ([`Relecture`]) : celui du
//! projet ne change jamais de version.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use binome_langue::{dire, texte, tr};
use loro::event::Diff;
use loro::{
    Container, Index, LoroDoc, LoroMap, LoroText, LoroValue, Subscription, ValueOrContainer,
    VersionVector,
};

use crate::ops::{self, child_map, string_of};
use crate::schema;
use crate::{CoreError, Result, cadres};

/// Dit quand Loro n'a plus l'historique d'avant un moment.
pub const PERDU: &str = texte!(
    "L'historique du projet ne remonte plus jusqu'à ce moment : Binome ne peut pas montrer le canevas d'alors."
);
/// Dit quand il n'y a rien à reprendre.
pub const DEJA: &str = texte!("Le canevas est déjà comme à ce moment.");

/// Ce qu'une reprise ne rend pas : les accords donnés à une carte. Celle qui
/// est là garde les siens ; celle qui revient les redemande.
const ACCORDS: [&str; 5] = [
    "reseauAccorde",
    "reseauRefuse",
    "backendAccorde",
    "backendRefuse",
    "fichiersConfies",
];

/// Un élément tel qu'il était : sa place et son texte, ni son code ni son état.
#[derive(Debug, Clone, PartialEq)]
pub struct Passe {
    pub id: String,
    pub genre: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub z: f64,
    pub texte: String,
    /// Le canevas qu'ouvre un portail.
    pub cible: Option<String>,
    /// L'id du modèle d'une carte.
    pub modele: Option<String>,
    /// Dans un cadre plié : il était là, sans se voir.
    pub cachee: bool,
}

/// Une copie du document, qu'on promène dans son historique.
pub struct Relecture {
    doc: LoroDoc,
    vus: Arc<Mutex<BTreeSet<String>>>,
    _abonnement: Subscription,
}

impl Relecture {
    /// `instantane` : le document entier, historique compris. La relecture part
    /// du début : revenir en arrière depuis la fin coûte des secondes à Loro
    /// quand le document a une longue histoire.
    pub fn new(instantane: &[u8]) -> Result<Self> {
        let mut doc = LoroDoc::new();
        doc.detach();
        if doc.import(instantane).is_err() {
            // Un historique allégé n'a plus de début : il ne se lit que d'un coup.
            doc = LoroDoc::new();
            doc.import(instantane)?;
        }
        let vus = Arc::new(Mutex::new(BTreeSet::new()));
        let noter = vus.clone();
        let abonnement = doc.subscribe_root(Arc::new(move |e| {
            let mut vus = noter.lock().unwrap();
            for d in &e.events {
                let cle = |i: usize| match d.path.get(i) {
                    Some((_, Index::Key(k))) => Some(k.to_string()),
                    _ => None,
                };
                if cle(0).as_deref() != Some(schema::ELEMENTS) {
                    continue;
                }
                match (cle(1), &d.diff) {
                    // Un champ, un texte ou l'état d'un élément.
                    (Some(id), _) => {
                        vus.insert(id);
                    }
                    // Des éléments posés ou retirés.
                    (None, Diff::Map(m)) => vus.extend(m.updated.keys().map(|k| k.to_string())),
                    _ => {}
                }
            }
        }));
        Ok(Self {
            doc,
            vus,
            _abonnement: abonnement,
        })
    }

    /// Va à cette version ; rend les éléments que le chemin a touchés, y
    /// compris celui qui n'existe à aucun des deux bouts.
    pub fn aller(&self, version: &VersionVector) -> Result<BTreeSet<String>> {
        // Une écriture que l'arrêt du moteur a perdue n'est pas dans le document.
        let tout = self.doc.oplog_vv();
        let version: VersionVector = version
            .iter()
            .map(|(&pair, &fin)| (pair, fin.min(tout.get(&pair).copied().unwrap_or(0))))
            .collect();
        // Pile à la coupe, Loro rendrait l'état d'une écriture plus loin.
        let debut = self.doc.shallow_since_vv();
        if (self.doc.is_shallow() && version == debut.to_vv())
            || debut
                .iter()
                .any(|(pair, &fin)| version.get(pair).copied().unwrap_or(0) < fin)
        {
            return Err(CoreError::Refus(dire(PERDU).into()));
        }
        self.doc.checkout(&self.doc.vv_to_frontiers(&version))?;
        Ok(std::mem::take(&mut *self.vus.lock().unwrap()))
    }

    /// Le document à la version où il en est.
    pub fn doc(&self) -> &LoroDoc {
        &self.doc
    }
}

/// Le canevas de chaque élément.
pub fn places(doc: &LoroDoc) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for_each_element(doc, |id, e| {
        out.insert(id.to_string(), string_of(e, "canvas").unwrap_or_default());
    });
    out
}

/// Le canevas où est cet élément.
pub fn place(doc: &LoroDoc, id: &str) -> Option<String> {
    string_of(&ops::element(doc, id).ok()?, "canvas")
}

/// Les éléments d'un canevas, du fond au devant : les cadres d'abord.
pub fn elements(doc: &LoroDoc, canevas: &str) -> Vec<Passe> {
    let mut out: Vec<Passe> = ops::elements_of(doc, canevas)
        .iter()
        .filter_map(|id| lire(doc, id))
        .collect();
    let devant = |e: &Passe| e.genre != schema::kind::CADRE;
    out.sort_by(|a, b| {
        (devant(a).cmp(&devant(b)))
            .then_with(|| a.z.total_cmp(&b.z))
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

/// Un élément tel qu'il est dans `doc`.
pub fn lire(doc: &LoroDoc, id: &str) -> Option<Passe> {
    let i = ops::element_info(doc, id).ok()?;
    let e = ops::element(doc, id).ok()?;
    let cadre = i.cadre.and_then(|c| ops::element(doc, &c).ok());
    let plie = i.kind == schema::kind::CADRE && i.plie;
    Some(Passe {
        id: i.id,
        genre: i.kind,
        x: i.x,
        y: i.y,
        w: i.w,
        h: if plie { cadres::TETE } else { i.h },
        z: ops::number_of(&e, "z"),
        texte: i.text,
        cible: i.target,
        modele: match e.get("modele") {
            Some(ValueOrContainer::Value(LoroValue::Map(m))) => match m.get("id") {
                Some(LoroValue::String(s)) => Some(s.to_string()),
                _ => None,
            },
            _ => None,
        },
        cachee: cadre.is_some_and(|c| cadres::est_plie(&c)),
    })
}

/// Remet `canevas` comme il est dans `passe` : les éléments partis reviennent
/// (un sous-canevas avec son contenu), ceux arrivés depuis s'en vont, les
/// autres reprennent leur place, leur texte, leur code et leur état. Rend les
/// ids de ceux qui y sont. Rien à changer : un refus, et rien d'écrit.
pub fn reprendre(doc: &LoroDoc, passe: &LoroDoc, canevas: &str) -> Result<Vec<String>> {
    ops::canvas_name(doc, canevas)?;
    if ops::canvas_name(passe, canevas).is_err() {
        return Err(CoreError::Refus(
            tr!("Ce canevas n'existait pas encore à ce moment.").into(),
        ));
    }
    let mut ids: BTreeSet<String> = ops::elements_of(passe, canevas).into_iter().collect();
    ids.extend(ops::elements_of(doc, canevas));
    let mut change = false;
    for id in &ids {
        let touche = match ops::element(passe, id) {
            Err(_) => retirer(doc, id)?,
            Ok(alors) => {
                let ou = string_of(&alors, "canvas").unwrap_or_default();
                // Venu d'un canevas effacé depuis : il n'a nulle part où retourner.
                ops::canvas_name(doc, &ou).is_ok() && remettre(doc, passe, id, &alors)?
            }
        };
        if touche {
            change = true;
        }
    }
    if !change {
        return Err(CoreError::Refus(dire(DEJA).into()));
    }
    Ok(ops::elements_of(passe, canevas))
}

/// Remet un élément comme dans `passe` ; dit si quelque chose a changé.
fn remettre(doc: &LoroDoc, passe: &LoroDoc, id: &str, alors: &LoroMap) -> Result<bool> {
    let la = match ops::element(doc, id) {
        Ok(e) => e,
        Err(_) => doc
            .get_map(schema::ELEMENTS)
            .insert_container(id, LoroMap::new())?,
    };
    // Un élément revenu a au moins son genre à reprendre.
    let mut change = recopier(&la, alors, &ACCORDS)?;
    if let Some(cible) = string_of(alors, "target")
        && ops::canvas_name(doc, &cible).is_err()
        && let Ok(sous) = child_map(&passe.get_map(schema::CANVASES), &cible)
    {
        change = true;
        let neuf = doc
            .get_map(schema::CANVASES)
            .insert_container(&cible, LoroMap::new())?;
        recopier(&neuf, &sous, &[])?;
        for dedans in ops::elements_of(passe, &cible) {
            // Rangé ailleurs depuis : il y reste.
            if ops::element(doc, &dedans).is_err() {
                remettre(doc, passe, &dedans, &ops::element(passe, &dedans)?)?;
            }
        }
    }
    Ok(change)
}

/// Rend `la` égale à `alors`, sans toucher à ce qui l'est déjà, ni aux clés
/// `gardees` ; dit si quelque chose a changé.
fn recopier(la: &LoroMap, alors: &LoroMap, gardees: &[&str]) -> Result<bool> {
    let mut change = false;
    let garde = |k: &str| gardees.contains(&k);
    let cles = |m: &LoroMap| -> Vec<String> {
        m.keys()
            .map(|k| k.to_string())
            .filter(|k| !garde(k))
            .collect()
    };
    for k in cles(la) {
        if alors.get(&k).is_none() {
            la.delete(&k)?;
            change = true;
        }
    }
    for k in cles(alors) {
        let Some(voulu) = alors.get(&k) else { continue };
        let ici = la.get(&k);
        match voulu {
            ValueOrContainer::Container(Container::Text(voulu)) => {
                let voulu = voulu.to_string();
                let texte = match ici {
                    Some(ValueOrContainer::Container(Container::Text(t))) => t,
                    _ => {
                        change = true;
                        la.insert_container(&k, LoroText::new())?
                    }
                };
                if texte.to_string() != voulu {
                    texte.delete(0, texte.len_unicode())?;
                    texte.insert(0, &voulu)?;
                    change = true;
                }
            }
            ValueOrContainer::Container(Container::Map(voulu)) => {
                let dedans = match ici {
                    Some(ValueOrContainer::Container(Container::Map(m))) => m,
                    _ => {
                        change = true;
                        la.insert_container(&k, LoroMap::new())?
                    }
                };
                if recopier(&dedans, &voulu, &[])? {
                    change = true;
                }
            }
            voulu => {
                let voulu = voulu.get_deep_value();
                if ici.map(|v| v.get_deep_value()).as_ref() != Some(&voulu) {
                    la.insert(&k, voulu)?;
                    change = true;
                }
            }
        }
    }
    Ok(change)
}

/// Retire un élément ; un portail emporte son sous-canevas et ce qu'il
/// contient, comme quand l'humain l'efface. Dit s'il était là.
fn retirer(doc: &LoroDoc, id: &str) -> Result<bool> {
    let Ok(e) = ops::element(doc, id) else {
        return Ok(false);
    };
    let cible = string_of(&e, "target");
    ops::delete_element(doc, id)?;
    if let Some(cible) = cible.filter(|c| c != schema::ROOT_CANVAS) {
        doc.get_map(schema::CANVASES).delete(&cible)?;
        for dedans in ops::elements_of(doc, &cible) {
            retirer(doc, &dedans)?;
        }
    }
    Ok(true)
}

fn for_each_element(doc: &LoroDoc, mut f: impl FnMut(&str, &LoroMap)) {
    doc.get_map(schema::ELEMENTS).for_each(|id, v| {
        if let ValueOrContainer::Container(Container::Map(m)) = v {
            f(id, &m);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cartes;
    use crate::schema::{ROOT_CANVAS, kind};
    use loro::{ExportMode, PeerID};
    use serde_json::json;

    fn projet(pair: PeerID) -> LoroDoc {
        let doc = LoroDoc::new();
        doc.set_peer_id(pair).unwrap();
        ops::init_project(&doc, "p").unwrap();
        doc.commit();
        doc
    }

    /// Fait `f`, valide, et rend la version d'après.
    fn puis(doc: &LoroDoc, f: impl FnOnce(&LoroDoc)) -> VersionVector {
        f(doc);
        doc.commit();
        doc.oplog_vv()
    }

    fn relire(doc: &LoroDoc) -> Relecture {
        Relecture::new(&doc.export(ExportMode::Snapshot).unwrap()).unwrap()
    }

    fn note(doc: &LoroDoc, x: f64, texte: &str) -> String {
        ops::create_note(doc, ROOT_CANVAS, x, 0.0, texte).unwrap()
    }

    fn carte(doc: &LoroDoc, cadre: (f64, f64, f64, f64), titre: &str) -> String {
        let (code, manifeste) = (Default::default(), cartes::Manifest::default());
        cartes::creer(doc, ROOT_CANVAS, cadre, titre, &code, &manifeste, None).unwrap()
    }

    fn textes(doc: &LoroDoc, canevas: &str) -> Vec<String> {
        let mut l: Vec<_> = elements(doc, canevas)
            .into_iter()
            .map(|e| e.texte)
            .collect();
        l.sort();
        l
    }

    fn ids(l: &[&str]) -> BTreeSet<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    fn json(doc: &LoroDoc) -> serde_json::Value {
        serde_json::to_value(doc.get_deep_value()).unwrap()
    }

    #[test]
    fn a_folded_frame_hides_what_it_holds_and_frames_stay_behind() {
        let doc = projet(1);
        let a = note(&doc, 0.0, "a");
        let b = note(&doc, 900.0, "b");
        let cadre = cadres::creer(&doc, ROOT_CANVAS, "Cadre", std::slice::from_ref(&a)).unwrap();
        ops::element(&doc, &cadre)
            .unwrap()
            .insert("z", 9.0)
            .unwrap();
        let vu = |doc: &LoroDoc| -> Vec<(String, bool, f64)> {
            elements(doc, ROOT_CANVAS)
                .into_iter()
                .map(|e| (e.texte, e.cachee, e.h))
                .collect()
        };
        let ouvert = vu(&doc);
        assert_eq!((ouvert[0].0.as_str(), ouvert[0].1), ("Cadre", false));
        assert!(ouvert[0].2 > 140.0 && ouvert.iter().all(|e| !e.1));
        cadres::plier(&doc, &cadre, true).unwrap();
        // Une note qui porterait le même champ garde sa hauteur.
        ops::element(&doc, &b)
            .unwrap()
            .insert("plie", true)
            .unwrap();
        let mut plie = vu(&doc);
        plie[1..].sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            plie,
            [
                ("Cadre".to_string(), false, cadres::TETE),
                ("a".to_string(), true, 140.0),
                ("b".to_string(), false, 140.0)
            ]
        );
    }

    #[test]
    fn each_step_says_what_it_touched_and_shows_the_canvas_of_then() {
        let doc = projet(1);
        let (mut a, mut b, mut c) = Default::default();
        let v1 = puis(&doc, |d| {
            a = note(d, 0.0, "a");
            c = carte(d, (0.0, 300.0, 100.0, 100.0), "Carte");
        });
        let v2 = puis(&doc, |d| b = note(d, 300.0, "b"));
        let v3 = puis(&doc, |d| ops::move_element(d, &a, 5.0, 6.0).unwrap());
        let v4 = puis(&doc, |d| ops::set_element_text(d, &b, "bb").unwrap());
        let v5 = puis(&doc, |d| {
            cartes::ecrire_etat(d, &c, "n", Some(&json!(1))).unwrap()
        });
        let v6 = puis(&doc, |d| ops::delete_element(d, &b).unwrap());
        // Un document n'est pas un élément.
        let v7 = puis(&doc, |d| {
            ops::create_section(d, "S", 0.0).unwrap();
        });
        let r = relire(&doc);
        r.aller(&VersionVector::default()).unwrap();
        assert_eq!(r.aller(&v1).unwrap(), ids(&[&a, &c]));
        assert_eq!(textes(r.doc(), ROOT_CANVAS), ["Carte", "a"]);
        assert_eq!(r.aller(&v2).unwrap(), ids(&[&b]));
        assert_eq!(r.aller(&v3).unwrap(), ids(&[&a]));
        let e = lire(r.doc(), &a).unwrap();
        assert_eq!((e.x, e.y, e.w, e.h), (5.0, 6.0, 220.0, 140.0));
        assert_eq!(r.aller(&v4).unwrap(), ids(&[&b]));
        assert_eq!(textes(r.doc(), ROOT_CANVAS), ["Carte", "a", "bb"]);
        assert_eq!(r.aller(&v5).unwrap(), ids(&[&c]));
        assert_eq!(r.aller(&v6).unwrap(), ids(&[&b]));
        assert_eq!(r.aller(&v7).unwrap(), ids(&[]));
        // En arrière aussi, et le document du projet n'a pas bougé.
        assert_eq!(r.aller(&v2).unwrap(), ids(&[&a, &b, &c]));
        assert_eq!(textes(r.doc(), ROOT_CANVAS), ["Carte", "a", "b"]);
        assert_eq!(textes(&doc, ROOT_CANVAS), ["Carte", "a"]);
    }

    #[test]
    fn a_past_element_has_its_place_and_its_text_from_back_to_front() {
        let doc = projet(1);
        let (sous, portail) = ops::create_subcanvas(&doc, ROOT_CANVAS, "S", 1.0, 2.0).unwrap();
        let a = note(&doc, 0.0, "a");
        let c = carte(&doc, (0.0, 0.0, 10.0, 20.0), "C");
        for (id, z) in [(&portail, 3.0), (&a, -1.0), (&c, 1.0)] {
            ops::element(&doc, id).unwrap().insert("z", z).unwrap();
        }
        let modele = json!({ "id": "kanban", "version": 1 });
        let modele: LoroValue = serde_json::from_value(modele).unwrap();
        ops::element(&doc, &c)
            .unwrap()
            .insert("modele", modele)
            .unwrap();
        let l = elements(&doc, ROOT_CANVAS);
        assert_eq!(
            l.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            [a.as_str(), c.as_str(), portail.as_str()]
        );
        assert_eq!(
            l[1],
            Passe {
                id: c.clone(),
                genre: kind::CARTE.into(),
                x: 0.0,
                y: 0.0,
                w: 10.0,
                h: 20.0,
                z: 1.0,
                texte: "C".into(),
                cible: None,
                modele: Some("kanban".into()),
                cachee: false,
            }
        );
        assert_eq!(l[2].cible.as_deref(), Some(sous.as_str()));
        assert_eq!(l[0].modele, None);
        assert_eq!(lire(&doc, "absent"), None);
        assert_eq!(place(&doc, &a).as_deref(), Some(ROOT_CANVAS));
        assert_eq!(place(&doc, "absent"), None);
        assert_eq!(
            places(&doc),
            [&a, &c, &portail]
                .map(|i| (i.clone(), ROOT_CANVAS.to_string()))
                .into()
        );
    }

    #[test]
    fn a_version_the_document_lost_is_read_as_far_as_it_goes() {
        let doc = projet(1);
        let v = puis(&doc, |d| {
            note(d, 0.0, "a");
        });
        let r = relire(&doc);
        let mut plus_loin = v.clone();
        plus_loin.insert(1, 9_999);
        plus_loin.insert(77, 4);
        r.aller(&plus_loin).unwrap();
        assert_eq!(textes(r.doc(), ROOT_CANVAS), ["a"]);
    }

    #[test]
    fn a_trimmed_history_is_said_clearly() {
        let doc = projet(1);
        let v1 = puis(&doc, |d| {
            note(d, 0.0, "a");
        });
        let garde = puis(&doc, |d| {
            note(d, 0.0, "b");
        });
        let f = doc.oplog_frontiers();
        let v3 = puis(&doc, |d| {
            note(d, 0.0, "c");
        });
        let court = doc.export(ExportMode::shallow_snapshot(&f)).unwrap();
        let r = Relecture::new(&court).unwrap();
        r.aller(&v3).unwrap();
        r.aller(&garde).unwrap();
        assert_eq!(textes(r.doc(), ROOT_CANVAS), ["a", "b"]);
        assert_eq!(r.aller(&v1).unwrap_err().to_string(), PERDU);
    }

    #[test]
    fn a_trimmed_history_starts_right_after_what_it_lost() {
        let doc = projet(1);
        let mut a = String::new();
        // Un autre pair n'a écrit qu'avant la coupe.
        let autre = LoroDoc::new();
        autre.set_peer_id(2).unwrap();
        autre
            .import(&doc.export(ExportMode::Snapshot).unwrap())
            .unwrap();
        puis(&autre, |d| a = note(d, 0.0, "a"));
        doc.import(&autre.export(ExportMode::all_updates()).unwrap())
            .unwrap();
        let bouger = |x: f64| {
            puis(&doc, |d| {
                ops::element(d, &a).unwrap().insert("x", x).unwrap();
            })
        };
        let (avant, coupe) = (bouger(1.0), bouger(2.0));
        let f = doc.oplog_frontiers();
        let fin = bouger(3.0);
        let court = doc.export(ExportMode::shallow_snapshot(&f)).unwrap();
        let r = Relecture::new(&court).unwrap();
        for (version, x) in [(&fin, 3.0), (&coupe, 2.0)] {
            r.aller(version).unwrap();
            assert_eq!(lire(r.doc(), &a).unwrap().x, x);
        }
        // Une seule écriture avant la coupe : déjà perdu, pas l'état d'après.
        assert_eq!(r.aller(&avant).unwrap_err().to_string(), PERDU);
    }

    #[test]
    fn a_canvas_goes_back_to_what_it_was() {
        let doc = projet(1);
        let a = note(&doc, 0.0, "a");
        let b = note(&doc, 300.0, "b");
        let c = carte(&doc, (0.0, 300.0, 100.0, 100.0), "C");
        cartes::ecrire_etat(&doc, &c, "n", Some(&json!({ "x": [1, 2] }))).unwrap();
        cartes::texte(&doc, &c, cartes::Champ::Html)
            .unwrap()
            .insert(0, "<p>un</p>")
            .unwrap();
        let alors = puis(&doc, |_| {});
        let avant = json(&doc);
        puis(&doc, |d| {
            ops::move_element(d, &a, 50.0, 50.0).unwrap();
            ops::set_element_text(d, &a, "changé").unwrap();
            ops::marquer(d, &a, "flux", "x").unwrap();
            ops::delete_element(d, &b).unwrap();
            cartes::ecrire_etat(d, &c, "n", Some(&json!(2))).unwrap();
            cartes::ecrire_etat(d, &c, "m", Some(&json!(3))).unwrap();
            note(d, 900.0, "neuve");
        });
        let r = relire(&doc);
        r.aller(&alors).unwrap();
        let mut rendus = reprendre(&doc, r.doc(), ROOT_CANVAS).unwrap();
        doc.commit();
        rendus.sort();
        let mut voulus = vec![a, b, c];
        voulus.sort();
        assert_eq!(rendus, voulus);
        assert_eq!(json(&doc), avant);
        // Une seconde fois, il n'y a rien à faire, ni rien d'écrit.
        let v = doc.oplog_vv();
        let refus = reprendre(&doc, r.doc(), ROOT_CANVAS).unwrap_err();
        assert_eq!(refus.to_string(), DEJA);
        doc.commit();
        assert_eq!(doc.oplog_vv(), v);
    }

    #[test]
    fn a_subcanvas_comes_back_with_its_content_and_a_new_one_leaves_with_its_own() {
        let doc = projet(1);
        let (sous, portail) = ops::create_subcanvas(&doc, ROOT_CANVAS, "S", 0.0, 0.0).unwrap();
        ops::create_note(&doc, &sous, 0.0, 0.0, "dedans").unwrap();
        let (fond, _) = ops::create_subcanvas(&doc, &sous, "Fond", 0.0, 200.0).unwrap();
        ops::create_note(&doc, &fond, 0.0, 0.0, "tout au fond").unwrap();
        let sortie = ops::create_note(&doc, &sous, 0.0, 0.0, "sortie").unwrap();
        let (reste, _) = ops::create_subcanvas(&doc, ROOT_CANVAS, "Reste", 0.0, 0.0).unwrap();
        ops::create_note(&doc, &reste, 0.0, 0.0, "x").unwrap();
        let alors = puis(&doc, |_| {});
        let (mut neuf, mut plus_bas) = Default::default();
        puis(&doc, |d| {
            // Une note sort du sous-canevas avant qu'il soit effacé.
            ops::marquer(d, &sortie, "canvas", &reste).unwrap();
            retirer(d, &portail).unwrap();
            neuf = ops::create_subcanvas(d, ROOT_CANVAS, "Neuf", 0.0, 0.0)
                .unwrap()
                .0;
            plus_bas = ops::create_subcanvas(d, &neuf, "Plus bas", 0.0, 0.0)
                .unwrap()
                .0;
            ops::create_note(d, &plus_bas, 0.0, 0.0, "y").unwrap();
            ops::create_note(d, &reste, 0.0, 0.0, "z").unwrap();
        });
        assert!(ops::canvas_name(&doc, &sous).is_err());
        assert!(ops::canvas_name(&doc, &fond).is_err());
        let r = relire(&doc);
        r.aller(&alors).unwrap();
        reprendre(&doc, r.doc(), ROOT_CANVAS).unwrap();
        doc.commit();
        assert_eq!(textes(&doc, ROOT_CANVAS), ["Reste", "S"]);
        assert_eq!(textes(&doc, &sous), ["Fond", "dedans"]);
        assert_eq!(textes(&doc, &fond), ["tout au fond"]);
        assert_eq!(ops::canvas_name(&doc, &sous).unwrap(), "S");
        assert_eq!(
            ops::canvas_parent(&doc, &fond).unwrap().as_deref(),
            Some(sous.as_str())
        );
        // Le contenu d'un sous-canevas resté là n'est pas celui du canevas repris.
        assert_eq!(textes(&doc, &reste), ["sortie", "x", "z"]);
        assert!(ops::canvas_name(&doc, &neuf).is_err());
        assert!(ops::canvas_name(&doc, &plus_bas).is_err());
        assert_eq!(places(&doc).len(), 8);
    }

    #[test]
    fn an_element_moved_between_canvases_goes_back_where_it_was() {
        let doc = projet(1);
        let (b, _) = ops::create_subcanvas(&doc, ROOT_CANVAS, "B", 0.0, 0.0).unwrap();
        let (perdu, portail) = ops::create_subcanvas(&doc, ROOT_CANVAS, "P", 0.0, 0.0).unwrap();
        let parti = ops::create_note(&doc, &b, 0.0, 0.0, "parti").unwrap();
        let venu = note(&doc, 0.0, "venu");
        let orphelin = ops::create_note(&doc, &perdu, 0.0, 0.0, "orphelin").unwrap();
        let alors = puis(&doc, |_| {});
        puis(&doc, |d| {
            ops::marquer(d, &parti, "canvas", ROOT_CANVAS).unwrap();
            ops::marquer(d, &venu, "canvas", &b).unwrap();
            ops::marquer(d, &orphelin, "canvas", &b).unwrap();
            retirer(d, &portail).unwrap();
        });
        let r = relire(&doc);
        r.aller(&alors).unwrap();
        reprendre(&doc, r.doc(), &b).unwrap();
        doc.commit();
        // Le canevas de l'orphelin n'existe plus : il reste, plutôt que de se perdre.
        assert_eq!(textes(&doc, &b), ["orphelin", "parti"]);
        assert_eq!(textes(&doc, ROOT_CANVAS), ["B", "venu"]);
    }

    #[test]
    fn a_permission_given_or_taken_since_is_never_brought_back() {
        let doc = projet(1);
        let creer = |d: &LoroDoc| {
            let c = carte(d, (0.0, 0.0, 9.0, 9.0), "C");
            ops::marquer(d, &c, "reseauAccorde", "https://a").unwrap();
            ops::marquer(d, &c, "fichiersConfies", "a.csv").unwrap();
            c
        };
        let (reste, effacee) = (creer(&doc), creer(&doc));
        let alors = puis(&doc, |_| {});
        puis(&doc, |d| {
            let e = ops::element(d, &reste).unwrap();
            e.delete("reseauAccorde").unwrap();
            e.insert("reseauRefuse", "https://a").unwrap();
            e.insert("x", 7.0).unwrap();
            ops::delete_element(d, &effacee).unwrap();
        });
        let r = relire(&doc);
        r.aller(&alors).unwrap();
        reprendre(&doc, r.doc(), ROOT_CANVAS).unwrap();
        assert_eq!(ops::marque(&doc, &reste, "reseauAccorde"), None);
        assert_eq!(
            ops::marque(&doc, &reste, "reseauRefuse").as_deref(),
            Some("https://a")
        );
        assert_eq!(lire(&doc, &reste).unwrap().x, 0.0);
        assert_eq!(lire(&doc, &effacee).unwrap().texte, "C");
        assert_eq!(ops::marque(&doc, &effacee, "reseauAccorde"), None);
        assert_eq!(ops::marque(&doc, &effacee, "fichiersConfies"), None);
    }

    #[test]
    fn a_canvas_that_was_not_there_is_not_taken_back() {
        let doc = projet(1);
        let alors = puis(&doc, |_| {});
        let mut sous = String::new();
        puis(&doc, |d| {
            sous = ops::create_subcanvas(d, ROOT_CANVAS, "S", 0.0, 0.0)
                .unwrap()
                .0;
            ops::create_note(d, &sous, 0.0, 0.0, "x").unwrap();
        });
        let r = relire(&doc);
        r.aller(&alors).unwrap();
        assert_eq!(
            reprendre(&doc, r.doc(), &sous).unwrap_err().to_string(),
            "Ce canevas n'existait pas encore à ce moment."
        );
        assert!(matches!(
            reprendre(&doc, r.doc(), "absent"),
            Err(CoreError::NotFound(_))
        ));
        assert_eq!(textes(&doc, &sous), ["x"]);
    }
}
