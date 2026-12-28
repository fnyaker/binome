//! Un flux : ses étapes, ses liens, et leur forme JSON. Dans cette forme (le
//! fichier exporté, ce qu'un agent écrit), un lien nomme les étapes par leur
//! nom ; un `id` est facultatif et ne sert qu'à l'interface.

use binome_core::modeles::identifiant;
use binome_langue::tr;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// Ce que fait une étape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sorte {
    /// Le début : ce que le flux demande et ce qui le lance.
    Depart,
    /// Un agent du projet, ou un agent jetable.
    Agent,
    /// Un modèle seul, sans outil.
    Modele,
    /// Un programme dans un conteneur.
    Script,
    /// Écrire dans un élément du canevas.
    Afficher,
    /// Lire un élément, un document ou un fichier.
    Lire,
    /// Publier sur le bus des cartes.
    Publier,
    /// Attendre que l'humain remplisse un formulaire.
    Saisie,
    /// Attendre que l'humain accepte ou refuse.
    Validation,
    Condition,
    /// Attendre plusieurs branches et réunir ce qu'elles donnent.
    Reunir,
    Boucle,
    /// Lancer un autre flux.
    SousFlux,
    /// Ce que le flux rend.
    Resultat,
}

impl Sorte {
    pub const TOUTES: [Sorte; 14] = [
        Sorte::Depart,
        Sorte::Agent,
        Sorte::Modele,
        Sorte::Script,
        Sorte::Afficher,
        Sorte::Lire,
        Sorte::Publier,
        Sorte::Saisie,
        Sorte::Validation,
        Sorte::Condition,
        Sorte::Reunir,
        Sorte::Boucle,
        Sorte::SousFlux,
        Sorte::Resultat,
    ];

    /// Son nom dans le JSON.
    pub fn nom(self) -> String {
        json!(self).as_str().unwrap_or_default().to_string()
    }

    pub fn depuis(nom: &str) -> Option<Sorte> {
        serde_json::from_value(json!(nom)).ok()
    }

    /// Agit-elle hors du flux ? Elle ne se refait pas sans que l'humain le
    /// demande.
    pub fn a_un_effet(self) -> bool {
        matches!(
            self,
            Sorte::Agent | Sorte::Script | Sorte::Afficher | Sorte::Publier | Sorte::SousFlux
        )
    }

    /// Ses sorties, la principale d'abord.
    pub fn sorties(self) -> &'static [&'static str] {
        match self {
            Sorte::Depart | Sorte::Reunir => &[SORTIE],
            Sorte::Condition => &["oui", "non"],
            Sorte::Validation => &["accepte", "refuse", ERREUR],
            Sorte::Boucle => &["encore", "fini"],
            Sorte::Resultat => &[],
            _ => &[SORTIE, ERREUR],
        }
    }

    /// Les paramètres qu'elle comprend.
    pub fn parametres(self) -> &'static [&'static str] {
        match self {
            Sorte::Depart => &["champs", "declencheurs"],
            Sorte::Agent => &[
                "agent", "neuf", "copie", "role", "harness", "modele", "effort", "consigne",
                "champs", "delai", "essais",
            ],
            Sorte::Modele => &[
                "serveur", "harness", "modele", "effort", "consigne", "texte", "champs", "delai",
                "essais",
            ],
            Sorte::Script => &[
                "langage", "code", "crates", "entree", "dossier", "delai", "essais",
            ],
            Sorte::Afficher => &["element", "modele", "titre", "texte", "ajouter"],
            Sorte::Lire => &["element", "document", "fichier"],
            Sorte::Publier => &["sujet", "donnees", "portee"],
            Sorte::Saisie => &["texte", "champs", "carte", "delai"],
            Sorte::Validation => &["texte", "apercu", "carte", "delai"],
            Sorte::Condition => &["tests", "un_seul"],
            Sorte::Reunir => &[],
            Sorte::Boucle => &["tours", "liste", "tests", "un_seul"],
            Sorte::SousFlux => &["flux", "entree", "delai"],
            Sorte::Resultat => &["valeur", "refus"],
        }
    }
}

