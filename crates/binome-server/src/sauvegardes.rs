//! Les sauvegardes des projets : l'API, et le planificateur qui les fait tout
//! seul. Le travail est dans `binome_store::sauvegardes` ; règles dans
//! `docs/sauvegardes.md`.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use binome_langue::tr;
use binome_store::sauvegardes::{Depot, Options, Raison, Sauvegarde};
use binome_store::{ProjectInfo, Settings, StoreError};
use serde::Serialize;
use time::OffsetDateTime;

use crate::{ApiError, AppState};

/// Le planificateur regarde toutes les dix minutes ce qui est dû.
pub(crate) const PERIODE: Duration = Duration::from_secs(600);

#[derive(Default)]
pub(crate) struct Suivi {
    /// Une sauvegarde ou une restauration à la fois : le PC reste fluide, et
    /// deux copies ne se marchent pas dessus.
    travail: Mutex<()>,
    /// Par projet, le dernier passage qui n'a rien trouvé de nouveau.
    passages: Mutex<HashMap<String, OffsetDateTime>>,
    /// Par projet, pourquoi la dernière sauvegarde automatique a échoué.
    erreurs: Mutex<BTreeMap<String, String>>,
}

impl AppState {
    /// Le dossier des sauvegardes : celui des réglages, sinon
    /// `~/Binome/sauvegardes`, sinon à côté des projets.
    pub(crate) fn dossier_sauvegardes(&self, settings: &Settings) -> PathBuf {
        dossier(settings, self.store(), self.agents())
    }

    fn depot(&self) -> Result<(Settings, Depot), StoreError> {
        let settings = self.store().settings()?;
        let depot = Depot::new(self.dossier_sauvegardes(&settings));
        Ok((settings, depot))
    }

    /// Amène un projet au format actuel avant de l'ouvrir.
    pub(crate) fn convertir(&self, id: &str) -> Result<(), StoreError> {
        let (_, depot) = self.depot()?;
        if self.store().convertir(id, &depot)? {
            tracing::info!(projet = %id, "projet converti au format actuel, sauvegardé avant");
        }
        Ok(())
    }

    fn sauvegarder(
        &self,
        info: &ProjectInfo,
        raison: Raison,
        maintenant: OffsetDateTime,
    ) -> Result<Option<Sauvegarde>, StoreError> {
        let (settings, depot) = self.depot()?;
        self.flush_all();
        let effectif = settings.effective(&info.overrides, None);
        let options = Options {
            fichiers: effectif.backup_files,
            exclus: settings.backup_exclude.clone(),
        };
        let faite = self
            .store()
            .sauvegarder(&depot, &info.id, raison, &options, maintenant)?;
        depot.tourner(&info.id, settings.backup_days, settings.backup_weeks)?;
        Ok(faite)
    }

    /// Fait les sauvegardes automatiques dues à `maintenant`. Une erreur est
    /// gardée pour l'interface ; le passage suivant réessaie.
    pub fn sauvegardes_dues(&self, maintenant: OffsetDateTime) {
        let suivi = self.sauvegardes();
        let _travail = suivi.travail.lock().unwrap();
        let (Ok((settings, depot)), Ok(projets)) = (self.depot(), self.store().list_projects())
        else {
            tracing::error!("sauvegardes automatiques : réglages ou projets illisibles");
            return;
        };
        for info in projets {
            let heures = settings.effective(&info.overrides, None).backup_every;
            let passage = suivi.passages.lock().unwrap().get(&info.id).copied();
            let derniere = depot
                .lister(&info.id)
                .iter()
                .filter(|s| s.raison == Raison::Automatique)
                .filter_map(|s| s.date())
                .chain(passage)
                .max();
            let du =
                derniere.is_none_or(|d| maintenant - d >= time::Duration::hours(i64::from(heures)));
            if heures == 0 || !du {
                continue;
            }
            match self.sauvegarder(&info, Raison::Automatique, maintenant) {
                Ok(_) => {
                    suivi.erreurs.lock().unwrap().remove(&info.id);
                    let mut passages = suivi.passages.lock().unwrap();
                    passages.insert(info.id, maintenant);
                }
                Err(e) => {
                    tracing::error!(projet = %info.id, "sauvegarde automatique impossible : {e}");
                    suivi.erreurs.lock().unwrap().insert(info.id, e.to_string());
                }
            }
        }
    }

    /// Retire les sauvegardes automatiques d'un projet, sauf la dernière.
    pub(crate) fn retirer_anciennes(&self, id: &str) -> Result<(), StoreError> {
        let _travail = self.sauvegardes().travail.lock().unwrap();
        let (_, depot) = self.depot()?;
        for s in depot.anciennes(id) {
            depot.supprimer(id, &s.nom)?;
        }
        Ok(())
    }

