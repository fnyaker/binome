//! Lire un paquet de plugin, posé dans un dossier (voir `docs/plugins.md` § 1).
//! Il vient d'ailleurs : tout est vérifié, et ce qui est ignoré est dit.

use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use binome_core::cartes::Manifest;
use binome_core::fichiers::Motif;
use binome_core::modeles::{Modele, Sorte, identifiant};
use binome_core::plugins::{PART, est_nom};
use binome_flux::Flux;
use binome_langue::{langue, tr};
use binome_store::roles::{self, Role};
use binome_store::serveurs_mcp::ServeurMcp;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

const FORMAT: u64 = 1;
/// Un texte du paquet (manifeste, code d'une carte) se lit en mémoire.
const MAX_TEXTE: u64 = 2 << 20;
/// Une ligne de la fiche.
const MAX_LIGNE: usize = 500;
/// Modèles, flux ou rôles.
pub(super) const MAX_ELEMENTS: usize = 200;
const MAX_OUVRE: usize = 50;
/// Tient la place d'un fichier que l'humain choisira.
const AU_CHOIX: &str = "le-fichier-choisi";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Genre {
    Carte,
    Canevas,
    Flux,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct DuModele {
    pub id: String,
    pub nom: String,
    pub description: String,
    pub genre: Genre,
}

/// Une carte du plugin qui ouvre les fichiers de ce motif.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Ouvre {
    pub motif: String,
    /// L'id du modèle dans le plugin.
    pub modele: String,
    /// Son paramètre qui reçoit le chemin.
    pub parametre: String,
}

/// Ce qu'on montre d'un plugin avant de l'installer, et ensuite.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Fiche {
    pub nom: String,
    pub version: String,
    pub empreinte: String,
    pub description: String,
    pub auteur: String,
    pub licence: String,
    pub site: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adresse: Option<String>,
    pub poids: u64,
    pub fichiers: usize,
    pub redistribuable: bool,
    pub icone: bool,
    pub modeles: Vec<DuModele>,
    pub roles: Vec<String>,
    pub methodes: Vec<String>,
    pub serveurs: Vec<String>,
    pub droits: Vec<String>,
    #[serde(default)]
    pub ouvre: Vec<Ouvre>,
    pub remarques: Vec<String>,
    /// Celle où `droits` et `remarques` sont écrits.
    #[serde(default)]
    pub langue: String,
}

impl Fiche {
    /// Redit droits et remarques si Binome a changé de langue depuis. Sinon une
    /// mise à jour semblerait demander des droits de plus. Vrai s'il l'a fait.
    pub fn redire(&mut self, dossier: &Path, binome: &str) -> bool {
        if self.langue == langue().code {
            return false;
        }
        let Ok(neuve) = lire(dossier, binome, None) else {
            return false;
        };
        self.droits = neuve.droits;
        self.remarques = neuve.remarques;
        self.langue = neuve.langue;
        true
    }

    /// Ce que cette version peut faire et que `avant` ne pouvait pas.
    pub fn droits_en_plus(&self, avant: &Fiche) -> Vec<String> {
        let neufs = |ici: &[String], la: &[String], genre: &str| -> Vec<String> {
            ici.iter()
                .filter(|x| !la.contains(x))
                .map(|x| format!("{genre}{x}"))
                .collect()
        };
        [
            neufs(&self.droits, &avant.droits, ""),
            neufs(&self.serveurs, &avant.serveurs, tr!("Serveur MCP : ")),
            neufs(&self.methodes, &avant.methodes, tr!("Méthode : ")),
        ]
        .concat()
    }
}

/// Les fichiers du paquet, relatifs à lui, dans l'ordre.
struct Entree {
    chemin: String,
    taille: u64,
}

fn panne(e: impl std::fmt::Display) -> String {
    tr!("Lecture du plugin impossible : {e}.")
}

/// L'empreinte du contenu : chemins, droit d'exécution, octets. Refuse ce qui
/// n'est ni un fichier ni un dossier.
fn parcourir(dossier: &Path) -> Result<(Vec<Entree>, String), String> {
    let mut h = Sha256::new();
    let mut entrees = Vec::new();
    for e in WalkDir::new(dossier).min_depth(1) {
        let e = e.map_err(panne)?;
        let relatif = e.path().strip_prefix(dossier).map_err(panne)?;
        let Some(chemin) = relatif.to_str().map(String::from) else {
            return Err(tr!("Un nom de fichier du plugin est illisible.").into());
        };
        if e.file_type().is_dir() {
            continue;
        }
        if !e.file_type().is_file() {
            return Err(tr!("« {chemin} » est un lien ou un périphérique : refusé."));
        }
        entrees.push((chemin, e.metadata().map_err(panne)?));
    }
    // Un ordre qui ne dépend ni du système ni de la langue.
    entrees.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = Vec::new();
    for (chemin, meta) in entrees {
        let mut f = fs::File::open(dossier.join(&chemin)).map_err(panne)?;
        let mut octets = Sha256::new();
        std::io::copy(&mut f, &mut octets).map_err(panne)?;
        let executable = meta.permissions().mode() & 0o100 != 0;
        h.update((chemin.len() as u64).to_le_bytes());
        h.update(chemin.as_bytes());
        h.update([u8::from(executable)]);
        h.update(octets.finalize());
        out.push(Entree {
            chemin,
            taille: meta.len(),
        });
    }
    let empreinte = h.finalize().iter().map(|o| format!("{o:02x}")).collect();
    Ok((out, empreinte))
}

