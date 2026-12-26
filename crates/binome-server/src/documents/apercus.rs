//! Les PDF gardés d'un projet, un par contenu converti. Le dossier est borné :
//! ce qui n'a pas servi depuis le plus longtemps part d'abord.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// La place des documents convertis d'un projet.
pub(super) const PLACE: u64 = 200 * 1024 * 1024;

fn chemin(dossier: &Path, cle: &str) -> PathBuf {
    dossier.join(format!("{cle}.pdf"))
}

/// Le PDF de ce contenu, s'il est gardé ; il vient de servir.
pub(super) fn ouvrir(dossier: &Path, cle: &str) -> Option<File> {
    let f = File::open(chemin(dossier, cle)).ok()?;
    // Au pire, il partira plus tôt.
    let _ = f.set_modified(SystemTime::now());
    Some(f)
}

/// Garde ce PDF, entier ou pas du tout, et fait de la place aux dépens des
/// autres. Le dossier du projet doit exister : il a pu être supprimé.
pub(super) fn garder(dossier: &Path, cle: &str, pdf: &[u8], place: u64) -> io::Result<()> {
    match fs::create_dir(dossier) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    let mut f = tempfile::NamedTempFile::new_in(dossier)?;
    f.write_all(pdf)?;
    let garde = chemin(dossier, cle);
    f.persist(&garde)?;

    let mut autres = Vec::new();
    let mut total = pdf.len() as u64;
    for e in fs::read_dir(dossier)?.flatten() {
        if let Ok(m) = e.metadata()
            && e.path() != garde
        {
            total += m.len();
            autres.push((m.modified().ok(), e.path(), m.len()));
        }
    }
    autres.sort();
    for (_, vieux, taille) in autres {
        if total <= place {
            break;
        }
        if fs::remove_file(vieux).is_ok() {
            total -= taille;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn noms(d: &Path) -> Vec<String> {
        let mut n: Vec<String> = fs::read_dir(d)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        n.sort();
        n
    }

    fn vieillir(d: &Path, cle: &str, secondes: u64) {
        let date = SystemTime::now() - Duration::from_secs(secondes);
        let f = File::open(chemin(d, cle)).unwrap();
        f.set_modified(date).unwrap();
    }

    #[test]
    fn the_oldest_documents_leave_first() {
        assert_eq!(PLACE, 209_715_200);
        let projet = tempfile::tempdir().unwrap();
        let d = projet.path().join("apercus");
        assert!(ouvrir(&d, "a").is_none());
        for (cle, age) in [("a", 30), ("b", 20), ("c", 10)] {
            garder(&d, cle, b"1234", 12).unwrap();
            vieillir(&d, cle, age);
        }
        assert_eq!(noms(&d), ["a.pdf", "b.pdf", "c.pdf"], "tout tient, juste");
        // Montrer « a » le rajeunit : « b » est le plus vieux.
        assert!(ouvrir(&d, "a").is_some());
        garder(&d, "d", b"1", 12).unwrap();
        assert_eq!(noms(&d), ["a.pdf", "c.pdf", "d.pdf"]);
        // Trop gros pour la place : il reste, seul.
        garder(&d, "e", &[0; 13], 12).unwrap();
        assert_eq!(noms(&d), ["e.pdf"]);
        // Le même contenu se remplace.
        garder(&d, "e", b"neuf", 12).unwrap();
        assert_eq!(fs::read(d.join("e.pdf")).unwrap(), b"neuf");
    }

    #[test]
    fn a_deleted_project_does_not_come_back() {
        let projet = tempfile::tempdir().unwrap();
        let d = projet.path().join("parti/apercus");
        assert!(garder(&d, "a", b"1", 9).is_err());
        assert!(!projet.path().join("parti").exists());
    }
}
