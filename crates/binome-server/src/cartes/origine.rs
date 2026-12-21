//! L'origine des cartes : un second port (celui de l'interface + 1 par
//! défaut) qui ne sert que les pages des cartes et leurs fichiers statiques.
//! Une page s'ouvre dans une iframe `sandbox="allow-scripts"` (sans
//! `allow-same-origin`) avec une CSP stricte. Voir `docs/cartes.md` (§ 3).

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU16, Ordering};

use axum::Router;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use binome_core::cartes::{self, CardNetwork, Page};
use serde::Deserialize;
use tokio::net::TcpListener;

use crate::AppState;
use crate::security::is_local_authority;

/// Une carte : (projet, carte).
type Cle = (String, String);
/// billet → carte, et carte → billet.
type Billets = (HashMap<String, Cle>, HashMap<Cle, String>);

/// Le port de l'origine des cartes et les billets des pages.
#[derive(Default)]
pub(crate) struct Origine {
    /// 0 tant que l'origine n'est pas démarrée.
    port: AtomicU16,
    /// billet → (projet, carte), et l'inverse.
    billets: Mutex<Billets>,
}

impl Origine {
    pub(crate) fn port(&self) -> Option<u16> {
        Some(self.port.load(Ordering::SeqCst)).filter(|p| *p != 0)
    }

    /// Le billet d'une carte : aléatoire, le même tant que le moteur tourne.
    pub(crate) fn billet(&self, projet: &str, carte: &str) -> String {
        let mut b = self.billets.lock().unwrap();
        let cle = (projet.to_string(), carte.to_string());
        if let Some(billet) = b.1.get(&cle) {
            return billet.clone();
        }
        let billet = uuid::Uuid::new_v4().simple().to_string();
        b.0.insert(billet.clone(), cle.clone());
        b.1.insert(cle, billet.clone());
        billet
    }

    fn carte(&self, billet: &str) -> Option<(String, String)> {
        self.billets.lock().unwrap().0.get(billet).cloned()
    }
}

/// Sert l'origine des cartes sur `listener`, jusqu'à la fin du processus.
pub async fn serve_cards(listener: TcpListener, state: AppState) -> anyhow::Result<()> {
    state
        .origine()
        .port
        .store(listener.local_addr()?.port(), Ordering::SeqCst);
    axum::serve(listener, router(state)).await?;
    Ok(())
}

fn router(state: AppState) -> Router {
    Router::new()
        .route("/c/{billet}", get(page))
        .route("/binome.css", get(statique))
        .route("/pont.js", get(statique))
        .route("/assets/{fichier}", get(police))
        .route("/bibliotheques/{fichier}", get(bibliotheque))
        .fallback(|| async { StatusCode::NOT_FOUND })
        .layer(middleware::from_fn(nom_local))
        .with_state(state)
}

/// Seuls les noms locaux de la machine sont servis (contre le DNS rebinding).
async fn nom_local(req: Request, next: Next) -> Response {
    let local = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .is_some_and(is_local_authority);
    if !local {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(req).await
}

#[derive(Deserialize)]
struct PageQuery {
    theme: Option<String>,
}

async fn page(
    State(s): State<AppState>,
    Path(billet): Path<String>,
    Query(q): Query<PageQuery>,
    headers: HeaderMap,
) -> Response {
    let Some((projet, id)) = s.origine().carte(&billet) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(room) = s.room(&projet) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(carte) = room.read(|doc| cartes::lire(doc, &id)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let defaut = room
        .chat()
        .effective_project()
        .map_or(CardNetwork::Ask, |e| e.card_network);
    let reseau = room.reseau(&carte, defaut);
    let hote = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("localhost");
    let csp = cartes::csp(&format!("http://{hote}"), reseau.ouvert());
    let theme = q
        .theme
        .as_deref()
        .filter(|t| ["encre", "papier"].contains(t));
    let bibliotheques: Vec<&str> = carte
        .manifeste
        .bibliotheques
        .iter()
        .filter_map(|b| cartes::fichier_bibliotheque(b))
        .collect();
    let etat = serde_json::Value::Object(carte.etat.clone());
    let corps = cartes::page(&Page {
        id: &id,
        titre: carte.element.text.trim(),
        html: &carte.code.html,
        css: &carte.code.css,
        js: &carte.code.js,
        etat: &etat,
        theme,
        bibliotheques: &bibliotheques,
    });
    let mut r = corps.into_response();
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    if let Ok(v) = HeaderValue::from_str(&csp) {
        h.insert(header::CONTENT_SECURITY_POLICY, v);
    }
    r
}

/// Un fichier de l'interface construite, lisible par toute origine (une
/// page de carte a l'origine `null`).
fn fichier(chemin: &str) -> Response {
    let Some((donnees, mime)) = crate::assets::fichier(chemin) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    (
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "no-cache".to_string()),
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*".to_string()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
        ],
        donnees,
    )
        .into_response()
}

async fn statique(req: Request) -> Response {
    fichier(req.uri().path().trim_start_matches('/'))
}

/// Les polices du thème (`/assets/*.woff2`) ; rien d'autre de `assets/`.
async fn police(Path(nom): Path<String>) -> Response {
    if !nom.ends_with(".woff2") || nom.contains('/') {
        return StatusCode::NOT_FOUND.into_response();
    }
    fichier(&format!("assets/{nom}"))
}

/// Les bibliothèques connues seulement : le chemin servi vient de la liste,
/// jamais de la requête.
async fn bibliotheque(Path(nom): Path<String>) -> Response {
    match cartes::BIBLIOTHEQUES.iter().find(|(_, f)| *f == nom) {
        Some((_, f)) => fichier(&format!("bibliotheques/{f}")),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}
