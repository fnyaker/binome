//! Parler aux modèles d'images (docs/images.md § 4) : l'API d'OpenAI, que
//! parlent aussi des serveurs locaux, et celle de Gemini. Rien de ce qu'un
//! serveur répond n'est supposé juste ; sa clé ne sort pas d'une erreur.

use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use binome_images::Zone;
use binome_langue::tr;
use binome_store::coffre::Masque;
use binome_store::modeles_image::{ModeleImage, Sorte};
use reqwest::{RequestBuilder, StatusCode, Url};
use serde_json::{Value, json};

/// Un modèle local sur un PC sans grande carte graphique est lent.
const DELAI: Duration = Duration::from_secs(15 * 60);
/// « Essayer » ne crée rien : il répond vite, ou pas du tout.
const DELAI_ESSAI: Duration = Duration::from_secs(15);
/// Une image de 50 Mio, en base64, et ce qui l'entoure.
const MAX_REPONSE: usize = 72 * 1024 * 1024;
/// Au plus autant de lettres d'une réponse dans une erreur.
const MAX_DIT: usize = 300;
/// Au plus autant de modèles rendus par un essai.
const MAX_LISTE: usize = 200;

/// Les proportions voulues.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Forme {
    Carre,
    Paysage,
    Portrait,
}

impl Forme {
    /// La plus proche d'une image de cette taille.
    pub(crate) fn de((l, h): (u32, u32)) -> Forme {
        let rapport = f64::from(l) / f64::from(h);
        // À mi-chemin entre 1 et 1,5, dans les deux sens.
        if rapport > 1.22 {
            Forme::Paysage
        } else if rapport < 0.82 {
            Forme::Portrait
        } else {
            Forme::Carre
        }
    }

    fn taille(self) -> &'static str {
        match self {
            Forme::Carre => "1024x1024",
            Forme::Paysage => "1536x1024",
            Forme::Portrait => "1024x1536",
        }
    }

    fn proportions(self) -> &'static str {
        match self {
            Forme::Carre => "1:1",
            Forme::Paysage => "3:2",
            Forme::Portrait => "2:3",
        }
    }
}

/// Une image à changer, en PNG, et la zone où le faire.
pub(crate) struct Depart {
    pub(crate) png: Vec<u8>,
    /// La zone, et son masque en PNG.
    pub(crate) zone: Option<(Zone, Vec<u8>)>,
}

/// Ce qu'on demande au modèle.
pub(crate) struct Demande {
    pub(crate) description: String,
    pub(crate) forme: Forme,
    pub(crate) transparent: bool,
    pub(crate) depart: Option<Depart>,
}

/// Un modèle et sa clé.
pub(crate) struct Service {
    modele: ModeleImage,
    cle: Option<String>,
}

fn coupe(texte: &str) -> String {
    let net: Vec<&str> = texte.split_whitespace().collect();
    net.join(" ").chars().take(MAX_DIT).collect()
}

/// Ce qu'une réponse d'erreur dit d'elle-même.
fn dit(corps: &[u8]) -> String {
    let v: Value = serde_json::from_slice(corps).unwrap_or_default();
    // Gemini en rend parfois une liste.
    let v = v.get(0).unwrap_or(&v);
    let textes = [
        &v["error"]["message"],
        &v["error"],
        &v["message"],
        &v["detail"],
    ];
    match textes.iter().find_map(|t| t.as_str()) {
        Some(t) => coupe(t),
        None if v.is_null() => coupe(&String::from_utf8_lossy(corps)),
        None => String::new(),
    }
}

/// La dernière image d'une réponse de Gemini, où qu'elle soit.
fn derniere_image(v: &Value) -> Option<&str> {
    match v {
        Value::Array(l) => l.iter().rev().find_map(derniere_image),
        Value::Object(o) => {
            let image = o
                .get("mime_type")
                .or_else(|| o.get("mimeType"))
                .and_then(Value::as_str)
                .is_some_and(|t| t.starts_with("image/"));
            match o.get("data").and_then(Value::as_str) {
                Some(d) if image => Some(d),
                _ => o.values().rev().find_map(derniere_image),
            }
        }
        _ => None,
    }
}

/// Le dernier texte d'une réponse de Gemini : souvent la raison d'un refus.
fn dernier_texte(v: &Value) -> Option<&str> {
    match v {
        Value::Array(l) => l.iter().rev().find_map(dernier_texte),
        Value::Object(o) => match o.get("text").and_then(Value::as_str) {
            Some(t) => Some(t),
            None => o.values().rev().find_map(dernier_texte),
        },
        _ => None,
    }
}

