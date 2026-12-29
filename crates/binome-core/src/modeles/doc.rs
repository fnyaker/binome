//! Les modèles dans le document : la carte garde le sien (`modele`,
//! `parametres`), et le projet a les siens (`modeles`).

use binome_langue::tr;
use loro::LoroDoc;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::{Contenu, Modele, Niveau, Sorte, empreinte, reprendre, verifier};
use crate::cartes::{self, Carte, Code, Manifest};
use crate::fichiers::Chemin;
use crate::schema::{self, kind};
use crate::{CoreError, Result, cadres, ops};

/// Ce qu'une carte garde de son modèle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lien {
    pub id: String,
    pub version: u32,
    pub niveau: Niveau,
    /// L'empreinte du code au moment de la copie.
    pub empreinte: String,
    /// Le code a changé depuis (écrit par le moteur, lu par l'interface).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub modifiee: bool,
}

impl Lien {
    fn de(niveau: Niveau, m: &Modele) -> Lien {
        Lien {
            id: m.id.clone(),
            version: m.version,
            niveau,
            empreinte: empreinte(&m.code()),
            modifiee: false,
        }
    }
}

fn champ(doc: &LoroDoc, id: &str, cle: &str) -> Result<Value> {
    let e = ops::element(doc, id)?;
    let v = e.get(cle).map(|v| v.get_deep_value());
    Ok(v.and_then(|v| serde_json::to_value(v).ok())
        .unwrap_or_default())
}

/// Le modèle d'une carte, si elle en a un.
pub fn lien(doc: &LoroDoc, id: &str) -> Option<Lien> {
    serde_json::from_value(champ(doc, id, "modele").ok()?).ok()
}

/// Le modèle dont cette carte a encore le code, à l'octet près.
pub fn intacte(doc: &LoroDoc, carte: &Carte) -> Option<Lien> {
    lien(doc, &carte.element.id).filter(|l| l.empreinte == empreinte(&carte.code))
}

/// Cette carte a-t-elle encore le code d'un modèle livré avec Binome ? Alors on
/// sait ce qu'elle fait de ses droits.
pub fn livree(doc: &LoroDoc, carte: &Carte) -> bool {
    intacte(doc, carte).is_some_and(|l| l.niveau == Niveau::Livre)
}

/// L'humain vient d'envoyer ces paramètres : les fichiers qu'il y a mis sont
/// confiés à la carte, avec ce que son modèle range à côté (`{{fichier}}.psd`).
/// Un fichier qu'elle n'a plus en paramètre ne l'est plus.
pub fn confier(
    doc: &LoroDoc,
    id: &str,
    modele: &Modele,
    envoyes: &Map<String, Value>,
) -> Result<()> {
    let avant = cartes::lire(doc, id)?.confies;
    let valeurs = valeurs(doc, id);
    let fichiers = modele
        .parametres
        .iter()
        .filter(|p| p.sorte == Sorte::Fichier);
    let confies: Vec<String> = fichiers
        .filter_map(|p| {
            let c = Chemin::lire(valeurs.get(&p.nom)?.as_str()?).ok()?.texte();
            (envoyes.contains_key(&p.nom) || avant.contains(&c)).then_some((p, c))
        })
        .flat_map(|(p, c)| {
            let a_cote = suffixes(modele, &p.nom).map(|s| format!("{c}{s}"));
            let mut tous: Vec<String> = a_cote.collect();
            tous.insert(0, c);
            tous
        })
        .collect();
    if confies == avant {
        return Ok(());
    }
    let neuf = (!confies.is_empty()).then(|| json!(confies));
    cartes::ecrire_valeur(doc, id, "fichiersConfies", neuf.as_ref())
}

/// Ce que le modèle ajoute au nom du fichier `nom` pour en écrire d'autres à côté :
/// `.psd`, jamais un autre dossier ni un motif.
fn suffixes<'a>(modele: &'a Modele, nom: &str) -> impl Iterator<Item = &'a str> {
    let tete = format!("{{{{{nom}}}}}");
    let ecrits = modele.manifeste["fichiersEcrits"].as_array();
    ecrits.into_iter().flatten().filter_map(move |v| {
        v.as_str()?
            .strip_prefix(&tete)
            .filter(|s| s.starts_with('.') && !s.contains(['/', '*', '?', '{', '}']))
    })
}

/// Les valeurs des paramètres d'une carte.
pub fn valeurs(doc: &LoroDoc, id: &str) -> Map<String, Value> {
    champ(doc, id, "parametres")
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn ecrire(doc: &LoroDoc, id: &str, lien: &Lien, valeurs: &Map<String, Value>) -> Result<()> {
    cartes::ecrire_valeur(doc, id, "modele", Some(&json!(lien)))?;
    cartes::ecrire_valeur(doc, id, "parametres", Some(&json!(valeurs)))
}

/// Une carte d'après un modèle, prête à être posée : ses valeurs complètes.
pub struct Copie<'a> {
    niveau: Niveau,
    modele: &'a Modele,
    pub valeurs: Map<String, Value>,
    pub manifeste: cartes::Manifest,
}

impl Copie<'_> {
    /// La largeur et la hauteur que son modèle donne à la carte.
    pub fn taille(&self) -> (f64, f64) {
        (self.modele.largeur, self.modele.hauteur)
    }
}

/// Vérifie qu'un modèle de carte et ces paramètres vont ensemble.
pub fn composer<'a>(
    (niveau, modele): &'a (Niveau, Modele),
    donnes: &Map<String, Value>,
) -> std::result::Result<Copie<'a>, String> {
    if modele.canevas.is_some() {
        return Err(tr!(
            "« {} » est un modèle de canevas, pas de carte.",
            modele.id
        ));
    }
    let valeurs = verifier(&modele.parametres, &Map::new(), donnes)?;
    let manifeste = modele.manifeste(&valeurs)?;
    Ok(Copie {
        niveau: *niveau,
        modele,
        valeurs,
        manifeste,
    })
}

