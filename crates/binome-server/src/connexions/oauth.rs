//! La connexion par la page d'un service : le parcours OAuth 2.1 des serveurs
//! MCP distants (découverte, enregistrement, PKCE, échange, renouvellement).
//! Rien ici ne garde quoi que ce soit : voir [`super::liaisons`].

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use binome_langue::tr;
use binome_store::serveurs_mcp::{Adresse, adresse};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// Une réponse plus grosse n'est pas celle d'un service honnête.
const REPONSE_MAX: usize = 1_048_576;
const DELAI: std::time::Duration = std::time::Duration::from_secs(20);

/// Comment Binome se présente au service.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Client {
    pub(crate) id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) secret: Option<String>,
    /// Le secret va dans l'en-tête `Authorization`, pas dans la demande.
    #[serde(default)]
    pub(crate) en_tete: bool,
}

/// Le site qui connecte, tel qu'il se décrit.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Emetteur {
    pub(crate) nom: String,
    pub(crate) page: String,
    pub(crate) jetons: String,
    #[serde(default)]
    pub(crate) enregistrement: Option<String>,
    #[serde(default)]
    pub(crate) revocation: Option<String>,
    /// Il promet de signer ses retours (RFC 9207).
    #[serde(default)]
    pub(crate) signe: bool,
    #[serde(default)]
    pub(crate) portees: Vec<String>,
    /// Les façons de se présenter qu'il accepte.
    #[serde(default)]
    pub(crate) presentations: Vec<String>,
}

/// Ce qu'un serveur MCP dit de sa connexion.
pub(crate) struct Decouverte {
    pub(crate) emetteur: Emetteur,
    /// Ce pour quoi le jeton sera demandé.
    pub(crate) ressource: String,
    pub(crate) portees: Vec<String>,
}

/// Les jetons rendus par le service.
pub(crate) struct Jetons {
    pub(crate) acces: String,
    pub(crate) rafraichi: Option<String>,
    pub(crate) duree: Option<i64>,
    /// Ce qui est permis, si le service le dit.
    pub(crate) portees: Option<Vec<String>>,
    pub(crate) compte: Option<String>,
}

/// Pourquoi un échange de jetons a échoué.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Echec {
    /// L'accès est retiré ou périmé : seul l'humain peut le refaire.
    Perdu,
    /// Autre chose : il se peut que cela remarche.
    Autre(String),
}

impl Echec {
    pub(crate) fn dire(self) -> String {
        match self {
            Self::Perdu => tr!("Le service a refusé cette connexion : recommence.").into(),
            Self::Autre(e) => e,
        }
    }
}

pub(crate) fn est_locale(url: &str) -> bool {
    adresse(url).as_ref().is_some_and(Adresse::est_locale)
}

/// Une adresse où un jeton peut aller : chiffrée, ou sur la machine même si
/// `local`. Un service distant ne nous envoie donc pas sur le PC.
pub(crate) fn sure(url: &str, local: bool) -> Result<Url, String> {
    let refus = || tr!("« {url} » n'est pas une adresse https:// sûre.");
    let u = Url::parse(url).map_err(|_| refus())?;
    let bonne = adresse(url).is_some() && u.fragment().is_none() && u.username().is_empty();
    let chiffree = u.scheme() == "https" && !est_locale(url);
    if bonne && (chiffree || local && est_locale(url)) {
        Ok(u)
    } else {
        Err(refus())
    }
}

/// Le client HTTP pour cette adresse : jamais de redirection, qui emmènerait un
/// jeton ailleurs ; le PC se joint sans le proxy du système.
pub(crate) fn client(url: &str, delai: std::time::Duration) -> Result<reqwest::Client, String> {
    let c = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(delai);
    let c = if est_locale(url) { c.no_proxy() } else { c };
    c.build().map_err(|e| e.to_string())
}

/// Le site d'une adresse, pour les messages.
fn site(url: &str) -> String {
    adresse(url).map_or_else(|| url.into(), |a| a.hote)
}

fn trop_longue(octets: usize) -> bool {
    octets > REPONSE_MAX
}

/// La réponse, si elle est en JSON et de taille raisonnable.
async fn lire_json(mut r: reqwest::Response) -> Option<Value> {
    let mut corps = Vec::new();
    while let Some(b) = r.chunk().await.ok()? {
        corps.extend_from_slice(&b);
        if trop_longue(corps.len()) {
            return None;
        }
    }
    serde_json::from_slice(&corps).ok()
}