/// Le langage d'une étape « Script » compilée par Binome (docs/rust.md).
pub const RUST: &str = "rust";

/// La sortie principale d'une étape, et celle qu'elle prend si elle échoue.
pub const SORTIE: &str = "sortie";
pub const ERREUR: &str = "erreur";

#[derive(Debug, Clone, PartialEq)]
pub struct Noeud {
    pub id: String,
    pub sorte: Sorte,
    pub nom: String,
    pub x: f64,
    pub y: f64,
    pub params: Map<String, Value>,
}

impl Noeud {
    /// Un paramètre texte, sans espaces autour ; vide s'il manque.
    pub fn texte(&self, cle: &str) -> &str {
        self.params
            .get(cle)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
    }

    pub fn case(&self, cle: &str) -> bool {
        self.params.get(cle).and_then(Value::as_bool) == Some(true)
    }

    /// Un nombre entier, gardé entre les bornes de `entre`.
    pub fn entier(&self, cle: &str, defaut: u64, entre: std::ops::RangeInclusive<u64>) -> u64 {
        self.params
            .get(cle)
            .and_then(Value::as_f64)
            .map_or(defaut, |n| {
                (n.max(0.0) as u64).clamp(*entre.start(), *entre.end())
            })
    }

    pub fn liste(&self, cle: &str) -> &[Value] {
        self.params
            .get(cle)
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    }

    /// Les champs bien formés de `champs`.
    pub fn champs(&self) -> Vec<Champ> {
        self.liste("champs")
            .iter()
            .filter_map(|c| serde_json::from_value(c.clone()).ok())
            .collect()
    }

