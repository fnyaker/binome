//! L'aperçu : l'application d'une recette `serveur`, relayée sur sa propre
//! origine (`apercu-<billet>.localhost`, au port des cartes). Ni Binome ni les
//! cartes ne partagent cette origine ; le billet est tiré au hasard. Voir
//! `docs/apercu.md`.

use std::io;
use std::path::PathBuf;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use binome_langue::tr;
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;

use super::prise;
use crate::AppState;
use crate::acces::{Coupure, jusqu_a};
use crate::cartes::origine::Sujet;

const PREFIXE: &str = "apercu-";
const SUFFIXE: &str = ".localhost";

/// Où répond l'application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Cible {
    /// La socket par laquelle un conteneur sans réseau est joint.
    Unix(PathBuf),
    /// Un port du PC.
    Tcp(u16),
    /// La socket VNC d'une application à fenêtre (voir `ecran.rs`).
    Ecran(PathBuf),
}

/// Début du nom des cookies qui ouvrent un aperçu vu de loin.
pub(crate) const COOKIE: &str = "binome-apercu-";

/// D'où l'humain regarde l'aperçu.
pub(crate) struct Vue {
    /// L'origine WebSocket de l'application, pour sa politique.
    ws: String,
    /// Vue d'un autre appareil : son origine, et celle que l'application
    /// croit avoir. Les outils de développement refusent les noms inconnus.
    masque: Option<(String, String)>,
}

impl Vue {
    /// Sur le PC : l'hôte de la requête.
    pub(crate) fn locale(hote: &str) -> Self {
        Self {
            ws: format!("ws://{hote}"),
            masque: None,
        }
    }

    pub(crate) fn distante(hote: &str, port: u16) -> Self {
        Self {
            ws: format!("wss://{hote}"),
            masque: Some((
                format!("https://{hote}"),
                format!("http://localhost:{port}"),
            )),
        }
    }

    fn vers_l_application(&self, h: &mut HeaderMap) {
        let Some((vraie, crue)) = &self.masque else {
            return;
        };
        let mettre = |h: &mut HeaderMap, nom, v: &str| {
            if let Ok(v) = HeaderValue::from_str(v) {
                h.insert(nom, v);
            }
        };
        mettre(h, header::HOST, crue.trim_start_matches("http://"));
        // Les cookies ne distinguent pas les ports : sans cela, une application
        // recevrait le billet des autres.
        let autres: Vec<String> = h
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(';'))
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty() && !c.starts_with(COOKIE))
            .collect();
        h.remove(header::COOKIE);
        if !autres.is_empty() {
            mettre(h, header::COOKIE, &autres.join("; "));
        }
        for nom in [header::ORIGIN, header::REFERER] {
            let suite = h.get(&nom).and_then(|v| v.to_str().ok());
            if let Some(suite) = suite.and_then(|v| v.strip_prefix(vraie.as_str())) {
                let v = format!("{crue}{suite}");
                mettre(h, nom, &v);
            }
        }
    }

    /// Une redirection absolue ramène à l'origine vue de l'appareil.
    fn vers_le_navigateur(&self, h: &mut HeaderMap) {
        let Some((vraie, crue)) = &self.masque else {
            return;
        };
        let suite = h.get(header::LOCATION).and_then(|v| v.to_str().ok());
        let suite = suite.and_then(|v| v.strip_prefix(crue.as_str()));
        if let Some(v) = suite.and_then(|s| format!("{vraie}{s}").parse().ok()) {
            h.insert(header::LOCATION, v);
        }
    }
}

trait Flux: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Flux for T {}

async fn joindre(cible: &Cible) -> io::Result<Box<dyn Flux>> {
    Ok(match cible {
        Cible::Unix(chemin) | Cible::Ecran(chemin) => Box::new(prise::joindre(chemin).await?),
        // « localhost » : certains outils n'écoutent qu'en IPv6.
        Cible::Tcp(port) => match TcpStream::connect(("127.0.0.1", *port)).await {
            Ok(s) => Box::new(s),
            Err(_) => Box::new(TcpStream::connect(("::1", *port)).await?),
        },
    })
}

/// Envoie la requête à l'application, sur une connexion à elle.
async fn envoyer(
    cible: &Cible,
    req: Request,
) -> Result<hyper::Response<hyper::body::Incoming>, String> {
    let flux = joindre(cible).await.map_err(|e| e.to_string())?;
    let (mut client, connexion) = hyper::client::conn::http1::handshake(TokioIo::new(flux))
        .await
        .map_err(|e| e.to_string())?;
    tokio::spawn(connexion.with_upgrades());
    client.send_request(req).await.map_err(|e| e.to_string())
}

/// L'application répond-elle ? (N'importe quelle réponse HTTP convient ; pour
/// une application à fenêtre, sa première fenêtre.)
pub(super) async fn repond(cible: &Cible) -> bool {
    if let Cible::Ecran(socket) = cible {
        return super::ecran::pret(socket).await;
    }
    let req = Request::builder()
        .uri("/")
        .header(header::HOST, "localhost")
        .header(header::ACCEPT, "text/html,*/*")
        .body(Body::empty())
        .expect("une requête bien formée");
    let essai = tokio::time::timeout(std::time::Duration::from_secs(10), envoyer(cible, req));
    matches!(essai.await, Ok(Ok(_)))
}

