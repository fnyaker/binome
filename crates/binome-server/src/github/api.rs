//! Les routes des demandes de fusion (jeton exigé). Une carte nomme son dépôt :
//! le relire à chaque demande lancerait Git, parfois un conteneur, pour rien.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use super::SERVICE;
use super::client::{A_RELIER, Client};
use super::demandes::{Depot, Detail, Fusion, Neuve, Relecture};
use super::lecture::Demande;
use crate::AppState;
use crate::cartes::api::Refus;
use crate::connexions::{self, Connexion};
use crate::depot::github::{depot_github, jeton_du_pc, nom_valide, propre};
use crate::depot::{Paire, REGLE};
use crate::room::Room;

pub(crate) fn routes() -> Router<AppState> {
    let base = "/api/projects/{id}/code/github";
    let depot = |suite: &str| format!("{base}/{{proprietaire}}/{{nom}}/{suite}");
    let une = |suite: &str| depot(&format!("demandes/{{n}}{suite}"));
    Router::new()
        .route("/api/github/connexion", post(relier).delete(delier))
        .route(base, get(etat))
        .route(&depot("bases"), get(bases))
        .route(&depot("demandes"), get(lister).post(ouvrir))
        .route(&depot("tests/{travail}/journal"), get(journal))
        .route(&depot("fils/{fil}/repondre"), post(repondre))
        .route(&depot("fils/{fil}/regler"), post(regler))
        .route(&une(""), get(detail))
        .route(&une("/fichier"), get(fichier))
        .route(&une("/relecture"), post(relire))
        .route(&une("/prete"), post(prete))
        .route(&une("/mettre-a-jour"), post(mettre_a_jour))
        .route(&une("/fermer"), post(fermer))
        .route(&une("/fusionner"), post(fusionner))
        .route(&une("/branche"), post(branche))
}

fn trousseau(e: String) -> Refus {
    Refus(StatusCode::INTERNAL_SERVER_ERROR, e)
}

fn refus(e: String) -> Refus {
    Refus(StatusCode::CONFLICT, e)
}

#[derive(Deserialize)]
struct Jeton {
    /// Absent : celui que le PC a déjà.
    #[serde(default)]
    jeton: Option<String>,
}

/// Relie GitHub à Binome, une fois l'accès essayé. Rend le compte.
async fn relier(State(s): State<AppState>, Json(j): Json<Jeton>) -> Result<Json<Value>, Refus> {
    let acces = match &j.jeton {
        Some(j) => propre(j).ok_or_else(|| {
            Refus(
                StatusCode::BAD_REQUEST,
                "Ce n'est pas un jeton de GitHub : colle-le en entier, sans rien autour.".into(),
            )
        })?,
        None => jeton_du_pc(&s.agents().search_dirs(), s.agents().home())
            .await
            .ok_or_else(|| {
                refus("Ce PC n'a pas d'accès à GitHub : lance « gh auth login » dans un terminal, ou colle un jeton.".into())
            })?,
    };
    let client = Client::nouveau(&s.github(), &acces)?;
    let accepte = "application/vnd.github+json";
    let r = client
        .demander(Method::GET, &["user"], &[], None, accepte)
        .await
        .map_err(|e| match e.0 {
            A_RELIER => refus("GitHub ne reconnaît pas cet accès.".into()),
            _ => e,
        })?;
    let compte: Value = serde_json::from_slice(&r.corps).unwrap_or_default();
    let compte = compte["login"].as_str().map(String::from);
    let portees = r.entetes.get("x-oauth-scopes");
    let portees = portees.and_then(|p| p.to_str().ok()).unwrap_or_default();
    let c = Connexion {
        acces,
        compte: compte.clone(),
        portees: portees
            .split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect(),
        ..Connexion::default()
    };
    connexions::poser(s.coffre(), SERVICE, &c)
        .await
        .map_err(trousseau)?;
    Ok(Json(json!({ "compte": compte })))
}

