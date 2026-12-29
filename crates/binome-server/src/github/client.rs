//! Parler à l'API de GitHub : une adresse faite de morceaux vérifiés, un délai,
//! une réponse bornée, et chaque refus dit en clair ce qu'il faut faire.

use std::time::Duration;

use axum::http::{HeaderMap, StatusCode};
use binome_langue::{dire, texte, tr};
use reqwest::{Method, Url};
use serde_json::{Value, json};

use crate::cartes::api::Refus;

const DELAI: Duration = Duration::from_secs(60);
/// Une réponse plus longue n'est pas lue.
const REPONSE_MAX: usize = 32 * 1024 * 1024;
/// L'accès relié manque ou ne vaut plus rien : l'interface propose de relier.
pub(super) const A_RELIER: StatusCode = StatusCode::FAILED_DEPENDENCY;

pub(super) struct Client {
    http: reqwest::Client,
    base: Url,
    jeton: String,
    reponse_max: usize,
}

fn panne(texte: impl Into<String>) -> Refus {
    Refus(StatusCode::BAD_GATEWAY, texte.into())
}

impl Client {
    pub(super) fn nouveau(api: &str, jeton: &str) -> Result<Self, Refus> {
        // GitHub veut un nom ; celui-ci est le même pour tout le monde.
        let http = reqwest::Client::builder()
            .user_agent("binome")
            .timeout(DELAI);
        // Un faux GitHub sur ce PC ne passe pas par le proxy du réseau.
        let http = match api.starts_with("http://127.0.0.1") {
            true => http.no_proxy(),
            false => http,
        };
        Ok(Self {
            http: http
                .build()
                .map_err(|_| panne(tr!("Le PC refuse les connexions chiffrées.")))?,
            base: Url::parse(api).map_err(|e| panne(tr!("Adresse de GitHub : {e}.")))?,
            jeton: jeton.into(),
            reponse_max: REPONSE_MAX,
        })
    }

    /// Chaque morceau reste un morceau, quoi qu'il contienne.
    fn adresse(&self, chemin: &[&str], q: &[(&str, &str)]) -> Url {
        let mut u = self.base.clone();
        if let Ok(mut s) = u.path_segments_mut() {
            s.pop_if_empty().extend(chemin);
        }
        if !q.is_empty() {
            u.query_pairs_mut().extend_pairs(q);
        }
        u
    }

    /// Le corps de la réponse.
    pub(super) async fn demander(
        &self,
        methode: Method,
        chemin: &[&str],
        q: &[(&str, &str)],
        corps: Option<&Value>,
        accepte: &str,
    ) -> Result<Vec<u8>, Refus> {
        let mut r = self
            .http
            .request(methode, self.adresse(chemin, q))
            .bearer_auth(&self.jeton)
            .header("accept", accepte)
            .header("x-github-api-version", "2022-11-28");
        if let Some(c) = corps {
            r = r.json(c);
        }
        let mut r = r.send().await.map_err(|e| {
            panne(match e.is_timeout() {
                true => tr!("GitHub ne répond pas à temps : réessaie."),
                false => tr!("GitHub ne répond pas : vérifie la connexion à Internet."),
            })
        })?;
        let (statut, entetes) = (r.status(), r.headers().clone());
        let mut lu = Vec::new();
        while let Some(m) = r.chunk().await.map_err(|_| {
            panne(tr!(
                "La réponse de GitHub a été coupée en route : réessaie."
            ))
        })? {
            lu.extend_from_slice(&m);
            if lu.len() > self.reponse_max {
                return Err(panne(tr!("La réponse de GitHub est trop longue.")));
            }
        }
        if !statut.is_success() {
            return Err(expliquer(statut, &entetes, &lu));
        }
        Ok(lu)
    }

    async fn json(
        &self,
        methode: Method,
        chemin: &[&str],
        q: &[(&str, &str)],
        corps: Option<&Value>,
    ) -> Result<Value, Refus> {
        let r = self
            .demander(methode, chemin, q, corps, "application/vnd.github+json")
            .await?;
        if r.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&r).map_err(|_| panne(tr!("La réponse de GitHub est illisible.")))
    }

    pub(super) async fn lire(&self, chemin: &[&str], q: &[(&str, &str)]) -> Result<Value, Refus> {
        self.json(Method::GET, chemin, q, None).await
    }

    pub(super) async fn faire(
        &self,
        methode: Method,
        chemin: &[&str],
        corps: &Value,
    ) -> Result<Value, Refus> {
        self.json(methode, chemin, &[], Some(corps)).await
    }

    /// Une demande GraphQL : GitHub y répond 200 même quand il refuse.
    pub(super) async fn graphql(&self, requete: &str, variables: Value) -> Result<Value, Refus> {
        let corps = json!({ "query": requete, "variables": variables });
        let mut r = self.faire(Method::POST, &["graphql"], &corps).await?;
        if let Some(e) = r["errors"][0]["message"].as_str() {
            return Err(Refus(StatusCode::CONFLICT, tr!("GitHub refuse : {e}")));
        }
        Ok(r["data"].take())
    }
}

/// Ce que GitHub reproche, dans ses mots : le message, puis chaque détail.
fn reproche(corps: &[u8]) -> String {
    let v: Value = serde_json::from_slice(corps).unwrap_or_default();
    let mut dits: Vec<&str> = v["message"].as_str().into_iter().collect();
    for e in v["errors"].as_array().into_iter().flatten() {
        dits.extend(e["message"].as_str().or(e.as_str()));
    }
    dits.join(" ; ")
}

