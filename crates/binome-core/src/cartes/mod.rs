//! Les cartes HTML/JS (voir `docs/cartes.md`) : manifeste, origines du
//! réseau, droits réseau hérités des canevas, CSP de la page. Le code des
//! remplacements ciblés, l'heuristique des couleurs écrites en dur, la page
//! servie et les opérations sur le document sont dans les sous-modules.

mod backend;
mod couleurs;
mod doc;
mod page;
mod remplacements;
mod textes;
mod tunnels;

use binome_langue::tr;
use std::collections::HashSet;

use loro::{LoroDoc, LoroValue, ValueOrContainer};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::bus::{self, Sujet};
use crate::fichiers::{self, Chemin, Motif};
use crate::recettes;
use crate::schema;

pub use backend::{AccesProjet, Backend, ECRAN, Programme};
pub use couleurs::couleurs_en_dur;
pub use doc::{Carte, creer, ecrire_etat, ecrire_valeur, editer, lire, remettre, texte};
pub use page::{Page, page};
pub use remplacements::{Edition, Remplacement, lire_remplacements, planifier};
pub use textes::{Textes, resumer as resumer_textes};
pub use tunnels::{Groupe, Mode, Tunnel};

/// Taille par défaut d'une carte.
pub const LARGEUR: f64 = 360.0;
pub const HAUTEUR: f64 = 240.0;

/// Un des textes du code d'une carte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Champ {
    Html,
    Css,
    Js,
    /// Le module Rust de la carte, compilé en WASM (docs/rust.md). La plupart
    /// n'en ont pas : son texte n'est créé que s'il sert.
    Rust,
    /// Le programme de son back-end (docs/back-end.md), de même facultatif.
    Backend,
}

impl Champ {
    pub const TOUS: [Champ; 5] = [
        Champ::Html,
        Champ::Css,
        Champ::Js,
        Champ::Rust,
        Champ::Backend,
    ];

    /// Le nom du champ, qui est aussi sa clé dans le document.
    pub fn nom(self) -> &'static str {
        match self {
            Champ::Html => "html",
            Champ::Css => "css",
            Champ::Js => "js",
            Champ::Rust => "rust",
            Champ::Backend => "backend",
        }
    }

    /// Son texte n'existe dans le document que s'il sert.
    pub fn facultatif(self) -> bool {
        matches!(self, Champ::Rust | Champ::Backend)
    }

    pub fn depuis(nom: &str) -> Option<Champ> {
        Champ::TOUS.into_iter().find(|c| c.nom() == nom)
    }
}

/// Le code d'une carte.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Code {
    pub html: String,
    pub css: String,
    pub js: String,
    pub rust: String,
    pub backend: String,
}

impl Code {
    pub fn champ(&self, champ: Champ) -> &str {
        match champ {
            Champ::Html => &self.html,
            Champ::Css => &self.css,
            Champ::Js => &self.js,
            Champ::Rust => &self.rust,
            Champ::Backend => &self.backend,
        }
    }

    pub fn champ_mut(&mut self, champ: Champ) -> &mut String {
        match champ {
            Champ::Html => &mut self.html,
            Champ::Css => &mut self.css,
            Champ::Js => &mut self.js,
            Champ::Rust => &mut self.rust,
            Champ::Backend => &mut self.backend,
        }
    }
}

/// Les bibliothèques locales : nom dans le manifeste, fichier servi dans
/// `/bibliotheques/`.
pub const BIBLIOTHEQUES: [(&str, &str); 8] = [
    ("chart.js", "chart.js"),
    ("d3", "d3.js"),
    ("mermaid", "mermaid.js"),
    ("donnees", "donnees.js"),
    ("apprendre", "apprendre.js"),
    ("plan", "plan.js"),
    ("trois", "trois.js"),
    (OUVRIER, "occt.js"),
];

/// La bibliothèque qui travaille dans un ouvrier (Worker) : la seule qui en
/// ouvre le droit à sa carte, voir [`csp`].
const OUVRIER: &str = "occt";

/// Ce que l'ouvrier d'`occt` va chercher lui-même : la page ne les charge pas.
pub const FICHIERS_DE_L_OUVRIER: [&str; 2] = ["occt-import-js.js", "occt-import-js.wasm"];

/// Le fichier servi d'une bibliothèque connue.
pub fn fichier_bibliotheque(nom: &str) -> Option<&'static str> {
    BIBLIOTHEQUES
        .iter()
        .find(|(n, _)| *n == nom)
        .map(|(_, fichier)| *fichier)
}

/// Au plus 100 ids dans `lit` et dans `modifie`.
const MAX_IDS: usize = 100;
/// Au plus 20 origines dans `reseau`.
const MAX_ORIGINES: usize = 20;

/// Ce qu'une carte demande : les éléments qu'elle lit ou modifie, les
/// origines du réseau, les bibliothèques locales.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Manifest {
    pub lit: Vec<String>,
    pub modifie: Vec<String>,
    pub reseau: Vec<String>,
    pub bibliotheques: Vec<String>,
    /// Les crates que prend son module Rust, parmi celles des réglages.
    pub crates: Vec<String>,
    /// Les sujets du bus que la carte publie et ceux qu'elle écoute.
    pub publie: Vec<Sujet>,
    pub ecoute: Vec<Sujet>,
    /// Ses tunnels, vers son back-end et d'autres cartes (`docs/back-end.md`).
    pub tunnels: Vec<Tunnel>,
    /// Les motifs des fichiers que la carte lit, et de ceux qu'elle écrit
    /// (écrire permet de lire), voir `docs/cartes.md` § 14.
    pub fichiers: Vec<Motif>,
    pub fichiers_ecrits: Vec<Motif>,
    /// La recette dont la carte montre l'application (`docs/apercu.md`) :
    /// l'interface la dessine alors elle-même, son code ne sert pas.
    pub apercu: Option<String>,
    /// La carte montre le navigateur des agents (`docs/navigateur.md`).
    pub navigateur: bool,
    /// La carte montre le code du projet et ses versions (`docs/code.md`).
    pub code: bool,
    /// La carte est un terminal, que seul l'humain ouvre (`docs/terminal.md`).
    pub terminal: bool,
    /// La carte montre un fichier du projet, celui de son paramètre
    /// `chemin` (`docs/fichier.md`).
    pub fichier: bool,
    /// La carte cherche dans le projet et montre sa mémoire
    /// (`docs/connaissances.md`).
    pub connaissances: bool,
    /// La carte tient les méthodes du projet (`docs/methodes.md`).
    pub methodes: bool,
    /// La carte pose une question au web et garde la réponse
    /// (`docs/recherche.md`).
    pub recherche: bool,
    /// La carte montre ce que valent les tests (`docs/qualite.md`).
    pub qualite: bool,
    /// L'interface y dessine l'équipe : agents, coûts, abonnements (voir
    /// `docs/couts.md`).
    pub equipe: bool,
    /// L'interface y dessine un tournoi entre modèles (voir `docs/tournoi.md`).
    pub tournoi: bool,
    /// La carte est une feuille où dessiner (`docs/reperes.md` § 6).
    pub croquis: bool,
    /// L'interface y dessine une image à créer ou à retoucher (`docs/images.md`).
    pub image: bool,
    /// La carte écrit dans la mémoire du projet (`docs/cartes.md` § 6).
    pub memoire: bool,
    /// Les flux de travail que la carte peut lancer, par leur nom
    /// (`docs/flux.md`).
    pub flux: Vec<String>,
    /// La carte montre les flux du projet et leur éditeur.
    pub editeur_flux: bool,
    /// Le programme de la carte, dans son conteneur (`docs/back-end.md`).
    pub backend: Option<Backend>,
    /// La carte pose la question d'une étape : l'exécution et l'étape.
    pub demande_flux: Option<(String, String)>,
    /// Les textes de la carte dans d'autres langues.
    pub textes: Textes,
    /// Le plugin dont la carte joint les fichiers (`docs/plugins.md` § 3).
    pub plugin: Option<String>,
}

