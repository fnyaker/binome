//! Gestionnaire de modèles contre un faux serveur HTTP local : progression,
//! reprise, serveur sans reprise, empreinte fausse, annulation, suppression.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use binome_voix::catalogue::{self, ModelSpec};
use binome_voix::gestionnaire::{Manager, ManagerError, Progress, Removed, State as S};
use sha2::{Digest, Sha256};

/// Ce que le faux serveur sert, et comment.
#[derive(Default)]
struct Served {
    files: Mutex<HashMap<String, Vec<u8>>>,
    /// Ignore `Range` et renvoie tout (200).
    no_range: AtomicBool,
    /// N'envoie que la première moitié, une fois.
    cut_once: AtomicBool,
    /// Envoie par petits morceaux, lentement.
    slow: AtomicBool,
    /// Envoie par morceaux de 1000 octets, une milliseconde l'un après l'autre.
    many: AtomicBool,
    /// Répond 416 à toute demande avec `Range`.
    refuse_range: AtomicBool,
    /// Répond 206, mais avec tout le fichier depuis le début.
    wrong_range: AtomicBool,
    requests: AtomicUsize,
    ranges: Mutex<Vec<Option<String>>>,
}

async fn serve(
    State(s): State<Arc<Served>>,
    Path(name): Path<String>,
    headers: HeaderMap,
) -> Response {
    s.requests.fetch_add(1, Ordering::SeqCst);
    let range = headers
        .get(header::RANGE)
        .map(|v| v.to_str().unwrap().to_string());
    s.ranges.lock().unwrap().push(range.clone());
    let Some(data) = s.files.lock().unwrap().get(&name).cloned() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if s.cut_once.swap(false, Ordering::SeqCst) {
        return data[..data.len() / 2].to_vec().into_response();
    }
    let start = match range.filter(|_| !s.no_range.load(Ordering::SeqCst)) {
        Some(r) => r
            .strip_prefix("bytes=")
            .and_then(|r| r.strip_suffix('-'))
            .unwrap()
            .parse::<usize>()
            .unwrap(),
        None => return body(&s, data, StatusCode::OK, None),
    };
    if s.wrong_range.load(Ordering::SeqCst) {
        let content_range = format!("bytes 0-{}/{}", data.len() - 1, data.len());
        return body(&s, data, StatusCode::PARTIAL_CONTENT, Some(content_range));
    }
    if start >= data.len() || s.refuse_range.load(Ordering::SeqCst) {
        return StatusCode::RANGE_NOT_SATISFIABLE.into_response();
    }
    let content_range = format!("bytes {start}-{}/{}", data.len() - 1, data.len());
    body(
        &s,
        data[start..].to_vec(),
        StatusCode::PARTIAL_CONTENT,
        Some(content_range),
    )
}

fn body(s: &Served, data: Vec<u8>, status: StatusCode, range: Option<String>) -> Response {
    let len = data.len();
    let body = if s.many.load(Ordering::SeqCst) {
        let chunks: Vec<Vec<u8>> = data.chunks(1000).map(<[u8]>::to_vec).collect();
        Body::from_stream(futures_util::stream::unfold(
            chunks.into_iter(),
            |mut it| async move {
                let c = it.next()?;
                tokio::time::sleep(Duration::from_millis(1)).await;
                Some((Ok::<_, std::io::Error>(c), it))
            },
        ))
    } else if s.slow.load(Ordering::SeqCst) {
        let chunks: Vec<Vec<u8>> = data.chunks(1024).map(<[u8]>::to_vec).collect();
        Body::from_stream(futures_util::stream::unfold(
            chunks.into_iter(),
            |mut it| async move {
                let c = it.next()?;
                tokio::time::sleep(Duration::from_millis(20)).await;
                Some((Ok::<_, std::io::Error>(c), it))
            },
        ))
    } else {
        Body::from(data)
    };
    let mut r = Response::builder()
        .status(status)
        .header(header::CONTENT_LENGTH, len);
    if let Some(range) = range {
        r = r.header(header::CONTENT_RANGE, range);
    }
    r.body(body).unwrap()
}

