//! Un script de retouche (docs/images.md § 3), dans un conteneur sans réseau
//! qui ne voit que l'image. Jamais sur le PC : un script vient souvent d'un
//! agent, ou d'une page trouvée quelque part.

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use binome_agents::acp::AcpCommand;
use binome_agents::container::{self, RunOptions};
use binome_agents::places::Places;
use binome_langue::tr;
use binome_machines::{Genre, Vie};
use serde::Deserialize;
use tokio::process::Command;

use crate::depot::lancer::{Conteneur, dernieres, executer_au_plus, retirer};
use crate::room::Room;

/// Un script ne dure pas plus.
const DELAI: Duration = Duration::from_secs(300);
pub(crate) const MAX_SCRIPT: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Langage {
    Sh,
    Python,
}

impl Langage {
    fn programme(self) -> &'static str {
        match self {
            Langage::Sh => "sh",
            Langage::Python => "python3",
        }
    }
}

/// Le script est-il de la bonne taille ?
pub(crate) fn verifier(script: &str) -> Result<(), String> {
    match script.chars().count() {
        _ if script.trim().is_empty() => Err(tr!("Le script est vide.").into()),
        n if n > MAX_SCRIPT => {
            Err(tr!("Le script est trop long : 20 000 caractères au plus.").into())
        }
        _ => Ok(()),
    }
}

/// Où le script tournera, sans son image ; une erreur : nulle part.
pub(crate) fn lieu(room: &Room) -> Result<Conteneur, String> {
    room.chat().conteneur_git()?.ok_or_else(|| {
        tr!("Un script ne tourne que dans un conteneur : choisis un moteur de conteneurs dans les Réglages. Les outils, eux, marchent sans.").into()
    })
}

fn en_commande(c: AcpCommand) -> Command {
    let mut p = Command::new(c.program);
    p.args(c.args);
    p
}

/// Le conteneur à retirer si on l'abandonne : le moteur ne l'arrête pas quand
/// on tue son client.
struct Lance(Option<Command>);

impl Drop for Lance {
    fn drop(&mut self) {
        if let Some(rm) = self.0.take() {
            tokio::spawn(retirer(rm));
        }
    }
}

/// L'image et le script, seuls dans un dossier que l'utilisateur du conteneur
/// peut lire.
fn deposer(png: &[u8], script: &str) -> io::Result<(tempfile::TempDir, PathBuf)> {
    let base = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()?;
    let dossier = base.path().join("image");
    fs::create_dir(&dossier)?;
    for (nom, octets) in [
        (container::IMAGE_ENTREE, png),
        (container::IMAGE_SCRIPT, script.as_bytes()),
    ] {
        let p = dossier.join(nom);
        fs::write(&p, octets)?;
        fs::set_permissions(&p, fs::Permissions::from_mode(0o644))?;
    }
    fs::set_permissions(&dossier, fs::Permissions::from_mode(0o755))?;
    Ok((base, dossier))
}

/// Ce que le script a rangé dans `$SORTIE`, tel quel.
pub(crate) async fn lancer(
    mut c: Conteneur,
    places: Arc<Places>,
    png: Vec<u8>,
    (langage, script): (Langage, String),
    extension: String,
    etape: impl Fn(&str),
) -> Result<Vec<u8>, String> {
    let preparer = |_: &str| {
        etape(tr!(
            "Préparation des outils, la première fois seulement (quelques minutes)…"
        ));
    };
    c.image = container::ensure_images_image(&c.moteur, preparer).await?;
    let options = RunOptions {
        project: c.projet.clone(),
        cpus: c.cpus.clone(),
        memory: c.memory.clone(),
        ..Default::default()
    };
    let demande = options.demande(Genre::Recette, None, &c.image, Vie::Tour);
    let attendre = |raison: &str| etape(&tr!("En attente d'une place : {raison}"));
    let _place = places.prendre(demande, attendre).await?;
    etape(tr!("Le script tourne…"));
    let rate = |e: io::Error| tr!("Script impossible à lancer : {e}.");
    let depose = tokio::task::spawn_blocking(move || deposer(&png, &script));
    let (_base, dossier) = depose
        .await
        .map_err(|e| e.to_string())
        .and_then(|d| d.map_err(rate))?;
    let suffixe = binome_core::new_id();
    let nom = container::container_name(&c.projet, "image", &suffixe[..6]);
    let quoi = (langage.programme(), extension.as_str());
    let run = container::images_command(&c.moteur, &c.image, &nom, &dossier, quoi, &options);
    let mut lance = Lance(Some(en_commande(container::remove_command(
        &c.moteur, &nom,
    ))));
    let max = binome_images::MAX_OCTETS;
    let fini = executer_au_plus(en_commande(run), &[], None, max, DELAI).await?;
    let Some(fini) = fini else {
        return Err(tr!("Le script dure depuis plus de 5 minutes : arrêté.").into());
    };
    // Il a fini tout seul : `--rm` l'a retiré.
    lance.0 = None;
    if fini.coupee {
        return Err(tr!("L'image rendue par le script dépasse 50 Mio.").into());
    }
    // Le script a réussi, mais il n'y a rien à lire.
    let absente = fini
        .erreur
        .contains(&format!("cat: /tmp/sortie.{extension}"));
    if fini.code != 0 && !absente {
        let dit: String = dernieres(&fini.erreur).chars().take(600).collect();
        return Err(if dit.is_empty() {
            tr!(
                "Le script s'est arrêté sur une erreur (code {}).",
                fini.code
            )
        } else {
            dit
        });
    }
    if absente || fini.sortie.is_empty() {
        return Err(tr!("Le script n'a rien écrit dans $SORTIE.").into());
    }
    Ok(fini.sortie)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_has_a_size() {
        assert_eq!(verifier(" \n").unwrap_err(), "Le script est vide.");
        assert!(verifier(&"é".repeat(MAX_SCRIPT)).is_ok());
        assert!(verifier(&"é".repeat(MAX_SCRIPT + 1)).is_err());
    }

    #[test]
    fn the_container_can_read_what_others_cannot() {
        let (base, dossier) = deposer(b"png", "echo").unwrap();
        let mode = |p: &std::path::Path| p.metadata().unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(base.path()), 0o700);
        assert_eq!(mode(&dossier), 0o755);
        assert_eq!(mode(&dossier.join("entree.png")), 0o644);
        assert_eq!(mode(&dossier.join("script")), 0o644);
        assert_eq!(fs::read(dossier.join("entree.png")).unwrap(), b"png");
        assert_eq!(fs::read(dossier.join("script")).unwrap(), b"echo");
    }
}
