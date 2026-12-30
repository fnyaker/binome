//! L'essai d'un serveur MCP ajouté par l'humain (`docs/serveurs-mcp.md`) :
//! Binome le joint lui-même, une fois, depuis le PC, et rend la liste de ses
//! outils ou la raison de l'échec. Rien n'est enregistré ni gardé ouvert.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use binome_langue::{dire, texte, tr};
use binome_store::coffre::{self, Masque};
use binome_store::serveurs_mcp::{Adresse, ServeurMcp, Transport, adresse, valider};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::connexions::relais;
use crate::{ApiError, AppState};

/// Un premier lancement peut télécharger le serveur (`uvx`, `npx`).
const DELAI: Duration = Duration::from_secs(60);
const MUET: &str = texte!("Pas de réponse en 60 secondes.");
/// Pages d'outils lues au plus : un serveur ne nous retient pas.
const PAGES: usize = 20;

#[derive(Deserialize)]
pub(crate) struct Demande {
    serveur: ServeurMcp,
    /// Le projet, pour ses secrets ; absent : ceux de l'application.
    projet: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Outil {
    nom: String,
    description: String,
}

#[derive(Serialize)]
pub(crate) struct Essai {
    outils: Vec<Outil>,
}

/// `POST /api/serveurs-mcp/essai`, sur le PC seulement : un programme choisi
/// par l'humain y est lancé.
pub(crate) async fn essayer(
    State(s): State<AppState>,
    Json(d): Json<Demande>,
) -> Result<Json<Essai>, ApiError> {
    if let Transport::Service { connexion, .. } = &d.serveur.transport {
        // Ce que les agents recevraient, par le même relais.
        let mut lien = relais::Essai::new(&s, connexion, &d.serveur.name);
        let outils = tokio::time::timeout(DELAI, outils(&mut lien)).await;
        let outils = outils
            .unwrap_or_else(|_| Err(dire(MUET).into()))
            .map_err(ApiError::Conflict)?;
        return Ok(Json(Essai { outils }));
    }
    let serveur = valider(&[d.serveur])
        .map_err(ApiError::BadRequest)?
        .remove(0);
    let app = s.store().settings()?.secrets;
    let (projet, id) = match &d.projet {
        Some(id) => (s.store().project(id)?.secrets, id.as_str()),
        None => (Vec::new(), ""),
    };
    let valeurs = s
        .coffre()
        .values(coffre::sources(&app, &projet, id, None))
        .await
        .map_err(ApiError::Unavailable)?;
    let description = serveur.description(&valeurs).map_err(|absents| {
        ApiError::Conflict(tr!(
            "Pas de valeur pour {} : ajoute-la dans « Secrets ».",
            absents.join(", ")
        ))
    })?;
    let dossier = s.agents().home().unwrap_or_else(std::env::temp_dir);
    let essai = async {
        match &serveur.transport {
            Transport::Command { .. } => par_commande(&description, &dossier).await,
            Transport::Http { .. } => par_http(&description).await,
            Transport::Sse { .. } => par_sse(&description).await,
            // Essayé plus haut.
            Transport::Service { .. } => Ok(Vec::new()),
        }
    };
    let outils = tokio::time::timeout(DELAI, essai)
        .await
        .unwrap_or_else(|_| Err(dire(MUET).into()))
        .map_err(|e| ApiError::Conflict(Masque::new(valeurs).mask(&e)))?;
    Ok(Json(Essai { outils }))
}

pub(crate) fn bonjour() -> Value {
    json!({
        "jsonrpc": "2.0", "id": 0, "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": { "name": "binome", "version": env!("CARGO_PKG_VERSION") }
        }
    })
}

pub(crate) fn pret() -> Value {
    json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })
}

/// Un lien avec le serveur : une demande, sa réponse.
pub(crate) trait Lien {
    async fn dire(&mut self, message: Value) -> Result<(), String>;
    async fn demander(&mut self, message: Value) -> Result<Value, String>;
}

/// La poignée de main, puis la liste des outils, page par page.
pub(crate) async fn outils(lien: &mut impl Lien) -> Result<Vec<Outil>, String> {
    lien.demander(bonjour()).await?;
    lien.dire(pret()).await?;
    let mut liste = Vec::new();
    let mut suite = Value::Null;
    for page in 1..=PAGES {
        let mut params = json!({});
        if !suite.is_null() {
            params["cursor"] = suite;
        }
        let r = lien
            .demander(
                json!({ "jsonrpc": "2.0", "id": page, "method": "tools/list", "params": params }),
            )
            .await?;
        for o in r["tools"].as_array().into_iter().flatten() {
            liste.push(Outil {
                nom: o["name"].as_str().unwrap_or_default().into(),
                description: premiere_ligne(o["description"].as_str().unwrap_or_default()),
            });
        }
        suite = r["nextCursor"].clone();
        if suite.is_null() {
            break;
        }
    }
    Ok(liste)
}

fn premiere_ligne(t: &str) -> String {
    let ligne = t.trim().lines().next().unwrap_or_default();
    ligne.chars().take(200).collect()
}

