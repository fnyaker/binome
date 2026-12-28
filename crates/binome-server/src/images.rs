//! Images jointes et captures (voir `docs/captures.md`).
//!
//! Deux chemins : le compositeur envoie une image déjà retouchée, rangée dans
//! le projet et citée par le message ; `binome capture` envoie une image prise
//! hors du navigateur, gardée **en mémoire** jusqu'à ce que l'humain la joigne
//! ou l'écarte. Rien ne part à un agent d'ici.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::Json;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use binome_core::images::{Sorte, nom_propre, reconnaitre};
use binome_core::protocol::{ImageRef, ServerMsg};
use binome_langue::tr;
use binome_store::Effective;
use binome_store::heritage::IMAGE_MAX_MB;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::cartes::api::Refus;
use crate::room::{ENGINE_CONN, Room};

const MO: usize = 1024 * 1024;
/// Rien de plus gros n'est lu, quel que soit le réglage.
pub(crate) const MAX_CORPS: usize = IMAGE_MAX_MB.max as usize * MO;

/// Le rang du dernier signe de l'humain, tous projets confondus.
static DERNIER_SIGNE: AtomicU64 = AtomicU64::new(1);

/// Les captures d'un projet ouvert qui attendent dans le compositeur.
#[derive(Default)]
pub(crate) struct Captures {
    liste: Mutex<Vec<(ImageRef, Bytes)>>,
    /// Le rang du dernier signe de l'humain dans ce projet (sa présence).
    signe: AtomicU64,
}

impl Captures {
    /// L'humain vient de bouger dans ce projet : `binome capture` y ira.
    pub(crate) fn signe(&self) {
        let rang = DERNIER_SIGNE.fetch_add(1, Ordering::Relaxed);
        self.signe.store(rang, Ordering::Relaxed);
    }

    fn refs(&self) -> Vec<ImageRef> {
        let liste = self.liste.lock().unwrap();
        liste.iter().map(|(i, _)| i.clone()).collect()
    }

    /// Ajoute une capture, s'il n'y en a pas déjà `max`.
    fn ajouter(&self, image: ImageRef, octets: Bytes, max: usize) -> bool {
        let mut liste = self.liste.lock().unwrap();
        let place = liste.len() < max;
        if place {
            liste.push((image, octets));
        }
        place
    }

    fn lire(&self, id: &str) -> Option<(ImageRef, Bytes)> {
        let liste = self.liste.lock().unwrap();
        liste.iter().find(|(i, _)| i.id == id).cloned()
    }

    fn retirer(&self, id: &str) -> bool {
        let mut liste = self.liste.lock().unwrap();
        let avant = liste.len();
        liste.retain(|(i, _)| i.id != id);
        liste.len() < avant
    }
}

impl Room {
    /// La liste des captures en attente, à envoyer à une page qui s'ouvre ;
    /// rien s'il n'y en a pas.
    pub(crate) fn captures_msg(&self) -> Option<ServerMsg> {
        let captures = self.captures.refs();
        (!captures.is_empty()).then_some(ServerMsg::Captures { captures })
    }

    fn annoncer_captures(&self) {
        let captures = self.captures.refs();
        self.broadcast_json(ENGINE_CONN, &ServerMsg::Captures { captures });
    }

    /// Les réglages du projet ; l'erreur dit qu'il a disparu.
    fn reglages(&self) -> Result<Effective, Refus> {
        self.chat()
            .effective_project()
            .ok_or_else(|| introuvable(tr!("Projet")))
    }
}

fn introuvable(quoi: &str) -> Refus {
    Refus(StatusCode::NOT_FOUND, tr!("{quoi} introuvable."))
}

/// Une image reçue : son corps tient dans la limite et son contenu est celui
/// d'une image.
fn verifier(corps: Result<Bytes, BytesRejection>, max_mo: u32) -> Result<(Sorte, Bytes), Refus> {
    let octets = corps.ok().filter(|c| c.len() <= max_mo as usize * MO);
    let octets = octets.ok_or_else(|| {
        Refus(
            StatusCode::PAYLOAD_TOO_LARGE,
            tr!("Image trop lourde : {max_mo} Mo au plus (réglage « Taille d'une image »)."),
        )
    })?;
    let sorte = reconnaitre(&octets).map_err(|e| Refus(StatusCode::UNSUPPORTED_MEDIA_TYPE, e))?;
    Ok((sorte, octets))
}