/// Le nom d'un modèle fait-il penser à des images ?
fn d_images(sorte: Sorte, nom: &str) -> bool {
    let nom = nom.to_lowercase();
    match sorte {
        Sorte::Openai => nom.contains("image") || nom.contains("dall-e"),
        Sorte::Gemini => ["image", "banana"].iter().any(|m| nom.contains(m)),
    }
}

/// À un modèle qui ne prend pas de masque, la zone se dit.
fn avec_zone(description: &str, z: Zone) -> String {
    let p = |n: f64| (n * 100.0).round();
    tr!(
        "{description}\n\nNe change que le rectangle qui va de {} % à {} % de la largeur (depuis la gauche) et de {} % à {} % de la hauteur (depuis le haut). Garde tout le reste identique, au même endroit, avec la même lumière.",
        p(z.x),
        p(z.x + z.largeur),
        p(z.y),
        p(z.y + z.hauteur)
    )
}

impl Service {
    pub(crate) fn nouveau(modele: ModeleImage, cle: Option<String>) -> Service {
        Service { modele, cle }
    }

    /// Sans la clé, où que le serveur la répète.
    fn sans_cle(&self, texte: String) -> String {
        let cle = self.cle.iter().map(|c| (tr!("clé").to_string(), c.clone()));
        Masque::new(cle.collect()).mask(&texte)
    }

    fn client(&self, delai: Duration) -> Result<reqwest::Client, String> {
        let mut c = reqwest::Client::builder()
            .timeout(delai)
            .connect_timeout(Duration::from_secs(15))
            // Une redirection emmènerait la clé et l'image ailleurs.
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("binome");
        if self.modele.est_local() {
            c = c.no_proxy();
        }
        c.build().map_err(|e| tr!("Connexion impossible : {e}."))
    }

    fn adresse(&self, route: &str) -> String {
        format!("{}/{route}", self.modele.adresse)
    }

    /// Envoie, et rend la réponse si elle est bonne.
    async fn envoyer(&self, requete: RequestBuilder) -> Result<Vec<u8>, String> {
        let nom = &self.modele.nom;
        let requete = match (&self.cle, self.modele.sorte) {
            (None, _) => requete,
            (Some(c), Sorte::Openai) => requete.bearer_auth(c),
            (Some(c), Sorte::Gemini) => requete.header("x-goog-api-key", c),
        };
        let coupee = |e: reqwest::Error| {
            if e.is_timeout() {
                tr!("« {nom} » n'a pas répondu à temps.")
            } else if e.is_connect() {
                tr!(
                    "« {nom} » ne répond pas à {} : est-il lancé ?",
                    self.modele.adresse
                )
            } else {
                tr!("L'échange avec « {nom} » s'est coupé.")
            }
        };
        let mut reponse = requete.send().await.map_err(coupee)?;
        let statut = reponse.status();
        let mut corps = Vec::new();
        while let Some(bout) = reponse.chunk().await.map_err(coupee)? {
            corps.extend_from_slice(&bout);
            if corps.len() > MAX_REPONSE {
                return Err(tr!("« {nom} » a rendu une réponse trop lourde."));
            }
        }
        if statut.is_success() {
            return Ok(corps);
        }
        let quoi = match statut {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN if self.cle.is_none() => {
                tr!("demande une clé")
            }
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => tr!("refuse cette clé"),
            StatusCode::NOT_FOUND => tr!("ne connaît pas ce modèle, ou cette adresse"),
            StatusCode::TOO_MANY_REQUESTS => tr!("dit que la limite est atteinte"),
            s if s.is_redirection() => tr!("renvoie ailleurs : donne la vraie adresse"),
            s if s.is_server_error() => tr!("a rencontré une erreur"),
            _ => tr!("a refusé"),
        };
        let dit = dit(&corps);
        let suite = if dit.is_empty() {
            format!(" (erreur {})", statut.as_u16())
        } else {
            format!(" : {dit}")
        };
        Err(self.sans_cle(format!("« {nom} » {quoi}{suite}")))
    }

