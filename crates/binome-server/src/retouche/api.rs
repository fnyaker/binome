//! Les routes de la carte Image et de ses modèles (docs/images.md § 5), jeton
//! exigé.

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use binome_images::{lire_pile, lire_zone};
use binome_langue::tr;
use binome_store::coffre::validate_value;
use binome_store::modeles_image::ModeleImage;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::fichiers::{self, Cible, invalide, refus};
use super::script::Langage;
use super::service::{Forme, Service};
use super::{Creation, Modification, QUALITE, Qui, Scripte, Travail};
use crate::code::Echec;
use crate::code::api::Rendu;
use crate::room::Room;
use crate::{ApiError, AppState, acteur};

/// Le côté d'un aperçu, sans autre demande et au plus.
const COTE: u32 = 1600;
const COTE_MAX: u32 = 4096;

fn projet(s: &AppState, id: &str) -> Result<Arc<Room>, ApiError> {
    s.room(id)
}

/// Fait un calcul sur une image sans bloquer personne.
async fn sur<T: Send + 'static>(
    room: &Arc<Room>,
    f: impl FnOnce(&Room) -> Result<T, Echec> + Send + 'static,
) -> Rendu<T> {
    let room = Arc::clone(room);
    let fait = tokio::task::spawn_blocking(move || f(&room)).await;
    Ok(fait.unwrap_or_else(|e| {
        Err(refus(
            StatusCode::INTERNAL_SERVER_ERROR,
            tr!("Le moteur a rencontré une erreur : {e}."),
        ))
    })?)
}

#[derive(Deserialize)]
struct Apercu {
    chemin: String,
    #[serde(default)]
    operations: Value,
    cote: Option<u32>,
}

async fn apercu(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(d): Json<Apercu>,
) -> Rendu<Response> {
    let room = projet(&s, &id)?;
    let qui = Qui::humain(acteur::humain());
    let (octets, (l, h)) = sur(&room, move |room| {
        let pile = lire_pile(&d.operations).map_err(invalide)?;
        let lue = room
            .retouches
            .image(fichiers::lire(room, &qui, &d.chemin)?)?;
        let faite = binome_images::appliquer(lue.image.clone(), &pile).map_err(invalide)?;
        let cote = d.cote.unwrap_or(COTE).clamp(1, COTE_MAX);
        let petite = binome_images::reduire(&faite, cote);
        let format = binome_images::Format::Png;
        let octets = binome_images::ecrire(&petite, lue.profil.as_deref(), format);
        Ok((octets.map_err(invalide)?, faite.dimensions()))
    })
    .await?;
    let faible = Arc::downgrade(&room);
    tokio::spawn(async move {
        tokio::time::sleep(super::GARDE).await;
        if let Some(room) = faible.upgrade() {
            room.retouches.oublier_vieille(super::GARDE);
        }
    });
    let mut r = ([(header::CONTENT_TYPE, "image/png")], octets).into_response();
    let h_ = r.headers_mut();
    h_.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h_.insert("x-image-largeur", l.into());
    h_.insert("x-image-hauteur", h.into());
    Ok(r)
}

#[derive(Deserialize)]
struct Enregistrer {
    chemin: String,
    #[serde(default)]
    operations: Value,
    #[serde(default)]
    vers: String,
    base: Option<String>,
    qualite: Option<u8>,
    #[serde(default)]
    nom: String,
}

#[derive(Serialize)]
struct Enregistree {
    chemin: String,
    empreinte: String,
    largeur: u32,
    hauteur: u32,
}

async fn enregistrer(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(d): Json<Enregistrer>,
) -> Rendu<Json<Enregistree>> {
    let room = projet(&s, &id)?;
    let qui = Qui::humain(acteur::nomme(&d.nom));
    let e = sur(&room, move |room| {
        let pile = lire_pile(&d.operations).map_err(invalide)?;
        let qualite = d.qualite.unwrap_or(QUALITE);
        super::enregistrer(room, &qui, &d.chemin, &pile, qualite, |source| {
            match (d.vers.trim(), d.base.filter(|b| !b.is_empty())) {
                ("", _) => Cible::Libre(fichiers::voisin(&source.chemin)),
                (v, Some(base)) => Cible::Remplacer(v.into(), base),
                (v, None) => Cible::Neuf(v.into()),
            }
        })
    })
    .await?;
    Ok(Json(Enregistree {
        chemin: e.chemin,
        empreinte: e.empreinte,
        largeur: e.taille.0,
        hauteur: e.taille.1,
    }))
}

#[derive(Deserialize)]
struct Creer {
    #[serde(default)]
    modele: String,
    description: String,
    format: Forme,
    #[serde(default)]
    transparent: bool,
    #[serde(default)]
    vers: String,
    carte: Option<String>,
}

async fn creer(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(d): Json<Creer>,
) -> Rendu<Json<Travail>> {
    let room = projet(&s, &id)?;
    let (_, service) = super::choisir(&s, Some(&d.modele)).await?;
    let c = Creation {
        description: d.description,
        forme: d.format,
        transparent: d.transparent,
        vers: d.vers,
        carte: d.carte,
    };
    let qui = Qui::humain(acteur::humain());
    Ok(Json(super::creer(&room, qui, service, c)?))
}

#[derive(Deserialize)]
struct Modifier {
    #[serde(default)]
    modele: String,
    chemin: String,
    description: String,
    #[serde(default)]
    zone: Value,
    #[serde(default)]
    vers: String,
    carte: Option<String>,
}

/// Une zone facultative.
pub(super) fn zone(v: &Value) -> Result<Option<binome_images::Zone>, Echec> {
    if v.is_null() {
        return Ok(None);
    }
    lire_zone(v).map(Some).map_err(invalide)
}

