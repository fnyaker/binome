//! Les routes des connaissances (docs/connaissances.md § 7), jeton exigé.
//! Chacune travaille hors de l'exécuteur tokio.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use binome_connaissances::mots::cherches;
use binome_core::memoire::{self, Note, Souvenir};
use binome_core::{Actor, ActorKind, CoreError, ops};
use serde::{Deserialize, Serialize};

use super::resultats::{Resultat, portees};
use super::sources::{FICHIER, GENRES};
use super::{Etat, Question};
use crate::cartes::api::Refus;
use crate::chat::now_rfc3339;
use crate::chat::securite::ARCHIVED_TOOL_TEXT;
use crate::room::Room;
use crate::{ApiError, AppState};

const LIMITE: usize = 20;
const MAX_LIMITE: usize = 50;
/// Une question plus longue est coupée.
pub(super) const MAX_QUESTION: usize = 1000;
/// Questions proposées quand la carte est vide.
const QUESTIONS: usize = 3;

pub(crate) type Rendu<T> = Result<T, Refus>;

pub(crate) fn invalide(texte: impl Into<String>) -> Refus {
    Refus(StatusCode::BAD_REQUEST, texte.into())
}

/// Fait `f` avec le projet, sans bloquer personne.
pub(crate) async fn sur<T: Send + 'static>(
    s: &AppState,
    id: &str,
    f: impl FnOnce(&Room) -> Rendu<T> + Send + 'static,
) -> Rendu<T> {
    let room: Arc<Room> = s.room_prete(id).await.map_err(|e| match e {
        ApiError::NotFound(_) => Refus(StatusCode::NOT_FOUND, "Projet introuvable.".into()),
        e => e.into(),
    })?;
    tokio::task::spawn_blocking(move || f(&room))
        .await
        .unwrap_or_else(|e| Err(Refus(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())))
}

#[derive(Deserialize)]
struct Cherche {
    #[serde(default)]
    q: String,
    #[serde(default)]
    types: String,
    limite: Option<usize>,
}

#[derive(Serialize)]
struct Reponse {
    resultats: Vec<Resultat>,
    etat: Etat,
}

/// Les types demandés ; aucun : tous.
pub(super) fn lire_types<'a>(types: impl Iterator<Item = &'a str>) -> Result<Vec<String>, String> {
    let types = types.map(str::trim).filter(|t| !t.is_empty());
    types
        .map(|t| {
            GENRES
                .contains(&t)
                .then(|| t.to_string())
                .ok_or_else(|| format!("Type inconnu : « {t} ». Types : {}.", GENRES.join(", ")))
        })
        .collect()
}

/// Cherche avec ce que `agent` peut lire (`None` : l'humain).
pub(super) fn trouver(
    room: &Room,
    agent: Option<&str>,
    texte: &str,
    genres: &[String],
    debut: Option<&str>,
    limite: usize,
) -> Result<Vec<Resultat>, String> {
    let texte: String = texte.chars().take(MAX_QUESTION).collect();
    let trouves = room.connaissances.chercher(&Question {
        texte: &texte,
        genres,
        portees: &portees(room, agent),
        debut,
        limite,
    })?;
    let (mots, masque) = (cherches(&texte), room.chat().masque());
    Ok(trouves
        .into_iter()
        .map(|t| Resultat::de(t, &mots, &masque))
        .collect())
}

async fn chercher(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<Cherche>,
) -> Rendu<Json<Reponse>> {
    sur(&s, &id, move |room| {
        let genres = lire_types(q.types.split(',')).map_err(invalide)?;
        let limite = q.limite.unwrap_or(LIMITE).clamp(1, MAX_LIMITE);
        let resultats = if q.q.trim().is_empty() {
            Vec::new()
        } else {
            trouver(room, None, &q.q, &genres, None, limite)
                .map_err(|e| Refus(StatusCode::CONFLICT, e))?
        };
        Ok(Json(Reponse {
            resultats,
            etat: room.connaissances.etat(),
        }))
    })
    .await
}

async fn etat(State(s): State<AppState>, Path(id): Path<String>) -> Rendu<Json<Etat>> {
    sur(&s, &id, |room| Ok(Json(room.connaissances.etat()))).await
}

async fn refaire(State(s): State<AppState>, Path(id): Path<String>) -> Rendu<Json<Etat>> {
    sur(&s, &id, |room| {
        room.connaissances.refaire();
        Ok(Json(room.connaissances.etat()))
    })
    .await
}

async fn questions(State(s): State<AppState>, Path(id): Path<String>) -> Rendu<Json<Vec<String>>> {
    sur(&s, &id, |room| Ok(Json(proposer(room)))).await
}

