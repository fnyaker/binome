//! Interface web embarquée dans le binaire (dossier `web/dist`).
//!
//! En mode debug, `rust-embed` lit les fichiers sur le disque à chaque requête :
//! un `npm run build` suffit, sans recompiler le moteur.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{Html, IntoResponse, Response};
use rust_embed::RustEmbed;

use crate::AppState;

#[derive(RustEmbed)]
#[folder = "../../web/dist"]
#[allow_missing = true]
struct Web;

const MISSING_UI: &str = "<!doctype html><meta charset=utf-8><title>Binome</title>\
<body style='font-family:system-ui;max-width:40rem;margin:4rem auto'>\
<h1>Interface non construite</h1>\
<p>Le moteur tourne, mais l'interface web n'a pas été compilée. Lancez :</p>\
<pre>cd web &amp;&amp; npm install &amp;&amp; npm run build</pre>\
<p>puis rechargez cette page.</p>";

pub async fn serve(State(s): State<AppState>, uri: Uri, entetes: HeaderMap) -> Response {
    let distants = s.acces().actif().map(|a| a.cadres());
    let politique = s
        .origine()
        .politique_interface(distants.as_deref().unwrap_or_default());
    (
        [
            (header::CONTENT_SECURITY_POLICY, politique.as_str()),
            (header::X_FRAME_OPTIONS, "DENY"),
        ],
        contenu(&uri, || crate::langue::de_la_page(&s, &entetes)),
    )
        .into_response()
}

/// `langue` : le code de la langue, demandé seulement pour la page elle-même.
fn contenu(uri: &Uri, langue: impl FnOnce() -> &'static str) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") || path.starts_with("ws/") {
        return StatusCode::NOT_FOUND.into_response();
    }
    if let Some(file) = Web::get(path).filter(|_| !path.is_empty()) {
        let mime = mime_guess::from_path(path).first_or_octet_stream();
        let cache = if path.starts_with("assets/") {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        };
        return (
            [
                (header::CONTENT_TYPE, mime.as_ref().to_string()),
                (header::CACHE_CONTROL, cache.into()),
            ],
            file.data,
        )
            .into_response();
    }
    // Application monopage : toute autre route renvoie index.html.
    match Web::get("index.html") {
        Some(index) => {
            let page = crate::langue::dans_la_page(&index.data, langue());
            ([(header::CACHE_CONTROL, "no-cache")], Html(page)).into_response()
        }
        None => Html(MISSING_UI).into_response(),
    }
}

/// Un fichier de l'interface construite et son type MIME.
pub(crate) fn fichier(path: &str) -> Option<(Vec<u8>, String)> {
    let file = Web::get(path)?;
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    Some((file.data.into_owned(), mime.as_ref().to_string()))
}