/// Un refus de GitHub, et quoi faire. Aucun ne sort en 401 : l'interface y
/// lirait que son propre jeton ne vaut plus rien.
fn expliquer(statut: StatusCode, entetes: &HeaderMap, corps: &[u8]) -> Refus {
    let dit = reproche(corps);
    let epuise = entetes
        .get("x-ratelimit-remaining")
        .is_some_and(|v| v == "0");
    let refus = |s, t: &str| Refus(s, t.to_string());
    match statut.as_u16() {
        401 => refus(
            A_RELIER,
            tr!("GitHub ne reconnaît plus l'accès relié : relie-le de nouveau."),
        ),
        429 => refus(StatusCode::TOO_MANY_REQUESTS, dire(TROP)),
        403 if epuise || dit.contains("rate limit") => {
            refus(StatusCode::TOO_MANY_REQUESTS, dire(TROP))
        }
        403 => Refus(
            StatusCode::FORBIDDEN,
            tr!("L'accès relié n'a pas ce droit sur GitHub : {dit}"),
        ),
        404 => refus(
            StatusCode::NOT_FOUND,
            tr!("GitHub ne trouve pas cela, ou l'accès relié ne voit pas ce dépôt."),
        ),
        500.. => Refus(
            StatusCode::BAD_GATEWAY,
            tr!("GitHub a une panne ({}) : réessaie.", statut.as_u16()),
        ),
        _ => Refus(StatusCode::CONFLICT, tr!("GitHub refuse : {dit}")),
    }
}

const TROP: &str = texte!("GitHub demande d'attendre : trop de demandes en peu de temps.");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_of_an_address_stays_a_piece() {
        let c = Client::nouveau("https://api.exemple.fr/v3/", "j").unwrap();
        assert_eq!(
            c.adresse(&["repos", "a?b", "c/d", "é#"], &[("ref", "x&y=z")])
                .as_str(),
            "https://api.exemple.fr/v3/repos/a%3Fb/c%2Fd/%C3%A9%23?ref=x%26y%3Dz"
        );
        assert_eq!(
            c.adresse(&["user"], &[]).as_str(),
            "https://api.exemple.fr/v3/user"
        );
        assert!(Client::nouveau("pas une adresse", "j").is_err());
    }

    #[tokio::test]
    async fn an_endless_answer_is_dropped() {
        let porte = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = format!("http://{}", porte.local_addr().unwrap());
        let app = axum::Router::new().fallback(|| async { "123456" });
        tokio::spawn(async move { axum::serve(porte, app).await.unwrap() });
        let mut c = Client::nouveau(&api, "j").unwrap();
        c.reponse_max = 6;
        assert_eq!(c.lire(&["x"], &[]).await.unwrap(), 123456);
        c.reponse_max = 5;
        let r = c.lire(&["x"], &[]).await.unwrap_err();
        assert_eq!(
            (r.0.as_u16(), &*r.1),
            (502, "La réponse de GitHub est trop longue.")
        );
    }

    #[tokio::test]
    async fn a_big_file_is_read_whole() {
        let porte = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = format!("http://{}", porte.local_addr().unwrap());
        const GROS: usize = 2 * 1024 * 1024;
        let app = axum::Router::new().fallback(|| async { "a".repeat(GROS) });
        tokio::spawn(async move { axum::serve(porte, app).await.unwrap() });
        let c = Client::nouveau(&api, "j").unwrap();
        let lu = c.demander(Method::GET, &["x"], &[], None, "*/*").await;
        assert_eq!(lu.unwrap().len(), GROS);
    }

    #[test]
    fn each_refusal_says_what_to_do() {
        let vide = HeaderMap::new();
        let mut fini = HeaderMap::new();
        fini.insert("x-ratelimit-remaining", "0".parse().unwrap());
        let mut reste = HeaderMap::new();
        reste.insert("x-ratelimit-remaining", "10".parse().unwrap());
        let corps =
            br#"{"message":"Non","errors":[{"message":"Trop vieux"},"Ferme",{"code":"x"}]}"#;
        for (statut, entetes, corps, sorti, texte) in [
            (401, &vide, &corps[..], 424, "GitHub ne reconnaît plus"),
            (429, &vide, corps, 429, TROP),
            (403, &fini, corps, 429, TROP),
            (
                403,
                &reste,
                br#"{"message":"You have exceeded a secondary rate limit"}"#,
                429,
                TROP,
            ),
            (
                403,
                &reste,
                corps,
                403,
                "L'accès relié n'a pas ce droit sur GitHub : Non ; Trop vieux ; Ferme",
            ),
            (404, &vide, corps, 404, "GitHub ne trouve pas cela"),
            (500, &vide, corps, 502, "GitHub a une panne (500)"),
            (503, &vide, b"<html>", 502, "GitHub a une panne (503)"),
            (
                422,
                &vide,
                corps,
                409,
                "GitHub refuse : Non ; Trop vieux ; Ferme",
            ),
        ] {
            let r = expliquer(StatusCode::from_u16(statut).unwrap(), entetes, corps);
            assert_eq!(r.0.as_u16(), sorti, "{statut}");
            assert!(r.1.starts_with(texte), "{statut} : {}", r.1);
        }
    }
}
