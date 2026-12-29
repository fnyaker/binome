//! L'origine des cartes : un second port (celui de l'interface + 1 par
//! défaut) qui ne sert que les pages des cartes et leurs fichiers statiques.
//! Une page s'ouvre dans une iframe `sandbox="allow-scripts allow-forms"` (sans
//! `allow-same-origin`) avec une CSP stricte. Voir `docs/cartes.md` (§ 3).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU16, Ordering};

use axum::Router;
use axum::extract::{Extension, Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use binome_core::cartes::{self, CardNetwork, Page};
use binome_core::plugins::PART;
use binome_langue::langue;
use serde::Deserialize;
use tokio::net::TcpListener;

use crate::AppState;
use crate::acces::{Acces, Associe, Coupure, Provenance, de_l_exterieur, jusqu_a};
use crate::echange::archive::chemin_sur;
use crate::plugins::depot::Depot;
use crate::recettes::apercu::{self, Vue};
use crate::room::Room;
use crate::security::is_local_authority;

/// Ce qu'un billet montre : (projet, carte) ou (projet, recette).
pub(crate) type Sujet = (String, String);

/// Un billet appartient à qui l'a reçu : un appareil, ou le PC (`None`). Il
/// s'éteint ainsi avec l'appareil, sans toucher à ceux des autres.
pub(super) type Cle = (Sujet, Option<Associe>);
/// billet → clé, et clé → billet.
pub(super) type Billets = (HashMap<String, Cle>, HashMap<Cle, String>);

/// Le port de l'origine des cartes, les billets des pages et les jetons
/// des fichiers.
#[derive(Default)]
pub(crate) struct Origine {
    /// 0 tant que l'origine n'est pas démarrée.
    port: AtomicU16,
    /// Ceux des pages des cartes.
    billets: Mutex<Billets>,
    /// Les jetons de leurs fichiers.
    pub(super) jetons: Mutex<Billets>,
    /// Ceux des aperçus.
    apercus: Mutex<Billets>,
    /// Ceux des pages HTML du projet (voir [`super::pages`]).
    pub(super) pages: Mutex<Billets>,
}

/// Le billet de `lecteur` dans `b` : aléatoire, le même tant que le moteur
/// tourne.
pub(super) fn billet_de(
    b: &Mutex<Billets>,
    projet: &str,
    objet: &str,
    lecteur: Option<Associe>,
) -> String {
    let mut b = b.lock().unwrap();
    let cle = ((projet.to_string(), objet.to_string()), lecteur);
    if let Some(billet) = b.1.get(&cle) {
        return billet.clone();
    }
    let billet = uuid::Uuid::new_v4().simple().to_string();
    b.0.insert(billet.clone(), cle.clone());
    b.1.insert(cle, billet.clone());
    billet
}

/// Ce que montre un billet présenté depuis `p`, et ce qui arrêtera la réponse.
/// `None` : inconnu, présenté ailleurs que chez son lecteur, ou celui-ci n'a
/// plus accès. À vérifier à chaque requête.
pub(super) fn sujet_de(
    b: &Mutex<Billets>,
    billet: &str,
    p: Provenance,
    acces: &Acces,
) -> Option<(Sujet, Coupure)> {
    let (sujet, lecteur) = b.lock().unwrap().0.get(billet).cloned()?;
    if lecteur.is_some() != (p == Provenance::Distante) {
        return None;
    }
    Some((sujet, acces.coupure(lecteur)?))
}

/// À qui appartient un billet déjà vérifié.
fn lecteur_de(b: &Mutex<Billets>, billet: &str) -> Option<Associe> {
    b.lock().unwrap().0.get(billet)?.1.clone()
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
    pub(crate) fn billet(&self, projet: &str, carte: &str, lecteur: Option<Associe>) -> String {
        billet_de(&self.billets, projet, carte, lecteur)
    }

    /// Le jeton des gros fichiers d'une carte : un autre que celui de sa
    /// page, valable pour elle seule (voir `docs/cartes.md` § 14).
    pub(crate) fn jeton_fichiers(
        &self,
        projet: &str,
        carte: &str,
        lecteur: Option<Associe>,
    ) -> String {
        billet_de(&self.jetons, projet, carte, lecteur)
    }

    /// Le billet de l'aperçu d'une recette ; sur le PC, il nomme son origine.
    pub(crate) fn billet_apercu(
        &self,
        projet: &str,
        recette: &str,
        lecteur: Option<Associe>,
    ) -> String {
        billet_de(&self.apercus, projet, recette, lecteur)
    }

    /// La recette d'un billet d'aperçu, comme [`sujet_de`].
    pub(crate) fn apercu(
        &self,
        billet: &str,
        p: Provenance,
        acces: &Acces,
    ) -> Option<(Sujet, Coupure)> {
        sujet_de(&self.apercus, billet, p, acces)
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
        .route(
            "/d/{jeton}/{document}/{nom}",
            get(super::pieces::routes::servir),
        )
        .route("/p/{jeton}/{empreinte}/{*chemin}", get(fichier_de_plugin))
        .route("/h/{billet}/{*chemin}", get(super::pages::servir))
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
async fn nom_local(State(s): State<AppState>, mut req: Request, next: Next) -> Response {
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
        let montre = s.origine().apercu(&billet, Provenance::Local, s.acces());
        return match montre {
            Some((sujet, coupure)) => apercu::servir(&s, &sujet, vue, coupure, req).await,
            None => StatusCode::NOT_FOUND.into_response(),
        };
    }
    let exterieur = de_l_exterieur(&req);
    let provenance = if est_nom_de_carte(hote) && !exterieur {
        Some(Provenance::Local)
    } else {
        s.acces().provenance_carte(req.headers(), exterieur)
    };
    let Some(provenance) = provenance else {
        return StatusCode::FORBIDDEN.into_response();
    };
    req.extensions_mut().insert(provenance);
    next.run(req).await
}

#[derive(Deserialize)]
struct PageQuery {
    theme: Option<String>,
}

/// L'origine que nomme une requête : `http://127.0.0.1:7071`.
pub(super) fn origine_demandee(headers: &HeaderMap) -> String {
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
    format!("{schema}://{hote}")
}

async fn page(
    State(s): State<AppState>,
    Path(billet): Path<String>,
    Extension(provenance): Extension<Provenance>,
    Query(q): Query<PageQuery>,
    headers: HeaderMap,
) -> Response {
    let billets = &s.origine().billets;
    let Some(((projet, id), _)) = sujet_de(billets, &billet, provenance, s.acces()) else {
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
    let module = room.module_rust(&id, &carte);
    let plugin = plugin_de(&room, &carte).map(|(nom, empreinte, _)| {
        let jeton = s
            .origine()
            .jeton_fichiers(&projet, &id, lecteur_de(billets, &billet));
        serde_json::json!({ "nom": nom, "base": format!("/p/{jeton}/{empreinte}/") })
    });
    let csp = cartes::csp(
        &origine_demandee(&headers),
        reseau.ouvert(),
        // Les fichiers de son plugin viennent aussi de sa propre origine.
        carte.manifeste.a_des_fichiers() || plugin.is_some(),
        carte.manifeste.a_un_ouvrier(),
        module.is_some(),
    );
    let module = module.map(|vu| vu.pour_la_page());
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
        rust: module.as_ref(),
        textes: carte.manifeste.textes.get(langue().code),
        plugin: plugin.as_ref(),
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
    let servis = cartes::BIBLIOTHEQUES.iter().map(|(_, f)| *f);
    match servis
        .chain(cartes::FICHIERS_DE_L_OUVRIER)
        .find(|f| *f == nom)
    {
        Some(f) => fichier(&format!("bibliotheques/{f}")),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Le plugin allumé dont cette carte joint les fichiers : son nom, son empreinte
/// et son dossier.
fn plugin_de(room: &Room, carte: &cartes::Carte) -> Option<(String, String, PathBuf)> {
    let nom = carte.manifeste.plugin.clone()?;
    let depot = Depot::de(room.chat().store());
    let empreinte = depot.pour_la_carte(&room.chat().project()?, &nom).1?;
    let dossier = depot.contenu(&nom, &empreinte)?;
    Some((nom, empreinte, dossier))
}

/// `GET /p/{jeton}/{empreinte}/{chemin}` : un fichier du plugin d'une carte
/// (`docs/plugins.md` § 3), tant qu'il est allumé dans ce projet. Une page ouverte
/// avant une mise à jour garde la version qu'elle a chargée. Tout refus répond 404.
async fn fichier_de_plugin(
    State(s): State<AppState>,
    Path((jeton, empreinte, chemin)): Path<(String, String, String)>,
    Extension(provenance): Extension<Provenance>,
) -> Response {
    let jetons = &s.origine().jetons;
    let non = || StatusCode::NOT_FOUND.into_response();
    let Some(((projet, id), coupure)) = sujet_de(jetons, &jeton, provenance, s.acces()) else {
        return non();
    };
    let Some(reel) = s.room(&projet).ok().and_then(|room| {
        let carte = room.read(|doc| cartes::lire(doc, &id)).ok()?;
        let (nom, ..) = plugin_de(&room, &carte)?;
        let dossier = Depot::de(s.store()).contenu(&nom, &empreinte)?;
        Some(
            dossier
                .join(PART)
                .join("fichiers")
                .join(chemin_sur(&chemin)?),
        )
    }) else {
        return non();
    };
    if !reel.is_file() {
        return non();
    }
    let mut r = super::fichiers::servir(&reel).await;
    // L'adresse porte l'empreinte du contenu : il ne changera pas.
    r.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=31536000, immutable"),
    );
    jusqu_a(coupure, r)
}

/// `GET /f/{jeton}/{chemin}` : un fichier d'une carte, s'il suit son
/// manifeste (`projet/…` pour le dossier de travail, `dossiers/<nom>/…`). Tout
/// refus répond 404. Le fichier part par morceaux, sans être chargé d'un coup.
async fn fichier_de_carte(
    State(s): State<AppState>,
    Path((jeton, chemin)): Path<(String, String)>,
    Extension(provenance): Extension<Provenance>,
) -> Response {
    let jetons = &s.origine().jetons;
    let Some(((projet, id), coupure)) = sujet_de(jetons, &jeton, provenance, s.acces()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(room) = s.room(&projet) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match room.fichier_a_servir(&id, &chemin) {
        Ok(reel) => jusqu_a(coupure, super::fichiers::servir(&reel).await),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ticket_remembers_its_reader() {
        let b = Mutex::default();
        let elle = Some(Associe("a1".into()));
        let billets = [None, elle.clone()].map(|l| billet_de(&b, "p", "c", l));
        assert_eq!(lecteur_de(&b, &billets[1]), elle);
        assert_eq!(lecteur_de(&b, &billets[0]), None);
        assert_eq!(lecteur_de(&b, "inconnu"), None);
    }
}
