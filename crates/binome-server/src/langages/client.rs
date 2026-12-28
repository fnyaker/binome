//! Ce que Binome dit à un serveur de langage et ce qu'il en retient : un seul
//! fichier ouvert à la fois, celui qu'on regarde, et ce que le serveur y trouve.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncWrite, AsyncWriteExt};
use tokio::sync::{Mutex, mpsc, watch};
use tokio::time::Instant;

use super::trame;

/// Ce qu'une demande attend au plus ; ensuite, on dit que l'analyse continue.
pub(super) const ATTENTE: Duration = Duration::from_secs(8);
/// Un serveur qui n'ajoute plus rien pendant ce temps a fini.
const CALME: Duration = Duration::from_millis(500);
/// Et celui qui se dit au repos sans rien envoyer n'a rien à dire.
const SILENCE: Duration = Duration::from_secs(2);
/// Au plus autant de remarques pour un fichier, et de caractères pour chacune.
const CONSTATS_MAX: usize = 200;
const TEXTE_MAX: usize = 1000;
/// Messages qui attendent que le serveur les lise.
const FILE: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Gravite {
    Erreur,
    Avertissement,
    Info,
    Indice,
}

impl Gravite {
    fn de(n: Option<u64>) -> Self {
        match n {
            Some(2) => Gravite::Avertissement,
            Some(3) => Gravite::Info,
            Some(4) => Gravite::Indice,
            // Une gravité absente se montre comme une erreur.
            _ => Gravite::Erreur,
        }
    }

    pub(super) fn nom(self) -> &'static str {
        match self {
            Gravite::Erreur => "erreur",
            Gravite::Avertissement => "avertissement",
            Gravite::Info => "info",
            Gravite::Indice => "indice",
        }
    }
}

/// Une remarque du serveur. Lignes et colonnes partent de 1 ; une colonne
/// compte en unités UTF-16, comme l'éditeur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Constat {
    pub(crate) ligne: u64,
    pub(crate) colonne: u64,
    pub(crate) fin_ligne: u64,
    pub(crate) fin_colonne: u64,
    pub(crate) gravite: Gravite,
    pub(crate) texte: String,
    /// Qui le dit, et son code (`Pyright reportUndefinedVariable`).
    pub(crate) source: String,
}

fn court(texte: &str, max: usize) -> String {
    match texte.char_indices().nth(max) {
        Some((fin, _)) => format!("{}…", &texte[..fin]),
        None => texte.to_string(),
    }
}

fn constat(d: &Value) -> Option<Constat> {
    let place = |bout: &str, axe: &str| {
        let n = d["range"][bout][axe].as_u64()?;
        Some(n.saturating_add(1))
    };
    let code = match &d["code"] {
        Value::String(c) => c.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let source = format!("{} {code}", d["source"].as_str().unwrap_or_default());
    Some(Constat {
        ligne: place("start", "line")?,
        colonne: place("start", "character")?,
        fin_ligne: place("end", "line")?,
        fin_colonne: place("end", "character")?,
        gravite: Gravite::de(d["severity"].as_u64()),
        texte: court(d["message"].as_str()?, TEXTE_MAX),
        source: court(source.trim(), 100),
    })
}

/// Les remarques d'un message, dans l'ordre du fichier.
fn constats(message: &Value) -> Vec<Constat> {
    let recus = message["diagnostics"].as_array();
    let mut tous: Vec<_> = recus.into_iter().flatten().filter_map(constat).collect();
    tous.sort_by_key(|c| (c.ligne, c.colonne));
    tous.truncate(CONSTATS_MAX);
    tous
}

/// Un chemin écrit en `file://`.
fn uri(chemin: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut u = String::from("file://");
    for &o in chemin.as_os_str().as_bytes() {
        if o.is_ascii_alphanumeric() || b"/-._~".contains(&o) {
            u.push(o as char);
        } else {
            u.push_str(&format!("%{o:02X}"));
        }
    }
    u
}

/// Les octets d'un chemin `file://`, tels qu'un autre a pu l'écrire (`%C3` ou
/// `é`, `:` ou `%3A`).
fn chemin_de(uri: &str) -> Vec<u8> {
    let chemin = uri.strip_prefix("file://").unwrap_or(uri);
    let mut morceaux = chemin.split('%');
    let mut octets = morceaux.next().unwrap_or_default().as_bytes().to_vec();
    for m in morceaux {
        let code = m.get(..2).and_then(|h| u8::from_str_radix(h, 16).ok());
        match code {
            Some(o) => {
                octets.push(o);
                octets.extend(&m.as_bytes()[2..]);
            }
            None => {
                octets.push(b'%');
                octets.extend(m.as_bytes());
            }
        }
    }
    octets
}

/// Ce qu'un serveur a de particulier.
#[derive(Debug, Clone, Default)]
pub(super) struct Reglage {
    /// Ses options de départ.
    pub(super) options: Value,
    /// Il dit quand il a fini de lire le projet (rust-analyzer) : ce qu'il
    /// trouve avant ne vaut rien.
    pub(super) dit_son_repos: bool,
}

/// Le fichier donné au serveur.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Ouvert {
    chemin: PathBuf,
    version: i64,
    texte: String,
}

