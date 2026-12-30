//! Les modules Rust des cartes (voir `docs/rust.md`) : compilés vers WASM dans
//! un conteneur dès que leur code change, gardés par empreinte. Une carte montre
//! le module de son code ou, s'il ne se compile pas, le dernier qui marchait.
//! Les programmes des flux se compilent et se gardent de même.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use binome_agents::acp::AcpCommand;
use binome_core::cartes::{self, Carte};
use binome_core::modeles::module_livre;
use binome_core::ops;
use binome_core::protocol::ServerMsg;
use binome_core::rust::{self, Diagnostic, Sorte};
use binome_langue::{dire, texte, tr};
use binome_store::Store;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::process::Command;

use crate::cartes::Erreur;
use crate::depot::lancer::{Sortie, dernieres, executer_au_plus, retirer};
use crate::room::{ENGINE_CONN, Room};

/// Compile, ou prend les dépendances.
pub(crate) const COMPILER: &str = include_str!("compiler.sh");
/// Une compilation ne dure pas plus : dix minutes.
const DELAI: Duration = Duration::from_secs(600);
/// Un module plus lourd (8 Mio) ne passe pas dans la page ; un programme non plus.
const MODULE_MAX: usize = 8_388_608;
/// Ce que Cargo écrit, module compris (16 Mio).
const SORTIE_MAX: usize = 16_777_216;
/// Les modules gardés en plus de ceux des cartes du projet.
const ANCIENS_MAX: usize = 40;

/// Une compilation à la fois sur le PC : elles prennent tous les cœurs.
static UNE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Retient les compilations le temps d'un ménage ; `None` : l'une est en cours.
pub(crate) fn pause() -> Option<tokio::sync::MutexGuard<'static, ()>> {
    UNE.try_lock().ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Phase {
    Compile,
    Prete,
    /// Le code ne se compile pas.
    Echec,
    /// Rien n'a pu être compilé : la raison le dit.
    Impossible,
}

/// Où en est le module d'une carte, tel que l'interface le reçoit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Etat {
    pub(crate) phase: Phase,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) erreurs: Vec<Diagnostic>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) raison: String,
    /// La carte tourne avec le dernier module qui marchait.
    pub(crate) ancien: bool,
    /// Le module que reçoit la page, nommé par ses octets : tant qu'il ne change
    /// pas, la carte n'a pas à se recharger.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) module: String,
}

impl Etat {
    fn nouveau(phase: Phase, raison: impl Into<String>) -> Etat {
        Etat {
            phase,
            erreurs: Vec::new(),
            raison: raison.into(),
            ancien: false,
            module: String::new(),
        }
    }

    /// En mots, pour un agent.
    pub(crate) fn decrire(&self) -> String {
        let dit = match self.phase {
            Phase::Compile => tr!("en compilation").to_string(),
            Phase::Prete => tr!("compilé").to_string(),
            Phase::Echec => tr!("ne se compile pas (erreurs_carte)").to_string(),
            Phase::Impossible => tr!("pas compilé : {}", self.raison),
        };
        if self.ancien {
            tr!("{dit} ; la carte garde le dernier module qui marchait")
        } else {
            dit
        }
    }
}

/// Un module et son état.
pub(crate) struct Vu {
    pub(crate) octets: Option<Vec<u8>>,
    pub(crate) etat: Etat,
}

impl Vu {
    /// Ce que la page de la carte en reçoit.
    pub(crate) fn pour_la_page(&self) -> Value {
        match &self.octets {
            Some(o) => json!({ "module": B64.encode(o) }),
            // La page se rechargera avec son module : elle l'attend sans erreur.
            None if self.etat.phase == Phase::Compile => json!({ "attente": true }),
            None => json!({ "raison": match self.etat.phase {
                Phase::Impossible => &self.etat.raison,
                _ => tr!("Le module Rust ne se compile pas encore."),
            } }),
        }
    }
}

