//! Les plugins : examiner un paquet, l'installer, l'allumer (voir
//! `docs/plugins.md`). Seul l'humain installe ; aucun outil d'agent ne passe ici.

pub(crate) mod catalogue;
pub(crate) mod depot;
pub(crate) mod maj;
pub(crate) mod paquet;
pub(crate) mod serveurs;

use std::io::{BufReader, Write};
use std::path::PathBuf;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use binome_core::fichiers::Chemin;
use binome_langue::tr;
use binome_store::roles;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::AppState;
use crate::cartes::api::Refus;
use crate::echange::archive::MAX_RECU;
use crate::echange::{self, a_part, ajouter_roles, dite};
use crate::modeles::ouvert;
use depot::{Deja, Depot, Installe};
use paquet::Fiche;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/plugins", get(lister))
        .route(
            "/api/plugins/examiner",
            post(examiner).layer(DefaultBodyLimit::disable()),
        )
        .route("/api/plugins/adresse", post(examiner_adresse))
        .route("/api/plugins/dossier", post(examiner_dossier))
        .route("/api/plugins/installer", post(installer))
        .route("/api/plugins/proposes/{nom}", post(prendre))
        .route("/api/plugins/attente/{empreinte}", delete(oublier))
        .route("/api/plugins/{nom}/partout", put(partout))
        .route("/api/plugins/{nom}/{empreinte}", delete(retirer))
        .route("/api/plugins/{nom}/{empreinte}/roles", post(prendre_roles))
        .route("/api/plugins/{nom}/{empreinte}/icone", get(icone))
        .route("/api/projects/{id}/plugins", get(du_projet))
        .route("/api/projects/{id}/plugins/ouvrir", get(ouvrir))
        .route(
            "/api/projects/{id}/plugins/{nom}",
            put(regler).delete(suivre),
        )
}

fn refus(texte: impl Into<String>) -> Refus {
    Refus(StatusCode::BAD_REQUEST, texte.into())
}

fn introuvable() -> Refus {
    Refus(
        StatusCode::NOT_FOUND,
        tr!("Ce plugin n'est pas installé.").into(),
    )
}

#[derive(Serialize)]
struct AuProjet {
    id: String,
    nom: String,
}

/// Un plugin installé, et où il sert.
#[derive(Serialize)]
struct Vu {
    #[serde(flatten)]
    installe: Installe,
    partout: bool,
    projets: Vec<AuProjet>,
    /// Il vient du catalogue de Binome, qui le met à jour.
    suivi: bool,
}

/// Dit où servent ces plugins : les projets qui les ont allumés eux-mêmes.
fn voir(s: &AppState, liste: Vec<Installe>) -> Result<Vec<Vu>, String> {
    let partout = Depot::de(s.store()).partout();
    let proposes = s.plugins_proposes();
    let projets = s.store().list_projects().map_err(|e| e.to_string())?;
    Ok(liste
        .into_iter()
        .map(|installe| {
            let e = &installe.fiche.empreinte;
            let adresse = installe.fiche.adresse.as_deref();
            Vu {
                suivi: proposes.iter().any(|p| {
                    p.nom == installe.fiche.nom && catalogue::meme_source(Some(&p.adresse), adresse)
                }),
                partout: partout.iter().any(|r| r.empreinte == *e),
                projets: projets
                    .iter()
                    .filter(|p| p.plugins.iter().any(|r| r.allume && r.empreinte == *e))
                    .map(|p| AuProjet {
                        id: p.id.clone(),
                        nom: p.name.clone(),
                    })
                    .collect(),
                installe,
            }
        })
        .collect())
}

async fn lister(State(s): State<AppState>) -> Result<Json<Value>, Refus> {
    let v = a_part(move || {
        let depot = Depot::de(s.store());
        let ici = depot.installes();
        let proposes = s.plugins_proposes();
        let proposes: Vec<Value> = proposes
            .iter()
            .map(|p| p.vu(&ici, &maj::en_plus(&depot, p)))
            .collect();
        Ok(json!({ "plugins": voir(&s, ici)?, "proposes": proposes }))
    })
    .await?;
    Ok(Json(v))
}

#[derive(Serialize)]
struct Examen {
    plugin: Fiche,
    deja: Option<Deja>,
}

