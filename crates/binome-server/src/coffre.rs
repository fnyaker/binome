//! Coffre de secrets du moteur : le trousseau (celui du système, ou un faux
//! en test) et les routes `/api/secrets`. Les noms sont dans les réglages,
//! les valeurs dans le trousseau, et l'API ne rend jamais une valeur (voir
//! `docs/securite.md`).

use std::sync::{Arc, RwLock};

use axum::Json;
use axum::extract::{Query, State};
use binome_langue::tr;
use binome_store::coffre::{self, SecretRef, Source, Trousseau};
use serde::{Deserialize, Serialize};

use crate::entretien::journal::Journal;
use crate::{ApiError, AppState};

/// Le trousseau des secrets, remplaçable (tests, `BINOME_TROUSSEAU=memoire`).
pub struct Coffre {
    vault: RwLock<Arc<dyn Trousseau>>,
    /// Le journal technique, qui n'écrit aucune valeur lue ici.
    journal: std::sync::OnceLock<Arc<Journal>>,
}

impl Coffre {
    pub fn new(vault: Arc<dyn Trousseau>) -> Self {
        Self {
            vault: RwLock::new(vault),
            journal: Default::default(),
        }
    }

    pub fn set(&self, vault: Arc<dyn Trousseau>) {
        *self.vault.write().unwrap() = vault;
    }

    pub(crate) fn noter_dans(&self, journal: Arc<Journal>) {
        let _ = self.journal.set(journal);
    }

    pub(crate) fn journal(&self) -> Option<Arc<Journal>> {
        self.journal.get().cloned()
    }

    fn vault(&self) -> Arc<dyn Trousseau> {
        Arc::clone(&self.vault.read().unwrap())
    }

    /// Lance une opération du trousseau hors des tâches asynchrones : le
    /// Secret Service se parle par D-Bus, en bloquant.
    pub(crate) async fn run<T: Send + 'static>(
        &self,
        op: impl FnOnce(&dyn Trousseau) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let vault = self.vault();
        tokio::task::spawn_blocking(move || op(vault.as_ref()))
            .await
            .map_err(|e| e.to_string())?
    }

    /// Une valeur du trousseau, s'il en garde une sous cette clé ; le journal
    /// technique ne l'écrira pas.
    pub(crate) async fn valeur(&self, cle: String) -> Result<Option<String>, String> {
        let nom = cle.clone();
        let valeur = self.run(move |v| v.read(&cle)).await?;
        if let (Some(j), Some(v)) = (self.journal.get(), &valeur) {
            j.cacher(&[(nom, v.clone())]);
        }
        Ok(valeur)
    }

    /// Range une valeur sous cette clé ; `None` : la retire.
    pub(crate) async fn ranger(&self, cle: String, valeur: Option<String>) -> Result<(), String> {
        self.run(move |v| match &valeur {
            Some(x) => v.write(&cle, x),
            None => v.remove(&cle),
        })
        .await
    }

    /// Les valeurs des secrets `sources` (voir [`coffre::resolve`]). Sans
    /// secret, le trousseau n'est pas ouvert.
    pub async fn values(&self, sources: Vec<Source>) -> Result<Vec<(String, String)>, String> {
        if sources.is_empty() {
            return Ok(Vec::new());
        }
        let valeurs = self.run(move |v| coffre::resolve(v, &sources)).await?;
        if let Some(j) = self.journal.get() {
            j.cacher(&valeurs);
        }
        Ok(valeurs)
    }
}

impl AppState {
    /// Efface les projets supprimés il y a plus de 30 jours, et les valeurs de
    /// leurs secrets avec eux. Si le trousseau ne répond pas, le projet reste
    /// jusqu'à la fois suivante.
    pub async fn vider_corbeille(&self) {
        let s = self.clone();
        let vide = self.coffre().run(move |vault| {
            let retirer = |cles: &[String]| {
                cles.iter()
                    .try_for_each(|cle| vault.remove(cle))
                    .inspect_err(|e| {
                        tracing::warn!(
                            "projet gardé dans la corbeille, trousseau indisponible : {e}"
                        );
                    })
            };
            s.store()
                .purge_trash(time::Duration::days(30), retirer)
                .map_err(|e| e.to_string())
        });
        match vide.await {
            Ok(0) => {}
            Ok(n) => tracing::info!(projets = n, "corbeille vidée"),
            Err(e) => tracing::warn!("corbeille : {e}"),
        }
    }
}

impl AppState {
    /// Efface tout de suite un projet de la corbeille, et les valeurs de ses
    /// secrets avant lui.
    pub(crate) async fn jeter(&self, dossier: &str) -> Result<(), String> {
        let (s, dossier) = (self.clone(), dossier.to_string());
        let jeter = move |vault: &dyn Trousseau| {
            let retirer = |cles: &[String]| {
                let mut cles = cles.iter();
                cles.try_for_each(|cle| vault.remove(cle)).map_err(|e| {
                    tr!("Le trousseau ne répond pas, le projet reste avec ses secrets : {e}")
                })
            };
            s.store().jeter(&dossier, retirer)
        };
        self.coffre().run(jeter).await
    }
}

