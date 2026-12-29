//! Un projet dans un seul fichier, et retour (voir `docs/partage.md` § 1).
//!
//! ```text
//! nom.binome (zip)
//!   binome.json        genre, version, nom, date, agents, rôles
//!   projet.json        le document : son état, jamais son historique
//!   conversation.json  messages et canaux, si on les a demandés
//!   images/            celles que citent les messages
//!   pieces/            les documents que citent les cartes et les messages
//!   fichiers/          les fichiers du projet, sans ce qui a l'air d'un secret
//! ```
//!
//! Un historique et une base de données peuvent garder un secret effacé, ou
//! porter des accords : ni l'un ni l'autre ne voyagent. À l'import, tout est
//! refait à neuf par `binome_core::echange`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Seek, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use binome_core::echange::reconstruire;
use binome_core::images::reconnaitre;
use binome_core::plugins::{Retenu, est_empreinte, est_nom};
use binome_core::protocol::{Channel, ChatMessage, MessageStatus};
use binome_core::{ActorKind, new_id};
use binome_flux::Flux;
use binome_langue::tr;
use binome_store::coffre::Masque;
use binome_store::echange::{Apport, Preparation};
use binome_store::pieces::{DOSSIER, relever_empreintes};
use binome_store::roles::{self, Role};
use binome_store::settings::{validate_accent, validate_agents};
use binome_store::{ProjectAgent, ProjectInfo, Store};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use crate::cartes::pieces::Rangement;
use crate::chat::MAIN_CHANNEL;
use crate::plugins::depot::{Deja, Depot, DuProjet};

use super::archive::{Archive, Ecriture};
use super::{MAX_ECARTS, masquer};

/// La version du fichier. Un fichier plus récent est refusé avec un message ;
/// un plus ancien se convertit ici, à la lecture.
/// La version 2 a des plugins ; sans eux, le fichier reste en version 1, qu'un
/// Binome plus ancien ouvre.
pub(super) const VERSION: u64 = 2;
pub(super) const GENRE: &str = "projet";

const FICHE: &str = "binome.json";
const DOCUMENT: &str = "projet.json";
const CONVERSATION: &str = "conversation.json";
const IMAGES: &str = "images/";
const FICHIERS: &str = "fichiers/";
const PIECES: &str = "pieces/";
const PLUGINS: &str = "plugins/";
const MAX_PLUGINS: usize = 50;
/// Un JSON se lit en mémoire.
const MAX_JSON: u64 = 128 << 20;
const MAX_IMAGE: u64 = 64 << 20;
const MAX_AGENTS: usize = 100;
/// Un nom de projet ou d'agent.
const MAX_NAME: usize = 100;
const MAX_MESSAGES: usize = 20_000;

/// Ce que l'humain a choisi d'emporter.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct Choix {
    #[serde(default)]
    pub fichiers: bool,
    #[serde(default)]
    pub conversation: bool,
    /// Les plugins à emporter, par leur nom ; absent : tous ceux que leur
    /// licence permet de donner.
    pub plugins: Option<String>,
}

impl Choix {
    /// Ce plugin part-il en entier ? Une licence qui ne le permet pas l'emporte.
    pub fn emporte(&self, nom: &str, redistribuable: bool) -> bool {
        let voulu = |liste: &String| liste.split(',').any(|n| n == nom);
        redistribuable && self.plugins.as_ref().is_none_or(voulu)
    }
}

/// Un agent : ce qu'il est, rien de ce qu'il a le droit de faire.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Agent {
    id: String,
    nom: String,
    harness: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    modele: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    effort: Option<String>,
    /// Le nom de son rôle, parmi ceux de la fiche.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    consigne: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Fiche {
    binome: String,
    version: u64,
    nom: String,
    #[serde(default)]
    le: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    accent: Option<String>,
    #[serde(default)]
    agents: Vec<Agent>,
    #[serde(default)]
    roles: Vec<Role>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    plugins: Vec<Retenu>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Conversation {
    #[serde(default)]
    canaux: Vec<Channel>,
    #[serde(default)]
    messages: Vec<ChatMessage>,
}

/// Ce qui a été laissé de côté, en clair ; au-delà de la limite, seulement
/// compté.
#[derive(Debug, Default)]
pub(super) struct Ecarts {
    dits: Vec<String>,
    tus: usize,
}

