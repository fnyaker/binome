//! Serveurs de modèles locaux compatibles OpenAI (`GET /v1/models`).

use std::path::Path;
use std::time::Duration;

use binome_langue::tr;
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
/// Les fichiers de clé sont lus relativement à `home`.
pub async fn probe_all(specs: &[LocalServerSpec], home: Option<&Path>) -> Vec<LocalServer> {
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_millis(1500))
        .no_proxy()
        .build()
    {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    let probes = specs.iter().map(|s| {
        let key = home.zip(s.key_file).and_then(|(h, rel)| read_key(h, rel));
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

/// Une question à un modèle de ce serveur, sans outil ni mémoire : son texte.
pub async fn demander(
    serveur: &LocalServer,
    modele: &str,
    consigne: &str,
    texte: &str,
) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = client
        .post(format!("{}/chat/completions", serveur.base_url))
        .json(&serde_json::json!({
            "model": modele,
            "messages": [
                { "role": "system", "content": consigne },
                { "role": "user", "content": texte },
            ],
            "temperature": 0,
            "stream": false,
            // Un modèle qui réfléchit répondrait trop tard ; les serveurs qui
            // ne connaissent pas cette option l'ignorent.
            "chat_template_kwargs": { "enable_thinking": false },
        }));
    if let Some(k) = &serveur.api_key {
        req = req.bearer_auth(k);
    }
    let r = req.send().await.map_err(|e| e.to_string())?;
    let r = r.error_for_status().map_err(|e| e.to_string())?;
    let corps: Value = r.json().await.map_err(|e| e.to_string())?;
    corps["choices"][0]["message"]["content"]
        .as_str()
        .map(String::from)
        .ok_or_else(|| tr!("réponse sans texte").into())
}

fn read_key(home: &Path, rel: &str) -> Option<String> {
    let key = std::fs::read_to_string(home.join(rel))
        .ok()?
        .trim()
        .to_string();
    (!key.is_empty()).then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::LocalServerSpec;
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

    #[tokio::test]
    async fn une_question_rend_le_texte_du_modele_avec_la_cle() {
        let app = Router::new().route(
            "/v1/chat/completions",
            axum::routing::post(|h: HeaderMap, Json(v): Json<Value>| async move {
                let cle = h.get("authorization").and_then(|v| v.to_str().ok());
                assert_eq!(cle, Some("Bearer secret"));
                assert_eq!(v["temperature"], 0);
                assert_eq!(v["messages"][0]["content"], "consigne");
                match v["messages"][1]["content"].as_str().unwrap() {
                    "vide" => Ok(Json(serde_json::json!({}))),
                    "casse" => Err(axum::http::StatusCode::INTERNAL_SERVER_ERROR),
                    t => Ok(Json(serde_json::json!({
                        "choices": [{ "message": { "content": format!("{t} !") } }]
                    }))),
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let serveur = LocalServer {
            id: "x",
            name: "x",
            base_url: format!("http://{addr}/v1"),
            models: vec![],
            has_key: true,
            api_key: Some("secret".into()),
        };
        let dire = async |t: &str| demander(&serveur, "m", "consigne", t).await;
        assert_eq!(dire("salut").await.as_deref(), Ok("salut !"));
        assert_eq!(dire("vide").await.unwrap_err(), "réponse sans texte");
        assert!(dire("casse").await.unwrap_err().contains("500"));
    }

    /// Un serveur local qui exige `Bearer <key>` s'il en reçoit une.
    async fn serve_models(expected: Option<&'static str>) -> &'static str {
        let app = Router::new().route(
            "/v1/models",
            get(move |h: HeaderMap| async move {
                let auth = h.get("authorization").and_then(|v| v.to_str().ok());
                assert_eq!(auth, expected.map(|k| format!("Bearer {k}")).as_deref());
                Json(serde_json::json!({ "data": [{ "id": "m" }] }))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Box::leak(format!("http://{addr}/v1").into_boxed_str())
    }

    #[tokio::test]
    async fn probe_all_reads_keys_from_home() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join("cle")).unwrap();
        std::fs::write(home.path().join("cle/omarchy"), "  s3cret\n").unwrap();
        std::fs::write(home.path().join("cle/vide"), "  \n").unwrap();
        let specs = [
            LocalServerSpec {
                id: "avec-cle",
                name: "Avec clé",
                base_url: serve_models(Some("s3cret")).await,
                key_file: Some("cle/omarchy"),
            },
            LocalServerSpec {
                id: "cle-vide",
                name: "Clé vide",
                base_url: serve_models(None).await,
                key_file: Some("cle/vide"),
            },
            LocalServerSpec {
                id: "eteint",
                name: "Éteint",
                base_url: "http://127.0.0.1:9/v1",
                key_file: None,
            },
        ];
        let found = probe_all(&specs, Some(home.path())).await;
        let summary: Vec<_> = found.iter().map(|s| (s.id, s.has_key)).collect();
        assert_eq!(summary, [("avec-cle", true), ("cle-vide", false)]);
        assert_eq!(found[0].api_key.as_deref(), Some("s3cret"));
        assert!(probe_all(&specs[2..], None).await.is_empty());
    }
}
