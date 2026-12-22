//! Les aperçus vus d'un autre appareil. Sur le PC, chacun a son nom
//! (`apercu-<billet>.localhost`) ; ici le nom du PC est le même pour tous,
//! alors chacun prend un port. Le billet ouvre la porte une fois, un cookie
//! la garde ouverte : un port seul ne montre rien.

use std::sync::Mutex;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::AppState;
use crate::recettes::apercu::{self, Vue};

const ENTREE: &str = "/.binome-apercu/";

struct Emplacement {
    port: u16,
    billet: Option<String>,
    /// Le plus petit sert depuis le plus longtemps.
    tour: u64,
}

/// Les ports des aperçus, et ce que chacun montre.
pub(crate) struct Emplacements(Mutex<Vec<Emplacement>>);

impl Emplacements {
    pub(super) fn new(ports: Vec<u16>) -> Self {
        let vide = |port| Emplacement {
            port,
            billet: None,
            tour: 0,
        };
        Self(Mutex::new(ports.into_iter().map(vide).collect()))
    }

    pub(super) fn ports(&self) -> Vec<u16> {
        self.0.lock().unwrap().iter().map(|e| e.port).collect()
    }

    /// Le port de ce billet : le sien, un libre, ou celui de l'aperçu demandé
    /// il y a le plus longtemps. `None` : aucun port réservé.
    fn port_de(&self, billet: &str) -> Option<u16> {
        let mut l = self.0.lock().unwrap();
        let tour = l.iter().map(|e| e.tour).max()? + 1;
        let i = l
            .iter()
            .position(|e| e.billet.as_deref() == Some(billet))
            .or_else(|| (0..l.len()).min_by_key(|i| l[*i].tour))?;
        l[i].billet = Some(billet.to_string());
        l[i].tour = tour;
        Some(l[i].port)
    }

    /// Le port et le billet de l'emplacement `i`.
    fn voir(&self, i: usize) -> Option<(u16, String)> {
        let l = self.0.lock().unwrap();
        let e = l.get(i)?;
        Some((e.port, e.billet.clone()?))
    }
}

impl super::Actif {
    /// L'adresse où un autre appareil voit l'aperçu de ce billet.
    pub(crate) fn adresse_apercu(&self, billet: &str) -> Option<String> {
        let port = self.emplacements.port_de(billet)?;
        Some(format!("{}{ENTREE}{billet}", self.origine_de(port)))
    }
}

fn cookie(port: u16) -> String {
    format!("{}{port}", apercu::COOKIE)
}

fn porte(h: &HeaderMap, port: u16, billet: &str) -> bool {
    h.get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|c| c.trim().split_once('='))
        .any(|(n, v)| n == cookie(port) && v == billet)
}

pub(super) fn router(state: AppState, i: usize) -> Router {
    Router::new()
        .fallback(
            move |State(s): State<AppState>, req: Request| async move { servir(&s, i, req).await },
        )
        .with_state(state)
}

async fn servir(s: &AppState, i: usize, req: Request) -> Response {
    let refus = || (StatusCode::FORBIDDEN, "Rouvre cet aperçu depuis Binome.").into_response();
    let Some(actif) = s.acces().actif() else {
        return refus();
    };
    let Some((port, billet)) = actif.emplacements.voir(i) else {
        return refus();
    };
    let hote = actif.hote(port);
    let demande = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok());
    if !demande.is_some_and(|h| h.eq_ignore_ascii_case(&hote)) {
        return refus();
    }
    if req.uri().path().strip_prefix(ENTREE) == Some(&billet) {
        // `Strict` suffit : Binome et l'aperçu sont le même site.
        let c = format!(
            "{}={billet}; Path=/; Secure; HttpOnly; SameSite=Strict",
            cookie(port)
        );
        let entetes = [
            (header::SET_COOKIE, c.as_str()),
            (header::LOCATION, "/"),
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
        ];
        let mut r = (StatusCode::SEE_OTHER, entetes).into_response();
        if !porte(req.headers(), port, &billet) {
            // Le port montrait peut-être une autre application : rien d'elle
            // (stockage, service worker) ne doit rester pour celle-ci.
            r.headers_mut().insert(
                "clear-site-data",
                header::HeaderValue::from_static("\"storage\""),
            );
        }
        return r;
    }
    if !porte(req.headers(), port, &billet) {
        return refus();
    }
    apercu::servir(s, &billet, Vue::distante(&hote, port), req).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_apercu_garde_son_port_tant_qu_il_y_a_de_la_place() {
        let e = Emplacements::new(vec![1, 2]);
        assert_eq!(e.ports(), [1, 2]);
        assert_eq!(e.voir(0), None);
        assert_eq!(e.port_de("a"), Some(1));
        assert_eq!(e.port_de("b"), Some(2));
        assert_eq!(e.port_de("a"), Some(1));
        assert_eq!(e.port_de("c"), Some(2), "b attend depuis plus longtemps");
        assert_eq!(e.voir(1), Some((2, "c".into())));
        assert_eq!(e.voir(2), None);
        assert_eq!(Emplacements::new(vec![]).port_de("a"), None);
    }

    #[test]
    fn seul_le_cookie_de_ce_port_ouvre() {
        let h = |v: &str| {
            let mut h = HeaderMap::new();
            h.insert(header::COOKIE, v.parse().unwrap());
            h
        };
        assert!(porte(&h("x=1; binome-apercu-7072=ab"), 7072, "ab"));
        for faux in ["binome-apercu-7073=ab", "binome-apercu-7072=abc", "ab", ""] {
            assert!(!porte(&h(faux), 7072, "ab"), "{faux}");
        }
        assert!(!porte(&HeaderMap::new(), 7072, "ab"));
    }
}
