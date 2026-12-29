//! Le bus d'événements entre cartes (voir `docs/cartes.md`, § 12) : les
//! sujets du manifeste et leurs schémas JSON, la portée d'un événement, le
//! routage vers les cartes qui écoutent, la limite de débit, la dernière
//! valeur de chaque sujet et l'historique récent. Tout est calculé ici ; le
//! moteur ne fait que le brancher sur le WebSocket, le journal et les outils.

use std::collections::{BTreeMap, HashMap, VecDeque};

use binome_langue::tr;
use loro::{LoroDoc, ValueOrContainer};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::cartes::{self, Carte};
use crate::schema;

mod echanges;

pub use echanges::{TypeEchange, conseils, guide, schema_du_type, types};

/// Longueur maximale d'un nom de sujet, en caractères.
pub const MAX_SUJET: usize = 200;
/// Au plus 50 sujets dans `publie` et dans `ecoute`.
pub const MAX_SUJETS: usize = 50;
/// Taille maximale d'une donnée, une fois en JSON.
pub const MAX_DONNEES: usize = 64 * 1024;
/// Les 1000 derniers événements du projet sont gardés pour les agents.
pub const MAX_HISTORIQUE: usize = 1000;
/// La fenêtre de la limite de débit, en millisecondes.
const FENETRE_MS: u64 = 1000;

/// Un sujet que déclare le manifeste d'une carte, avec son schéma facultatif :
/// un schéma JSON, ou le nom d'un type d'échange (voir [`types`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sujet {
    pub nom: String,
    pub schema: Option<Value>,
}

/// Vérifie le nom d'un sujet : rogné, de 1 à 200 caractères, sans espace ni
/// caractère de contrôle (`projet/brochage`, `curseur.valeur`…).
pub fn verifier_sujet(brut: &str) -> Result<String, String> {
    let nom = brut.trim();
    if nom.is_empty() {
        return Err(tr!("Un sujet ne peut pas être vide.").into());
    }
    if nom.chars().count() > MAX_SUJET {
        return Err(tr!(
            "Un sujet fait de 1 à {MAX_SUJET} caractères : « {nom} »."
        ));
    }
    if nom.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(tr!(
            "Un sujet s'écrit sans espace : « {nom} » (par exemple projet/brochage)."
        ));
    }
    Ok(nom.to_string())
}

/// Lit `publie` ou `ecoute` d'un manifeste : une liste de sujets, ou un objet
/// sujet → type d'échange ou schéma JSON (`null` ou `true` : pas de schéma).
pub fn lire_sujets(cle: &str, v: &Value) -> Result<Vec<Sujet>, String> {
    let brutes: Vec<(&str, Option<&Value>)> = match v {
        Value::Array(liste) => liste
            .iter()
            .map(|s| s.as_str().map(|s| (s, None)))
            .collect::<Option<_>>()
            .ok_or_else(|| forme(cle))?,
        Value::Object(o) => o
            .iter()
            .map(|(s, schema)| (s.as_str(), Some(schema)))
            .collect(),
        _ => return Err(forme(cle)),
    };
    let mut out: Vec<Sujet> = Vec::new();
    for (brut, schema) in brutes {
        let nom = verifier_sujet(brut).map_err(|e| format!("manifeste.{cle} : {e}"))?;
        let schema = match schema {
            None | Some(Value::Null | Value::Bool(true)) => None,
            Some(s) => {
                compiler(s).map_err(|e| {
                    tr!("manifeste.{cle} : le schéma de « {nom} » est invalide : {e}")
                })?;
                Some(s.clone())
            }
        };
        if !out.iter().any(|o| o.nom == nom) {
            out.push(Sujet { nom, schema });
        }
    }
    if out.len() > MAX_SUJETS {
        return Err(tr!("manifeste.{cle} : {MAX_SUJETS} sujets au plus."));
    }
    Ok(out)
}

fn forme(cle: &str) -> String {
    tr!(
        "manifeste.{cle} doit être une liste de sujets, ou un objet sujet → type d'échange ou schéma JSON."
    )
}