impl Manifest {
    /// Lit et normalise un manifeste (`null` : vide).
    pub fn lire(v: &Value) -> Result<Manifest, String> {
        let objet = match v {
            Value::Null => return Ok(Manifest::default()),
            Value::Object(o) => o,
            _ => return Err(tr!("Le manifeste doit être un objet JSON.").into()),
        };
        let mut m = Manifest::default();
        for (cle, valeur) in objet {
            match cle.as_str() {
                "lit" => m.lit = ids(cle, valeur)?,
                "modifie" => m.modifie = ids(cle, valeur)?,
                "reseau" => m.reseau = origines(valeur)?,
                "bibliotheques" => m.bibliotheques = bibliotheques(valeur)?,
                "crates" => m.crates = textes(cle, valeur)?,
                "publie" => m.publie = bus::lire_sujets(cle, valeur)?,
                "ecoute" => m.ecoute = bus::lire_sujets(cle, valeur)?,
                "tunnels" => m.tunnels = tunnels::lire(valeur)?,
                "fichiers" => m.fichiers = fichiers::lire_motifs(cle, valeur)?,
                "fichiersEcrits" => m.fichiers_ecrits = fichiers::lire_motifs(cle, valeur)?,
                "apercu" => m.apercu = Some(recette(valeur)?),
                "navigateur" => {
                    m.navigateur = valeur
                        .as_bool()
                        .ok_or(tr!("manifeste.navigateur vaut true ou false."))?;
                }
                "code" => {
                    m.code = valeur
                        .as_bool()
                        .ok_or(tr!("manifeste.code vaut true ou false."))?;
                }
                "terminal" => {
                    m.terminal = valeur
                        .as_bool()
                        .ok_or(tr!("manifeste.terminal vaut true ou false."))?;
                }
                "fichier" => {
                    m.fichier = valeur
                        .as_bool()
                        .ok_or(tr!("manifeste.fichier vaut true ou false."))?;
                }
                "connaissances" => {
                    m.connaissances = valeur
                        .as_bool()
                        .ok_or(tr!("manifeste.connaissances vaut true ou false."))?;
                }
                "methodes" => {
                    m.methodes = valeur
                        .as_bool()
                        .ok_or(tr!("manifeste.methodes vaut true ou false."))?;
                }
                "recherche" => {
                    m.recherche = valeur
                        .as_bool()
                        .ok_or(tr!("manifeste.recherche vaut true ou false."))?;
                }
                "qualite" => {
                    m.qualite = valeur
                        .as_bool()
                        .ok_or(tr!("manifeste.qualite vaut true ou false."))?;
                }
                "equipe" => {
                    m.equipe = valeur
                        .as_bool()
                        .ok_or(tr!("manifeste.equipe vaut true ou false."))?;
                }
                "tournoi" => {
                    m.tournoi = valeur
                        .as_bool()
                        .ok_or(tr!("manifeste.tournoi vaut true ou false."))?;
                }
                "croquis" => {
                    m.croquis = valeur
                        .as_bool()
                        .ok_or(tr!("manifeste.croquis vaut true ou false."))?;
                }
                "image" => {
                    m.image = valeur
                        .as_bool()
                        .ok_or(tr!("manifeste.image vaut true ou false."))?;
                }
                "memoire" => {
                    m.memoire = valeur
                        .as_bool()
                        .ok_or(tr!("manifeste.memoire vaut true ou false."))?;
                }
                "flux" => m.flux = textes(cle, valeur)?,
                "editeurFlux" => {
                    m.editeur_flux = valeur
                        .as_bool()
                        .ok_or(tr!("manifeste.editeurFlux vaut true ou false."))?;
                }
                "backend" => m.backend = Some(Backend::lire(valeur)?),
                "demandeFlux" => {
                    let lire = |c: &str| Some(valeur.get(c)?.as_str()?.to_string());
                    let deux = lire("execution").zip(lire("etape"));
                    m.demande_flux =
                        Some(deux.ok_or(tr!("manifeste.demandeFlux nomme execution et etape."))?);
                }
                "textes" => m.textes = textes::lire(valeur)?,
                "plugin" => {
                    let nom = valeur.as_str().filter(|n| crate::plugins::est_nom(n));
                    m.plugin = Some(nom.ok_or(tr!("manifeste.plugin nomme un plugin."))?.into());
                }
                autre => {
                    return Err(tr!(
                        "Clé inconnue dans le manifeste : « {autre} ». Clés possibles : lit, modifie, reseau, bibliotheques, crates, publie, ecoute, tunnels, fichiers, fichiersEcrits, apercu, navigateur, code, terminal, fichier, connaissances, methodes, recherche, qualite, equipe, tournoi, croquis, image, memoire, flux, editeurFlux, textes, backend."
                    ));
                }
            }
        }
        if m.est_hublot() && m.tunnel(ECRAN).is_none_or(|t| t.mode != Mode::Complet) {
            return Err(
                tr!("Un bureau Hublot demande son tunnel : ajoute \"tunnels\": {{ \"ecran\": \"complet\" }} au manifeste.")
                    .into(),
            );
        }
        Ok(m)
    }

    /// La carte est un bureau (`docs/hublot.md`).
    pub fn est_hublot(&self) -> bool {
        self.backend.as_ref().is_some_and(Backend::est_hublot)
    }

    /// Le manifeste en JSON, sans les listes vides.
    pub fn json(&self) -> Value {
        let mut o = serde_json::Map::new();
        for (cle, liste) in [
            ("lit", &self.lit),
            ("modifie", &self.modifie),
            ("reseau", &self.reseau),
            ("bibliotheques", &self.bibliotheques),
            ("crates", &self.crates),
            ("flux", &self.flux),
        ] {
            if !liste.is_empty() {
                o.insert(cle.into(), json!(liste));
            }
        }
        for (cle, liste) in [("publie", &self.publie), ("ecoute", &self.ecoute)] {
            if !liste.is_empty() {
                o.insert(cle.into(), bus::sujets_json(liste));
            }
        }
        if !self.tunnels.is_empty() {
            o.insert("tunnels".into(), tunnels::json(&self.tunnels));
        }
        for (cle, liste) in [
            ("fichiers", &self.fichiers),
            ("fichiersEcrits", &self.fichiers_ecrits),
        ] {
            if !liste.is_empty() {
                let textes: Vec<&str> = liste.iter().map(Motif::texte).collect();
                o.insert(cle.into(), json!(textes));
            }
        }
        if let Some(recette) = &self.apercu {
            o.insert("apercu".into(), json!(recette));
        }
        if self.navigateur {
            o.insert("navigateur".into(), json!(true));
        }
        if self.code {
            o.insert("code".into(), json!(true));
        }
        if self.terminal {
            o.insert("terminal".into(), json!(true));
        }
        if self.fichier {
            o.insert("fichier".into(), json!(true));
        }
        if self.connaissances {
            o.insert("connaissances".into(), json!(true));
        }
        if self.methodes {
            o.insert("methodes".into(), json!(true));
        }
        if self.recherche {
            o.insert("recherche".into(), json!(true));
        }
        if self.qualite {
            o.insert("qualite".into(), json!(true));
        }
        if self.equipe {
            o.insert("equipe".into(), json!(true));
        }
        if self.tournoi {
            o.insert("tournoi".into(), json!(true));
        }
        if self.croquis {
            o.insert("croquis".into(), json!(true));
        }
        if self.image {
            o.insert("image".into(), json!(true));
        }
        if self.memoire {
            o.insert("memoire".into(), json!(true));
        }
        if self.editeur_flux {
            o.insert("editeurFlux".into(), json!(true));
        }
        if let Some(backend) = &self.backend {
            o.insert("backend".into(), backend.json());
        }
        if let Some((execution, etape)) = &self.demande_flux {
            o.insert(
                "demandeFlux".into(),
                json!({ "execution": execution, "etape": etape }),
            );
        }
        if !self.textes.is_empty() {
            o.insert("textes".into(), json!(self.textes));
        }
        if let Some(nom) = &self.plugin {
            o.insert("plugin".into(), json!(nom));
        }
        Value::Object(o)
    }

