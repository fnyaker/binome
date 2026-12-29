//! `binome worker` : fait de cette machine un worker (`docs/workers.md`), avec
//! les scripts que porte le programme (`scripts`).

use std::path::Path;
use std::process::ExitStatus;

use anyhow::Context;
use binome_langue::tr;

use crate::scripts::{self, INSTALLER, RETIRER};

#[derive(clap::Args)]
pub struct Options {
    /// Montre ce qui serait fait, sans rien changer.
    #[arg(long)]
    essai: bool,

    /// Installe d'abord ce qui manque (Podman…), avec les paquets de la
    /// distribution.
    #[arg(long, conflicts_with = "retirer")]
    paquets: bool,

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
        mots.extend(self.paquets.then(|| "--paquets".into()));
        mots.push("--worker".into());
        mots.extend(self.connecter);
        (INSTALLER, mots)
    }
}

pub fn lancer(options: Options) -> anyhow::Result<ExitStatus> {
    let ici = std::env::current_exe().context(tr!("chemin de binome introuvable"))?;
    let (script, mots) = options.commande(&ici);
    scripts::lancer(script, mots)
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
            (
                "--paquets https://a.b#c",
                "installer.sh --binaire /b --paquets --worker https://a.b#c",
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
        assert!(dit("--retirer --paquets").is_err());
    }

    #[test]
    fn les_scripts_se_lancent_et_rendent_leur_code() {
        // Sans rien changer, donc sans être administrateur.
        let options = |retirer| Options {
            essai: true,
            paquets: false,
            retirer,
            effacer_donnees_et_cle: false,
            connecter: vec![],
        };
        assert!(lancer(options(true)).unwrap().success());
        // Ni invitation, ni inscription d'avant.
        assert_eq!(lancer(options(false)).unwrap().code(), Some(1));
    }
}