/// Un texte du paquet, s'il y est.
fn texte(dossier: &Path, chemin: &str) -> Result<Option<String>, String> {
    let Ok(f) = fs::File::open(dossier.join(chemin)) else {
        return Ok(None);
    };
    let mut out = Vec::new();
    f.take(MAX_TEXTE + 1).read_to_end(&mut out).map_err(panne)?;
    if out.len() as u64 > MAX_TEXTE {
        return Err(tr!("« {chemin} » fait plus de 2 Mio."));
    }
    String::from_utf8(out)
        .map(Some)
        .map_err(|_| tr!("« {chemin} » n'est pas du texte."))
}

fn lire_json(dossier: &Path, chemin: &str) -> Result<Option<Value>, String> {
    texte(dossier, chemin)?
        .map(|t| serde_json::from_str(&t).map_err(|e| tr!("« {chemin} » est illisible : {e}.")))
        .transpose()
}

/// Les noms dans ce dossier du paquet, triés.
fn noms(dossier: &Path, sous: &str) -> Vec<String> {
    let lus = fs::read_dir(dossier.join(sous)).into_iter().flatten();
    let mut out: Vec<String> = lus
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    out.sort();
    out
}

pub(super) fn borner(t: &str) -> String {
    t.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_LIGNE)
        .collect()
}

/// `>=1.2` ou `>=1.2.3` : cette version de Binome convient-elle ?
fn convient(voulue: &str, binome: &str) -> Option<bool> {
    let nombres = |t: &str| -> Option<Vec<u64>> {
        let mut v: Vec<u64> = t
            .trim()
            .split('.')
            .map(|n| n.parse().ok())
            .collect::<Option<_>>()?;
        (v.len() <= 3).then(|| {
            v.resize(3, 0);
            v
        })
    };
    Some(nombres(binome)? >= nombres(voulue.trim().strip_prefix(">=")?)?)
}

/// La licence permet-elle, à première vue, de donner le plugin à quelqu'un ?
/// Au moindre doute, non.
fn redistribuable(licence: &str) -> bool {
    let l = licence.to_lowercase();
    !l.is_empty()
        && ![
            "propri",
            "unlicensed",
            "commercial",
            "all rights",
            // pas-un-texte : ce qu'écrit une licence
            "tous droits",
            "see license",
        ]
        .iter()
        .any(|m| l.contains(m))
}

/// Le manifeste, sans ce qui dépend du reste du paquet.
fn manifeste(v: &Value, binome: &str) -> Result<Fiche, String> {
    let mut f = Fiche::default();
    let champ = |c: &str| borner(v[c].as_str().unwrap_or_default());
    f.nom = v["name"].as_str().unwrap_or_default().to_string();
    if !est_nom(&f.nom) {
        return Err(tr!("Le nom du plugin (plugin.json, « name ») est absent ou invalide : minuscules, chiffres, points et tirets, 64 au plus.").into());
    }
    f.version = champ("version");
    if f.version.is_empty() {
        return Err(tr!("Le plugin ne dit pas sa version (plugin.json, « version »).").into());
    }
    f.description = champ("description");
    f.licence = champ("license");
    f.redistribuable = redistribuable(&f.licence);
    f.auteur = borner(v["author"]["name"].as_str().unwrap_or_default());
    f.site = match champ("homepage") {
        s if s.is_empty() => champ("repository"),
        s => s,
    };
    let connues = [
        "$schema",
        "name",
        "version",
        "description",
        "author",
        "homepage",
        "repository",
        "license",
        "keywords",
        "extensions",
    ];
    for cle in v.as_object().into_iter().flatten().map(|(c, _)| c) {
        if !connues.contains(&cle.as_str()) {
            f.remarques.push(tr!(
                "Clé inconnue de plugin.json, ignorée : « {} ».",
                borner(cle)
            ));
        }
    }
    let part = &v["extensions"][PART];
    if part.is_null() {
        return Ok(f);
    }
    match part["format"].as_u64() {
        Some(FORMAT) => {}
        None | Some(0) => {
            return Err(tr!(
                "Le plugin ne dit pas son format (extensions, « {PART} », « format »)."
            ));
        }
        Some(_) => {
            return Err(tr!(
                "Ce plugin est fait pour une version plus récente de Binome : mets Binome à jour."
            )
            .into());
        }
    }
    if let Some(voulue) = part["binome"].as_str() {
        match convient(voulue, binome) {
            Some(true) => {}
            Some(false) => {
                return Err(tr!(
                    "Ce plugin demande Binome {} ; tu as la version {binome}.",
                    borner(voulue)
                ));
            }
            None => {
                return Err(tr!(
                    "« binome » vaut « {} » : « >=1.2 » attendu.",
                    borner(voulue)
                ));
            }
        }
    }
    for cle in part.as_object().into_iter().flatten().map(|(c, _)| c) {
        if !["format", "binome", "ouvre"].contains(&cle.as_str()) {
            f.remarques.push(tr!(
                "Ce Binome ne connaît pas encore « {} » : ignoré.",
                borner(cle)
            ));
        }
    }
    Ok(f)
}

