//! L'API des recettes pour l'interface (voir `docs/apercu.md`).

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use binome_core::recettes::{MONTRER, Recettes};
use serde::Deserialize;
use serde_json::{Value, json};

use super::mise_en_place::Commande;
use super::{apercu, outils};
use crate::acces::Associe;
use crate::cartes::api::Refus;
use crate::room::Room;
use crate::{ApiError, AppState};

fn refus(texte: String) -> Refus {
    Refus(StatusCode::CONFLICT, texte)
}

/// L'adresse sur le PC de l'aperçu de la recette `nom` ; `None` si l'origine des cartes
/// n'est pas démarrée.
pub(crate) fn adresse(s: &AppState, projet: &str, nom: &str) -> Option<String> {
    let port = s.origine().port()?;
    Some(apercu::adresse(
        &s.origine().billet_apercu(projet, nom, None),
        port,
    ))
}

fn tableau(s: &AppState, projet: &str, room: &Room, appareil: Option<Associe>) -> Value {
    let loin = appareil.map(|a| (a, s.acces().actif()));
    let lues = room.recettes();
    let absent = matches!(lues, Ok(None));
    let (recettes, erreur) = match lues {
        Ok(r) => (r.unwrap_or_default(), None),
        Err(e) => (Recettes::default(), Some(e)),
    };
    let adresses: serde_json::Map<String, Value> = recettes
        .recettes
        .iter()
        .filter(|(_, r)| r.serveur)
        .filter_map(|(nom, _)| {
            let adresse = match &loin {
                None => adresse(s, projet, nom)?,
                // À distance, un aperçu prend un port : seulement s'il sert.
                Some((appareil, actif)) => {
                    room.derniere_execution(nom)?;
                    let origine = s.origine();
                    let billet = origine.billet_apercu(projet, nom, Some(appareil.clone()));
                    actif.as_ref()?.adresse_apercu(projet, nom, &billet)?
                }
            };
            Some((nom.clone(), adresse.into()))
        })
        .collect();
    let proposees = absent
        .then(|| room.proposer_recettes().ok())
        .flatten()
        .filter(|p| !p.recettes.is_empty());
    // Rien ne dit encore comment montrer le projet : on cherche plus bas.
    let montre = |r: &std::collections::BTreeMap<_, _>| r.contains_key(MONTRER);
    let a_chercher = erreur.is_none()
        && !montre(&recettes.recettes)
        && !proposees.as_ref().is_some_and(|p| montre(&p.recettes));
    let applications = a_chercher
        .then(|| room.applications().ok())
        .flatten()
        .unwrap_or_default();
    json!({
        "recettes": recettes.recettes,
        "erreur": erreur,
        "applications": applications,
        "proposees": proposees.map(|p| p.recettes),
        "executions": room.executions(),
        "adresses": adresses,
    })
}

/// `GET …/recettes` : les recettes, ce qui tourne, et les adresses des
/// aperçus.
pub(crate) async fn lister(
    State(s): State<AppState>,
    Path(projet): Path<String>,
    appareil: Option<Extension<Associe>>,
) -> Result<Json<Value>, ApiError> {
    let room = s.room(&projet)?;
    Ok(Json(tableau(
        &s,
        &projet,
        &room,
        appareil.map(|Extension(a)| a),
    )))
}

#[derive(Deserialize)]
pub(crate) struct Proposition {
    /// Le sous-dossier de l'application à montrer ; absent : tout ce que
    /// Binome propose pour le projet.
    dossier: Option<String>,
}

/// `POST …/recettes/proposer` : écrit les recettes proposées.
pub(crate) async fn proposer(
    State(s): State<AppState>,
    Path(projet): Path<String>,
    Json(p): Json<Proposition>,
) -> Result<StatusCode, Refus> {
    let room = s.room(&projet)?;
    match p.dossier {
        None => room.ecrire_recettes_proposees(),
        Some(d) => room.montrer_dossier(&d),
    }
    .map_err(refus)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `PUT …/recettes/{nom}` : la commande que l'humain donne pour montrer son
/// application.
pub(crate) async fn definir(
    State(s): State<AppState>,
    Path((projet, nom)): Path<(String, String)>,
    Json(c): Json<Commande>,
) -> Result<StatusCode, Refus> {
    s.room(&projet)?.definir_recette(&nom, c).map_err(refus)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(crate) struct CaptureQuery {
    taille: String,
}

/// `POST …/recettes/{nom}/capture?taille=` : l'image de l'aperçu, que
/// l'humain joint à son avis.
pub(crate) async fn capture(
    State(s): State<AppState>,
    Path((projet, nom)): Path<(String, String)>,
    Query(q): Query<CaptureQuery>,
) -> Result<impl IntoResponse, Refus> {
    let room = s.room(&projet)?;
    let photo = outils::photographier(&s, &room, &nom, "/", &q.taille, outils::POSE)
        .await
        .map_err(refus)?;
    Ok(([(header::CONTENT_TYPE, "image/png")], photo.capture.png))
}

/// `POST …/recettes/{nom}/lancer` : l'humain lance une recette.
pub(crate) async fn lancer(
    State(s): State<AppState>,
    Path((projet, nom)): Path<(String, String)>,
) -> Result<StatusCode, Refus> {
    let room = s.room(&projet)?;
    room.lancer_recette(&nom, None).map_err(refus)?;
    Ok(StatusCode::ACCEPTED)
}

/// `POST …/recettes/{nom}/arreter`.
pub(crate) async fn arreter(
    State(s): State<AppState>,
    Path((projet, nom)): Path<(String, String)>,
) -> Result<StatusCode, Refus> {
    s.room(&projet)?.arreter_recette(&nom);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(crate) struct JournalQuery {
    filtre: Option<String>,
}

/// `GET …/recettes/{nom}/journal` : la fin du journal de sa dernière
/// exécution.
pub(crate) async fn journal(
    State(s): State<AppState>,
    Path((projet, nom)): Path<(String, String)>,
    Query(q): Query<JournalQuery>,
) -> Result<String, Refus> {
    let room = s.room(&projet)?;
    let e = room.derniere_execution(&nom).ok_or_else(|| {
        Refus(
            StatusCode::NOT_FOUND,
            format!("« {nom} » n'a pas encore été lancée."),
        )
    })?;
    Ok(outils::extrait(&e.journal(), q.filtre.as_deref(), 2000))
}