async fn modifier(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(d): Json<Modifier>,
) -> Rendu<Json<Travail>> {
    let room = projet(&s, &id)?;
    let (_, service) = super::choisir(&s, Some(&d.modele)).await?;
    let m = Modification {
        chemin: d.chemin,
        description: d.description,
        zone: zone(&d.zone)?,
        vers: d.vers,
        carte: d.carte,
    };
    let qui = Qui::humain(acteur::humain());
    Ok(Json(super::modifier(&room, qui, service, m).await?))
}

#[derive(Deserialize)]
struct Script {
    chemin: String,
    langage: Langage,
    script: String,
    #[serde(default)]
    vers: String,
    carte: Option<String>,
}

async fn script(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(d): Json<Script>,
) -> Rendu<Json<Travail>> {
    let room = projet(&s, &id)?;
    let d = Scripte {
        chemin: d.chemin,
        langage: d.langage,
        script: d.script,
        vers: d.vers,
        carte: d.carte,
    };
    Ok(Json(
        super::scripter(&room, Qui::humain(acteur::humain()), d).await?,
    ))
}

async fn travaux(State(s): State<AppState>, Path(id): Path<String>) -> Rendu<Json<Value>> {
    let room = projet(&s, &id)?;
    Ok(Json(json!({ "travaux": room.retouches.liste() })))
}

async fn arreter(
    State(s): State<AppState>,
    Path((id, travail)): Path<(String, String)>,
) -> Rendu<StatusCode> {
    let room = projet(&s, &id)?;
    sur(&room, move |room| {
        room.retouches.arreter(room, &travail, tr!("Arrêté."));
        Ok(())
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Un modèle, tel qu'il se choisit : jamais sa clé.
#[derive(Serialize)]
struct Pret {
    id: String,
    nom: String,
    modele: String,
    local: bool,
    cle: bool,
}

async fn modeles(State(s): State<AppState>) -> Rendu<Json<Value>> {
    let mut prets = Vec::new();
    for m in s.store().settings().map_err(ApiError::from)?.image_models {
        // Sans trousseau, un modèle sans clé marche encore : on le montre.
        let cle = s.coffre().valeur(m.cle()).await;
        prets.push(Pret {
            local: m.est_local(),
            cle: cle.is_ok_and(|c| c.is_some()),
            id: m.id,
            nom: m.nom,
            modele: m.modele,
        });
    }
    Ok(Json(json!({ "modeles": prets })))
}

fn modele_regle(s: &AppState, id: &str) -> Rendu<ModeleImage> {
    let modeles = s.store().settings().map_err(ApiError::from)?.image_models;
    let m = modeles.into_iter().find(|m| m.id == id);
    Ok(m.ok_or_else(|| {
        refus(
            StatusCode::NOT_FOUND,
            tr!("Pas de modèle d'images « {id} »."),
        )
    })?)
}

fn trousseau(e: String) -> Echec {
    refus(StatusCode::SERVICE_UNAVAILABLE, e)
}

#[derive(Deserialize)]
struct Cle {
    valeur: String,
}

async fn garder_cle(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(d): Json<Cle>,
) -> Rendu<StatusCode> {
    let m = modele_regle(&s, &id)?;
    let valeur = d.valeur.trim().to_string();
    validate_value(&valeur).map_err(|e| invalide(tr!("Clé refusée : {e}.")))?;
    // Elle voyage dans un en-tête HTTP.
    if !valeur.chars().all(|c| c.is_ascii_graphic()) {
        return Err(invalide(tr!("Cette clé a des caractères qu'une clé n'a pas.")).into());
    }
    let range = s.coffre().ranger(m.cle(), Some(valeur)).await;
    range.map_err(trousseau)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn retirer_cle(State(s): State<AppState>, Path(id): Path<String>) -> Rendu<StatusCode> {
    let m = modele_regle(&s, &id)?;
    s.coffre().ranger(m.cle(), None).await.map_err(trousseau)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Essai {
    modele: ModeleImage,
    cle: Option<String>,
}

/// Demande au serveur ses modèles : rien ne se crée ni ne se paie.
async fn essayer(State(s): State<AppState>, Json(d): Json<Essai>) -> Rendu<Json<Value>> {
    let m = d.modele.valide().map_err(invalide)?;
    let cle = match d.cle.filter(|c| !c.trim().is_empty()) {
        Some(c) => Some(c.trim().to_string()),
        None => s.coffre().valeur(m.cle()).await.map_err(trousseau)?,
    };
    let modeles = Service::nouveau(m, cle).modeles().await;
    let modeles = modeles.map_err(|e| refus(StatusCode::BAD_GATEWAY, e))?;
    Ok(Json(json!({ "modeles": modeles })))
}

pub(crate) fn routes() -> Router<AppState> {
    const ICI: &str = "/api/projects/{id}/images";
    Router::new()
        .route(&format!("{ICI}/apercu"), post(apercu))
        .route(&format!("{ICI}/enregistrer"), post(enregistrer))
        .route(&format!("{ICI}/creer"), post(creer))
        .route(&format!("{ICI}/modifier"), post(modifier))
        .route(&format!("{ICI}/script"), post(script))
        .route(&format!("{ICI}/travaux"), get(travaux))
        .route(&format!("{ICI}/travaux/{{travail}}"), delete(arreter))
        .route("/api/images/modeles", get(modeles))
        .route(
            "/api/images/modeles/{modele}/cle",
            put(garder_cle).delete(retirer_cle),
        )
        .route("/api/images/essai", post(essayer))
        .layer(DefaultBodyLimit::max(1024 * 1024))
}
