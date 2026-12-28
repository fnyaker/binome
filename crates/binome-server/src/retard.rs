//! Un geste part par la synchronisation (WebSocket), une demande par HTTP : la
//! demande peut arriver la première et agir sur un document déjà dépassé, par
//! exemple lancer un flux d'avant sa retouche. L'interface joint donc à ses
//! demandes ce qu'elle a écrit, et le moteur attend de l'avoir reçu.

use std::time::Duration;

use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::Response;
use binome_core::loro::{Counter, PeerID};

use crate::AppState;

/// `projet pair compteur`, séparés par des virgules.
const ENTETE: &str = "x-binome-ecrits";
const PAS: Duration = Duration::from_millis(10);
/// Trois secondes en tout : ensuite, mieux vaut agir que bloquer.
const ESSAIS: u32 = 300;

fn lire(entete: &str) -> Vec<(&str, PeerID, Counter)> {
    entete
        .split(',')
        .filter_map(|e| {
            let mut mots = e.split_whitespace();
            let projet = mots.next()?;
            let pair = mots.next()?.parse().ok()?;
            Some((projet, pair, mots.next()?.parse().ok()?))
        })
        .collect()
}

/// Avant d'agir, attend les gestes que la page a déjà faits. Une lecture passe
/// tout de suite.
pub(crate) async fn attendre(State(s): State<AppState>, req: Request, next: Next) -> Response {
    if req.method() != Method::GET
        && let Some(ecrits) = req.headers().get(ENTETE).and_then(|v| v.to_str().ok())
    {
        let ecrits = lire(ecrits);
        for _ in 0..ESSAIS {
            if ecrits.iter().all(|(p, pair, n)| s.a_recu(p, *pair, *n)) {
                break;
            }
            tokio::time::sleep(PAS).await;
        }
    }
    next.run(req).await
}
