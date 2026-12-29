//! Les aperçus vus d'un autre appareil. Sur le PC, chacun a son nom
//! (`apercu-<billet>.localhost`) ; ici le nom du PC est le même pour tous,
//! alors chacun prend un port. Le billet ouvre la porte une fois, un cookie
//! la garde ouverte : un port seul ne montre rien. Deux appareils qui regardent
//! le même aperçu partagent son port, chacun avec son billet.

use std::sync::Mutex;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use binome_langue::tr;

use super::Provenance;
use crate::AppState;
use crate::cartes::origine::Sujet;
use crate::recettes::apercu::{self, Vue};

const ENTREE: &str = "/.binome-apercu/";

struct Emplacement {
    port: u16,
    montre: Option<Sujet>,
    /// Le plus petit sert depuis le plus longtemps.
    tour: u64,
}

/// Les ports des aperçus, et ce que chacun montre.
pub(crate) struct Emplacements(Mutex<Vec<Emplacement>>);

impl Emplacements {
    pub(super) fn new(ports: Vec<u16>) -> Self {
        let vide = |port| Emplacement {
            port,
            montre: None,
            tour: 0,
        };
        Self(Mutex::new(ports.into_iter().map(vide).collect()))
    }

    pub(super) fn ports(&self) -> Vec<u16> {
        self.0.lock().unwrap().iter().map(|e| e.port).collect()
    }

    /// Le port de cet aperçu : le sien, un libre, ou celui de l'aperçu demandé
    /// il y a le plus longtemps. `None` : aucun port réservé.
    fn port_de(&self, sujet: &Sujet) -> Option<u16> {
        let mut l = self.0.lock().unwrap();
        let tour = l.iter().map(|e| e.tour).max()? + 1;
        let i = l
            .iter()
            .position(|e| e.montre.as_ref() == Some(sujet))
            .or_else(|| (0..l.len()).min_by_key(|i| l[*i].tour))?;
        l[i].montre = Some(sujet.clone());
        l[i].tour = tour;
        Some(l[i].port)
    }

    /// Le port de l'emplacement `i`, et ce qu'il montre.
    fn voir(&self, i: usize) -> Option<(u16, Sujet)> {
        let l = self.0.lock().unwrap();
        let e = l.get(i)?;
        Some((e.port, e.montre.clone()?))
    }
}

impl super::Actif {
    /// L'adresse où l'appareil de ce billet voit l'aperçu d'une recette.
    pub(crate) fn adresse_apercu(
        &self,
        projet: &str,
        recette: &str,
        billet: &str,
    ) -> Option<String> {
        let sujet = (projet.to_string(), recette.to_string());
        let port = self.emplacements.port_de(&sujet)?;
        Some(format!("{}{ENTREE}{billet}", self.origine_de(port)))
    }
}

fn cookie(port: u16) -> String {
    format!("{}{port}", apercu::COOKIE)
}

/// Les billets des cookies de ce port.
fn billets(h: &HeaderMap, port: u16) -> impl Iterator<Item = &str> {
    h.get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|c| c.trim().split_once('='))
        .filter(move |(n, _)| *n == cookie(port))
        .map(|(_, v)| v)
}

pub(super) fn router(state: AppState, i: usize) -> Router {
    Router::new()
        .fallback(
            move |State(s): State<AppState>, req: Request| async move { servir(&s, i, req).await },
        )
        .with_state(state)
}

async fn servir(s: &AppState, i: usize, req: Request) -> Response {
    let refus = || {
        (
            StatusCode::FORBIDDEN,
            tr!("Rouvre cet aperçu depuis Binome."),
        )
            .into_response()
    };
    let Some(actif) = s.acces().actif() else {
        return refus();
    };
    let Some((port, montre)) = actif.emplacements.voir(i) else {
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
    // Le billet d'un appareil révoqué ne montre plus rien.
    let ouvrir = |billet: &str| {
        let ouvert = s.origine().apercu(billet, Provenance::Distante, s.acces());
        ouvert.filter(|(sujet, _)| *sujet == montre)
    };
    if let Some(billet) = req.uri().path().strip_prefix(ENTREE)
        && ouvrir(billet).is_some()
    {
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
        if billets(req.headers(), port).all(|b| b != billet) {
            // Le port montrait peut-être une autre application : rien d'elle
            // (stockage, service worker) ne doit rester pour celle-ci.
            r.headers_mut().insert(
                "clear-site-data",
                header::HeaderValue::from_static("\"storage\""),
            );
        }
        return r;
    }
    let Some((sujet, coupure)) = billets(req.headers(), port).find_map(ouvrir) else {
        return refus();
    };
    let vue = Vue::distante(&hote, port);
    apercu::servir(s, &sujet, vue, coupure, req).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_apercu_garde_son_port_tant_qu_il_y_a_de_la_place() {
        let e = Emplacements::new(vec![1, 2]);
        let r = |nom: &str| ("p".to_string(), nom.to_string());
        assert_eq!(e.ports(), [1, 2]);
        assert_eq!(e.voir(0), None);
        assert_eq!(e.port_de(&r("a")), Some(1));
        assert_eq!(e.port_de(&r("b")), Some(2));
        assert_eq!(e.port_de(&r("a")), Some(1));
        assert_eq!(
            e.port_de(&r("c")),
            Some(2),
            "b attend depuis plus longtemps"
        );
        assert_eq!(e.voir(1), Some((2, r("c"))));
        assert_eq!(e.voir(2), None);
        assert_eq!(Emplacements::new(vec![]).port_de(&r("a")), None);
    }

    #[test]
    fn seul_le_cookie_de_ce_port_ouvre() {
        let h = |v: &str| {
            let mut h = HeaderMap::new();
            h.insert(header::COOKIE, v.parse().unwrap());
            h
        };
        let lus = |h: &HeaderMap| billets(h, 7072).map(String::from).collect::<Vec<_>>();
        assert_eq!(lus(&h("x=1; binome-apercu-7072=ab")), ["ab"]);
        for faux in ["binome-apercu-7073=ab", "ab", ""] {
            assert_eq!(lus(&h(faux)), [""; 0], "{faux}");
        }
        assert_eq!(lus(&HeaderMap::new()), [""; 0]);
    }
}