    /// La carte montre-t-elle les fichiers du projet par l'API du code ? Le
    /// disque se surveille pour elle.
    pub fn suit_le_code(&self) -> bool {
        self.code || self.fichier
    }

    /// La carte peut-elle lancer ce flux ?
    pub fn peut_lancer(&self, flux: &str) -> bool {
        let voulu = crate::modeles::identifiant(flux);
        self.flux
            .iter()
            .any(|f| crate::modeles::identifiant(f) == voulu)
    }

    /// La carte déclare-t-elle des fichiers (lus ou écrits) ?
    pub fn a_des_fichiers(&self) -> bool {
        !self.fichiers.is_empty() || !self.fichiers_ecrits.is_empty()
    }

    /// La carte charge une bibliothèque qui travaille dans un ouvrier.
    pub fn a_un_ouvrier(&self) -> bool {
        self.bibliotheques.iter().any(|b| b == OUVRIER)
    }

    /// Les motifs que la carte lit : `fichiers`, puis `fichiersEcrits`.
    pub fn motifs_lus(&self) -> impl Iterator<Item = &Motif> {
        self.fichiers.iter().chain(&self.fichiers_ecrits)
    }

    /// La carte peut-elle lire ce fichier ? (Écrire permet de lire.)
    pub fn peut_lire_fichier(&self, chemin: &Chemin) -> bool {
        self.motifs_lus().any(|m| m.correspond(chemin))
    }

    pub fn peut_ecrire_fichier(&self, chemin: &Chemin) -> bool {
        self.fichiers_ecrits.iter().any(|m| m.correspond(chemin))
    }

    /// La carte publie-t-elle ce sujet ?
    pub fn publie_sujet(&self, sujet: &str) -> bool {
        self.publie.iter().any(|s| s.nom == sujet)
    }

    /// La carte écoute-t-elle ce sujet ?
    pub fn ecoute_sujet(&self, sujet: &str) -> bool {
        self.ecoute.iter().any(|s| s.nom == sujet)
    }

    /// Le tunnel de ce nom, si la carte le déclare.
    pub fn tunnel(&self, nom: &str) -> Option<&Tunnel> {
        self.tunnels.iter().find(|t| t.nom == nom)
    }

    /// La carte peut-elle lire l'élément `id` ? (`modifie` permet de lire.)
    pub fn peut_lire(&self, id: &str) -> bool {
        self.lit.iter().chain(&self.modifie).any(|i| i == id)
    }

    pub fn peut_modifier(&self, id: &str) -> bool {
        self.modifie.iter().any(|i| i == id)
    }
}

/// Le nom de la recette d'une carte Aperçu.
fn recette(v: &Value) -> Result<String, String> {
    v.as_str()
        .filter(|n| recettes::est_nom(n))
        .map(String::from)
        .ok_or_else(|| tr!("manifeste.apercu doit être le nom d'une recette (« montrer »).").into())
}

/// Une liste de textes du manifeste : chaque élément est un texte non vide.
fn textes(cle: &str, v: &Value) -> Result<Vec<String>, String> {
    let liste = v
        .as_array()
        .ok_or_else(|| tr!("manifeste.{cle} doit être une liste de textes."))?;
    let mut out: Vec<String> = Vec::new();
    for item in liste {
        let t = item
            .as_str()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| tr!("manifeste.{cle} doit être une liste de textes non vides."))?;
        if !out.iter().any(|o| o == t) {
            out.push(t.to_string());
        }
    }
    Ok(out)
}

fn ids(cle: &str, v: &Value) -> Result<Vec<String>, String> {
    let out = textes(cle, v)?;
    if out.len() > MAX_IDS {
        return Err(tr!("manifeste.{cle} : {MAX_IDS} ids au plus."));
    }
    Ok(out)
}

fn origines(v: &Value) -> Result<Vec<String>, String> {
    let brutes = textes("reseau", v)?;
    let mut out: Vec<String> = Vec::new();
    for b in brutes {
        let o = normaliser_origine(&b)?;
        if !out.contains(&o) {
            out.push(o);
        }
    }
    if out.len() > MAX_ORIGINES {
        return Err(tr!("manifeste.reseau : {MAX_ORIGINES} origines au plus."));
    }
    Ok(out)
}

fn bibliotheques(v: &Value) -> Result<Vec<String>, String> {
    let out = textes("bibliotheques", v)?;
    if let Some(inconnue) = out.iter().find(|b| fichier_bibliotheque(b).is_none()) {
        let connues: Vec<&str> = BIBLIOTHEQUES.iter().map(|(n, _)| *n).collect();
        return Err(tr!(
            "Bibliothèque inconnue : « {inconnue} ». Bibliothèques locales : {}.",
            connues.join(", ")
        ));
    }
    Ok(out)
}

/// Normalise une origine du réseau : `http(s)://hôte[:port]` en minuscules,
/// sans chemin ; `*` désigne tout.
pub fn normaliser_origine(brute: &str) -> Result<String, String> {
    let t = brute.trim();
    if t == "*" {
        return Ok("*".into());
    }
    let erreur =
        || tr!("Origine invalide : « {t} » (http://hôte ou https://hôte, port facultatif, ou *).");
    let bas = t.to_lowercase();
    let (schema, reste) = bas
        .split_once("://")
        .filter(|(s, _)| *s == "http" || *s == "https")
        .ok_or_else(erreur)?;
    // Ce qui suit l'hôte (chemin, requête, fragment) est retiré.
    let fin = reste.find(['/', '?', '#']).unwrap_or(reste.len());
    let autorite = &reste[..fin];
    if autorite.contains('@') {
        return Err(erreur());
    }
    let (hote, port) = match autorite.rsplit_once(':') {
        Some((h, _)) if !h.ends_with(']') && h.contains(':') => (autorite, None),
        Some((h, p)) => (h, Some(p)),
        None => (autorite, None),
    };
    let hote_ok = !hote.is_empty()
        && hote
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-.[]:".contains(c));
    let port_ok = port.is_none_or(|p| p.parse::<u16>().is_ok_and(|n| n > 0));
    if !hote_ok || !port_ok {
        return Err(erreur());
    }
    Ok(match port {
        Some(p) => format!("{schema}://{hote}:{p}"),
        None => format!("{schema}://{hote}"),
    })
}