/// La réponse à `id` dans ce message ; `None` : un autre message.
pub(crate) fn reponse(message: &Value, id: &Value) -> Option<Result<Value, String>> {
    if message["id"] != *id || message.get("method").is_some() {
        return None;
    }
    Some(match message.get("error") {
        Some(e) => Err(tr!(
            "Le serveur refuse : {}",
            e["message"].as_str().unwrap_or(tr!("sans raison"))
        )),
        None => Ok(message["result"].clone()),
    })
}

struct ParCommande {
    entree: tokio::process::ChildStdin,
    sortie: tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
}

impl Lien for ParCommande {
    async fn dire(&mut self, message: Value) -> Result<(), String> {
        // Un serveur déjà arrêté : la lecture dira pourquoi.
        let _ = self
            .entree
            .write_all(format!("{message}\n").as_bytes())
            .await;
        Ok(())
    }

    async fn demander(&mut self, message: Value) -> Result<Value, String> {
        let id = message["id"].clone();
        self.dire(message).await?;
        while let Ok(Some(ligne)) = self.sortie.next_line().await {
            // Un serveur bavard écrit parfois autre chose que du JSON.
            let recu = serde_json::from_str(&ligne).unwrap_or(Value::Null);
            if let Some(r) = reponse(&recu, &id) {
                return r;
            }
        }
        Err(String::new())
    }
}

async fn par_commande(d: &Value, dossier: &Path) -> Result<Vec<Outil>, String> {
    let programme = d["command"].as_str().unwrap_or_default();
    let textes = |v: &Value| -> Vec<String> {
        let l = v.as_array().into_iter().flatten();
        l.filter_map(|x| x.as_str().map(String::from)).collect()
    };
    let env = d["env"].as_array().into_iter().flatten();
    let mut commande = Command::new(programme);
    commande
        .args(textes(&d["args"]))
        .envs(env.filter_map(|v| Some((v["name"].as_str()?, v["value"].as_str()?))))
        .current_dir(dossier)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut enfant = binome_agents::detect::spawn(&mut commande)
        .await
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => tr!(
                "« {programme} » n'est pas installé sur ce PC. Un agent dans un conteneur prend celui de l'image."
            ),
            _ => tr!("« {programme} » ne se lance pas : {e}"),
        })?;
    let mut lien = ParCommande {
        entree: enfant.stdin.take().expect("entrée"),
        sortie: BufReader::new(enfant.stdout.take().expect("sortie")).lines(),
    };
    // Lues au fur et à mesure : un serveur bavard ne se bloque pas.
    let mut erreurs = enfant.stderr.take().expect("erreurs");
    let lues = tokio::spawn(async move {
        let mut fin = Vec::new();
        let mut bloc = [0; 4096];
        while let Ok(n @ 1..) = erreurs.read(&mut bloc).await {
            fin.extend_from_slice(&bloc[..n]);
            let trop = fin.len().saturating_sub(2000);
            fin.drain(..trop);
        }
        String::from_utf8_lossy(&fin).trim().to_string()
    });
    let r = outils(&mut lien).await;
    let _ = enfant.kill().await;
    match r {
        // Arrêté sans répondre : ses derniers mots.
        Err(e) if e.is_empty() => {
            let dit = tokio::time::timeout(Duration::from_secs(1), lues)
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default();
            Err(if dit.is_empty() {
                tr!("Le serveur s'est arrêté sans rien dire.").into()
            } else {
                tr!("Le serveur s'est arrêté : {dit}")
            })
        }
        r => r,
    }
}

/// Les événements d'une réponse SSE (`event:` et `data:`).
pub(crate) struct Flux {
    pub(crate) reponse: reqwest::Response,
    pub(crate) tampon: Vec<u8>,
}

impl Flux {
    pub(crate) async fn suivant(&mut self) -> Result<(String, String), String> {
        loop {
            let texte = String::from_utf8_lossy(&self.tampon).replace("\r\n", "\n");
            if let Some((evenement, reste)) = texte.split_once("\n\n") {
                let champ = |nom: &str| -> Vec<&str> {
                    let l = evenement.lines().filter_map(|l| l.strip_prefix(nom));
                    l.map(|v| v.strip_prefix(' ').unwrap_or(v)).collect()
                };
                let trouve = (champ("event:").join(""), champ("data:").join("\n"));
                self.tampon = reste.as_bytes().to_vec();
                return Ok(trouve);
            }
            match self.reponse.chunk().await.map_err(joindre)? {
                Some(b) => self.tampon.extend_from_slice(&b),
                None => return Err(tr!("Le serveur a fermé la connexion sans répondre.").into()),
            }
        }
    }

    async fn reponse(&mut self, id: &Value) -> Result<Value, String> {
        loop {
            let (_, data) = self.suivant().await?;
            let recu = serde_json::from_str(&data).unwrap_or(Value::Null);
            if let Some(r) = reponse(&recu, id) {
                return r;
            }
            // Un serveur bavard ne retient pas l'échéance de l'essai.
            tokio::task::yield_now().await;
        }
    }
}