/// Un secret tel que l'interface le voit : jamais sa valeur.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SecretView {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    agents: Option<Vec<String>>,
    has_value: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct SecretsView {
    app: Vec<SecretView>,
    project: Vec<SecretView>,
}

#[derive(Deserialize)]
pub(crate) struct SecretQuery {
    project: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct SecretBody {
    project: Option<String>,
    name: String,
    /// Absente ou vide : la valeur ne change pas.
    #[serde(default)]
    value: Option<String>,
    #[serde(default)]
    agents: Option<Vec<String>>,
}

#[derive(Deserialize)]
pub(crate) struct SecretName {
    project: Option<String>,
    name: String,
}

/// Les secrets d'un niveau, avec pour chacun s'il a une valeur.
async fn views(
    s: &AppState,
    list: Vec<SecretRef>,
    project: Option<String>,
) -> Result<Vec<SecretView>, ApiError> {
    let keys: Vec<String> = list
        .iter()
        .map(|r| coffre::key(project.as_deref(), &r.name))
        .collect();
    let present = s
        .coffre()
        .run(move |v| {
            keys.iter()
                .map(|k| v.read(k).map(|o| o.is_some()))
                .collect::<Result<Vec<bool>, String>>()
        })
        .await
        .map_err(vault_error)?;
    Ok(list
        .into_iter()
        .zip(present)
        .map(|(r, has_value)| SecretView {
            name: r.name,
            agents: r.agents,
            has_value,
        })
        .collect())
}

/// Les secrets de l'application, et ceux du projet s'il est donné.
async fn view(s: &AppState, project: Option<String>) -> Result<Json<SecretsView>, ApiError> {
    let app = views(s, s.store().settings()?.secrets, None).await?;
    let project = match project {
        Some(id) => {
            let list = s.store().project(&id)?.secrets;
            views(s, list, Some(id)).await?
        }
        None => Vec::new(),
    };
    Ok(Json(SecretsView { app, project }))
}

fn vault_error(e: String) -> ApiError {
    ApiError::Unavailable(e)
}

/// `GET /api/secrets?project=` : les noms, jamais les valeurs.
pub(crate) async fn list(
    State(s): State<AppState>,
    Query(q): Query<SecretQuery>,
) -> Result<Json<SecretsView>, ApiError> {
    view(&s, q.project).await
}

/// Ajoute ou remplace un secret dans `list` ; ses agents sont remplacés.
fn upsert(list: &mut Vec<SecretRef>, name: &str, agents: Option<Vec<String>>) {
    match list.iter_mut().find(|r| r.name == name) {
        Some(r) => r.agents = agents,
        None => list.push(SecretRef {
            name: name.to_string(),
            agents,
        }),
    }
}

/// `PUT /api/secrets` : déclare un secret (de l'application, ou du projet
/// donné) et range sa valeur dans le trousseau.
pub(crate) async fn put(
    State(s): State<AppState>,
    Json(body): Json<SecretBody>,
) -> Result<Json<SecretsView>, ApiError> {
    coffre::validate_name(&body.name).map_err(ApiError::BadRequest)?;
    let value = body.value.filter(|v| !v.is_empty());
    if let Some(v) = &value {
        coffre::validate_value(v).map_err(ApiError::BadRequest)?;
    }
    if body.project.is_none() && body.agents.is_some() {
        return Err(ApiError::BadRequest(
            tr!("un secret de l'application va à tous les agents").into(),
        ));
    }
    if let Some(id) = &body.project {
        s.store().project(id)?;
    }
    if let Some(v) = value {
        let key = coffre::key(body.project.as_deref(), &body.name);
        s.coffre()
            .run(move |vault| vault.write(&key, &v))
            .await
            .map_err(vault_error)?;
    }
    match &body.project {
        Some(id) => {
            s.store().update_project(id, |p| {
                upsert(&mut p.secrets, &body.name, body.agents.clone())
            })?;
        }
        None => {
            let mut settings = s.store().settings()?;
            upsert(&mut settings.secrets, &body.name, None);
            s.store().save_settings(&settings)?;
        }
    }
    s.secrets_changed().await;
    view(&s, body.project).await
}

/// `DELETE /api/secrets` : retire le secret et sa valeur.
pub(crate) async fn delete(
    State(s): State<AppState>,
    Json(body): Json<SecretName>,
) -> Result<Json<SecretsView>, ApiError> {
    match &body.project {
        Some(id) => {
            s.store()
                .update_project(id, |p| p.secrets.retain(|r| r.name != body.name))?;
        }
        None => {
            let mut settings = s.store().settings()?;
            settings.secrets.retain(|r| r.name != body.name);
            s.store().save_settings(&settings)?;
        }
    }
    let key = coffre::key(body.project.as_deref(), &body.name);
    s.coffre()
        .run(move |vault| vault.remove(&key))
        .await
        .map_err(vault_error)?;
    s.secrets_changed().await;
    view(&s, body.project).await
}