async fn chercher(url: &Url) -> Result<Option<Value>, String> {
    let r = client(url.as_str(), DELAI)?
        .get(url.clone())
        .header("accept", "application/json")
        .send()
        .await
        .map_err(|_| injoignable(url.as_str()))?;
    Ok(if r.status().is_success() {
        lire_json(r).await
    } else {
        None
    })
}

fn injoignable(url: &str) -> String {
    tr!("{} ne répond pas.", site(url))
}

/// Le paramètre `nom` d'un en-tête `WWW-Authenticate`.
fn parametre(entete: &str, nom: &str) -> Option<String> {
    let debut = format!("{nom}=\"");
    entete
        .match_indices(&debut)
        // Pas la fin d'un autre nom.
        .find(|(i, _)| entete[..*i].ends_with([' ', ',', '\t']))
        .and_then(|(i, _)| entete[i + debut.len()..].split_once('"'))
        .map(|(v, _)| v.to_string())
}

fn textes(v: &Value) -> Vec<String> {
    let l = v.as_array().into_iter().flatten();
    l.filter_map(|t| t.as_str().map(String::from)).collect()
}

fn texte(v: &Value) -> Option<String> {
    v.as_str().map(String::from)
}

/// `base` avec `/.well-known/<quoi>` devant son chemin.
fn bien_connu(base: &Url, quoi: &str) -> Url {
    let mut u = base.clone();
    u.set_query(None);
    u.set_path(&format!(
        "/.well-known/{quoi}{}",
        base.path().trim_end_matches('/')
    ));
    u
}

fn sans_barre(t: &str) -> &str {
    t.strip_suffix('/').unwrap_or(t)
}

/// La ressource annoncée est-elle bien ce serveur ? Un autre site ne doit pas
/// obtenir un jeton en se faisant passer pour lui.
fn est_la_sienne(ressource: &str, serveur: &Url) -> bool {
    let Ok(r) = Url::parse(ressource) else {
        return false;
    };
    let chemin = r.path().trim_end_matches('/');
    let reste = serveur.path().strip_prefix(chemin);
    r.origin() == serveur.origin() && reste.is_some_and(|r| r.is_empty() || r.starts_with('/'))
}

/// Demande au serveur MCP qui connecte à lui, et avec quoi.
pub(crate) async fn decouvrir(url: &str) -> Result<Decouverte, String> {
    let local = est_locale(url);
    let serveur = sure(url, local)?;
    let r = client(url, DELAI)?
        .post(serveur.clone())
        .header("accept", "application/json, text/event-stream")
        .json(&crate::serveurs_essai::bonjour())
        .send()
        .await
        .map_err(|_| injoignable(url))?;
    if r.status().as_u16() == 404 {
        return Err(tr!(
            "{} ne connaît pas cette adresse : vérifie son chemin.",
            site(url)
        ));
    }
    let ouvert = r.status().is_success();
    let entete = r.headers().get("www-authenticate");
    let entete = entete.and_then(|v| v.to_str().ok()).unwrap_or_default();
    let demandees = parametre(entete, "scope");
    let mut pistes = Vec::new();
    if let Some(u) = parametre(entete, "resource_metadata") {
        pistes.push(sure(&u, local)?);
    }
    pistes.push(bien_connu(&serveur, "oauth-protected-resource"));
    let mut racine = serveur.clone();
    racine.set_path("");
    pistes.push(bien_connu(&racine, "oauth-protected-resource"));
    let mut fiche = Value::Null;
    for piste in pistes {
        if let Some(v) = chercher(&piste).await? {
            fiche = v;
            break;
        }
    }
    let ressource = texte(&fiche["resource"]).unwrap_or_else(|| url.to_string());
    if !est_la_sienne(&ressource, &serveur) {
        return Err(tr!(
            "{} se présente sous une autre adresse ({ressource}) : Binome ne s'y connecte pas.",
            site(url)
        ));
    }
    // Un serveur plus ancien ne dit rien : il connecte lui-même.
    let origine = racine.origin().ascii_serialization();
    let qui = textes(&fiche["authorization_servers"]).into_iter().next();
    let annonce = qui.is_some();
    let emetteur = match interroger(&qui.unwrap_or(origine), local).await {
        Err(_) if ouvert && !annonce => {
            return Err(tr!(
                "Ce service ne demande aucune connexion : ajoute son adresse dans « Serveurs MCP »."
            )
            .into());
        }
        e => e?,
    };
    let mut portees = match demandees {
        Some(d) => d.split_whitespace().map(String::from).collect(),
        None => textes(&fiche["scopes_supported"]),
    };
    let hors_ligne = "offline_access".to_string();
    if emetteur.portees.contains(&hors_ligne) && !portees.contains(&hors_ligne) {
        portees.push(hors_ligne);
    }
    Ok(Decouverte {
        emetteur,
        ressource,
        portees,
    })
}

