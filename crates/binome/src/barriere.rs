//! `binome barriere` : pose gVisor sur cette machine (`docs/barriere.md`), avec
//! le script d'`installation/` que le programme porte.

use std::process::Command;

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

/// Le script, prêt à partir, dans un dossier à garder jusqu'à sa fin.
pub fn preparer(options: &Options) -> std::io::Result<(tempfile::TempDir, Command)> {
    let dossier = tempfile::tempdir()?;
    for (nom, texte) in SCRIPTS {
        std::fs::write(dossier.path().join(nom), texte)?;
    }
    let mut commande = Command::new("bash");
    commande
        .arg(dossier.path().join(SCRIPT))
        .args(options.mots());
    Ok((dossier, commande))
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
        let options = Options {
            essai: true,
            retirer: true,
        };
        let (_dossier, mut commande) = preparer(&options).unwrap();
        let sortie = commande.output().unwrap();
        let dit = String::from_utf8_lossy(&sortie.stdout);
        assert!(sortie.status.success(), "{dit}");
        assert!(
            dit.contains("ferait : rm -rf /usr/local/bin/runsc"),
            "{dit}"
        );
    }
}
