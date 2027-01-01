//! Le relais entre un agent et un service relié (`docs/services-relies.md`) :
//! l'agent parle au moteur, le moteur ajoute l'accès et parle au service.
//! L'agent ne voit donc jamais le jeton, et ne s'aperçoit d'aucun
//! renouvellement.

use std::collections::HashSet;
use std::time::Duration;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use binome_langue::{dire, tr};
use binome_store::AuditKind;
use binome_store::serveurs_mcp::{Transport, effectifs, pour_agent};
use serde_json::{Value, json};

use super::Connexion;
use super::liaisons::{Cle, Garde};
use super::oauth;
use crate::chat::conduire::PLAN_REFUS;
use crate::mcp::{failure, short};
use crate::serveurs_essai::{self, Flux, joindre};
use crate::{ApiError, AppState, McpQuery};

/// Un peu moins que le pont (`bridge.rs`), pour que l'agent ait la raison.
const DELAI: Duration = Duration::from_secs(110);

/// La conversation d'un agent avec un service.
#[derive(Default, Clone)]
pub(crate) struct Lien {
    /// Ce que le service a donné à l'ouverture.
    session: Option<String>,
    version: Option<String>,
    /// Les outils qui ne font que lire, d'après le service.
    lisent: HashSet<String>,
}

