//! Le protocole de pilotage de Chromium (CDP) par un tube : aucun port n'est
//! ouvert, seul le moteur peut commander le navigateur.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use binome_langue::{dire, texte, tr};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};

/// Une commande sans réponse après ce délai : la page est bloquée.
const DELAI: Duration = Duration::from_secs(20);
const FERME: &str = texte!("Le navigateur s'est fermé.");

/// Ce que le navigateur annonce, dans l'onglet de `session`.
#[derive(Debug)]
pub(super) struct Evenement {
    pub(super) methode: String,
    pub(super) session: String,
    pub(super) params: Value,
}

type Reponse = oneshot::Sender<Result<Value, String>>;
/// `None` : le tube est fermé.
type Attentes = Arc<Mutex<Option<HashMap<u64, Reponse>>>>;

pub(super) struct Cdp {
    envoi: mpsc::UnboundedSender<Vec<u8>>,
    attentes: Attentes,
    rang: AtomicU64,
}

/// Parle au navigateur par ce tube. Les événements finissent avec lui.
pub(super) fn ouvrir(
    lecture: impl AsyncRead + Send + Unpin + 'static,
    mut ecriture: impl AsyncWrite + Send + Unpin + 'static,
) -> (Cdp, mpsc::UnboundedReceiver<Evenement>) {
    let (envoi, mut a_envoyer) = mpsc::unbounded_channel::<Vec<u8>>();
    let (annonce, evenements) = mpsc::unbounded_channel();
    let attentes: Attentes = Arc::new(Mutex::new(Some(HashMap::new())));
    tokio::spawn(async move {
        while let Some(m) = a_envoyer.recv().await {
            if ecriture.write_all(&m).await.is_err() {
                break;
            }
        }
    });
    let table = Arc::clone(&attentes);
    tokio::spawn(async move {
        let mut lecture = BufReader::new(lecture);
        let mut m = Vec::new();
        while matches!(lecture.read_until(0, &mut m).await, Ok(n) if n > 0) {
            let lu = serde_json::from_slice::<Value>(m.strip_suffix(&[0]).unwrap_or(&m));
            m.clear();
            let Ok(mut v) = lu else { continue };
            if let Some(id) = v["id"].as_u64() {
                let attente = table.lock().unwrap().as_mut().and_then(|t| t.remove(&id));
                if let Some(attente) = attente {
                    let _ = attente.send(match v["error"]["message"].as_str() {
                        Some(e) => Err(e.to_string()),
                        None => Ok(v["result"].take()),
                    });
                }
            } else if let Some(methode) = v["method"].as_str() {
                let _ = annonce.send(Evenement {
                    methode: methode.to_string(),
                    session: v["sessionId"].as_str().unwrap_or_default().to_string(),
                    params: v["params"].take(),
                });
            }
        }
        *table.lock().unwrap() = None;
    });
    let cdp = Cdp {
        envoi,
        attentes,
        rang: AtomicU64::new(1),
    };
    (cdp, evenements)
}

impl Cdp {
    /// Envoie une commande sans attendre sa réponse. `session` vide : au
    /// navigateur, sinon à un onglet.
    pub(super) fn poster(&self, session: &str, methode: &str, params: Value) {
        let id = self.rang.fetch_add(1, Ordering::Relaxed);
        self.ecrire(id, session, methode, params);
    }

    fn ecrire(&self, id: u64, session: &str, methode: &str, params: Value) {
        let mut m = json!({ "id": id, "method": methode, "params": params });
        if !session.is_empty() {
            m["sessionId"] = json!(session);
        }
        let mut octets = m.to_string().into_bytes();
        octets.push(0);
        let _ = self.envoi.send(octets);
    }

    /// Envoie une commande et attend sa réponse.
    pub(super) async fn appeler(
        &self,
        session: &str,
        methode: &str,
        params: Value,
    ) -> Result<Value, String> {
        let id = self.rang.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        match self.attentes.lock().unwrap().as_mut() {
            Some(t) => t.insert(id, tx),
            None => return Err(dire(FERME).into()),
        };
        self.ecrire(id, session, methode, params);
        match tokio::time::timeout(DELAI, rx).await {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => Err(dire(FERME).into()),
            Err(_) => {
                if let Some(t) = self.attentes.lock().unwrap().as_mut() {
                    t.remove(&id);
                }
                Err(tr!("La page ne répond pas.").into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn commands_and_events_share_the_pipe() {
        let (moteur, navigateur) = tokio::io::duplex(4096);
        let (l, e) = tokio::io::split(moteur);
        let (cdp, mut evenements) = ouvrir(l, e);
        let faux = tokio::spawn(async move {
            let (l, mut e) = tokio::io::split(navigateur);
            let mut l = BufReader::new(l);
            let mut lus = Vec::new();
            for reponse in [
                r#"illisible"#,
                r#"{"method":"Page.x","sessionId":"s","params":{"a":1}}"#,
                r#"{"id":2,"error":{"message":"non"}}"#,
            ] {
                let mut m = Vec::new();
                l.read_until(0, &mut m).await.unwrap();
                m.pop();
                lus.push(serde_json::from_slice::<Value>(&m).unwrap());
                e.write_all(reponse.as_bytes()).await.unwrap();
                e.write_all(&[0]).await.unwrap();
                if lus.len() == 2 {
                    e.write_all(b"{\"id\":3,\"result\":{\"b\":2}}\0")
                        .await
                        .unwrap();
                }
            }
            lus
        });
        cdp.poster("", "Un", json!({}));
        let (deux, trois) = tokio::join!(
            cdp.appeler("s", "Deux", json!({ "x": 1 })),
            cdp.appeler("", "Trois", json!({}))
        );
        assert_eq!(deux, Err("non".into()));
        assert_eq!(trois, Ok(json!({ "b": 2 })));
        let e = evenements.recv().await.unwrap();
        assert_eq!((e.methode.as_str(), e.session.as_str()), ("Page.x", "s"));
        assert_eq!(e.params, json!({ "a": 1 }));
        assert_eq!(
            faux.await.unwrap(),
            [
                json!({ "id": 1, "method": "Un", "params": {} }),
                json!({ "id": 2, "method": "Deux", "params": { "x": 1 }, "sessionId": "s" }),
                json!({ "id": 3, "method": "Trois", "params": {} }),
            ]
        );
        // Le tube est fermé : plus rien n'attend.
        assert!(evenements.recv().await.is_none());
        assert_eq!(
            cdp.appeler("", "Quatre", json!({})).await,
            Err(FERME.into())
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_stuck_page_does_not_block_the_engine() {
        let (moteur, navigateur) = tokio::io::duplex(4096);
        let (l, e) = tokio::io::split(moteur);
        let (cdp, _evenements) = ouvrir(l, e);
        let r = cdp.appeler("", "Un", json!({})).await;
        assert_eq!(r, Err("La page ne répond pas.".into()));
        assert!(cdp.attentes.lock().unwrap().as_ref().unwrap().is_empty());
        // Une commande en attente apprend la fermeture tout de suite.
        let (r, ()) = tokio::join!(cdp.appeler("", "Deux", json!({})), async {
            tokio::task::yield_now().await;
            drop(navigateur);
        });
        assert_eq!(r, Err(FERME.into()));
    }
}
