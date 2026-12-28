//! Les routes de l'accès distant : réglages, code et liste des appareils
//! (sur le PC seulement), et l'association (depuis l'appareil).

use axum::extract::{Extension, Path, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::{Json, http::HeaderMap};
use binome_store::acces::{AccesDistant, Appareil, Mode};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Provenance, VIE_CODE, certificat, maintenant, privees, tailscale};
use crate::{ApiError, AppState, random_token};

/// Ce que l'interface montre d'un appareil : jamais son empreinte.
fn vue(a: &Appareil) -> Value {
    json!({
        "id": a.id, "nom": a.nom, "personne": a.personne, "associeLe": a.associe_le,
        "vuLe": a.vu_le, "reglages": a.reglages, "terminal": a.terminal,
    })
}

async fn etat(s: &AppState) -> Result<Json<Value>, ApiError> {
    let reglages = s.store().settings()?.remote;
    let ports = s.ports_acces(&reglages);
    let outil = tailscale::trouver(&s.agents().search_dirs());
    let nom = match &outil {
        Some(o) => tailscale::nom(o).await,
        None => None,
    };
    let appareils = s.acces().appareils();
    let cartes_reseau = if_addrs::get_if_addrs().unwrap_or_default();
    let erreur = s.acces().erreur.lock().unwrap().clone();
    Ok(Json(json!({
        "adresse": s.acces().actif().map(|a| a.origine()),
        "erreur": erreur.or_else(|| appareils.as_ref().err().cloned()),
        "appareils": appareils.unwrap_or_default().iter().map(vue).collect::<Vec<_>>(),
        "adresses": privees(cartes_reseau.iter().map(|c| c.ip())),
        "tailscale": {
            "installe": outil.is_some(),
            "nom": nom,
            "commandes": ports.map(|p| tailscale::commandes(&p)).unwrap_or_default(),
        },
        "reglages": reglages,
    })))
}

/// `GET /api/acces`.
pub(crate) async fn lire(State(s): State<AppState>) -> Result<Json<Value>, ApiError> {
    etat(&s).await
}

/// `PUT /api/acces` : enregistre les réglages, puis ouvre ou ferme l'accès.
/// En mode Tailscale, Binome publie lui-même ses ports. Un réglage à la fois :
/// le dernier demandé l'emporte.
pub(crate) async fn regler(
    State(s): State<AppState>,
    Json(voulu): Json<AccesDistant>,
) -> Result<Json<Value>, ApiError> {
    let voulu = voulu.valider().map_err(ApiError::BadRequest)?;
    if !voulu.actif {
        // Sans attendre un réglage en cours, que Tailscale peut retenir.
        s.acces().fermer();
    }
    let seul = s.acces().reglage.lock().await;
    let avant = s.store().settings()?.remote;
    let par_tailscale = |r: &AccesDistant| r.actif && r.mode == Mode::Tailscale;
    let outil = tailscale::trouver(&s.agents().search_dirs());
    let anciens = s.ports_acces(&avant).unwrap_or_default();
    let nouveaux = s.ports_acces(&voulu).map_err(ApiError::Conflict)?;
    if par_tailscale(&voulu) {
        let outil = outil
            .as_ref()
            .ok_or_else(|| ApiError::Conflict("Tailscale n'est pas installé sur ce PC.".into()))?;
        tailscale::publier(outil, &nouveaux)
            .await
            .map_err(ApiError::Conflict)?;
    }
    // Avant de retirer les ports, ce qui peut être long aussi.
    let mut settings = s.store().settings()?;
    settings.remote = voulu.clone();
    s.store().save_settings(&settings)?;
    s.acces().fermer();
    let mut echec = None;
    if let (true, Some(outil)) = (par_tailscale(&avant), &outil) {
        let finis: Vec<u16> = anciens
            .into_iter()
            .filter(|p| !par_tailscale(&voulu) || !nouveaux.contains(p))
            .collect();
        echec = tailscale::retirer(outil, &finis).await.err();
    }
    s.appliquer_reglages().await;
    if let Some(e) = echec {
        // Fermé pour Binome, qui refuse tout ; Tailscale garde un relais inutile.
        s.acces().erreur.lock().unwrap().get_or_insert(e);
    }
    drop(seul);
    etat(&s).await
}