/// Le réseau des cartes d'un canevas, d'un projet ou de l'application.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CardNetwork {
    /// Carte par carte : chaque carte qui veut le réseau attend l'accord de
    /// l'humain (le plus sûr, par défaut).
    #[default]
    Ask,
    /// Toutes les cartes ont les origines de leur manifeste.
    All,
    /// Aucune carte n'a le réseau, et rien n'est demandé.
    None,
}

impl CardNetwork {
    pub fn depuis(nom: &str) -> Option<CardNetwork> {
        match nom {
            "ask" => Some(CardNetwork::Ask),
            "all" => Some(CardNetwork::All),
            "none" => Some(CardNetwork::None),
            _ => None,
        }
    }
}

/// Le mode réglé sur un canevas, sinon sur son parent, et ainsi de suite ;
/// `None` si aucun canevas de la chaîne ne le règle.
pub fn mode_canevas(doc: &LoroDoc, canevas: &str) -> Option<CardNetwork> {
    let canvases = doc.get_map(schema::CANVASES);
    let mut vus = HashSet::new();
    let mut courant = Some(canevas.to_string());
    while let Some(id) = courant {
        if !vus.insert(id.clone()) {
            return None;
        }
        let Some(ValueOrContainer::Container(c)) = canvases.get(&id) else {
            return None;
        };
        let Ok(m) = c.into_map() else {
            return None;
        };
        let texte = |cle: &str| match m.get(cle) {
            Some(ValueOrContainer::Value(LoroValue::String(s))) => Some(s.to_string()),
            _ => None,
        };
        if let Some(mode) = texte("cardNetwork").and_then(|s| CardNetwork::depuis(&s)) {
            return Some(mode);
        }
        courant = texte("parent");
    }
    None
}

/// Où en est le réseau d'une carte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reseau {
    /// Le manifeste ne demande rien.
    Aucun,
    /// Le canevas ferme le réseau des cartes.
    Ferme,
    /// Le canevas donne le réseau à toutes ses cartes.
    Libre(Vec<String>),
    /// L'humain l'a accordé.
    Accorde(Vec<String>),
    /// La carte attend l'accord de l'humain.
    Demande(Vec<String>),
    /// L'humain l'a refusé.
    Refuse(Vec<String>),
}

/// Deux listes d'origines sont-elles les mêmes, dans n'importe quel ordre ?
fn memes(a: &[String], b: &[String]) -> bool {
    let mut a = a.to_vec();
    let mut b = b.to_vec();
    a.sort();
    b.sort();
    a == b
}

/// L'état du réseau d'une carte qui demande `demande`, avec le mode effectif
/// de son canevas et ce que l'humain a accordé ou refusé.
pub fn etat_reseau(
    demande: &[String],
    mode: CardNetwork,
    accorde: Option<&[String]>,
    refuse: Option<&[String]>,
) -> Reseau {
    if demande.is_empty() {
        return Reseau::Aucun;
    }
    let liste = demande.to_vec();
    match mode {
        CardNetwork::None => Reseau::Ferme,
        CardNetwork::All => Reseau::Libre(liste),
        CardNetwork::Ask if accorde.is_some_and(|a| memes(a, demande)) => Reseau::Accorde(liste),
        CardNetwork::Ask if refuse.is_some_and(|r| memes(r, demande)) => Reseau::Refuse(liste),
        CardNetwork::Ask => Reseau::Demande(liste),
    }
}

impl Reseau {
    /// Les origines joignables, s'il y en a.
    pub fn ouvert(&self) -> Option<&[String]> {
        match self {
            Reseau::Libre(o) | Reseau::Accorde(o) => Some(o),
            _ => None,
        }
    }

    /// En mots, pour `lire_carte`.
    pub fn decrire(&self) -> String {
        match self {
            Reseau::Aucun => tr!("aucun").into(),
            Reseau::Ferme => tr!("fermé sur ce canevas").into(),
            Reseau::Libre(o) => tr!("libre sur ce canevas ({})", o.join(", ")),
            Reseau::Accorde(o) => tr!("accordé ({})", o.join(", ")),
            Reseau::Demande(o) => tr!("demandé ({})", o.join(", ")),
            Reseau::Refuse(o) => tr!("refusé ({})", o.join(", ")),
        }
    }
}

/// La politique de sécurité de la page d'une carte servie par `origine`
/// (`http://localhost:7071`), avec les origines joignables `reseau`. Une
/// carte qui a des `fichiers` joint aussi sa propre origine, qui lui sert ses
/// gros fichiers (et rien d'autre de secret). Une carte à `ouvrier` peut en
/// lancer un, écrit par elle (`blob:`) : il hérite de cette politique et ne sort
/// donc pas plus que la page. Toute carte lit les documents déposés dans son
/// projet, sous `/d/` et là seulement (`docs/back-end.md` § 5). Une carte à module `rust` peut lancer du WASM, mais
/// plus évaluer du texte (`eval`) : elle en a moins que les autres, pas plus.
pub fn csp(
    origine: &str,
    reseau: Option<&[String]>,
    fichiers: bool,
    ouvrier: bool,
    rust: bool,
) -> String {
    let documents = format!("{origine}/d/");
    let siens = |tout: bool| if tout { origine } else { documents.as_str() };
    let mut connect = vec![siens(fichiers || ouvrier)];
    let img = match reseau {
        Some(o) if !o.is_empty() => {
            connect.extend(o.iter().map(String::as_str));
            format!(" {}", o.join(" "))
        }
        _ => String::new(),
    };
    let connect = connect.join(" ");
    let media = siens(fichiers);
    let ouvriers = if ouvrier { "blob:" } else { "'none'" };
    // Le script de l'ouvrier d'`occt` évalue le sien.
    let eval = if rust && !ouvrier {
        "'wasm-unsafe-eval'"
    } else {
        "'unsafe-eval'"
    };
    format!(
        "default-src 'none'; script-src 'unsafe-inline' {eval} {origine}; style-src 'unsafe-inline' {origine}; font-src {origine}; img-src {origine} data: blob:{img}; media-src {media} data: blob:; connect-src {connect}; form-action 'none'; base-uri 'none'; frame-src 'none'; worker-src {ouvriers}"
    )
}