/// Un modèle de carte ou de canevas, avec son code, et son id sans préfixe.
fn modele(dossier: &Path, id: &str, plugin: &str, fichiers: bool) -> Result<Modele, String> {
    let ici = format!("{PART}/modeles/{id}");
    let mut v =
        lire_json(dossier, &format!("{ici}/modele.json"))?.ok_or(tr!("il manque modele.json"))?;
    for (cle, nom) in [
        ("html", "carte.html"),
        ("css", "carte.css"),
        ("js", "carte.js"),
        ("rust", "carte.rs"),
    ] {
        if let Some(t) = texte(dossier, &format!("{ici}/{nom}"))? {
            v[cle] = json!(t);
        }
    }
    let mut m = Modele::lire(&v)?;
    if m.id != id {
        return Err(tr!("son id est « {} », pas le nom de son dossier", m.id));
    }
    if m.flux.is_some() {
        return Err(tr!("un flux va dans flux/").into());
    }
    let dit = &m.manifeste["plugin"];
    if !dit.is_null() && dit != plugin {
        return Err(tr!("son manifeste nomme un autre plugin").into());
    }
    if fichiers && m.canevas.is_none() {
        if m.manifeste.is_null() {
            m.manifeste = json!({});
        }
        m.manifeste["plugin"] = json!(plugin);
    }
    Ok(m)
}

fn flux(dossier: &Path, fichier: &str) -> Result<Modele, String> {
    let id = fichier
        .strip_suffix(".json")
        .filter(|i| *i == identifiant(i));
    let id = id.ok_or(tr!("nom invalide : <id>.json attendu"))?;
    let v = lire_json(dossier, &format!("{PART}/flux/{fichier}"))?.unwrap_or_default();
    let f = Flux::lire(&v)?;
    let m = Modele::de_flux((id, &f.nom, &f.description), 1, f.json());
    Modele::lire(&json!(m))
}

fn role(dossier: &Path, fichier: &str) -> Result<Role, String> {
    let id = fichier
        .strip_suffix(".json")
        .filter(|i| *i == identifiant(i));
    let id = id.ok_or(tr!("nom invalide : <id>.json attendu"))?;
    let mut v = lire_json(dossier, &format!("{PART}/roles/{fichier}"))?.unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        o.insert("id".into(), json!(id));
    }
    serde_json::from_value(v).map_err(|e| e.to_string())
}

/// Lit chaque élément d'un dossier du plugin.
fn elements<T>(
    dossier: &Path,
    sous: &str,
    lire: impl Fn(&str) -> Result<T, String>,
) -> Result<Vec<T>, String> {
    let noms = noms(dossier, &format!("{PART}/{sous}"));
    if noms.len() > MAX_ELEMENTS {
        return Err(tr!("{sous}/ contient plus de {MAX_ELEMENTS} éléments."));
    }
    noms.iter()
        .map(|n| lire(n).map_err(|e| format!("{sous}/{n} : {e}")))
        .collect()
}

fn a_des_fichiers(dossier: &Path) -> bool {
    dossier.join(PART).join("fichiers").is_dir()
}

/// Un canevas nomme ses cartes par leur id dans le plugin, partout où il en pose.
fn prefixer(v: &mut Value, siens: &BTreeSet<String>, plugin: &str) {
    match v {
        Value::Object(o) => {
            for (cle, v) in o {
                match v {
                    Value::String(id) if cle == "modele" && siens.contains(id) => {
                        *id = format!("{plugin}:{id}");
                    }
                    // Les données d'une carte ne sont pas des noms de modèle.
                    _ if ["parametres", "etat"].contains(&cle.as_str()) => {}
                    v => prefixer(v, siens, plugin),
                }
            }
        }
        Value::Array(l) => l.iter_mut().for_each(|v| prefixer(v, siens, plugin)),
        _ => {}
    }
}

/// Les modèles d'un plugin, prêts à être posés : `plugin:id`.
pub(crate) fn modeles(dossier: &Path, plugin: &str) -> Result<Vec<Modele>, String> {
    let fichiers = a_des_fichiers(dossier);
    let mut tous = elements(dossier, "modeles", |id| {
        modele(dossier, id, plugin, fichiers)
    })?;
    let siens: BTreeSet<String> = tous.iter().map(|m| m.id.clone()).collect();
    for f in elements(dossier, "flux", |f| flux(dossier, f))? {
        if siens.contains(&f.id) {
            return Err(tr!("« {} » est à la fois un modèle et un flux.", f.id));
        }
        tous.push(f);
    }
    for m in &mut tous {
        m.id = format!("{plugin}:{}", m.id);
        if let Some(c) = &mut m.canevas {
            let mut v = json!(c);
            prefixer(&mut v, &siens, plugin);
            *c = serde_json::from_value(v).map_err(|e| e.to_string())?;
        }
    }
    Ok(tous)
}