/// Les sujets en JSON : une liste sans schéma, sinon un objet sujet → schéma
/// (`null` pour un sujet sans schéma).
pub fn sujets_json(liste: &[Sujet]) -> Value {
    if liste.iter().all(|s| s.schema.is_none()) {
        return json!(liste.iter().map(|s| &s.nom).collect::<Vec<_>>());
    }
    let o: serde_json::Map<String, Value> = liste
        .iter()
        .map(|s| (s.nom.clone(), s.schema.clone().unwrap_or(Value::Null)))
        .collect();
    Value::Object(o)
}

/// Prépare un schéma JSON (brouillon 2020-12 par défaut, ou celui de
/// `$schema`) ; un texte nomme un type d'échange. Aucune référence externe
/// n'est suivie : ni réseau, ni fichier.
pub fn compiler(schema: &Value) -> Result<jsonschema::Validator, String> {
    let schema = match schema.as_str() {
        Some(nom) => schema_du_type(nom)?,
        None => schema,
    };
    jsonschema::validator_for(schema).map_err(|e| e.to_string())
}

/// La donnée respecte-t-elle le schéma ? Sinon, la première faute, en
/// français : « à /valeur : doit être de type number ».
pub fn valider(schema: &Value, donnees: &Value) -> Result<(), String> {
    let validateur = compiler(schema)?;
    match validateur.iter_errors(donnees).next() {
        None => Ok(()),
        Some(e) => {
            let lieu = e.instance_path().as_str();
            let lieu = if lieu.is_empty() {
                tr!("la racine")
            } else {
                lieu
            };
            Err(format!("à {lieu} : {}", faute(e.kind())))
        }
    }
}

/// Une faute de schéma en mots ; les mots-clés rares gardent leur nom.
fn faute(kind: &jsonschema::error::ValidationErrorKind) -> String {
    use jsonschema::error::{TypeKind, ValidationErrorKind as K};
    match kind {
        K::Type { kind } => match kind {
            TypeKind::Single(t) => tr!("doit être de type {t}"),
            TypeKind::Multiple(ts) => {
                let noms: Vec<String> = ts.iter().map(|t| t.to_string()).collect();
                tr!("doit être de type {}", noms.join(" ou "))
            }
        },
        K::Required { property } => tr!("la clé {property} manque"),
        K::Minimum { limit } => tr!("doit valoir au moins {limit}"),
        K::Maximum { limit } => tr!("doit valoir au plus {limit}"),
        K::MinLength { limit } => tr!("doit faire au moins {limit} caractères"),
        K::MaxLength { limit } => tr!("doit faire au plus {limit} caractères"),
        K::Enum { options } => tr!("doit être une de ces valeurs : {options}"),
        K::Constant { expected_value } => tr!("doit valoir {expected_value}"),
        K::AdditionalProperties { unexpected } => {
            tr!("clés en trop : {}", unexpected.join(", "))
        }
        autre => tr!("la règle « {} » n'est pas respectée", autre.keyword()),
    }
}

/// La portée d'un événement : le canevas de la carte (par défaut), tout le
/// projet, ou un canevas précis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Portee {
    Canevas,
    Projet,
    Id(String),
}

impl Portee {
    /// `None`, vide ou `canevas` : le canevas de la carte ; `projet` : tout
    /// le projet ; sinon l'id d'un canevas.
    pub fn lire(brute: Option<&str>) -> Portee {
        match brute.map(str::trim) {
            None | Some("" | "canevas") => Portee::Canevas,
            Some("projet") => Portee::Projet,
            Some(id) => Portee::Id(id.to_string()),
        }
    }

    /// La portée d'un événement d'une carte : celle qu'elle donne, sinon tout
    /// le projet pour un sujet `projet/…`.
    pub fn de_carte(brute: Option<&str>, sujet: &str) -> Portee {
        let donnee = brute.is_some_and(|b| !b.trim().is_empty());
        if !donnee && sujet.starts_with("projet/") {
            return Portee::Projet;
        }
        Portee::lire(brute)
    }