/// Les compilations d'une salle : l'empreinte demandée et où elle en est.
#[derive(Default)]
pub(crate) struct Compilations {
    etats: Mutex<HashMap<String, (String, Etat)>>,
}

impl Compilations {
    fn poser(&self, carte: &str, empreinte: &str, etat: Etat) {
        let v = (empreinte.to_string(), etat);
        self.etats.lock().unwrap().insert(carte.to_string(), v);
    }

    fn lu(&self, carte: &str, empreinte: &str) -> Option<Etat> {
        let etats = self.etats.lock().unwrap();
        let (e, etat) = etats.get(carte)?;
        (e == empreinte).then(|| etat.clone())
    }
}

fn nom_du_module(octets: &[u8]) -> String {
    Sha256::digest(octets)[..8]
        .iter()
        .map(|o| format!("{o:02x}"))
        .collect()
}

fn sha(morceaux: &[&str]) -> String {
    let mut h = Sha256::new();
    for m in morceaux {
        h.update(m.len().to_le_bytes());
        h.update(m);
    }
    h.finalize().iter().map(|o| format!("{o:02x}")).collect()
}

/// `GET /api/rust/crates` : des crates connues, à permettre dans les réglages.
pub(crate) async fn crates_connues() -> axum::Json<Value> {
    let liste = rust::CONNUES.map(
        |(crate_, role, licence)| json!({ "crate": crate_, "role": dire(role), "licence": dire(licence) }),
    );
    axum::Json(json!(liste))
}

/// Ce que gardent les compilations d'un projet ; effacé avec lui.
pub(crate) fn dossier(store: &Store, projet: &str) -> PathBuf {
    store.root().join(".conteneurs").join("rust").join(projet)
}

/// Les modules gardés d'un projet. Seul le moteur y écrit : les conteneurs ne
/// voient que `home`, à côté.
struct Garde {
    base: PathBuf,
}

impl Garde {
    fn module(&self, empreinte: &str) -> PathBuf {
        self.base.join("modules").join(empreinte)
    }

    /// Le fichier qui nomme le dernier bon module d'une carte. L'id vient du
    /// document : il ne fait pas un chemin.
    fn bon(&self, carte: &str) -> PathBuf {
        self.base.join("bons").join(sha(&[carte]))
    }

    /// Le dernier module qui marchait dans cette carte.
    fn dernier_bon(&self, carte: &str) -> Option<Vec<u8>> {
        let empreinte = std::fs::read_to_string(self.bon(carte)).ok()?;
        std::fs::read(self.module(&empreinte)).ok()
    }

    fn retenir(&self, carte: &str, empreinte: &str, octets: &[u8]) -> std::io::Result<()> {
        let bon = self.bon(carte);
        // Sans changement, rien ne s'écrit : la page se relit souvent.
        if std::fs::read_to_string(&bon).is_ok_and(|e| e == empreinte) {
            return Ok(());
        }
        // Un module livré avec Binome n'est pas encore gardé ici.
        if !self.module(empreinte).exists() {
            self.ranger(empreinte, octets)?;
        }
        std::fs::create_dir_all(self.base.join("bons"))?;
        std::fs::write(bon, empreinte)
    }

    fn ranger(&self, empreinte: &str, octets: &[u8]) -> std::io::Result<()> {
        std::fs::create_dir_all(self.base.join("modules"))?;
        std::fs::write(self.module(empreinte), octets)
    }

    /// Ne garde que les modules des `cartes` et les plus récents des autres.
    fn trier(&self, cartes: &[String]) {
        let bons = self.base.join("bons");
        let vivants: HashSet<PathBuf> = cartes.iter().map(|c| self.bon(c)).collect();
        let mut servent = HashSet::new();
        for f in fichiers(&bons) {
            if !vivants.contains(&f) {
                let _ = std::fs::remove_file(&f);
            } else if let Ok(e) = std::fs::read_to_string(&f) {
                servent.insert(self.module(&e));
            }
        }
        let mut autres: Vec<(SystemTime, PathBuf)> = fichiers(&self.base.join("modules"))
            .into_iter()
            .filter(|f| !servent.contains(f))
            .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f)))
            .collect();
        autres.sort_unstable_by(|a, b| b.cmp(a));
        for (_, f) in autres.iter().skip(ANCIENS_MAX) {
            let _ = std::fs::remove_file(f);
        }
    }
}

