//! Protections d'un serveur qui n'écoute qu'en local.
//!
//! - `local_only` refuse toute requête dont l'en-tête `Host` ou `Origin` ne
//!   désigne pas la machine locale (protection contre le DNS rebinding et
//!   contre les autres sites ouverts dans le navigateur), ou le nom du PC si
//!   l'humain a ouvert l'accès distant (voir [`crate::acces`]).
//! - `require_token` exige le jeton généré au lancement, ou celui d'un
//!   appareil associé.

use std::collections::HashMap;

use axum::extract::{MatchedPath, Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use binome_langue::tr;

use crate::acces::{Associe, Provenance, de_l_exterieur, interdit};
use crate::{AppState, McpQuery};

const LOCAL_HOSTS: [&str; 3] = ["127.0.0.1", "localhost", "[::1]"];

/// Refuse ce qui ne vient ni du PC ni d'un appareil par l'accès distant, et
/// note d'où vient le reste ([`Provenance`]).
pub async fn local_only(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let exterieur = de_l_exterieur(&req);
    match state.acces().provenance(req.headers(), exterieur) {
        Some(p) => {
            req.extensions_mut().insert(p);
            next.run(req).await
        }
        None => (StatusCode::FORBIDDEN, tr!("origine non locale refusée")).into_response(),
    }
}

/// Le jeton du moteur pour le PC, celui d'un appareil associé pour le reste.
pub async fn require_token(
    State(state): State<AppState>,
    mut req: Request,
    next: Next,
) -> Response {
    if req.extensions().get() != Some(&Provenance::Distante) {
        return exiger(&[state.token()], req, next).await;
    }
    let appareil = token_from(req.headers(), req.uri().query())
        .and_then(|jeton| state.acces().appareil(state.store(), &jeton));
    let Some(appareil) = appareil else {
        return refus_jeton();
    };
    let Some(route) = req.extensions().get::<MatchedPath>() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if let Some(raison) = interdit(req.method(), route.as_str(), (&appareil).into()) {
        return (StatusCode::FORBIDDEN, raison).into_response();
    }
    req.extensions_mut().insert(Associe(appareil.id));
    next.run(req).await
}

/// La route de `binome capture` accepte aussi le jeton écrit sur le disque
/// pour elle, que les autres routes refusent.
pub async fn require_capture_token(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    if req.extensions().get() == Some(&Provenance::Distante) {
        return refus_jeton();
    }
    exiger(&[state.jeton_capture(), state.token()], req, next).await
}

/// Le serveur MCP d'un agent accepte le jeton de cet agent, que les autres
/// routes refusent : un agent n'agit jamais comme l'humain.
pub(crate) async fn require_agent_token(
    State(state): State<AppState>,
    Path(chemin): Path<HashMap<String, String>>,
    Query(q): Query<McpQuery>,
    req: Request,
    next: Next,
) -> Response {
    if req.extensions().get() == Some(&Provenance::Distante) {
        return (
            StatusCode::FORBIDDEN,
            tr!("Cela se fait seulement sur la machine où tourne Binome."),
        )
            .into_response();
    }
    let projet = chemin.get("id").map_or("", String::as_str);
    let jeton = state.jeton_agent(projet, &q.agent.unwrap_or_default());
    exiger(&[&jeton, state.token()], req, next).await
}

pub(crate) fn refus_jeton() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        tr!("jeton de session manquant ou invalide"),
    )
        .into_response()
}

async fn exiger(admis: &[&str], req: Request, next: Next) -> Response {
    match token_from(req.headers(), req.uri().query()) {
        Some(t)
            if admis
                .iter()
                .any(|a| constant_time_eq(t.as_bytes(), a.as_bytes())) =>
        {
            next.run(req).await
        }
        _ => refus_jeton(),
    }
}

fn token_from(headers: &HeaderMap, query: Option<&str>) -> Option<String> {
    if let Some(v) = headers.get("x-binome-token").and_then(|v| v.to_str().ok()) {
        return Some(v.to_string());
    }
    query?
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == "token")
        .map(|(_, v)| v.to_string())
}

/// `host[:port]` désigne-t-il la machine locale ?
pub(crate) fn is_local_authority(authority: &str) -> bool {
    let host = if authority.starts_with('[') {
        authority.split_inclusive(']').next().unwrap_or(authority)
    } else {
        authority.split(':').next().unwrap_or(authority)
    };
    LOCAL_HOSTS.contains(&host)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_authorities() {
        assert!(is_local_authority("127.0.0.1:7070"));
        assert!(is_local_authority("localhost"));
        assert!(is_local_authority("[::1]:7070"));
        assert!(!is_local_authority("evil.example:7070"));
        assert!(!is_local_authority("127.0.0.1.evil.example"));
    }

    #[test]
    fn token_lookup() {
        let h = HeaderMap::new();
        assert_eq!(
            token_from(&h, Some("a=1&token=abc")).as_deref(),
            Some("abc")
        );
        assert_eq!(token_from(&h, None), None);
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        // Deux différences qui s'annuleraient par un « ou exclusif ».
        assert!(!constant_time_eq(b"ab", b"ba"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }
}