/// Pose une carte d'après un modèle ; rend son id.
pub fn creer_carte(
    doc: &LoroDoc,
    canevas: &str,
    place: (f64, f64, f64, f64),
    titre: &str,
    copie: &Copie,
    createur: Option<&str>,
) -> Result<String> {
    let id = cartes::creer(
        doc,
        canevas,
        place,
        titre,
        &copie.modele.code(),
        &copie.manifeste,
        createur,
    )?;
    ecrire(
        doc,
        &id,
        &Lien::de(copie.niveau, copie.modele),
        &copie.valeurs,
    )?;
    Ok(id)
}

/// L'écart entre deux éléments posés côte à côte.
const ECART: f64 = 40.0;
/// La taille d'une note et d'un portail (comme `ops`).
const NOTE: (f64, f64) = (220.0, 140.0);

/// Une rangée ne dépasse pas cette largeur : tout se lit d'un coup d'œil.
const RANGEE: f64 = 1800.0;

type Places = Vec<(f64, f64)>;

/// Range des éléments en rangées, à partir de `(x, y)`. Rend leurs places,
/// puis la largeur et la hauteur prises.
fn ranger(tailles: &[(f64, f64)], (x, y): (f64, f64)) -> (Places, (f64, f64)) {
    let (mut dx, mut dy, mut rangee) = (0.0, 0.0, 0.0_f64);
    let mut prise = (0.0_f64, 0.0_f64);
    let places = tailles
        .iter()
        .map(|&(l, h)| {
            if dx > 0.0 && dx + l > RANGEE {
                (dx, dy, rangee) = (0.0, dy + rangee + ECART, 0.0);
            }
            let place = (x + dx, y + dy);
            rangee = rangee.max(h);
            prise = (prise.0.max(dx + l), dy + rangee);
            dx += l + ECART;
            place
        })
        .collect();
    (places, prise)
}

/// Les places de bandes d'éléments de ces tailles, chacune en rangées sous la
/// précédente ; et la place prise en tout.
fn placer<const N: usize>(bandes: [&[(f64, f64)]; N]) -> ([Places; N], (f64, f64)) {
    let (mut largeur, mut hauteur) = (0.0_f64, 0.0_f64);
    let places = bandes.map(|tailles| {
        if tailles.is_empty() {
            return Places::new();
        }
        let y = if hauteur > 0.0 { hauteur + ECART } else { 0.0 };
        let (places, prise) = ranger(tailles, (0.0, y));
        (largeur, hauteur) = (largeur.max(prise.0), y + prise.1);
        places
    });
    (places, (largeur, hauteur))
}

/// La taille des notes et des sous-canevas d'un contenu, en première bande.
fn tuiles(contenu: &Contenu) -> Vec<(f64, f64)> {
    vec![NOTE; contenu.notes.len() + contenu.canevas.len()]
}

/// La taille d'un cadre dont le contenu prend cette place.
fn taille_du_cadre((w, h): (f64, f64)) -> (f64, f64) {
    if w == 0.0 {
        return cadres::VIDE;
    }
    (
        w + 2.0 * cadres::MARGE,
        h + cadres::TETE + 2.0 * cadres::MARGE,
    )
}

/// La place que prend sur un canevas le contenu d'un modèle (voir [`poser`]).
fn emprise(contenu: &Contenu, modeles: &[Modele]) -> (f64, f64) {
    let taille = |c: &super::CarteDeModele| {
        let m = modeles.iter().find(|m| m.id == c.modele)?;
        Some((m.largeur, m.hauteur))
    };
    let cartes: Vec<_> = contenu.cartes.iter().filter_map(taille).collect();
    let cadres: Vec<_> = contenu
        .cadres
        .iter()
        .map(|c| taille_du_cadre(emprise(&c.contenu, modeles)))
        .collect();
    placer([&tuiles(contenu), &cartes, &cadres]).1
}

impl Modele {
    /// La place que prend ce modèle une fois posé ; `modeles` : ceux dont un
    /// modèle de canevas prend ses cartes.
    pub fn taille(&self, modeles: &[Modele]) -> (f64, f64) {
        match &self.canevas {
            Some(contenu) => emprise(contenu, modeles),
            None => (self.largeur, self.hauteur),
        }
    }
}

/// Pose le contenu d'un modèle de canevas à partir de `(x, y)` : les notes et
/// les sous-canevas en rangées, les cartes puis les cadres dessous. Tout est
/// vérifié avant d'écrire. Rend les ids des éléments posés.
pub fn creer_canevas(
    doc: &LoroDoc,
    canevas: &str,
    (x, y): (f64, f64),
    contenu: &Contenu,
    modeles: &[(Niveau, Modele)],
    createur: Option<&str>,
) -> std::result::Result<Vec<String>, String> {
    let plan = plan(contenu, modeles)?;
    poser(doc, canevas, (x, y), contenu, &plan, modeles, createur)
        .map_err(|e| tr!("Création impossible : {e}"))
}

fn copie_de<'a>(
    c: &super::CarteDeModele,
    modeles: &'a [(Niveau, Modele)],
) -> std::result::Result<Copie<'a>, String> {
    let m = super::trouver(modeles, &c.modele)
        .ok_or_else(|| tr!("Modèle introuvable : « {} ».", c.modele))?;
    composer(m, &c.parametres)
}

/// Ce qu'est une boîte d'un [`Plan`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Genre {
    Note,
    Carte,
    Canevas,
    Cadre,
}

