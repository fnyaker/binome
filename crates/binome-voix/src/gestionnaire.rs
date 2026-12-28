//! Gestionnaire de modèles, partagé par la saisie vocale et la synthèse
//! (chantier 6) : téléchargement avec progression et reprise, vérification
//! d'empreinte, rangement dans `<dossier>/<id>/`, suppression.
//!
//! Rien n'est téléchargé sans une demande de l'humain (`install`), et
//! seulement depuis les adresses du catalogue.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use binome_langue::tr;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::broadcast;

use crate::catalogue::{ModelFile, ModelSpec};

/// Nombre d'événements de progression par fichier, au plus.
const STEPS: u64 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Absent,
    /// Des fichiers, ou des morceaux, sont là : un téléchargement reprendra.
    Partial,
    Installed,
    Downloading,
    Error,
}

/// L'état d'un modèle, tel qu'il est envoyé à l'interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub id: String,
    pub state: State,
    pub received: u64,
    pub total: u64,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManagerError {
    Unknown(String),
}

impl std::fmt::Display for ManagerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ManagerError::Unknown(id) => write!(f, "{}", tr!("modèle inconnu : {id}")),
        }
    }
}

/// Ce que fait `remove`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removed {
    /// Le téléchargement en cours est arrêté ; le fichier partiel reste.
    Cancelled,
    /// Le dossier du modèle est effacé.
    Deleted,
}

/// Un téléchargement en cours, ou son erreur.
struct Job {
    progress: Progress,
    /// Distingue deux téléchargements successifs du même modèle.
    generation: u64,
    task: Option<tokio::task::AbortHandle>,
}

pub struct Manager {
    catalog: Vec<ModelSpec>,
    dir: RwLock<PathBuf>,
    client: reqwest::Client,
    jobs: Mutex<HashMap<String, Job>>,
    generation: Mutex<u64>,
    events: broadcast::Sender<Progress>,
}

/// Le client HTTP des téléchargements. Les autorités de `SSL_CERT_FILE`
/// s'ajoutent à celles du navigateur (mandataire d'entreprise).
#[mutants::skip] // réseau réel : exercé par le test lent (`--ignored`)
pub fn http_client() -> reqwest::Client {
    let mut b = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(Duration::from_secs(60));
    if let Some(pem) = std::env::var_os("SSL_CERT_FILE").and_then(|p| std::fs::read(p).ok()) {
        for cert in reqwest::Certificate::from_pem_bundle(&pem).unwrap_or_default() {
            b = b.add_root_certificate(cert);
        }
    }
    b.build().expect("client HTTP")
}

impl Manager {
    pub fn new(catalog: Vec<ModelSpec>, dir: PathBuf) -> Arc<Self> {
        Self::with_client(catalog, dir, http_client())
    }

    pub fn with_client(
        catalog: Vec<ModelSpec>,
        dir: PathBuf,
        client: reqwest::Client,
    ) -> Arc<Self> {
        Arc::new(Self {
            catalog,
            dir: RwLock::new(dir),
            client,
            jobs: Mutex::default(),
            generation: Mutex::default(),
            events: broadcast::channel(256).0,
        })
    }

    pub fn catalog(&self) -> &[ModelSpec] {
        &self.catalog
    }

    pub fn spec(&self, id: &str) -> Option<&ModelSpec> {
        self.catalog.iter().find(|m| m.id == id)
    }

    /// Le dossier des modèles.
    pub fn dir(&self) -> PathBuf {
        self.dir.read().unwrap().clone()
    }

