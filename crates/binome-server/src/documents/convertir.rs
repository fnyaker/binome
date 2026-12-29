//! Une conversion par LibreOffice (docs/fichier.md § 5) : dans un conteneur
//! sans réseau ni rien où écrire, ou sur le PC quand les conteneurs sont
//! éteints. Un document vient d'on ne sait où : rien de ce qu'il fait rendre
//! n'est supposé juste.

use std::fs::{self, File};
use std::io::{self, Read, Seek};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use binome_agents::acp::AcpCommand;
use binome_agents::container;
use binome_langue::tr;
use sha2::{Digest, Sha256};
use tokio::process::Command;

use crate::code::contenu::Corps;
use crate::depot::lancer::{Conteneur, dernieres, executer_au_plus, retirer};

/// Une conversion ne dure pas plus.
pub(super) const DELAI: Duration = Duration::from_secs(120);
/// Un PDF rendu, au plus.
const PDF_MAX: usize = 100 * 1024 * 1024;

/// Où LibreOffice tourne.
#[derive(Debug, Clone)]
pub(super) enum Lieu {
    /// Dans l'image des documents.
    Conteneur(Box<Conteneur>),
    /// Le `soffice` du PC.
    Pc(PathBuf),
}

/// Un document recopié, seul dans son dossier.
pub(super) struct Copie {
    /// Effacé avec la copie. À nous seuls : c'est `document/` que le conteneur
    /// voit, et que son utilisateur doit pouvoir lire.
    dossier: tempfile::TempDir,
    nom: String,
}

impl Copie {
    fn document(&self) -> PathBuf {
        self.dossier.path().join("document")
    }
}

/// L'empreinte d'un contenu, lu au fil de l'eau ; `vers` le recopie.
pub(super) fn empreinte(corps: &Corps, mut vers: Option<&mut File>) -> io::Result<String> {
    let mut h = Sha256::new();
    let mut voir = |o: &[u8]| -> io::Result<()> {
        h.update(o);
        match &mut vers {
            Some(f) => io::Write::write_all(f, o),
            None => Ok(()),
        }
    };
    match corps {
        Corps::Octets(o) => voir(o)?,
        Corps::Fichier(f) => {
            let mut f: &File = f;
            f.rewind()?;
            let mut tampon = vec![0; 64 * 1024];
            loop {
                match f.read(&mut tampon)? {
                    0 => break,
                    n => voir(&tampon[..n])?,
                }
            }
        }
    }
    Ok(h.finalize().iter().map(|o| format!("{o:02x}")).collect())
}

/// Recopie le document ; rend la copie et l'empreinte de ce qui a été copié.
pub(super) fn copier(corps: &Corps, extension: &str) -> io::Result<(Copie, String)> {
    let copie = Copie {
        dossier: tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()?,
        // Le vrai nom ne sort pas d'ici : rien à échapper.
        nom: format!("document.{extension}"),
    };
    let document = copie.document();
    fs::create_dir(&document)?;
    let mut f = File::create(document.join(&copie.nom))?;
    let lue = empreinte(corps, Some(&mut f))?;
    f.set_permissions(fs::Permissions::from_mode(0o644))?;
    fs::set_permissions(&document, fs::Permissions::from_mode(0o755))?;
    Ok((copie, lue))
}

/// Un chemin du PC, en adresse `file://`.
fn adresse(p: &Path) -> String {
    let morceaux = p.to_string_lossy();
    let morceaux: Vec<String> = morceaux
        .split('/')
        .map(crate::cartes::fichiers::encoder)
        .collect();
    format!("file://{}", morceaux.join("/"))
}

fn en_commande(c: AcpCommand) -> Command {
    let mut p = Command::new(c.program);
    p.args(c.args);
    p
}

/// Ce que LibreOffice a dit, en peu de mots.
fn raison(erreur: &str) -> String {
    let dit: String = dernieres(erreur).chars().take(300).collect();
    if dit.is_empty() {
        return tr!("LibreOffice n'a pas pu convertir ce document. Il est peut-être abîmé, ou protégé par un mot de passe.").into();
    }
    tr!(
        "LibreOffice n'a pas pu convertir ce document ({dit}). Il est peut-être abîmé, ou protégé par un mot de passe."
    )
}