/// Un élément d'un [`Plan`], à sa place.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Boite {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub genre: Genre,
    /// Le texte de la note, le titre de la carte ou du cadre, le nom du
    /// sous-canevas.
    pub titre: String,
    /// L'id du modèle d'une carte.
    pub modele: Option<String>,
    /// Le contenu d'un sous-canevas, ou celui d'un cadre : le coin de ce plan
    /// est alors à [`cadres::MARGE`] de ses bords, sous son titre.
    pub plan: Option<Plan>,
    /// Un cadre plié.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub plie: bool,
}

/// Les places d'un contenu, le coin en (0, 0) : celles où [`creer_canevas`]
/// le pose, et ce que l'aperçu dessine.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Plan {
    pub largeur: f64,
    pub hauteur: f64,
    /// Les notes, les sous-canevas, les cartes puis les cadres, dans l'ordre du
    /// contenu.
    pub boites: Vec<Boite>,
}

/// Le plan d'un contenu ; vérifie au passage ses cartes, et celles de ses
/// sous-canevas.
pub fn plan(contenu: &Contenu, modeles: &[(Niveau, Modele)]) -> std::result::Result<Plan, String> {
    let tailles = contenu
        .cartes
        .iter()
        .map(|c| copie_de(c, modeles).map(|m| m.taille()))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut dedans = Vec::new();
    for c in &contenu.cadres {
        if !c.contenu.cadres.is_empty() {
            return Err(tr!("Un cadre n'entre pas dans un autre cadre.").into());
        }
        dedans.push(plan(&c.contenu, modeles)?);
    }
    let tailles_cadres: Vec<_> = dedans
        .iter()
        .map(|p| taille_du_cadre((p.largeur, p.hauteur)))
        .collect();
    let ([dessus, dessous, au_fond], (largeur, hauteur)) =
        placer([&tuiles(contenu), &tailles, &tailles_cadres]);
    let boite = |(x, y): (f64, f64), (w, h), genre, titre: &str| Boite {
        x,
        y,
        w,
        h,
        genre,
        titre: titre.into(),
        modele: None,
        plan: None,
        plie: false,
    };
    let (notes, portails) = dessus.split_at(contenu.notes.len());
    let mut boites: Vec<Boite> = notes
        .iter()
        .zip(&contenu.notes)
        .map(|(p, texte)| boite(*p, NOTE, Genre::Note, texte))
        .collect();
    for (p, sous) in portails.iter().zip(&contenu.canevas) {
        boites.push(Boite {
            plan: Some(plan(&sous.contenu, modeles)?),
            ..boite(*p, ops::PORTAIL, Genre::Canevas, &sous.nom)
        });
    }
    for ((p, taille), c) in dessous.iter().zip(tailles).zip(&contenu.cartes) {
        boites.push(Boite {
            modele: Some(c.modele.clone()),
            ..boite(*p, taille, Genre::Carte, &c.titre)
        });
    }
    for (((p, taille), plan), c) in au_fond
        .iter()
        .zip(tailles_cadres)
        .zip(dedans)
        .zip(&contenu.cadres)
    {
        boites.push(Boite {
            plan: Some(plan),
            plie: c.plie,
            ..boite(*p, taille, Genre::Cadre, &c.titre)
        });
    }
    Ok(Plan {
        largeur,
        hauteur,
        boites,
    })
}

/// Pose un contenu aux places de son plan, à partir de `(dx, dy)`.
fn poser(
    doc: &LoroDoc,
    canevas: &str,
    (dx, dy): (f64, f64),
    contenu: &Contenu,
    plan: &Plan,
    modeles: &[(Niveau, Modele)],
    createur: Option<&str>,
) -> Result<Vec<String>> {
    let (notes, reste) = plan.boites.split_at(contenu.notes.len());
    let (portails, reste) = reste.split_at(contenu.canevas.len());
    let (cartes, cadres) = reste.split_at(contenu.cartes.len());
    let mut ids = Vec::new();
    for b in notes {
        ids.push(ops::create_note(
            doc,
            canevas,
            dx + b.x,
            dy + b.y,
            &b.titre,
        )?);
    }
    for (b, sous) in portails.iter().zip(&contenu.canevas) {
        let (enfant, portail) = ops::create_subcanvas(doc, canevas, &b.titre, dx + b.x, dy + b.y)?;
        ids.push(portail);
        if let Some(dedans) = &b.plan {
            let coin = (0.0, 0.0);
            poser(doc, &enfant, coin, &sous.contenu, dedans, modeles, createur)?;
        }
    }
    for (b, c) in cartes.iter().zip(&contenu.cartes) {
        let copie = copie_de(c, modeles).map_err(CoreError::Refus)?;
        let cadre = (dx + b.x, dy + b.y, b.w, b.h);
        let id = creer_carte(doc, canevas, cadre, &c.titre, &copie, createur)?;
        for (cle, valeur) in &c.etat {
            cartes::ecrire_etat(doc, &id, cle, Some(valeur))?;
        }
        ids.push(id);
    }
    for (b, c) in cadres.iter().zip(&contenu.cadres) {
        let (x, y) = (dx + b.x, dy + b.y);
        let id = ops::create_element(doc, canevas, kind::CADRE, x, y, b.w, b.h, &b.titre)?;
        if let Some(plan) = &b.plan {
            let coin = (x + cadres::MARGE, y + cadres::TETE + cadres::MARGE);
            for e in poser(doc, canevas, coin, &c.contenu, plan, modeles, createur)? {
                cadres::mettre(doc, &e, Some(&id))?;
                ids.push(e);
            }
        }
        cadres::plier(doc, &id, c.plie)?;
        ids.push(id);
    }
    Ok(ids)
}