impl Ecarts {
    pub fn dire(&mut self, texte: impl Into<String>) {
        if self.dits.len() < MAX_ECARTS {
            self.dits.push(texte.into());
        } else {
            self.tus += 1;
        }
    }

    pub fn rendre(mut self) -> Vec<String> {
        if self.tus > 0 {
            self.dits.push(tr!("… et {} de plus", self.tus));
        }
        self.dits
    }
}

/// Un nom de fichier qui sert d'habitude à garder un secret.
fn a_l_air_secret(nom: &str) -> bool {
    let n = nom.to_lowercase();
    let modele = [".example", ".exemple", ".sample", ".template"]
        .iter()
        .any(|f| n.ends_with(f));
    let env = (n == ".env" || n.starts_with(".env.")) && !modele;
    let exact = [
        ".netrc",
        ".npmrc",
        ".pypirc",
        ".git-credentials",
        ".ssh",
        ".aws",
        ".gnupg",
        ".docker",
        "credentials.json",
        "service-account.json",
        "secrets.json",
        "secrets.yml",
        "secrets.yaml",
        "secrets.toml",
    ];
    let debuts = ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"];
    let fins = [
        ".pem",
        ".key",
        ".p12",
        ".pfx",
        ".jks",
        ".keystore",
        ".kdbx",
        ".ppk",
        ".asc",
    ];
    env || exact.contains(&n.as_str())
        || debuts.iter().any(|d| n.starts_with(d))
        || fins.iter().any(|f| n.ends_with(f))
}

/// Ces dossiers ne voyagent jamais : `.git` garde tout l'historique du code (un
/// secret retiré y est encore) et des crochets, des programmes que git lance.
fn est_git(nom: &str) -> bool {
    nom.eq_ignore_ascii_case(".git")
}

/// Un fichier qui peut faire lancer un programme par un agent ou par Binome :
/// à regarder avant de travailler dans un projet reçu.
fn peut_lancer(chemin: &str) -> bool {
    // Où qu'il soit : un agent se lance aussi dans un sous-dossier.
    let noms = [
        ".binome",
        ".agents",
        ".claude",
        ".codex",
        ".gemini",
        ".cursor",
        ".vscode",
        ".mcp.json",
        ".envrc",
        ".opencode",
        "opencode.json",
        "opencode.jsonc",
        ".qwen",
    ];
    let mut morceaux = chemin.split('/');
    morceaux.any(|m| noms.contains(&m.to_lowercase().as_str()))
}

// --- Exporter -----------------------------------------------------------------

/// Ce qu'il faut pour exporter, déjà lu.
pub(super) struct Source<'a> {
    pub store: &'a Store,
    pub info: &'a ProjectInfo,
    pub roles: &'a [Role],
    pub masque: &'a Masque,
    /// Noms de fichiers et de dossiers laissés de côté (réglage des sauvegardes).
    pub exclus: &'a [String],
    /// Les plugins dont il se sert, et le dossier de ceux qu'on emporte.
    pub plugins: &'a [(Retenu, Option<PathBuf>)],
    pub le: String,
}