/// Ses rôles, à ajouter aux réglages si l'humain le veut.
pub(crate) fn roles(dossier: &Path) -> Result<Vec<Role>, String> {
    let lus = elements(dossier, "roles", |f| role(dossier, f))?;
    roles::validate(&lus)?;
    Ok(lus)
}

/// Ce qu'une carte pourra demander, en clair.
fn droits(m: &Manifest) -> Vec<String> {
    let motifs = |l: &[binome_core::fichiers::Motif]| {
        l.iter().map(|m| m.texte()).collect::<Vec<_>>().join(", ")
    };
    let mut out = Vec::new();
    for o in &m.reseau {
        out.push(match o.as_str() {
            "*" => tr!("Joindre tout Internet, si tu l'accordes").into(),
            o => tr!("Joindre {o}, si tu l'accordes"),
        });
    }
    if !m.fichiers.is_empty() {
        out.push(tr!("Lire des fichiers du projet : {}", motifs(&m.fichiers)));
    }
    if !m.fichiers_ecrits.is_empty() {
        out.push(tr!(
            "Écrire des fichiers du projet : {}",
            motifs(&m.fichiers_ecrits)
        ));
    }
    if m.memoire {
        out.push(tr!("Écrire dans la mémoire du projet").into());
    }
    if !m.flux.is_empty() {
        out.push(tr!("Lancer des flux du projet : {}", m.flux.join(", ")));
    }
    if m.terminal {
        out.push(tr!("Montrer un terminal, que toi seul ouvres").into());
    }
    if m.navigateur {
        out.push(tr!("Montrer le navigateur des agents").into());
    }
    out
}

/// Les règles « ouvre » du manifeste : une carte du plugin et son paramètre.
fn ouvre(v: &Value, modeles: &[Modele], plugin: &str) -> Result<Vec<Ouvre>, String> {
    let brut = &v["extensions"][PART]["ouvre"];
    if brut.is_null() {
        return Ok(Vec::new());
    }
    let regles: Vec<Ouvre> =
        serde_json::from_value(brut.clone()).map_err(|e| tr!("« ouvre » est illisible : {e}."))?;
    if regles.len() > MAX_OUVRE {
        return Err(tr!("« ouvre » a {MAX_OUVRE} règles au plus."));
    }
    for r in &regles {
        Motif::lire(&r.motif).map_err(|e| tr!("« ouvre » : {e}"))?;
        let id = format!("{plugin}:{}", r.modele);
        let connue = modeles.iter().any(|m| {
            m.id == id
                && m.parametres
                    .iter()
                    .any(|p| p.nom == r.parametre && matches!(p.sorte, Sorte::Fichier))
        });
        if !connue {
            return Err(tr!(
                "« ouvre » : « {} » n'est pas une carte du plugin avec un paramètre de fichier « {} ».",
                borner(&r.modele),
                borner(&r.parametre)
            ));
        }
    }
    Ok(regles)
}

/// Les droits d'une carte telle qu'on la pose ; un fichier encore à choisir est
/// dit comme tel.
fn droits_du_modele(m: &Modele) -> Result<Vec<String>, String> {
    let mut valeurs = binome_core::modeles::verifier(&m.parametres, &Map::new(), &Map::new())?;
    for p in &m.parametres {
        if matches!(p.sorte, Sorte::Fichier) && valeurs.get(&p.nom).is_none_or(|v| v == "") {
            valeurs.insert(p.nom.clone(), json!(AU_CHOIX));
        }
    }
    let dits = droits(&m.manifeste(&valeurs)?);
    Ok(dits
        .into_iter()
        .map(|d| d.replace(AU_CHOIX, tr!("celui que tu choisis")))
        .collect())
}

/// Les serveurs MCP d'un paquet, et pourquoi d'autres sont laissés de côté.
pub(super) fn serveurs(
    dossier: &Path,
    nom: &str,
) -> Result<(Vec<ServeurMcp>, Vec<String>), String> {
    let v = lire_json(dossier, "mcp.json")?.unwrap_or_default();
    Ok(super::serveurs::lire(&v, dossier, nom))
}

