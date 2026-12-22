//! Protections d'un serveur qui n'écoute qu'en local.
//!
//! - `local_only` refuse toute requête dont l'en-tête `Host` ou `Origin` ne
//!   désigne pas la machine locale (protection contre le DNS rebinding et
//!   contre les autres sites ouverts dans le navigateur).
//! - `require_token` exige le jeton généré au lancement.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::AppState;

const LOCAL_HOSTS: [&str; 3] = ["127.0.0.1", "localhost", "[::1]"];

pub async fn local_only(req: Request, next: Next) -> Response {
    let headers = req.headers();
    let host_ok = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .is_none_or(is_local_authority);
    let origin_ok = headers
        .get(header::ORIGIN)
        .and_then(|h| h.to_str().ok())
        .is_none_or(|o| o.strip_prefix("http://").is_some_and(is_local_authority));
    if host_ok && origin_ok {
        next.run(req).await
    } else {
        (StatusCode::FORBIDDEN, "origine non locale refusée").into_response()
    }
}

pub async fn require_token(State(state): State<AppState>, req: Request, next: Next) -> Response {
    exiger(&[state.token()], req, next).await
}

/// La route de `binome capture` accepte aussi le jeton écrit sur le disque
/// pour elle, que les autres routes refusent.
pub async fn require_capture_token(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    exiger(&[state.jeton_capture(), state.token()], req, next).await
}

async fn exiger(admis: &[&str], req: Request, next: Next) -> Response {
    let given = token_from(req.headers(), req.uri().query());
    match given {
        Some(t)
            if admis
                .iter()
                .any(|a| constant_time_eq(t.as_bytes(), a.as_bytes())) =>
        {
            next.run(req).await
        }
        _ => (
            StatusCode::UNAUTHORIZED,
            "jeton de session manquant ou invalide",
        )
            .into_response(),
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
