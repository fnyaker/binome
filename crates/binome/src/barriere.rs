//! `binome barriere` : pose gVisor sur cette machine (`docs/barriere.md`), avec
//! le script d'`installation/` que le programme porte.

use std::process::{Command, ExitStatus};

use anyhow::Context;

const SCRIPT: &str = "barriere.sh";
const SCRIPTS: [(&str, &str); 2] = [
    (SCRIPT, include_str!("../../../installation/barriere.sh")),
    ("commun.sh", include_str!("../../../installation/commun.sh")),
];

#[derive(clap::Args)]
pub struct Options {
    /// Montre ce qui serait fait, sans rien changer.
    #[arg(long)]
    essai: bool,

    /// Retire gVisor.
    #[arg(long)]
    retirer: bool,
}

impl Options {
    fn mots(&self) -> Vec<&'static str> {
        let tous = [(self.essai, "--essai"), (self.retirer, "--retirer")];
        let voulus = tous.into_iter().filter(|(voulu, _)| *voulu);
        voulus.map(|(_, mot)| mot).collect()
    }
}

pub fn lancer(options: &Options) -> anyhow::Result<ExitStatus> {
    let dossier = tempfile::tempdir().context("dossier temporaire")?;
    for (nom, texte) in SCRIPTS {
        std::fs::write(dossier.path().join(nom), texte)?;
    }
    Command::new("bash")
        .arg(dossier.path().join(SCRIPT))
        .args(options.mots())
        .status()
        .context("bash introuvable")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_options_passent_au_script() {
        let mots = |essai, retirer| Options { essai, retirer }.mots().join(" ");
        assert_eq!(mots(false, false), "");
        assert_eq!(mots(true, false), "--essai");
        assert_eq!(mots(true, true), "--essai --retirer");
    }

    #[test]
    fn le_script_part_du_programme() {
        let fin = lancer(&Options {
            essai: true,
            retirer: true,
        });
        assert!(fin.unwrap().success());
    }
}
