//! Routes de la voix : dicter (voir `docs/voix.md`) et lire à voix haute
//! (voir `docs/lecture.md`).

use std::convert::Infallible;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::response::sse::{Event, KeepAlive, Sse};
use binome_store::Overrides;
use binome_voix::catalogue::Usage;
use binome_voix::gestionnaire::{ManagerError, Progress, Removed, State as EtatModele};
use binome_voix::synthese::{LectureError, Phrase};
use binome_voix::transcription::TranscribeError;
use binome_voix::{Prefs, Status, Transcript, VoiceError};
use futures_util::Stream;
use serde::Deserialize;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;

use crate::{ApiError, AppState};

/// Taille maximale d'un enregistrement envoyé.
pub const MAX_AUDIO_BYTES: usize = 64 * 1024 * 1024;

#[derive(Deserialize)]
pub struct ProjectQuery {
    projet: Option<String>,
}

impl AppState {
    /// Les réglages effectifs de la voix, pour un projet ou l'application.
    fn voice_prefs(&self, project: Option<&str>) -> Result<Prefs, ApiError> {
        let settings = self.store().settings()?;
        let overrides = match project {
            Some(id) => self.store().project(id)?.overrides,
            None => Overrides::default(),
        };
        let e = settings.effective(&overrides, None);
        Ok(Prefs {
            engine: e.voice_engine,
            model: e.voice_model,
            language: e.voice_language,
            auto_send: e.voice_auto_send,
            shortcut: settings.voice_shortcut,
            speech: e.speech,
            reply: e.voice_reply,
        })
    }
}

impl AppState {
    /// L'état de la voix avec les réglages de l'application.
    pub(crate) async fn voix_de_l_application(&self) -> Result<Status, ApiError> {
        let prefs = self.voice_prefs(None)?;
        Ok(self.voice().status(prefs).await)
    }
}

impl From<VoiceError> for ApiError {
    fn from(e: VoiceError) -> Self {
        let text = e.to_string();
        match e {
            VoiceError::NoModel => ApiError::Conflict(text),
            VoiceError::UnknownTool(_) => ApiError::NotFound(text),
            VoiceError::Tool(_) => ApiError::BadRequest(text),
            VoiceError::Transcribe(TranscribeError::Audio(_)) => ApiError::BadRequest(text),
            VoiceError::Transcribe(_) => ApiError::EngineDown(text),
        }
    }
}

impl From<LectureError> for ApiError {
    fn from(e: LectureError) -> Self {
        let text = e.to_string();
        match e {
            LectureError::SansVoix(_) => ApiError::Conflict(text),
            LectureError::Texte(_) => ApiError::BadRequest(text),
            LectureError::Moteur(_) => ApiError::EngineDown(text),
        }
    }
}

impl From<ManagerError> for ApiError {
    fn from(e: ManagerError) -> Self {
        ApiError::NotFound(e.to_string())
    }
}

pub async fn status(
    State(s): State<AppState>,
    Query(q): Query<ProjectQuery>,
) -> Result<Json<Status>, ApiError> {
    let prefs = s.voice_prefs(q.projet.as_deref())?;
    Ok(Json(s.voice().status(prefs).await))
}

pub async fn scan(State(s): State<AppState>) -> Json<Vec<binome_voix::outils::Tool>> {
    Json(s.voice().rescan().await)
}

/// Télécharge un modèle du catalogue, à la demande de l'humain.
pub async fn install(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let sens = s.voice().manager().spec(&id).map(|m| m.usage) == Some(Usage::Sens);
    let suivi = sens.then(|| s.voice().manager().subscribe());
    s.voice().manager().install(&id)?;
    if let Some(suivi) = suivi {
        s.modele_de_sens_change();
        tokio::spawn(suivre_le_modele_de_sens(s.clone(), id.clone(), suivi));
    }
    tracing::info!(modele = %id, "téléchargement demandé");
    Ok(StatusCode::ACCEPTED)
}

/// Dit aux index ouverts que le téléchargement du modèle de sens a fini.
async fn suivre_le_modele_de_sens(s: AppState, id: String, mut suivi: Receiver<Progress>) {
    while en_cours(&id, &suivi.recv().await) {}
    s.modele_de_sens_change();
}