/// Passe une carte à ce modèle (sa nouvelle version, ou de nouveaux
/// paramètres) : `code` remplace aussi son code par celui du modèle.
pub fn appliquer(
    doc: &LoroDoc,
    id: &str,
    (niveau, modele): &(Niveau, Modele),
    donnes: &Map<String, Value>,
    code: bool,
) -> std::result::Result<(), String> {
    let avant = reprendre(&modele.parametres, &valeurs(doc, id));
    let valeurs = verifier(&modele.parametres, &avant, donnes)?;
    let mut manifeste = modele.manifeste(&valeurs)?;
    if !code && let Ok(carte) = cartes::lire(doc, id) {
        // Ce que l'agent ou l'humain a ajouté au manifeste reste.
        let ancien = modele.manifeste(&avant).unwrap_or_default();
        manifeste = Manifest::lire(&fusionner(
            &carte.manifeste.json(),
            &ancien.json(),
            &manifeste.json(),
        ))?;
    }
    let ecrire_tout = || -> Result<()> {
        let mut l = Lien::de(*niveau, modele);
        if code {
            cartes::remettre(doc, id, &modele.code())?;
        } else if let Some(actuel) = lien(doc, id) {
            l = actuel;
        }
        cartes::ecrire_valeur(doc, id, "manifeste", Some(&manifeste.json()))?;
        ecrire(doc, id, &l, &valeurs)
    };
    ecrire_tout().map_err(|e| tr!("Modification impossible : {e}"))
}

/// Le manifeste `neuf`, plus ce que `actuel` a de plus que `ancien`.
pub(crate) fn fusionner(actuel: &Value, ancien: &Value, neuf: &Value) -> Value {
    // Une liste est un objet sans valeurs : `publie` peut être l'un ou l'autre.
    let entrees = |v: &Value, champ: &str| -> Map<String, Value> {
        match &v[champ] {
            Value::Array(l) => l
                .iter()
                .filter_map(|e| Some((e.as_str()?.to_string(), Value::Null)))
                .collect(),
            Value::Object(o) => o.clone(),
            _ => Map::new(),
        }
    };
    let mut out = Map::new();
    for source in [actuel, neuf] {
        for champ in source.as_object().into_iter().flat_map(|o| o.keys()) {
            // Une marque (`"fichier": true`) ou un nom (`"apercu"`) n'est pas
            // une liste : la valeur du modèle, sinon ce que la carte a de plus.
            if source[champ].is_boolean() || source[champ].is_string() {
                if neuf.get(champ).is_some() {
                    out.insert(champ.clone(), neuf[champ].clone());
                } else if ancien.get(champ).is_none() {
                    out.insert(champ.clone(), actuel[champ].clone());
                }
                continue;
            }
            let retires = entrees(ancien, champ);
            let mut tout = entrees(neuf, champ);
            for (cle, valeur) in entrees(actuel, champ) {
                if tout.contains_key(&cle) || !retires.contains_key(&cle) {
                    tout.insert(cle, valeur);
                }
            }
            let valeur = if tout.values().all(Value::is_null) {
                json!(tout.keys().collect::<Vec<_>>())
            } else {
                Value::Object(tout)
            };
            out.insert(champ.clone(), valeur);
        }
    }
    Value::Object(out)
}

/// Met à jour la mention « modifiée » d'une carte ; rend `true` si elle
/// vient de changer.
pub fn marquer(doc: &LoroDoc, id: &str, code: &Code) -> Result<bool> {
    let a_marquer = est_a_marquer(doc, id, code);
    if a_marquer && let Some(mut l) = lien(doc, id) {
        l.modifiee = !l.modifiee;
        cartes::ecrire_valeur(doc, id, "modele", Some(&json!(l)))?;
    }
    Ok(a_marquer)
}

/// La mention « modifiée » d'une carte ne dit plus vrai de ce code.
pub fn est_a_marquer(doc: &LoroDoc, id: &str, code: &Code) -> bool {
    lien(doc, id).is_some_and(|l| (empreinte(code) != l.empreinte) != l.modifiee)
}

/// Les modèles du projet, par nom. Un modèle illisible est ignoré.
pub fn du_projet(doc: &LoroDoc) -> Vec<Modele> {
    let v = serde_json::to_value(doc.get_map(schema::MODELES).get_deep_value()).unwrap_or_default();
    let mut liste: Vec<Modele> = v
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(_, m)| Modele::lire(m).ok())
        .collect();
    liste.sort_by(|a, b| a.nom.cmp(&b.nom).then(a.id.cmp(&b.id)));
    liste
}

/// Range un modèle dans le projet.
pub fn enregistrer(doc: &LoroDoc, modele: &Modele) -> Result<()> {
    let v: loro::LoroValue = serde_json::from_value(json!(modele)).unwrap_or(loro::LoroValue::Null);
    doc.get_map(schema::MODELES).insert(&modele.id, v)?;
    Ok(())
}

/// Retire un modèle du projet ; ses cartes restent.
pub fn effacer(doc: &LoroDoc, id: &str) -> Result<()> {
    let m = doc.get_map(schema::MODELES);
    if m.get(id).is_none() {
        return Err(CoreError::NotFound(tr!("modèle {id}")));
    }
    m.delete(id)?;
    Ok(())
}