    /// Lance le planificateur : un passage par `periode`, le premier après
    /// une période (le lancement reste rapide).
    pub fn planifier_sauvegardes(&self, periode: Duration) {
        let s = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(periode).await;
                let s = s.clone();
                let passage = move || s.sauvegardes_dues(OffsetDateTime::now_utc());
                let _ = tokio::task::spawn_blocking(passage).await;
            }
        });
    }

    /// Remplace un projet par une sauvegarde. Son état actuel est sauvegardé
    /// d'abord, et mis à la corbeille.
    fn restaurer(&self, id: &str, nom: &str) -> Result<ProjectInfo, StoreError> {
        let suivi = self.sauvegardes();
        let _travail = suivi.travail.lock().unwrap();
        let (_, depot) = self.depot()?;
        let prete = self.store().preparer_restauration(&depot, id, nom)?;
        if let Ok(info) = self.store().project(id)
            && let Err(e) =
                self.sauvegarder(&info, Raison::AvantRestauration, OffsetDateTime::now_utc())
        {
            // C'est souvent parce qu'il est abîmé qu'on le restaure : il
            // reste 30 jours dans la corbeille.
            tracing::warn!(projet = %id, "projet non sauvegardé avant sa restauration : {e}");
        }
        // Personne ne rouvre le projet pendant qu'il change de place.
        let mut rooms = self.inner.rooms.lock().unwrap();
        if let Some(room) = rooms.remove(id) {
            room.close(tr!("projet restauré depuis une sauvegarde"));
        }
        prete.poser()
    }
}

pub(crate) fn dossier(
    settings: &Settings,
    store: &binome_store::Store,
    agents: &binome_agents::Agents,
) -> PathBuf {
    match (&settings.backup_dir, agents.home()) {
        (Some(dossier), _) => PathBuf::from(dossier),
        (None, Some(home)) => home.join("Binome").join("sauvegardes"),
        (None, None) => store.root().join(".sauvegardes"),
    }
}

/// Une erreur dite à l'humain, avec son message.
fn dite(e: StoreError) -> ApiError {
    match e {
        StoreError::Abimee(_) | StoreError::Io(_) => ApiError::Conflict(e.to_string()),
        e => e.into(),
    }
}

/// Exécute un travail sur les fichiers hors des tâches du serveur.
async fn a_part<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, StoreError> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| ApiError::Internal(e.into()))?
        .map_err(dite)
}

/// Les sauvegardes d'un projet, pour l'interface.
#[derive(Serialize)]
pub(crate) struct Projet {
    id: String,
    nom: String,
    /// Faux : supprimé, une restauration le ramène.
    existe: bool,
    sauvegardes: Vec<Sauvegarde>,
    erreur: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct Liste {
    dossier: PathBuf,
    projets: Vec<Projet>,
}

/// `GET /api/sauvegardes` : tous les projets, puis ceux qui n'existent plus.
pub(crate) async fn lister(State(s): State<AppState>) -> Result<Json<Liste>, ApiError> {
    a_part(move || {
        let (_, depot) = s.depot()?;
        let mut projets: Vec<(String, String, bool)> = s
            .store()
            .list_projects()?
            .into_iter()
            .map(|p| (p.id, p.name, true))
            .collect();
        for id in depot.projets() {
            if !projets.iter().any(|(connu, ..)| *connu == id) {
                projets.push((id, String::new(), false));
            }
        }
        let projets = projets
            .into_iter()
            .map(|(id, nom, existe)| {
                let sauvegardes = depot.lister(&id);
                Projet {
                    nom: match sauvegardes.first() {
                        Some(derniere) if !existe => derniere.projet.clone(),
                        _ => nom,
                    },
                    existe,
                    erreur: s.sauvegardes().erreurs.lock().unwrap().get(&id).cloned(),
                    sauvegardes,
                    id,
                }
            })
            .collect();
        Ok(Liste {
            dossier: depot.dossier().to_path_buf(),
            projets,
        })
    })
    .await
    .map(Json)
}

/// `POST /api/projects/{id}/sauvegardes` : sauvegarde maintenant.
pub(crate) async fn faire(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<Option<Sauvegarde>>), ApiError> {
    a_part(move || {
        let suivi = s.sauvegardes();
        let _travail = suivi.travail.lock().unwrap();
        let info = s.store().project(&id)?;
        s.sauvegarder(&info, Raison::Manuelle, OffsetDateTime::now_utc())
    })
    .await
    .map(|s| (StatusCode::CREATED, Json(s)))
}

/// `POST /api/sauvegardes/{id}/{nom}/restaurer`.
pub(crate) async fn restaurer(
    State(s): State<AppState>,
    Path((id, nom)): Path<(String, String)>,
) -> Result<Json<ProjectInfo>, ApiError> {
    a_part(move || {
        let info = s.restaurer(&id, &nom)?;
        tracing::info!(projet = %id, sauvegarde = %nom, "projet restauré");
        Ok(info)
    })
    .await
    .map(Json)
}

/// `DELETE /api/sauvegardes/{id}/{nom}`.
pub(crate) async fn supprimer(
    State(s): State<AppState>,
    Path((id, nom)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    a_part(move || s.depot()?.1.supprimer(&id, &nom)).await?;
    Ok(StatusCode::NO_CONTENT)
}