/// Le PDF du document.
pub(super) async fn convertir(
    copie: &Copie,
    lieu: &Lieu,
    delai: Duration,
) -> Result<Vec<u8>, String> {
    let rate = |e: io::Error| tr!("Conversion impossible : {e}.");
    let base = copie.dossier.path();
    let (commande, rm) = match lieu {
        Lieu::Conteneur(c) => {
            let suffixe = binome_core::new_id();
            let nom = container::container_name(&c.projet, "document", &suffixe[..6]);
            let options = container::RunOptions {
                project: c.projet.clone(),
                cpus: c.cpus.clone(),
                memory: c.memory.clone(),
                ..Default::default()
            };
            let run = container::documents_command(
                &c.moteur,
                &c.image,
                &nom,
                &copie.document(),
                &copie.nom,
                &options,
            );
            let rm = container::remove_command(&c.moteur, &nom);
            (en_commande(run), Some(en_commande(rm)))
        }
        Lieu::Pc(soffice) => {
            // Un profil neuf : ni les réglages, ni les macros de l'humain.
            let profil = base.join("profil/user");
            fs::create_dir_all(&profil).map_err(rate)?;
            let reglages = profil.join("registrymodifications.xcu");
            fs::write(reglages, container::PROFIL_DOCUMENTS).map_err(rate)?;
            let mut p = Command::new(soffice);
            p.args(container::conversion_args(
                &adresse(&base.join("profil")),
                &base.join("sortie").to_string_lossy(),
                &copie.document().join(&copie.nom).to_string_lossy(),
            ));
            p.current_dir(base);
            (p, None)
        }
    };
    let sur_le_pc = rm.is_none();
    let Some(fini) = executer_au_plus(commande, &[], None, PDF_MAX, delai).await? else {
        // Docker n'arrête pas un conteneur quand on tue son client.
        if let Some(rm) = rm {
            retirer(rm).await;
        }
        return Err(tr!(
            "La conversion dure depuis plus de {} minutes : arrêtée.",
            delai.as_secs() / 60
        ));
    };
    let (mut pdf, mut coupee) = (fini.sortie, fini.coupee);
    if sur_le_pc && fini.code == 0 {
        // Une conversion ratée rend souvent 0 : c'est le fichier qui compte.
        (pdf, coupee) = lire_pdf(&base.join("sortie/document.pdf"), PDF_MAX).unwrap_or_default();
    }
    if coupee {
        return Err(tr!("Le document converti dépasse 100 Mio : télécharge l'original.").into());
    }
    if fini.code != 0 || !pdf.starts_with(b"%PDF-") {
        return Err(raison(&fini.erreur));
    }
    Ok(pdf)
}

