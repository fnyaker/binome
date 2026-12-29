//! Les scripts d'`installation/`, portés par le programme : téléchargé seul, il
//! les pose dans un dossier privé et les lance. `binome serveur` installe et
//! tient un serveur avec eux (`docs/installation-serveur.md`), `binome worker` un
//! worker.

use std::path::Path;
use std::process::{Command, ExitStatus};

use anyhow::Context;
use binome_langue::tr;

pub const INSTALLER: &str = "installer.sh";
pub const RETIRER: &str = "retirer.sh";
const VERIFIER: &str = "verifier.sh";
pub const DEPENDANCES: &str = include_str!("../../../installation/dependances.sh");
const SCRIPTS: [(&str, &str); 7] = [
    (
        INSTALLER,
        include_str!("../../../installation/installer.sh"),
    ),
    (RETIRER, include_str!("../../../installation/retirer.sh")),
    (VERIFIER, include_str!("../../../installation/verifier.sh")),
    ("dependances.sh", DEPENDANCES),
    ("commun.sh", include_str!("../../../installation/commun.sh")),
    (
        "binome.service",
        include_str!("../../../installation/binome.service"),
    ),
    (
        "binome-worker.service",
        include_str!("../../../installation/binome-worker.service"),
    ),
];

pub fn lancer(script: &str, mots: Vec<String>) -> anyhow::Result<ExitStatus> {
    let dossier = tempfile::tempdir().context("dossier temporaire")?;
    for (nom, texte) in SCRIPTS {
        std::fs::write(dossier.path().join(nom), texte)?;
    }
    Command::new("bash")
        .arg(dossier.path().join(script))
        .args(mots)
        .status()
        .context(tr!("bash introuvable"))
}

#[derive(clap::Args)]
pub struct Serveur {
    /// Rien : installe ce programme, ou met à jour. --associer donne l'accès à un
    /// appareil, --adresse dit celle d'ici, --verifier regarde la machine,
    /// --retirer défait tout sauf les données. --aide, seul ou après l'un d'eux :
    /// le détail.
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    options: Vec<String>,
}

impl Serveur {
    /// Le script à lancer pour ce programme, et ses options.
    fn commande(mut self, programme: &Path) -> (&'static str, Vec<String>) {
        let script = match self.options.first().map(String::as_str) {
            Some("--retirer") => RETIRER,
            Some("--verifier") => VERIFIER,
            Some("--associer" | "--adresse") => return (INSTALLER, self.options),
            _ => {
                let mut mots = vec!["--binaire".into(), programme.display().to_string()];
                mots.append(&mut self.options);
                return (INSTALLER, mots);
            }
        };
        self.options.remove(0);
        (script, self.options)
    }

    pub fn lancer(self) -> anyhow::Result<ExitStatus> {
        let ici = std::env::current_exe().context(tr!("chemin de binome introuvable"))?;
        let (script, mots) = self.commande(&ici);
        lancer(script, mots)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_demande_du_serveur_a_son_script() {
        for (demande, voulu) in [
            ("", "installer.sh --binaire /b"),
            (
                "--paquets --essai",
                "installer.sh --binaire /b --paquets --essai",
            ),
            ("--associer --nom x", "installer.sh --associer --nom x"),
            ("--adresse", "installer.sh --adresse"),
            ("--verifier --machine", "verifier.sh --machine"),
            ("--retirer --essai", "retirer.sh --essai"),
        ] {
            let options = demande.split_whitespace().map(String::from).collect();
            let (script, mots) = Serveur { options }.commande(Path::new("/b"));
            assert_eq!(format!("{script} {}", mots.join(" ")), voulu);
        }
    }

    /// Aucun script n'en appelle un autre, ni un service, qui manquerait.
    #[test]
    fn les_scripts_sont_au_complet() {
        let la = |nom: &str| SCRIPTS.iter().any(|(n, _)| *n == nom);
        for (_, texte) in SCRIPTS {
            for suite in texte.split("$ICI/").skip(1) {
                let fin = suite.find(['"', ' ', '\n']).unwrap();
                let mot = &suite[..fin];
                assert!(la(mot) || mot == "$SERVICE", "{mot}");
            }
        }
        assert!(la("binome.service") && la("binome-worker.service"));
    }

    #[test]
    fn un_script_se_lance_et_rend_son_code() {
        let rendu = |mot: &str| {
            let options = vec![mot.into(), "--aide".into()];
            Serveur { options }.lancer().unwrap().code()
        };
        assert_eq!(rendu("--verifier"), Some(0));
        assert_eq!(rendu("--inconnue"), Some(1));
    }
}
