//! Les adresses qui lancent un flux depuis l'extérieur (voir `docs/flux.md`,
//! § 4). Un fichier par projet, hors de son dossier et hors du document : ni
//! un agent, ni une sauvegarde, ni une copie du projet ne l'emportent. Il ne
//! garde qu'une empreinte de chaque secret : le lire ne permet pas d'appeler.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{Result, Store, StoreError, id_valide};

const DOSSIER: &str = ".appels";
/// Une écriture à la fois : lire, changer, écrire.
static TOUR: Mutex<()> = Mutex::new(());

/// L'adresse d'un flux.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Adresse {
    /// SHA-256 du secret.
    empreinte: [u8; 32],
    pub cree: String,
    /// Le dernier appel reçu, à la minute près.
    #[serde(default)]
    pub dernier: Option<String>,
}

impl Adresse {
    pub fn nouvelle(secret: &str, cree: &str) -> Adresse {
        Adresse {
            empreinte: Sha256::digest(secret.as_bytes()).into(),
            cree: cree.into(),
            dernier: None,
        }
    }

    /// Est-ce ce secret ? Comparé à temps constant.
    pub fn est(&self, secret: &str) -> bool {
        let e: [u8; 32] = Sha256::digest(secret.as_bytes()).into();
        let ecart = e
            .iter()
            .zip(self.empreinte)
            .fold(0, |ecart, (a, b)| ecart | (a ^ b));
        ecart == 0
    }
}

impl Store {
    fn fichier_appels(&self, projet: &str) -> Result<PathBuf> {
        if !id_valide(projet) {
            return Err(StoreError::NotFound(projet.into()));
        }
        Ok(self.root().join(DOSSIER).join(format!("{projet}.json")))
    }

    /// Les adresses d'un projet, par flux ; aucune si le fichier manque.
    pub fn appels(&self, projet: &str) -> Result<BTreeMap<String, Adresse>> {
        match std::fs::read(self.fichier_appels(projet)?) {
            Ok(octets) => Ok(serde_json::from_slice(&octets)?),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(e.into()),
        }
    }

    /// Change les adresses d'un projet ; sans adresse, pas de fichier.
    pub fn changer_appels(
        &self,
        projet: &str,
        f: impl FnOnce(&mut BTreeMap<String, Adresse>),
    ) -> Result<()> {
        let _tour = TOUR.lock().unwrap();
        let avant = self.appels(projet)?;
        let mut apres = avant.clone();
        f(&mut apres);
        if apres == avant {
            return Ok(());
        }
        let fichier = self.fichier_appels(projet)?;
        if apres.is_empty() {
            return Ok(std::fs::remove_file(fichier)?);
        }
        let dossier = self.root().join(DOSSIER);
        std::fs::create_dir_all(&dossier)?;
        std::fs::set_permissions(&dossier, std::fs::Permissions::from_mode(0o700))?;
        crate::write_atomic(&fichier, &serde_json::to_vec_pretty(&apres)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_knows_its_secret_and_keeps_only_a_print() {
        let a = Adresse::nouvelle("secret", "hier");
        assert!(a.est("secret"));
        for faux in ["", "Secret", "secret ", "autre"] {
            assert!(!a.est(faux), "{faux}");
        }
        // Deux octets faux de la même façon ne se compensent pas.
        let mut voisine = a.clone();
        voisine.empreinte[0] ^= 1;
        voisine.empreinte[1] ^= 1;
        assert!(!voisine.est("secret"));
        assert!(!serde_json::to_string(&a).unwrap().contains("secret"));
        assert_eq!((a.cree.as_str(), a.dernier), ("hier", None));
    }

    #[test]
    fn addresses_are_kept_apart_and_leave_no_empty_file() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path()).unwrap();
        assert!(s.appels("p").unwrap().is_empty());
        s.changer_appels("p", |_| ()).unwrap();
        assert!(!dir.path().join(DOSSIER).exists());
        let a = Adresse::nouvelle("x", "t");
        s.changer_appels("p", |l| drop(l.insert("f".into(), a.clone())))
            .unwrap();
        assert_eq!(s.appels("p").unwrap()["f"], a);
        assert!(s.appels("q").unwrap().is_empty());
        let droits = |p: &str| {
            let m = std::fs::metadata(dir.path().join(p)).unwrap();
            m.permissions().mode() & 0o777
        };
        assert_eq!(droits(DOSSIER), 0o700);
        s.changer_appels("p", |l| l.clear()).unwrap();
        assert!(!dir.path().join(".appels/p.json").exists());
        assert!(s.appels("../p").is_err());
        assert!(s.changer_appels("a/b", |l| l.clear()).is_err());
        // Illisible n'est pas « aucune » : l'erreur se dit, rien n'est écrasé.
        std::fs::create_dir_all(dir.path().join(DOSSIER).join("r.json")).unwrap();
        assert!(s.appels("r").is_err());
    }
}