/// Lit la fiche du site qui connecte, et la vérifie.
pub(crate) async fn interroger(emetteur: &str, local: bool) -> Result<Emetteur, String> {
    let base = sure(emetteur, local)?;
    let mut pistes = vec![
        bien_connu(&base, "oauth-authorization-server"),
        bien_connu(&base, "openid-configuration"),
    ];
    if base.path() != "/" {
        let mut fin = base.clone();
        fin.set_path(&format!(
            "{}/.well-known/openid-configuration",
            sans_barre(base.path())
        ));
        pistes.push(fin);
    }
    let mut fiche = None;
    for piste in pistes {
        fiche = chercher(&piste).await?;
        if fiche.is_some() {
            break;
        }
    }
    let fiche = fiche.ok_or_else(|| {
        tr!(
            "{} ne dit pas comment s'y connecter : Binome ne sait pas le relier.",
            site(emetteur)
        )
    })?;
    let nom = texte(&fiche["issuer"]).unwrap_or_default();
    if sans_barre(&nom) != sans_barre(emetteur) {
        return Err(tr!(
            "{} se présente sous un autre nom ({nom}) : Binome ne s'y connecte pas.",
            site(emetteur)
        ));
    }
    if !textes(&fiche["code_challenge_methods_supported"]).contains(&"S256".into()) {
        return Err(tr!(
            "{} ne protège pas assez sa connexion (PKCE) : Binome ne s'y connecte pas.",
            site(emetteur)
        ));
    }
    let point = |cle: &str| -> Result<Option<String>, String> {
        let p = texte(&fiche[cle]);
        p.map(|u| sure(&u, local).map(String::from)).transpose()
    };
    let exige =
        |cle: &str| point(cle)?.ok_or_else(|| tr!("{} ne donne pas sa page.", site(emetteur)));
    Ok(Emetteur {
        page: exige("authorization_endpoint")?,
        jetons: exige("token_endpoint")?,
        enregistrement: point("registration_endpoint")?,
        revocation: point("revocation_endpoint")?,
        signe: fiche["authorization_response_iss_parameter_supported"] == true,
        portees: textes(&fiche["scopes_supported"]),
        presentations: textes(&fiche["token_endpoint_auth_methods_supported"]),
        nom,
    })
}

/// Se fait connaître du service, pour des retours à `retour`. `Ok(None)` : il
/// ne l'accepte pas de lui-même.
pub(crate) async fn enregistrer(e: &Emetteur, retour: &str) -> Result<Option<Client>, String> {
    let Some(ou) = &e.enregistrement else {
        return Ok(None);
    };
    let sait = |m: &str| e.presentations.iter().any(|p| p == m);
    let presentation = if e.presentations.is_empty() || sait("none") {
        "none"
    } else if sait("client_secret_post") {
        "client_secret_post"
    } else {
        "client_secret_basic"
    };
    let r = client(ou, DELAI)?
        .post(ou)
        .json(&json!({
            "client_name": "Binome",
            "redirect_uris": [retour],
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": presentation,
        }))
        .send()
        .await
        .map_err(|_| injoignable(ou))?;
    let bon = r.status().is_success();
    let v = lire_json(r).await.unwrap_or_default();
    let id = texte(&v["client_id"]).filter(|_| bon).ok_or_else(|| {
        let raison = texte(&v["error_description"]).or(texte(&v["error"]));
        match raison {
            Some(r) => tr!("{} n'a pas accepté Binome : {r}.", site(ou)),
            None => tr!("{} n'a pas accepté Binome.", site(ou)),
        }
    })?;
    let choisie = texte(&v["token_endpoint_auth_method"]);
    Ok(Some(Client {
        id,
        secret: texte(&v["client_secret"]),
        en_tete: choisie.as_deref().unwrap_or(presentation) == "client_secret_basic",
    }))
}

/// L'empreinte S256 d'un vérificateur PKCE.
fn defi(verificateur: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verificateur.as_bytes()))
}

/// Ce qu'il faut pour demander l'accord de l'humain.
pub(crate) struct Demande<'a> {
    pub(crate) client: &'a str,
    pub(crate) retour: &'a str,
    pub(crate) portees: &'a [String],
    pub(crate) ressource: Option<&'a str>,
    pub(crate) etat: &'a str,
    pub(crate) verificateur: &'a str,
}

