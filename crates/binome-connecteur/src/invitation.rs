//! Ce que l'humain copie du serveur vers son PC : où est le serveur, comment
//! le reconnaître, et un code qui ne sert qu'une fois.

use std::fmt;
use std::str::FromStr;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use binome_langue::tr;
use serde::{Deserialize, Serialize};
use tokio_tungstenite::tungstenite::http::Uri;

use crate::{Empreinte, Erreur};

/// L'adresse d'un serveur Binome, `https://binome.exemple.net:8443`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct Adresse {
    pub https: bool,
    /// Un nom, ou une adresse IP (entre crochets en IPv6).
    pub hote: String,
    pub port: u16,
}

impl Adresse {
    /// L'hôte tel qu'on s'y connecte : sans les crochets d'une adresse IPv6.
    pub(crate) fn hote_nu(&self) -> &str {
        self.hote.trim_matches(['[', ']'])
    }
}

impl fmt::Display for Adresse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let schema = if self.https { "https" } else { "http" };
        write!(f, "{schema}://{}:{}", self.hote, self.port)
    }
}

impl FromStr for Adresse {
    type Err = Erreur;

    fn from_str(s: &str) -> Result<Self, Erreur> {
        let faux = Erreur::Invitation;
        let uri: Uri = s
            .parse()
            .map_err(|_| faux(tr!("l'adresse est mal écrite")))?;
        let https = match uri.scheme_str() {
            Some("https") => true,
            Some("http") => false,
            _ => return Err(faux(tr!("l'adresse doit commencer par https://"))),
        };
        let autorite = uri
            .authority()
            .ok_or(faux(tr!("l'adresse n'a pas d'hôte")))?;
        if autorite.as_str().contains('@') || uri.path() != "/" || uri.query().is_some() {
            return Err(faux(tr!(
                "l'adresse ne doit contenir qu'un hôte et un port"
            )));
        }
        if autorite.host().is_empty() {
            return Err(faux(tr!("l'adresse n'a pas d'hôte")));
        }
        Ok(Self {
            https,
            hote: autorite.host().to_owned(),
            port: match (autorite.port(), https) {
                (Some(p), _) => p.as_u16(),
                (None, true) => 443,
                (None, false) => 80,
            },
        })
    }
}

impl From<Adresse> for String {
    fn from(a: Adresse) -> Self {
        a.to_string()
    }
}

impl TryFrom<String> for Adresse {
    type Error = Erreur;

    fn try_from(s: String) -> Result<Self, Erreur> {
        s.parse()
    }
}

/// Le code d'une inscription : 128 bits au hasard, donc rien à deviner.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Code(pub(crate) [u8; 16]);

impl fmt::Debug for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Code(…)")
    }
}

/// `https://hôte:port#…` : l'empreinte du serveur et le code suivent le `#`,
/// qu'un navigateur n'envoie jamais.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invitation {
    pub adresse: Adresse,
    pub serveur: Empreinte,
    pub(crate) code: Code,
}

impl fmt::Display for Invitation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let secret = [&self.serveur.0[..], &self.code.0].concat();
        write!(f, "{}#{}", self.adresse, URL_SAFE_NO_PAD.encode(secret))
    }
}

impl FromStr for Invitation {
    type Err = Erreur;

    fn from_str(s: &str) -> Result<Self, Erreur> {
        let (adresse, secret) = s
            .trim()
            .split_once('#')
            .ok_or(Erreur::Invitation(tr!("il manque la partie après #")))?;
        let coupee = || Erreur::Invitation(tr!("elle semble coupée, copie-la en entier"));
        let octets = URL_SAFE_NO_PAD.decode(secret).map_err(|_| coupee())?;
        let octets: [u8; 48] = octets.try_into().map_err(|_| coupee())?;
        let (serveur, code) = octets.split_at(32);
        Ok(Self {
            adresse: adresse.parse()?,
            serveur: Empreinte(serveur.try_into().expect("32 octets")),
            code: Code(code.try_into().expect("16 octets")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invitation() -> Invitation {
        Invitation {
            adresse: "https://binome.exemple.net".parse().unwrap(),
            serveur: Empreinte::de(b"serveur"),
            code: Code([7; 16]),
        }
    }

    #[test]
    fn se_copie_et_se_relit() {
        let i = invitation();
        let texte = i.to_string();
        assert!(
            texte.starts_with("https://binome.exemple.net:443#"),
            "{texte}"
        );
        assert_eq!(format!(" {texte}\n").parse::<Invitation>().unwrap(), i);
    }

    #[test]
    fn coupee_elle_le_dit() {
        let texte = invitation().to_string();
        let faux = |t: &str| t.parse::<Invitation>().unwrap_err().to_string();
        assert!(faux(&texte[..texte.len() - 4]).contains("coupée"));
        assert!(faux(&format!("{texte}é")).contains("coupée"));
        assert!(faux("https://binome.exemple.net").contains("après #"));
    }

    #[test]
    fn le_code_ne_s_affiche_pas() {
        assert_eq!(format!("{:?}", invitation().code), "Code(…)");
    }

    #[test]
    fn les_adresses() {
        for (saisie, lue, nu) in [
            ("https://a.b", "https://a.b:443", "a.b"),
            ("http://localhost", "http://localhost:80", "localhost"),
            ("https://a.b:8443/", "https://a.b:8443", "a.b"),
            ("https://[::1]:9", "https://[::1]:9", "::1"),
        ] {
            let a: Adresse = saisie.parse().unwrap();
            assert_eq!(a.to_string(), lue);
            assert_eq!(a.hote_nu(), nu);
            let json = serde_json::to_string(&a).unwrap();
            assert_eq!(serde_json::from_str::<Adresse>(&json).unwrap(), a);
        }
        for faux in [
            "a.b",
            "/x",
            "ftp://a.b",
            "https://u:p@a.b",
            "https://a.b/chemin",
            "https://a.b/?q",
            "https://:80",
            "https://a b",
            "",
        ] {
            assert!(faux.parse::<Adresse>().is_err(), "{faux}");
        }
    }
}