/// Trois questions tirées du projet : un document ou le fichier lisible le
/// plus récent, puis d'autres titres.
fn proposer(room: &Room) -> Vec<String> {
    let mut titres: Vec<String> = room.read(|doc| {
        let documents = ops::documents(doc);
        let documents = documents.iter().filter_map(|id| ops::document(doc, id));
        let canevas = ops::canvases(doc).into_iter().filter(|c| c.2.is_some());
        documents
            .map(|(titre, _)| titre)
            .chain(canevas.map(|(_, nom, _)| nom))
            .filter(|t| !t.trim().is_empty())
            .collect()
    });
    let mut vus = HashSet::new();
    titres.retain(|t| vus.insert(t.clone()));
    let mut fichiers: Vec<(Reverse<i64>, String)> = room
        .connaissances
        .sources(FICHIER)
        .into_iter()
        .filter(|(_, d)| d.ecarte.is_none() && d.taille > 0)
        .filter_map(|(cle, d)| {
            let chemin = cle.strip_prefix("fichier:")?;
            let nom = chemin.rsplit('/').next()?;
            let (_, ext) = nom.rsplit_once('.')?;
            let a_lire = ["md", "pdf", "txt", "docx", "odt"].contains(&&*ext.to_lowercase());
            a_lire.then(|| (Reverse(d.date), nom.to_string()))
        })
        .collect();
    fichiers.sort();
    // Deux README.md font une seule question.
    let mut vus = HashSet::new();
    fichiers.retain(|(_, nom)| vus.insert(nom.clone()));
    let mut fichiers = fichiers.into_iter().map(|(_, n)| format!("Que dit {n} ?"));
    let mut titres = titres.into_iter().map(|t| format!("Où en est « {t} » ?"));
    // Un de chaque, tant qu'il y en a.
    let tour_a_tour = (0..QUESTIONS).flat_map(|_| [fichiers.next(), titres.next()]);
    let masque = room.chat().masque();
    let questions = tour_a_tour.flatten().take(QUESTIONS);
    questions.map(|q| masque.mask(&q)).collect()
}

async fn lire_memoire(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Rendu<Json<Vec<Souvenir>>> {
    sur(&s, &id, |room| Ok(Json(room.read(memoire::souvenirs)))).await
}

#[derive(Deserialize)]
struct Ecrit {
    #[serde(default)]
    id: Option<String>,
    titre: String,
    texte: String,
    #[serde(default)]
    epingle: Option<bool>,
    #[serde(default)]
    nom: String,
}

#[derive(Deserialize)]
struct Qui {
    #[serde(default)]
    nom: String,
}

/// L'humain, sous le nom qu'il s'est donné.
pub(crate) fn humain(nom: &str) -> Actor {
    let nom = nom.trim();
    Actor {
        id: "humain".into(),
        name: if nom.is_empty() { "Humain" } else { nom }
            .chars()
            .take(80)
            .collect(),
        kind: ActorKind::Human,
    }
}

/// Un projet archivé, ou venu d'un Binome plus récent, se lit seulement.
fn ouvert(room: &Room) -> Rendu<()> {
    if room.chat().is_archived() {
        return Err(Refus(StatusCode::FORBIDDEN, ARCHIVED_TOOL_TEXT.into()));
    }
    if room.lecture_seule() {
        let texte =
            "Ce projet vient d'une version plus récente de Binome : il est en lecture seule.";
        return Err(Refus(StatusCode::FORBIDDEN, texte.into()));
    }
    Ok(())
}

fn refuse(e: anyhow::Error) -> Refus {
    match e.downcast_ref::<CoreError>() {
        Some(CoreError::Refus(t)) => invalide(t.clone()),
        _ => Refus(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// La note existe encore : sinon, l'interface le dit autrement.
fn connue(room: &Room, id: &str) -> Rendu<()> {
    if room.read(|doc| memoire::souvenir(doc, id)).is_some() {
        return Ok(());
    }
    let texte = "Cette note n'est plus dans la mémoire.";
    Err(Refus(StatusCode::NOT_FOUND, texte.into()))
}

async fn ecrire_memoire(
    State(s): State<AppState>,
    Path(projet): Path<String>,
    Json(e): Json<Ecrit>,
) -> Rendu<Json<Souvenir>> {
    sur(&s, &projet, move |room| {
        ouvert(room)?;
        if let Some(id) = &e.id {
            connue(room, id)?;
        }
        let acteur = humain(&e.nom);
        let quand = now_rfc3339();
        let note = Note {
            id: e.id.as_deref(),
            titre: &e.titre,
            texte: &e.texte,
            epingle: e.epingle,
            auteur: &acteur.name,
            quand: &quand,
        };
        room.edit(&acteur, "mémoire : note écrite", |doc| {
            memoire::retenir(doc, &note, false)
        })
        .map(Json)
        .map_err(refuse)
    })
    .await
}

async fn effacer_memoire(
    State(s): State<AppState>,
    Path((projet, id)): Path<(String, String)>,
    Query(q): Query<Qui>,
) -> Rendu<StatusCode> {
    sur(&s, &projet, move |room| {
        ouvert(room)?;
        connue(room, &id)?;
        room.edit(&humain(&q.nom), "mémoire : note oubliée", |doc| {
            memoire::oublier(doc, &id, false)
        })
        .map_err(refuse)?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

pub(crate) fn routes() -> Router<AppState> {
    let base = "/api/projects/{id}/connaissances";
    Router::new()
        .route(&format!("{base}/chercher"), get(chercher))
        .route(&format!("{base}/etat"), get(etat))
        .route(&format!("{base}/refaire"), post(refaire))
        .route(&format!("{base}/questions"), get(questions))
        .route(
            &format!("{base}/memoire"),
            get(lire_memoire).put(ecrire_memoire),
        )
        .route(
            &format!("{base}/memoire/{{souvenir}}"),
            delete(effacer_memoire),
        )
}