/// Lit et vérifie un paquet entier.
pub(crate) fn lire(dossier: &Path, binome: &str, adresse: Option<String>) -> Result<Fiche, String> {
    let v = lire_json(dossier, "plugin.json")?.ok_or(tr!(
        "Ce n'est pas un plugin : il n'y a pas de plugin.json à sa racine."
    ))?;
    let mut f = manifeste(&v, binome)?;
    let (entrees, empreinte) = parcourir(dossier)?;
    f.empreinte = empreinte;
    f.langue = langue().code.into();
    f.adresse = adresse;
    f.poids = entrees.iter().map(|e| e.taille).sum();
    let servis = format!("{PART}/fichiers/");
    f.fichiers = entrees
        .iter()
        .filter(|e| e.chemin.starts_with(&servis))
        .count();
    let a = |chemin: &str| entrees.iter().any(|e| e.chemin == chemin);
    f.icone = a("assets/icon.png");
    let tous = modeles(dossier, &f.nom)?;
    let mut vus = BTreeSet::new();
    for m in &tous {
        let genre = match (&m.canevas, &m.flux) {
            (Some(_), _) => Genre::Canevas,
            (_, Some(_)) => Genre::Flux,
            _ => Genre::Carte,
        };
        if genre == Genre::Carte {
            vus.extend(droits_du_modele(m)?);
            if !m.rust.is_empty() {
                vus.insert(tr!("Compiler son code Rust dans un conteneur").into());
            }
        }
        f.modeles.push(DuModele {
            id: m.id.clone(),
            nom: borner(&m.nom),
            description: borner(&m.description),
            genre,
        });
    }
    f.droits = vus.into_iter().collect();
    f.ouvre = ouvre(&v, &tous, &f.nom)?;
    f.roles = roles(dossier)?.into_iter().map(|r| r.name).collect();
    f.methodes = noms(dossier, "skills")
        .into_iter()
        .filter(|n| a(&format!("skills/{n}/SKILL.md")))
        .take(MAX_ELEMENTS)
        .map(|n| borner(&n))
        .collect();
    let (siens, refus) = serveurs(dossier, &f.nom)?;
    f.serveurs = siens.into_iter().map(|s| s.name).collect();
    f.remarques.extend(refus);
    if !f.methodes.is_empty() {
        f.remarques
            .push(tr!("Ses méthodes ne sont pas encore données aux agents.").into());
    }
    if a("hooks.json") {
        f.remarques
            .push(tr!("hooks.json est ignoré : Binome ne lance rien au nom d'un plugin.").into());
    }
    Ok(f)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// Un petit plugin complet, à changer selon l'essai.
    pub(crate) fn plugin(nom: &str, version: &str) -> Vec<(String, String)> {
        let p = |c: &str| format!("{PART}/{c}");
        vec![
            (
                "plugin.json".into(),
                json!({
                    "$schema": "https://agent-plugins.org/schemas/1.1.0/plugin.schema.json",
                    "name": nom, "version": version, "description": "Le temps qu'il fait.",
                    "author": { "name": "Léa" }, "license": "MIT", "homepage": "https://a.fr",
                    "extensions": { PART: { "format": 1, "binome": ">=0.1" } },
                })
                .to_string(),
            ),
            (
                p("modeles/carte/modele.json"),
                json!({ "id": "carte", "nom": "Météo", "version": 2, "description": "La météo.",
                    "manifeste": { "reseau": ["https://meteo.fr"], "fichiersEcrits": ["*.csv"] } })
                .to_string(),
            ),
            (p("modeles/carte/carte.html"), "<p id=t></p>".into()),
            (p("modeles/carte/carte.js"), "t.textContent = 1".into()),
            (
                p("modeles/tout/modele.json"),
                json!({ "id": "tout", "nom": "Tout", "version": 1, "canevas": { "cartes": [
                    { "modele": "carte", "titre": "Ici", "etat": { "modele": "carte" } },
                    { "modele": "kanban", "titre": "Tâches" }] } })
                .to_string(),
            ),
            (
                p("flux/tri.json"),
                json!({ "nom": "Tri", "noeuds": [
                    { "nom": "Départ", "sorte": "depart" }, { "nom": "Fin", "sorte": "resultat" }],
                    "liens": [{ "de": "Départ", "vers": "Fin" }] })
                .to_string(),
            ),
            (
                p("roles/meteorologue.json"),
                json!({ "name": "Météorologue", "prompt": "Regarde le ciel." }).to_string(),
            ),
            (p("fichiers/js/app.js"), "export const a = 1;".into()),
        ]
    }

    pub(crate) fn poser(dossier: &Path, fichiers: &[(String, String)]) {
        for (chemin, t) in fichiers {
            let f = dossier.join(chemin);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, t).unwrap();
        }
    }

    struct Banc(tempfile::TempDir);

    impl Banc {
        fn new() -> Self {
            let b = Self(tempfile::tempdir().unwrap());
            poser(b.0.path(), &plugin("meteo", "1.2.0"));
            b
        }

        fn ecrire(&self, chemin: &str, t: impl ToString) -> &Self {
            poser(self.0.path(), &[(chemin.into(), t.to_string())]);
            self
        }

        fn lire(&self) -> Result<Fiche, String> {
            lire(self.0.path(), "0.1.0", None)
        }

        fn manifeste(&self, f: impl FnOnce(&mut Value)) -> Result<Fiche, String> {
            let mut v = lire_json(self.0.path(), "plugin.json").unwrap().unwrap();
            f(&mut v);
            self.ecrire("plugin.json", v).lire()
        }
    }

    #[test]
    fn a_whole_plugin_is_described_before_it_is_installed() {
        let b = Banc::new();
        let f = b.lire().unwrap();
        assert_eq!(
            (f.nom.as_str(), f.version.as_str(), f.auteur.as_str()),
            ("meteo", "1.2.0", "Léa")
        );
        assert_eq!(
            (f.licence.as_str(), f.site.as_str(), f.redistribuable),
            ("MIT", "https://a.fr", true)
        );
        let m: Vec<_> = f.modeles.iter().map(|m| (m.id.as_str(), m.genre)).collect();
        assert_eq!(
            m,
            [
                ("meteo:carte", Genre::Carte),
                ("meteo:tout", Genre::Canevas),
                ("meteo:tri", Genre::Flux)
            ]
        );
        assert_eq!(f.modeles[0].nom, "Météo");
        assert_eq!(f.modeles[0].description, "La météo.");
        assert_eq!(f.roles, ["Météorologue"]);
        assert_eq!(
            f.droits,
            [
                "Joindre https://meteo.fr, si tu l'accordes",
                "Écrire des fichiers du projet : *.csv"
            ]
        );
        assert_eq!((f.fichiers, f.icone), (1, false));
        let poids: usize = plugin("meteo", "1.2.0").iter().map(|(_, t)| t.len()).sum();
        assert_eq!(f.poids, poids as u64);
        assert_eq!(f.remarques, Vec::<String>::new());
        assert!(binome_core::plugins::est_empreinte(&f.empreinte));
        assert_eq!(f.adresse, None);
    }

    #[test]
    fn the_fingerprint_is_about_the_content_alone() {
        let (a, b) = (Banc::new(), Banc::new());
        let e = |b: &Banc| b.lire().unwrap().empreinte;
        assert_eq!(e(&a), e(&b));
        let avant = e(&b);
        fs::create_dir(b.0.path().join("vide")).unwrap();
        assert_eq!(e(&b), avant, "un dossier vide ne se zippe pas");
        let js = b.0.path().join(PART).join("fichiers/js/app.js");
        fs::set_permissions(&js, fs::Permissions::from_mode(0o755)).unwrap();
        assert_ne!(e(&b), avant);
        fs::set_permissions(&js, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(e(&b), avant);
        fs::rename(&js, js.with_file_name("app2.js")).unwrap();
        assert_ne!(e(&b), avant);
        a.ecrire(&format!("{PART}/fichiers/js/app.js"), "export const a = 2;");
        assert_ne!(e(&a), avant);
    }

    #[test]
    fn the_other_parts_are_named_and_the_ignored_ones_said() {
        let b = Banc::new();
        b.ecrire("skills/ciel/SKILL.md", "# Ciel")
            .ecrire("skills/vide/autre.md", "")
            .ecrire(
                "mcp.json",
                json!({ "mcpServers": { "radar": { "command": "uvx" }, "loin": {} } }),
            )
            .ecrire("hooks.json", "{}")
            .ecrire("assets/icon.png", "x");
        let f = b
            .manifeste(|v| {
                v["surprise"] = json!(1);
                v["extensions"][PART]["types"] = json!([]);
            })
            .unwrap();
        assert_eq!(
            (f.methodes, f.serveurs),
            (vec!["ciel".into()], vec!["radar".into()])
        );
        assert!(f.icone);
        assert_eq!(
            f.remarques,
            [
                "Clé inconnue de plugin.json, ignorée : « surprise ».",
                "Ce Binome ne connaît pas encore « types » : ignoré.",
                "Serveur MCP « loin » laissé de côté : il n'a pas de commande.",
                "Ses méthodes ne sont pas encore données aux agents.",
                "hooks.json est ignoré : Binome ne lance rien au nom d'un plugin.",
            ]
        );
        let b = Banc::new();
        b.ecrire(
            "mcp.json",
            json!({ "servers": { "radar": { "command": "a" } } }),
        );
        let f = b.lire().unwrap();
        assert_eq!((f.serveurs.len(), f.remarques.len()), (1, 0));
    }

    #[test]
    fn a_standard_plugin_without_our_part_is_read_too() {
        let d = tempfile::tempdir().unwrap();
        poser(
            d.path(),
            &[(
                "plugin.json".into(),
                json!({ "name": "nu", "version": "1", "repository": "https://b.fr" }).to_string(),
            )],
        );
        let f = lire(d.path(), "0.1.0", Some("https://c.fr/x".into())).unwrap();
        assert_eq!(f.modeles, []);
        assert_eq!((f.site.as_str(), f.redistribuable), ("https://b.fr", false));
        assert_eq!(f.adresse.as_deref(), Some("https://c.fr/x"));
    }

    #[test]
    fn a_bad_manifest_is_refused_with_its_reason() {
        let refus = |f: &dyn Fn(&mut Value)| Banc::new().manifeste(f).unwrap_err();
        assert!(refus(&|v| v["name"] = json!("../x")).contains("« name »"));
        assert!(refus(&|v| v["version"] = json!(" ")).contains("sa version"));
        let part =
            |cle: &'static str, x: Value| refus(&move |v| v["extensions"][PART][cle] = x.clone());
        assert!(part("format", json!(2)).contains("plus récente"));
        assert!(part("format", json!(0)).contains("son format"));
        assert!(part("format", Value::Null).contains("son format"));
        assert_eq!(
            part("binome", json!(">=0.2")),
            "Ce plugin demande Binome >=0.2 ; tu as la version 0.1.0."
        );
        assert!(part("binome", json!("^1")).contains("attendu"));
        let d = tempfile::tempdir().unwrap();
        assert!(
            lire(d.path(), "0.1.0", None)
                .unwrap_err()
                .contains("pas un plugin")
        );
        assert!(
            Banc::new()
                .ecrire("plugin.json", "{")
                .lire()
                .unwrap_err()
                .contains("illisible")
        );
    }

    #[test]
    fn versions_compare_by_number() {
        for (v, ok) in [
            (">=0.9", true),
            (">= 0.10.0", true),
            (">=0.10.2", true),
            (">=0.10.3", false),
            (">=0.11", false),
            (">=1", false),
        ] {
            assert_eq!(convient(v, "0.10.2"), Some(ok), "{v}");
        }
        for faux in ["1.0", ">=", ">=a", ">=1.2.3.4"] {
            assert_eq!(convient(faux, "0.10.2"), None, "{faux}");
        }
    }

    #[test]
    fn only_a_clear_licence_lets_it_travel() {
        for oui in ["MIT", "Apache-2.0", "MIT OR Apache-2.0", "Unlicense"] {
            assert!(redistribuable(oui), "{oui}");
        }
        for non in [
            "",
            "UNLICENSED",
            "Proprietary",
            "Propriétaire",
            "Tous droits réservés",
            "PolyForm-Noncommercial-1.0.0",
            "All Rights Reserved",
            "SEE LICENSE IN x",
        ] {
            assert!(!redistribuable(non), "{non}");
        }
    }

    #[test]
    fn a_broken_element_refuses_the_whole_plugin() {
        let refus = |chemin: &str, t: &str| {
            Banc::new()
                .ecrire(&format!("{PART}/{chemin}"), t)
                .lire()
                .unwrap_err()
        };
        assert_eq!(
            refus("modeles/x/carte.js", ""),
            "modeles/x : il manque modele.json"
        );
        assert!(
            refus(
                "modeles/x/modele.json",
                r#"{"id":"y","nom":"Y","version":1}"#
            )
            .contains("nom de son dossier")
        );
        assert!(
            refus(
                "modeles/x/modele.json",
                r#"{"id":"x","nom":"X","version":1,"flux":{}}"#
            )
            .contains("flux/")
        );
        assert!(
            refus(
                "modeles/x/modele.json",
                r#"{"id":"x","nom":"X","version":1,"manifeste":{"plugin":"autre"}}"#
            )
            .contains("autre plugin")
        );
        assert!(refus("flux/carte.json", &plugin("m", "1")[5].1).contains("à la fois"));
        assert!(refus("flux/Un Flux.json", "{}").contains("nom invalide"));
        assert!(refus("flux/a.json", "{}").starts_with("flux/a.json : "));
        assert!(refus("roles/A.json", "{}").contains("nom invalide"));
        assert!(refus("roles/a.json", "{}").starts_with("roles/a.json : "));
        assert!(refus("roles/a.json", r#"{"name":"Météorologue"}"#).contains("Météorologue"));
        assert!(
            refus(
                "modeles/carte/carte.css",
                &"a".repeat(MAX_TEXTE as usize + 1)
            )
            .contains("2 Mio")
        );
        assert!(
            refus("modeles/carte/carte.css", &"a".repeat(MAX_TEXTE as usize)).contains("1 Mio")
        );
        let b = Banc::new();
        fs::write(
            b.0.path().join(PART).join("modeles/carte/carte.css"),
            [0xff],
        )
        .unwrap();
        assert!(b.lire().unwrap_err().contains("pas du texte"));
        let b = Banc::new();
        symlink("/etc/passwd", b.0.path().join("lien")).unwrap();
        assert_eq!(
            b.lire().unwrap_err(),
            "« lien » est un lien ou un périphérique : refusé."
        );
    }

    #[test]
    fn too_many_elements_are_refused() {
        let b = Banc::new();
        // Un rôle est déjà là.
        for i in 1..=MAX_ELEMENTS {
            b.ecrire(
                &format!("{PART}/roles/r{i}.json"),
                json!({ "name": format!("R{i}") }),
            );
        }
        assert!(b.lire().unwrap_err().contains("plus de 200"));
        fs::remove_file(b.0.path().join(PART).join("roles/r1.json")).unwrap();
        assert!(
            b.lire().unwrap_err().contains("50 rôles"),
            "la borne des rôles prend la suite"
        );
    }

    #[test]
    fn the_models_carry_the_name_of_their_plugin() {
        let b = Banc::new();
        let m = modeles(b.0.path(), "meteo").unwrap();
        assert_eq!(m[0].manifeste["plugin"], "meteo");
        assert_eq!(
            (m[0].html.as_str(), m[0].js.as_str()),
            ("<p id=t></p>", "t.textContent = 1")
        );
        let cartes = &m[1].canevas.as_ref().unwrap().cartes;
        assert_eq!(cartes[0].modele, "meteo:carte");
        assert_eq!(cartes[0].etat["modele"], "carte", "l'état n'est pas touché");
        assert_eq!(cartes[1].modele, "kanban");
        assert_eq!(m[1].manifeste, Value::Null);
        assert_eq!(m[2].flux.as_ref().unwrap()["nom"], "Tri");

        // Sans fichiers à joindre, la carte est une copie qui se suffit.
        fs::remove_dir_all(b.0.path().join(PART).join("fichiers")).unwrap();
        assert!(modeles(b.0.path(), "meteo").unwrap()[0].manifeste["plugin"].is_null());
    }

    fn avec_fichier(b: &Banc, defaut: &str) {
        b.ecrire(
            &format!("{PART}/modeles/lire/modele.json"),
            json!({ "id": "lire", "nom": "Lire", "version": 1,
                "manifeste": { "fichiersEcrits": ["{{f}}"] }, "parametres": [
                { "nom": "f", "libelle": "F", "sorte": "fichier", "defaut": defaut },
                { "nom": "t", "libelle": "T", "sorte": "texte" }] }),
        );
    }

    /// Figée : un projet exporté la garde, un autre Binome la recalcule.
    #[test]
    fn the_fingerprint_never_changes_from_one_binome_to_the_next() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        fs::create_dir(d.path().join("bin")).unwrap();
        fs::write(d.path().join("a.txt"), "salut").unwrap();
        fs::write(d.path().join("bin/b"), "").unwrap();
        let mode = |f: &str, m| {
            fs::set_permissions(d.path().join(f), fs::Permissions::from_mode(m)).unwrap()
        };
        mode("a.txt", 0o644);
        mode("bin/b", 0o755);
        assert_eq!(
            parcourir(d.path()).unwrap().1,
            "5e2b3e6697a2caef5b048ac7b108e597fb6466c12d9d5ed6db9f4e5f74d80b2e"
        );
        assert_eq!(panne("coupé"), "Lecture du plugin impossible : coupé.");
    }

    #[test]
    fn a_file_still_to_choose_is_announced() {
        let b = Banc::new();
        avec_fichier(&b, "");
        let droits = b.lire().unwrap().droits;
        assert!(
            droits.contains(&"Écrire des fichiers du projet : celui que tu choisis".into()),
            "{droits:?}"
        );
        avec_fichier(&b, "a.csv");
        let droits = b.lire().unwrap().droits;
        assert!(
            droits.contains(&"Écrire des fichiers du projet : a.csv".into()),
            "{droits:?}"
        );
    }

    #[test]
    fn it_says_which_files_its_cards_open() {
        let lire = |regles: Value| {
            let b = Banc::new();
            avec_fichier(&b, "");
            b.manifeste(|v| v["extensions"][PART]["ouvre"] = regles)
        };
        let regle = |motif: &str, modele: &str, parametre: &str| json!({ "motif": motif, "modele": modele, "parametre": parametre });
        let bonne = regle("**/*.csv", "lire", "f");
        let f = lire(json!([bonne])).unwrap();
        assert_eq!(json!(f.ouvre), json!([bonne]));
        assert_eq!(f.remarques, Vec::<String>::new());
        assert_eq!(lire(Value::Null).unwrap().ouvre, []);
        assert_eq!(lire(json!(vec![&bonne; 50])).unwrap().ouvre.len(), 50);
        let refus = |v: Value| lire(v).unwrap_err();
        assert!(refus(json!(vec![&bonne; 51])).contains("50 règles"));
        assert!(refus(json!({})).contains("illisible"));
        assert!(refus(json!([regle("../x", "lire", "f")])).contains(".."));
        for (m, p) in [("carte", "f"), ("lire", "t"), ("lire", "x"), ("tri", "f")] {
            assert!(
                refus(json!([regle("*.csv", m, p)])).contains("n'est pas une carte"),
                "{m} {p}"
            );
        }
    }

    #[test]
    fn each_right_is_said_in_plain_words() {
        let dit = |v: Value| droits(&Manifest::lire(&v).unwrap());
        assert_eq!(dit(json!({})), Vec::<String>::new());
        assert_eq!(
            dit(
                json!({ "reseau": ["*"], "fichiers": ["a.txt", "b.txt"], "memoire": true,
                "flux": ["Tri"], "terminal": true, "navigateur": true })
            ),
            [
                "Joindre tout Internet, si tu l'accordes",
                "Lire des fichiers du projet : a.txt, b.txt",
                "Écrire dans la mémoire du projet",
                "Lancer des flux du projet : Tri",
                "Montrer un terminal, que toi seul ouvres",
                "Montrer le navigateur des agents",
            ]
        );
        let b = Banc::new();
        b.ecrire(&format!("{PART}/modeles/carte/carte.rs"), "fn x() {}");
        assert!(
            b.lire()
                .unwrap()
                .droits
                .contains(&"Compiler son code Rust dans un conteneur".into())
        );
    }

    #[test]
    fn what_a_version_asks_for_more_is_named() {
        let f = |droits: &[&str], serveurs: &[&str], methodes: &[&str]| {
            let l = |x: &[&str]| x.iter().map(|t| t.to_string()).collect();
            Fiche {
                droits: l(droits),
                serveurs: l(serveurs),
                methodes: l(methodes),
                ..Fiche::default()
            }
        };
        let avant = f(&["a", "b"], &["s"], &["m"]);
        assert!(f(&["b"], &["s"], &[]).droits_en_plus(&avant).is_empty());
        assert_eq!(
            f(&["a", "c"], &["s", "t"], &["n"]).droits_en_plus(&avant),
            ["c", "Serveur MCP : t", "Méthode : n"]
        );
    }
}