impl Modele {
    /// Un modèle fait d'une carte. Si elle vient d'un modèle, il garde ses
    /// paramètres, avec les valeurs de la carte pour défaut ; sinon il n'en a
    /// pas. `version` : celle d'après, s'il en remplace un.
    pub fn de_carte(
        carte: &Carte,
        valeurs: &Map<String, Value>,
        origine: Option<&Modele>,
        (id, nom, description): (&str, &str, &str),
        version: u32,
    ) -> Modele {
        let mut parametres = origine.map(|m| m.parametres.clone()).unwrap_or_default();
        for p in &mut parametres {
            if let Some(v) = valeurs.get(&p.nom) {
                p.defaut = Some(v.clone());
            }
        }
        Modele {
            id: id.into(),
            nom: nom.into(),
            version,
            description: description.into(),
            aide: origine.map(|m| m.aide.clone()).unwrap_or_default(),
            largeur: carte.element.w,
            hauteur: carte.element.h,
            parametres,
            html: carte.code.html.clone(),
            css: carte.code.css.clone(),
            js: carte.code.js.clone(),
            rust: carte.code.rust.clone(),
            backend: carte.code.backend.clone(),
            manifeste: origine.map_or_else(|| carte.manifeste.json(), |m| m.manifeste.clone()),
            canevas: None,
            flux: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::livres;
    use super::*;

    fn projet() -> LoroDoc {
        let doc = LoroDoc::new();
        ops::init_project(&doc, "p").unwrap();
        doc
    }

    fn modele() -> Modele {
        Modele::lire(&json!({
            "id": "m", "nom": "M", "version": 2, "html": "<p>", "css": "p{}", "js": "x()",
            "largeur": 300, "hauteur": 200, "aide": "Aide.",
            "parametres": [
                { "nom": "f", "libelle": "F", "sorte": "fichier" },
                { "nom": "n", "libelle": "N", "sorte": "nombre", "defaut": 1 }
            ],
            "manifeste": { "fichiers": ["{{f}}"] }
        }))
        .unwrap()
    }

    fn objet(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    fn posee(doc: &LoroDoc, m: &(Niveau, Modele)) -> String {
        let c = composer(m, &objet(json!({ "f": "a.csv" }))).unwrap();
        creer_carte(doc, "root", (1.0, 2.0, 3.0, 4.0), "T", &c, Some("a1")).unwrap()
    }

    #[test]
    fn a_card_is_a_copy_of_its_model() {
        let doc = projet();
        let mut m = (Niveau::Commun, modele());
        (m.1.largeur, m.1.hauteur) = (321.0, 123.0);
        let copie = composer(&m, &objet(json!({ "f": "a.csv" }))).unwrap();
        assert_eq!(copie.taille(), (321.0, 123.0));
        let id = posee(&doc, &m);
        let c = cartes::lire(&doc, &id).unwrap();
        assert_eq!(c.code, m.1.code());
        assert_eq!(c.element.text, "T");
        assert_eq!((c.element.x, c.element.w), (1.0, 3.0));
        assert_eq!(c.createur.as_deref(), Some("a1"));
        assert_eq!(c.manifeste.json(), json!({ "fichiers": ["a.csv"] }));
        assert_eq!(json!(valeurs(&doc, &id)), json!({ "f": "a.csv", "n": 1 }));
        let l = lien(&doc, &id).unwrap();
        assert_eq!(
            (l.id.as_str(), l.version, l.niveau, l.modifiee),
            ("m", 2, Niveau::Commun, false)
        );
        assert_eq!(l.empreinte, empreinte(&m.1.code()));

        let note = ops::create_note(&doc, "root", 0.0, 0.0, "n").unwrap();
        assert_eq!(lien(&doc, &note), None);
        assert_eq!(lien(&doc, "absent"), None);
        assert!(valeurs(&doc, &note).is_empty());
        assert!(composer(&m, &objet(json!({ "x": 1 }))).is_err());
        assert!(composer(&m, &objet(json!({ "f": "../x" }))).is_err());
        let electronique = livres().iter().find(|m| m.canevas.is_some()).unwrap();
        let canevas = (Niveau::Livre, electronique.clone());
        assert_eq!(
            composer(&canevas, &Map::new()).err().unwrap(),
            "« appareil-electronique » est un modèle de canevas, pas de carte."
        );
    }

    #[test]
    fn a_shipped_card_is_known_by_its_level_and_its_code() {
        let doc = projet();
        let livree_a = |m: &(Niveau, Modele)| {
            let id = posee(&doc, m);
            livree(&doc, &cartes::lire(&doc, &id).unwrap())
        };
        assert!(livree_a(&(Niveau::Livre, modele())));
        assert!(!livree_a(&(Niveau::Projet, modele())));
        let id = posee(&doc, &(Niveau::Livre, modele()));
        let mut c = cartes::lire(&doc, &id).unwrap();
        c.code.js.push_str("// autre");
        assert!(!livree(&doc, &c));
        let note = ops::create_note(&doc, "root", 0.0, 0.0, "n").unwrap();
        c.element.id = note;
        assert!(!livree(&doc, &c));
    }

    #[test]
    fn a_changed_card_says_so_until_it_comes_back() {
        let doc = projet();
        let m = (Niveau::Projet, modele());
        let id = posee(&doc, &m);
        let mut code = m.1.code();
        assert!(!marquer(&doc, &id, &code).unwrap());
        code.css = "autre".into();
        assert!(marquer(&doc, &id, &code).unwrap());
        assert!(lien(&doc, &id).unwrap().modifiee);
        assert!(!marquer(&doc, &id, &code).unwrap(), "déjà marquée");
        assert!(marquer(&doc, &id, &m.1.code()).unwrap());
        assert!(!lien(&doc, &id).unwrap().modifiee);
        let note = ops::create_note(&doc, "root", 0.0, 0.0, "n").unwrap();
        assert!(!marquer(&doc, &note, &code).unwrap());
    }

    #[test]
    fn parameters_change_alone_and_a_new_version_brings_its_code() {
        let doc = projet();
        let ancien = (Niveau::Projet, modele());
        let id = posee(&doc, &ancien);
        appliquer(&doc, &id, &ancien, &objet(json!({ "f": "b.csv" })), false).unwrap();
        assert_eq!(json!(valeurs(&doc, &id)), json!({ "f": "b.csv", "n": 1 }));
        assert_eq!(
            cartes::lire(&doc, &id).unwrap().manifeste.json(),
            json!({ "fichiers": ["b.csv"] })
        );

        let mut neuf = ancien.clone();
        neuf.1.version = 3;
        neuf.1.js = "y()".into();
        neuf.1.parametres.remove(1);
        // Régler un paramètre ne change ni le code ni la version de la carte.
        appliquer(&doc, &id, &neuf, &Map::new(), false).unwrap();
        assert_eq!(lien(&doc, &id).unwrap().version, 2);
        assert_eq!(cartes::lire(&doc, &id).unwrap().code.js, "x()");
        appliquer(&doc, &id, &neuf, &Map::new(), true).unwrap();
        let l = lien(&doc, &id).unwrap();
        assert_eq!((l.version, l.modifiee), (3, false));
        assert_eq!(l.empreinte, empreinte(&neuf.1.code()));
        assert_eq!(cartes::lire(&doc, &id).unwrap().code.js, "y()");
        assert_eq!(json!(valeurs(&doc, &id)), json!({ "f": "b.csv" }));

        assert!(appliquer(&doc, &id, &neuf, &objet(json!({ "x": 1 })), false).is_err());
        assert!(appliquer(&doc, &id, &neuf, &objet(json!({ "f": "/etc/x" })), false).is_err());
        assert!(
            appliquer(&doc, "absent", &neuf, &Map::new(), true)
                .unwrap_err()
                .starts_with("Modification impossible")
        );
    }

    #[test]
    fn a_mark_of_the_manifest_is_not_a_list() {
        // Changer le fichier d'une carte Fichier la laisse carte Fichier.
        let doc = projet();
        let m = livres().iter().find(|m| m.id == "fichier").unwrap();
        let m = (Niveau::Livre, m.clone());
        let vide = Map::new();
        let copie = composer(&m, &vide).unwrap();
        let id = creer_carte(
            &doc,
            schema::ROOT_CANVAS,
            (0., 0., 9., 9.),
            "F",
            &copie,
            None,
        );
        let id = id.unwrap();
        let neuf = json!({ "chemin": "b.md" });
        appliquer(&doc, &id, &m, neuf.as_object().unwrap(), false).unwrap();
        assert_eq!(valeurs(&doc, &id)["chemin"], "b.md");
        assert!(cartes::lire(&doc, &id).unwrap().manifeste.fichier);

        let (vieux, nouveau) = (json!({ "apercu": "a" }), json!({ "apercu": "b" }));
        assert_eq!(fusionner(&vieux, &vieux, &nouveau), nouveau, "le modèle");
        let marque = json!({ "code": true });
        assert_eq!(
            fusionner(&marque, &json!({}), &json!({})),
            marque,
            "ce que la carte a de plus"
        );
        assert_eq!(
            fusionner(&vieux, &vieux, &json!({})),
            json!({}),
            "ce que le modèle n'a plus"
        );
    }

    #[test]
    fn what_was_added_to_the_manifest_survives_a_new_parameter() {
        let doc = projet();
        let m = (Niveau::Projet, modele());
        let id = posee(&doc, &m);
        let manifeste = json!({ "fichiers": ["a.csv", "plus.txt"], "bibliotheques": ["d3"], "publie": { "s": { "type": "number" } } });
        cartes::ecrire_valeur(&doc, &id, "manifeste", Some(&manifeste)).unwrap();
        appliquer(&doc, &id, &m, &objet(json!({ "f": "b.csv" })), false).unwrap();
        assert_eq!(
            cartes::lire(&doc, &id).unwrap().manifeste.json(),
            json!({ "fichiers": ["b.csv", "plus.txt"], "bibliotheques": ["d3"], "publie": { "s": { "type": "number" } } })
        );
        // La valeur qui ne change pas reste aussi.
        appliquer(&doc, &id, &m, &Map::new(), false).unwrap();
        assert_eq!(cartes::lire(&doc, &id).unwrap().manifeste.fichiers.len(), 2);
    }

    #[test]
    fn a_project_keeps_its_models() {
        let doc = projet();
        assert!(du_projet(&doc).is_empty());
        let mut b = modele();
        b.id = "b".into();
        b.nom = "A en premier".into();
        enregistrer(&doc, &modele()).unwrap();
        enregistrer(&doc, &b).unwrap();
        doc.get_map(schema::MODELES).insert("casse", 3).unwrap();
        assert_eq!(du_projet(&doc), [b, modele()]);
        effacer(&doc, "b").unwrap();
        assert_eq!(du_projet(&doc), [modele()]);
        assert!(effacer(&doc, "b").is_err());
    }

    #[test]
    fn a_card_becomes_a_model() {
        let doc = projet();
        let m = (Niveau::Livre, modele());
        let id = posee(&doc, &m);
        let c = cartes::lire(&doc, &id).unwrap();
        let v = valeurs(&doc, &id);
        let neuf = Modele::de_carte(&c, &v, Some(&m.1), ("neuf", "Neuf", "D"), 4);
        assert_eq!(
            (neuf.id.as_str(), neuf.nom.as_str(), neuf.version),
            ("neuf", "Neuf", 4)
        );
        assert_eq!(
            (neuf.description.as_str(), neuf.aide.as_str()),
            ("D", "Aide.")
        );
        assert_eq!((neuf.largeur, neuf.hauteur), (3.0, 4.0));
        assert_eq!(neuf.parametres[0].defaut, Some(json!("a.csv")));
        assert_eq!(neuf.manifeste, json!({ "fichiers": ["{{f}}"] }));
        assert_eq!(neuf.code(), m.1.code());
        let seul = Modele::de_carte(&c, &v, None, ("s", "S", ""), 1);
        assert!(seul.parametres.is_empty() && seul.aide.is_empty());
        assert_eq!(seul.manifeste, json!({ "fichiers": ["a.csv"] }));
        assert_eq!(Modele::lire(&json!(seul)).unwrap(), seul);
    }

    #[test]
    fn a_row_is_filled_up_to_its_width() {
        // Pile la largeur d'une rangée tient ; un peu plus passe dessous.
        let haut = |l: f64| ranger(&[(300.0, 10.0), (l, 20.0)], (0.0, 0.0)).0[1];
        assert_eq!(haut(1460.0), (340.0, 0.0));
        assert_eq!(haut(1461.0), (0.0, 50.0));
        // Trop large pour toute rangée : seul sur la sienne, sans en sauter une.
        let (places, prise) = ranger(&[(2000.0, 10.0), (5.0, 5.0)], (1.0, 2.0));
        assert_eq!(places, [(1.0, 2.0), (1.0, 52.0)]);
        assert_eq!(prise, (2000.0, 55.0));
    }

    #[test]
    fn a_frame_is_laid_under_the_notes_with_its_content() {
        let doc = projet();
        let contenu: Contenu = serde_json::from_value(json!({
            "notes": ["Un"],
            "cadres": [{ "titre": "Cadre", "contenu": { "notes": ["Dedans"] } }]
        }))
        .unwrap();
        let ids = creer_canevas(&doc, "root", (10.0, 20.0), &contenu, &[], None).unwrap();
        let places: Vec<_> = ids
            .iter()
            .map(|id| ops::element_info(&doc, id).unwrap())
            .map(|e| (e.text, e.x, e.y))
            .collect();
        assert_eq!(
            places,
            [
                ("Un".to_string(), 10.0, 20.0),
                ("Dedans".to_string(), 34.0, 268.0),
                ("Cadre".to_string(), 10.0, 200.0)
            ]
        );
    }

    #[test]
    fn a_canvas_model_lays_out_its_content() {
        let doc = projet();
        let modeles = [(Niveau::Projet, modele())];
        let contenu: Contenu = serde_json::from_value(json!({
            "notes": ["Un", "Deux"],
            "cartes": [
                { "modele": "m", "titre": "C1", "parametres": { "f": "a.csv" }, "etat": { "k": 1 } },
                { "modele": "m", "titre": "C2" }
            ],
            "canevas": [{ "nom": "Sous", "contenu": { "cartes": [{ "modele": "m", "titre": "C3" }] } }, { "nom": "Vide", "contenu": {} }]
        }))
        .unwrap();
        let ids = creer_canevas(&doc, "root", (10.0, 20.0), &contenu, &modeles, None).unwrap();
        let e = |i: usize| ops::element_info(&doc, &ids[i]).unwrap();
        let place = |i: usize| (e(i).x, e(i).y);
        assert_eq!(ids.len(), 6);
        assert_eq!(
            [place(0), place(1), place(2), place(3)],
            [(10.0, 20.0), (270.0, 20.0), (530.0, 20.0), (790.0, 20.0)]
        );
        assert_eq!([place(4), place(5)], [(10.0, 200.0), (350.0, 200.0)]);
        assert_eq!((e(4).w, e(4).h), (300.0, 200.0));
        // La place annoncée avant de poser : quatre tuiles, puis deux cartes dessous.
        let cartes_connues = [modele()];
        let mut m = modele();
        assert_eq!(m.taille(&cartes_connues), (300.0, 200.0));
        m.canevas = Some(contenu.clone());
        assert_eq!(m.taille(&cartes_connues), (1000.0, 380.0));
        let cadre = |v: Value| {
            let mut m = modele();
            m.canevas = Some(serde_json::from_value(v).unwrap());
            m.taille(&cartes_connues)
        };
        assert_eq!(cadre(json!({})), (0.0, 0.0));
        assert_eq!(cadre(json!({ "notes": ["x"] })), (220.0, 140.0));
        let deux = json!([{ "modele": "m", "titre": "" }, { "modele": "m", "titre": "" }]);
        assert_eq!(cadre(json!({ "cartes": deux })), (640.0, 200.0));
        // Cinq cartes de 300 tiennent sur une rangée de 1800, la sixième va dessous.
        let cartes = |n: usize| json!(vec![json!({ "modele": "m", "titre": "" }); n]);
        assert_eq!(cadre(json!({ "cartes": cartes(5) })), (1660.0, 200.0));
        assert_eq!(cadre(json!({ "cartes": cartes(6) })), (1660.0, 440.0));
        assert_eq!(
            cadre(json!({ "cartes": cartes(6), "notes": ["x"] })),
            (1660.0, 620.0)
        );
        let six: Contenu =
            serde_json::from_value(json!({ "cartes": cartes(6), "notes": vec!["x"; 8] })).unwrap();
        let doc6 = projet();
        let poses = creer_canevas(&doc6, "root", (10.0, 20.0), &six, &modeles, None).unwrap();
        let place = |i: usize| {
            let e = ops::element_info(&doc6, &poses[i]).unwrap();
            (e.x, e.y)
        };
        assert_eq!(
            [place(6), place(7), place(8), place(12), place(13)],
            [
                (1570.0, 20.0),
                (10.0, 200.0),
                (10.0, 380.0),
                (1370.0, 380.0),
                (10.0, 620.0)
            ]
        );
        // Un sous-canevas de la deuxième rangée aussi se compte depuis le coin.
        let huit: Contenu = serde_json::from_value(
            json!({ "notes": vec!["x"; 7], "canevas": [{ "nom": "S", "contenu": {} }] }),
        )
        .unwrap();
        let ids8 = creer_canevas(&doc6, "root", (10.0, 1020.0), &huit, &modeles, None).unwrap();
        let sous = ops::element_info(&doc6, &ids8[7]).unwrap();
        assert_eq!((sous.x, sous.y), (10.0, 1200.0));
        // Le plan dit exactement ces places, au coin près, et ce qu'il y a dedans.
        let p = plan(&contenu, &modeles).unwrap();
        assert_eq!((p.largeur, p.hauteur), (1000.0, 380.0));
        for (i, b) in p.boites.iter().enumerate() {
            let e = e(i);
            assert_eq!((b.x + 10.0, b.y + 20.0, b.w, b.h), (e.x, e.y, e.w, e.h));
            assert_eq!(b.titre, e.text);
        }
        let v = json!(p);
        assert_eq!(
            v["boites"][0],
            json!({ "x": 0.0, "y": 0.0, "w": 220.0, "h": 140.0, "genre": "note",
                "titre": "Un", "modele": null, "plan": null })
        );
        assert_eq!(
            (&v["boites"][2]["genre"], &v["boites"][2]["w"]),
            (&json!("canevas"), &json!(200.0))
        );
        assert_eq!(v["boites"][2]["plan"]["boites"][0]["titre"], "C3");
        assert_eq!(
            v["boites"][3]["plan"],
            json!({ "largeur": 0.0, "hauteur": 0.0, "boites": [] })
        );
        assert_eq!(
            (&v["boites"][4]["genre"], &v["boites"][4]["modele"]),
            (&json!("carte"), &json!("m"))
        );
        assert_eq!(cartes::lire(&doc, &ids[4]).unwrap().etat["k"], 1);
        let v = serde_json::to_value(doc.get_deep_value()).unwrap();
        let dedans: Vec<&Value> = v["elements"]
            .as_object()
            .unwrap()
            .values()
            .filter(|e| e["text"] == "C3")
            .collect();
        assert_eq!(dedans.len(), 1);
        assert_eq!(
            v["canvases"][dedans[0]["canvas"].as_str().unwrap()]["name"],
            "Sous"
        );
        assert_eq!(
            (dedans[0]["x"].as_f64(), dedans[0]["y"].as_f64()),
            (Some(0.0), Some(0.0))
        );

        // Un modèle absent, même dans un sous-canevas : rien n'est posé.
        let faux: Contenu = serde_json::from_value(json!({
            "notes": ["x"],
            "canevas": [{ "nom": "S", "contenu": { "cartes": [{ "modele": "z", "titre": "" }] } }]
        }))
        .unwrap();
        let avant = doc.get_deep_value();
        assert_eq!(
            creer_canevas(&doc, "root", (0.0, 0.0), &faux, &modeles, None).unwrap_err(),
            "Modèle introuvable : « z »."
        );
        assert_eq!(doc.get_deep_value(), avant);
        assert!(creer_canevas(&doc, "absent", (0.0, 0.0), &contenu, &modeles, None).is_err());
    }

    #[test]
    fn a_file_stays_entrusted_as_long_as_the_card_keeps_it() {
        let doc = projet();
        let m = Modele::lire(&json!({ "id": "m", "nom": "M", "version": 1, "html": "x",
            "parametres": [{ "nom": "f", "libelle": "F", "sorte": "fichier" },
                { "nom": "g", "libelle": "G", "sorte": "fichier" },
                { "nom": "t", "libelle": "T", "sorte": "texte" }] }))
        .unwrap();
        let objet = |v: Value| v.as_object().unwrap().clone();
        let modele = (Niveau::Commun, m);
        let tous = objet(json!({ "f": "a.csv", "g": "b.csv", "t": "c.csv" }));
        let copie = composer(&modele, &tous).unwrap();
        let place = (0.0, 0.0, 300.0, 200.0);
        let id = creer_carte(&doc, schema::ROOT_CANVAS, place, "C", &copie, None).unwrap();
        let confies = |envoyes: Value| {
            confier(&doc, &id, &modele.1, &objet(envoyes)).unwrap();
            cartes::lire(&doc, &id).unwrap().confies
        };
        assert!(confies(json!({ "t": "c.csv" })).is_empty());
        assert_eq!(confies(json!({ "f": "a.csv" })), ["a.csv"]);
        assert_eq!(confies(json!({ "g": "b.csv" })), ["a.csv", "b.csv"]);
        appliquer(&doc, &id, &modele, &objet(json!({ "f": "d.csv" })), false).unwrap();
        assert_eq!(confies(json!({})), ["b.csv"]);
        appliquer(&doc, &id, &modele, &objet(json!({ "g": "" })), false).unwrap();
        assert!(confies(json!({ "g": "" })).is_empty());
        assert!(champ(&doc, &id, "fichiersConfies").unwrap().is_null());
    }

    #[test]
    fn what_a_card_keeps_beside_its_file_is_entrusted_with_it() {
        let doc = projet();
        let ecrits = json!([
            "{{f}}",
            "{{f}}.psd",
            "{{f}}.x/y.psd",
            "{{f}}.*",
            "{{f}}.{a,b}",
            "{{f}}x",
            "{{t}}.psd",
            "autre.psd"
        ]);
        let m = Modele::lire(&json!({ "id": "m", "nom": "M", "version": 1, "html": "x",
            "manifeste": { "fichiersEcrits": ecrits },
            "parametres": [{ "nom": "f", "libelle": "F", "sorte": "fichier" },
                { "nom": "t", "libelle": "T", "sorte": "texte" }] }))
        .unwrap();
        let valeurs = json!({ "f": "a.png", "t": "t" })
            .as_object()
            .unwrap()
            .clone();
        let modele = (Niveau::Commun, m);
        let copie = composer(&modele, &valeurs).unwrap();
        let place = (0.0, 0.0, 300.0, 200.0);
        let id = creer_carte(&doc, schema::ROOT_CANVAS, place, "C", &copie, None).unwrap();
        for envoyes in [valeurs, Map::new()] {
            confier(&doc, &id, &modele.1, &envoyes).unwrap();
            let confies = cartes::lire(&doc, &id).unwrap().confies;
            assert_eq!(confies, ["a.png", "a.png.psd"]);
        }
    }
}