pub(super) fn exporter<W: Write + Seek>(
    s: &Source,
    choix: &Choix,
    z: &mut Ecriture<W>,
) -> Result<Vec<String>, String> {
    let dit = |e: &dyn std::fmt::Display| tr!("Export impossible : {e}.");
    let mut ecarts = Ecarts::default();
    let vrais: Vec<&ProjectAgent> = s.info.agents.iter().filter(|a| !a.de_passage()).collect();
    let role = |a: &ProjectAgent| roles::de(s.roles, a.role.as_deref()).cloned();
    let mut siens: Vec<Role> = Vec::new();
    for r in vrais.iter().filter_map(|a| role(a)) {
        if !siens.contains(&r) {
            siens.push(r);
        }
    }
    let fiche = Fiche {
        binome: GENRE.into(),
        version: if s.plugins.is_empty() { 1 } else { VERSION },
        nom: s.info.name.clone(),
        le: s.le.clone(),
        accent: s.info.accent.clone(),
        agents: vrais
            .iter()
            .map(|a| Agent {
                id: a.id.clone(),
                nom: a.name.clone(),
                harness: a.harness.clone(),
                modele: a.model.clone(),
                effort: a.effort.clone(),
                role: role(a).map(|r| r.name),
                consigne: a.overrides.agent_guidance.clone(),
            })
            .collect(),
        roles: siens,
        plugins: s.plugins.iter().map(|(r, _)| r.clone()).collect(),
    };
    z.json(FICHE, &masquer(s.masque, json!(fiche)))?;

    let doc = s.store.load_doc(&s.info.id).map_err(|e| dit(&e))?;
    let mut v = serde_json::to_value(doc.get_deep_value()).map_err(|e| dit(&e))?;
    if let Some(o) = v.as_object_mut() {
        // Elles nomment des agents d'ici, et réveilleraient ceux de là-bas.
        o.remove("observations");
    }
    let marque = masquer(s.masque, v.clone());
    if marque != v {
        ecarts.dire(tr!(
            "Un secret était écrit dans le projet : il est remplacé par son nom"
        ));
    }
    z.json(DOCUMENT, &marque)?;

    let mut citees = HashSet::new();
    relever_empreintes(&marque.to_string(), &mut citees);
    if s.store.historique(&s.info.id).is_ok_and(|h| h.is_some()) {
        ecarts.dire(tr!(
            "Les conversations importées de ChatGPT et de Claude restent ici"
        ));
    }
    if choix.conversation {
        exporter_conversation(s, z, &mut ecarts, &mut citees).map_err(|e| dit(&e))?;
    }
    exporter_pieces(s, z, &mut ecarts, citees)?;
    if choix.fichiers {
        exporter_fichiers(s, z, &mut ecarts)?;
    }
    for (r, contenu) in s.plugins {
        match contenu {
            Some(d) => exporter_plugin(&r.nom, d, z)?,
            None => ecarts.dire(tr!(
                "Plugin « {} » : seuls son nom et sa version sont dans le fichier",
                r.nom
            )),
        }
    }
    Ok(ecarts.rendre())
}

/// Le contenu d'un plugin, tel qu'il a été installé : son empreinte le prouvera.
fn exporter_plugin<W: Write + Seek>(
    nom: &str,
    dossier: &Path,
    z: &mut Ecriture<W>,
) -> Result<(), String> {
    let panne = |e: &dyn std::fmt::Display| tr!("Plugin « {nom} » illisible : {e}.");
    for e in WalkDir::new(dossier).min_depth(1).sort_by_file_name() {
        let e = e.map_err(|e| panne(&e))?;
        if !e.file_type().is_file() {
            continue;
        }
        let chemin = e.path().strip_prefix(dossier).unwrap_or(e.path());
        let executable = e
            .metadata()
            .is_ok_and(|m| m.permissions().mode() & 0o100 != 0);
        let f = fs::File::open(e.path()).map_err(|e| panne(&e))?;
        z.ajouter(
            &format!("{PLUGINS}{nom}/{}", chemin.display()),
            f,
            executable,
        )?;
    }
    Ok(())
}

fn exporter_conversation<W: Write + Seek>(
    s: &Source,
    z: &mut Ecriture<W>,
    ecarts: &mut Ecarts,
    citees: &mut HashSet<String>,
) -> Result<(), String> {
    let id = &s.info.id;
    let journal = s.store.journal(id).map_err(|e| e.to_string())?;
    let c = Conversation {
        canaux: journal.channels().map_err(|e| e.to_string())?,
        messages: journal
            .recent_messages(MAX_MESSAGES)
            .map_err(|e| e.to_string())?,
    };
    let mut vues = HashSet::new();
    for image in c.messages.iter().flat_map(|m| &m.images) {
        if !vues.insert(&image.id) {
            continue;
        }
        match s.store.lire_image(id, &image.id) {
            Ok((octets, _)) => z.ajouter(&format!("{IMAGES}{}", image.id), &octets[..], false)?,
            Err(_) => ecarts.dire(tr!("Image « {} » introuvable", image.name)),
        }
    }
    let conversation = masquer(s.masque, json!(c));
    relever_empreintes(&conversation.to_string(), citees);
    z.json(CONVERSATION, &conversation)
}

