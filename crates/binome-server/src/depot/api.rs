//! L'API de Git pour la carte « Code » (voir `docs/code.md`, § 5).

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Donnee, EtatGit, Paire, REGLE};
use crate::AppState;
use crate::cartes::api::Refus;

pub(crate) fn routes() -> Router<AppState> {
    let git = |suite: &str| format!("/api/projects/{{id}}/code/git{suite}");
    Router::new()
        .route(&git(""), get(etat))
        .route(&git("/fichier"), get(fichier))
        .route(&git("/commits/{commit}"), get(commit))
        .route(&git("/commits/{commit}/fichier"), get(fichier_du_commit))
        .route(&git("/depot"), post(creer))
        .route(&git("/branche"), post(branche))
        .route(&git("/commit"), post(commiter))
        .route(&git("/pousser"), post(pousser))
        .route(&git("/recuperer"), post(recuperer))
}

fn refus(texte: String) -> Refus {
    Refus(StatusCode::CONFLICT, texte)
}

fn introuvable(texte: String) -> Refus {
    Refus(StatusCode::NOT_FOUND, texte)
}

type EtatOuRefus = Result<Json<EtatGit>, Refus>;

async fn etat(State(s): State<AppState>, Path(id): Path<String>) -> EtatOuRefus {
    Ok(Json(s.room(&id)?.etat_git().await))
}

#[derive(Deserialize)]
struct Lequel {
    chemin: String,
}

async fn fichier(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<Lequel>,
) -> Result<Json<Paire>, Refus> {
    let paire = s.room(&id)?.fichier_git(&q.chemin).await;
    paire.map(Json).map_err(introuvable)
}

async fn commit(
    State(s): State<AppState>,
    Path((id, commit)): Path<(String, String)>,
) -> Result<Json<Value>, Refus> {
    let lu = s.room(&id)?.commit_git(&commit).await;
    let (message, fichiers) = lu.map_err(introuvable)?;
    Ok(Json(json!({ "message": message, "fichiers": fichiers })))
}

async fn fichier_du_commit(
    State(s): State<AppState>,
    Path((id, commit)): Path<(String, String)>,
    Query(q): Query<Lequel>,
) -> Result<Json<Paire>, Refus> {
    let paire = s.room(&id)?.fichier_du_commit(&commit, &q.chemin).await;
    paire.map(Json).map_err(introuvable)
}

async fn creer(State(s): State<AppState>, Path(id): Path<String>) -> EtatOuRefus {
    let room = s.room(&id)?;
    room.creer_depot().await.map_err(refus)?;
    Ok(Json(room.etat_git().await))
}

#[derive(Deserialize)]
struct Branche {
    nom: String,
    #[serde(default)]
    creer: bool,
}

async fn branche(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(b): Json<Branche>,
) -> EtatOuRefus {
    let room = s.room(&id)?;
    let nom = b.nom.trim();
    room.changer_branche(nom, b.creer).await.map_err(refus)?;
    Ok(Json(room.etat_git().await))
}

#[derive(Deserialize)]
struct Demande {
    message: String,
    chemins: Vec<String>,
    #[serde(default)]
    identite: Option<Donnee>,
}

async fn commiter(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(d): Json<Demande>,
) -> EtatOuRefus {
    let room = s.room(&id)?;
    room.commiter(&d.message, &d.chemins, d.identite.as_ref(), None)
        .await
        .map_err(refus)?;
    Ok(Json(room.etat_git().await))
}

#[derive(Deserialize)]
struct Ou {
    #[serde(default)]
    adresse: Option<String>,
}

async fn pousser(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(o): Json<Ou>,
) -> EtatOuRefus {
    let room = s.room(&id)?;
    let envoi = room
        .preparer_envoi(&REGLE, o.adresse.as_deref())
        .await
        .map_err(refus)?;
    room.relire_envoi(None, &envoi).await.map_err(refus)?;
    room.envoyer(&REGLE, &envoi).await.map_err(refus)?;
    Ok(Json(room.etat_git().await))
}

#[derive(Deserialize)]
struct Retrait {
    /// Voir ce qu'il y a de neuf, sans faire avancer la branche.
    #[serde(default)]
    regarder: bool,
}

async fn recuperer(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(r): Json<Retrait>,
) -> Result<Json<Value>, Refus> {
    let room = s.room(&id)?;
    let source = room.preparer_retrait(&REGLE).await.map_err(refus)?;
    let ecart = room
        .recuperer(&REGLE, &source, !r.regarder)
        .await
        .map_err(refus)?;
    if ecart.diverge() && !r.regarder {
        return Err(refus(ecart.dire(&source)));
    }
    Ok(Json(
        json!({ "etat": room.etat_git().await, "neufs": ecart.la }),
    ))
}