/// Ce que le serveur a dit.
#[derive(Debug, Clone)]
struct Vu {
    initialise: bool,
    repos: bool,
    parti: bool,
    /// Le fichier dont on attend les remarques, et sa version.
    attendu: Option<(Vec<u8>, i64)>,
    /// `None` : rien reçu sur cette version.
    constats: Option<Vec<Constat>>,
    /// La dernière nouvelle.
    depuis: Instant,
}

impl Vu {
    /// Ce qu'on sait est-il complet ?
    fn complet(&self) -> bool {
        let assez = match self.constats {
            Some(_) => CALME,
            None => SILENCE,
        };
        self.repos && self.depuis.elapsed() >= assez
    }

    fn noter(&mut self, m: &Value) {
        let p = &m["params"];
        match m["method"].as_str() {
            Some("textDocument/publishDiagnostics") => {
                let Some((chemin, version)) = &self.attendu else {
                    return;
                };
                let vieux = p["version"].as_i64().is_some_and(|v| v != *version);
                if vieux || chemin_de(p["uri"].as_str().unwrap_or_default()) != *chemin {
                    return;
                }
                self.constats = Some(constats(p));
            }
            Some("experimental/serverStatus") => {
                self.repos = p["quiescent"].as_bool().unwrap_or(true);
            }
            // La réponse à la seule demande de Binome, `initialize`.
            None => self.initialise = true,
            _ => return,
        }
        self.depuis = Instant::now();
    }
}

pub(super) struct Client {
    envois: mpsc::Sender<Value>,
    vu: watch::Sender<Vu>,
    ouvert: Mutex<Option<Ouvert>>,
    /// Un serveur qui ne dit jamais qu'il est au repos doit au moins répondre.
    dit_son_repos: bool,
}

