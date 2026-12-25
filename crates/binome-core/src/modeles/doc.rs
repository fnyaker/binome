//! Les modèles dans le document : la carte garde le sien (`modele`,
//! `parametres`), et le projet a les siens (`modeles`).

use loro::LoroDoc;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::{Contenu, Modele, Niveau, empreinte, reprendre, verifier};
use crate::cartes::{self, Carte, Code, Manifest};
use crate::{CoreError, Result, ops, schema};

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

/// Vérifie qu'un modèle de carte et ces paramètres vont ensemble.
pub fn composer<'a>(
    (niveau, modele): &'a (Niveau, Modele),
    donnes: &Map<String, Value>,
) -> std::result::Result<Copie<'a>, String> {
    if modele.canevas.is_some() {
        return Err(format!(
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

/// La place que prend sur un canevas le contenu d'un modèle (voir [`poser`]).
fn emprise(contenu: &Contenu, modeles: &[Modele]) -> (f64, f64) {
    let rangee = |tailles: &[(f64, f64)]| {
        let large: f64 = tailles.iter().map(|t| t.0 + ECART).sum();
        let haut = tailles.iter().map(|t| t.1).fold(0.0, f64::max);
        ((large - ECART).max(0.0), haut)
    };
    let dessus = rangee(&vec![NOTE; contenu.notes.len() + contenu.canevas.len()]);
    let taille = |c: &super::CarteDeModele| {
        let m = modeles.iter().find(|m| m.id == c.modele)?;
        Some((m.largeur, m.hauteur))
    };
    let dessous = rangee(&contenu.cartes.iter().filter_map(taille).collect::<Vec<_>>());
    let entre = if dessus.1 > 0.0 && dessous.1 > 0.0 {
        ECART
    } else {
        0.0
    };
    (dessus.0.max(dessous.0), dessus.1 + entre + dessous.1)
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
/// les sous-canevas sur une ligne, les cartes dessous. Tout est vérifié avant
/// d'écrire. Rend les ids des éléments posés.
pub fn creer_canevas(
    doc: &LoroDoc,
    canevas: &str,
    (x, y): (f64, f64),
    contenu: &Contenu,
    modeles: &[(Niveau, Modele)],
    createur: Option<&str>,
) -> std::result::Result<Vec<String>, String> {
    verifier_contenu(contenu, modeles)?;
    poser(doc, canevas, (x, y), contenu, modeles, createur)
        .map_err(|e| format!("Création impossible : {e}"))
}

fn copie_de<'a>(
    c: &super::CarteDeModele,
    modeles: &'a [(Niveau, Modele)],
) -> std::result::Result<Copie<'a>, String> {
    let m = super::trouver(modeles, &c.modele)
        .ok_or_else(|| format!("Modèle introuvable : « {} ».", c.modele))?;
    composer(m, &c.parametres)
}

fn verifier_contenu(
    contenu: &Contenu,
    modeles: &[(Niveau, Modele)],
) -> std::result::Result<(), String> {
    for c in &contenu.cartes {
        copie_de(c, modeles)?;
    }
    contenu
        .canevas
        .iter()
        .try_for_each(|s| verifier_contenu(&s.contenu, modeles))
}

fn poser(
    doc: &LoroDoc,
    canevas: &str,
    (x, y): (f64, f64),
    contenu: &Contenu,
    modeles: &[(Niveau, Modele)],
    createur: Option<&str>,
) -> Result<Vec<String>> {
    let mut ids = Vec::new();
    let mut cx = x;
    for note in &contenu.notes {
        ids.push(ops::create_note(doc, canevas, cx, y, note)?);
        cx += NOTE.0 + ECART;
    }
    for sous in &contenu.canevas {
        let (enfant, portail) = ops::create_subcanvas(doc, canevas, &sous.nom, cx, y)?;
        ids.push(portail);
        cx += NOTE.0 + ECART;
        poser(doc, &enfant, (0.0, 0.0), &sous.contenu, modeles, createur)?;
    }
    let dessous = if ids.is_empty() {
        y
    } else {
        y + NOTE.1 + ECART
    };
    let mut cx = x;
    for c in &contenu.cartes {
        let copie = copie_de(c, modeles).map_err(CoreError::NotFound)?;
        let taille = (copie.modele.largeur, copie.modele.hauteur);
        let place = (cx, dessous, taille.0, taille.1);
        let id = creer_carte(doc, canevas, place, &c.titre, &copie, createur)?;
        for (cle, valeur) in &c.etat {
            cartes::ecrire_etat(doc, &id, cle, Some(valeur))?;
        }
        ids.push(id);
        cx += taille.0 + ECART;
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
    ecrire_tout().map_err(|e| format!("Modification impossible : {e}"))
}

/// Le manifeste `neuf`, plus ce que `actuel` a de plus que `ancien`.
fn fusionner(actuel: &Value, ancien: &Value, neuf: &Value) -> Value {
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
        return Err(CoreError::NotFound(format!("modèle {id}")));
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
            manifeste: origine.map_or_else(|| carte.manifeste.json(), |m| m.manifeste.clone()),
            canevas: None,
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
        let m = (Niveau::Commun, modele());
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
        let canevas = (Niveau::Livre, livres().last().unwrap().clone());
        assert_eq!(
            composer(&canevas, &Map::new()).err().unwrap(),
            "« appareil-electronique » est un modèle de canevas, pas de carte."
        );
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
}