/// Ce paquet est la mise à jour publiée d'un plugin installé.
fn remplace(s: &AppState, depot: &Depot, empreinte: &str) -> bool {
    let proposes = s.plugins_proposes();
    let mut lui = proposes.iter().filter(|p| p.empreinte == empreinte);
    lui.any(|p| depot.remplacee_par(p).is_some())
}

/// Examine sans bloquer le moteur : un paquet peut peser lourd.
async fn examen(
    s: AppState,
    f: impl FnOnce(&Depot) -> Result<Fiche, String> + Send + 'static,
) -> Result<Json<Examen>, Refus> {
    a_part(move || {
        let depot = Depot::de(s.store());
        let plugin = f(&depot)?;
        let deja = match remplace(&s, &depot, &plugin.empreinte) {
            true => Some(Deja::Remplace),
            false => depot.deja(&plugin),
        };
        Ok(Examen { plugin, deja })
    })
    .await
    .map(Json)
}

/// `POST /api/plugins/examiner` (le fichier lui-même).
async fn examiner(State(s): State<AppState>, corps: Body) -> Result<Json<Examen>, Refus> {
    let vers = tempfile::tempfile_in(s.store().root()).map_err(dite)?;
    let f = echange::recevoir(corps, vers, MAX_RECU).await?;
    examen(s, |d| d.examiner_zip(BufReader::new(f), None)).await
}

#[derive(Deserialize)]
struct DemandeAdresse {
    adresse: String,
}

