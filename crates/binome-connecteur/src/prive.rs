//! Écrire un fichier que l'humain seul peut lire, en entier ou pas du tout.

use std::fs::{DirBuilder, File};
use std::io::{self, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

use binome_langue::tr;

/// Crée le dossier, lisible par l'humain seul ; un dossier déjà là ne change pas.
pub fn dossier(chemin: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(chemin)
}

/// Remplace `chemin` d'un coup : une coupure laisse l'ancien contenu.
pub fn ecrire(chemin: &Path, contenu: &[u8]) -> io::Result<()> {
    let parent = chemin
        .parent()
        .ok_or_else(|| io::Error::other(tr!("chemin sans dossier")))?;
    dossier(parent)?;
    // `tempfile` crée en 0600.
    let mut f = tempfile::NamedTempFile::new_in(parent)?;
    f.write_all(contenu)?;
    f.as_file().sync_all()?;
    f.persist(chemin)?;
    synchroniser(parent)
}

/// Le nouveau nom survit à une panne de courant.
#[mutants::skip] // ne se voit qu'après une panne de courant
pub fn synchroniser(dossier: &Path) -> io::Result<()> {
    File::open(dossier)?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn l_humain_seul_peut_lire() {
        let d = tempfile::tempdir().unwrap();
        let chemin = d.path().join("neuf/secret");
        ecrire(&chemin, b"un").unwrap();
        ecrire(&chemin, b"deux").unwrap();
        assert_eq!(std::fs::read(&chemin).unwrap(), b"deux");
        let mode = |p: &Path| p.metadata().unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&chemin), 0o600);
        assert_eq!(mode(chemin.parent().unwrap()), 0o700);
        let restes = std::fs::read_dir(chemin.parent().unwrap()).unwrap().count();
        assert_eq!(restes, 1, "aucun fichier de travail ne reste");
    }
}