/// La page du service où l'humain donne son accord.
pub(crate) fn page(e: &Emetteur, d: &Demande) -> Result<String, String> {
    let mut u = Url::parse(&e.page).map_err(|e| e.to_string())?;
    {
        let mut q = u.query_pairs_mut();
        q.append_pair("response_type", "code")
            .append_pair("client_id", d.client)
            .append_pair("redirect_uri", d.retour)
            .append_pair("state", d.etat)
            .append_pair("code_challenge", &defi(d.verificateur))
            .append_pair("code_challenge_method", "S256")
            .append_pair("prompt", "consent");
        if !d.portees.is_empty() {
            q.append_pair("scope", &d.portees.join(" "));
        }
        match d.ressource {
            Some(r) => q.append_pair("resource", r),
            // Google : sans cela, l'accès ne vivrait qu'une heure.
            None => q.append_pair("access_type", "offline"),
        };
    }
    Ok(u.into())
}

/// Présente `champs` à l'adresse des jetons.
async fn demander(
    ou: &str,
    c: &Client,
    ressource: Option<&str>,
    champs: &[(&str, &str)],
) -> Result<Jetons, Echec> {
    let autre = Echec::Autre;
    let mut champs = champs.to_vec();
    champs.extend(ressource.map(|r| ("resource", r)));
    let mut r = client(ou, DELAI)
        .map_err(autre)?
        .post(ou)
        .header("accept", "application/json")
        .header("content-type", "application/x-www-form-urlencoded");
    match &c.secret {
        Some(s) if c.en_tete => {
            let code = |t: &str| -> String {
                url::form_urlencoded::byte_serialize(t.as_bytes()).collect()
            };
            r = r.basic_auth(code(&c.id), Some(code(s)));
        }
        secret => {
            champs.push(("client_id", &c.id));
            champs.extend(secret.as_deref().map(|s| ("client_secret", s)));
        }
    }
    let corps = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(champs)
        .finish();
    let recu = r
        .body(corps)
        .send()
        .await
        .map_err(|_| Echec::Autre(injoignable(ou)))?;
    let (bon, code) = (recu.status().is_success(), recu.status().as_u16());
    let v = lire_json(recu).await.unwrap_or_default();
    match texte(&v["access_token"]).filter(|_| bon) {
        Some(acces) => Ok(Jetons {
            acces,
            rafraichi: texte(&v["refresh_token"]),
            duree: v["expires_in"].as_i64(),
            portees: v["scope"]
                .as_str()
                .map(|s| s.split_whitespace().map(String::from).collect()),
            compte: compte(&v),
        }),
        None if v["error"] == "invalid_grant" => Err(Echec::Perdu),
        None => Err(Echec::Autre(tr!(
            "{} refuse la connexion : {}.",
            site(ou),
            texte(&v["error_description"])
                .or(texte(&v["error"]))
                .unwrap_or_else(|| format!("erreur {code}"))
                .trim_end_matches('.')
        ))),
    }
}

/// À qui est ce compte, pour le montrer. Le jeton d'identité arrive droit du
/// service, en HTTPS : sa signature n'apprendrait rien de plus.
fn compte(v: &Value) -> Option<String> {
    let courriel = || {
        let corps = v["id_token"].as_str()?.split('.').nth(1)?;
        let octets = URL_SAFE_NO_PAD.decode(corps).ok()?;
        texte(&serde_json::from_slice::<Value>(&octets).ok()?["email"])
    };
    courriel().or(texte(&v["workspace_name"]))
}

pub(crate) async fn echanger(
    ou: &str,
    c: &Client,
    ressource: Option<&str>,
    code: &str,
    retour: &str,
    verificateur: &str,
) -> Result<Jetons, Echec> {
    let champs = [
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", retour),
        ("code_verifier", verificateur),
    ];
    demander(ou, c, ressource, &champs).await
}

pub(crate) async fn renouveler(
    ou: &str,
    c: &Client,
    ressource: Option<&str>,
    rafraichi: &str,
) -> Result<Jetons, Echec> {
    let champs = [
        ("grant_type", "refresh_token"),
        ("refresh_token", rafraichi),
    ];
    demander(ou, c, ressource, &champs).await
}