/// Ce PC, en clair : pour essayer un plugin.
fn d_ici(u: &reqwest::Url) -> bool {
    u.scheme() == "http" && matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

/// Une adresse d'où prendre un plugin.
fn permise(u: &reqwest::Url) -> bool {
    u.scheme() == "https" || d_ici(u)
}

/// Une redirection garde la sûreté du départ : un site n'envoie pas Binome
/// interroger ce qui n'écoute que sur ce PC.
fn suivie(depart: &reqwest::Url, vers: &reqwest::Url) -> bool {
    vers.scheme() == "https" || (d_ici(depart) && d_ici(vers))
}

/// `POST /api/plugins/adresse { adresse }`.
async fn examiner_adresse(
    State(s): State<AppState>,
    Json(d): Json<DemandeAdresse>,
) -> Result<Json<Examen>, Refus> {
    let adresse = d.adresse.trim().to_string();
    let url = reqwest::Url::parse(&adresse)
        .ok()
        .filter(permise)
        .ok_or_else(|| {
            refus(tr!(
                "Donne une adresse complète, qui commence par https://."
            ))
        })?;
    let vers = tempfile::tempfile_in(s.store().root()).map_err(dite)?;
    let f = telecharger(url, vers, MAX_RECU).await.map_err(refus)?;
    examen(s, |d| d.examiner_zip(BufReader::new(f), Some(adresse))).await
}

async fn telecharger(
    url: reqwest::Url,
    vers: std::fs::File,
    max: u64,
) -> Result<std::fs::File, String> {
    recevoir(joindre(url).await?, vers, max).await
}

fn rate(e: reqwest::Error) -> String {
    tr!("Téléchargement impossible : {}.", e.without_url())
}

/// Demande une adresse, sous le même nom chez tout le monde.
async fn joindre(url: reqwest::Url) -> Result<reqwest::Response, String> {
    let suivre = reqwest::redirect::Policy::custom(|a| {
        if a.previous().len() > 10 || !suivie(&a.previous()[0], a.url()) {
            a.stop()
        } else {
            a.follow()
        }
    });
    let client = reqwest::Client::builder()
        .user_agent("binome")
        .redirect(suivre)
        .connect_timeout(std::time::Duration::from_secs(20))
        .read_timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(rate)?;
    client.get(url).send().await.map_err(rate)
}

async fn recevoir(
    mut r: reqwest::Response,
    vers: std::fs::File,
    max: u64,
) -> Result<std::fs::File, String> {
    if !r.status().is_success() {
        return Err(tr!(
            "Téléchargement impossible : cette adresse répond {}.",
            r.status()
        ));
    }
    let mut vers = std::io::BufWriter::new(vers);
    let mut recus: u64 = 0;
    while let Some(m) = r.chunk().await.map_err(rate)? {
        recus += m.len() as u64;
        if recus > max {
            return Err(tr!("Ce fichier est trop gros : 2 Gio au plus.").into());
        }
        vers.write_all(&m).map_err(|e| e.to_string())?;
    }
    vers.into_inner().map_err(|e| e.to_string())
}

/// `POST /api/plugins/proposes/{nom}` : télécharge un plugin que Binome
/// connaît, et le met de côté.
async fn prendre(
    State(s): State<AppState>,
    Path(nom): Path<String>,
) -> Result<Json<Examen>, Refus> {
    let p = s
        .plugins_proposes()
        .iter()
        .find(|p| p.nom == nom)
        .cloned()
        .ok_or_else(introuvable)?;
    let fiche = maj::prendre(&s, p).await.map_err(refus)?;
    examen(s, |_| Ok(fiche)).await
}

#[derive(Deserialize)]
struct DemandeOuvrir {
    chemin: String,
}

/// `GET /api/projects/{id}/plugins/ouvrir?chemin=` : les cartes de plugin qui
/// ouvrent ce fichier.
async fn ouvrir(
    State(s): State<AppState>,
    Path(projet): Path<String>,
    Query(q): Query<DemandeOuvrir>,
) -> Result<Json<Value>, Refus> {
    let chemin = Chemin::lire(&q.chemin).map_err(refus)?;
    let info = s.room(&projet)?.chat().project().ok_or_else(introuvable)?;
    let avec = catalogue::avec(&Depot::de(s.store()), &s.plugins_proposes(), &info, &chemin);
    Ok(Json(json!({ "avec": avec })))
}

#[derive(Deserialize)]
struct DemandeDossier {
    chemin: PathBuf,
}

/// `POST /api/plugins/dossier { chemin }` : seulement sur le PC.
async fn examiner_dossier(
    State(s): State<AppState>,
    Json(d): Json<DemandeDossier>,
) -> Result<Json<Examen>, Refus> {
    if !d.chemin.is_absolute() {
        return Err(refus(tr!("Donne le chemin complet du dossier.")));
    }
    examen(s, move |depot| depot.examiner_dossier(&d.chemin)).await
}

#[derive(Deserialize)]
struct DemandeInstaller {
    empreinte: String,
    projet: Option<String>,
}

/// `POST /api/plugins/installer { empreinte, projet? }`.
async fn installer(
    State(s): State<AppState>,
    Json(d): Json<DemandeInstaller>,
) -> Result<Json<Vu>, Refus> {
    if let Some(p) = &d.projet {
        ouvert(&*s.room(p)?)?;
    }
    let vu = a_part(move || {
        let depot = Depot::de(s.store());
        let i = maj::installer(&depot, &s.plugins_proposes(), &d.empreinte)?;
        if let Some(p) = &d.projet {
            depot.regler(p, &i.fiche.nom, Some(&i.fiche.empreinte), true)?;
        }
        voir(&s, vec![i])?
            .pop()
            .ok_or_else(|| tr!("Plugin perdu.").into())
    })
    .await?;
    Ok(Json(vu))
}

async fn oublier(State(s): State<AppState>, Path(empreinte): Path<String>) -> StatusCode {
    let depot = Depot::de(s.store());
    // Une mise à jour refusée reste de côté : elle ne se retélécharge pas demain.
    if !remplace(&s, &depot, &empreinte) {
        depot.oublier(&empreinte);
    }
    StatusCode::NO_CONTENT
}

async fn retirer(
    State(s): State<AppState>,
    Path((nom, empreinte)): Path<(String, String)>,
) -> Result<StatusCode, Refus> {
    Depot::de(s.store())
        .installe(&nom, &empreinte)
        .ok_or_else(introuvable)?;
    a_part(move || Depot::de(s.store()).retirer(&nom, &empreinte)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct DemandePartout {
    empreinte: Option<String>,
}

async fn partout(
    State(s): State<AppState>,
    Path(nom): Path<String>,
    Json(d): Json<DemandePartout>,
) -> Result<StatusCode, Refus> {
    Depot::de(s.store())
        .allumer_partout(&nom, d.empreinte.as_deref())
        .map_err(refus)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Ajoute aux réglages les rôles du plugin dont le nom n'y est pas.
async fn prendre_roles(
    State(s): State<AppState>,
    Path((nom, empreinte)): Path<(String, String)>,
) -> Result<Json<Value>, Refus> {
    let dossier = Depot::de(s.store())
        .contenu(&nom, &empreinte)
        .ok_or_else(introuvable)?;
    let ici = s.store().settings().map_err(dite)?.roles;
    let mut neufs = paquet::roles(&dossier).map_err(refus)?;
    neufs.retain(|r| roles::nomme(&ici, &r.name).is_none());
    for r in &mut neufs {
        r.id = binome_core::new_id();
    }
    let ajoutes: Vec<String> = neufs.iter().map(|r| r.name.clone()).collect();
    ajouter_roles(&s, neufs).map_err(refus)?;
    Ok(Json(json!({ "ajoutes": ajoutes })))
}

async fn icone(
    State(s): State<AppState>,
    Path((nom, empreinte)): Path<(String, String)>,
) -> Result<Response, Refus> {
    let dossier = Depot::de(s.store())
        .contenu(&nom, &empreinte)
        .ok_or_else(introuvable)?;
    let f = dossier.join("assets/icon.png");
    let octets = tokio::fs::read(f).await.map_err(|_| introuvable())?;
    Ok((
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CACHE_CONTROL, "private, max-age=86400"),
        ],
        octets,
    )
        .into_response())
}

/// `GET /api/projects/{id}/plugins`.
async fn du_projet(
    State(s): State<AppState>,
    Path(projet): Path<String>,
) -> Result<Json<Value>, Refus> {
    let room = s.room(&projet)?;
    let info = room.chat().project().ok_or_else(introuvable)?;
    let plugins = room.read(|doc| Depot::de(s.store()).du_projet(&info, doc));
    Ok(Json(json!({ "plugins": plugins })))
}

#[derive(Deserialize)]
struct DemandeRegler {
    empreinte: Option<String>,
    allume: bool,
}

async fn regler(
    State(s): State<AppState>,
    Path((projet, nom)): Path<(String, String)>,
    Json(d): Json<DemandeRegler>,
) -> Result<StatusCode, Refus> {
    ouvert(&*s.room(&projet)?)?;
    Depot::de(s.store())
        .regler(&projet, &nom, d.empreinte.as_deref(), d.allume)
        .map_err(refus)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn suivre(
    State(s): State<AppState>,
    Path((projet, nom)): Path<(String, String)>,
) -> Result<StatusCode, Refus> {
    ouvert(&*s.room(&projet)?)?;
    Depot::de(s.store()).suivre(&projet, &nom).map_err(refus)?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use futures_util::StreamExt;

    use super::*;

    #[test]
    fn a_site_does_not_send_us_back_to_this_computer() {
        let u = |t: &str| reqwest::Url::parse(t).unwrap();
        let (loin, ici) = (u("https://a.fr/x"), u("http://127.0.0.1:80/x"));
        for bon in [&loin, &ici, &u("http://localhost/x"), &u("http://[::1]/x")] {
            assert!(permise(bon), "{bon}");
        }
        for faux in ["http://a.fr/x", "ftp://localhost/x", "file:///x"] {
            assert!(!permise(&u(faux)), "{faux}");
        }
        assert!(suivie(&loin, &u("https://b.fr/")) && suivie(&ici, &loin) && suivie(&ici, &ici));
        assert!(!suivie(&loin, &ici));
        assert!(!suivie(&ici, &u("http://a.fr/")));
    }

    /// `/n` redirige `n` fois avant de donner dix octets, en deux morceaux.
    #[tokio::test]
    async fn a_download_stops_at_its_limits() {
        use axum::response::Redirect;
        let app = Router::new().route(
            "/{n}",
            get(|Path(n): Path<u32>| async move {
                if n > 0 {
                    return Redirect::to(&format!("/{}", n - 1)).into_response();
                }
                let morceaux = futures_util::stream::iter([5, 5])
                    .map(|n| Ok::<_, std::io::Error>(vec![b'x'; n]))
                    .then(|m| async {
                        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
                        m
                    });
                Body::from_stream(morceaux).into_response()
            }),
        );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let hote = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, app).await });
        let prendre = |n: u32, max: u64| async move {
            let url = reqwest::Url::parse(&format!("http://{hote}/{n}")).unwrap();
            let f = telecharger(url, tempfile::tempfile().unwrap(), max).await?;
            Ok::<_, String>(f.metadata().unwrap().len())
        };
        assert_eq!(prendre(0, 10).await, Ok(10));
        assert!(prendre(0, 9).await.unwrap_err().contains("trop gros"));
        assert!(prendre(0, 4).await.unwrap_err().contains("trop gros"));
        assert_eq!(prendre(10, 10).await, Ok(10));
        assert!(prendre(11, 10).await.unwrap_err().contains("303"));
    }
}
