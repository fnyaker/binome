//! La clé d'une machine, ou du serveur. Elle ne quitte jamais son disque :
//! l'autre bout ne connaît que l'empreinte du certificat.

use std::fmt;
use std::io;
use std::path::Path;

use rcgen::{CertificateParams, DnType, KeyPair};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};

use crate::{Empreinte, Erreur, Result, prive};

pub struct Identite {
    pub(crate) certificat: CertificateDer<'static>,
    pub(crate) cle: PrivateKeyDer<'static>,
    pem: String,
}

impl Clone for Identite {
    fn clone(&self) -> Self {
        Self {
            certificat: self.certificat.clone(),
            cle: self.cle.clone_key(),
            pem: self.pem.clone(),
        }
    }
}

impl fmt::Debug for Identite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Identite({})", self.empreinte())
    }
}

impl Identite {
    /// Une clé neuve et son certificat, signé par elle-même : personne d'autre
    /// n'a à s'en porter garant, l'empreinte suffit.
    pub fn nouvelle() -> Result<Self> {
        let faire = || {
            let cle = KeyPair::generate()?;
            let mut p = CertificateParams::default();
            p.distinguished_name.push(DnType::CommonName, "Binome");
            Ok(p.self_signed(&cle)?.pem() + &cle.serialize_pem())
        };
        let pem = faire().map_err(|e: rcgen::Error| Erreur::Chiffrement(e.to_string()))?;
        Self::depuis_pem(pem)
    }

    pub fn depuis_pem(pem: String) -> Result<Self> {
        let rate = |e: rustls::pki_types::pem::Error| Erreur::Chiffrement(e.to_string());
        Ok(Self {
            certificat: CertificateDer::from_pem_slice(pem.as_bytes()).map_err(rate)?,
            cle: PrivateKeyDer::from_pem_slice(pem.as_bytes()).map_err(rate)?,
            pem,
        })
    }

    /// Le certificat et la clé privée, à garder dans un endroit sûr.
    pub fn pem(&self) -> &str {
        &self.pem
    }

    /// Lit l'identité gardée dans `chemin`, faite la première fois.
    pub fn du_fichier(chemin: &Path) -> Result<Self> {
        match std::fs::read_to_string(chemin) {
            Ok(pem) => Self::depuis_pem(pem),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let neuve = Self::nouvelle()?;
                prive::ecrire(chemin, neuve.pem.as_bytes())?;
                Ok(neuve)
            }
            Err(e) => Err(e.into()),
        }
    }

    pub fn empreinte(&self) -> Empreinte {
        Empreinte::de(&self.certificat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_garde_et_se_relit() {
        let d = tempfile::tempdir().unwrap();
        let chemin = d.path().join("serveur.pem");
        let a = Identite::du_fichier(&chemin).unwrap();
        let b = Identite::du_fichier(&chemin).unwrap();
        assert_eq!(a.empreinte(), b.empreinte());
        assert_ne!(a.empreinte(), Identite::nouvelle().unwrap().empreinte());
    }

    #[test]
    fn un_fichier_abime_n_est_pas_remplace() {
        let d = tempfile::tempdir().unwrap();
        let chemin = d.path().join("serveur.pem");
        std::fs::write(&chemin, "abîmé").unwrap();
        assert!(Identite::du_fichier(&chemin).is_err());
        assert_eq!(std::fs::read_to_string(&chemin).unwrap(), "abîmé");
        std::fs::write(&chemin, [0xff, 0xfe]).unwrap();
        assert!(Identite::du_fichier(&chemin).is_err());
        assert_eq!(std::fs::read(&chemin).unwrap(), [0xff, 0xfe]);
        // Un dossier à la place du fichier : l'erreur se dit aussi.
        assert!(Identite::du_fichier(d.path()).is_err());
    }

    #[test]
    fn la_cle_ne_s_affiche_pas() {
        let i = Identite::nouvelle().unwrap();
        assert_eq!(format!("{i:?}"), format!("Identite({})", i.empreinte()));
    }
}