    pub fn set_dir(&self, dir: PathBuf) {
        *self.dir.write().unwrap() = dir;
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Progress> {
        self.events.subscribe()
    }

    /// L'état d'un modèle du catalogue : téléchargement en cours ou erreur,
    /// sinon ce qu'il y a sur le disque.
    pub fn progress(&self, id: &str) -> Option<Progress> {
        let spec = self.spec(id)?;
        if let Some(job) = self.jobs.lock().unwrap().get(id) {
            return Some(job.progress.clone());
        }
        Some(on_disk(spec, &self.dir()))
    }

    /// Les téléchargements en cours.
    pub fn active(&self) -> Vec<Progress> {
        let jobs = self.jobs.lock().unwrap();
        let mut out: Vec<Progress> = jobs
            .values()
            .filter(|j| j.progress.state == State::Downloading)
            .map(|j| j.progress.clone())
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    /// Ce que le moteur ouvre, si le modèle est installé.
    pub fn installed_path(&self, id: &str) -> Option<PathBuf> {
        let spec = self.spec(id)?;
        let dir = self.dir();
        (on_disk(spec, &dir).state == State::Installed).then(|| spec.entry(&dir))
    }

    /// Télécharge (ou reprend) un modèle, en arrière-plan. Un téléchargement
    /// déjà en cours continue.
    pub fn install(self: &Arc<Self>, id: &str) -> Result<(), ManagerError> {
        let spec = self
            .spec(id)
            .cloned()
            .ok_or_else(|| ManagerError::Unknown(id.into()))?;
        let dir = self.dir();
        let mut jobs = self.jobs.lock().unwrap();
        if jobs
            .get(id)
            .is_some_and(|j| j.progress.state == State::Downloading)
        {
            return Ok(());
        }
        let generation = {
            let mut g = self.generation.lock().unwrap();
            *g += 1;
            *g
        };
        // `on_disk` ne porte jamais de message : l'erreur d'avant s'efface.
        let progress = Progress {
            state: State::Downloading,
            ..on_disk(&spec, &dir)
        };
        let _ = self.events.send(progress.clone());
        let me = self.clone();
        let task = tokio::spawn(async move { me.run(spec, dir, generation).await });
        jobs.insert(
            id.into(),
            Job {
                progress,
                generation,
                task: Some(task.abort_handle()),
            },
        );
        Ok(())
    }

    /// Le téléchargement de chaque fichier manquant, l'un après l'autre.
    async fn run(self: Arc<Self>, spec: ModelSpec, dir: PathBuf, generation: u64) {
        let folder = spec.dir(&dir);
        if let Err(e) = tokio::fs::create_dir_all(&folder).await {
            return self.finish(
                &spec,
                &dir,
                generation,
                Some(format!("{}: {e}", folder.display())),
            );
        }
        let mut done = 0;
        for file in &spec.files {
            let dest = folder.join(&file.name);
            if !present(&dest, file.size) {
                let mut step = None;
                let r = fetch(&self.client, file, &dest, |received| {
                    // Au plus STEPS + 1 événements par fichier (de 0 à STEPS).
                    let now = received * STEPS / file.size.max(1);
                    if step != Some(now) {
                        step = Some(now);
                        self.update(&spec.id, generation, done + received);
                    }
                })
                .await;
                if let Err(e) = r {
                    return self.finish(&spec, &dir, generation, Some(e));
                }
            }
            done += file.size;
        }
        self.finish(&spec, &dir, generation, None);
    }

    /// Un téléchargement avance : seulement s'il est encore le téléchargement
    /// en cours (pas annulé entre-temps).
    fn update(&self, id: &str, generation: u64, received: u64) {
        let mut jobs = self.jobs.lock().unwrap();
        if let Some(job) = jobs.get_mut(id).filter(|j| j.generation == generation) {
            job.progress.received = received;
            let _ = self.events.send(job.progress.clone());
        }
    }

    /// Fin d'un téléchargement : installé (le travail est oublié) ou erreur
    /// (gardée jusqu'au prochain essai).
    fn finish(&self, spec: &ModelSpec, dir: &Path, generation: u64, error: Option<String>) {
        let mut jobs = self.jobs.lock().unwrap();
        if !jobs
            .get(&spec.id)
            .is_some_and(|j| j.generation == generation)
        {
            return;
        }
        let mut progress = on_disk(spec, dir);
        match error {
            None => {
                jobs.remove(&spec.id);
            }
            Some(message) => {
                tracing::warn!(modele = %spec.id, "téléchargement : {message}");
                progress.state = State::Error;
                progress.message = Some(message);
                jobs.insert(
                    spec.id.clone(),
                    Job {
                        progress: progress.clone(),
                        generation,
                        task: None,
                    },
                );
            }
        }
        let _ = self.events.send(progress);
    }

    /// Arrête le téléchargement en cours, sinon efface le modèle.
    pub fn remove(&self, id: &str) -> Result<Removed, ManagerError> {
        let spec = self
            .spec(id)
            .ok_or_else(|| ManagerError::Unknown(id.into()))?;
        let dir = self.dir();
        let job = self.jobs.lock().unwrap().remove(id);
        let removed = match job.and_then(|j| j.task) {
            Some(task) => {
                task.abort();
                Removed::Cancelled
            }
            None => {
                let _ = std::fs::remove_dir_all(spec.dir(&dir));
                Removed::Deleted
            }
        };
        let _ = self.events.send(on_disk(spec, &dir));
        Ok(removed)
    }
}

/// Un fichier final : là, à la bonne taille.
fn present(path: &Path, size: u64) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == size)
}

fn partial_of(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".partiel");
    dest.with_file_name(name)
}

/// Ce qu'il y a d'un modèle sur le disque.
fn on_disk(spec: &ModelSpec, dir: &Path) -> Progress {
    let folder = spec.dir(dir);
    let (mut received, mut complete) = (0, 0);
    for f in &spec.files {
        let dest = folder.join(&f.name);
        if present(&dest, f.size) {
            received += f.size;
            complete += 1;
        } else if let Ok(m) = std::fs::metadata(partial_of(&dest)) {
            received += m.len();
        }
    }
    let state = if complete == spec.files.len() {
        State::Installed
    } else if received > 0 {
        State::Partial
    } else {
        State::Absent
    };
    Progress {
        id: spec.id.clone(),
        state,
        received,
        total: spec.size(),
        message: None,
    }
}