    /// Son nom dans les gabarits.
    pub fn slug(&self) -> String {
        identifiant(&self.nom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lien {
    pub id: String,
    pub de: String,
    pub sortie: String,
    pub vers: String,
}

/// Une valeur nommée : ce que le flux demande, un formulaire, la réponse
/// structurée d'un agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Champ {
    pub nom: String,
    #[serde(default, rename = "type")]
    pub sorte: Type,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub aide: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub facultatif: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choix: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Type {
    #[default]
    Texte,
    TexteLong,
    Nombre,
    Case,
    Choix,
    Liste,
    /// N'importe quelle valeur.
    Json,
}

impl Champ {
    fn schema(&self) -> Value {
        let mut s = match self.sorte {
            Type::Texte | Type::TexteLong => json!({ "type": "string" }),
            Type::Nombre => json!({ "type": "number" }),
            Type::Case => json!({ "type": "boolean" }),
            Type::Choix => json!({ "type": "string", "enum": self.choix }),
            Type::Liste => json!({ "type": "array" }),
            Type::Json => json!({}),
        };
        if !self.aide.is_empty() {
            s["description"] = json!(self.aide);
        }
        s
    }

    /// La valeur donnée, si elle convient. Un texte tapé dans un formulaire ou
    /// après une commande vaut un nombre, une case ou une liste.
    fn lire(&self, v: &Value) -> Result<Value, String> {
        let faux = |attendu: &str| Err(tr!("« {} » : il faut {attendu}.", self.nom));
        let texte = v.as_str().map(str::trim);
        match self.sorte {
            Type::Texte | Type::TexteLong => match v {
                Value::String(_) => Ok(v.clone()),
                Value::Number(_) | Value::Bool(_) => Ok(json!(v.to_string())),
                _ => faux(tr!("un texte")),
            },
            Type::Nombre => {
                let lu = texte.and_then(|t| t.replace(',', ".").parse::<f64>().ok());
                match lu.filter(|n| n.is_finite()) {
                    Some(n) if n.fract() == 0.0 && n.abs() < 1e15 => Ok(json!(n as i64)),
                    Some(n) => Ok(json!(n)),
                    None if v.is_number() => Ok(v.clone()),
                    None => faux(tr!("un nombre")),
                }
            }
            Type::Case => match (v, texte) {
                (Value::Bool(_), _) => Ok(v.clone()),
                (_, Some("oui" | "vrai" | "true")) => Ok(json!(true)),
                (_, Some("non" | "faux" | "false")) => Ok(json!(false)),
                _ => faux(tr!("vrai ou faux")),
            },
            Type::Choix => match texte.filter(|t| self.choix.iter().any(|c| c == t)) {
                Some(t) => Ok(json!(t)),
                None => faux(&tr!("un choix parmi {}", self.choix.join(", "))),
            },
            Type::Liste => match (v, texte) {
                (Value::Array(_), _) => Ok(v.clone()),
                (_, Some(t)) => Ok(json!(
                    t.lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .collect::<Vec<_>>()
                )),
                _ => faux(tr!("une liste")),
            },
            Type::Json => Ok(v.clone()),
        }
    }
}

/// Le schéma JSON d'un objet fait de ces champs.
pub fn schema(champs: &[Champ]) -> Value {
    let proprietes: Map<String, Value> =
        champs.iter().map(|c| (c.nom.clone(), c.schema())).collect();
    let requis: Vec<&str> = champs
        .iter()
        .filter(|c| !c.facultatif)
        .map(|c| c.nom.as_str())
        .collect();
    let mut s = json!({ "type": "object", "properties": proprietes });
    if !requis.is_empty() {
        s["required"] = json!(requis);
    }
    s
}

/// Lit les valeurs données selon `champs`. Ce qu'ils ne nomment pas est gardé ;
/// un champ facultatif sans valeur reste absent. Toutes les erreurs d'un coup.
pub fn lire_champs(champs: &[Champ], donnees: &Value) -> Result<Map<String, Value>, String> {
    let mut out = match donnees {
        Value::Object(o) => o.clone(),
        Value::Null => Map::new(),
        _ => return Err(tr!("Un objet JSON est attendu.").into()),
    };
    let mut erreurs = Vec::new();
    for c in champs {
        let donnee = out.remove(&c.nom).filter(|v| {
            let vide = v.as_str().is_some_and(|t| t.trim().is_empty());
            !(v.is_null() || vide)
        });
        match donnee.map(|v| c.lire(&v)) {
            Some(Ok(v)) => drop(out.insert(c.nom.clone(), v)),
            Some(Err(e)) => erreurs.push(e),
            None if c.facultatif => {}
            None => erreurs.push(tr!("« {} » manque.", c.nom)),
        }
    }
    if erreurs.is_empty() {
        Ok(out)
    } else {
        Err(erreurs.join(" "))
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Flux {
    pub nom: String,
    pub description: String,
    pub noeuds: Vec<Noeud>,
    pub liens: Vec<Lien>,
}

/// Largeur et hauteur d'une étape à l'écran.
pub const TAILLE: (f64, f64) = (220.0, 84.0);

const MAX_NOEUDS: usize = 200;

impl Flux {
    pub fn noeud(&self, id: &str) -> Option<&Noeud> {
        self.noeuds.iter().find(|n| n.id == id)
    }

    /// L'étape de ce nom, comme dans un gabarit.
    pub fn nomme(&self, nom: &str) -> Option<&Noeud> {
        let slug = identifiant(nom);
        self.noeuds.iter().find(|n| n.slug() == slug)
    }

    pub fn depart(&self) -> Option<&Noeud> {
        self.noeuds.iter().find(|n| n.sorte == Sorte::Depart)
    }

    /// Ce que le flux demande au lancement.
    pub fn entree(&self) -> Vec<Champ> {
        self.depart().map(Noeud::champs).unwrap_or_default()
    }

    /// Son nom dans une commande `/nom` et un outil `flux_nom`.
    pub fn slug(&self) -> String {
        identifiant(&self.nom)
    }

    pub fn arrivants<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Lien> {
        self.liens.iter().filter(move |l| l.vers == id)
    }

    pub fn partants<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Lien> {
        self.liens.iter().filter(move |l| l.de == id)
    }

    /// La forme JSON : lisible, sans identifiant interne.
    pub fn json(&self) -> Value {
        let nom = |id: &str| self.noeud(id).map(|n| n.nom.as_str());
        let noeuds: Vec<Value> = self
            .noeuds
            .iter()
            .map(|n| {
                json!({
                    "nom": n.nom, "sorte": n.sorte, "params": n.params,
                    "x": n.x.round(), "y": n.y.round(),
                })
            })
            .collect();
        let liens: Vec<Value> = self
            .liens
            .iter()
            .map(|l| json!({ "de": nom(&l.de), "sortie": l.sortie, "vers": nom(&l.vers) }))
            .collect();
        json!({ "nom": self.nom, "description": self.description, "noeuds": noeuds, "liens": liens })
    }

    /// La forme que garde une exécution : avec les identifiants.
    pub fn interne(&self) -> Value {
        let mut v = self.json();
        for (i, n) in self.noeuds.iter().enumerate() {
            v["noeuds"][i]["id"] = json!(n.id);
        }
        let liens = self.liens.iter();
        v["liens"] = liens
            .map(|l| json!({ "id": l.id, "de": l.de, "sortie": l.sortie, "vers": l.vers }))
            .collect();
        v
    }

    /// Lit la forme JSON. Refuse ce qui ne se comprend pas ; ce qui se comprend
    /// mais ne peut pas marcher est dit par [`crate::verifier::verifier`]. Sans
    /// position, les étapes sont rangées toutes seules.
    pub fn lire(v: &Value) -> Result<Flux, String> {
        let objet = v
            .as_object()
            .ok_or(tr!("Le flux doit être un objet JSON."))?;
        connus(
            objet,
            &["nom", "description", "noeuds", "liens"],
            tr!("du flux"),
        )?;
        let nom = texte(objet, "nom", tr!("du flux"))?;
        if identifiant(&nom).is_empty() {
            return Err(tr!("Donne un nom au flux (« nom »), avec au moins une lettre.").into());
        }
        let bruts = liste(objet, "noeuds")?;
        if bruts.len() > MAX_NOEUDS {
            return Err(tr!("Un flux a {MAX_NOEUDS} étapes au plus."));
        }
        let mut places = true;
        let mut noeuds = Vec::with_capacity(bruts.len());
        for (i, brut) in bruts.iter().enumerate() {
            let (n, place) = lire_noeud(brut, i + 1)?;
            places &= place;
            noeuds.push(n);
        }
        let mut flux = Flux {
            description: texte(objet, "description", tr!("du flux"))?,
            nom,
            noeuds,
            liens: Vec::new(),
        };
        for (i, brut) in liste(objet, "liens")?.iter().enumerate() {
            let lien = lire_lien(&flux, brut, i + 1)?;
            let double =
                |l: &Lien| (&l.de, &l.sortie, &l.vers) == (&lien.de, &lien.sortie, &lien.vers);
            if !flux.liens.iter().any(double) {
                flux.liens.push(lien);
            }
        }
        if !places {
            crate::disposition::ranger(&mut flux);
        }
        Ok(flux)
    }
}

fn connus(o: &Map<String, Value>, cles: &[&str], ou: &str) -> Result<(), String> {
    match o.keys().find(|c| !cles.contains(&c.as_str())) {
        Some(c) => Err(tr!(
            "Clé inconnue {ou} : « {c} ». Clés possibles : {}.",
            cles.join(", ")
        )),
        None => Ok(()),
    }
}

fn texte(o: &Map<String, Value>, cle: &str, ou: &str) -> Result<String, String> {
    match o.get(cle) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(t)) => Ok(t.trim().to_string()),
        Some(_) => Err(tr!("La clé « {cle} » {ou} doit être un texte.")),
    }
}

fn liste<'a>(o: &'a Map<String, Value>, cle: &str) -> Result<&'a [Value], String> {
    match o.get(cle) {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(l)) => Ok(l),
        Some(_) => Err(tr!("La clé « {cle} » du flux doit être une liste.")),
    }
}