async fn delier(State(s): State<AppState>) -> Result<StatusCode, Refus> {
    connexions::retirer(s.coffre(), SERVICE)
        .await
        .map_err(trousseau)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Le dépôt du projet sur GitHub, et le compte relié.
async fn etat(State(s): State<AppState>, Path(id): Path<String>) -> Result<Json<Value>, Refus> {
    let room = s.room(&id)?;
    let (adresse, connexion) = tokio::join!(
        room.adresse_du_distant(),
        connexions::lire(s.coffre(), SERVICE)
    );
    let depot = adresse.map_err(refus)?.as_deref().and_then(depot_github);
    let depot = depot.map(|(p, n)| json!({ "proprietaire": p, "nom": n }));
    let connexion = connexion.map_err(trousseau)?;
    Ok(Json(json!({
        "depot": depot,
        "relie": connexion.is_some(),
        "compte": connexion.and_then(|c| c.compte),
    })))
}

/// Le dépôt que nomme l'adresse, avec l'accès relié.
#[derive(Deserialize)]
struct Lieu {
    id: String,
    proprietaire: String,
    nom: String,
}

async fn depot(s: &AppState, lieu: &Lieu) -> Result<(Arc<Room>, Depot), Refus> {
    let room = s.room(&lieu.id)?;
    if !nom_valide(&lieu.proprietaire) || !nom_valide(&lieu.nom) {
        return Err(Refus(
            StatusCode::BAD_REQUEST,
            "Ce n'est pas un dépôt de GitHub.".into(),
        ));
    }
    let c = connexions::lire(s.coffre(), SERVICE)
        .await
        .map_err(trousseau)?
        .ok_or_else(|| Refus(A_RELIER, "GitHub n'est pas relié à Binome.".into()))?;
    let depot = Depot {
        client: Client::nouveau(&s.github(), &c.acces)?,
        proprietaire: lieu.proprietaire.clone(),
        nom: lieu.nom.clone(),
        moi: c.compte,
    };
    Ok((room, depot))
}

/// Comme [`depot`], pour un geste : un projet archivé n'en fait plus.
async fn depot_ouvert(s: &AppState, lieu: &Lieu) -> Result<(Arc<Room>, Depot), Refus> {
    let (room, d) = depot(s, lieu).await?;
    room.depot_modifiable()
        .map_err(|e| Refus(StatusCode::FORBIDDEN, e))?;
    Ok((room, d))
}

#[derive(Deserialize)]
struct Numero {
    n: u64,
}

async fn bases(State(s): State<AppState>, Path(l): Path<Lieu>) -> Result<Json<Vec<String>>, Refus> {
    depot(&s, &l).await?.1.bases().await.map(Json)
}

#[derive(Deserialize)]
struct Lesquelles {
    #[serde(default)]
    fermees: bool,
}

async fn lister(
    State(s): State<AppState>,
    Path(l): Path<Lieu>,
    Query(q): Query<Lesquelles>,
) -> Result<Json<Vec<Demande>>, Refus> {
    depot(&s, &l).await?.1.lister(q.fermees).await.map(Json)
}

async fn ouvrir(
    State(s): State<AppState>,
    Path(l): Path<Lieu>,
    Json(d): Json<Neuve>,
) -> Result<Json<Demande>, Refus> {
    depot_ouvert(&s, &l).await?.1.ouvrir(&d).await.map(Json)
}

async fn detail(
    State(s): State<AppState>,
    Path(l): Path<Lieu>,
    Path(Numero { n }): Path<Numero>,
) -> Result<Json<Detail>, Refus> {
    depot(&s, &l).await?.1.detail(n).await.map(Json)
}

#[derive(Deserialize)]
struct Lequel {
    chemin: String,
    /// Son nom d'avant, s'il a changé.
    de: Option<String>,
    base: String,
    tete: String,
}

async fn fichier(
    State(s): State<AppState>,
    Path(l): Path<Lieu>,
    Query(q): Query<Lequel>,
) -> Result<Json<Paire>, Refus> {
    let (_, d) = depot(&s, &l).await?;
    d.paire(&q.chemin, q.de.as_deref(), &q.base, &q.tete)
        .await
        .map(Json)
}

#[derive(Deserialize)]
struct Travail {
    travail: u64,
}

async fn journal(
    State(s): State<AppState>,
    Path(l): Path<Lieu>,
    Path(t): Path<Travail>,
) -> Result<String, Refus> {
    depot(&s, &l).await?.1.journal(t.travail).await
}

async fn relire(
    State(s): State<AppState>,
    Path(l): Path<Lieu>,
    Path(Numero { n }): Path<Numero>,
    Json(r): Json<Relecture>,
) -> Result<StatusCode, Refus> {
    depot_ouvert(&s, &l).await?.1.relire(n, &r).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct LeFil {
    fil: String,
}

#[derive(Deserialize)]
struct Reponse {
    texte: String,
}

async fn repondre(
    State(s): State<AppState>,
    Path(l): Path<Lieu>,
    Path(f): Path<LeFil>,
    Json(r): Json<Reponse>,
) -> Result<StatusCode, Refus> {
    let (_, d) = depot_ouvert(&s, &l).await?;
    d.repondre(&f.fil, &r.texte).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Regle {
    regle: bool,
}

async fn regler(
    State(s): State<AppState>,
    Path(l): Path<Lieu>,
    Path(f): Path<LeFil>,
    Json(r): Json<Regle>,
) -> Result<StatusCode, Refus> {
    depot_ouvert(&s, &l)
        .await?
        .1
        .regler(&f.fil, r.regle)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn prete(
    State(s): State<AppState>,
    Path(l): Path<Lieu>,
    Path(Numero { n }): Path<Numero>,
) -> Result<StatusCode, Refus> {
    let (_, d) = depot_ouvert(&s, &l).await?;
    d.sortir_du_brouillon(n).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Tete {
    tete: String,
}

async fn mettre_a_jour(
    State(s): State<AppState>,
    Path(l): Path<Lieu>,
    Path(Numero { n }): Path<Numero>,
    Json(t): Json<Tete>,
) -> Result<StatusCode, Refus> {
    let (_, d) = depot_ouvert(&s, &l).await?;
    d.mettre_a_jour(n, &t.tete).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Fermer {
    fermee: bool,
}

async fn fermer(
    State(s): State<AppState>,
    Path(l): Path<Lieu>,
    Path(Numero { n }): Path<Numero>,
    Json(f): Json<Fermer>,
) -> Result<StatusCode, Refus> {
    depot_ouvert(&s, &l).await?.1.fermer(n, f.fermee).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn fusionner(
    State(s): State<AppState>,
    Path(l): Path<Lieu>,
    Path(Numero { n }): Path<Numero>,
    Json(f): Json<Fusion>,
) -> Result<Json<Value>, Refus> {
    let (_, d) = depot_ouvert(&s, &l).await?;
    let avis = d.fusionner(n, &f).await?;
    Ok(Json(json!({ "avis": avis })))
}

#[derive(Deserialize)]
struct Branche {
    nom: String,
    /// Une autre branche à lire aussi, sans y aller : celle à fusionner.
    #[serde(default)]
    aussi: Option<String>,
}

/// Met le projet sur la branche d'une demande, pour y corriger.
async fn branche(
    State(s): State<AppState>,
    Path(l): Path<Lieu>,
    Json(b): Json<Branche>,
) -> Result<StatusCode, Refus> {
    let room = s.room(&l.id)?;
    room.aller_sur(&REGLE, &b.nom).await.map_err(refus)?;
    if let Some(autre) = &b.aussi {
        room.rapporter(&REGLE, autre).await.map_err(refus)?;
    }
    Ok(StatusCode::NO_CONTENT)
}
