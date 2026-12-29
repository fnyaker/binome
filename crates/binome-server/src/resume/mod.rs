//! Le résumé d'un projet et le centre de notifications (voir
//! `docs/notifications.md`) : ce qui attend l'humain, ce qui a échoué, ce qui
//! a changé et des chiffres. Calculé sans modèle, à partir de ce que Binome
//! garde déjà ; les textes ne citent ni message, ni commande, ni code.

pub(crate) mod regles;

use axum::extract::{Extension, Path, Query, State};
use axum::routing::get;
use axum::{Json, Router};
use binome_core::cartes::{self, CardNetwork, Reseau};
use binome_core::ops;
use binome_langue::tr;
use binome_store::bilan::{Ecritures, Fini};
use binome_store::conso::Portee;
use binome_store::versions::{MAX_VERSIONS, Version};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::acces::Associe;
use crate::code::api::sur;
use crate::room::Room;
use crate::{ApiError, AppState};
use regles::{Faits, Ligne, Stats};

/// Autant d'exécutions de flux relues, au plus.
const FLUX_LUS: u32 = 500;
/// Le centre de notifications garde les échecs aussi longtemps.
pub(crate) const GARDE: time::Duration = time::Duration::hours(24);

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/projects/{id}/resume", get(resume))
        .route("/api/notifications", get(notifications))
}

#[derive(Debug, Serialize)]
pub(crate) struct Resume {
    projet: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    depuis: Option<String>,
    attentes: Vec<Ligne>,
    echecs: Vec<Ligne>,
    changements: Vec<Ligne>,
    stats: Stats,
}

#[derive(Debug, Serialize)]
struct DuProjet {
    id: String,
    nom: String,
    attentes: Vec<Ligne>,
    echecs: Vec<Ligne>,
}

#[derive(Deserialize)]
struct Demande {
    /// RFC 3339 ; absent : depuis le début.
    depuis: Option<String>,
    /// L'id et le nom de qui demande : ses gestes ne lui apprennent rien.
    #[serde(default)]
    moi: String,
    #[serde(default)]
    nom: String,
}

fn ecrire(quand: OffsetDateTime) -> String {
    quand
        .to_offset(time::UtcOffset::UTC)
        .format(&Rfc3339)
        .unwrap_or_default()
}

/// Ce qu'un projet a à dire, son code à part.
pub(crate) fn faits(room: &Room, depuis: OffsetDateTime) -> anyhow::Result<Faits> {
    let chat = room.chat();
    let texte = ecrire(depuis);
    let (finis, ecritures): (Vec<Fini>, Vec<Ecritures>) = {
        let j = room.journal();
        (j.finis_depuis(&texte)?, j.ecritures_depuis(&texte)?)
    };
    let defaut = chat
        .effective_project()
        .map_or(CardNetwork::Ask, |e| e.card_network);
    let toutes = room.read(|doc| {
        let canevas = ops::canvases(doc).into_iter();
        canevas
            .flat_map(|(id, _, _)| ops::elements_of(doc, &id))
            .filter_map(|id| cartes::lire(doc, &id).ok())
            .collect::<Vec<_>>()
    });
    let cartes = toutes
        .iter()
        .map(|c| regles::CarteVue {
            id: c.element.id.clone(),
            titre: c.element.text.clone(),
            reseau: matches!(room.reseau(c, defaut), Reseau::Demande(_)),
            erreurs: room.cartes.erreurs(&c.element.id).len(),
        })
        .collect();
    Ok(Faits {
        masque: chat.masque(),
        depuis,
        demandes: chat.en_attente(),
        agents: chat.etats_agents(),
        finis,
        ecritures,
        montrees: room.montrees(),
        recits: room.recits_flux(None, FLUX_LUS),
        fiches: room.fiches_flux(),
        cartes,
        versions: Vec::new(),
        copies: Vec::new(),
    })
}

async fn resume(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<Demande>,
) -> Result<Json<Resume>, ApiError> {
    let depuis = q
        .depuis
        .as_deref()
        .map(|d| OffsetDateTime::parse(d, &Rfc3339))
        .transpose()
        .map_err(|_| ApiError::BadRequest(tr!("Cette date ne se lit pas.").into()))?;
    let room = s.room_prete(&id).await?;
    let mut f =
        faits(&room, depuis.unwrap_or(OffsetDateTime::UNIX_EPOCH)).map_err(ApiError::Internal)?;
    // Un dossier de travail disparu ne cache pas le reste.
    let code = sur(&room, |c| {
        Ok((c.versions(None, None, MAX_VERSIONS)?, c.copies()?))
    });
    if let Ok((versions, copies)) = code.await {
        let nouvelle = |v: &Version| regles::apres(&v.quand, f.depuis);
        f.versions = versions.into_iter().filter(nouvelle).collect();
        f.copies = copies;
    }
    let depenses = s.store().conso()?.lignes(Portee::Projet(&id), depuis)?;
    let projet = s.store().project(&id)?;
    Ok(Json(Resume {
        projet: projet.name,
        depuis: depuis.map(ecrire),
        attentes: regles::attentes(&f),
        echecs: regles::echecs(&f),
        changements: regles::changements(&f, &q.moi, &q.nom),
        stats: regles::stats(&f, &depenses),
    }))
}

/// L'identifiant de Binome lui-même dans le centre ; aucun projet n'a celui-ci
/// (les leurs sont en hexadécimal).
const APPLICATION: &str = "binome";

#[derive(Deserialize)]
struct Regard {
    /// L'humain regarde-t-il la page ? Son appareil ne sonne pas alors.
    regarde: Option<bool>,
}

/// Les projets ouverts dans le moteur : les autres n'ont aucun agent au travail.
async fn notifications(
    State(s): State<AppState>,
    de: Option<Extension<Associe>>,
    Query(r): Query<Regard>,
) -> Result<Json<Vec<DuProjet>>, ApiError> {
    if let Some(regarde) = r.regarde {
        let de = de.map(|Extension(a)| a);
        s.sonnerie().noter_regard(de.as_ref(), regarde);
    }
    let depuis = OffsetDateTime::now_utc() - GARDE;
    let mut tous = Vec::new();
    for room in s.rooms() {
        // Supprimé à l'instant : rien à en dire.
        let Ok(projet) = s.store().project(&room.id) else {
            continue;
        };
        room.chat().ensure_masque().await;
        let f = faits(&room, depuis).map_err(ApiError::Internal)?;
        tous.push(DuProjet {
            id: projet.id,
            nom: projet.name,
            attentes: regles::attentes(&f),
            echecs: regles::echecs(&f),
        });
    }
    tous.sort_by(|a, b| (&a.nom, &a.id).cmp(&(&b.nom, &b.id)));
    // Ce qui regarde Binome lui-même vient après les projets.
    let attentes = s.nouvelles_versions().await;
    if !attentes.is_empty() {
        tous.push(DuProjet {
            id: APPLICATION.into(),
            nom: "Binome".into(),
            attentes,
            echecs: Vec::new(),
        });
    }
    Ok(Json(tous))
}