/// L'étape, et si sa position est donnée.
fn lire_noeud(v: &Value, rang: usize) -> Result<(Noeud, bool), String> {
    let ou = tr!("de l'étape {rang}");
    let o = v
        .as_object()
        .ok_or_else(|| tr!("L'étape {rang} doit être un objet."))?;
    connus(o, &["id", "nom", "sorte", "params", "x", "y"], &ou)?;
    let sorte = texte(o, "sorte", &ou)?;
    let sorte = Sorte::depuis(&sorte).ok_or_else(|| {
        tr!(
            "Sorte inconnue {ou} : « {sorte} ». Sortes possibles : {}.",
            Sorte::TOUTES.map(Sorte::nom).join(", ")
        )
    })?;
    let params = match o.get("params") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(p)) => p.clone(),
        Some(_) => return Err(tr!("La clé « params » {ou} doit être un objet.")),
    };
    connus(&params, sorte.parametres(), &tr!("dans « params » {ou}"))?;
    let id = texte(o, "id", &ou)?;
    let place = |cle: &str| o.get(cle).and_then(Value::as_f64);
    Ok((
        Noeud {
            id: if id.is_empty() {
                binome_core::new_id()
            } else {
                id
            },
            sorte,
            nom: texte(o, "nom", &ou)?,
            x: place("x").unwrap_or_default(),
            y: place("y").unwrap_or_default(),
            params,
        },
        place("x").is_some() && place("y").is_some(),
    ))
}