    pub fn nom(&self) -> &str {
        match self {
            Portee::Canevas => "canevas",
            Portee::Projet => "projet",
            Portee::Id(id) => id,
        }
    }
}

/// Qui a publié un événement : une carte (`carte:{id}`), un agent (son id).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub id: String,
    pub nom: String,
}

/// Un événement du bus.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evenement {
    pub sujet: String,
    pub donnees: Value,
    pub de: Source,
    /// La portée demandée : `canevas`, `projet` ou un id de canevas.
    pub portee: String,
    /// Le canevas atteint ; absent : tout le projet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canevas: Option<String>,
    /// Millisecondes depuis 1970, strictement croissantes dans un projet.
    pub horodatage: u64,
    /// Une question (`binome.appeler`) : elle attend une réponse et ne devient
    /// pas la dernière valeur du sujet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub appel: bool,
}

impl Evenement {
    /// L'événement atteint-il ce canevas ?
    pub fn atteint(&self, canevas: &str) -> bool {
        self.canevas.as_deref().is_none_or(|c| c == canevas)
    }
}

/// Toutes les cartes du projet, triées par id.
pub fn cartes_du_projet(doc: &LoroDoc) -> Vec<Carte> {
    let mut ids = Vec::new();
    doc.get_map(schema::ELEMENTS).for_each(|id, v| {
        if let ValueOrContainer::Container(_) = v {
            ids.push(id.to_string());
        }
    });
    ids.sort();
    ids.iter()
        .filter_map(|id| cartes::lire(doc, id).ok())
        .collect()
}

/// Le sujet déclaré par une liste du manifeste.
fn declare<'a>(liste: &'a [Sujet], sujet: &str) -> Option<&'a Sujet> {
    liste.iter().find(|s| s.nom == sujet)
}

/// Les cartes qui reçoivent un événement de ce sujet vers ce canevas
/// (`None` : tout le projet) : celles qui l'écoutent et que la portée atteint.
pub fn destinataires<'a>(
    cartes: &'a [Carte],
    sujet: &str,
    canevas: Option<&str>,
) -> Vec<&'a Carte> {
    cartes
        .iter()
        .filter(|c| canevas.is_none_or(|v| c.element.canvas == v))
        .filter(|c| declare(&c.manifeste.ecoute, sujet).is_some())
        .collect()
}

/// Vérifie une donnée contre les schémas du sujet : celui que la carte qui
/// publie déclare dans `publie`, et ceux des cartes qui la reçoivent
/// (`ecoute`). La première faute refuse l'événement, avec la carte en cause.
pub fn verifier_donnees(
    cartes: &[Carte],
    sujet: &str,
    canevas: Option<&str>,
    publieur: Option<&Carte>,
    donnees: &Value,
) -> Result<(), String> {
    let taille = serde_json::to_vec(donnees).map_or(usize::MAX, |v| v.len());
    if taille > MAX_DONNEES {
        return Err(tr!(
            "La donnée de « {sujet} » dépasse 64 Kio une fois en JSON."
        ));
    }
    let schemas = publieur
        .and_then(|p| declare(&p.manifeste.publie, sujet).map(|s| (p, "publie", s)))
        .into_iter()
        .chain(
            destinataires(cartes, sujet, canevas)
                .into_iter()
                .filter_map(|c| declare(&c.manifeste.ecoute, sujet).map(|s| (c, "ecoute", s))),
        );
    for (carte, liste, s) in schemas {
        if let Some(schema) = &s.schema {
            valider(schema, donnees).map_err(|e| {
                tr!(
                    "Donnée refusée pour « {sujet} » : elle ne respecte pas le schéma de la carte « {} » ({}, manifeste.{liste}) {e}.",
                    carte.element.text.trim(),
                    carte.element.id
                )
            })?;
        }
    }
    Ok(())
}