/// Le billet d'aperçu que nomme un `Host`, s'il en nomme un.
pub(crate) fn billet_de(hote: &str) -> Option<&str> {
    let nom = hote.split(':').next()?;
    let billet = nom.strip_prefix(PREFIXE)?.strip_suffix(SUFFIXE)?;
    (!billet.is_empty() && billet.chars().all(|c| c.is_ascii_alphanumeric())).then_some(billet)
}

/// L'adresse de l'aperçu de ce billet.
pub(crate) fn adresse(billet: &str, port: u16) -> String {
    format!("http://{PREFIXE}{billet}{SUFFIXE}:{port}/")
}

/// La politique d'une page dont le réseau est en liste blanche : elle-même,
/// et les domaines permis à la recette.
fn csp(ws: &str, domaines: &[String]) -> String {
    let mut sources = format!("'self' {ws} data: blob: 'unsafe-inline' 'unsafe-eval'");
    for d in domaines {
        sources.push_str(&format!(" https://{d} https://*.{d} wss://{d} wss://*.{d}"));
    }
    format!("default-src {sources}; form-action 'self'; base-uri 'self'")
}

/// Ce que Binome change aux en-têtes de l'application : rien n'interdit de
/// la montrer dans une carte, et sa page garde les limites du réseau.
fn regler_entetes(h: &mut HeaderMap, ws: &str, domaines: Option<&[String]>) {
    h.remove(header::X_FRAME_OPTIONS);
    let politiques: Vec<HeaderValue> = h
        .get_all(header::CONTENT_SECURITY_POLICY)
        .iter()
        .filter_map(|v| {
            let gardees: Vec<&str> = v
                .to_str()
                .ok()?
                .split(';')
                .filter(|d| {
                    !d.trim_start()
                        .to_ascii_lowercase()
                        .starts_with("frame-ancestors")
                })
                .collect();
            HeaderValue::from_str(&gardees.join(";")).ok()
        })
        .collect();
    h.remove(header::CONTENT_SECURITY_POLICY);
    for p in politiques {
        h.append(header::CONTENT_SECURITY_POLICY, p);
    }
    if let Some(domaines) = domaines {
        if let Ok(v) = HeaderValue::from_str(&csp(ws, domaines)) {
            h.append(header::CONTENT_SECURITY_POLICY, v);
        }
        // Le navigateur refuse aussi ce que la CSP ne couvre pas (WebRTC).
        let origines: Vec<String> = domaines
            .iter()
            .flat_map(|d| [format!("https://{d}"), format!("https://*.{d}")])
            .collect();
        let permises = binome_core::cartes::connexions(Some(&origines));
        if let Some(v) = permises.and_then(|c| c.parse().ok()) {
            h.insert("connection-allowlist", v);
        }
    }
}

fn absente(texte: &'static str) -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        texte,
    )
        .into_response()
}

/// Les en-têtes de la réponse, tels que le navigateur doit les voir.
fn finir(vue: &Vue, domaines: Option<&[String]>, mut r: Response) -> Response {
    vue.vers_le_navigateur(r.headers_mut());
    regler_entetes(r.headers_mut(), &vue.ws, domaines);
    r
}