/// Les documents cités par ce qui part ; les autres restent. Une empreinte qui
/// n'est pas celle d'un document (un commit, une somme) ne dit rien.
fn exporter_pieces<W: Write + Seek>(
    s: &Source,
    z: &mut Ecriture<W>,
    ecarts: &mut Ecarts,
    citees: HashSet<String>,
) -> Result<(), String> {
    let rangement = Rangement::de(s.store, &s.info.id);
    let mut citees: Vec<String> = citees.into_iter().collect();
    citees.sort();
    for document in citees {
        let ouvrir = || rangement.ouvrir(&document).ok();
        let Some((f, taille)) = ouvrir() else {
            continue;
        };
        match s.masque.dans(f, taille) {
            Ok(false) => {}
            Ok(true) => {
                ecarts.dire(tr!(
                    "Un document des cartes contient un secret du coffre : il reste ici"
                ));
                continue;
            }
            Err(_) => {
                ecarts.dire(tr!("Un document des cartes est illisible"));
                continue;
            }
        }
        if let Some((f, _)) = ouvrir() {
            z.ajouter(&format!("{PIECES}{document}"), f, false)?;
        }
    }
    Ok(())
}

fn exporter_fichiers<W: Write + Seek>(
    s: &Source,
    z: &mut Ecriture<W>,
    ecarts: &mut Ecarts,
) -> Result<(), String> {
    if s.info.workdir.is_some() {
        ecarts.dire(tr!(
            "Le projet travaille dans un dossier à toi : ses fichiers restent chez toi"
        ));
        return Ok(());
    }
    let racine = s.store.root().join(&s.info.id).join("espace-agents");
    if !racine.is_dir() {
        return Ok(());
    }
    let mut parcours = WalkDir::new(&racine)
        .min_depth(1)
        .sort_by_file_name()
        .into_iter();
    while let Some(entree) = parcours.next() {
        let Ok(entree) = entree else {
            ecarts.dire(tr!("Un dossier illisible"));
            continue;
        };
        let nom = entree.file_name().to_string_lossy();
        let chemin = entree.path().strip_prefix(&racine).unwrap_or(entree.path());
        let dossier = entree.file_type().is_dir();
        let pourquoi = if est_git(&nom) {
            Some(tr!("l'historique du code ne voyage pas"))
        } else if s.exclus.iter().any(|x| *x == nom) {
            // Se refait tout seul : inutile de le dire.
            if dossier {
                parcours.skip_current_dir();
            }
            continue;
        } else if a_l_air_secret(&nom) {
            Some(tr!("il a l'air d'un secret"))
        } else if entree.file_type().is_symlink() {
            Some(tr!("c'est un lien"))
        } else if chemin.to_str().is_none() {
            Some(tr!("son nom est illisible"))
        } else {
            None
        };
        let texte = chemin.to_string_lossy();
        if let Some(pourquoi) = pourquoi {
            if dossier {
                parcours.skip_current_dir();
            }
            ecarts.dire(format!("{} : {pourquoi}", s.masque.mask(&texte)));
            continue;
        }
        if !entree.file_type().is_file() {
            continue;
        }
        let meta = entree.metadata().ok();
        let taille = meta.as_ref().map_or(0, |m| m.len());
        let ouvrir = || fs::File::open(entree.path());
        let secret = match ouvrir().and_then(|f| s.masque.dans(f, taille)) {
            Ok(dedans) => dedans || s.masque.mask(&texte) != texte,
            Err(_) => {
                ecarts.dire(format!("{texte} : illisible"));
                continue;
            }
        };
        if secret {
            ecarts.dire(tr!(
                "{} : il contient un secret du coffre",
                s.masque.mask(&texte)
            ));
            continue;
        }
        let executable = meta.is_some_and(|m| m.permissions().mode() & 0o100 != 0);
        let f = ouvrir().map_err(|e| tr!("Export impossible : {e}."))?;
        z.ajouter(&format!("{FICHIERS}{texte}"), f, executable)?;
    }
    Ok(())
}

// --- Importer -----------------------------------------------------------------

/// Ce qu'il faut savoir d'ici pour importer.
pub(super) struct Ici<'a> {
    pub store: &'a Store,
    pub roles: &'a [Role],
    /// Le harness d'un agent dont celui-ci n'existe pas ici.
    pub harness: Option<String>,
    pub connus: &'a dyn Fn(&str) -> bool,
}

