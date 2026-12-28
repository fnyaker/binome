//! Une page HTML du projet, montrée par la carte Fichier (docs/fichier.md) :
//! elle vit sur l'origine des cartes, sous `/h/{billet}/`, avec les fichiers de
//! son dossier et dessous. Elle n'a rien d'autre : ni l'API, ni le réseau, ni
//! les autres cartes.

use std::sync::Arc;

use axum::extract::{Extension, Path, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

use super::fichiers::encoder;
use super::origine::{Origine, billet_de, origine_demandee, sujet_de};
use crate::AppState;
use crate::acces::{Associe, Provenance, jusqu_a};
use crate::code::contenu::Voulu;
use crate::code::service::{self, Service};

/// La politique d'une page servie sous `dossier`
/// (`http://127.0.0.1:7071/h/<billet>/`) : ses fichiers, et rien d'autre, même
/// ouverte seule.
fn politique(dossier: &str) -> String {
    format!(
        "sandbox allow-scripts allow-forms; default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval' {dossier}; style-src 'unsafe-inline' {dossier}; font-src {dossier} data:; img-src {dossier} data: blob:; media-src {dossier} data: blob:; connect-src {dossier}; frame-src {dossier}; worker-src blob:; object-src 'none'; form-action 'none'; base-uri {dossier}"
    )
}

impl Origine {
    /// L'adresse d'une page (son chemin sur l'origine des cartes). Le billet
    /// vaut pour elle seule, et pour ce lecteur.
    pub(crate) fn adresse_page(
        &self,
        projet: &str,
        page: &Voulu,
        lecteur: Option<Associe>,
    ) -> String {
        let objet = serde_json::to_string(page).unwrap_or_default();
        let billet = billet_de(&self.pages, projet, &objet, lecteur);
        let nom = page.chemin.rsplit('/').next().unwrap_or_default();
        format!("/h/{billet}/{}", encoder(nom))
    }
}

/// `GET /h/{billet}/{chemin}` : la page, ou un fichier qu'elle demande. Tout
/// refus répond 404.
pub(super) async fn servir(
    State(s): State<AppState>,
    Path((billet, chemin)): Path<(String, String)>,
    Extension(provenance): Extension<Provenance>,
    entetes: HeaderMap,
) -> Response {
    let non = || StatusCode::NOT_FOUND.into_response();
    let montre = sujet_de(&s.origine().pages, &billet, provenance, s.acces());
    let Some(((projet, objet), coupure)) = montre else {
        return non();
    };
    let (Ok(page), Ok(room)) = (serde_json::from_str::<Voulu>(&objet), s.room(&projet)) else {
        return non();
    };
    let code = Arc::clone(room.chat().code());
    let lu = tokio::task::spawn_blocking(move || code.voisin(&page, &chemin)).await;
    let Ok(Ok(contenu)) = lu else {
        return non();
    };
    let dossier = format!("{}/h/{billet}/", origine_demandee(&entetes));
    let service = Service {
        politique: &politique(&dossier),
        telecharger: false,
        sorte: None,
    };
    let mut r = service::servir(contenu, &entetes, &service);
    // Une page isolée a l'origine `null` : ses polices et ses modules se
    // demandent comme d'ailleurs.
    let ajouts: [(HeaderName, &'static str); 3] = [
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
        (header::X_DNS_PREFETCH_CONTROL, "off"),
        // Ce que la politique ne couvre pas (WebRTC, DNS).
        (
            HeaderName::from_static("connection-allowlist"),
            "(response-origin)",
        ),
    ];
    for (nom, v) in ajouts {
        r.headers_mut().insert(nom, HeaderValue::from_static(v));
    }
    jusqu_a(coupure, r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_only_reaches_its_own_folder() {
        let d = "http://127.0.0.1:7071/h/abc/";
        let p = politique(d);
        let regles: Vec<&str> = p.split("; ").collect();
        assert_eq!(regles[0], "sandbox allow-scripts allow-forms");
        assert_eq!(regles[1], "default-src 'none'");
        for r in &regles[2..] {
            for source in r.split(' ').skip(1) {
                assert!(
                    source == d || source.starts_with('\'') || ["data:", "blob:"].contains(&source),
                    "{r}"
                );
            }
        }
        assert!(p.contains("form-action 'none'") && !p.contains("allow-same-origin"));
    }

    #[test]
    fn each_page_has_its_ticket() {
        let o = Origine::default();
        let page = |chemin: &str, version| Voulu {
            chemin: chemin.into(),
            version,
            cote: Default::default(),
        };
        let a = o.adresse_page("p", &page("site/ma page.html", None), None);
        assert!(
            a.starts_with("/h/") && a.ends_with("/ma%20page.html"),
            "{a}"
        );
        assert_eq!(
            a,
            o.adresse_page("p", &page("site/ma page.html", None), None)
        );
        for autre in [
            o.adresse_page("q", &page("site/ma page.html", None), None),
            o.adresse_page("p", &page("site/ma page.html", Some(3)), None),
            o.adresse_page("p", &page("ma page.html", None), None),
            o.adresse_page(
                "p",
                &page("site/ma page.html", None),
                Some(Associe("x".into())),
            ),
        ] {
            assert_ne!(a, autre);
        }
    }
}