fn fichiers(dossier: &Path) -> Vec<PathBuf> {
    let lus = std::fs::read_dir(dossier).into_iter().flatten().flatten();
    lus.map(|e| e.path()).collect()
}

/// La place d'un dossier, en Mio, sans suivre de lien.
fn place(dossier: &Path) -> u64 {
    let octets: u64 = walkdir::WalkDir::new(dossier)
        .into_iter()
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum();
    octets / (1024 * 1024)
}

/// Les premiers octets de ce qui se compile.
fn signature(sorte: Sorte) -> &'static [u8] {
    match sorte {
        Sorte::Carte => b"\0asm",
        Sorte::Programme => b"\x7fELF",
    }
}

/// Le module qu'a rendu la compilation, après ce qu'a dit Cargo.
fn module_rendu(s: &Sortie, sorte: Sorte) -> Result<Vec<u8>, Etat> {
    let texte = String::from_utf8_lossy(&s.sortie);
    if s.bonne() {
        let ligne = texte.lines().rev().find(|l| !l.is_empty());
        let v: Value = ligne
            .and_then(|l| serde_json::from_str(l).ok())
            .unwrap_or_default();
        let octets = v["module"].as_str().and_then(|m| B64.decode(m).ok());
        let octets = octets.filter(|o| o.starts_with(signature(sorte)));
        return match octets {
            Some(o) if o.len() <= MODULE_MAX => Ok(o),
            Some(_) => Err(Etat::nouveau(Phase::Impossible, dire(TROP_LOURD))),
            None => Err(Etat::nouveau(
                Phase::Impossible,
                tr!("la compilation n'a pas rendu de module."),
            )),
        };
    }
    if s.coupee {
        return Err(Etat::nouveau(Phase::Impossible, dire(TROP_LOURD)));
    }
    let erreurs = rust::erreurs(&texte);
    Err(if erreurs.is_empty() {
        Etat::nouveau(Phase::Impossible, dernieres(&s.erreur))
    } else {
        Etat {
            erreurs,
            ..Etat::nouveau(Phase::Echec, "")
        }
    })
}

const TROP_LOURD: &str = texte!("le module compilé dépasse 8 Mio.");

/// Les erreurs d'un programme, pour celui qui lit le flux.
fn en_texte(e: &Etat) -> String {
    if e.erreurs.is_empty() {
        return tr!("Le programme Rust n'a pas pu être compilé : {}", e.raison);
    }
    let lignes = e.erreurs.iter().map(|d| {
        let lieu = d.ligne.map_or_else(String::new, |l| {
            let colonne = d
                .colonne
                .map_or_else(String::new, |c| format!(", colonne {c}"));
            format!("main.rs, ligne {l}{colonne} : ")
        });
        let aide = if d.aide.is_empty() {
            String::new()
        } else {
            tr!("\n  aide : {}", d.aide)
        };
        format!("\n{lieu}{}{aide}", d.message)
    });
    tr!("Le programme Rust ne se compile pas.").to_string() + &lignes.collect::<String>()
}

/// La compilation n'a échoué que parce qu'une crate n'est pas encore là.
fn manque_une_crate(s: &Sortie) -> bool {
    s.code != 0 && s.erreur.contains("--offline")
}

impl Room {
    fn garde_rust(&self) -> Garde {
        Garde {
            base: self.chat().dossier_rust(),
        }
    }

