//! Le pont entre un harness et le serveur MCP du moteur.
//!
//! Un harness lance ses serveurs MCP comme des programmes qui parlent
//! JSON-RPC ligne par ligne sur stdin/stdout. `binome mcp --url … --token …`
//! est ce programme : il envoie chaque ligne reçue au moteur (`POST`) et écrit
//! la réponse sur sa sortie, jusqu'à la fin de son entrée.

use std::time::Duration;

use binome_langue::tr;
use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

use crate::mcp::failure;

/// Relaie les lignes JSON-RPC de `reader` vers l'adresse MCP `url` du moteur
/// (jeton de session `token`) et écrit les réponses dans `writer`, une par
/// ligne. Une erreur HTTP devient une erreur JSON-RPC (-32603) pour les
/// requêtes ; une notification qui échoue ne reçoit rien.
pub async fn mcp_bridge<R, W>(
    reader: R,
    mut writer: W,
    url: &str,
    token: &str,
) -> anyhow::Result<()>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    // Le moteur est sur cette machine : jamais par un proxy.
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(120))
        .build()?;
    let mut lines = reader.lines();
    while let Some(line) = lines.next_line().await? {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let id = serde_json::from_str::<Value>(line)
            .ok()
            .and_then(|v| v.get("id").cloned());
        let answer = match forward(&client, url, token, line).await {
            Ok(None) => continue,
            Ok(Some(answer)) => answer,
            Err(reason) => match id {
                Some(id) => failure(id, -32603, &tr!("Binome ne répond pas : {reason}")),
                None => continue,
            },
        };
        writer.write_all(format!("{answer}\n").as_bytes()).await?;
        writer.flush().await?;
    }
    Ok(())
}

/// Envoie une ligne au moteur. `Ok(None)` : pas de réponse (notification).
async fn forward(
    client: &reqwest::Client,
    url: &str,
    token: &str,
    line: &str,
) -> Result<Option<Value>, String> {
    let response = client
        .post(url)
        .header("x-binome-token", token)
        .header("content-type", "application/json")
        .body(line.to_string())
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("HTTP {status}"));
    }
    let body = response.text().await.map_err(|e| e.to_string())?;
    if body.trim().is_empty() {
        return Ok(None);
    }
    serde_json::from_str(&body)
        .map(Some)
        .map_err(|e| tr!("réponse illisible ({e})"))
}