/// Un projet importé, et tout ce qu'il faut en savoir.
#[derive(Debug, Serialize)]
pub(crate) struct Importe {
    pub projet: ProjectInfo,
    pub elements: usize,
    pub cartes: usize,
    pub reseau: usize,
    pub documents: usize,
    pub flux: usize,
    pub messages: usize,
    pub fichiers: usize,
    /// À relire avant de travailler dans ce projet.
    pub attention: Vec<String>,
    pub ecarts: Vec<String>,
    pub plugins: Vec<DuProjet>,
    /// Les rôles que ce PC n'avait pas.
    #[serde(skip)]
    pub roles: Vec<Role>,
}

fn lire_fiche(v: Value) -> Result<Fiche, String> {
    let genre = v["binome"].as_str().unwrap_or_default().to_string();
    if genre == super::partage::GENRE {
        return Err(tr!("Ce fichier contient des cartes, des flux ou des rôles, pas un projet : ouvre-le depuis Modèles.").into());
    }
    if genre != GENRE {
        return Err(tr!("Ce fichier n'est pas un projet exporté par Binome.").into());
    }
    super::verifier_version(&v, VERSION)?;
    serde_json::from_value(v).map_err(|e| tr!("La fiche du projet est illisible : {e}."))
}

/// Les agents, l'id d'ici de chacun, et les rôles à ajouter.
type Agents = (Vec<ProjectAgent>, HashMap<String, String>, Vec<Role>);

/// Les agents du fichier, avec des ids d'ici ; rend aussi les rôles à ajouter.
fn agents(fiche: &mut Fiche, ici: &Ici, ecarts: &mut Ecarts) -> Result<Agents, String> {
    let mut ids = HashMap::new();
    let mut out: Vec<ProjectAgent> = Vec::new();
    let mut neufs: Vec<Role> = Vec::new();
    if fiche.agents.len() > MAX_AGENTS {
        return Err(tr!("Un projet a {MAX_AGENTS} agents au plus."));
    }
    for a in fiche.agents.drain(..) {
        let connu = (ici.connus)(&a.harness);
        let Some(harness) = connu.then(|| a.harness.clone()).or(ici.harness.clone()) else {
            ecarts.dire(tr!(
                "Agent « {} » : « {} » est inconnu ici, et aucun agent par défaut n'est choisi",
                a.nom,
                a.harness
            ));
            continue;
        };
        let mut neuf = ProjectAgent::new(&harness, Default::default());
        neuf.name = a.nom.trim().chars().take(MAX_NAME).collect();
        if connu {
            neuf.model = a.modele;
            neuf.effort = a.effort;
        } else {
            ecarts.dire(tr!(
                "Agent « {} » : « {} » est inconnu ici, il passe par « {harness} »",
                a.nom,
                a.harness
            ));
        }
        neuf.overrides.agent_guidance = a.consigne.filter(|c| !c.trim().is_empty()).map(|c| {
            c.chars()
                .take(binome_store::heritage::MAX_AGENT_GUIDANCE)
                .collect()
        });
        if let Some(nom) = &a.role {
            let deja = roles::nomme(ici.roles, nom).or_else(|| roles::nomme(&neufs, nom));
            neuf.role = match (deja, roles::nomme(&fiche.roles, nom)) {
                (Some(r), _) => Some(r.id.clone()),
                (None, Some(r)) => {
                    let mut r = r.clone();
                    r.id = new_id();
                    let id = r.id.clone();
                    neufs.push(r);
                    Some(id)
                }
                (None, None) => None,
            };
        }
        ids.insert(a.id, neuf.id.clone());
        out.push(neuf);
    }
    validate_agents(&out)?;
    let tous: Vec<Role> = ici.roles.iter().chain(&neufs).cloned().collect();
    if let Err(e) = roles::validate(&tous) {
        ecarts.dire(tr!("Rôles non repris : {e}"));
        for a in &mut out {
            a.role = a
                .role
                .take()
                .filter(|r| ici.roles.iter().any(|i| i.id == *r));
        }
        neufs.clear();
    }
    Ok((out, ids, neufs))
}

