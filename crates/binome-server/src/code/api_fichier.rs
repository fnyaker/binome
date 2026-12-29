//! Les routes de la carte Fichier (docs/fichier.md § 6), sous
//! `/api/projects/{id}/code/`, jeton exigé.

use axum::body::Body;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use axum::routing::get;
use axum::{Json, Router};
use binome_langue::tr;
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};

use super::actions::Enregistre;
use super::api::{Rendu, sur};
use super::classeur::Classeur;
use super::contenu::{Cote, Infos, Recent, Voulu};
use super::service::{POLITIQUE, Service, servir};
use super::{Echec, invalide};
use crate::AppState;
use crate::acces::{Associe, Provenance};
use crate::cartes::api::origine_vue_de;

/// Un fichier que l'humain remplace.
const MAX_REMPLACE: usize = 50 * 1024 * 1024;

#[derive(Deserialize)]
pub(crate) struct Demande {
    #[serde(default)]
    chemin: String,
    version: Option<i64>,
    #[serde(default)]
    cote: Cote,
    /// `1` ou `true` : en pièce jointe.
    #[serde(default)]
    telecharger: String,
    /// La feuille d'un classeur.
    #[serde(default)]
    feuille: String,
}

impl Demande {
    pub(crate) fn voulu(&self) -> Voulu {
        Voulu {
            chemin: self.chemin.clone(),
            version: self.version,
            cote: self.cote,
        }
    }

    pub(crate) fn service(&self) -> Service<'static> {
        Service {
            politique: POLITIQUE,
            telecharger: ["1", "true"].contains(&self.telecharger.as_str()),
            sorte: None,
        }
    }
}

async fn infos(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<Demande>,
) -> Rendu<Json<Infos>> {
    sur(&*s.room(&id)?, move |c| c.infos(&q.voulu()))
        .await
        .map(Json)
}

async fn octets(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<Demande>,
    entetes: HeaderMap,
) -> Rendu<Response> {
    let service = q.service();
    let contenu = sur(&*s.room(&id)?, move |c| c.contenu(&q.voulu())).await?;
    Ok(servir(contenu, &entetes, &service))
}

#[derive(Deserialize)]
struct Remplacer {
    chemin: String,
    /// L'empreinte du fichier lu ; vide : il n'existait pas.
    #[serde(default)]
    base: String,
    #[serde(default)]
    nom: String,
}

/// Le corps d'une requête, `max` octets au plus.
async fn recevoir(corps: Body, max: usize) -> Result<Vec<u8>, Echec> {
    let mut out = Vec::new();
    let mut flux = corps.into_data_stream();
    while let Some(m) = flux.next().await {
        let m = m.map_err(|_| invalide(tr!("Le fichier n'est pas arrivé en entier.")))?;
        if out.len() + m.len() > max {
            return Err(Echec::Refus(
                StatusCode::PAYLOAD_TOO_LARGE,
                tr!("Fichier trop gros pour s'enregistrer d'ici : 50 Mio au plus.").into(),
            ));
        }
        out.extend_from_slice(&m);
    }
    Ok(out)
}

async fn remplacer(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<Remplacer>,
    corps: Body,
) -> Rendu<Json<Enregistre>> {
    let room = s.room(&id)?;
    let octets = recevoir(corps, MAX_REMPLACE).await?;
    sur(&room, move |c| {
        c.remplacer(&q.chemin, &octets, &q.base, &q.nom)
    })
    .await
    .map(Json)
}

async fn classeur(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<Demande>,
) -> Rendu<Json<Classeur>> {
    sur(&*s.room(&id)?, move |c| c.classeur(&q.voulu(), &q.feuille))
        .await
        .map(Json)
}

async fn recents(State(s): State<AppState>, Path(id): Path<String>) -> Rendu<Json<Vec<Recent>>> {
    sur(&*s.room(&id)?, |c| c.recents()).await.map(Json)
}

/// L'adresse d'une page du projet, sur l'origine des cartes.
async fn page_html(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Extension(provenance): Extension<Provenance>,
    appareil: Option<Extension<Associe>>,
    Query(q): Query<Demande>,
    entetes: HeaderMap,
) -> Rendu<Json<Value>> {
    let v = q.voulu();
    let trouve = v.clone();
    let contenu = sur(&*s.room(&id)?, move |c| c.contenu(&trouve)).await?;
    if contenu.vue() != super::contenu::Vue::Html {
        return Err(invalide(tr!("« {} » n'est pas une page HTML.", v.chemin)).into());
    }
    // La page vit sous l'autre nom de la machine que l'interface.
    let hote = entetes.get(header::HOST).and_then(|h| h.to_str().ok());
    let base = origine_vue_de(&s, provenance, hote.unwrap_or("localhost")).ok_or_else(|| {
        Echec::Refus(
            StatusCode::SERVICE_UNAVAILABLE,
            tr!("L'origine des cartes n'est pas démarrée.").into(),
        )
    })?;
    let lecteur = appareil.map(|Extension(a)| a);
    let chemin = s.origine().adresse_page(&id, &v, lecteur);
    Ok(Json(json!({ "adresse": format!("{base}{chemin}") })))
}

pub(super) fn routes() -> Router<AppState> {
    let route = |chemin: &str| format!("/api/projects/{{id}}/code/{chemin}");
    Router::new()
        .route(&route("infos"), get(infos))
        .route(&route("octets"), get(octets).put(remplacer))
        .route(&route("page-html"), get(page_html))
        .route(&route("classeur"), get(classeur))
        .route(&route("recents"), get(recents))
}