    /// Le `Cargo.toml` et l'empreinte de ce qui se compile.
    fn cargo_rust(
        &self,
        sorte: Sorte,
        crates: &[String],
        source: &str,
    ) -> Result<(String, String), String> {
        let (permises, _) = self.chat().reglages_rust();
        let cargo = rust::cargo_toml(sorte, crates, &permises)?;
        let [(_, lib), (_, json)] = rust::CRATE_BINOME;
        let empreinte = sha(&[&cargo, source, lib, json]);
        Ok((cargo, empreinte))
    }

    fn empreinte_rust(&self, carte: &Carte) -> Result<(String, String), String> {
        self.cargo_rust(Sorte::Carte, &carte.manifeste.crates, &carte.code.rust)
    }

    /// Le programme Rust d'une étape de flux, compilé s'il ne l'est pas déjà.
    pub(crate) async fn programme_rust(
        &self,
        crates: &[String],
        source: &str,
    ) -> Result<Vec<u8>, String> {
        let (cargo, empreinte) = self.cargo_rust(Sorte::Programme, crates, source)?;
        // À part des modules des cartes : les uns ne chassent pas les autres.
        let garde = Garde {
            base: self.garde_rust().base.join("programmes"),
        };
        let garde_ou_rien = || {
            let octets = std::fs::read(garde.module(&empreinte)).ok()?;
            // Le plus récent est le dernier lancé.
            let _ = garde.ranger(&empreinte, &octets);
            Some(octets)
        };
        if let Some(octets) = garde_ou_rien() {
            return Ok(octets);
        }
        let _une = UNE.lock().await;
        // Une autre étape vient peut-être de le compiler.
        if let Some(octets) = garde_ou_rien() {
            return Ok(octets);
        }
        let octets = self
            .compiler(Sorte::Programme, &cargo, source)
            .await
            .map_err(|e| en_texte(&e))?;
        garde
            .ranger(&empreinte, &octets)
            .map_err(|e| tr!("Programme Rust non rangé : {e}."))?;
        garde.trier(&[]);
        Ok(octets)
    }

    /// Le module Rust d'une carte et son état ; le compile s'il manque.
    /// `None` : la carte n'a pas de Rust.
    pub(crate) fn module_rust(&self, id: &str, carte: &Carte) -> Option<Vu> {
        if carte.code.rust.trim().is_empty() {
            return None;
        }
        let garde = self.garde_rust();
        let (pret, etat) = match self.empreinte_rust(carte) {
            Err(raison) => (None, Etat::nouveau(Phase::Impossible, raison)),
            Ok((_, empreinte)) => {
                let livre = module_livre(&carte.code.rust).map(<[u8]>::to_vec);
                match livre.or_else(|| std::fs::read(garde.module(&empreinte)).ok()) {
                    Some(o) => {
                        if let Err(e) = garde.retenir(id, &empreinte, &o) {
                            tracing::warn!("module Rust non retenu : {e}");
                        }
                        (Some(o), Etat::nouveau(Phase::Prete, ""))
                    }
                    None => (None, self.compiler_rust(id, &empreinte)),
                }
            }
        };
        let ancien = pret.is_none().then(|| garde.dernier_bon(id)).flatten();
        let ancien_sert = ancien.is_some();
        let octets = pret.or(ancien);
        Some(Vu {
            etat: Etat {
                ancien: ancien_sert,
                module: octets.as_deref().map_or_else(String::new, nom_du_module),
                ..etat
            },
            octets,
        })
    }

    /// Où en est cette compilation ; la lance si elle ne l'a pas été.
    fn compiler_rust(&self, id: &str, empreinte: &str) -> Etat {
        if let Some(etat) = self.rust.lu(id, empreinte) {
            return etat;
        }
        let (Some(room), false) = (self.me.upgrade(), self.fige()) else {
            return Etat::nouveau(
                Phase::Impossible,
                tr!("le projet est archivé ou en lecture seule."),
            );
        };
        let etat = Etat::nouveau(Phase::Compile, "");
        self.rust.poser(id, empreinte, etat.clone());
        let (id, empreinte) = (id.to_string(), empreinte.to_string());
        tokio::spawn(async move { room.compiler_carte(&id, &empreinte).await });
        etat
    }