/// Des octets d'image, servis tels quels : le navigateur ne devine rien.
fn servir(octets: impl Into<axum::body::Body>, mime: &str) -> Response {
    (
        [
            (header::CONTENT_TYPE, mime.to_string()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
            (
                header::CACHE_CONTROL,
                "private, max-age=31536000, immutable".into(),
            ),
        ],
        octets.into(),
    )
        .into_response()
}

/// Ce que le compositeur doit savoir : les limites et le raccourci.
pub(crate) async fn reglages(
    State(s): State<AppState>,
    Path(projet): Path<String>,
) -> Result<Json<Value>, Refus> {
    let r = s.room(&projet)?.reglages()?;
    let raccourci = s.store().settings().unwrap_or_default().capture_shortcut;
    Ok(Json(json!({
        "maxMb": r.image_max_mb,
        "maxCount": r.image_max_count,
        "clipSeconds": r.clip_seconds,
        "clipFrames": r.clip_frames,
        "shortcut": raccourci,
    })))
}

#[derive(Deserialize)]
pub(crate) struct Envoi {
    #[serde(default)]
    nom: String,
    /// Pour une capture : le projet, par son nom ou son id.
    #[serde(default)]
    projet: String,
}

/// Range une image dans le projet et rend sa référence, à citer dans `say`.
pub(crate) async fn ajouter(
    State(s): State<AppState>,
    Path(projet): Path<String>,
    Query(q): Query<Envoi>,
    corps: Result<Bytes, BytesRejection>,
) -> Result<(StatusCode, Json<ImageRef>), Refus> {
    let max = s.room(&projet)?.reglages()?.image_max_mb;
    let (sorte, octets) = verifier(corps, max)?;
    let image = s
        .store()
        .ajouter_image(&projet, &q.nom, sorte, &octets)
        .map_err(|e| match e {
            binome_store::StoreError::ReadOnly(_) => Refus(StatusCode::CONFLICT, e.to_string()),
            e => crate::ApiError::from(e).into(),
        })?;
    Ok((StatusCode::CREATED, Json(image)))
}

pub(crate) async fn lire(
    State(s): State<AppState>,
    Path((projet, image)): Path<(String, String)>,
) -> Result<Response, Refus> {
    let (octets, mime) = s
        .store()
        .lire_image(&projet, &image)
        .map_err(|_| introuvable("Image"))?;
    Ok(servir(octets, mime))
}

/// `binome capture` : l'image attend dans le compositeur du projet ouvert,
/// celui où l'humain a bougé en dernier, ou celui qu'il a nommé.
pub(crate) async fn capturer(
    State(s): State<AppState>,
    Query(q): Query<Envoi>,
    corps: Result<Bytes, BytesRejection>,
) -> Result<(StatusCode, Json<Value>), Refus> {
    let conflit = |texte: String| Refus(StatusCode::CONFLICT, texte);
    let voulu = q.projet.trim().to_lowercase();
    let ouverts = s.projets_ouverts();
    let (room, nom) = ouverts
        .into_iter()
        .filter(|(r, nom)| voulu.is_empty() || r.id == voulu || nom.to_lowercase() == voulu)
        .max_by_key(|(r, _)| r.captures.signe.load(Ordering::Relaxed))
        .ok_or_else(|| {
            conflit(if voulu.is_empty() {
                tr!("Aucun projet ouvert dans Binome : ouvres-en un, puis recommence.").into()
            } else {
                tr!(
                    "Le projet « {} » n'est pas ouvert dans Binome.",
                    q.projet.trim()
                )
            })
        })?;
    let reglages = room.reglages()?;
    let (sorte, octets) = verifier(corps, reglages.image_max_mb)?;
    let image = ImageRef {
        id: format!("{}.{}", binome_core::new_id(), sorte.extension()),
        name: nom_propre(&q.nom),
        mime: sorte.mime().into(),
        size: octets.len() as u64,
    };
    let max = reglages.image_max_count as usize;
    if !room.captures.ajouter(image, octets, max) {
        return Err(conflit(tr!(
            "{max} captures attendent déjà dans « {nom} » : envoie-les ou retire-les d'abord."
        )));
    }
    room.annoncer_captures();
    Ok((StatusCode::CREATED, Json(json!({ "projet": nom }))))
}

pub(crate) async fn lire_capture(
    State(s): State<AppState>,
    Path((projet, capture)): Path<(String, String)>,
) -> Result<Response, Refus> {
    let (image, octets) = s
        .room(&projet)?
        .captures
        .lire(&capture)
        .ok_or_else(|| introuvable("Capture"))?;
    Ok(servir(octets, &image.mime))
}

/// La capture est jointe ou écartée : elle quitte toutes les pages.
pub(crate) async fn retirer_capture(
    State(s): State<AppState>,
    Path((projet, capture)): Path<(String, String)>,
) -> Result<StatusCode, Refus> {
    let room = s.room(&projet)?;
    if !room.captures.retirer(&capture) {
        return Err(introuvable("Capture"));
    }
    room.annoncer_captures();
    Ok(StatusCode::NO_CONTENT)
}

impl AppState {
    /// Les projets qu'une page montre en ce moment, avec leur nom.
    fn projets_ouverts(&self) -> Vec<(std::sync::Arc<Room>, String)> {
        let rooms: Vec<_> = self.inner.rooms.lock().unwrap().values().cloned().collect();
        rooms
            .into_iter()
            .filter(|r| !r.peers().is_empty())
            .filter_map(|r| {
                let nom = r.chat().project()?.name;
                Some((r, nom))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn nothing_over_twenty_megabytes_is_read() {
        assert_eq!(super::MAX_CORPS, 20_971_520);
    }
}