/// Les flux du document, avec leur id ; ceux qui ne vont pas sont dits.
fn lire_flux(document: &Value, ecarts: &mut Ecarts) -> Vec<(String, Flux)> {
    let tous = document["flux"].as_object();
    let mut out: Vec<(String, Flux)> = Vec::new();
    for (id, brut) in tous.into_iter().flatten() {
        let sur = id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        let lu = super::flux_range(brut).and_then(|f| {
            let pris = out.iter().any(|(_, x)| x.slug() == f.slug());
            match (sur, pris) {
                (true, false) => Ok(f),
                (false, _) => Err(tr!("son id est illisible").into()),
                _ => Err(tr!("un autre a le même nom").into()),
            }
        });
        match lu {
            Ok(f) => out.push((id.clone(), f)),
            Err(e) => {
                let nom: String = brut["nom"]
                    .as_str()
                    .unwrap_or(id)
                    .chars()
                    .take(60)
                    .collect();
                ecarts.dire(tr!("Flux « {nom} » : {e}"));
            }
        }
    }
    out
}

/// Les messages, rattachés aux agents d'ici. Ce qui tournait ne tourne plus.
fn lire_conversation(
    v: Value,
    ids: &HashMap<String, String>,
    images: &HashSet<String>,
    ecarts: &mut Ecarts,
) -> Conversation {
    let mut c: Conversation = match serde_json::from_value(v) {
        Ok(c) => c,
        Err(e) => {
            ecarts.dire(tr!("Conversation illisible : {e}"));
            return Conversation::default();
        }
    };
    let ici = |id: &str| ids.get(id).cloned().unwrap_or_else(|| id.to_string());
    let id_sur = |id: &str| (1..=64).contains(&id.len()) && !id.chars().any(char::is_control);
    let mut noms = HashSet::new();
    c.canaux.truncate(MAX_AGENTS);
    c.canaux.retain(|x| {
        id_sur(&x.id)
            && x.id != MAIN_CHANNEL
            && noms.insert(x.id.clone())
            && noms.insert(format!("nom:{}", x.name.to_lowercase()))
    });
    for x in &mut c.canaux {
        x.members = x
            .members
            .iter()
            .filter_map(|m| ids.get(m).cloned())
            .collect();
        x.created_by = ici(&x.created_by);
    }
    let canaux: HashSet<&str> = c
        .canaux
        .iter()
        .map(|x| x.id.as_str())
        .chain([MAIN_CHANNEL])
        .collect();
    let avant = c.messages.len();
    let mut vus = HashSet::new();
    let garde = |m: &ChatMessage| id_sur(&m.id) && canaux.contains(m.channel.as_str());
    c.messages.retain(|m| garde(m) && vus.insert(m.id.clone()));
    c.messages.truncate(MAX_MESSAGES);
    if c.messages.len() < avant {
        ecarts.dire(tr!("Messages illisibles : {}", avant - c.messages.len()));
    }
    for m in &mut c.messages {
        if m.author_kind == ActorKind::Agent {
            m.author_id = ici(&m.author_id);
        }
        if m.status == MessageStatus::Streaming {
            m.status = MessageStatus::Cancelled;
        }
        m.images.retain(|i| images.contains(&i.id));
    }
    c
}