/// L'en-tête `Connection-Allowlist` de la page d'une carte : le navigateur
/// refuse toute autre connexion, WebRTC et DNS compris, que la CSP ne couvre
/// pas. `None` quand la carte a tout le réseau (`*`).
pub fn connexions(reseau: Option<&[String]>) -> Option<String> {
    let origines = reseau.unwrap_or_default();
    if origines.iter().any(|o| o == "*") {
        return None;
    }
    let mut permises = vec!["response-origin".to_string()];
    permises.extend(origines.iter().map(|o| format!("\"{o}\"")));
    Some(format!("({})", permises.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops;

    #[test]
    fn the_fields_have_their_name() {
        assert_eq!(
            Champ::TOUS.map(Champ::nom),
            ["html", "css", "js", "rust", "backend"],
            "aussi les clés du document"
        );
        assert_eq!(Champ::depuis("css"), Some(Champ::Css));
        assert_eq!(Champ::depuis("js"), Some(Champ::Js));
        assert_eq!(Champ::depuis("html"), Some(Champ::Html));
        assert_eq!(Champ::depuis("CSS"), None);
        let mut code = Code::default();
        *code.champ_mut(Champ::Js) = "j".into();
        *code.champ_mut(Champ::Css) = "c".into();
        *code.champ_mut(Champ::Html) = "h".into();
        assert_eq!(
            (
                code.champ(Champ::Html),
                code.champ(Champ::Css),
                code.champ(Champ::Js)
            ),
            ("h", "c", "j")
        );
        let facultatifs = Champ::TOUS.into_iter().filter(|c| c.facultatif());
        assert_eq!(
            facultatifs.collect::<Vec<_>>(),
            [Champ::Rust, Champ::Backend]
        );
        *code.champ_mut(Champ::Backend) = "b".into();
        assert_eq!(code.champ(Champ::Backend), "b");
    }

    #[test]
    fn a_manifest_carries_its_backend() {
        let v = json!({ "backend": { "langage": "python", "vie": "ouverte" } });
        let m = Manifest::lire(&v).unwrap();
        assert_eq!(m.json(), v);
        assert!(m.backend.is_some());
        assert!(Manifest::lire(&json!({ "backend": true })).is_err());
    }

    #[test]
    fn libraries_are_known_by_name() {
        assert_eq!(fichier_bibliotheque("chart.js"), Some("chart.js"));
        assert_eq!(fichier_bibliotheque("d3"), Some("d3.js"));
        assert_eq!(fichier_bibliotheque("three"), None);
    }

    #[test]
    fn an_empty_or_null_manifest_asks_for_nothing() {
        assert_eq!(Manifest::lire(&Value::Null).unwrap(), Manifest::default());
        assert_eq!(Manifest::lire(&json!({})).unwrap(), Manifest::default());
        assert_eq!(Manifest::default().json(), json!({}));
        assert_eq!(
            Manifest::lire(&json!([])).unwrap_err(),
            "Le manifeste doit être un objet JSON."
        );
    }

    #[test]
    fn a_manifest_is_read_and_normalized() {
        let m = Manifest::lire(&json!({
            "lit": [" a1 ", "a1", "b2"],
            "modifie": ["c3"],
            "reseau": ["https://API.exemple.fr/chemin?x", "https://api.exemple.fr", "*"],
            "bibliotheques": ["d3", "chart.js"]
        }))
        .unwrap();
        assert_eq!(m.lit, ["a1", "b2"], "rognés, sans doublon");
        assert_eq!(m.modifie, ["c3"]);
        assert_eq!(m.reseau, ["https://api.exemple.fr", "*"]);
        assert_eq!(m.bibliotheques, ["d3", "chart.js"]);
        assert_eq!(
            m.json(),
            json!({ "lit": ["a1", "b2"], "modifie": ["c3"], "reseau": ["https://api.exemple.fr", "*"], "bibliotheques": ["d3", "chart.js"] })
        );
        assert!(
            m.peut_lire("a1") && m.peut_lire("c3"),
            "modifie permet de lire"
        );
        assert!(!m.peut_lire("z"));
        assert!(m.peut_modifier("c3"));
        assert!(!m.peut_modifier("a1"));
        let seul = Manifest {
            reseau: vec!["*".into()],
            ..Default::default()
        };
        assert_eq!(seul.json(), json!({ "reseau": ["*"] }));
    }

    #[test]
    fn a_preview_card_names_its_recipe() {
        let v = json!({ "apercu": "montrer-2" });
        let m = Manifest::lire(&v).unwrap();
        assert_eq!(m.apercu.as_deref(), Some("montrer-2"));
        assert_eq!(m.json(), v);
        for faux in [
            json!(""),
            json!("Montrer !"),
            json!(["montrer"]),
            json!(null),
        ] {
            let e = Manifest::lire(&json!({ "apercu": faux })).unwrap_err();
            assert!(e.starts_with("manifeste.apercu doit"), "{e}");
        }
    }

    #[test]
    fn a_card_may_be_a_desktop() {
        let lire =
            |tunnels| Manifest::lire(&json!({ "backend": { "hublot": {} }, "tunnels": tunnels }));
        let m = lire(json!({ "ecran": "complet" })).unwrap();
        assert!(m.est_hublot());
        assert!(!Manifest::default().est_hublot());
        for t in [
            json!({}),
            json!({ "ecran": "direct" }),
            json!({ "son": "complet" }),
        ] {
            assert!(lire(t).unwrap_err().contains("demande son tunnel"));
        }
    }

    #[test]
    fn a_card_may_be_a_terminal() {
        let v = json!({ "terminal": true });
        let m = Manifest::lire(&v).unwrap();
        assert!(m.terminal && !m.code && !m.suit_le_code());
        assert_eq!(m.json(), v);
        assert_eq!(
            Manifest::lire(&json!({ "terminal": 1 })).unwrap_err(),
            "manifeste.terminal vaut true ou false."
        );
        let non = Manifest::lire(&json!({ "terminal": false })).unwrap();
        assert_eq!(non.json(), json!({}));
    }

    #[test]
    fn a_card_may_name_its_plugin() {
        let v = json!({ "plugin": "meteo" });
        let m = Manifest::lire(&v).unwrap();
        assert_eq!(m.plugin.as_deref(), Some("meteo"));
        assert_eq!(m.json(), v);
        for faux in [json!(true), json!("../x"), json!("")] {
            assert_eq!(
                Manifest::lire(&json!({ "plugin": faux })).unwrap_err(),
                "manifeste.plugin nomme un plugin."
            );
        }
    }

    #[test]
    fn a_card_may_show_the_code_of_the_project() {
        let v = json!({ "code": true });
        let m = Manifest::lire(&v).unwrap();
        assert!(m.code);
        assert!(!m.navigateur && m.apercu.is_none());
        assert_eq!(m.json(), v);
        let non = Manifest::lire(&json!({ "code": false })).unwrap();
        assert_eq!(non.json(), json!({}));
        assert_eq!(
            Manifest::lire(&json!({ "code": 1 })).unwrap_err(),
            "manifeste.code vaut true ou false."
        );
    }

    #[test]
    fn a_card_may_search_the_project() {
        let v = json!({ "connaissances": true });
        let m = Manifest::lire(&v).unwrap();
        assert!(m.connaissances && !m.code && !m.fichier);
        assert!(!m.suit_le_code(), "elle ne montre pas le disque");
        assert_eq!(m.json(), v);
        let non = Manifest::lire(&json!({ "connaissances": false })).unwrap();
        assert_eq!(non.json(), json!({}));
        assert_eq!(
            Manifest::lire(&json!({ "connaissances": "oui" })).unwrap_err(),
            "manifeste.connaissances vaut true ou false."
        );
    }

    #[test]
    fn a_card_may_be_an_image_to_retouch() {
        let v = json!({ "image": true });
        let m = Manifest::lire(&v).unwrap();
        assert!(m.image && !m.suit_le_code());
        assert_eq!(m.json(), v);
        assert!(!Manifest::lire(&json!({ "image": false })).unwrap().image);
        assert_eq!(
            Manifest::lire(&json!({ "image": "oui" })).unwrap_err(),
            "manifeste.image vaut true ou false."
        );
    }

    #[test]
    fn a_card_may_be_a_sheet_to_draw_on() {
        let v = json!({ "croquis": true });
        let m = Manifest::lire(&v).unwrap();
        assert!(m.croquis && !m.suit_le_code());
        assert_eq!(m.json(), v);
        let non = Manifest::lire(&json!({ "croquis": false })).unwrap();
        assert!(!non.croquis);
        assert_eq!(non.json(), json!({}));
        assert_eq!(
            Manifest::lire(&json!({ "croquis": "oui" })).unwrap_err(),
            "manifeste.croquis vaut true ou false."
        );
    }

    #[test]
    fn a_card_may_show_one_file_of_the_project() {
        let v = json!({ "fichier": true });
        let m = Manifest::lire(&v).unwrap();
        assert!(m.fichier && !m.code);
        assert!(m.suit_le_code(), "le disque se surveille pour elle");
        assert_eq!(m.json(), v);
        assert!(!m.a_des_fichiers(), "elle passe par l'API du code");
        let code = Manifest::lire(&json!({ "code": true })).unwrap();
        assert!(code.suit_le_code() && !code.fichier);
        let non = Manifest::lire(&json!({ "fichier": false })).unwrap();
        assert!(!non.suit_le_code());
        assert_eq!(non.json(), json!({}));
        assert_eq!(
            Manifest::lire(&json!({ "fichier": "a.md" })).unwrap_err(),
            "manifeste.fichier vaut true ou false."
        );
    }

    #[test]
    fn a_card_may_show_the_team() {
        let v = json!({ "tournoi": true });
        let m = Manifest::lire(&v).unwrap();
        assert!(m.tournoi && !m.equipe);
        assert_eq!(m.json(), v);
        assert_eq!(
            Manifest::lire(&json!({ "tournoi": 1 })).unwrap_err(),
            "manifeste.tournoi vaut true ou false."
        );
        let v = json!({ "equipe": true });
        let m = Manifest::lire(&v).unwrap();
        assert!(m.equipe && !m.code);
        assert_eq!(m.json(), v);
        let non = Manifest::lire(&json!({ "equipe": false })).unwrap();
        assert_eq!(non.json(), json!({}));
        assert_eq!(
            Manifest::lire(&json!({ "equipe": "oui" })).unwrap_err(),
            "manifeste.equipe vaut true ou false."
        );
    }

    #[test]
    fn a_browser_card_says_so() {
        let v = json!({ "navigateur": true });
        let m = Manifest::lire(&v).unwrap();
        assert!(m.navigateur);
        assert_eq!(m.json(), v);
        assert_eq!(
            Manifest::lire(&json!({ "navigateur": false }))
                .unwrap()
                .json(),
            json!({})
        );
        assert_eq!(
            Manifest::lire(&json!({ "navigateur": "oui" })).unwrap_err(),
            "manifeste.navigateur vaut true ou false."
        );
    }

    #[test]
    fn a_manifest_names_the_flows_it_may_start() {
        let m = Manifest::lire(&json!({ "flux": [" Tri ", "Relire"] })).unwrap();
        assert_eq!(m.flux, ["Tri", "Relire"]);
        assert!(m.peut_lancer("tri") && m.peut_lancer("Relire"));
        assert!(!m.peut_lancer("Trier") && !Manifest::default().peut_lancer("Tri"));
        let revenu = m.json();
        assert_eq!(revenu["flux"], json!(["Tri", "Relire"]));
        assert!(Manifest::lire(&json!({ "flux": "Tri" })).is_err());
        assert!(Manifest::lire(&json!({ "flux": [""] })).is_err());
    }

    #[test]
    fn a_manifest_asks_for_the_memory() {
        let m = Manifest::lire(&json!({ "memoire": true })).unwrap();
        assert!(m.memoire && !Manifest::default().memoire);
        assert_eq!(m.json(), json!({ "memoire": true }));
        assert_eq!(
            Manifest::lire(&json!({ "memoire": 1 })).unwrap_err(),
            "manifeste.memoire vaut true ou false."
        );
    }

    #[test]
    fn a_manifest_says_which_part_of_the_interface_draws_the_card() {
        let m = Manifest::lire(&json!({ "editeurFlux": true })).unwrap();
        assert!(m.editeur_flux && m.demande_flux.is_none());
        assert_eq!(m.json()["editeurFlux"], true);
        let d = json!({ "demandeFlux": { "execution": "x", "etape": "n" } });
        let m = Manifest::lire(&d).unwrap();
        assert_eq!(m.demande_flux, Some(("x".into(), "n".into())));
        assert_eq!(m.json()["demandeFlux"], d["demandeFlux"]);
        assert!(Manifest::lire(&json!({ "demandeFlux": { "execution": "x" } })).is_err());
        assert!(Manifest::lire(&json!({ "editeurFlux": "oui" })).is_err());
        let v = json!({ "methodes": true });
        let m = Manifest::lire(&v).unwrap();
        assert!(m.methodes);
        assert_eq!(m.json(), v);
        assert_eq!(
            Manifest::lire(&json!({ "methodes": 1 })).unwrap_err(),
            "manifeste.methodes vaut true ou false."
        );
        let m = Manifest::lire(&json!({ "qualite": true })).unwrap();
        assert!(m.qualite);
        assert_eq!(m.json(), json!({ "qualite": true }));
        assert_eq!(Manifest::default().json(), json!({}));
        assert!(Manifest::lire(&json!({ "qualite": 1 })).is_err());
    }

    #[test]
    fn a_bad_manifest_is_refused_with_a_reason() {
        let err = |v: Value| Manifest::lire(&v).unwrap_err();
        assert_eq!(
            err(json!({ "reseaux": [] })),
            "Clé inconnue dans le manifeste : « reseaux ». Clés possibles : lit, modifie, reseau, bibliotheques, crates, publie, ecoute, tunnels, fichiers, fichiersEcrits, apercu, navigateur, code, terminal, fichier, connaissances, methodes, recherche, qualite, equipe, tournoi, croquis, image, memoire, flux, editeurFlux, textes, backend."
        );
        assert_eq!(
            err(json!({ "lit": "a" })),
            "manifeste.lit doit être une liste de textes."
        );
        assert_eq!(
            err(json!({ "modifie": ["a", 3] })),
            "manifeste.modifie doit être une liste de textes non vides."
        );
        assert_eq!(
            err(json!({ "lit": [" "] })),
            "manifeste.lit doit être une liste de textes non vides."
        );
        assert_eq!(
            err(json!({ "bibliotheques": ["three"] })),
            "Bibliothèque inconnue : « three ». Bibliothèques locales : chart.js, d3, mermaid, donnees, apprendre, plan, trois, occt."
        );
        assert!(
            err(json!({ "reseau": ["ftp://x"] })).starts_with("Origine invalide : « ftp://x »")
        );
        let cent: Vec<String> = (0..100).map(|i| format!("e{i}")).collect();
        assert_eq!(
            Manifest::lire(&json!({ "lit": cent })).unwrap().lit.len(),
            100
        );
        let trop: Vec<String> = (0..101).map(|i| format!("e{i}")).collect();
        assert_eq!(
            err(json!({ "lit": trop.clone() })),
            "manifeste.lit : 100 ids au plus."
        );
        assert_eq!(
            err(json!({ "modifie": trop })),
            "manifeste.modifie : 100 ids au plus."
        );
        let vingt: Vec<String> = (1..=20).map(|i| format!("https://h{i}.fr")).collect();
        assert_eq!(
            Manifest::lire(&json!({ "reseau": vingt }))
                .unwrap()
                .reseau
                .len(),
            20
        );
        let trop: Vec<String> = (1..=21).map(|i| format!("https://h{i}.fr")).collect();
        assert_eq!(
            err(json!({ "reseau": trop })),
            "manifeste.reseau : 20 origines au plus."
        );
    }

    #[test]
    fn a_manifest_declares_its_topics_and_their_schemas() {
        let schema = json!({ "type": "number" });
        let m = Manifest::lire(&json!({
            "publie": ["curseur", "curseur"],
            "ecoute": { "brochage": schema.clone(), "autre": null }
        }))
        .unwrap();
        assert_eq!(m.publie.len(), 1);
        assert_eq!(m.publie[0].nom, "curseur");
        // Un objet JSON range ses clés dans l'ordre alphabétique.
        assert_eq!(m.ecoute[0].nom, "autre");
        assert_eq!(m.ecoute[0].schema, None);
        assert_eq!(m.ecoute[1].schema.as_ref(), Some(&schema));
        assert_eq!(
            m.json(),
            json!({ "publie": ["curseur"], "ecoute": { "brochage": schema, "autre": null } })
        );
        assert!(m.publie_sujet("curseur") && !m.publie_sujet("brochage"));
        assert!(m.ecoute_sujet("brochage") && !m.ecoute_sujet("curseur"));
        assert_eq!(
            Manifest::lire(&json!({ "publie": "x" })).unwrap_err(),
            "manifeste.publie doit être une liste de sujets, ou un objet sujet → type d'échange ou schéma JSON."
        );
        assert!(Manifest::lire(&json!({ "ecoute": 3 })).is_err());
        assert_eq!(
            Manifest::lire(&json!({ "publie": [] })).unwrap().json(),
            json!({})
        );
    }

    #[test]
    fn origins_are_normalized() {
        let ok = |s: &str| normaliser_origine(s).unwrap();
        assert_eq!(ok(" * "), "*");
        assert_eq!(ok("HTTPS://Exemple.FR"), "https://exemple.fr");
        assert_eq!(ok("http://exemple.fr:8080/a/b"), "http://exemple.fr:8080");
        assert_eq!(ok("https://exemple.fr?q=1"), "https://exemple.fr");
        assert_eq!(ok("https://exemple.fr#x"), "https://exemple.fr");
        assert_eq!(ok("http://[::1]:3000"), "http://[::1]:3000");
        assert_eq!(ok("http://[::1]"), "http://[::1]");
        assert_eq!(
            ok("https://sous-domaine.exemple.fr"),
            "https://sous-domaine.exemple.fr"
        );
        for mauvaise in [
            "exemple.fr",
            "ftp://exemple.fr",
            "https://",
            "https://:80",
            "https://exemple.fr:0",
            "https://exemple.fr:99999",
            "https://exemple.fr:x",
            "https://moi@exemple.fr",
            "https://exem ple.fr",
            "https://exemple.fr;",
        ] {
            assert_eq!(
                normaliser_origine(mauvaise).unwrap_err(),
                format!(
                    "Origine invalide : « {} » (http://hôte ou https://hôte, port facultatif, ou *).",
                    mauvaise.trim()
                ),
                "{mauvaise}"
            );
        }
    }

    #[test]
    fn card_network_modes_read_their_names() {
        assert_eq!(CardNetwork::depuis("ask"), Some(CardNetwork::Ask));
        assert_eq!(CardNetwork::depuis("all"), Some(CardNetwork::All));
        assert_eq!(CardNetwork::depuis("none"), Some(CardNetwork::None));
        assert_eq!(CardNetwork::depuis("tout"), None);
        assert_eq!(CardNetwork::default(), CardNetwork::Ask, "le plus sûr");
        assert_eq!(serde_json::to_value(CardNetwork::All).unwrap(), "all");
        assert_eq!(
            serde_json::from_value::<CardNetwork>(json!("none")).unwrap(),
            CardNetwork::None
        );
    }

    #[test]
    fn the_canvas_mode_is_inherited_from_the_parents() {
        let doc = LoroDoc::new();
        ops::init_project(&doc, "p").unwrap();
        let (a, _) = ops::create_subcanvas(&doc, "root", "A", 0.0, 0.0).unwrap();
        let (b, _) = ops::create_subcanvas(&doc, &a, "B", 0.0, 0.0).unwrap();
        let regler = |id: &str, v: &str| {
            let c = doc.get_map(schema::CANVASES).get(id).unwrap();
            c.into_container()
                .unwrap()
                .into_map()
                .unwrap()
                .insert("cardNetwork", v)
                .unwrap();
        };
        assert_eq!(mode_canevas(&doc, &b), None);
        regler("root", "all");
        assert_eq!(mode_canevas(&doc, &b), Some(CardNetwork::All));
        assert_eq!(mode_canevas(&doc, "root"), Some(CardNetwork::All));
        regler(&a, "none");
        assert_eq!(mode_canevas(&doc, &b), Some(CardNetwork::None));
        assert_eq!(mode_canevas(&doc, "root"), Some(CardNetwork::All));
        regler(&b, "ask");
        assert_eq!(mode_canevas(&doc, &b), Some(CardNetwork::Ask));
        // Une valeur inconnue hérite.
        regler(&b, "n'importe");
        assert_eq!(mode_canevas(&doc, &b), Some(CardNetwork::None));
        assert_eq!(mode_canevas(&doc, "absent"), None);
    }

    #[test]
    fn a_cycle_of_canvases_does_not_loop() {
        let doc = LoroDoc::new();
        ops::init_project(&doc, "p").unwrap();
        let (a, _) = ops::create_subcanvas(&doc, "root", "A", 0.0, 0.0).unwrap();
        let (b, _) = ops::create_subcanvas(&doc, &a, "B", 0.0, 0.0).unwrap();
        let c = doc.get_map(schema::CANVASES).get(&a).unwrap();
        c.into_container()
            .unwrap()
            .into_map()
            .unwrap()
            .insert("parent", b.as_str())
            .unwrap();
        assert_eq!(mode_canevas(&doc, &b), None);
        // Un parent qui n'est pas un canevas : rien.
        let c = doc.get_map(schema::CANVASES).get(&a).unwrap();
        c.into_container()
            .unwrap()
            .into_map()
            .unwrap()
            .insert("parent", "absent")
            .unwrap();
        assert_eq!(mode_canevas(&doc, &b), None);
        doc.get_map(schema::CANVASES).insert("valeur", 3).unwrap();
        assert_eq!(mode_canevas(&doc, "valeur"), None);
    }

    #[test]
    fn the_network_of_a_card_follows_the_mode_and_the_human() {
        let o = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let demande = o(&["https://a.fr", "https://b.fr"]);
        let inverse = o(&["https://b.fr", "https://a.fr"]);
        let autre = o(&["https://a.fr"]);
        use CardNetwork::{All, Ask};
        assert_eq!(etat_reseau(&[], All, None, None), Reseau::Aucun);
        assert_eq!(
            etat_reseau(&demande, CardNetwork::None, Some(&demande), None),
            Reseau::Ferme
        );
        assert_eq!(
            etat_reseau(&demande, All, None, None),
            Reseau::Libre(demande.clone())
        );
        assert_eq!(
            etat_reseau(&demande, Ask, None, None),
            Reseau::Demande(demande.clone())
        );
        assert_eq!(
            etat_reseau(&demande, Ask, Some(&inverse), None),
            Reseau::Accorde(demande.clone()),
            "l'ordre ne compte pas"
        );
        assert_eq!(
            etat_reseau(&demande, Ask, Some(&autre), None),
            Reseau::Demande(demande.clone()),
            "un manifeste qui change redemande"
        );
        assert_eq!(
            etat_reseau(&demande, Ask, None, Some(&demande)),
            Reseau::Refuse(demande.clone())
        );
        assert_eq!(
            etat_reseau(&demande, Ask, None, Some(&autre)),
            Reseau::Demande(demande.clone())
        );
        assert_eq!(
            etat_reseau(&demande, Ask, Some(&demande), Some(&demande)),
            Reseau::Accorde(demande.clone()),
            "l'accord l'emporte"
        );
    }

    #[test]
    fn the_network_state_is_described_and_opened() {
        let o = vec!["https://a.fr".to_string(), "*".to_string()];
        assert_eq!(Reseau::Aucun.decrire(), "aucun");
        assert_eq!(Reseau::Ferme.decrire(), "fermé sur ce canevas");
        assert_eq!(
            Reseau::Libre(o.clone()).decrire(),
            "libre sur ce canevas (https://a.fr, *)"
        );
        assert_eq!(
            Reseau::Accorde(o.clone()).decrire(),
            "accordé (https://a.fr, *)"
        );
        assert_eq!(
            Reseau::Demande(o.clone()).decrire(),
            "demandé (https://a.fr, *)"
        );
        assert_eq!(
            Reseau::Refuse(o.clone()).decrire(),
            "refusé (https://a.fr, *)"
        );
        assert_eq!(Reseau::Libre(o.clone()).ouvert(), Some(&o[..]));
        assert_eq!(Reseau::Accorde(o.clone()).ouvert(), Some(&o[..]));
        for ferme in [
            Reseau::Aucun,
            Reseau::Ferme,
            Reseau::Demande(o.clone()),
            Reseau::Refuse(o),
        ] {
            assert_eq!(ferme.ouvert(), None);
        }
    }

    #[test]
    fn a_manifest_declares_the_files_it_reads_and_writes() {
        let m = Manifest::lire(&json!({
            "fichiers": ["meca/**/*.step", "/projet/notes.md"],
            "fichiersEcrits": ["sortie/*.json"]
        }))
        .unwrap();
        assert_eq!(
            m.json(),
            json!({ "fichiers": ["meca/**/*.step", "notes.md"], "fichiersEcrits": ["sortie/*.json"] })
        );
        let c = |t: &str| crate::fichiers::Chemin::lire(t).unwrap();
        assert!(m.peut_lire_fichier(&c("meca/a/b.step")));
        assert!(m.peut_lire_fichier(&c("notes.md")));
        assert!(
            m.peut_lire_fichier(&c("sortie/a.json")),
            "écrire permet de lire"
        );
        assert!(!m.peut_lire_fichier(&c("autre.md")));
        assert!(m.peut_ecrire_fichier(&c("sortie/a.json")));
        assert!(!m.peut_ecrire_fichier(&c("notes.md")));
        assert!(m.a_des_fichiers());
        assert!(!Manifest::default().a_des_fichiers());
        let ecrits = Manifest::lire(&json!({ "fichiersEcrits": ["a"] })).unwrap();
        assert!(ecrits.a_des_fichiers(), "écrire suffit");
        assert_eq!(
            Manifest::lire(&json!({ "fichiers": "x" })).unwrap_err(),
            "manifeste.fichiers doit être une liste de motifs."
        );
        assert_eq!(
            Manifest::lire(&json!({ "fichiersEcrits": ["../x"] })).unwrap_err(),
            "manifeste.fichiersEcrits : « .. » est refusé dans un motif : « ../x »."
        );
    }

    #[test]
    fn a_card_with_files_joins_its_own_origin() {
        let o = "http://localhost:7071";
        let f = csp(o, None, true, false, false);
        assert!(f.contains("connect-src http://localhost:7071;"), "{f}");
        assert!(
            f.contains("media-src http://localhost:7071 data: blob:;"),
            "{f}"
        );
        let r = csp(o, Some(&["https://a.fr".into()]), true, false, false);
        assert!(
            r.contains("connect-src http://localhost:7071 https://a.fr;"),
            "{r}"
        );
        assert!(
            csp(o, None, false, false, false)
                .contains("media-src http://localhost:7071/d/ data: blob:;")
        );
    }

    #[test]
    fn only_the_library_that_needs_a_worker_opens_them() {
        let m = |b| Manifest::lire(&json!({ "bibliotheques": [b] })).unwrap();
        assert!(m("occt").a_un_ouvrier());
        assert!(!m("trois").a_un_ouvrier());
        let c = csp("http://localhost:7071", None, false, true, false);
        assert!(c.ends_with("; worker-src blob:"), "{c}");
        // Il charge son code et rien d'autre : le réseau reste fermé.
        assert!(c.contains("connect-src http://localhost:7071;"), "{c}");
        assert!(
            c.contains("media-src http://localhost:7071/d/ data: blob:;"),
            "{c}"
        );
    }

    #[test]
    fn connections_are_limited_to_the_granted_origins() {
        assert_eq!(connexions(None).as_deref(), Some("(response-origin)"));
        assert_eq!(connexions(Some(&[])).as_deref(), Some("(response-origin)"));
        assert_eq!(
            connexions(Some(&["https://a.fr".into(), "http://b.fr:81".into()])).as_deref(),
            Some(r#"(response-origin "https://a.fr" "http://b.fr:81")"#)
        );
        // « Tout » : rien à limiter.
        assert_eq!(connexions(Some(&["https://a.fr".into(), "*".into()])), None);
    }

    #[test]
    fn the_csp_blocks_the_network_by_default() {
        let o = "http://localhost:7071";
        let sans = csp(o, None, false, false, false);
        assert_eq!(
            sans,
            "default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval' http://localhost:7071; style-src 'unsafe-inline' http://localhost:7071; font-src http://localhost:7071; img-src http://localhost:7071 data: blob:; media-src http://localhost:7071/d/ data: blob:; connect-src http://localhost:7071/d/; form-action 'none'; base-uri 'none'; frame-src 'none'; worker-src 'none'"
        );
        assert_eq!(
            csp(o, Some(&[]), false, false, false),
            sans,
            "une liste vide ne donne rien"
        );
        let avec = csp(
            o,
            Some(&["https://a.fr".into(), "https://b.fr".into()]),
            false,
            false,
            false,
        );
        assert!(
            avec.contains("connect-src http://localhost:7071/d/ https://a.fr https://b.fr;"),
            "{avec}"
        );
        assert!(
            avec.contains("img-src http://localhost:7071 data: blob: https://a.fr https://b.fr;"),
            "{avec}"
        );
        assert!(
            csp(o, Some(&["*".into()]), false, false, false)
                .contains("connect-src http://localhost:7071/d/ *;")
        );
    }

    #[test]
    fn only_a_rust_card_runs_wasm_without_evaluating_text() {
        let o = "http://localhost:7071";
        let ordinaire = csp(o, None, false, false, false);
        let rust = csp(o, None, false, false, true);
        assert!(!ordinaire.contains("wasm-unsafe-eval"));
        assert!(!rust.contains("'unsafe-eval'"), "{rust}");
        // Rien d'autre ne change : ni réseau, ni ouvrier.
        assert_eq!(
            rust.replace("'wasm-unsafe-eval'", "'unsafe-eval'"),
            ordinaire
        );
        assert_eq!(
            csp(o, None, false, true, true),
            csp(o, None, false, true, false)
        );
    }

    #[test]
    fn a_card_names_the_crates_of_its_module() {
        let m = Manifest::lire(&json!({ "crates": ["glam", "glam", " rustfft "] })).unwrap();
        assert_eq!(m.crates, ["glam", "rustfft"]);
        assert_eq!(m.json(), json!({ "crates": ["glam", "rustfft"] }));
        assert!(Manifest::lire(&json!({ "crates": "glam" })).is_err());
    }
}
