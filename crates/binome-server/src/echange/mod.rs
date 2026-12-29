//! Sortir un projet, des cartes, des flux ou des rôles de Binome, et les y
//! faire entrer (voir `docs/partage.md`). Un fichier reçu n'est jamais sûr.

pub(crate) mod archive;
mod partage;
mod projet;

use std::fs::File;
use std::io::{BufReader, BufWriter, Seek, SeekFrom};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use binome_core::loro::LoroDoc;
use binome_core::modeles::Niveau;
use binome_flux::{Flux, doc as doc_flux};
use binome_langue::tr;
use binome_store::StoreError;
use binome_store::coffre::{self, Masque};
use binome_store::roles::Role;
use futures_util::StreamExt;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::AppState;
use crate::cartes::api::Refus;
use crate::code::service::piece_jointe;
use crate::modeles::{humain, ouvert};
use crate::plugins::depot::Depot;
use crate::room::Room;

/// Un fichier de partage fait de ces modèles.
pub(crate) fn fichier_partage(modeles: &[binome_core::modeles::Modele]) -> serde_json::Value {
    partage::fichier(modeles, &[])
}

/// Au plus autant de choses laissées de côté sont nommées.
const MAX_ECARTS: usize = 100;
/// Un fichier partagé, en JSON.
const MAX_PARTAGE: usize = 32 << 20;
/// Ce qu'un export a laissé de côté : du JSON encodé pour une adresse.
const ECARTS: &str = "x-binome-ecarts";

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/projects/{id}/export", get(exporter))
        .route(
            "/api/importer",
            post(importer).layer(DefaultBodyLimit::disable()),
        )
        .route("/api/partage", post(partager))
        .route(
            "/api/partage/importer",
            post(ouvrir).layer(DefaultBodyLimit::max(MAX_PARTAGE)),
        )
}

fn refus(texte: impl Into<String>) -> Refus {
    Refus(StatusCode::BAD_REQUEST, texte.into())
}

/// Une erreur du moteur, avec son texte.
pub(crate) fn dite(e: impl std::fmt::Display) -> Refus {
    Refus(StatusCode::INTERNAL_SERVER_ERROR, format!("{e}"))
}

pub(crate) fn moteur(e: StoreError) -> Refus {
    match e {
        StoreError::NotFound(_) | StoreError::BadId(_) => {
            Refus(StatusCode::NOT_FOUND, tr!("Projet introuvable.").into())
        }
        e => dite(e),
    }
}

/// La salle du projet nommé, s'il y en a un.
fn salle(s: &AppState, projet: Option<&str>) -> Result<Option<Arc<Room>>, Refus> {
    let Some(id) = projet else { return Ok(None) };
    s.store().project(id).map_err(moteur)?;
    s.room(id).map(Some).map_err(Refus::from)
}

/// Un fichier écrit par un Binome plus récent peut dire autre chose : il ne
/// s'ouvre pas à moitié.
fn verifier_version(v: &Value, connue: u64) -> Result<(), String> {
    match v["version"].as_u64() {
        None | Some(0) => Err(tr!("Ce fichier ne dit pas sa version : il est illisible.").into()),
        Some(n) if n <= connue => Ok(()),
        Some(_) => Err(
            tr!("Ce fichier vient d'une version plus récente de Binome : mets Binome à jour pour l'ouvrir.")
                .into(),
        ),
    }
}

/// Remplace chaque secret du coffre par son nom, clés comprises.
pub(crate) fn masquer(m: &Masque, v: Value) -> Value {
    match v {
        Value::String(t) => m.mask(&t).into(),
        Value::Array(l) => l.into_iter().map(|v| masquer(m, v)).collect(),
        Value::Object(o) => o
            .into_iter()
            .map(|(cle, v)| (m.mask(&cle), masquer(m, v)))
            .collect(),
        autre => autre,
    }
}

/// Un flux tel que le document le range (étapes et liens par id), relu.
fn flux_range(brut: &Value) -> Result<Flux, String> {
    let liste = |cle: &str| -> Value {
        let objets = brut[cle].as_object().into_iter().flatten();
        objets
            .map(|(id, v)| {
                let mut v = v.clone();
                if let Some(o) = v.as_object_mut() {
                    o.insert("id".into(), json!(id));
                }
                v
            })
            .collect()
    };
    let seul = |cle: &str| brut[cle].as_str().unwrap_or_default();
    Flux::lire(&json!({
        "nom": seul("nom"), "description": seul("description"),
        "noeuds": liste("noeuds"), "liens": liste("liens"),
    }))
}