    /// Oublie les compilations ratées : les réglages ont changé, ou l'humain
    /// demande un nouvel essai.
    pub(crate) fn reessayer_rust(&self, id: &str) {
        let mut etats = self.rust.etats.lock().unwrap();
        if etats
            .get(id)
            .is_some_and(|(_, e)| e.phase != Phase::Compile)
        {
            etats.remove(id);
        }
    }

    async fn compiler_carte(&self, id: &str, empreinte: &str) {
        self.dire_rust(id);
        let _une = UNE.lock().await;
        let Ok(carte) = self.read(|doc| cartes::lire(doc, id)) else {
            return;
        };
        // Le code a encore changé : sa propre compilation attend son tour.
        let cargo = match self.empreinte_rust(&carte) {
            Ok((cargo, e)) if e == empreinte && !self.is_closed() => cargo,
            _ => return,
        };
        let garde = self.garde_rust();
        let etat = match self.compiler(Sorte::Carte, &cargo, &carte.code.rust).await {
            Ok(octets) => match garde.ranger(empreinte, &octets) {
                Ok(()) => {
                    let _ = garde.retenir(id, empreinte, &octets);
                    garde.trier(&self.read(toutes_les_cartes));
                    Etat::nouveau(Phase::Prete, "")
                }
                Err(e) => Etat::nouveau(Phase::Impossible, tr!("module non rangé : {e}.")),
            },
            Err(etat) => etat,
        };
        self.rust.poser(id, empreinte, etat.clone());
        self.dire_rust(id);
        self.signaler_rust(id, &carte, &etat);
    }

    async fn compiler(&self, sorte: Sorte, cargo: &str, source: &str) -> Result<Vec<u8>, Etat> {
        let impossible = |t: String| Etat::nouveau(Phase::Impossible, t);
        let rate = |e: std::io::Error| impossible(tr!("compilation impossible : {e}."));
        // Là où le conteneur du projet les voit aussi.
        let a_part = self.garde_rust().base;
        std::fs::create_dir_all(&a_part).map_err(rate)?;
        let sources = tempfile::Builder::new()
            .prefix("binome-rust-")
            .tempdir_in(&a_part)
            .map_err(rate)?;
        for (nom, texte) in rust::fichiers(sorte, cargo, source) {
            let chemin = sources.path().join(nom);
            if let Some(d) = chemin.parent() {
                std::fs::create_dir_all(d).map_err(rate)?;
            }
            std::fs::write(chemin, texte).map_err(rate)?;
        }
        ouvrir_a_tous(sources.path()).map_err(rate)?;
        let home = self.garde_rust().base.join("home");
        std::fs::create_dir_all(&home).map_err(rate)?;
        let (_, limite) = self.chat().reglages_rust();
        // Trop gros : on repart de zéro, plutôt que de choisir quoi garder.
        let vider = place(&home) > u64::from(limite);
        let lancer = async |quoi: &str, vider: bool| {
            let programme = programme(quoi, sorte, vider);
            let c = self
                .chat()
                .preparer_rust(sources.path(), &home, programme, quoi == "prendre")
                .await
                .map_err(impossible)?;
            match executer_au_plus(en_commande(c.commande), &[], None, SORTIE_MAX, DELAI).await {
                Ok(Some(s)) => Ok(s),
                Ok(None) => {
                    retirer(en_commande(c.retirer)).await;
                    let long = tr!("la compilation durait plus de 10 minutes : arrêtée.");
                    Err(impossible(long.into()))
                }
                Err(e) => Err(impossible(e)),
            }
        };
        let mut s = lancer("compiler", vider).await?;
        if manque_une_crate(&s) {
            let prises = lancer("prendre", false).await?;
            if !prises.bonne() {
                return Err(impossible(tr!(
                    "les crates n'ont pas pu être prises ({}). Le réseau du projet doit autoriser crates.io.",
                    dernieres(&prises.erreur)
                )));
            }
            s = lancer("compiler", false).await?;
        }
        module_rendu(&s, sorte)
    }

