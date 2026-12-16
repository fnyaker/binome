//! Serveurs de modèles locaux compatibles OpenAI (`GET /v1/models`).

use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use crate::catalog::LocalServerSpec;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalServer {
    pub id: &'static str,
    pub name: &'static str,
    pub base_url: String,
    pub models: Vec<String>,
    /// Une clé d'API a été trouvée (elle n'est jamais renvoyée à l'interface).
    pub has_key: bool,
    #[serde(skip)]
    pub api_key: Option<String>,
}

/// Sonde chaque serveur connu ; ne renvoie que ceux qui répondent.
pub async fn probe_all(specs: &[LocalServerSpec]) -> Vec<LocalServer> {
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_millis(1500))
        .no_proxy()
        .build()
    {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    let probes = specs.iter().map(|s| {
        let key = s.key_file.and_then(read_key);
        probe(&client, s.id, s.name, s.base_url.to_string(), key)
    });
    futures_util::future::join_all(probes)
        .await
        .into_iter()
        .flatten()
        .collect()
}

pub async fn probe(
    client: &reqwest::Client,
    id: &'static str,
    name: &'static str,
    base_url: String,
    api_key: Option<String>,
) -> Option<LocalServer> {
    let mut req = client.get(format!("{base_url}/models"));
    if let Some(k) = &api_key {
        req = req.bearer_auth(k);
    }
    let body: Value = req
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    // Format OpenAI : { "data": [ { "id": "…" }, … ] }
    let models = body["data"]
        .as_array()?
        .iter()
        .filter_map(|m| m["id"].as_str().map(String::from))
        .collect();
    Some(LocalServer {
        id,
        name,
        base_url,
        models,
        has_key: api_key.is_some(),
        api_key,
    })
}

fn read_key(rel: &str) -> Option<String> {
    let path = dirs::home_dir()?.join(rel);
    let key = std::fs::read_to_string(path).ok()?.trim().to_string();
    (!key.is_empty()).then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderMap;
    use axum::{Json, Router, routing::get};

    #[tokio::test]
    async fn probes_openai_compatible_server() {
        let app = Router::new().route(
            "/v1/models",
            get(|h: HeaderMap| async move {
                let auth = h.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("");
                assert_eq!(auth, "Bearer secret");
                Json(serde_json::json!({ "data": [{ "id": "qwen3.8-27b" }, { "id": "inkling-2-mini" }] }))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let base = format!("http://{addr}/v1");
        let s = probe(&client, "omarchy", "IA locale", base, Some("secret".into()))
            .await
            .unwrap();
        assert_eq!(s.models, ["qwen3.8-27b", "inkling-2-mini"]);
        assert!(s.has_key);
        let json = serde_json::to_string(&s).unwrap();
        assert!(
            !json.contains("secret"),
            "la clé ne doit pas sortir du moteur"
        );

        // Rien n'écoute sur ce port : pas de serveur.
        let closed = "http://127.0.0.1:9/v1".to_string();
        assert!(probe(&client, "x", "x", closed, None).await.is_none());
    }
}