/// L'état du bus d'un projet : dernières valeurs, historique récent, horloge
/// et limite de débit.
#[derive(Debug, Default)]
pub struct Bus {
    /// La dernière valeur de chaque sujet, par canevas atteint (`None` :
    /// tout le projet).
    dernieres: BTreeMap<(String, Option<String>), Evenement>,
    historique: VecDeque<Evenement>,
    horloge: u64,
    debit: HashMap<String, VecDeque<u64>>,
}

impl Bus {
    /// Un bus qui repart des dernières valeurs gardées (après un redémarrage).
    pub fn charger(dernieres: impl IntoIterator<Item = Evenement>) -> Bus {
        let mut bus = Bus::default();
        let mut liste: Vec<Evenement> = dernieres.into_iter().collect();
        liste.sort_by_key(|e| e.horodatage);
        for e in liste {
            bus.ranger(e);
        }
        bus
    }

    /// L'horodatage d'un nouvel événement : maintenant, ou juste après le
    /// précédent (deux événements n'ont jamais le même).
    pub fn horodatage(&mut self, maintenant_ms: u64) -> u64 {
        self.horloge = maintenant_ms.max(self.horloge + 1);
        self.horloge
    }

    /// Le dernier horodatage donné (0 : aucun).
    pub fn horloge(&self) -> u64 {
        self.horloge
    }

    /// Un événement de plus pour `cle` (une carte, un agent) est-il permis
    /// maintenant, à `max` par seconde ? Il compte si oui.
    pub fn permis(&mut self, cle: &str, maintenant_ms: u64, max: u32) -> bool {
        let liste = self.debit.entry(cle.to_string()).or_default();
        while liste
            .front()
            .is_some_and(|t| maintenant_ms.saturating_sub(*t) >= FENETRE_MS)
        {
            liste.pop_front();
        }
        if liste.len() >= max as usize {
            return false;
        }
        liste.push_back(maintenant_ms);
        true
    }

    /// Range un événement : dernière valeur de son sujet (sauf une question)
    /// et historique.
    pub fn ranger(&mut self, e: Evenement) {
        self.horloge = self.horloge.max(e.horodatage);
        if !e.appel {
            self.dernieres
                .insert((e.sujet.clone(), e.canevas.clone()), e.clone());
        }
        self.historique.push_back(e);
        if self.historique.len() > MAX_HISTORIQUE {
            self.historique.pop_front();
        }
    }

    /// La dernière valeur d'un sujet qu'une carte de ce canevas peut voir :
    /// la plus récente des événements vers ce canevas et vers tout le projet.
    pub fn derniere(&self, sujet: &str, canevas: &str) -> Option<&Evenement> {
        [None, Some(canevas.to_string())]
            .into_iter()
            .filter_map(|c| self.dernieres.get(&(sujet.to_string(), c)))
            .max_by_key(|e| e.horodatage)
    }

    /// Les `nombre` derniers événements d'un sujet qu'une carte de ce canevas
    /// peut voir, sans les questions, le plus ancien d'abord.
    pub fn passes(&self, sujet: &str, canevas: &str, nombre: usize) -> Vec<&Evenement> {
        let mut choisis: Vec<&Evenement> = self
            .historique
            .iter()
            .rev()
            .filter(|e| e.sujet == sujet && !e.appel && e.atteint(canevas))
            .take(nombre)
            .collect();
        choisis.reverse();
        choisis
    }

    /// Toutes les dernières valeurs, par sujet puis canevas.
    pub fn dernieres(&self) -> impl Iterator<Item = &Evenement> {
        self.dernieres.values()
    }

    /// Les `nombre` derniers événements (d'un sujet, après un horodatage),
    /// le plus ancien d'abord.
    pub fn lire(&self, sujet: Option<&str>, depuis: Option<u64>, nombre: usize) -> Vec<&Evenement> {
        let choisis: Vec<&Evenement> = self
            .historique
            .iter()
            .filter(|e| sujet.is_none_or(|s| e.sujet == s))
            .filter(|e| depuis.is_none_or(|d| e.horodatage > d))
            .collect();
        let debut = choisis.len().saturating_sub(nombre);
        choisis[debut..].to_vec()
    }
}

#[cfg(test)]
mod tests;