    /// Dit à l'interface où en est le module d'une carte.
    fn dire_rust(&self, id: &str) {
        let Ok(carte) = self.read(|doc| cartes::lire(doc, id)) else {
            return;
        };
        let Some(vu) = self.module_rust(id, &carte) else {
            return;
        };
        self.broadcast_json(
            ENGINE_CONN,
            &ServerMsg::Rust {
                carte: id.to_string(),
                etat: json!(vu.etat),
            },
        );
    }

    /// Range les erreurs avec celles de la carte ; l'agent qui l'a créée est
    /// prévenu de la première.
    fn signaler_rust(&self, id: &str, carte: &Carte, etat: &Etat) {
        let erreurs: Vec<Erreur> = match etat.phase {
            Phase::Echec => etat
                .erreurs
                .iter()
                .map(|d| {
                    let aide = (!d.aide.is_empty()).then(|| tr!("aide : {}", d.aide));
                    Erreur::nouvelle(
                        &d.message,
                        Some("rust"),
                        d.ligne,
                        d.colonne,
                        aide.as_deref(),
                    )
                })
                .collect(),
            // Le PC ne peut pas compiler : l'agent n'y peut rien, sauf choisir
            // d'autres crates, ce que la réponse de son outil lui a dit.
            _ => return,
        };
        for e in erreurs {
            crate::cartes::api::signaler(self, id, carte, e);
        }
    }

    /// Le code d'une carte a changé : son module se compile sans attendre
    /// qu'on la regarde.
    pub(crate) fn rust_change(&self, id: &str, carte: &Carte) {
        let Some(vu) = self.module_rust(id, carte) else {
            return;
        };
        if vu.etat.phase != Phase::Compile {
            self.dire_rust(id);
            // Seul le reste du code a changé : ses erreurs sont toujours là.
            self.signaler_rust(id, carte, &vu.etat);
        }
    }
}

/// `sh` et le script de compilation, après le reste du PC.
fn programme(quoi: &str, sorte: Sorte, vider: bool) -> Vec<String> {
    let sorte = match sorte {
        Sorte::Carte => "carte",
        Sorte::Programme => "programme",
    };
    [
        "nice", "-n", "10", "sh", "-c", COMPILER, "compiler", quoi, sorte,
    ]
    .into_iter()
    .chain(vider.then_some("vider"))
    .map(String::from)
    .collect()
}

/// Pose un programme à exécuter, seul dans `dossier`.
pub(crate) fn poser_programme(dossier: &Path, octets: &[u8]) -> std::io::Result<()> {
    let chemin = dossier.join("module");
    std::fs::write(&chemin, octets)?;
    ouvrir_a_tous(&chemin)
}

fn en_commande(c: AcpCommand) -> Command {
    let mut p = Command::new(c.program);
    p.args(c.args);
    p
}

/// Dans le conteneur, l'utilisateur n'est pas toujours celui du PC.
fn ouvrir_a_tous(dossier: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dossier, std::fs::Permissions::from_mode(0o755))
}