/// Télécharge un fichier dans `dest`, en reprenant `dest.partiel` ; vérifie la
/// taille et l'empreinte avant de lui donner son nom.
async fn fetch(
    client: &reqwest::Client,
    file: &ModelFile,
    dest: &Path,
    mut on_progress: impl FnMut(u64),
) -> Result<(), String> {
    let name = &file.name;
    let io = |e: std::io::Error| format!("{name} : {e}");
    let partial = partial_of(dest);
    // Ce qui est déjà là compte dans l'empreinte.
    let mut hasher = Sha256::new();
    let mut have = 0u64;
    if let Ok(mut f) = tokio::fs::File::open(&partial).await {
        let mut buf = vec![0; 1 << 16];
        loop {
            let n = f.read(&mut buf).await.map_err(io)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            have += n as u64;
        }
    }
    let mut request = client.get(&file.url);
    if have > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let mut response = request.send().await.map_err(|e| format!("{name} : {e}"))?;
    let status = response.status();
    let resumed = status == reqwest::StatusCode::PARTIAL_CONTENT
        && response
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with(&format!("bytes {have}-")));
    let mut out = if resumed {
        Some(
            tokio::fs::OpenOptions::new()
                .append(true)
                .open(&partial)
                .await
                .map_err(io)?,
        )
    } else if status == reqwest::StatusCode::OK {
        // Le serveur ne reprend pas : on repart de zéro.
        hasher = Sha256::new();
        have = 0;
        Some(tokio::fs::File::create(&partial).await.map_err(io)?)
    } else if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && have == file.size {
        // Tout est déjà là : il ne reste qu'à vérifier.
        None
    } else {
        return Err(tr!("{name} : le serveur répond {status}"));
    };
    if let Some(out) = out.as_mut() {
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| format!("{name} : {e}"))?
        {
            have += chunk.len() as u64;
            if have > file.size {
                drop(response);
                let _ = tokio::fs::remove_file(&partial).await;
                return Err(tr!(
                    "{name} est plus gros que prévu ({} octets) : fichier effacé",
                    file.size
                ));
            }
            out.write_all(&chunk).await.map_err(io)?;
            // Le fichier de tokio écrit en arrière-plan : la progression
            // annoncée est celle qui est sur le disque (une annulation garde
            // ce qu'elle annonce).
            out.flush().await.map_err(io)?;
            hasher.update(&chunk);
            on_progress(have);
        }
    }
    if have < file.size {
        return Err(tr!(
            "téléchargement incomplet ({have} octets sur {}) : il reprendra de là",
            file.size
        ));
    }
    if hex(&hasher.finalize()) != file.sha256 {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(tr!(
            "empreinte SHA-256 inattendue pour {name} : fichier effacé"
        ));
    }
    tokio::fs::rename(&partial, dest).await.map_err(io)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_partial_file_keeps_its_name_with_a_suffix() {
        assert_eq!(
            partial_of(Path::new("/m/x/a.bin")),
            PathBuf::from("/m/x/a.bin.partiel")
        );
        assert_eq!(hex(&[0, 15, 255]), "000fff");
    }

    #[test]
    fn only_a_file_of_the_right_size_is_present() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a");
        assert!(!present(&p, 0));
        std::fs::write(&p, "abc").unwrap();
        assert!(present(&p, 3));
        assert!(!present(&p, 4));
        // Un dossier n'est pas un fichier.
        std::fs::create_dir(dir.path().join("d")).unwrap();
        let len = std::fs::metadata(dir.path().join("d")).unwrap().len();
        assert!(!present(&dir.path().join("d"), len));
    }

    #[tokio::test]
    async fn each_download_has_its_own_generation() {
        let catalog = crate::catalogue::parse(
            &serde_json::json!(["a", "b"].map(|id| serde_json::json!({
                "id": id, "name": id, "engine": "whisper", "usage": "transcription",
                "languages": "fr", "license": "MIT", "page": "https://x", "why": "w",
                "files": [{"name": "ggml.bin", "url": "http://127.0.0.1:9/ggml.bin",
                           "size": 1, "sha256": "0".repeat(64)}]
            })))
            .to_string(),
        )
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let m = Manager::new(catalog, dir.path().to_path_buf());
        let generation = |id: &str| m.jobs.lock().unwrap().get(id).map(|j| j.generation);
        m.install("a").unwrap();
        m.install("b").unwrap();
        assert_eq!((generation("a"), generation("b")), (Some(1), Some(2)));
    }
}
