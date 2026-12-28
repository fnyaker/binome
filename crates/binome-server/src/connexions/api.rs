//! Les routes des services reliés (`docs/services-relies.md`), réservées au
//! propriétaire, sauf le retour depuis la page du service : le navigateur y
//! arrive sans jeton, et ce que le service y rend n'est connu que de celui qui
//! a fait la demande.

use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::catalogue::{SERVICES, page_google};
use super::liaisons::{Garde, Reponse, Retour, Voulu};
use crate::acces::Provenance;
use crate::{ApiError, AppState};

pub(crate) const RETOUR: &str = "/api/services/retour";

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/services", get(lister))
        .route("/api/services/{id}/relier", post(relier).delete(abandonner))
        .route("/api/services/{id}", delete(delier))
        .route("/api/services/coller", post(coller))
}

#[derive(Serialize)]
struct PartieVue {
    id: String,
    nom: String,
    reliee: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServiceVu {
    id: String,
    nom: String,
    /// Binome le connaît : ni nom ni adresse à donner.
    livre: bool,
    parties: Vec<PartieVue>,
    relie: bool,
    a_relier: bool,
    compte: Option<String>,
    ecriture: bool,
    tous: bool,
    /// Un identifiant créé à la main est déjà gardé.
    client: bool,
    attend: bool,
    erreur: Option<String>,
}

impl AppState {
    /// Où un service peut renvoyer l'écran qui demande.
    fn retour(&self, de: Provenance) -> Retour {
        let local = format!("http://127.0.0.1:{}{RETOUR}", self.port());
        let actif = self.acces().actif().filter(|_| de == Provenance::Distante);
        match actif {
            // Google refuse une adresse IP, et bien d'autres font de même.
            Some(a) if !a.par_adresse() => Retour {
                adresse: format!("{}{RETOUR}", a.origine()),
                a_coller: false,
            },
            a => Retour {
                adresse: local,
                a_coller: a.is_some(),
            },
        }
    }

