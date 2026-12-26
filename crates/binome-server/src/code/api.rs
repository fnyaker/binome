//! Les routes de la carte Code (`/api/projects/{id}/code/…`, jeton exigé),
//! Git à part. Chacune travaille hors de l'exécuteur tokio.

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderName, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use binome_core::{Actor, ActorKind};
use binome_store::versions::{MAX_VERSIONS, Proposition, Version};
use serde::{Deserialize, Serialize};

use super::actions::{Annulation, Base, Enregistre};
use super::copies::{Copie, MiseAJour, Reprise, noms};
use super::lecture::{Fichier, Liste, Paire, Trouves};
use super::propositions::Demande;
use super::reserves::Reserve;
use super::{Code, Echec, invalide};
use crate::room::Room;
use crate::{ApiError, AppState};

/// Un texte de 1 Mio et sa base, écrits en JSON (`\n` compte double).
const MAX_CORPS: usize = 16 * 1024 * 1024;
/// Versions rendues sans autre demande.
const VERSIONS: usize = 50;

impl IntoResponse for Echec {
    fn into_response(self) -> Response {
        match self {
            Echec::Refus(statut, texte) => (statut, texte).into_response(),
            Echec::Conflit(c) => (StatusCode::CONFLICT, Json(*c)).into_response(),
        }
    }
}

/// Une erreur d'une route : la nôtre, ou « projet introuvable ».
pub(crate) enum Erreur {
    Projet(ApiError),
    Code(Echec),
}

impl From<ApiError> for Erreur {
    fn from(e: ApiError) -> Self {
        Erreur::Projet(e)
    }
}

impl From<Echec> for Erreur {
    fn from(e: Echec) -> Self {
        Erreur::Code(e)
    }
}

impl IntoResponse for Erreur {
    fn into_response(self) -> Response {
        match self {
            Erreur::Projet(e) => e.into_response(),
            Erreur::Code(e) => e.into_response(),
        }
    }
}

pub(crate) type Rendu<T> = Result<T, Erreur>;

/// Fait `f` sur les fichiers du projet, sans bloquer personne.
pub(crate) async fn sur<T: Send + 'static>(
    room: &Room,
    f: impl FnOnce(&Code) -> Result<T, Echec> + Send + 'static,
) -> Rendu<T> {
    let code = Arc::clone(room.chat().code());
    let fait = tokio::task::spawn_blocking(move || f(&code)).await;
    Ok(fait.unwrap_or_else(|e| {
        Err(Echec::Refus(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Le moteur a rencontré une erreur : {e}."),
        ))
    })?)
}

#[derive(Deserialize)]
struct Ou {
    #[serde(default)]
    chemin: String,
    #[serde(default)]
    nom: String,
}

async fn dossier(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<Ou>,
) -> Rendu<Json<Liste>> {
    sur(&*s.room(&id)?, move |c| c.lister(&q.chemin))
        .await
        .map(Json)
}

async fn lire(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<Ou>,
) -> Rendu<Json<Fichier>> {
    sur(&*s.room(&id)?, move |c| c.fichier(&q.chemin))
        .await
        .map(Json)
}

/// Une image du projet. Un SVG est un document : le bac à sable et la
/// politique l'empêchent d'agir, même ouvert seul.
async fn image(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<Ou>,
) -> Rendu<Response> {
    let (sorte, octets) = sur(&*s.room(&id)?, move |c| c.image(&q.chemin)).await?;
    let entetes: [(HeaderName, &str); 4] = [
        (header::CONTENT_TYPE, sorte),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::CACHE_CONTROL, "no-store"),
        (
            header::CONTENT_SECURITY_POLICY,
            "sandbox; default-src 'none'; style-src 'unsafe-inline'",
        ),
    ];
    Ok((entetes, octets).into_response())
}

#[derive(Deserialize)]
struct Ecrire {
    chemin: String,
    texte: String,
    base: Option<Base>,
    #[serde(default)]
    nom: String,
}

async fn ecrire(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(e): Json<Ecrire>,
) -> Rendu<Json<Enregistre>> {
    sur(&*s.room(&id)?, move |c| {
        c.enregistrer(&e.chemin, &e.texte, e.base.as_ref(), &e.nom)
    })
    .await
    .map(Json)
}