pub(super) fn importer<R: Read + Seek>(
    ici: &Ici,
    mut a: Archive<R>,
    preparation: &Preparation,
) -> Result<Importe, String> {
    let Some(fiche) = a.json(FICHE, MAX_JSON)? else {
        return Err(tr!("Ce fichier n'est pas un projet exporté par Binome.").into());
    };
    let mut fiche = lire_fiche(fiche)?;
    let document = a
        .json(DOCUMENT, MAX_JSON)?
        .ok_or(tr!("Il manque le document du projet dans ce fichier."))?;
    let mut ecarts = Ecarts::default();
    let (agents, ids, roles) = agents(&mut fiche, ici, &mut ecarts)?;
    let flux = lire_flux(&document, &mut ecarts);

    let fichiers = extraire_fichiers(&mut a, preparation.dossier(), &mut ecarts)?;
    let images = extraire_images(&mut a, preparation.dossier(), &mut ecarts)?;
    extraire_pieces(&mut a, preparation.dossier(), &mut ecarts)?;
    let conversation = match a.json(CONVERSATION, MAX_JSON)? {
        Some(v) => lire_conversation(v, &ids, &images, &mut ecarts),
        None => Conversation::default(),
    };

    let mut attention = Vec::new();
    let lanceurs: Vec<&str> = fichiers
        .iter()
        .filter(|f| peut_lancer(f))
        .map(String::as_str)
        .take(10)
        .collect();
    if !lanceurs.is_empty() {
        attention.push(tr!(
            "Ces fichiers peuvent faire lancer des commandes, relis-les : {}.",
            lanceurs.join(", ")
        ));
    }
    if agents.iter().any(|a| a.overrides.agent_guidance.is_some()) || !roles.is_empty() {
        attention.push(
            tr!(
                "Des agents arrivent avec leurs consignes : relis-les dans les réglages du projet."
            )
            .into(),
        );
    }

    let mut nom: String = fiche.nom.trim().chars().take(MAX_NAME).collect();
    // Deux projets du même nom ne se distingueraient pas à l'accueil.
    let projets = ici.store.list_projects().map_err(|e| e.to_string())?;
    if projets.iter().any(|p| p.name == nom) {
        nom.push_str(tr!(" (importé)"));
    }
    let messages = conversation.messages.len();
    let apport = Apport {
        accent: fiche.accent.filter(|a| validate_accent(Some(a)).is_ok()),
        canaux: conversation.canaux,
        messages: conversation.messages,
    };
    let mut bilan = Default::default();
    let projet = ici
        .store
        .importer_projet(&nom, agents, preparation, apport, |doc| {
            bilan = reconstruire(doc, &document, &ids)?;
            for (id, f) in &flux {
                binome_flux::doc::creer_sous(doc, id, f)?;
                super::a_relire(doc, id)?;
            }
            Ok(())
        })
        .map_err(|e| tr!("Import impossible : {e}."))?;
    if bilan.reseau > 0 {
        attention.push(tr!(
            "Cartes qui veulent aller sur Internet : {}. Chacune te le demandera.",
            bilan.reseau
        ));
    }
    if !flux.is_empty() {
        attention.push(tr!(
            "Flux à relire et valider avant qu'ils tournent : {}.",
            flux.len()
        ));
    }
    bilan.ecarts.into_iter().for_each(|e| ecarts.dire(e));
    let retenus = lire_plugins(
        fiche.plugins,
        ici.store,
        &mut a,
        &mut attention,
        &mut ecarts,
    );
    let projet = ici
        .store
        .update_project(&projet.id, |p| p.plugins = retenus)
        .map_err(|e| e.to_string())?;
    let doc = ici.store.load_doc(&projet.id).map_err(|e| e.to_string())?;
    let plugins = Depot::de(ici.store).du_projet(&projet, &doc);
    Ok(Importe {
        plugins,
        projet,
        elements: bilan.elements,
        cartes: bilan.cartes,
        reseau: bilan.reseau,
        documents: bilan.documents,
        flux: flux.len(),
        messages,
        fichiers: fichiers.len(),
        attention,
        ecarts: ecarts.rendre(),
        roles,
    })
}

/// Les plugins du projet : ceux qui sont ici servent ; les autres, venus dans
/// le fichier, attendent que l'humain les installe.
fn lire_plugins<R: Read + Seek>(
    recus: Vec<Retenu>,
    store: &Store,
    a: &mut Archive<R>,
    attention: &mut Vec<String>,
    ecarts: &mut Ecarts,
) -> Vec<Retenu> {
    let depot = Depot::de(store);
    let mut gardes: Vec<Retenu> = Vec::new();
    for mut r in recus.into_iter().take(MAX_PLUGINS) {
        let bon = est_nom(&r.nom)
            && est_empreinte(&r.empreinte)
            && r.version.chars().count() <= MAX_NAME
            && !r.version.chars().any(char::is_control)
            && !gardes.iter().any(|g| g.nom == r.nom);
        if !bon {
            ecarts.dire(tr!("Un plugin mal nommé"));
            continue;
        }
        r.allume = true;
        r.adresse = r
            .adresse
            .filter(|a| a.starts_with("https://") && a.len() <= 2000);
        let dossier = format!("{PLUGINS}{}/", r.nom);
        if depot.contenu(&r.nom, &r.empreinte).is_none() && !a.sous(&dossier).is_empty() {
            match depot.examiner_part(a, &dossier, r.adresse.clone()) {
                Ok(f) if f.empreinte == r.empreinte && f.nom == r.nom => {
                    if depot.deja(&f) == Some(Deja::AutreContenu) {
                        attention.push(tr!(
                            "Plugin « {} » : tu as déjà la version {}, avec un autre contenu.",
                            f.nom,
                            f.version
                        ));
                    }
                }
                Ok(f) => {
                    depot.oublier(&f.empreinte);
                    ecarts.dire(tr!(
                        "Plugin « {} » : son contenu n'est pas celui annoncé",
                        r.nom
                    ));
                }
                Err(e) => ecarts.dire(tr!("Plugin « {} » : {e}", r.nom)),
            }
        }
        gardes.push(r);
    }
    gardes
}

