//! `binome worker` : fait de cette machine un worker (`docs/workers.md`). Tout
//! est dans le programme, téléchargé seul : il pose les scripts
//! d'`installation/` dans un dossier privé et les lance.

use std::path::Path;
use std::process::{Command, ExitStatus};

use anyhow::Context;
use binome_langue::tr;

const SCRIPTS: [(&str, &str); 5] = [
    (
        INSTALLER,
        include_str!("../../../installation/installer.sh"),
    ),
    (RETIRER, include_str!("../../../installation/retirer.sh")),
    (
        "verifier.sh",
        include_str!("../../../installation/verifier.sh"),
    ),
    ("commun.sh", include_str!("../../../installation/commun.sh")),
    (
        "binome-worker.service",
        include_str!("../../../installation/binome-worker.service"),
    ),
];
const INSTALLER: &str = "installer.sh";
const RETIRER: &str = "retirer.sh";

#[derive(clap::Args)]
pub struct Options {
    /// Montre ce qui serait fait, sans rien changer.
    #[arg(long)]
    essai: bool,

    /// Retire Binome de cette machine. Ce qui n'est pas parti au serveur reste,
    /// sauf avec --effacer-donnees-et-cle.
    #[arg(long)]
    retirer: bool,

    /// Avec --retirer : efface aussi le compte et tout ce qu'il garde.
    #[arg(long, requires = "retirer")]
    effacer_donnees_et_cle: bool,

    /// L'invitation donnée par le serveur, puis, au choix, --nom, --coeurs,
    /// --memoire et --projets. Rien : met à jour le worker déjà là.
    #[arg(
        trailing_var_arg = true,
        allow_hyphen_values = true,
        conflicts_with = "retirer"
    )]
    connecter: Vec<String>,
}

impl Options {
    /// Le script à lancer pour ce programme, et ses options.
    fn commande(self, programme: &Path) -> (&'static str, Vec<String>) {
        let essai = self.essai.then(|| "--essai".to_string());
        if self.retirer {
            let effacer = self
                .effacer_donnees_et_cle
                .then(|| "--effacer-donnees-et-cle".into());
            return (RETIRER, essai.into_iter().chain(effacer).collect());
        }
        let mut mots = vec!["--binaire".into(), programme.display().to_string()];
        mots.extend(essai);
        mots.push("--worker".into());
        mots.extend(self.connecter);
        (INSTALLER, mots)
    }
}

pub fn lancer(options: Options) -> anyhow::Result<ExitStatus> {
    let ici = std::env::current_exe().context(tr!("chemin de binome introuvable"))?;
    let dossier = tempfile::tempdir().context("dossier temporaire")?;
    for (nom, texte) in SCRIPTS {
        std::fs::write(dossier.path().join(nom), texte)?;
    }
    let (script, mots) = options.commande(&ici);
    Command::new("bash")
        .arg(dossier.path().join(script))
        .args(mots)
        .status()
        .context("bash introuvable")
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Essai {
        #[command(flatten)]
        options: Options,
    }

    fn dit(ligne: &str) -> Result<String, String> {
        let mots = std::iter::once("x").chain(ligne.split_whitespace());
        let e = Essai::try_parse_from(mots).map_err(|e| e.to_string())?;
        let (script, options) = e.options.commande(Path::new("/b"));
        Ok(format!("{script} {}", options.join(" ")))
    }

    #[test]
    fn chaque_demande_a_son_script() {
        for (demande, voulu) in [
            ("", "installer.sh --binaire /b --worker"),
            (
                "--essai https://a.b#c --coeurs 4 --projets tous",
                "installer.sh --binaire /b --essai --worker https://a.b#c --coeurs 4 --projets tous",
            ),
            ("--retirer", "retirer.sh "),
            ("--retirer --essai", "retirer.sh --essai"),
            (
                "--retirer --effacer-donnees-et-cle",
                "retirer.sh --effacer-donnees-et-cle",
            ),
        ] {
            assert_eq!(dit(demande).as_deref(), Ok(voulu));
        }
        assert!(dit("--effacer-donnees-et-cle").is_err());
        assert!(dit("--retirer https://a.b#c").is_err());
    }

    /// Aucun script n'en appelle un autre qui manquerait.
    #[test]
    fn les_scripts_sont_au_complet() {
        let noms: Vec<&str> = SCRIPTS.iter().map(|(nom, _)| *nom).collect();
        for (_, texte) in SCRIPTS {
            for mot in texte.split(['"', ' ', '/', '\n']) {
                if mot.ends_with(".sh") && texte.contains(&format!("$ICI/{mot}")) {
                    assert!(noms.contains(&mot), "{mot}");
                }
            }
        }
    }

    #[test]
    fn les_scripts_se_lancent_et_rendent_leur_code() {
        // Sans rien changer, donc sans être administrateur.
        let options = |retirer| Options {
            essai: true,
            retirer,
            effacer_donnees_et_cle: false,
            connecter: vec![],
        };
        assert!(lancer(options(true)).unwrap().success());
        // Ni invitation, ni inscription d'avant.
        assert_eq!(lancer(options(false)).unwrap().code(), Some(1));
    }
}