/// Répond aux questions du serveur : Binome n'a rien de réglé.
fn reponse(m: &Value) -> Option<Value> {
    let (id, methode) = (m.get("id")?, m["method"].as_str()?);
    let resultat = match methode {
        "workspace/configuration" => {
            let demandes = m["params"]["items"].as_array().map_or(0, Vec::len);
            json!(vec![Value::Null; demandes])
        }
        _ => Value::Null,
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": resultat }))
}

fn notification(methode: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": methode, "params": params })
}

impl Client {
    /// Prépare un client et ses premiers mots ; [`Self::parler`] le fait vivre.
    pub(super) fn nouveau(racine: &Path, r: &Reglage) -> (Client, mpsc::Receiver<Value>) {
        let (envois, a_dire) = mpsc::channel(FILE);
        let racine = uri(racine);
        let bonjour = json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {
                "processId": null,
                "rootUri": racine,
                "workspaceFolders": [{ "uri": racine, "name": "projet" }],
                "initializationOptions": r.options,
                "capabilities": {
                    "textDocument": { "publishDiagnostics": { "versionSupport": true } },
                    "workspace": { "workspaceFolders": true },
                    "experimental": { "serverStatusNotification": true },
                },
            },
        });
        envois.try_send(bonjour).expect("la file est vide");
        let client = Client {
            envois,
            vu: watch::Sender::new(Vu {
                initialise: false,
                repos: !r.dit_son_repos,
                parti: false,
                attendu: None,
                constats: None,
                depuis: Instant::now(),
            }),
            ouvert: Mutex::default(),
            dit_son_repos: r.dit_son_repos,
        };
        (client, a_dire)
    }

    /// Porte les messages dans les deux sens, jusqu'à ce que le serveur parte.
    pub(super) async fn parler(
        &self,
        mut lire: impl AsyncBufRead + Unpin,
        mut ecrire: impl AsyncWrite + Unpin,
        mut a_dire: mpsc::Receiver<Value>,
    ) {
        let entrants = async {
            // Autre chose qu'un objet n'est pas un message : on n'écoute plus.
            while let Some(m) = trame::lire(&mut lire).await.filter(Value::is_object) {
                if let Some(r) = reponse(&m) {
                    let _ = self.envois.send(r).await;
                } else {
                    self.vu.send_modify(|v| v.noter(&m));
                }
            }
        };
        let sortants = async {
            while let Some(m) = a_dire.recv().await {
                ecrire.write_all(&trame::ecrire(&m)).await?;
                ecrire.flush().await?;
            }
            Ok::<_, std::io::Error>(())
        };
        tokio::select! {
            () = entrants => {}
            _ = sortants => {}
        }
        self.vu.send_modify(|v| v.parti = true);
    }

    async fn dire(&self, methode: &str, params: Value) {
        // Parti : `parti` le dira.
        let _ = self.envois.send(notification(methode, params)).await;
    }

    /// Donne `texte` au serveur, s'il ne l'a pas déjà.
    async fn montrer(&self, ouvert: &mut Option<Ouvert>, chemin: &Path, sorte: &str, texte: &str) {
        let adresse = uri(chemin);
        let version = ouvert.as_ref().map_or(1, |o| o.version + 1);
        if ouvert
            .as_ref()
            .is_some_and(|o| o.chemin == chemin && o.texte == texte)
        {
            return;
        }
        self.vu.send_modify(|v| {
            v.attendu = Some((chemin_de(&adresse), version));
            v.constats = None;
            v.depuis = Instant::now();
        });
        let avant = ouvert.replace(Ouvert {
            chemin: chemin.to_path_buf(),
            version,
            texte: texte.to_string(),
        });
        let doc = json!({ "uri": adresse, "version": version });
        match avant {
            Some(a) if a.chemin == chemin => {
                let tout = json!({ "textDocument": doc, "contentChanges": [{ "text": texte }] });
                return self.dire("textDocument/didChange", tout).await;
            }
            Some(a) => {
                let vieux = json!({ "textDocument": { "uri": uri(&a.chemin) } });
                self.dire("textDocument/didClose", vieux).await;
            }
            None => self.dire("initialized", json!({})).await,
        }
        let doc = json!({ "uri": adresse, "version": version, "languageId": sorte, "text": texte });
        self.dire("textDocument/didOpen", json!({ "textDocument": doc }))
            .await;
    }

    async fn attendre(&self, attente: Duration, ok: impl Fn(&Vu) -> bool) {
        let mut vu = self.vu.subscribe();
        let pret = async {
            while !ok(&vu.borrow_and_update()) {
                // Le calme ne s'annonce pas : on regarde de temps en temps.
                let _ = tokio::time::timeout(Duration::from_millis(100), vu.changed()).await;
            }
        };
        let _ = tokio::time::timeout(attente, pret).await;
    }

    /// Ce que le serveur trouve dans ce fichier, et si c'est tout. `None` : il
    /// est parti.
    pub(super) async fn constats(
        &self,
        chemin: &Path,
        sorte: &str,
        texte: &str,
        attente: Duration,
    ) -> Option<(Vec<Constat>, bool)> {
        let mut ouvert = self.ouvert.lock().await;
        let limite = Instant::now() + attente;
        self.attendre(attente, |v| v.initialise || v.parti).await;
        if !self.vu.borrow().initialise {
            return (!self.vu.borrow().parti).then_some((Vec::new(), false));
        }
        self.montrer(&mut ouvert, chemin, sorte, texte).await;
        let repondu = |v: &Vu| self.dit_son_repos || v.constats.is_some();
        let reste = limite.saturating_duration_since(Instant::now());
        self.attendre(reste, |v| v.parti || (repondu(v) && v.complet()))
            .await;
        let v = self.vu.borrow();
        let complet = repondu(&v) && v.complet();
        (!v.parti).then(|| (v.constats.clone().unwrap_or_default(), complet))
    }
}

#[cfg(test)]
mod tests;