/// Un flux venu d'ailleurs ne part ni seul ni sans avoir été relu.
fn a_relire(doc: &LoroDoc, id: &str) -> binome_core::Result<()> {
    doc_flux::activer(doc, id, false)?;
    doc_flux::signer(doc, id, Some(("import", tr!("Un fichier importé"))), true)
}

/// Ajoute des rôles aux réglages.
pub(crate) fn ajouter_roles(s: &AppState, neufs: Vec<Role>) -> Result<(), String> {
    let mut reglages = s.store().settings().map_err(|e| e.to_string())?;
    reglages.roles.extend(neufs);
    binome_store::roles::validate(&reglages.roles)?;
    s.store()
        .save_settings(&reglages)
        .map_err(|e| e.to_string())
}

impl AppState {
    /// Ce qui masque les secrets de l'application et de ces projets. Sans
    /// trousseau, on ne sait pas ce qui est secret : rien ne sort.
    pub(crate) async fn masque_de(&self, projet: Option<&str>) -> Result<Masque, Refus> {
        let reglages = self.store().settings().map_err(dite)?;
        let siens = match projet {
            Some(id) => self.store().project(id).map_err(moteur)?.secrets,
            None => Vec::new(),
        };
        let sources = coffre::sources(&reglages.secrets, &siens, projet.unwrap_or_default(), None);
        let valeurs = self.coffre().values(sources).await.map_err(|e| {
            Refus(
                StatusCode::CONFLICT,
                tr!("Le trousseau ne répond pas ({e}) : sans lui, Binome ne peut pas vérifier qu'aucun secret ne sort."),
            )
        })?;
        Ok(Masque::new(valeurs))
    }
}

pub(crate) async fn a_part<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, Refus> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(dite)?
        .map_err(refus)
}

/// `GET /api/projects/{id}/export?fichiers=&conversation=` : le projet en un
/// fichier ; ce qui n'y est pas est dans l'en-tête `x-binome-ecarts`.
async fn exporter(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(choix): Query<projet::Choix>,
) -> Result<Response, Refus> {
    s.convertir(&id).map_err(moteur)?;
    let info = s.store().project(&id).map_err(moteur)?;
    if info.read_only {
        return Err(refus(tr!(
            "Ce projet vient d'une version plus récente de Binome : exporte-le avec elle."
        )));
    }
    let masque = s.masque_de(Some(&id)).await?;
    let nom = info.name.clone();
    let (f, taille, ecarts) = a_part(move || {
        s.flush_all();
        let reglages = s.store().settings().map_err(|e| e.to_string())?;
        let doc = s.store().load_doc(&info.id).map_err(|e| e.to_string())?;
        let depot = Depot::de(s.store());
        let plugins: Vec<_> = depot
            .du_projet(&info, &doc)
            .into_iter()
            .filter(|p| p.utilise)
            .map(|p| {
                let r = p.retenu;
                let donner = p
                    .fiche
                    .is_some_and(|f| choix.emporte(&r.nom, f.redistribuable));
                let contenu = donner
                    .then(|| depot.contenu(&r.nom, &r.empreinte))
                    .flatten();
                (r, contenu)
            })
            .collect();
        let source = projet::Source {
            plugins: &plugins,
            store: s.store(),
            info: &info,
            roles: &reglages.roles,
            masque: &masque,
            exclus: &reglages.backup_exclude,
            le: OffsetDateTime::now_utc()
                .format(&Rfc3339)
                .unwrap_or_default(),
        };
        let panne = |e: std::io::Error| tr!("Export impossible : {e}.");
        // Sans nom sur le disque : il disparaît quand il est envoyé.
        let f = tempfile::tempfile_in(s.store().root()).map_err(panne)?;
        let mut z = archive::Ecriture::new(BufWriter::new(f), archive::BORNES);
        let ecarts = projet::exporter(&source, &choix, &mut z)?;
        let mut f = z.finir()?.into_inner().map_err(|e| panne(e.into_error()))?;
        let taille = f.seek(SeekFrom::End(0)).map_err(panne)?;
        f.rewind().map_err(panne)?;
        Ok((f, taille, ecarts))
    })
    .await?;
    let corps = Body::from_stream(futures_util::stream::try_unfold(
        tokio::fs::File::from_std(f),
        |mut f| async move {
            let mut morceau = vec![0; 1 << 18];
            let lus = f.read(&mut morceau).await?;
            morceau.truncate(lus);
            Ok::<_, std::io::Error>((!morceau.is_empty()).then_some((morceau, f)))
        },
    ));
    let mut entetes = HeaderMap::new();
    let mut poser = |cle: &'static str, v: String| {
        if let Ok(v) = HeaderValue::from_str(&v) {
            entetes.insert(cle, v);
        }
    };
    poser("content-type", "application/zip".into());
    poser("content-length", taille.to_string());
    poser("cache-control", "no-store".into());
    poser(
        "content-disposition",
        piece_jointe(&nom_de_fichier(&nom, "binome")),
    );
    poser(
        ECARTS,
        crate::cartes::fichiers::encoder(&json!(ecarts).to_string()),
    );
    Ok((entetes, corps).into_response())
}