/// `POST /api/acces/code` : un code à usage unique et son QR.
pub(crate) async fn code(State(s): State<AppState>) -> Result<Json<Value>, ApiError> {
    let actif = s
        .acces()
        .actif()
        .ok_or_else(|| ApiError::Conflict("L'accès distant est fermé.".into()))?;
    let code = s.acces().demander_code();
    let url = format!("{}/#associer={code}", actif.origine());
    let qr = qrcode::QrCode::new(&url)
        .map_err(|e| ApiError::Internal(e.into()))?
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(240, 240)
        .build();
    Ok(Json(json!({
        "code": code, "url": url, "qr": qr, "secondes": VIE_CODE.as_secs(),
    })))
}

#[derive(Deserialize)]
pub(crate) struct Association {
    code: String,
    #[serde(default)]
    nom: String,
    #[serde(default)]
    personne: String,
}

/// `POST /api/associer`, sans jeton : échange un code contre celui de
/// l'appareil, rendu cette seule fois.
pub(crate) async fn associer(
    State(s): State<AppState>,
    Extension(provenance): Extension<Provenance>,
    Json(corps): Json<Association>,
) -> Result<Json<Value>, ApiError> {
    if provenance == Provenance::Local {
        return Err(ApiError::BadRequest(
            "Ce PC n'a pas besoin d'être associé.".into(),
        ));
    }
    if !s.acces().accepter(&corps.code) {
        return Err(ApiError::BadRequest(
            "Ce code n'est pas ou plus valable. Demandes-en un autre sur le PC.".into(),
        ));
    }
    let jeton = random_token();
    let a = Appareil::nouveau(&binome_core::new_id(), &corps.nom, &jeton, &maintenant())
        .a(&corps.personne);
    tracing::info!(appareil = %a.nom, "appareil associé");
    let reponse = json!({ "jeton": jeton, "nom": a.nom });
    s.acces()
        .changer(s.store(), |l| l.push(a))
        .map_err(ApiError::Unavailable)?;
    Ok(Json(reponse))
}

#[derive(Deserialize)]
pub(crate) struct Changement {
    reglages: Option<bool>,
    terminal: Option<bool>,
}

/// `PUT /api/acces/appareils/{id}` : permet ou non de changer les réglages,
/// d'ouvrir un terminal. Ce qui n'est pas dit reste.
pub(crate) async fn permettre(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(voulu): Json<Changement>,
) -> Result<Json<Value>, ApiError> {
    let trouve = s.acces().changer(s.store(), |l| {
        l.iter_mut().find(|a| a.id == id).map(|a| {
            a.reglages = voulu.reglages.unwrap_or(a.reglages);
            a.terminal = voulu.terminal.unwrap_or(a.terminal);
        })
    });
    trouve
        .map_err(ApiError::Unavailable)?
        .ok_or(ApiError::NotFound(id.clone()))?;
    if voulu.terminal == Some(false) {
        // Ses connexions se rouvrent, sauf ses terminaux.
        let _ = s.acces().coupures.send(Some(id));
    }
    etat(&s).await
}

/// `DELETE /api/acces/appareils/{id}` : son jeton ne vaut plus rien, et ses
/// connexions se ferment.
pub(crate) async fn revoquer(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    s.acces()
        .changer(s.store(), |l| l.retain(|a| a.id != id))
        .map_err(ApiError::Unavailable)?;
    let _ = s.acces().coupures.send(Some(id.clone()));
    s.sonnerie().oublier_appareil(&id)?;
    etat(&s).await
}

/// `GET /certificat-binome.crt`, sans jeton : l'autorité à installer sur
/// l'appareil (elle est publique, sa clé non).
pub(crate) async fn certificat(State(s): State<AppState>) -> impl IntoResponse {
    let mut h = HeaderMap::new();
    match std::fs::read(certificat::fichier(s.store().root())) {
        Ok(der) => {
            let mime = header::HeaderValue::from_static("application/x-x509-ca-cert");
            h.insert(header::CONTENT_TYPE, mime);
            (StatusCode::OK, h, der)
        }
        Err(_) => (StatusCode::NOT_FOUND, h, Vec::new()),
    }
}