    async fn json(&self, requete: RequestBuilder) -> Result<Value, String> {
        let corps = self.envoyer(requete).await?;
        serde_json::from_slice(&corps)
            .map_err(|_| tr!("« {} » n'a pas rendu ce qui était attendu : l'adresse est-elle celle d'une API d'images ?", self.modele.nom))
    }

    /// Les modèles du serveur, ceux d'images si leur nom le dit.
    pub(crate) async fn modeles(&self) -> Result<Vec<String>, String> {
        let client = self.client(DELAI_ESSAI)?;
        let sorte = self.modele.sorte;
        let (route, liste, champ) = match sorte {
            Sorte::Openai => ("models", "data", "id"),
            Sorte::Gemini => ("models?pageSize=1000", "models", "name"),
        };
        let v = self.json(client.get(self.adresse(route))).await?;
        let noms: Vec<String> = v[liste]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| m[champ].as_str())
            .map(|n| n.strip_prefix("models/").unwrap_or(n).to_string())
            .collect();
        let images: Vec<String> = noms
            .iter()
            .filter(|n| d_images(sorte, n))
            .cloned()
            .collect();
        // Un serveur local nomme ses modèles comme il veut.
        let mut noms = if images.is_empty() || self.modele.est_local() {
            noms
        } else {
            images
        };
        noms.truncate(MAX_LISTE);
        Ok(noms)
    }

    /// L'image demandée, telle que le serveur la rend.
    pub(crate) async fn dessiner(&self, d: Demande) -> Result<Vec<u8>, String> {
        match self.modele.sorte {
            Sorte::Openai => self.par_openai(d).await,
            Sorte::Gemini => self.par_gemini(d).await,
        }
    }

    fn lire_base64(&self, texte: &str) -> Result<Vec<u8>, String> {
        STANDARD
            .decode(texte.trim())
            .map_err(|_| tr!("« {} » a rendu une image illisible.", self.modele.nom))
    }

    async fn par_openai(&self, d: Demande) -> Result<Vec<u8>, String> {
        let client = self.client(DELAI)?;
        let requete = match d.depart {
            None => {
                let mut corps = json!({
                    "model": self.modele.modele, "prompt": d.description,
                    "size": d.forme.taille(), "n": 1
                });
                if d.transparent {
                    corps["background"] = json!("transparent");
                    corps["output_format"] = json!("png");
                }
                client.post(self.adresse("images/generations")).json(&corps)
            }
            Some(depart) => {
                let png = |octets: Vec<u8>, nom: &str| {
                    reqwest::multipart::Part::bytes(octets)
                        .file_name(nom.to_string())
                        .mime_str("image/png")
                        .map_err(|e| e.to_string())
                };
                let mut f = reqwest::multipart::Form::new()
                    .text("model", self.modele.modele.clone())
                    .text("prompt", d.description)
                    .text("size", d.forme.taille())
                    .text("n", "1")
                    .part("image[]", png(depart.png, "image.png")?);
                if let Some((_, masque)) = depart.zone {
                    f = f.part("mask", png(masque, "masque.png")?);
                }
                client.post(self.adresse("images/edits")).multipart(f)
            }
        };
        let v = self.json(requete).await?;
        let image = &v["data"][0];
        if let Some(b64) = image["b64_json"].as_str() {
            return self.lire_base64(b64);
        }
        // Un serveur local range parfois l'image et n'en rend que l'adresse.
        match image["url"].as_str() {
            Some(url) => self.chercher(&client, url).await,
            None => Err(tr!("« {} » n'a pas rendu d'image.", self.modele.nom)),
        }
    }

    /// Une image que le serveur a rangée chez lui, et nulle part ailleurs.
    async fn chercher(&self, client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
        let origine = |u: &str| Url::parse(u).ok().map(|u| u.origin());
        if origine(url) != origine(&self.modele.adresse) {
            return Err(tr!(
                "« {} » a rendu l'adresse d'une image sur un autre site : Binome ne va pas l'y chercher.",
                self.modele.nom
            ));
        }
        self.envoyer(client.get(url)).await
    }

    async fn par_gemini(&self, d: Demande) -> Result<Vec<u8>, String> {
        let mut sortie = json!({
            "type": "image", "mime_type": "image/png", "aspect_ratio": d.forme.proportions()
        });
        if d.transparent {
            sortie["background"] = json!("transparent");
        }
        let entree = match d.depart {
            None => json!([{ "type": "text", "text": d.description }]),
            Some(depart) => {
                let texte = match &depart.zone {
                    Some((z, _)) => avec_zone(&d.description, *z),
                    None => d.description,
                };
                let data = STANDARD.encode(depart.png);
                json!([
                    { "type": "text", "text": texte },
                    { "type": "image", "mime_type": "image/png", "data": data }
                ])
            }
        };
        let corps = json!({
            "model": self.modele.modele, "input": entree, "response_format": sortie,
            // Rien ne reste chez le service pour une suite qui ne viendra pas.
            "store": false
        });
        let requete = self
            .client(DELAI)?
            .post(self.adresse("interactions"))
            .header("Api-Revision", "2026-05-20")
            .json(&corps);
        let v = self.json(requete).await?;
        let rendu = v
            .get("steps")
            .or_else(|| v.get("outputs"))
            .unwrap_or(&Value::Null);
        match derniere_image(rendu) {
            Some(b64) => self.lire_base64(b64),
            None => {
                let nom = &self.modele.nom;
                let raison = dernier_texte(rendu).map(coupe).filter(|t| !t.is_empty());
                Err(self.sans_cle(match raison {
                    Some(t) => tr!("« {nom} » n'a pas rendu d'image : {t}"),
                    None => tr!("« {nom} » n'a pas rendu d'image."),
                }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shape_is_the_closest_one() {
        for (taille, forme) in [
            ((100, 100), Forme::Carre),
            ((120, 100), Forme::Carre),
            ((100, 120), Forme::Carre),
            ((130, 100), Forme::Paysage),
            ((100, 130), Forme::Portrait),
            // Les bornes elles-mêmes restent carrées.
            ((122, 100), Forme::Carre),
            ((82, 100), Forme::Carre),
        ] {
            assert_eq!(Forme::de(taille), forme, "{taille:?}");
        }
        assert_eq!(Forme::Carre.proportions(), "1:1");
        assert_eq!(Forme::Portrait.taille(), "1024x1536");
    }

    #[test]
    fn a_slow_local_model_has_a_quarter_of_an_hour() {
        assert_eq!(DELAI, Duration::from_secs(900));
    }

    #[test]
    fn an_error_is_read_wherever_it_is() {
        for (corps, texte) in [
            (r#"{"error":{"message":"a\n  b"}}"#, "a b"),
            (r#"{"error":"clé"}"#, "clé"),
            (r#"{"message":"m"}"#, "m"),
            (r#"{"detail":"d"}"#, "d"),
            (r#"[{"error":{"message":"g"}}]"#, "g"),
            (r#"{"autre":1}"#, ""),
            ("page introuvable", "page introuvable"),
            ("", ""),
        ] {
            assert_eq!(dit(corps.as_bytes()), texte, "{corps}");
        }
        assert_eq!(dit("é".repeat(400).as_bytes()).chars().count(), 300);
    }

    #[test]
    fn the_last_image_of_an_answer_is_the_good_one() {
        let v = json!([
            { "type": "thought", "content": [{ "type": "image", "mime_type": "image/png", "data": "brouillon" }] },
            { "type": "model_output", "content": [
                { "type": "text", "text": "Voilà" },
                { "type": "image", "mimeType": "image/png", "data": "bonne" },
                { "type": "audio", "mime_type": "audio/wav", "data": "son" }
            ] }
        ]);
        assert_eq!(derniere_image(&v), Some("bonne"));
        assert_eq!(dernier_texte(&v), Some("Voilà"));
        assert_eq!(derniere_image(&json!({ "data": "x" })), None);
        assert_eq!(dernier_texte(&json!(["x", 3])), None);
    }

    #[test]
    fn a_zone_is_told_in_percents() {
        let z = Zone {
            x: 0.25,
            y: 0.1,
            largeur: 0.5,
            hauteur: 0.2,
        };
        let t = avec_zone("Un chat", z);
        assert!(t.starts_with("Un chat\n\n"), "{t}");
        assert!(t.contains("de 25 % à 75 % de la largeur"), "{t}");
        assert!(t.contains("de 10 % à 30 % de la hauteur"), "{t}");
    }

    #[test]
    fn image_models_are_told_apart_by_their_name() {
        assert!(d_images(Sorte::Openai, "gpt-Image-9"));
        assert!(!d_images(Sorte::Openai, "gpt-9"));
        assert!(d_images(Sorte::Gemini, "nano-banana"));
        assert!(!d_images(Sorte::Gemini, "gemini-pro"));
    }
}