/// Relaie une requête du navigateur vers l'application montrée, WebSocket
/// compris (le rechargement à chaud des outils en dépend). `coupure` arrête ce
/// qui dure : un WebSocket, une réponse qui ne finit pas.
pub(crate) async fn servir(
    s: &AppState,
    (projet, recette): &Sujet,
    vue: Vue,
    coupure: Coupure,
    mut req: Request,
) -> Response {
    let montree = s.room(projet).ok().and_then(|r| r.recette_montree(recette));
    let Some((cible, domaines)) = montree.and_then(|e| Some((e.cible()?, e.domaines()))) else {
        return absente(tr!("L'application ne tourne pas."));
    };
    if let Cible::Ecran(socket) = cible {
        return super::ecran::servir(socket, &vue.ws, coupure, req).await;
    }
    vue.vers_l_application(req.headers_mut());
    let chemin = req.uri().path_and_query().map_or("/", |p| p.as_str());
    *req.uri_mut() = chemin.parse::<Uri>().unwrap_or_default();
    let montant = hyper::upgrade::on(&mut req);
    let mut reponse = match envoyer(&cible, req).await {
        Ok(r) => r,
        Err(_) => return absente(tr!("L'application ne répond plus.")),
    };
    if reponse.status() == StatusCode::SWITCHING_PROTOCOLS {
        let descendant = hyper::upgrade::on(&mut reponse);
        let relais = async move {
            if let (Ok(a), Ok(b)) = tokio::join!(montant, descendant) {
                let (mut a, mut b) = (TokioIo::new(a), TokioIo::new(b));
                let _ = tokio::io::copy_bidirectional(&mut a, &mut b).await;
            }
        };
        tokio::spawn(futures_util::future::select(coupure, Box::pin(relais)));
        return finir(&vue, domaines.as_deref(), reponse.map(Body::new));
    }
    finir(
        &vue,
        domaines.as_deref(),
        jusqu_a(coupure, reponse.map(Body::new)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_preview_host_names_a_ticket() {
        assert_eq!(billet_de("apercu-ab12.localhost:7071"), Some("ab12"));
        assert_eq!(billet_de("apercu-ab12.localhost"), Some("ab12"));
        for faux in [
            "localhost:7071",
            "apercu-.localhost",
            "apercu-ab12.localhost.evil.example",
            "apercu-a.b.localhost",
            "x-ab12.localhost",
            "",
        ] {
            assert_eq!(billet_de(faux), None, "{faux}");
        }
        assert_eq!(adresse("ab", 7071), "http://apercu-ab.localhost:7071/");
    }

    #[test]
    fn headers_let_the_card_show_the_page_and_keep_its_limits() {
        let mut h = HeaderMap::new();
        h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("img-src 'self'; Frame-Ancestors 'none'; script-src x"),
        );
        let mut libre = h.clone();
        regler_entetes(&mut libre, "h", None);
        assert_eq!(libre.len(), 1);
        assert_eq!(
            libre[header::CONTENT_SECURITY_POLICY],
            "img-src 'self'; script-src x"
        );
        regler_entetes(&mut h, "ws://h:1", Some(&["exemple.fr".into()]));
        let politiques: Vec<&str> = h
            .get_all(header::CONTENT_SECURITY_POLICY)
            .iter()
            .map(|v| v.to_str().unwrap())
            .collect();
        assert_eq!(politiques.len(), 2, "celle de l'application s'ajoute");
        assert_eq!(
            politiques[1],
            "default-src 'self' ws://h:1 data: blob: 'unsafe-inline' 'unsafe-eval' https://exemple.fr https://*.exemple.fr wss://exemple.fr wss://*.exemple.fr; form-action 'self'; base-uri 'self'"
        );
        assert_eq!(
            h["connection-allowlist"],
            "(response-origin \"https://exemple.fr\" \"https://*.exemple.fr\")"
        );
        assert!(!h.contains_key(header::X_FRAME_OPTIONS));
    }

    #[tokio::test]
    async fn a_link_is_never_the_application() {
        let d = tempfile::tempdir().unwrap();
        let ailleurs = d.path().join("ailleurs.sock");
        let _ecoute = tokio::net::UnixListener::bind(&ailleurs).unwrap();
        let app = d.path().join("app.sock");
        std::os::unix::fs::symlink(&ailleurs, &app).unwrap();
        assert!(joindre(&Cible::Unix(app)).await.is_err());
        assert!(joindre(&Cible::Unix(ailleurs)).await.is_ok());
    }

    #[test]
    fn de_loin_l_application_se_croit_sur_le_pc() {
        let v = Vue::distante("pc.x:72", 72);
        assert_eq!(v.ws, "wss://pc.x:72");
        let mut h = HeaderMap::new();
        for (nom, valeur) in [
            ("host", "pc.x:72"),
            ("origin", "https://pc.x:72"),
            ("referer", "https://pc.x:72/a?b"),
            ("cookie", "s=1; binome-apercu-72=x"),
            ("cookie", "binome-apercu-73=y; t=2"),
        ] {
            h.append(nom, HeaderValue::from_static(valeur));
        }
        v.vers_l_application(&mut h);
        assert_eq!(h["host"], "localhost:72");
        assert_eq!(h["origin"], "http://localhost:72");
        assert_eq!(h["referer"], "http://localhost:72/a?b");
        let cookies: Vec<_> = h.get_all("cookie").iter().collect();
        assert_eq!(cookies, ["s=1; t=2"], "jamais le billet d'un aperçu");
        let mut autre = HeaderMap::new();
        autre.insert("origin", HeaderValue::from_static("https://ailleurs"));
        autre.insert("cookie", HeaderValue::from_static("binome-apercu-72=x"));
        v.vers_l_application(&mut autre);
        assert_eq!(
            autre["origin"], "https://ailleurs",
            "une autre origine reste elle-même"
        );
        assert!(!autre.contains_key("cookie"));

        let mener = |v: &Vue, ou: &'static str| {
            let mut h = HeaderMap::new();
            h.insert("location", HeaderValue::from_static(ou));
            v.vers_le_navigateur(&mut h);
            h["location"].to_str().unwrap().to_string()
        };
        assert_eq!(mener(&v, "http://localhost:72/x"), "https://pc.x:72/x");
        assert_eq!(mener(&v, "/x"), "/x");
        let ici = Vue::locale("a:1");
        assert_eq!(ici.ws, "ws://a:1");
        assert_eq!(
            mener(&ici, "http://localhost:72/x"),
            "http://localhost:72/x"
        );
        let mut h = HeaderMap::new();
        h.insert("host", HeaderValue::from_static("a:1"));
        ici.vers_l_application(&mut h);
        assert_eq!(h["host"], "a:1");
    }
}