/// Un nom de fichier fait du nom d'un projet.
fn nom_de_fichier(nom: &str, extension: &str) -> String {
    let propre: String = nom
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_'".contains(c) {
                c
            } else {
                ' '
            }
        })
        .take(80)
        .collect();
    match propre.split_whitespace().collect::<Vec<_>>().join(" ") {
        n if n.is_empty() => format!("projet.{extension}"),
        n => format!("{n}.{extension}"),
    }
}

/// Écrit dans `vers` le fichier que quelqu'un envoie, d'au plus `max` octets.
pub(crate) async fn recevoir(corps: Body, vers: File, max: u64) -> Result<File, Refus> {
    let mut vers = tokio::fs::File::from_std(vers);
    let mut recus: u64 = 0;
    let mut morceaux = corps.into_data_stream();
    while let Some(m) = morceaux.next().await {
        let m = m.map_err(|e| refus(tr!("Envoi coupé : {e}.")))?;
        recus += m.len() as u64;
        if recus > max {
            return Err(Refus(
                StatusCode::PAYLOAD_TOO_LARGE,
                tr!("Ce fichier est trop gros : 2 Gio au plus.").into(),
            ));
        }
        vers.write_all(&m).await.map_err(dite)?;
    }
    vers.flush().await.map_err(dite)?;
    Ok(vers.into_std().await)
}

/// `POST /api/importer` (le fichier lui-même) : un projet neuf, et ce qu'il
/// faut en savoir.
async fn importer(State(s): State<AppState>, corps: Body) -> Result<Json<projet::Importe>, Refus> {
    let vers = tempfile::tempfile_in(s.store().root()).map_err(dite)?;
    let f = recevoir(corps, vers, archive::MAX_RECU).await?;
    let importe = a_part(move || {
        let reglages = s.store().settings().map_err(|e| e.to_string())?;
        let a = archive::Archive::ouvrir(BufReader::new(f), archive::BORNES)?;
        let preparation = s.store().preparer_import().map_err(|e| e.to_string())?;
        let ici = projet::Ici {
            store: s.store(),
            roles: &reglages.roles,
            harness: reglages.default_harness.clone(),
            connus: &|h| binome_agents::catalog::agent(h).is_some(),
        };
        let mut importe = projet::importer(&ici, a, &preparation)?;
        let roles = std::mem::take(&mut importe.roles);
        if !roles.is_empty() {
            ajouter_roles(&s, roles)?;
        }
        Ok(importe)
    })
    .await?;
    tracing::info!(projet = %importe.projet.id, "projet importé");
    Ok(Json(importe))
}

/// `POST /api/partage { projet?, modeles?, cartes?, flux?, roles? }` : le
/// fichier à donner.
async fn partager(
    State(s): State<AppState>,
    Json(c): Json<partage::Choix>,
) -> Result<Json<Value>, Refus> {
    let masque = s.masque_de(c.projet.as_deref()).await?;
    let room = salle(&s, c.projet.as_deref())?;
    let reglages = s.store().settings().map_err(dite)?;
    let v = partage::composer(room.as_deref(), &reglages.roles, &c).map_err(refus)?;
    Ok(Json(masquer(&masque, v)))
}

/// `POST /api/partage/importer { projet?, niveau?, fichier, garder? }`. Sans
/// `garder`, dit seulement ce que contient le fichier.
async fn ouvrir(
    State(s): State<AppState>,
    Json(d): Json<partage::Demande>,
) -> Result<Json<Value>, Refus> {
    let room = salle(&s, d.projet.as_deref())?;
    let (contenu, ecarts) = partage::lire(&d.fichier).map_err(refus)?;
    let Some(cles) = d.garder else {
        let ici = room.as_ref().map_or_else(
            || partage::communs(&s),
            |r| r.tous_les_modeles().into_iter().map(|(_, m)| m).collect(),
        );
        let reglages = s.store().settings().map_err(dite)?;
        let objets = partage::apercu(&contenu, &ici, &reglages.roles);
        return Ok(Json(json!({ "objets": objets, "ecarts": ecarts })));
    };
    if let Some(room) = room.as_ref().filter(|_| d.niveau == Niveau::Projet) {
        ouvert(room)?;
    }
    let poses =
        partage::garder(&s, room.as_deref(), &humain(), d.niveau, contenu, &cles).map_err(refus)?;
    Ok(Json(json!({ "poses": poses })))
}

#[cfg(test)]
mod tests;