/// Après cette annonce, le modèle `id` se télécharge-t-il encore ?
fn en_cours(id: &str, annonce: &Result<Progress, RecvError>) -> bool {
    match annonce {
        Ok(p) => p.id != id || p.state == EtatModele::Downloading,
        Err(e) => *e != RecvError::Closed,
    }
}

/// Annule le téléchargement en cours, sinon supprime le modèle.
pub async fn remove(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let removed = s.voice().manager().remove(&id)?;
    s.modele_de_sens_change();
    tracing::info!(modele = %id, annule = removed == Removed::Cancelled, "modèle retiré");
    Ok(StatusCode::NO_CONTENT)
}

/// Progression des téléchargements : ceux en cours, puis chaque changement.
pub async fn progress(
    State(s): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let manager = s.voice().manager().clone();
    let rx = manager.subscribe();
    let now: Vec<_> = manager.active();
    let first = futures_util::stream::iter(now);
    let next = futures_util::stream::unfold(rx, |mut rx| async move {
        loop {
            match rx.recv().await {
                Ok(p) => return Some((p, rx)),
                // Un client lent a raté des événements : les suivants suffisent.
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
            }
        }
    });
    let events = futures_util::StreamExt::map(futures_util::StreamExt::chain(first, next), |p| {
        Ok(Event::default().data(serde_json::to_string(&p).expect("progression en JSON")))
    });
    Sse::new(events).keep_alive(KeepAlive::default())
}

/// Transcrit un enregistrement WAV ; le texte revient sans être envoyé.
pub async fn transcribe(
    State(s): State<AppState>,
    Query(q): Query<ProjectQuery>,
    body: Bytes,
) -> Result<Json<Transcript>, ApiError> {
    let prefs = s.voice_prefs(q.projet.as_deref())?;
    let t = s.voice().transcribe(body.to_vec(), &prefs).await?;
    tracing::info!(
        modele = %t.model,
        duree = t.duration,
        calcul_ms = t.elapsed_ms,
        "transcription"
    );
    Ok(Json(t))
}

/// Démarre ou arrête l'enregistrement d'un outil de dictée du PC.
pub async fn toggle(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    s.voice().toggle(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Une phrase à lire (`POST /api/voix/lire`).
#[derive(Deserialize)]
pub struct ALire {
    projet: Option<String>,
    /// L'auteur du message : il peut avoir sa voix et sa vitesse.
    agent: Option<String>,
    texte: String,
    /// Une voix et une vitesse à essayer, avant de les choisir.
    voix: Option<String>,
    vitesse: Option<u32>,
}

/// Lit une phrase à voix haute : rend un WAV.
pub async fn lire(
    State(s): State<AppState>,
    Json(q): Json<ALire>,
) -> Result<impl IntoResponse, ApiError> {
    let settings = s.store().settings()?;
    let projet = q.projet.map(|id| s.store().project(&id)).transpose()?;
    // Un agent retiré depuis lit avec la voix du projet.
    let agent = projet
        .as_ref()
        .and_then(|p| p.agents.iter().find(|a| Some(&a.id) == q.agent.as_ref()));
    let remplaces = projet.as_ref().map(|p| &p.overrides);
    let e = settings.effective(
        remplaces.unwrap_or(&Overrides::default()),
        agent.map(|a| &a.overrides),
    );
    let vitesse = q.vitesse.unwrap_or(e.speech_speed);
    binome_store::settings::validate_speech_speed(vitesse).map_err(ApiError::BadRequest)?;
    let p = Phrase {
        texte: q.texte,
        voix: q.voix.unwrap_or(e.speech_voice),
        langue: e.speech_language,
        vitesse,
    };
    let son = s.voice().lire(&p).await?;
    Ok(([(header::CONTENT_TYPE, "audio/wav")], son))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_is_followed_until_its_own_end() {
        let dit = |id: &str, state| {
            Ok(Progress {
                id: id.into(),
                state,
                received: 0,
                total: 1,
                message: None,
            })
        };
        for (annonce, attendu) in [
            (dit("m", EtatModele::Downloading), true),
            (dit("m", EtatModele::Installed), false),
            (dit("m", EtatModele::Error), false),
            (dit("autre", EtatModele::Installed), true),
            (dit("autre", EtatModele::Downloading), true),
            (Err(RecvError::Lagged(3)), true),
            (Err(RecvError::Closed), false),
        ] {
            assert_eq!(en_cours("m", &annonce), attendu, "{annonce:?}");
        }
    }
}