fn extraire_fichiers<R: Read + Seek>(
    a: &mut Archive<R>,
    vers: &Path,
    ecarts: &mut Ecarts,
) -> Result<Vec<String>, String> {
    let (git, gardes): (Vec<String>, Vec<String>) = a
        .sous(FICHIERS)
        .into_iter()
        .partition(|n| n.split('/').any(est_git));
    if !git.is_empty() {
        ecarts.dire(tr!(
            "Fichiers de git refusés, ils peuvent lancer des programmes : {}",
            git.len()
        ));
    }
    if !gardes.is_empty() {
        a.extraire(FICHIERS, &gardes, &vers.join("espace-agents"))?;
    }
    Ok(gardes)
}

/// Les documents des cartes : chacun doit être celui que dit son nom.
fn extraire_pieces<R: Read + Seek>(
    a: &mut Archive<R>,
    vers: &Path,
    ecarts: &mut Ecarts,
) -> Result<(), String> {
    let (bons, autres): (Vec<String>, Vec<String>) =
        a.sous(PIECES).into_iter().partition(|n| est_empreinte(n));
    let mut refuses = autres.len();
    if !bons.is_empty() {
        let dossier = vers.join(DOSSIER);
        a.extraire(PIECES, &bons, &dossier)?;
        for nom in &bons {
            let chemin = dossier.join(nom);
            let panne = |e: std::io::Error| tr!("Écriture impossible : {e}.");
            let mut calcul = Sha256::new();
            let mut f = fs::File::open(&chemin).map_err(panne)?;
            std::io::copy(&mut f, &mut calcul).map_err(panne)?;
            let vraie: String = calcul
                .finalize()
                .iter()
                .map(|o| format!("{o:02x}"))
                .collect();
            if vraie != *nom {
                fs::remove_file(&chemin).map_err(panne)?;
                refuses += 1;
            }
        }
    }
    if refuses > 0 {
        ecarts.dire(tr!("Documents des cartes abîmés : {refuses}"));
    }
    Ok(())
}

/// Les images : leur contenu dit leur type, comme quand on les joint.
fn extraire_images<R: Read + Seek>(
    a: &mut Archive<R>,
    vers: &Path,
    ecarts: &mut Ecarts,
) -> Result<HashSet<String>, String> {
    let mut gardees = HashSet::new();
    let dossier = vers.join("images");
    for nom in a.sous(IMAGES) {
        let octets = a
            .octets(&format!("{IMAGES}{nom}"), MAX_IMAGE)?
            .unwrap_or_default();
        let (id, extension) = nom.split_once('.').unwrap_or_default();
        let id_sur =
            !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric());
        if !id_sur || reconnaitre(&octets).ok().map(|s| s.extension()) != Some(extension) {
            ecarts.dire(tr!("Image « {nom} » illisible"));
            continue;
        }
        fs::create_dir_all(&dossier)
            .and_then(|()| fs::write(dossier.join(&nom), octets))
            .map_err(|e| tr!("Écriture impossible : {e}."))?;
        gardees.insert(nom);
    }
    Ok(gardees)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_launches_programs_is_found_anywhere() {
        for oui in [
            ".mcp.json",
            ".claude/settings.json",
            "app/.Claude/settings.json",
            "a/b/.vscode/tasks.json",
            "sous/.envrc",
            "opencode.json",
            ".agents/hooks.json",
        ] {
            assert!(peut_lancer(oui), "{oui}");
        }
        for non in ["", "src/main.rs", "claude/x", "a/mcp.json", ".claude2/x"] {
            assert!(!peut_lancer(non), "{non}");
        }
    }
}
