//! L'humain derrière une requête HTTP (voir `docs/acces-distant.md`, « À
//! plusieurs ») : l'interface joint à chacune l'id de son onglet et le nom que
//! la personne s'est donné, comme elle le fait en ouvrant le projet. C'est une
//! signature, pas une preuve : seuls des appareils associés arrivent ici.

use axum::extract::Request;
use axum::middleware::Next;
use axum::response::Response;
use binome_core::{Actor, ActorKind};
use binome_langue::tr;

/// Un [`Actor`] en JSON, sans autre caractère que l'ASCII.
const ENTETE: &str = "x-binome-acteur";

tokio::task_local! {
    static QUI: Option<Actor>;
}

/// Retient qui demande, le temps de la requête.
pub(crate) async fn retenir(req: Request, next: Next) -> Response {
    let entete = req.headers().get(ENTETE).and_then(|v| v.to_str().ok());
    let qui = entete
        .and_then(|v| serde_json::from_str::<Actor>(v).ok())
        .map(assainir);
    QUI.scope(qui, next.run(req)).await
}

/// L'humain qui fait ce geste ; sans signature : « Humain ».
pub(crate) fn humain() -> Actor {
    QUI.try_with(Clone::clone)
        .ok()
        .flatten()
        .unwrap_or_else(|| Actor {
            id: "humain".into(),
            name: tr!("Humain").into(),
            kind: ActorKind::Human,
        })
}

/// L'humain, sous le nom que donne la requête elle-même, s'il y en a un.
pub(crate) fn nomme(nom: &str) -> Actor {
    let mut a = humain();
    if !nom.trim().is_empty() {
        a.name = nom.trim().into();
    }
    assainir(a)
}

/// Un client est toujours un humain, avec un nom court, sur une ligne.
pub(crate) fn assainir(mut a: Actor) -> Actor {
    a.kind = ActorKind::Human;
    let net = |c: char| if c.is_control() { ' ' } else { c };
    let mots: String = a.name.chars().map(net).collect();
    let mots: Vec<&str> = mots.split_whitespace().collect();
    a.name = mots.join(" ").chars().take(64).collect();
    a.id = a.id.chars().take(64).collect();
    if a.name.is_empty() {
        a.name = tr!("Humain").into();
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::routing::get;

    async fn dit(entete: Option<&str>) -> String {
        let app = Router::new()
            .route(
                "/",
                get(|| async {
                    let (a, n) = (humain(), nomme(" Zoé "));
                    format!("{} {} {:?}, {} {}", a.id, a.name, a.kind, n.id, n.name)
                }),
            )
            .layer(axum::middleware::from_fn(retenir));
        let porte = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ici = porte.local_addr().unwrap();
        let serveur = tokio::spawn(async move { axum::serve(porte, app).await });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let mut req = client.get(format!("http://{ici}/"));
        if let Some(e) = entete {
            req = req.header(ENTETE, e);
        }
        let texte = req.send().await.unwrap().text().await.unwrap();
        serveur.abort();
        texte
    }

    #[tokio::test]
    async fn a_request_is_signed_by_who_makes_it() {
        let lea = r#"{"id":"h-1","name":"L\u00e9a","kind":"agent"}"#;
        assert_eq!(dit(Some(lea)).await, "h-1 Léa Human, h-1 Zoé");
        let personne = "humain Humain Human, humain Zoé";
        assert_eq!(dit(None).await, personne);
        assert_eq!(dit(Some("Lea")).await, personne);
        // Hors d'une requête non plus, rien ne casse.
        assert_eq!(humain().name, "Humain");
    }

    #[test]
    fn a_name_is_short_and_on_one_line() {
        let a = |name: &str| {
            assainir(Actor {
                id: "i".repeat(65),
                name: name.into(),
                kind: ActorKind::System,
            })
        };
        assert_eq!(a(" Léa\nB.\u{7} ").name, "Léa B.");
        assert_eq!(a("\n ").name, "Humain");
        assert_eq!(a(&"é".repeat(65)).name, "é".repeat(64));
        assert_eq!((a("x").id.len(), a("x").kind), (64, ActorKind::Human));
    }
}