struct Env {
    served: Arc<Served>,
    url: String,
    dir: tempfile::TempDir,
}

async fn env() -> Env {
    let served = Arc::new(Served::default());
    let app = Router::new()
        .route("/{name}", axum::routing::get(serve))
        .with_state(served.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Env {
        served,
        url,
        dir: tempfile::tempdir().unwrap(),
    }
}

fn sha(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn data(n: usize, seed: u8) -> Vec<u8> {
    (0..n)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
        .collect()
}

impl Env {
    /// Sert les fichiers et rend un catalogue d'un modèle `m` qui les contient.
    fn model(&self, engine: &str, files: &[(&str, Vec<u8>)]) -> Vec<ModelSpec> {
        let mut listed = Vec::new();
        for (name, bytes) in files {
            self.served
                .files
                .lock()
                .unwrap()
                .insert(name.to_string(), bytes.clone());
            listed.push(serde_json::json!({
                "name": name, "url": format!("{}/{name}", self.url),
                "size": bytes.len(), "sha256": sha(bytes)
            }));
        }
        catalogue::parse(
            &serde_json::json!([{
                "id": "m", "name": "M", "engine": engine, "usage": "transcription",
                "languages": "fr", "license": "MIT", "page": "https://x", "why": "w",
                "files": listed
            }])
            .to_string(),
        )
        .unwrap()
    }

    fn manager(&self, catalog: Vec<ModelSpec>) -> Arc<Manager> {
        Manager::new(catalog, self.dir.path().to_path_buf())
    }

    fn path(&self, rel: &str) -> std::path::PathBuf {
        self.dir.path().join(rel)
    }
}

/// Les événements jusqu'au premier état final (installé ou erreur).
async fn until_done(rx: &mut tokio::sync::broadcast::Receiver<Progress>) -> Vec<Progress> {
    let mut out = Vec::new();
    loop {
        let p = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("délai dépassé")
            .unwrap();
        let done = matches!(p.state, S::Installed | S::Error);
        out.push(p);
        if done {
            return out;
        }
    }
}

#[tokio::test]
async fn a_model_is_downloaded_with_its_progress_and_checked() {
    let e = env().await;
    let big = data(300_000, 1);
    let m = e.manager(e.model(
        "whisper",
        &[("a.bin", big.clone()), ("b.txt", b"vocab".to_vec())],
    ));
    assert_eq!(m.progress("m").unwrap().state, S::Absent);
    assert_eq!(m.installed_path("m"), None);
    let mut rx = m.subscribe();
    m.install("m").unwrap();
    let events = until_done(&mut rx).await;
    let last = events.last().unwrap();
    assert_eq!(last.state, S::Installed, "{events:?}");
    assert_eq!((last.received, last.total), (300_005, 300_005));
    assert!(events.len() > 2, "{events:?}");
    assert!(events.windows(2).all(|w| w[0].received <= w[1].received));
    assert!(
        events[..events.len() - 1]
            .iter()
            .all(|p| p.state == S::Downloading && p.id == "m")
    );
    // Pas plus de 200 événements de progression par fichier.
    assert!(events.len() <= 402);
    assert_eq!(std::fs::read(e.path("m/a.bin")).unwrap(), big);
    assert_eq!(std::fs::read(e.path("m/b.txt")).unwrap(), b"vocab");
    assert!(!e.path("m/a.bin.partiel").exists());
    assert_eq!(m.installed_path("m"), Some(e.path("m/a.bin")));
    let p = m.progress("m").unwrap();
    assert_eq!(
        (p.state, p.received, p.total, p.message),
        (S::Installed, 300_005, 300_005, None)
    );
    assert!(m.active().is_empty());

    // Déjà installé : rien n'est retéléchargé.
    let before = e.served.requests.load(Ordering::SeqCst);
    m.install("m").unwrap();
    let again = until_done(&mut rx).await;
    assert_eq!(again.last().unwrap().state, S::Installed);
    assert_eq!(e.served.requests.load(Ordering::SeqCst), before);
}

#[tokio::test]
async fn progress_is_sent_about_every_half_percent() {
    let e = env().await;
    let m = e.manager(e.model("whisper", &[("a.bin", data(400_000, 11))]));
    e.served.many.store(true, Ordering::SeqCst);
    let mut rx = m.subscribe();
    m.install("m").unwrap();
    let events = until_done(&mut rx).await;
    assert_eq!(events.last().unwrap().state, S::Installed);
    // 400 morceaux, un événement tous les 2000 octets (de 0 à 200 : 201 par
    // fichier), plus le début et la fin.
    let n = events.len();
    assert!((100..=203).contains(&n), "{n} événements");
}

#[tokio::test]
async fn a_refused_range_on_an_incomplete_file_is_an_error() {
    let e = env().await;
    let bytes = data(10_000, 12);
    let m = e.manager(e.model("whisper", &[("a.bin", bytes.clone())]));
    std::fs::create_dir_all(e.path("m")).unwrap();
    std::fs::write(e.path("m/a.bin.partiel"), &bytes[..4000]).unwrap();
    e.served.refuse_range.store(true, Ordering::SeqCst);
    let mut rx = m.subscribe();
    m.install("m").unwrap();
    let last = until_done(&mut rx).await.pop().unwrap();
    assert_eq!(
        last.message.as_deref(),
        Some("a.bin : le serveur répond 416 Range Not Satisfiable")
    );
    // Le début reste là pour un prochain essai.
    assert_eq!(
        std::fs::metadata(e.path("m/a.bin.partiel")).unwrap().len(),
        4000
    );
}

#[tokio::test]
async fn a_resume_from_elsewhere_is_refused() {
    let e = env().await;
    let bytes = data(10_000, 13);
    let m = e.manager(e.model("whisper", &[("a.bin", bytes.clone())]));
    std::fs::create_dir_all(e.path("m")).unwrap();
    std::fs::write(e.path("m/a.bin.partiel"), &bytes[..4000]).unwrap();
    e.served.wrong_range.store(true, Ordering::SeqCst);
    let mut rx = m.subscribe();
    m.install("m").unwrap();
    let last = until_done(&mut rx).await.pop().unwrap();
    assert_eq!(
        last.message.as_deref(),
        Some("a.bin : le serveur répond 206 Partial Content")
    );
    assert_eq!(
        std::fs::read(e.path("m/a.bin.partiel")).unwrap(),
        &bytes[..4000]
    );
}

#[tokio::test]
async fn an_interrupted_download_resumes_where_it_stopped() {
    let e = env().await;
    let bytes = data(100_000, 2);
    let m = e.manager(e.model("whisper", &[("a.bin", bytes.clone())]));
    e.served.cut_once.store(true, Ordering::SeqCst);
    let mut rx = m.subscribe();
    m.install("m").unwrap();
    let last = until_done(&mut rx).await.pop().unwrap();
    assert_eq!(last.state, S::Error);
    assert_eq!(
        last.message.as_deref(),
        Some("téléchargement incomplet (50000 octets sur 100000) : il reprendra de là")
    );
    assert_eq!(
        std::fs::metadata(e.path("m/a.bin.partiel")).unwrap().len(),
        50_000
    );
    let p = m.progress("m").unwrap();
    assert_eq!((p.state, p.received), (S::Error, 50_000));

    m.install("m").unwrap();
    assert_eq!(until_done(&mut rx).await.pop().unwrap().state, S::Installed);
    assert_eq!(
        e.served.ranges.lock().unwrap().as_slice(),
        [None, Some("bytes=50000-".to_string())]
    );
    assert_eq!(std::fs::read(e.path("m/a.bin")).unwrap(), bytes);
    // L'erreur est oubliée une fois le modèle installé.
    assert_eq!(m.progress("m").unwrap().message, None);
}

#[tokio::test]
async fn a_server_without_resume_restarts_from_zero() {
    let e = env().await;
    let bytes = data(10_000, 3);
    let m = e.manager(e.model("whisper", &[("a.bin", bytes.clone())]));
    std::fs::create_dir_all(e.path("m")).unwrap();
    std::fs::write(e.path("m/a.bin.partiel"), &bytes[..4000]).unwrap();
    let p = m.progress("m").unwrap();
    assert_eq!((p.state, p.received, p.total), (S::Partial, 4000, 10_000));
    e.served.no_range.store(true, Ordering::SeqCst);
    let mut rx = m.subscribe();
    m.install("m").unwrap();
    assert_eq!(until_done(&mut rx).await.pop().unwrap().state, S::Installed);
    assert_eq!(
        e.served.ranges.lock().unwrap()[0].as_deref(),
        Some("bytes=4000-")
    );
    assert_eq!(std::fs::read(e.path("m/a.bin")).unwrap(), bytes);
}

#[tokio::test]
async fn a_complete_partial_file_is_only_checked() {
    let e = env().await;
    let bytes = data(5000, 4);
    let m = e.manager(e.model("whisper", &[("a.bin", bytes.clone())]));
    std::fs::create_dir_all(e.path("m")).unwrap();
    std::fs::write(e.path("m/a.bin.partiel"), &bytes).unwrap();
    let mut rx = m.subscribe();
    m.install("m").unwrap();
    assert_eq!(until_done(&mut rx).await.pop().unwrap().state, S::Installed);
    // Le serveur a répondu 416 (rien à envoyer) : le fichier est vérifié et gardé.
    assert_eq!(std::fs::read(e.path("m/a.bin")).unwrap(), bytes);
}

#[tokio::test]
async fn a_wrong_fingerprint_erases_the_file() {
    let e = env().await;
    let mut catalog = e.model("whisper", &[("a.bin", data(5000, 5))]);
    catalog[0].files[0].sha256 = "0".repeat(64);
    let m = e.manager(catalog);
    let mut rx = m.subscribe();
    m.install("m").unwrap();
    let last = until_done(&mut rx).await.pop().unwrap();
    assert_eq!(last.state, S::Error);
    assert_eq!(
        last.message.as_deref(),
        Some("empreinte SHA-256 inattendue pour a.bin : fichier effacé")
    );
    assert!(!e.path("m/a.bin.partiel").exists());
    assert!(!e.path("m/a.bin").exists());
    assert_eq!(m.installed_path("m"), None);
}

#[tokio::test]
async fn a_file_bigger_than_announced_is_refused() {
    let e = env().await;
    let mut catalog = e.model("whisper", &[("a.bin", data(5000, 6))]);
    catalog[0].files[0].size = 4000;
    let m = e.manager(catalog);
    let mut rx = m.subscribe();
    m.install("m").unwrap();
    let last = until_done(&mut rx).await.pop().unwrap();
    assert_eq!(
        last.message.as_deref(),
        Some("a.bin est plus gros que prévu (4000 octets) : fichier effacé")
    );
    assert!(!e.path("m/a.bin.partiel").exists());
}

#[tokio::test]
async fn a_server_error_is_reported() {
    let e = env().await;
    let mut catalog = e.model("whisper", &[("a.bin", data(10, 7))]);
    catalog[0].files[0].url = format!("{}/absent", e.url);
    let m = e.manager(catalog);
    let mut rx = m.subscribe();
    m.install("m").unwrap();
    let last = until_done(&mut rx).await.pop().unwrap();
    assert_eq!(
        last.message.as_deref(),
        Some("a.bin : le serveur répond 404 Not Found")
    );
    // Un serveur injoignable aussi.
    let mut catalog = e.model("whisper", &[("a.bin", data(10, 7))]);
    catalog[0].files[0].url = "http://127.0.0.1:9/a.bin".into();
    let m = Manager::new(catalog, e.path("autre"));
    let mut rx = m.subscribe();
    m.install("m").unwrap();
    let last = until_done(&mut rx).await.pop().unwrap();
    assert!(last.message.unwrap().starts_with("a.bin : "));
}

#[tokio::test]
async fn cancelling_keeps_the_partial_file_and_removing_erases_the_model() {
    let e = env().await;
    let m = e.manager(e.model(
        "parakeet",
        &[("a.bin", data(200_000, 8)), ("v.txt", b"v".to_vec())],
    ));
    e.served.slow.store(true, Ordering::SeqCst);
    let mut rx = m.subscribe();
    m.install("m").unwrap();
    let first = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let p = rx.recv().await.unwrap();
            if p.received > 0 {
                return p;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(first.state, S::Downloading);
    // Une seconde demande ne relance rien.
    m.install("m").unwrap();
    assert_eq!(m.active().len(), 1);
    assert_eq!(m.active()[0].id, "m");
    assert_eq!(m.remove("m").unwrap(), Removed::Cancelled);
    let cancelled = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let p = rx.recv().await.unwrap();
            if p.state != S::Downloading {
                return p;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(cancelled.state, S::Partial);
    assert!(m.active().is_empty());
    assert_eq!(e.served.requests.load(Ordering::SeqCst), 1);
    assert!(e.path("m/a.bin.partiel").exists());
    assert_eq!(m.progress("m").unwrap().state, S::Partial);

    assert_eq!(m.remove("m").unwrap(), Removed::Deleted);
    assert!(!e.path("m").exists());
    assert_eq!(m.progress("m").unwrap().state, S::Absent);
    // Supprimer ce qui n'est pas là ne fait rien de mal.
    assert_eq!(m.remove("m").unwrap(), Removed::Deleted);
    let p = rx.recv().await.unwrap();
    assert_eq!((p.id.as_str(), p.state), ("m", S::Absent));
}

#[tokio::test]
async fn a_parakeet_model_opens_its_folder_and_needs_every_file() {
    let e = env().await;
    let m = e.manager(e.model(
        "parakeet",
        &[("a.onnx", data(10, 9)), ("v.txt", b"v".to_vec())],
    ));
    std::fs::create_dir_all(e.path("m")).unwrap();
    std::fs::write(e.path("m/a.onnx"), data(10, 9)).unwrap();
    assert_eq!(m.progress("m").unwrap().state, S::Partial);
    assert_eq!(m.installed_path("m"), None);
    std::fs::write(e.path("m/v.txt"), "v").unwrap();
    assert_eq!(m.progress("m").unwrap().state, S::Installed);
    assert_eq!(m.installed_path("m"), Some(e.path("m")));
    // Un fichier de la mauvaise taille n'est pas installé.
    std::fs::write(e.path("m/v.txt"), "vv").unwrap();
    let p = m.progress("m").unwrap();
    assert_eq!((p.state, p.received), (S::Partial, 10));
}

#[tokio::test]
async fn unknown_models_are_refused_and_the_folder_can_change() {
    let e = env().await;
    let m = e.manager(e.model("whisper", &[("a.bin", data(10, 10))]));
    assert_eq!(m.install("x"), Err(ManagerError::Unknown("x".into())));
    assert_eq!(m.remove("x"), Err(ManagerError::Unknown("x".into())));
    assert_eq!(m.progress("x"), None);
    assert_eq!(
        ManagerError::Unknown("x".into()).to_string(),
        "modèle inconnu : x"
    );
    assert_eq!(m.spec("m").unwrap().id, "m");
    assert_eq!(m.catalog().len(), 1);
    assert_eq!(m.dir(), e.dir.path());
    let other = e.path("ailleurs");
    m.set_dir(other.clone());
    assert_eq!(m.dir(), other);
    let mut rx = m.subscribe();
    m.install("m").unwrap();
    assert_eq!(until_done(&mut rx).await.pop().unwrap().state, S::Installed);
    assert!(other.join("m/a.bin").exists());
}
