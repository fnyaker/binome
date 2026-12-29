//! Une empreinte SHA-256 : celle d'un certificat, d'un code ou d'un fichier.

use binome_langue::tr;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// 32 octets, écrits en hexadécimal minuscule.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct Empreinte(pub [u8; 32]);

impl Empreinte {
    pub fn de(octets: &[u8]) -> Self {
        Self(Sha256::digest(octets).into())
    }
}

impl fmt::Display for Empreinte {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|o| write!(f, "{o:02x}"))
    }
}

impl fmt::Debug for Empreinte {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl From<Empreinte> for String {
    fn from(e: Empreinte) -> Self {
        e.to_string()
    }
}

/// Le texte n'est pas une empreinte.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("{}", tr!("empreinte illisible : 64 chiffres hexadécimaux minuscules attendus"))]
pub struct Illisible;

impl FromStr for Empreinte {
    type Err = Illisible;

    /// Une seule écriture par empreinte : elle sert de nom de fichier.
    fn from_str(s: &str) -> Result<Self, Illisible> {
        let chiffre = |c: u8| match c {
            b'0'..=b'9' => Ok(c - b'0'),
            b'a'..=b'f' => Ok(c - b'a' + 10),
            _ => Err(Illisible),
        };
        let texte: &[u8; 64] = s.as_bytes().try_into().map_err(|_| Illisible)?;
        let mut octets = [0; 32];
        for (o, paire) in octets.iter_mut().zip(texte.as_chunks().0) {
            let [haut, bas] = *paire;
            *o = chiffre(haut)? * 16 + chiffre(bas)?;
        }
        Ok(Self(octets))
    }
}

impl TryFrom<String> for Empreinte {
    type Error = Illisible;

    fn try_from(s: String) -> Result<Self, Illisible> {
        s.parse()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn s_ecrit_et_se_relit() {
        let e = Empreinte::de(b"abc");
        assert_eq!(e.to_string(), ABC);
        assert_eq!(format!("{e:?}"), ABC);
        assert_eq!(ABC.parse(), Ok(e));
        let json = serde_json::to_string(&e).unwrap();
        assert_eq!(json, format!("\"{ABC}\""));
        assert_eq!(serde_json::from_str::<Empreinte>(&json).unwrap(), e);
    }

    #[test]
    fn une_autre_ecriture_est_refusee() {
        for faux in [
            &ABC[1..],
            &ABC.to_uppercase(),
            &ABC.replace('b', "g"),
            &ABC.replace('7', "/"),
            "",
        ] {
            assert_eq!(faux.parse::<Empreinte>(), Err(Illisible), "{faux}");
        }
        assert!(serde_json::from_str::<Empreinte>("\"../x\"").is_err());
    }
}