/// Les `max` premiers octets d'un fichier, et s'il en restait.
fn lire_pdf(p: &Path, max: usize) -> io::Result<(Vec<u8>, bool)> {
    let mut o = Vec::new();
    File::open(p)?.take(max as u64 + 1).read_to_end(&mut o)?;
    let trop = o.len() > max;
    Ok((o, trop))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un faux `soffice` : ce script reçoit les mêmes arguments.
    fn faux(d: &Path, script: &str) -> Lieu {
        let p = d.join("soffice");
        fs::write(&p, format!("#!/bin/sh\nd='{}'\n{script}\n", d.display())).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        Lieu::Pc(p)
    }

    /// Le dernier argument est le document, celui d'après `--outdir` la sortie.
    const RANGER: &str = r#"while [ $# -gt 1 ]; do [ "$1" = --outdir ] && sortie="$2"; shift; done
mkdir "$sortie""#;

    async fn essayer(script: &str) -> Result<Vec<u8>, String> {
        let d = tempfile::tempdir().unwrap();
        let (copie, _) = copier(&Corps::Octets(b"contenu".to_vec()), "docx").unwrap();
        convertir(&copie, &faux(d.path(), script), DELAI).await
    }

    #[test]
    fn a_failed_conversion_says_what_libreoffice_said() {
        let fin = "Il est peut-être abîmé, ou protégé par un mot de passe.";
        let debut = "LibreOffice n'a pas pu convertir ce document";
        assert_eq!(raison(""), format!("{debut}. {fin}"));
        assert_eq!(raison("mot"), format!("{debut} (mot). {fin}"));
    }

    #[test]
    fn a_copy_is_named_after_its_kind_and_hashed_as_read() {
        let d = tempfile::tempdir().unwrap();
        let octets: Vec<u8> = (0..150_000u32).map(|i| i as u8).collect();
        fs::write(d.path().join("a"), &octets).unwrap();
        let f = Corps::Fichier(File::open(d.path().join("a")).unwrap());
        let attendue = binome_store::versions::empreinte(&octets);
        assert_eq!(empreinte(&f, None).unwrap(), attendue);
        let (copie, lue) = copier(&f, "odt").unwrap();
        assert_eq!(lue, attendue);
        let p = copie.document().join("document.odt");
        assert_eq!(fs::read(&p).unwrap(), octets);
        assert_eq!(p.metadata().unwrap().permissions().mode() & 0o777, 0o644);
        let mode = |p: &Path| p.metadata().unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&copie.document()), 0o755);
        assert_eq!(mode(copie.dossier.path()), 0o700, "aux autres, rien");
        assert_eq!(empreinte(&Corps::Octets(octets), None).unwrap(), attendue);
    }

    #[test]
    fn an_address_escapes_the_path() {
        assert_eq!(adresse(Path::new("/tmp/a b/é")), "file:///tmp/a%20b/%C3%A9");
    }

    #[tokio::test]
    async fn the_office_of_the_pc_runs_in_a_new_profile_without_macros() {
        let d = tempfile::tempdir().unwrap();
        let script = format!(
            r#"echo "$@" > "$d/args"
p="${{1#-env:UserInstallation=file://}}"; cp "$p/user/registrymodifications.xcu" "$d/profil"
{RANGER}
{{ printf '%%PDF-1.7 '; cat "$1"; }} > "$sortie/document.pdf""#
        );
        let (copie, _) = copier(&Corps::Octets(b"contenu".to_vec()), "docx").unwrap();
        let pdf = convertir(&copie, &faux(d.path(), &script), DELAI).await;
        assert_eq!(pdf.unwrap(), b"%PDF-1.7 contenu");
        let profil = fs::read_to_string(d.path().join("profil")).unwrap();
        assert!(profil.contains("DisableMacrosExecution"));
        let args = fs::read_to_string(d.path().join("args")).unwrap();
        assert!(args.contains("--headless") && args.contains("--convert-to pdf"));
        assert!(args.trim().ends_with("/document/document.docx"), "{args}");
    }

    #[tokio::test]
    async fn a_failed_conversion_says_why() {
        let e = essayer("echo 'Error: source file could not be loaded' >&2").await;
        let e = e.unwrap_err();
        assert!(
            e.contains("(Error: source file could not be loaded)"),
            "{e}"
        );
        assert!(e.contains("mot de passe"), "{e}");
        let bavard = essayer("yes | head -c 5000 >&2; exit 1").await.unwrap_err();
        assert!(bavard.len() < 600, "{bavard}");
        // Un code d'erreur l'emporte sur un fichier, et le fichier doit en être un.
        let rate = format!("{RANGER}\nprintf '%%PDF-1' > \"$sortie/document.pdf\"; exit 3");
        assert!(essayer(&rate).await.is_err());
        let faux_pdf = format!("{RANGER}\nprintf 'bonjour' > \"$sortie/document.pdf\"");
        let e = essayer(&faux_pdf).await.unwrap_err();
        assert!(
            e.starts_with("LibreOffice n'a pas pu convertir ce document. "),
            "{e}"
        );
    }

    #[tokio::test]
    async fn a_conversion_that_never_ends_is_stopped() {
        let d = tempfile::tempdir().unwrap();
        let lieu = faux(d.path(), "echo $$ > \"$d/pid\"; sleep 30 & wait");
        let (copie, _) = copier(&Corps::Octets(vec![1]), "docx").unwrap();
        let e = convertir(&copie, &lieu, Duration::from_millis(500)).await;
        assert!(e.unwrap_err().ends_with("arrêtée."));
        let pid = fs::read_to_string(d.path().join("pid")).unwrap();
        let stat = format!("/proc/{}/stat", pid.trim());
        for _ in 0..100 {
            match fs::read_to_string(&stat) {
                Ok(s) if !s.contains(") Z") => {}
                _ => return,
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("il tourne encore");
    }

    #[test]
    fn a_pdf_is_read_up_to_its_limit() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.pdf");
        fs::write(&p, b"12345").unwrap();
        assert_eq!(lire_pdf(&p, 5).unwrap(), (b"12345".to_vec(), false));
        assert!(lire_pdf(&p, 4).unwrap().1);
        assert_eq!(PDF_MAX, 104_857_600);
        assert_eq!(DELAI.as_secs(), 120);
    }
}
