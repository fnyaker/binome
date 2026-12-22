//! L'origine des cartes : un second port (celui de l'interface + 1 par
//! défaut) qui ne sert que les pages des cartes et leurs fichiers statiques.
//! Une page s'ouvre dans une iframe `sandbox="allow-scripts allow-forms"` (sans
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
use crate::acces::de_l_exterieur;
use crate::recettes::apercu::{self, Vue};
use crate::security::is_local_authority;

/// Une carte : (projet, carte).
type Cle = (String, String);
/// billet → carte, et carte → billet.
type Billets = (HashMap<String, Cle>, HashMap<Cle, String>);

/// Le port de l'origine des cartes, les billets des pages et les jetons
/// des fichiers.
#[derive(Default)]
pub(crate) struct Origine {
    /// 0 tant que l'origine n'est pas démarrée.
    port: AtomicU16,
    /// billet → (projet, carte), et l'inverse.
    billets: Mutex<Billets>,
    /// jeton des fichiers → (projet, carte), et l'inverse.
    jetons: Mutex<Billets>,
    /// billet d'un aperçu → (projet, recette), et l'inverse.
    apercus: Mutex<Billets>,
}

/// Le billet d'une carte dans `b` : aléatoire, le même tant que le moteur tourne.
fn billet_de(b: &Mutex<Billets>, projet: &str, carte: &str) -> String {
    let mut b = b.lock().unwrap();
    let cle = (projet.to_string(), carte.to_string());
    if let Some(billet) = b.1.get(&cle) {
        return billet.clone();
    }
    let billet = uuid::Uuid::new_v4().simple().to_string();
    b.0.insert(billet.clone(), cle.clone());
    b.1.insert(cle, billet.clone());
    billet
}

impl Origine {
    pub(crate) fn port(&self) -> Option<u16> {
        Some(self.port.load(Ordering::SeqCst)).filter(|p| *p != 0)
    }

    /// La politique de la page de Binome : ses cadres ne vont que sur
    /// l'origine des cartes, sinon une carte sortirait des données en
    /// changeant sa propre adresse. `distants` : celles de l'accès distant.
    /// Et personne ne met Binome dans un cadre, pour y détourner les clics.
    pub(crate) fn politique_interface(&self, distants: &str) -> String {
        let cadres = self.port().map_or("'none'".to_string(), |p| {
            format!("http://localhost:{p} http://127.0.0.1:{p} http://*.localhost:{p}")
        });
        format!("frame-src {cadres}{distants}; object-src 'none'; frame-ancestors 'none'")
    }

    /// Le billet de la page d'une carte.
    pub(crate) fn billet(&self, projet: &str, carte: &str) -> String {
        billet_de(&self.billets, projet, carte)
    }

    /// Le jeton des gros fichiers d'une carte : un autre que celui de sa
    /// page, valable pour elle seule (voir `docs/cartes.md` § 14).
    pub(crate) fn jeton_fichiers(&self, projet: &str, carte: &str) -> String {
        billet_de(&self.jetons, projet, carte)
    }

    /// Le billet de l'aperçu d'une recette, qui nomme son origine.
    pub(crate) fn billet_apercu(&self, projet: &str, recette: &str) -> String {
        billet_de(&self.apercus, projet, recette)
    }

    /// La recette d'un billet d'aperçu.
    pub(crate) fn recette(&self, billet: &str) -> Option<(String, String)> {
        self.apercus.lock().unwrap().0.get(billet).cloned()
    }

    fn carte(&self, billet: &str) -> Option<(String, String)> {
        self.billets.lock().unwrap().0.get(billet).cloned()
    }

    fn carte_du_jeton(&self, jeton: &str) -> Option<(String, String)> {
        self.jetons.lock().unwrap().0.get(jeton).cloned()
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

pub(crate) fn router(state: AppState) -> Router {
    Router::new()
        .route("/c/{billet}", get(page))
        .route("/binome.css", get(statique))
        .route("/pont.js", get(statique))
        .route("/assets/{fichier}", get(police))
        .route("/bibliotheques/{fichier}", get(bibliotheque))
        .route("/f/{jeton}/{*chemin}", get(fichier_de_carte))
        .fallback(|| async { StatusCode::NOT_FOUND })
        .layer(middleware::from_fn_with_state(state.clone(), nom_local))
        .with_state(state)
}

/// Le nom à elle d'une carte qui s'est figée `gels` fois : un nouveau à chaque
/// fois, le processus figé garde l'ancien.
pub(crate) fn nom_de_carte(billet: &str, gels: u32) -> String {
    format!("carte-{billet}-{gels}.localhost")
}

/// Cet `Host` est-il le nom d'une carte ? Il mène à cette machine.
fn est_nom_de_carte(hote: &str) -> bool {
    hote.split(':')
        .next()
        .and_then(|n| n.strip_prefix("carte-")?.strip_suffix(".localhost"))
        .is_some_and(|n| n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
}

/// Seuls les noms locaux de la machine sont servis (contre le DNS rebinding) ;
/// celui d'un aperçu mène à son application, et à rien d'autre.
async fn nom_local(State(s): State<AppState>, req: Request, next: Next) -> Response {
    let hote = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default();
    if let Some(billet) = apercu::billet_de(hote).map(String::from) {
        if de_l_exterieur(&req) {
            return StatusCode::FORBIDDEN.into_response();
        }
        let vue = Vue::locale(hote);
        return apercu::servir(&s, &billet, vue, req).await;
    }
    let exterieur = de_l_exterieur(&req);
    if est_nom_de_carte(hote) && !exterieur {
        return next.run(req).await;
    }
    if s.acces()
        .provenance_carte(req.headers(), exterieur)
        .is_none()
    {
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
    // Un autre appareil ne vient qu'en HTTPS.
    let schema = if is_local_authority(hote) || est_nom_de_carte(hote) {
        "http"
    } else {
        "https"
    };
    let csp = cartes::csp(
        &format!("{schema}://{hote}"),
        reseau.ouvert(),
        carte.manifeste.a_des_fichiers(),
    );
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
    let parametres =
        serde_json::Value::Object(room.read(|doc| binome_core::modeles::valeurs(doc, &id)));
    let corps = cartes::page(&Page {
        id: &id,
        titre: carte.element.text.trim(),
        html: &carte.code.html,
        css: &carte.code.css,
        js: &carte.code.js,
        etat: &etat,
        parametres: &parametres,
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
    if let Some(v) = cartes::connexions(reseau.ouvert()).and_then(|c| c.parse().ok()) {
        h.insert("connection-allowlist", v);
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

/// `GET /f/{jeton}/{chemin}` : un fichier d'une carte, s'il suit son
/// manifeste (`projet/…` pour le dossier de travail, `dossiers/<nom>/…`). Tout
/// refus répond 404. Le fichier part par morceaux, sans être chargé d'un coup.
async fn fichier_de_carte(
    State(s): State<AppState>,
    Path((jeton, chemin)): Path<(String, String)>,
) -> Response {
    let Some((projet, id)) = s.origine().carte_du_jeton(&jeton) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(room) = s.room(&projet) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match room.fichier_a_servir(&id, &chemin) {
        Ok(reel) => super::fichiers::servir(&reel).await,
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}