/// `reqwest` cite l'adresse, qui peut porter un secret : on ne garde que la
/// cause.
pub(crate) fn joindre(e: reqwest::Error) -> String {
    let mut cause: &dyn std::error::Error = &e;
    while let Some(c) = cause.source() {
        cause = c;
    }
    if e.is_connect() {
        tr!("Personne ne répond à cette adresse ({cause}). Le logiciel est-il lancé ?")
    } else {
        tr!("La connexion a échoué ({}).", cause)
    }
}

struct ParHttp {
    client: reqwest::Client,
    url: String,
    entetes: Vec<(String, String)>,
    session: Option<String>,
    /// Ancien protocole : les réponses arrivent ici.
    flux: Option<Flux>,
}

impl ParHttp {
    fn de(d: &Value) -> Result<Self, String> {
        let entetes = d["headers"].as_array().into_iter().flatten();
        let url = d["url"].as_str().unwrap_or_default();
        // Les en-têtes portent des clés : une redirection ne les emmène pas
        // vers un autre serveur.
        let meme_serveur = reqwest::redirect::Policy::custom(|a| {
            if a.previous().len() < 5 && a.previous()[0].origin() == a.url().origin() {
                a.follow()
            } else {
                a.stop()
            }
        });
        let mut client = reqwest::Client::builder().redirect(meme_serveur);
        if adresse(url).as_ref().is_some_and(Adresse::est_locale) {
            // Le PC se joint sans le proxy du système.
            client = client.no_proxy();
        }
        Ok(Self {
            client: client.build().map_err(|e| e.to_string())?,
            url: url.into(),
            entetes: entetes
                .filter_map(|v| Some((v["name"].as_str()?.into(), v["value"].as_str()?.into())))
                .collect(),
            session: None,
            flux: None,
        })
    }

    async fn envoyer(&self, r: reqwest::RequestBuilder) -> Result<reqwest::Response, String> {
        let mut r = r.header("accept", "application/json, text/event-stream");
        for (nom, valeur) in &self.entetes {
            r = r.header(nom, valeur);
        }
        if let Some(session) = &self.session {
            r = r.header("mcp-session-id", session);
        }
        let recu = r.send().await.map_err(joindre)?;
        match recu.status().as_u16() {
            200..=299 => Ok(recu),
            401 | 403 => {
                Err(tr!("Le serveur refuse l'accès : vérifie la clé dans les en-têtes.").into())
            }
            404 | 405 => Err(tr!(
                "Rien ne parle MCP à cette adresse : vérifie son chemin (souvent /mcp)."
            )
            .into()),
            300..=399 => {
                Err(tr!("Ce serveur renvoie vers une autre adresse : donne la sienne.").into())
            }
            code => Err(tr!("Le serveur répond par une erreur {code}.")),
        }
    }
}

impl Lien for ParHttp {
    async fn dire(&mut self, message: Value) -> Result<(), String> {
        self.envoyer(self.client.post(&self.url).json(&message))
            .await
            .map(drop)
    }

    async fn demander(&mut self, message: Value) -> Result<Value, String> {
        let id = message["id"].clone();
        let recu = self
            .envoyer(self.client.post(&self.url).json(&message))
            .await?;
        if let Some(flux) = &mut self.flux {
            return flux.reponse(&id).await;
        }
        let entete = |nom: &str| Some(recu.headers().get(nom)?.to_str().ok()?.to_string());
        self.session = entete("mcp-session-id").or(self.session.take());
        if entete("content-type").is_some_and(|t| t.starts_with("text/event-stream")) {
            let tampon = Vec::new();
            return Flux {
                reponse: recu,
                tampon,
            }
            .reponse(&id)
            .await;
        }
        let corps = recu.bytes().await.map_err(joindre)?;
        let recu = serde_json::from_slice(&corps).unwrap_or(Value::Null);
        reponse(&recu, &id)
            .unwrap_or_else(|| Err(tr!("Cette adresse répond, mais pas en MCP.").into()))
    }
}

async fn par_http(d: &Value) -> Result<Vec<Outil>, String> {
    outils(&mut ParHttp::de(d)?).await
}

/// L'ancien protocole : un flux ouvert dit où écrire, et porte les réponses.
async fn par_sse(d: &Value) -> Result<Vec<Outil>, String> {
    let mut lien = ParHttp::de(d)?;
    let reponse = lien.envoyer(lien.client.get(&lien.url)).await?;
    let base = reponse.url().clone();
    let mut flux = Flux {
        reponse,
        tampon: Vec::new(),
    };
    let ou = loop {
        let (evenement, data) = flux.suivant().await?;
        if evenement == "endpoint" {
            break data;
        }
        tokio::task::yield_now().await;
    };
    let cible = base.join(&ou).map_err(|e| e.to_string())?;
    // Les en-têtes portent des clés : elles ne partent pas ailleurs.
    if cible.origin() != base.origin() {
        return Err(tr!("Le serveur renvoie vers une autre adresse : Binome n'y va pas.").into());
    }
    lien.url = cible.into();
    lien.flux = Some(flux);
    outils(&mut lien).await
}