/// `POST /api/projects/{id}/services/{service}/mcp?agent=` : un message
/// JSON-RPC de l'agent, comme pour le serveur MCP de Binome.
pub(crate) async fn recevoir(
    State(s): State<AppState>,
    Path((id, nom)): Path<(String, String)>,
    Query(q): Query<McpQuery>,
    corps: Bytes,
) -> Result<Response, ApiError> {
    let qui = q.qui();
    let projet = s.store().project(&id)?;
    let Some(a) = projet.agents.iter().find(|a| a.id == qui.agent()) else {
        return Err(ApiError::NotFound(qui.agent().into()));
    };
    let Ok(message) = serde_json::from_slice::<Value>(&corps) else {
        return Ok(Json(failure(Value::Null, -32700, tr!("JSON illisible."))).into_response());
    };
    // Un message à la fois : une liste passerait à côté de la lecture seule.
    if !message.is_object() {
        return Ok(Json(failure(
            Value::Null,
            -32600,
            tr!("Un seul message à la fois."),
        ))
        .into_response());
    }
    // À chaque message : l'humain a pu le lui retirer depuis.
    let serveurs = effectifs(&s.store().settings()?.mcp_servers, &projet.mcp_servers);
    let donne = pour_agent(serveurs, a.mcp.as_deref())
        .into_iter()
        .find(|v| v.name == nom);
    // Une conversation par fil : en ouvrir une ne ferme pas les autres.
    let cle = (id, qui.cle(), nom);
    let r = match donne.map(|v| v.transport) {
        Some(Transport::Service { connexion, .. }) => {
            let plan = s.room(&cle.0)?.chat().prepare_un_plan(&qui);
            passer(&s, &connexion, &cle, &message, plan).await
        }
        _ => Err(tr!("L'humain ne te donne plus « {} ».", cle.2)),
    };
    if message["method"] == "tools/call" {
        let p = &message["params"];
        let issue = match &r {
            Err(e) => Some(e.as_str()),
            Ok(v) if v["result"]["isError"] == true => Some(
                v["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap_or_default(),
            ),
            Ok(v) => v["error"]["message"].as_str(),
        };
        s.room(&cle.0)?.chat().audit(
            qui.agent(),
            AuditKind::Tool,
            &format!("{} : {}", cle.2, p["name"].as_str().unwrap_or_default()),
            &short(&p["arguments"].to_string(), 500),
            &issue.map_or("ok".into(), |e| tr!("erreur : {}", short(e, 200))),
        );
    }
    // Une notification n'a pas de réponse, même quand elle échoue.
    let Some(ident) = message.get("id").cloned() else {
        return Ok(StatusCode::ACCEPTED.into_response());
    };
    Ok(Json(r.unwrap_or_else(|e| failure(ident, -32603, &e))).into_response())
}

/// Passe un message au service et rend sa réponse.
async fn passer(
    s: &AppState,
    connexion: &str,
    cle: &Cle,
    message: &Value,
    plan: bool,
) -> Result<Value, String> {
    let methode = message["method"].as_str().unwrap_or_default();
    if methode == "initialize" {
        s.liaisons().liens.lock().unwrap().remove(cle);
    }
    let mut c = s.acces_service(connexion, None).await?;
    let garde = Garde::de(&c).ok_or(tr!("Ce service n'a pas de serveur MCP."))?;
    if methode == "tools/call" && (plan || !garde.ecriture) {
        let outil = message["params"]["name"].as_str().unwrap_or_default();
        if !lit(s, connexion, cle, outil).await? {
            if plan {
                return Err(dire(PLAN_REFUS).into());
            }
            return Err(tr!(
                "« {outil} » n'est pas permis : {} est relié en lecture seule. L'humain peut permettre l'écriture dans Réglages, « Services reliés ».",
                garde.nom
            ));
        }
    }
    let mut reouvert = false;
    let mut renouvele = false;
    loop {
        let mut reponse = match converser(s, &c, cle, message).await? {
            Recu::Message(v) => v,
            Recu::Refuse if !renouvele => {
                renouvele = true;
                c = s.acces_service(connexion, Some(&c.acces)).await?;
                continue;
            }
            Recu::Refuse => {
                return Err(tr!(
                    "{} refuse l'accès : l'humain peut le relier de nouveau dans Réglages, « Services reliés ».",
                    garde.nom
                ));
            }
            // Le service a oublié la conversation : elle se rouvre une fois.
            Recu::Oubliee if !reouvert => {
                reouvert = true;
                s.liaisons().liens.lock().unwrap().remove(cle);
                continue;
            }
            Recu::Oubliee => return Err(tr!("{} a fermé la conversation.", garde.nom)),
        };
        if methode == "tools/list" {
            noter_outils(s, cle, &mut reponse, garde.ecriture);
        }
        return Ok(reponse);
    }
}

/// Envoie `message`, dans une conversation ouverte au besoin : l'agent a ouvert
/// la sienne, mais le moteur l'oublie s'il redémarre ou si l'humain relie de
/// nouveau le service.
async fn converser(
    s: &AppState,
    c: &Connexion,
    cle: &Cle,
    message: &Value,
) -> Result<Recu, String> {
    let ouverte = s.liaisons().liens.lock().unwrap().contains_key(cle);
    if !ouverte && message["method"] != "initialize" {
        let recu = envoyer(s, c, cle, &serveurs_essai::bonjour()).await?;
        if !matches!(recu, Recu::Message(_)) {
            return Ok(recu);
        }
        envoyer(s, c, cle, &serveurs_essai::pret()).await?;
    }
    envoyer(s, c, cle, message).await
}

/// Garde le nom des outils qui ne font que lire ; en lecture seule, retire les
/// autres de la réponse. Un outil qui ne se dit pas en lecture est écarté.
fn noter_outils(s: &AppState, cle: &Cle, reponse: &mut Value, ecriture: bool) {
    let Some(outils) = reponse["result"]["tools"].as_array_mut() else {
        return;
    };
    let lit = |o: &Value| o["annotations"]["readOnlyHint"] == true;
    let noms: Vec<String> = outils
        .iter()
        .filter(|o| lit(o))
        .filter_map(|o| o["name"].as_str().map(String::from))
        .collect();
    if !ecriture {
        outils.retain(lit);
    }
    let mut liens = s.liaisons().liens.lock().unwrap();
    let lien = liens.entry(cle.clone()).or_default();
    lien.lisent.extend(noms);
}

/// L'outil ne fait-il que lire ? Si la liste n'est pas connue (le moteur vient
/// de redémarrer), elle se redemande.
async fn lit(s: &AppState, connexion: &str, cle: &Cle, outil: &str) -> Result<bool, String> {
    let connu = |s: &AppState| {
        let liens = s.liaisons().liens.lock().unwrap();
        let l = liens.get(cle).filter(|l| !l.lisent.is_empty());
        l.map(|l| l.lisent.contains(outil))
    };
    if let Some(oui) = connu(s) {
        return Ok(oui);
    }
    let mut lien = Essai {
        s,
        connexion,
        cle: cle.clone(),
    };
    serveurs_essai::outils(&mut lien).await?;
    Ok(connu(s).unwrap_or(false))
}

enum Recu {
    Message(Value),
    /// 401 : le jeton ne vaut plus rien.
    Refuse,
    /// 404 avec une session : elle est finie.
    Oubliee,
}

async fn envoyer(s: &AppState, c: &Connexion, cle: &Cle, message: &Value) -> Result<Recu, String> {
    // L'adresse vient du trousseau, jamais des réglages : le jeton ne part que
    // là où l'humain l'a obtenu.
    let garde = Garde::de(c).ok_or(tr!("Ce service n'a pas de serveur MCP."))?;
    let serveur = garde.serveurs.iter().find(|v| v.nom == cle.2);
    let url = &serveur
        .ok_or_else(|| tr!("« {} » n'est plus relié.", cle.2))?
        .url;
    let lien = s.liaisons().liens.lock().unwrap().get(cle).cloned();
    let lien = lien.unwrap_or_default();
    let mut r = oauth::client(url, DELAI)?
        .post(url)
        .bearer_auth(&c.acces)
        .header("accept", "application/json, text/event-stream")
        .json(message);
    if let Some(v) = &lien.session {
        r = r.header("mcp-session-id", v);
    }
    if let Some(v) = &lien.version {
        r = r.header("mcp-protocol-version", v);
    }
    let recu = r.send().await.map_err(joindre)?;
    let id = message.get("id").cloned();
    let code = recu.status().as_u16();
    let entete = |nom: &str| Some(recu.headers().get(nom)?.to_str().ok()?.to_string());
    match code {
        401 => return Ok(Recu::Refuse),
        404 if lien.session.is_some() => return Ok(Recu::Oubliee),
        403 => {
            return Err(tr!("{} refuse : cet accès ne permet pas cela.", garde.nom));
        }
        300..=399 => return Err(tr!("{} a changé d'adresse.", garde.nom)),
        _ => {}
    }
    let session = entete("mcp-session-id");
    let par_flux = entete("content-type").is_some_and(|t| t.starts_with("text/event-stream"));
    let Some(id) = id else {
        return Ok(Recu::Message(Value::Null));
    };
    let la_reponse = |v: &Value| v["id"] == id && v.get("method").is_none();
    let reponse = if par_flux {
        let mut flux = Flux {
            reponse: recu,
            tampon: Vec::new(),
        };
        loop {
            let (_, data) = flux.suivant().await?;
            let v: Value = serde_json::from_str(&data).unwrap_or_default();
            if la_reponse(&v) {
                break v;
            }
            // Un service bavard laisse travailler les autres.
            tokio::task::yield_now().await;
        }
    } else {
        let corps = recu.bytes().await.map_err(joindre)?;
        let v: Value = serde_json::from_slice(&corps).unwrap_or_default();
        // Une erreur du protocole garde ses mots ; le reste se résume.
        if !la_reponse(&v) {
            return Err(tr!(
                "{} a répondu autre chose que prévu (code {code}).",
                garde.nom
            ));
        }
        v
    };
    if message["method"] == "initialize" {
        let version = reponse["result"]["protocolVersion"].as_str();
        let neuf = Lien {
            session,
            version: version.map(String::from),
            lisent: HashSet::new(),
        };
        s.liaisons().liens.lock().unwrap().insert(cle.clone(), neuf);
    }
    Ok(Recu::Message(reponse))
}

/// Binome lui-même parle au service : l'essai des réglages, ou pour connaître
/// ses outils.
pub(crate) struct Essai<'a> {
    s: &'a AppState,
    connexion: &'a str,
    cle: Cle,
}

impl<'a> Essai<'a> {
    pub(crate) fn new(s: &'a AppState, connexion: &'a str, nom: &str) -> Self {
        let cle = (String::new(), String::new(), nom.to_string());
        Self { s, connexion, cle }
    }
}

impl serveurs_essai::Lien for Essai<'_> {
    async fn dire(&mut self, message: Value) -> Result<(), String> {
        // Un `Box` : la liste des outils se demande aussi depuis `passer`.
        Box::pin(passer(self.s, self.connexion, &self.cle, &message, false)).await?;
        Ok(())
    }

    async fn demander(&mut self, message: Value) -> Result<Value, String> {
        let r = Box::pin(passer(self.s, self.connexion, &self.cle, &message, false)).await?;
        serveurs_essai::reponse(&r, &message["id"]).unwrap_or_else(|| Ok(json!({})))
    }
}