    async fn vue_services(&self, de: Provenance) -> Result<Json<Value>, ApiError> {
        let serveurs = self.store().settings()?.mcp_servers;
        let mut connus: Vec<(String, String)> = SERVICES
            .iter()
            .map(|s| (s.id.to_string(), s.nom.to_string()))
            .collect();
        let autres = serveurs.iter().filter_map(|s| s.connexion());
        let mut autres: Vec<(String, String)> = autres.map(|c| (c.into(), c.into())).collect();
        let mut en_attente = self.liaisons().en_attente();
        en_attente.sort();
        autres.extend(en_attente);
        for a in autres {
            if !connus.iter().any(|(id, _)| *id == a.0) {
                connus.push(a);
            }
        }
        let mut vus = Vec::new();
        for (id, nom) in connus {
            let attente = self.liaisons().attente(&id);
            let c = super::lire(self.coffre(), &id).await;
            // Illisible, elle se relie de nouveau ; un trousseau muet se dit.
            let (c, faute) = match c {
                Ok(c) => (c, None),
                Err(e) => (None, Some(e)),
            };
            let garde = c.as_ref().and_then(Garde::de);
            let livre = SERVICES.iter().find(|s| s.id == id);
            let siens: Vec<_> = serveurs
                .iter()
                .filter(|s| s.connexion() == Some(&id))
                .collect();
            let parties = livre.map(|s| s.parties).unwrap_or_default();
            vus.push(ServiceVu {
                parties: parties
                    .iter()
                    .map(|p| PartieVue {
                        id: p.id.into(),
                        nom: p.nom.into(),
                        reliee: siens.iter().any(|s| s.name == p.id),
                    })
                    .collect(),
                livre: livre.is_some(),
                relie: garde.is_some(),
                a_relier: garde.as_ref().is_some_and(|g| g.perdu),
                compte: c.and_then(|c| c.compte),
                ecriture: garde.as_ref().is_some_and(|g| g.ecriture),
                tous: siens.iter().any(|s| s.everyone),
                client: garde.is_some() && id == "google",
                attend: attente == Some(None),
                erreur: attente.flatten().or(faute),
                id,
                nom,
            });
        }
        let retour = self.retour(de);
        let web = de == Provenance::Distante && !retour.a_coller;
        Ok(Json(json!({
            "services": vus,
            "aColler": retour.a_coller,
            "retour": &retour.adresse,
            "google": {
                "page": page_google(web),
                // Une application de bureau accepte tout retour sur le PC ;
                // une application web veut qu'on lui déclare le sien.
                "retour": web.then_some(&retour.adresse),
            },
        })))
    }
}

type De = Extension<Provenance>;

async fn lister(State(s): State<AppState>, Extension(de): De) -> Result<Json<Value>, ApiError> {
    s.vue_services(de).await
}

/// `POST /api/services/{id}/relier` : rend la page où donner son accord.
async fn relier(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Extension(de): De,
    Json(voulu): Json<Voulu>,
) -> Result<Json<Value>, ApiError> {
    let page = s.relier(&id, voulu, s.retour(de)).await?;
    Ok(Json(json!({ "page": page })))
}

async fn abandonner(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Extension(de): De,
) -> Result<Json<Value>, ApiError> {
    s.liaisons().abandonner(&id);
    s.vue_services(de).await
}

async fn delier(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Extension(de): De,
) -> Result<Json<Value>, ApiError> {
    s.delier(&id).await?;
    s.vue_services(de).await
}

#[derive(Deserialize)]
struct Collee {
    adresse: String,
}

/// `POST /api/services/coller` : l'adresse d'une page de retour qui ne s'est
/// pas ouverte, parce que le navigateur n'est pas sur la machine de Binome.
async fn coller(
    State(s): State<AppState>,
    Extension(de): De,
    Json(c): Json<Collee>,
) -> Result<Json<Value>, ApiError> {
    let illisible = || {
        ApiError::BadRequest(
            "Ce n'est pas l'adresse de la page de retour : copie-la en entier, de http:// jusqu'au bout.".into(),
        )
    };
    let u = url::Url::parse(c.adresse.trim()).map_err(|_| illisible())?;
    if u.path() != RETOUR {
        return Err(illisible());
    }
    let mut r = Reponse::default();
    for (cle, valeur) in u.query_pairs() {
        let valeur = Some(valeur.into_owned());
        match cle.as_ref() {
            "state" => r.state = valeur.unwrap_or_default(),
            "code" => r.code = valeur,
            "iss" => r.iss = valeur,
            "error" => r.error = valeur,
            "error_description" => r.error_description = valeur,
            _ => {}
        }
    }
    s.conclure(r).await.map_err(ApiError::Conflict)?;
    s.vue_services(de).await
}

fn echapper(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `GET /api/services/retour` : la page du service renvoie ici.
pub(crate) async fn retour(State(s): State<AppState>, Query(r): Query<Reponse>) -> Response {
    let (code, titre, suite) = match s.conclure(r).await {
        Ok(nom) => (
            StatusCode::OK,
            format!("{nom} est relié"),
            "Tu peux fermer cet onglet et revenir à Binome.".to_string(),
        ),
        Err(e) => (StatusCode::BAD_REQUEST, "Rien n'est relié".into(), e),
    };
    let page = format!(
        "<!doctype html><html lang=\"fr\"><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width\"><title>{titre}</title>\
         <style>:root{{color-scheme:light dark}}body{{font:1.1rem/1.5 system-ui,sans-serif;\
         max-width:30rem;margin:20vh auto;padding:0 1.5rem}}h1{{font-size:1.5rem}}</style>\
         <h1>{titre}</h1><p>{}</p></html>",
        echapper(&suite),
        titre = echapper(&titre),
    );
    let entetes = [
        // L'adresse porte un code : elle ne se garde ni ne se transmet.
        (header::CACHE_CONTROL, "no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_FRAME_OPTIONS, "DENY"),
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'",
        ),
    ];
    (code, entetes, Html(page)).into_response()
}
