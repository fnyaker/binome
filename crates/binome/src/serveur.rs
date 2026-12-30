//! Ce que Binome fait autrement sur un serveur (`docs/installation-serveur.md`) :
//! où sont les secrets, et ce qui ne se dit pas au journal du système.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use binome_langue::tr;
use binome_store::coffre::{self, TrousseauMemoire};
use binome_store::coffre_fichier::{CleCoffre, TrousseauFichier};

/// Les variables qui portent un secret, ou y mènent.
pub const SECRETS: [&str; 3] = ["BINOME_TOKEN", "BINOME_COFFRE_CLE", "CREDENTIALS_DIRECTORY"];

/// Où ranger les secrets, d'après l'environnement.
#[derive(Default)]
pub struct Trousseau {
    /// `BINOME_TROUSSEAU` ; absent : le trousseau du bureau.
    sorte: Option<String>,
    coffre: Option<PathBuf>,
    cle: Option<PathBuf>,
    /// Le dossier des secrets que systemd remet au service.
    systemd: Option<PathBuf>,
}

impl Trousseau {
    pub fn de_l_environnement() -> Self {
        Self::lire(|nom| std::env::var_os(nom))
    }

    fn lire(variable: impl Fn(&str) -> Option<OsString>) -> Self {
        let chemin = |nom: &str| variable(nom).filter(|v| !v.is_empty()).map(PathBuf::from);
        Self {
            sorte: variable("BINOME_TROUSSEAU").map(|v| v.to_string_lossy().into_owned()),
            coffre: chemin("BINOME_COFFRE"),
            cle: chemin("BINOME_COFFRE_CLE"),
            systemd: chemin("CREDENTIALS_DIRECTORY"),
        }
    }

    /// Le trousseau voulu ; `None` : celui du bureau.
    pub fn ouvrir(self) -> Result<Option<Arc<dyn coffre::Trousseau>>, String> {
        match self.sorte.as_deref() {
            None | Some("") => Ok(None),
            // Tests et démonstrations : les secrets disparaissent à l'arrêt.
            Some("memoire") => {
                tracing::warn!("secrets en mémoire seulement (BINOME_TROUSSEAU=memoire)");
                Ok(Some(Arc::new(TrousseauMemoire::default())))
            }
            Some("fichier") => {
                let chemin = self.coffre.ok_or(tr!(
                    "BINOME_TROUSSEAU=fichier demande BINOME_COFFRE, le chemin du coffre."
                ))?;
                let cle = match (self.cle, self.systemd) {
                    (Some(cle), _) => CleCoffre::lire(&cle)?,
                    (None, Some(dossier)) => CleCoffre::du_service(&dossier)?,
                    (None, None) => {
                        return Err(tr!("Il manque la clé du coffre : le secret systemd « coffre-cle », ou BINOME_COFFRE_CLE, le chemin d'un fichier (docs/coffre-serveur.md).").into());
                    }
                };
                Ok(Some(Arc::new(TrousseauFichier::new(chemin, cle))))
            }
            Some(autre) => Err(tr!(
                "BINOME_TROUSSEAU vaut « {autre} » : « fichier » ou « memoire » attendu."
            )),
        }
    }
}

/// La sortie standard va-t-elle dans le journal de systemd ? Il annonce
/// lui-même le fichier qu'il y a branché : la variable seule ne suffit pas, un
/// terminal du bureau la transmet à tout ce qu'il lance.
pub fn au_journal_du_systeme() -> bool {
    let annonce = std::env::var("JOURNAL_STREAM").ok();
    rustix::fs::fstat(std::io::stdout())
        .is_ok_and(|s| annonce == Some(format!("{}:{}", s.st_dev, s.st_ino)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn ouvrir(variables: &[(&str, &str)]) -> Result<bool, String> {
        let t = Trousseau::lire(|nom| {
            let v = variables.iter().find(|(n, _)| *n == nom);
            v.map(|(_, v)| v.into())
        });
        t.ouvrir().map(|t| t.is_some())
    }

    #[test]
    fn a_test_does_not_speak_to_the_system_journal() {
        assert!(!au_journal_du_systeme());
    }

    #[test]
    fn the_vault_follows_the_environment() {
        let d = tempfile::tempdir().unwrap();
        let dossier = d.path().to_str().unwrap();
        let cle = d.path().join("coffre-cle");
        std::fs::write(&cle, "ab".repeat(32)).unwrap();
        std::fs::set_permissions(&cle, std::fs::Permissions::from_mode(0o440)).unwrap();
        let cle = cle.to_str().unwrap();
        assert_eq!(ouvrir(&[]), Ok(false));
        assert_eq!(ouvrir(&[("BINOME_TROUSSEAU", "")]), Ok(false));
        assert_eq!(ouvrir(&[("BINOME_TROUSSEAU", "memoire")]), Ok(true));
        let refus = |v: &[(&str, &str)], mot: &str| {
            let e = ouvrir(v).unwrap_err();
            assert!(e.contains(mot), "{e}");
        };
        refus(&[("BINOME_TROUSSEAU", "fichie")], "« fichie »");
        let fichier = ("BINOME_TROUSSEAU", "fichier");
        refus(&[fichier], "BINOME_COFFRE,");
        let coffre = ("BINOME_COFFRE", "/x/secrets.json");
        refus(&[fichier, coffre], "manque la clé");
        refus(
            &[fichier, coffre, ("BINOME_COFFRE_CLE", "")],
            "manque la clé",
        );
        let systemd = ("CREDENTIALS_DIRECTORY", dossier);
        assert_eq!(ouvrir(&[fichier, coffre, systemd]), Ok(true));
        // Une clé donnée à la main passe avant, et doit être fermée.
        refus(
            &[fichier, coffre, systemd, ("BINOME_COFFRE_CLE", cle)],
            "chmod 600",
        );
    }
}