async fn supprimer(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<Ou>,
) -> Rendu<StatusCode> {
    sur(&*s.room(&id)?, move |c| c.supprimer(&q.chemin, &q.nom)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Renommer {
    de: String,
    vers: String,
    #[serde(default)]
    nom: String,
}

async fn renommer(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(r): Json<Renommer>,
) -> Rendu<StatusCode> {
    sur(&*s.room(&id)?, move |c| c.renommer(&r.de, &r.vers, &r.nom)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Recherche {
    #[serde(default)]
    q: String,
    /// `true` ou `1` : la casse compte.
    #[serde(default)]
    casse: String,
}

async fn chercher(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(r): Query<Recherche>,
) -> Rendu<Json<Trouves>> {
    let casse = ["true", "1"].contains(&r.casse.as_str());
    sur(&*s.room(&id)?, move |c| c.chercher(&r.q, casse))
        .await
        .map(Json)
}

#[derive(Deserialize)]
struct Tranche {
    chemin: Option<String>,
    avant: Option<i64>,
    limite: Option<usize>,
}

async fn versions(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(t): Query<Tranche>,
) -> Rendu<Json<Vec<Version>>> {
    let limite = t.limite.unwrap_or(VERSIONS).min(MAX_VERSIONS);
    sur(&*s.room(&id)?, move |c| {
        c.versions(t.chemin.as_deref(), t.avant, limite)
    })
    .await
    .map(Json)
}

async fn paire(
    State(s): State<AppState>,
    Path((id, version)): Path<(String, i64)>,
    Query(q): Query<Ou>,
) -> Rendu<Json<Paire>> {
    sur(&*s.room(&id)?, move |c| c.paire(version, &q.chemin))
        .await
        .map(Json)
}

#[derive(Deserialize)]
struct Annuler {
    chemins: Option<Vec<String>>,
    #[serde(default)]
    nom: String,
}

async fn annuler(
    State(s): State<AppState>,
    Path((id, version)): Path<(String, i64)>,
    Json(a): Json<Annuler>,
) -> Rendu<Json<Annulation>> {
    sur(&*s.room(&id)?, move |c| {
        c.annuler(version, a.chemins.as_deref(), &a.nom)
    })
    .await
    .map(Json)
}

async fn propositions(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Rendu<Json<Vec<Proposition>>> {
    sur(&*s.room(&id)?, |c| c.propositions()).await.map(Json)
}

#[derive(Deserialize)]
struct Proposer {
    chemin: String,
    base: Option<Base>,
    texte: String,
    #[serde(default)]
    commentaire: String,
    agent: String,
    #[serde(default)]
    nom: String,
}

async fn proposer(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(p): Json<Proposer>,
) -> Rendu<Json<Proposition>> {
    let room = s.room(&id)?;
    let agents = room.chat().project().map(|p| p.agents).unwrap_or_default();
    let agent = agents
        .into_iter()
        .find(|a| a.id == p.agent)
        .ok_or_else(|| invalide("Cet agent n'est plus dans le projet."))?;
    let nom = match p.nom.trim() {
        "" => "Humain".to_string(),
        n => n.to_string(),
    };
    let auteur = Actor {
        id: "humain".into(),
        name: nom,
        kind: ActorKind::Human,
    };
    let ids = [agent.id.clone()];
    let (proposition, message) = sur(&room, move |c| {
        c.proposer(&Demande {
            chemin: &p.chemin,
            base: p.base.as_ref(),
            texte: &p.texte,
            commentaire: &p.commentaire,
            agent: (&agent.id, &agent.name),
            nom: &p.nom,
        })
    })
    .await?;
    room.chat().deliver(&auteur, &message, &ids);
    Ok(Json(proposition))
}

async fn retirer(
    State(s): State<AppState>,
    Path((id, proposition)): Path<(String, i64)>,
) -> Rendu<StatusCode> {
    sur(&*s.room(&id)?, move |c| c.retirer_proposition(proposition)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn reserves(State(s): State<AppState>, Path(id): Path<String>) -> Rendu<Json<Vec<Reserve>>> {
    sur(&*s.room(&id)?, |c| Ok(c.reserves())).await.map(Json)
}

#[derive(Deserialize)]
struct Tenu {
    agent: String,
    chemin: String,
}

/// L'humain rend un fichier réservé aux autres agents.
async fn liberer(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(t): Query<Tenu>,
) -> Rendu<StatusCode> {
    sur(
        &*s.room(&id)?,
        move |c| Ok(c.liberer(&t.agent, &[t.chemin])),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Une copie de travail et où en est son agent.
#[derive(Serialize)]
struct CopieVue {
    #[serde(flatten)]
    copie: Copie,
    /// L'agent est encore dans le projet.
    vivant: bool,
    /// Il travaille : sa copie change encore.
    occupe: bool,
}

async fn copies(State(s): State<AppState>, Path(id): Path<String>) -> Rendu<Json<Vec<CopieVue>>> {
    let room = s.room(&id)?;
    let copies = sur(&room, |c| c.copies()).await?;
    let agents = room.chat().project().map(|p| p.agents).unwrap_or_default();
    let vues = copies.into_iter().map(|copie| CopieVue {
        vivant: agents.iter().any(|a| a.id == copie.id),
        occupe: room.chat().is_busy(&copie.id),
        copie,
    });
    Ok(Json(vues.collect()))
}

async fn paire_copie(
    State(s): State<AppState>,
    Path((id, copie)): Path<(String, String)>,
    Query(q): Query<Ou>,
) -> Rendu<Json<Paire>> {
    sur(&*s.room(&id)?, move |c| c.paire_copie(&copie, &q.chemin))
        .await
        .map(Json)
}

/// On ne touche pas à la copie d'un agent qui y travaille.
fn copie_au_repos(room: &Room, agent: &str) -> Result<(), Echec> {
    if !room.chat().is_busy(agent) {
        return Ok(());
    }
    Err(Echec::Refus(
        StatusCode::CONFLICT,
        format!(
            "{} travaille dans cette copie : attends la fin de son tour, ou arrête-le.",
            room.chat().agent_name(agent)
        ),
    ))
}

#[derive(Deserialize)]
struct Reprendre {
    chemins: Option<Vec<String>>,
    sceau: Option<String>,
}

async fn reprendre_copie(
    State(s): State<AppState>,
    Path((id, copie)): Path<(String, String)>,
    Json(r): Json<Reprendre>,
) -> Rendu<Json<Vec<String>>> {
    let room = s.room(&id)?;
    copie_au_repos(&room, &copie)?;
    let message = room.chat().dernier_message(&copie);
    sur(&room, move |c| {
        let faits = c.reprendre_copie(&Reprise {
            cle: copie.clone(),
            chemins: r.chemins,
            sceau: r.sceau,
            resume: "Repris depuis sa copie".into(),
            message,
            essai: false,
        })?;
        let avis = format!(
            "L'humain a repris dans le projet, depuis ta copie : {}.",
            noms(&faits)
        );
        c.prevenir_copie(&copie, avis)?;
        Ok(faits)
    })
    .await
    .map(Json)
}

async fn avancer_copie(
    State(s): State<AppState>,
    Path((id, copie)): Path<(String, String)>,
) -> Rendu<Json<MiseAJour>> {
    let room = s.room(&id)?;
    copie_au_repos(&room, &copie)?;
    sur(&room, move |c| {
        let fait = c.mettre_a_jour_copie(&copie)?;
        if !fait.est_vide() {
            c.prevenir_copie(&copie, fait.texte())?;
        }
        Ok(fait)
    })
    .await
    .map(Json)
}

async fn effacer_copie(
    State(s): State<AppState>,
    Path((id, copie)): Path<(String, String)>,
) -> Rendu<StatusCode> {
    let room = s.room(&id)?;
    copie_au_repos(&room, &copie)?;
    room.arreter_recettes_en_copie(|agent| agent == copie);
    sur(&room, move |c| c.effacer_copie(&copie)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Les routes, à poser derrière le jeton.
pub(crate) fn routes() -> Router<AppState> {
    let base = "/api/projects/{id}/code";
    let route = |chemin: &str| format!("{base}/{chemin}");
    Router::new()
        .route(&route("dossier"), get(dossier))
        .route(&route("fichier"), get(lire).put(ecrire).delete(supprimer))
        .route(&route("image"), get(image))
        .route(&route("renommer"), post(renommer))
        .route(&route("chercher"), get(chercher))
        .route(&route("versions"), get(versions))
        .route(&route("versions/{version}/fichier"), get(paire))
        .route(&route("versions/{version}/annuler"), post(annuler))
        .route(&route("reserves"), get(reserves).delete(liberer))
        .route(&route("copies"), get(copies))
        .route(&route("copies/{copie}"), delete(effacer_copie))
        .route(&route("copies/{copie}/fichier"), get(paire_copie))
        .route(&route("copies/{copie}/reprendre"), post(reprendre_copie))
        .route(&route("copies/{copie}/mettre-a-jour"), post(avancer_copie))
        .route(&route("propositions"), get(propositions).post(proposer))
        .route(&route("propositions/{proposition}"), delete(retirer))
        .merge(super::api_fichier::routes())
        .layer(DefaultBodyLimit::max(MAX_CORPS))
}