fn lire_lien(flux: &Flux, v: &Value, rang: usize) -> Result<Lien, String> {
    let ou = tr!("du lien {rang}");
    let o = v
        .as_object()
        .ok_or_else(|| tr!("Le lien {rang} doit être un objet."))?;
    connus(o, &["id", "de", "sortie", "vers"], &ou)?;
    let bout = |cle: &str| {
        let nom = texte(o, cle, &ou)?;
        flux.noeud(&nom)
            .or_else(|| flux.nomme(&nom))
            .ok_or_else(|| tr!("Étape inconnue dans « {cle} » {ou} : « {nom} »."))
    };
    let (de, vers) = (bout("de")?, bout("vers")?);
    let mut sortie = texte(o, "sortie", &ou)?;
    let possibles = de.sorte.sorties();
    if sortie.is_empty()
        && let Some(premiere) = possibles.first()
    {
        sortie = premiere.to_string();
    }
    if !possibles.contains(&sortie.as_str()) {
        return Err(if possibles.is_empty() {
            tr!(
                "L'étape « {} » finit le flux : aucun lien n'en part.",
                de.nom
            )
        } else {
            tr!(
                "Sortie inconnue {ou} : « {sortie} ». Sorties de « {} » : {}.",
                de.nom,
                possibles.join(", ")
            )
        });
    }
    let id = texte(o, "id", &ou)?;
    Ok(Lien {
        id: if id.is_empty() {
            binome_core::new_id()
        } else {
            id
        },
        de: de.id.clone(),
        sortie,
        vers: vers.id.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn erreur(v: Value) -> String {
        Flux::lire(&v).unwrap_err()
    }

    #[test]
    fn every_kind_has_a_name_exits_and_parameters() {
        let noms: Vec<String> = Sorte::TOUTES.iter().map(|s| s.nom()).collect();
        assert_eq!(
            noms.join(" "),
            "depart agent modele script afficher lire publier saisie validation condition reunir boucle sous_flux resultat"
        );
        let effets = Sorte::TOUTES.into_iter().filter(|s| s.a_un_effet());
        assert_eq!(
            effets.map(Sorte::nom).collect::<Vec<_>>(),
            ["agent", "script", "afficher", "publier", "sous_flux"]
        );
        for s in Sorte::TOUTES {
            assert_eq!(Sorte::depuis(&s.nom()), Some(s));
            assert_eq!(s.sorties().is_empty(), s == Sorte::Resultat);
            assert_eq!(s.parametres().is_empty(), s == Sorte::Reunir);
        }
        assert_eq!(Sorte::depuis("lune"), None);
        assert_eq!(Sorte::Script.sorties(), ["sortie", "erreur"]);
        assert_eq!(Sorte::Validation.sorties(), ["accepte", "refuse", "erreur"]);
    }

    #[test]
    fn a_flow_is_read_by_names_and_written_back() {
        let v = json!({ "nom": " Tri ", "noeuds": [
                { "nom": "Départ", "sorte": "depart", "x": 1, "y": 2.4 },
                { "id": "abc", "nom": "Le juge", "sorte": "agent", "x": 3, "y": 4, "params": { "consigne": "x" } }],
            "liens": [{ "de": "depart", "vers": "abc" }, { "de": "Départ", "sortie": "sortie", "vers": "le juge" }] });
        let f = Flux::lire(&v).unwrap();
        assert_eq!(f.liens.len(), 1, "le même lien deux fois n'en fait qu'un");
        assert_eq!(f.liens[0].vers, "abc");
        assert_eq!(f.noeuds[0].id.len(), 12);
        assert_eq!(f.slug(), "tri");
        assert_eq!(
            f.json(),
            json!({ "nom": "Tri", "description": "",
                "noeuds": [
                    { "nom": "Départ", "sorte": "depart", "params": {}, "x": 1.0, "y": 2.0 },
                    { "nom": "Le juge", "sorte": "agent", "params": { "consigne": "x" }, "x": 3.0, "y": 4.0 }],
                "liens": [{ "de": "Départ", "sortie": "sortie", "vers": "Le juge" }] })
        );
        let relu = Flux::lire(&f.interne()).unwrap();
        assert_eq!((relu.noeuds.len(), &relu.liens), (2, &f.liens));
        assert_eq!(relu.noeuds[0].id, f.noeuds[0].id);
        assert_eq!(f.depart().unwrap().nom, "Départ");
        assert_eq!(f.partants("abc").count(), 0);
        assert_eq!(f.arrivants("abc").count(), 1);
    }

    #[test]
    fn steps_without_a_place_are_laid_out() {
        let x = |place: Value| {
            let mut b = json!({ "nom": "b", "sorte": "script" });
            b.as_object_mut()
                .unwrap()
                .extend(place.as_object().unwrap().clone());
            let f = Flux::lire(&json!({ "nom": "f", "liens": [{ "de": "a", "vers": "b" }],
                "noeuds": [{ "nom": "a", "sorte": "depart", "x": 7, "y": 7 }, b] }));
            f.unwrap().noeuds[1].x
        };
        assert_eq!(x(json!({ "x": 5, "y": 5 })), 5.0);
        assert_eq!(x(json!({ "x": 5 })), 300.0);
        assert_eq!(x(json!({ "y": 5 })), 300.0);
    }

    #[test]
    fn what_cannot_be_understood_is_explained() {
        let n = |n: Value| json!({ "nom": "f", "noeuds": [n] });
        let l = |l: Value| {
            json!({ "nom": "f", "liens": [l], "noeuds": [
                { "nom": "a", "sorte": "condition" }, { "nom": "z", "sorte": "resultat" }] })
        };
        for (v, dit) in [
            (json!([]), "Le flux doit être un objet JSON."),
            (
                json!({ "nom": "f", "x": 1 }),
                "Clé inconnue du flux : « x ». Clés possibles : nom, description, noeuds, liens.",
            ),
            (
                json!({ "nom": 3 }),
                "La clé « nom » du flux doit être un texte.",
            ),
            (json!({ "nom": "???" }), "Donne un nom au flux"),
            (
                json!({ "nom": "f", "noeuds": 3 }),
                "La clé « noeuds » du flux doit être une liste.",
            ),
            (n(json!(1)), "L'étape 1 doit être un objet."),
            (
                n(json!({ "sorte": "lune" })),
                "Sorte inconnue de l'étape 1 : « lune ». Sortes possibles : depart, agent",
            ),
            (
                n(json!({ "sorte": "agent", "params": 3 })),
                "La clé « params » de l'étape 1 doit être un objet.",
            ),
            (
                n(json!({ "sorte": "agent", "params": { "code": 1 } })),
                "Clé inconnue dans « params » de l'étape 1 : « code ».",
            ),
            (
                n(json!({ "sorte": "agent", "couleur": 1 })),
                "Clé inconnue de l'étape 1",
            ),
            (l(json!(1)), "Le lien 1 doit être un objet."),
            (
                l(json!({ "de": "a", "vers": "q" })),
                "Étape inconnue dans « vers » du lien 1 : « q ».",
            ),
            (
                l(json!({ "de": "a", "sortie": "sortie", "vers": "z" })),
                "Sortie inconnue du lien 1 : « sortie ». Sorties de « a » : oui, non.",
            ),
            (
                l(json!({ "de": "z", "vers": "a" })),
                "L'étape « z » finit le flux : aucun lien n'en part.",
            ),
            (
                l(json!({ "de": "a", "vers": "z", "x": 1 })),
                "Clé inconnue du lien 1",
            ),
        ] {
            let e = erreur(v);
            assert!(e.starts_with(dit), "{e}");
        }
        let beaucoup = |n: usize| {
            let etapes = vec![json!({ "sorte": "script", "x": 0, "y": 0 }); n];
            Flux::lire(&json!({ "nom": "f", "noeuds": etapes }))
        };
        assert!(beaucoup(MAX_NOEUDS).is_ok());
        assert_eq!(
            beaucoup(MAX_NOEUDS + 1).unwrap_err(),
            "Un flux a 200 étapes au plus."
        );
    }

    #[test]
    fn parameters_are_read_with_their_limits() {
        let f = Flux::lire(
            &json!({ "nom": "f", "noeuds": [{ "nom": "É t", "sorte": "agent",
            "params": { "consigne": " x ", "neuf": true, "delai": 5000, "essais": 0, "modele": 3,
                "champs": [{ "nom": "a" }, { "type": "texte" }] } }] }),
        )
        .unwrap();
        let n = &f.noeuds[0];
        assert_eq!(
            (n.texte("consigne"), n.texte("modele"), n.texte("effort")),
            ("x", "", "")
        );
        assert!(n.case("neuf") && !n.case("consigne") && !n.case("effort"));
        assert_eq!(n.entier("delai", 600, 1..=3600), 3600);
        assert_eq!(n.entier("essais", 1, 1..=5), 1);
        assert_eq!(n.entier("effort", 7, 1..=9), 7);
        assert_eq!(n.champs().len(), 1);
        assert_eq!((n.liste("champs").len(), n.liste("modele").len()), (2, 0));
        assert_eq!(n.slug(), "e-t");
        assert_eq!(f.entree(), []);
    }

    fn champs(v: Value) -> Vec<Champ> {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn fields_make_a_schema() {
        let c = champs(json!([
            { "nom": "a", "aide": "Quoi" }, { "nom": "b", "type": "nombre", "facultatif": true },
            { "nom": "c", "type": "choix", "choix": ["x", "y"] }, { "nom": "d", "type": "case" },
            { "nom": "e", "type": "liste" }, { "nom": "f", "type": "json" }, { "nom": "g", "type": "texte_long" }
        ]));
        assert_eq!(
            schema(&c),
            json!({ "type": "object",
                "properties": {
                    "a": { "type": "string", "description": "Quoi" }, "b": { "type": "number" },
                    "c": { "type": "string", "enum": ["x", "y"] }, "d": { "type": "boolean" },
                    "e": { "type": "array" }, "f": {}, "g": { "type": "string" } },
                "required": ["a", "c", "d", "e", "f", "g"] })
        );
        assert_eq!(
            schema(&c[1..2]),
            json!({ "type": "object", "properties": { "b": { "type": "number" } } })
        );
    }

    #[test]
    fn given_values_become_what_the_fields_want() {
        let c = champs(json!([
            { "nom": "t" }, { "nom": "n", "type": "nombre" }, { "nom": "o", "type": "case" },
            { "nom": "c", "type": "choix", "choix": ["x", "y"] }, { "nom": "l", "type": "liste" },
            { "nom": "j", "type": "json" }, { "nom": "f", "facultatif": true }
        ]));
        let lu = lire_champs(
            &c,
            &json!({ "t": 3, "n": " 2,5 ", "o": "oui", "c": " y ", "l": "a\n\n b ", "j": { "k": 1 }, "f": " ", "plus": 1 }),
        );
        assert_eq!(
            Value::Object(lu.unwrap()),
            json!({ "t": "3", "n": 2.5, "o": true, "c": "y", "l": ["a", "b"], "j": { "k": 1 }, "plus": 1 })
        );
        let lu = lire_champs(
            &c,
            &json!({ "t": " a", "n": "4", "o": false, "c": "x", "l": [1], "j": 0 }),
        );
        assert_eq!(
            Value::Object(lu.unwrap()),
            json!({ "t": " a", "n": 4, "o": false, "c": "x", "l": [1], "j": 0 })
        );
        assert_eq!(lire_champs(&c[1..2], &json!({ "n": 7 })).unwrap()["n"], 7);
        assert_eq!(
            lire_champs(&c[2..3], &json!({ "o": "non" })).unwrap()["o"],
            false
        );
    }

    #[test]
    fn every_wrong_value_is_said_at_once() {
        let c = champs(json!([
            { "nom": "t" }, { "nom": "n", "type": "nombre" }, { "nom": "o", "type": "case" },
            { "nom": "c", "type": "choix", "choix": ["x", "y"] }, { "nom": "l", "type": "liste" }, { "nom": "m" }
        ]));
        assert_eq!(
            lire_champs(
                &c,
                &json!({ "t": [], "n": "sept", "o": 3, "c": "z", "l": 3 })
            )
            .unwrap_err(),
            "« t » : il faut un texte. « n » : il faut un nombre. « o » : il faut vrai ou faux. « c » : il faut un choix parmi x, y. « l » : il faut une liste. « m » manque."
        );
        assert!(lire_champs(&c[1..2], &json!({ "n": "inf" })).is_err());
        assert_eq!(
            lire_champs(&c, &json!(3)).unwrap_err(),
            "Un objet JSON est attendu."
        );
        assert!(lire_champs(&[], &Value::Null).unwrap().is_empty());
    }

    #[test]
    fn a_step_that_cannot_fail_has_one_exit() {
        assert_eq!(Sorte::Depart.sorties(), [SORTIE]);
        assert_eq!(Sorte::Reunir.sorties(), [SORTIE]);
        assert_eq!(Sorte::Agent.sorties(), [SORTIE, ERREUR]);
    }

    #[test]
    fn a_whole_number_stays_whole_while_it_is_exact() {
        let lire = |t: &str| {
            let c: Champ = serde_json::from_value(json!({ "nom": "n", "type": "nombre" })).unwrap();
            c.lire(&json!(t)).unwrap()
        };
        assert_eq!(lire("999999999999999"), json!(999_999_999_999_999_i64));
        assert_eq!(lire("1000000000000000"), json!(1e15));
    }
}
