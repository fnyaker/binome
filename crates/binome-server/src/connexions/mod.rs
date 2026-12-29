//! Les services reliés à Binome (GitHub, un MCP distant…) : une seule façon de
//! garder leurs accès, une connexion par service pour toute l'application. Tout
//! est dans le trousseau ; rien n'en va dans les réglages, et aucune route ne
//! rend une valeur (voir `docs/securite.md` § 7).

pub(crate) mod api;
pub(crate) mod catalogue;
mod liaisons;
mod oauth;
pub(crate) mod relais;

use binome_langue::tr;
pub(crate) use liaisons::Liaisons;

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::coffre::Coffre;

/// L'accès à un service.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Connexion {
    /// Le jeton à présenter.
    pub(crate) acces: String,
    /// De quoi en avoir un autre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) rafraichi: Option<String>,
    /// Quand il ne vaudra plus rien, en secondes Unix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) expire: Option<i64>,
    /// Le compte relié, tel qu'il se montre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) compte: Option<String>,
    /// Ce que le service a permis.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) portees: Vec<String>,
    /// Ce que la connexion par page garde pour renouveler l'accès.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) oauth: Option<serde_json::Value>,
}

/// Une connexion se nomme par son compte : aucune valeur ne s'imprime.
impl fmt::Debug for Connexion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Connexion")
            .field("compte", &self.compte)
            .field("expire", &self.expire)
            .field("portees", &self.portees)
            .finish_non_exhaustive()
    }
}

/// La clé d'un service dans le trousseau. Son identifiant y entre : lettres
/// minuscules, chiffres et tirets, 40 au plus.
fn cle(service: &str) -> Result<String, String> {
    let permis = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    if service.is_empty() || service.len() > 40 || !service.bytes().all(permis) {
        return Err(tr!("« {service} » n'est pas un nom de service."));
    }
    Ok(format!("connexion/{service}"))
}

/// La connexion à `service` ; `None` : il n'est pas relié.
pub(crate) async fn lire(coffre: &Coffre, service: &str) -> Result<Option<Connexion>, String> {
    let cle = cle(service)?;
    let Some(texte) = coffre.run(move |v| v.read(&cle)).await? else {
        return Ok(None);
    };
    // L'erreur de serde pourrait citer une valeur.
    let c: Connexion = serde_json::from_str(&texte)
        .map_err(|_| tr!("La connexion à « {service} » est illisible : relie-le de nouveau."))?;
    cacher(coffre, service, &c);
    Ok(Some(c))
}

/// Relie `service`, à la place de la connexion d'avant.
pub(crate) async fn poser(coffre: &Coffre, service: &str, c: &Connexion) -> Result<(), String> {
    let cle = cle(service)?;
    let texte = serde_json::to_string(c).map_err(|e| e.to_string())?;
    cacher(coffre, service, c);
    coffre.run(move |v| v.write(&cle, &texte)).await
}

/// Oublie `service`. Un service qui n'est pas relié n'est pas une erreur.
pub(crate) async fn retirer(coffre: &Coffre, service: &str) -> Result<(), String> {
    let cle = cle(service)?;
    coffre.run(move |v| v.remove(&cle)).await
}

/// Le journal technique n'écrira aucune de ces valeurs.
fn cacher(coffre: &Coffre, service: &str, c: &Connexion) {
    if let Some(j) = coffre.journal() {
        let secret = c
            .oauth
            .as_ref()
            .and_then(|o| o["client"]["secret"].as_str());
        let valeurs = [Some(c.acces.as_str()), c.rafraichi.as_deref(), secret];
        let nommer = |v: &str| (service.to_string(), v.to_string());
        j.cacher(
            &valeurs
                .into_iter()
                .flatten()
                .map(nommer)
                .collect::<Vec<_>>(),
        );
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::Arc;

    use binome_store::coffre::{Trousseau, TrousseauMemoire};

    use super::*;

    fn banc() -> (Arc<TrousseauMemoire>, Coffre) {
        let t = Arc::new(TrousseauMemoire::default());
        (t.clone(), Coffre::new(t))
    }

    fn pleine() -> Connexion {
        Connexion {
            acces: "jeton-secret".into(),
            rafraichi: Some("suite-secrete".into()),
            expire: Some(1_800_000_000),
            compte: Some("ada".into()),
            portees: vec!["repo".into()],
            oauth: Some(serde_json::json!({ "client": { "secret": "tres-secret" } })),
        }
    }

    #[tokio::test]
    async fn a_connection_is_kept_replaced_and_forgotten() {
        let (t, c) = banc();
        assert_eq!(lire(&c, "github").await, Ok(None));
        poser(&c, "github", &pleine()).await.unwrap();
        assert_eq!(lire(&c, "github").await, Ok(Some(pleine())));
        assert_eq!(lire(&c, "google").await, Ok(None), "chacun la sienne");
        let simple = Connexion {
            acces: "autre-jeton".into(),
            ..Connexion::default()
        };
        poser(&c, "github", &simple).await.unwrap();
        assert_eq!(
            t.read("connexion/github").unwrap().unwrap(),
            r#"{"acces":"autre-jeton"}"#
        );
        assert_eq!(lire(&c, "github").await, Ok(Some(simple)));
        retirer(&c, "github").await.unwrap();
        retirer(&c, "github").await.unwrap();
        assert_eq!(lire(&c, "github").await, Ok(None));
    }

    #[tokio::test]
    async fn an_unreadable_connection_says_so_without_a_value() {
        let (t, c) = banc();
        t.write("connexion/github", r#"{"acces":{"x":"jeton-secret"}}"#)
            .unwrap();
        assert_eq!(
            lire(&c, "github").await,
            Err("La connexion à « github » est illisible : relie-le de nouveau.".into())
        );
    }

    #[tokio::test]
    async fn a_service_has_a_plain_name() {
        let (_, c) = banc();
        for ok in ["github", "mcp-2", &"a".repeat(40)] {
            assert_eq!(lire(&c, ok).await, Ok(None), "{ok}");
        }
        for non in ["", "GitHub", "a/b", "a b", "é", &"a".repeat(41)] {
            let refus = Err(format!("« {non} » n'est pas un nom de service."));
            assert_eq!(lire(&c, non).await.map(|_| ()), refus);
            assert_eq!(poser(&c, non, &pleine()).await, refus);
            assert_eq!(retirer(&c, non).await, refus);
        }
    }

    #[tokio::test]
    async fn no_value_is_printed_nor_written_in_the_journal() {
        let dit = format!("{:?}", pleine());
        assert!(dit.contains("ada") && !dit.contains("secret"), "{dit}");

        for reecrit in [false, true] {
            let dossier = tempfile::tempdir().unwrap();
            let journal = Arc::new(crate::Journal::new(dossier.path(), None, 1));
            let (t, c) = banc();
            c.noter_dans(Arc::clone(&journal));
            if reecrit {
                poser(&c, "github", &pleine()).await.unwrap();
            } else {
                // Posée lors d'un lancement d'avant.
                let texte = serde_json::to_string(&pleine()).unwrap();
                t.write("connexion/github", &texte).unwrap();
                lire(&c, "github").await.unwrap();
            }
            writeln!(&*journal, "jeton-secret puis suite-secrete, tres-secret").unwrap();
            let ecrit = journal.lire();
            assert!(
                ecrit.contains("[secret github] puis [secret github], [secret github]"),
                "{ecrit}"
            );
        }
    }
}