fn toutes_les_cartes(doc: &binome_core::loro::LoroDoc) -> Vec<String> {
    ops::canvases(doc)
        .iter()
        .flat_map(|(canevas, ..)| ops::elements_of(doc, canevas))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sortie(code: i32, sortie: &str, erreur: &str) -> Sortie {
        Sortie {
            code,
            sortie: sortie.into(),
            coupee: false,
            erreur: erreur.into(),
        }
    }

    #[test]
    fn a_compilation_gives_a_module_or_says_why() {
        let b64 = B64.encode(b"\0asm-reste");
        let bon = format!("{{\"reason\":\"build-finished\"}}\n\n{{\"module\":\"{b64}\"}}\n");
        assert_eq!(
            module_rendu(&sortie(0, &bon, ""), Sorte::Carte).unwrap(),
            b"\0asm-reste"
        );
        let faux = format!("{{\"module\":\"{}\"}}", B64.encode("<html>"));
        for s in ["", "bruit", &faux] {
            let e = module_rendu(&sortie(0, s, ""), Sorte::Carte).unwrap_err();
            assert_eq!(e.phase, Phase::Impossible);
            assert_eq!(e.raison, "la compilation n'a pas rendu de module.");
        }
        let poids = |n: usize| {
            let mut o = b"\0asm".to_vec();
            o.resize(n, 0);
            let dit = format!("{{\"module\":\"{}\"}}", B64.encode(o));
            module_rendu(&sortie(0, &dit, ""), Sorte::Carte)
        };
        assert_eq!(poids(8 << 20).unwrap().len(), 8 << 20);
        assert_eq!(SORTIE_MAX, 16 << 20);
        assert_eq!(poids(MODULE_MAX + 1).unwrap_err().raison, TROP_LOURD);
        let coupee = Sortie {
            coupee: true,
            ..sortie(0, "", "")
        };
        assert_eq!(
            module_rendu(&coupee, Sorte::Carte).unwrap_err().raison,
            TROP_LOURD
        );
        let e = module_rendu(&sortie(101, "", "a\nerror: b\n"), Sorte::Carte).unwrap_err();
        assert_eq!((e.phase, &*e.raison), (Phase::Impossible, "a / error: b"));
        let faute = json!({ "reason": "compiler-message", "target": { "name": "module" },
            "message": { "level": "error", "message": "types", "spans": [] } });
        let e = module_rendu(&sortie(101, &faute.to_string(), "error"), Sorte::Carte).unwrap_err();
        assert_eq!((e.phase, &*e.raison), (Phase::Echec, ""));
        assert_eq!(e.erreurs[0].message, "types");
    }

    #[test]
    fn a_program_is_not_a_module_and_its_errors_are_read_in_the_flow() {
        let elf = format!("{{\"module\":\"{}\"}}", B64.encode(b"\x7fELF-reste"));
        let s = sortie(0, &elf, "");
        assert_eq!(
            module_rendu(&s, Sorte::Programme).unwrap(),
            b"\x7fELF-reste"
        );
        assert!(module_rendu(&s, Sorte::Carte).is_err());
        let d = |ligne, colonne, aide: &str| Diagnostic {
            message: "types".into(),
            ligne,
            colonne,
            aide: aide.into(),
        };
        let mut e = Etat::nouveau(Phase::Impossible, "pas de Podman.");
        assert_eq!(
            en_texte(&e),
            "Le programme Rust n'a pas pu être compilé : pas de Podman."
        );
        e.erreurs = vec![
            d(Some(3), Some(5), "ajoute f64"),
            d(Some(4), None, ""),
            d(None, None, ""),
        ];
        assert_eq!(
            en_texte(&e),
            "Le programme Rust ne se compile pas.\nmain.rs, ligne 3, colonne 5 : types\n  aide : ajoute f64\nmain.rs, ligne 4 : types\ntypes"
        );
    }

    #[test]
    fn a_compilation_is_remembered_for_its_own_code() {
        // Oubliée, elle se relancerait sans fin.
        let c = Compilations::default();
        assert_eq!(c.lu("carte", "e1"), None);
        let etat = Etat::nouveau(Phase::Compile, "");
        c.poser("carte", "e1", etat.clone());
        assert_eq!(c.lu("carte", "e1"), Some(etat));
        assert_eq!(c.lu("carte", "e2"), None);
        assert_eq!(c.lu("autre", "e1"), None);
    }

    #[test]
    fn a_cleaning_holds_back_the_compilations() {
        let menage = pause();
        assert!(menage.is_some());
        assert!(pause().is_none());
        drop(menage);
        assert!(pause().is_some());
    }

    #[test]
    fn a_missing_crate_is_fetched_only_when_it_is_the_reason() {
        let dit = "error: no matching package named `glam` found\nAs a reminder, you're using offline mode (--offline)";
        assert!(manque_une_crate(&sortie(101, "", dit)));
        assert!(!manque_une_crate(&sortie(0, "", dit)));
        assert!(!manque_une_crate(&sortie(101, "", "error: types")));
    }

    #[test]
    fn a_state_is_said_in_words() {
        let e = |p, ancien| Etat {
            ancien,
            ..Etat::nouveau(p, "raison.")
        };
        assert_eq!(e(Phase::Compile, false).decrire(), "en compilation");
        assert_eq!(e(Phase::Prete, false).decrire(), "compilé");
        assert_eq!(
            e(Phase::Echec, true).decrire(),
            "ne se compile pas (erreurs_carte) ; la carte garde le dernier module qui marchait"
        );
        assert_eq!(
            e(Phase::Impossible, false).decrire(),
            "pas compilé : raison."
        );
        let vu = |phase| {
            Vu {
                octets: None,
                etat: e(phase, false),
            }
            .pour_la_page()["raison"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let attend = Vu {
            octets: None,
            etat: e(Phase::Compile, false),
        };
        assert_eq!(attend.pour_la_page(), json!({ "attente": true }));
        assert_eq!(vu(Phase::Impossible), "raison.");
        assert_eq!(vu(Phase::Echec), "Le module Rust ne se compile pas encore.");
    }

    #[test]
    fn old_modules_leave_those_of_the_cards_stay() {
        let t = tempfile::tempdir().unwrap();
        let g = Garde {
            base: t.path().to_path_buf(),
        };
        let vieux = SystemTime::now() - Duration::from_secs(9000);
        for i in 0..ANCIENS_MAX as u64 + 3 {
            let nom = format!("m{i}");
            g.ranger(&nom, b"x").unwrap();
            let f = std::fs::File::options()
                .write(true)
                .open(g.module(&nom))
                .unwrap();
            f.set_modified(vieux + Duration::from_secs(i)).unwrap();
        }
        g.retenir("vivante", "m0", b"x").unwrap();
        g.retenir("../partie", "m1", b"x").unwrap();
        assert_eq!(g.dernier_bon("vivante"), Some(b"x".to_vec()));
        g.retenir("change", "m3", b"x").unwrap();
        g.retenir("change", "neuf", b"y").unwrap();
        assert_eq!(g.dernier_bon("change"), Some(b"y".to_vec()));
        std::fs::remove_file(g.module("neuf")).unwrap();
        g.trier(&["vivante".into(), "sans-rust".into()]);
        let la = |i: usize| g.module(&format!("m{i}")).exists();
        assert!(la(0), "elle sert encore");
        assert!(!la(1) && !la(2) && la(3));
        assert_eq!(g.dernier_bon("../partie"), None);
        assert_eq!(fichiers(&t.path().join("bons")).len(), 1);
    }

    #[test]
    fn a_place_is_counted_in_mebibytes_without_following_links() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir(t.path().join("d")).unwrap();
        for nom in ["a", "d/b"] {
            std::fs::write(t.path().join(nom), vec![0; 1024 * 1024]).unwrap();
        }
        std::os::unix::fs::symlink(t.path().join("a"), t.path().join("lien")).unwrap();
        assert_eq!(place(t.path()), 2);
        assert_eq!(place(&t.path().join("absent")), 0);
    }

    #[test]
    fn a_container_can_read_the_sources() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        ouvrir_a_tous(t.path()).unwrap();
        let mode = t.path().metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
    }

    #[test]
    fn a_fingerprint_keeps_its_pieces_apart() {
        assert_ne!(sha(&["ab", "c"]), sha(&["a", "bc"]));
        assert_eq!(sha(&["a"]).len(), 64);
        assert_eq!(
            programme("compiler", Sorte::Programme, false)[7..],
            ["compiler", "programme"]
        );
        assert_eq!(
            programme("prendre", Sorte::Carte, true)[7..],
            ["prendre", "carte", "vider"]
        );
    }
}