/// Rend l'accès au service. Un service muet n'empêche pas de l'oublier ici.
pub(crate) async fn revoquer(ou: &str, c: &Client, jeton: &str) {
    let _ = demander(ou, c, None, &[("token", jeton)]).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn une_redirection_n_est_jamais_suivie() {
        use axum::{Router, response::Redirect, routing::get};
        let routes = Router::new()
            .route("/", get(|| async { Redirect::temporary("/ailleurs") }))
            .route("/ailleurs", get(|| async { "le jeton est arrivé" }));
        let prise = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", prise.local_addr().unwrap());
        tokio::spawn(async { axum::serve(prise, routes).await });
        let c = client(&url, Duration::from_secs(20)).unwrap();
        assert_eq!(c.get(&url).send().await.unwrap().status(), 307);
    }

    #[tokio::test]
    async fn un_service_muet_ne_retient_pas_binome() {
        // La prise accepte la connexion, puis ne répond jamais.
        let prise = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", prise.local_addr().unwrap());
        let c = client(&url, Duration::from_millis(50)).unwrap();
        let essai = tokio::time::timeout(Duration::from_secs(20), c.get(&url).send());
        assert!(essai.await.expect("abandonné").unwrap_err().is_timeout());
    }

    #[test]
    fn un_jeton_ne_va_qu_a_une_adresse_sure() {
        for bonne in ["https://a.fr", "https://a.fr:8443/mcp?x=1"] {
            assert!(sure(bonne, false).is_ok(), "{bonne}");
            assert!(sure(bonne, true).is_ok(), "{bonne}");
        }
        for locale in ["http://127.0.0.1:1/a", "http://localhost", "https://[::1]/"] {
            assert!(sure(locale, true).is_ok(), "{locale}");
            assert!(sure(locale, false).is_err(), "{locale}");
        }
        for non in [
            "http://a.fr",
            "ftp://a.fr",
            "javascript:alert(1)",
            "https://moi@a.fr",
            "https://a.fr/#x",
            "a.fr",
            "",
        ] {
            assert!(sure(non, true).is_err(), "{non}");
        }
    }

    #[test]
    fn une_reponse_a_une_taille() {
        assert!(!trop_longue(REPONSE_MAX) && trop_longue(REPONSE_MAX + 1));
    }

    #[test]
    fn l_en_tete_de_refus_se_lit() {
        let e = r#"Bearer realm="OAuth", resource_metadata="https://a/x", my_scope="non", scope="lire ecrire""#;
        assert_eq!(parametre(e, "scope").as_deref(), Some("lire ecrire"));
        assert_eq!(
            parametre(e, "resource_metadata").as_deref(),
            Some("https://a/x")
        );
        assert_eq!(parametre(e, "error"), None);
        assert_eq!(parametre("scope=\"collé", "scope"), None);
    }

    #[test]
    fn les_fiches_se_cherchent_devant_le_chemin() {
        let u = |t: &str| Url::parse(t).unwrap();
        let b = |t: &str| bien_connu(&u(t), "x").to_string();
        assert_eq!(b("https://a.fr"), "https://a.fr/.well-known/x");
        assert_eq!(b("https://a.fr/"), "https://a.fr/.well-known/x");
        assert_eq!(b("https://a.fr/mcp/?q=1"), "https://a.fr/.well-known/x/mcp");
    }

    #[test]
    fn un_service_ne_se_fait_pas_passer_pour_un_autre() {
        let s = Url::parse("https://a.fr/mcp/v1").unwrap();
        for oui in ["https://a.fr/mcp/v1", "https://a.fr", "https://a.fr/mcp/"] {
            assert!(est_la_sienne(oui, &s), "{oui}");
        }
        for non in [
            "https://b.fr/mcp/v1",
            "http://a.fr/mcp/v1",
            "https://a.fr/mc",
            "https://a.fr/autre",
            "rien",
        ] {
            assert!(!est_la_sienne(non, &s), "{non}");
        }
    }

    #[test]
    fn le_defi_est_celui_de_la_norme() {
        // L'exemple de la RFC 7636, annexe B.
        assert_eq!(
            defi("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn le_compte_se_montre_s_il_est_dit() {
        let corps = URL_SAFE_NO_PAD.encode(r#"{"email":"ada@exemple.fr"}"#);
        let v = json!({ "id_token": format!("e.{corps}.s"), "workspace_name": "Atelier" });
        assert_eq!(compte(&v).as_deref(), Some("ada@exemple.fr"));
        for sans in [json!("abime"), json!("e.%.s"), Value::Null] {
            let v = json!({ "id_token": sans, "workspace_name": "Atelier" });
            assert_eq!(compte(&v).as_deref(), Some("Atelier"));
        }
        assert_eq!(compte(&json!({})), None);
    }
}
