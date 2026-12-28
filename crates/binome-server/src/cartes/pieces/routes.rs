//! Les documents pour la page d'une carte : elle dépose par l'interface, et
//! lit par une adresse de l'origine des cartes, sans que les octets passent par
//! `postMessage`. Rien de ce qui est servi ne s'exécute.

use axum::Json;
use axum::body::Body;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use binome_core::fichiers::nettoyer_nom;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Reference, sorte_de};
use crate::AppState;
use crate::acces::{Associe, Provenance, jusqu_a};
use crate::cartes::api::{Refus, salle_et_carte};
use crate::cartes::fichiers::encoder;
use crate::cartes::origine::sujet_de;
use crate::code::contenu::{Contenu, Corps};
use crate::code::service::{self, POLITIQUE, Service};

/// Un document, tel qu'une carte le nomme.
#[derive(Deserialize)]
pub(crate) struct Demande {
    #[serde(default)]
    document: String,
    #[serde(default)]
    nom: String,
    #[serde(default, rename = "type")]
    sorte: String,
}

/// `POST …/documents/deposer?nom=&type=` : `binome.documents.deposer`, le corps
/// est le document.
pub(crate) async fn deposer(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Query(q): Query<Demande>,
    entetes: HeaderMap,
    corps: Body,
) -> Result<Json<Reference>, Refus> {
    let (room, _) = salle_et_carte(&s, &projet, &carte)?;
    let annoncee = entetes
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok()?.parse().ok());
    let mut flux = corps.into_data_stream();
    let r = room.deposer_piece((&q.nom, &q.sorte), annoncee, &mut flux);
    r.await.map(Json)
}

/// `GET …/documents/url?document=&nom=&type=` : `binome.documents.url`, une
/// adresse pour cette carte et ce lecteur.
pub(crate) async fn url(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    appareil: Option<Extension<Associe>>,
    Query(q): Query<Demande>,
) -> Result<Json<Value>, Refus> {
    let (room, _) = salle_et_carte(&s, &projet, &carte)?;
    room.rangement().ouvrir(&q.document)?;
    let lecteur = appareil.map(|Extension(a)| a);
    let jeton = s.origine().jeton_fichiers(&projet, &carte, lecteur);
    let nom = nettoyer_nom(&q.nom);
    let sorte = encoder(&sorte_de(&q.sorte, &nom));
    let url = format!("/d/{jeton}/{}/{}?type={sorte}", q.document, encoder(&nom));
    Ok(Json(json!({ "url": url })))
}

/// Le type sous lequel un document est servi : celui qu'il dit s'il ne fait que
/// se montrer, du texte brut pour tout texte (une page HTML comprise), sinon
/// des octets.
fn type_servi(sorte: &str) -> &str {
    match sorte.split_once('/') {
        Some(("image" | "audio" | "video" | "font", _)) => sorte,
        Some(("text", _)) => "text/plain",
        _ if ["application/pdf", "application/json"].contains(&sorte) => sorte,
        _ => "application/octet-stream",
    }
}

/// `GET /d/{jeton}/{document}/{nom}?type=` sur l'origine des cartes, avec les
/// plages d'octets. Tout refus répond 404.
pub(in crate::cartes) async fn servir(
    State(s): State<AppState>,
    Path((jeton, document, nom)): Path<(String, String, String)>,
    Extension(provenance): Extension<Provenance>,
    Query(q): Query<Demande>,
    entetes: HeaderMap,
) -> Response {
    let non = || StatusCode::NOT_FOUND.into_response();
    let jetons = &s.origine().jetons;
    let Some(((projet, carte), coupure)) = sujet_de(jetons, &jeton, provenance, s.acces()) else {
        return non();
    };
    // La carte doit exister encore.
    let Ok((room, _)) = salle_et_carte(&s, &projet, &carte) else {
        return non();
    };
    let Ok((f, taille)) = room.rangement().ouvrir(&document) else {
        return non();
    };
    let nom = nettoyer_nom(&nom);
    let sorte = sorte_de(&q.sorte, &nom);
    let contenu = Contenu {
        chemin: nom,
        empreinte: document,
        taille,
        modifie: String::new(),
        ecriture: false,
        corps: Corps::Fichier(f),
    };
    let service = Service {
        politique: POLITIQUE,
        telecharger: false,
        sorte: Some(type_servi(&sorte)),
    };
    let mut r = service::servir(contenu, &entetes, &service);
    // La page d'une carte a l'origine `null`.
    let toute = HeaderValue::from_static("*");
    r.headers_mut()
        .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, toute);
    jusqu_a(coupure, r)
}

#[cfg(test)]
mod tests {
    use super::type_servi;

    #[test]
    fn nothing_is_served_as_something_that_runs() {
        for t in [
            "image/png",
            "image/svg+xml",
            "audio/ogg",
            "video/mp4",
            "font/woff2",
            "application/pdf",
            "application/json",
        ] {
            assert_eq!(type_servi(t), t);
        }
        for t in ["text/html", "text/csv", "text/javascript", "text/xml"] {
            assert_eq!(type_servi(t), "text/plain", "{t}");
        }
        for t in [
            "application/xhtml+xml",
            "application/javascript",
            "application/xml",
            "application/wasm",
            "multipart/x-mixed-replace",
            "rien",
        ] {
            assert_eq!(type_servi(t), "application/octet-stream", "{t}");
        }
    }
}
