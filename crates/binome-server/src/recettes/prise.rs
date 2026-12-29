//! Joindre la socket d'une application : elle-même, et rien d'autre.

use std::io::{self, ErrorKind};
use std::path::Path;

use binome_langue::tr;
use rustix::fs::{FileType, Mode, OFlags};
use tokio::net::UnixStream;

/// Ouvre la socket `chemin`, sans suivre de lien. Ce qui est vérifié est ce qui
/// s'ouvre, même si le nom change entre-temps.
#[cfg(target_os = "linux")]
pub(crate) async fn joindre(chemin: &Path) -> io::Result<UnixStream> {
    use std::os::fd::AsRawFd;
    let place = OFlags::from_iter([OFlags::PATH, OFlags::NOFOLLOW, OFlags::CLOEXEC]);
    let tenue = rustix::fs::open(chemin, place, Mode::empty())?;
    est_une_socket(rustix::fs::fstat(&tenue)?.st_mode)?;
    UnixStream::connect(format!("/proc/self/fd/{}", tenue.as_raw_fd())).await
}

/// Ailleurs, rien n'ouvre une socket par son descripteur : elle est au moins
/// vérifiée juste avant.
#[cfg(not(target_os = "linux"))]
#[mutants::skip] // ne se compile pas là où tournent les tests
pub(crate) async fn joindre(chemin: &Path) -> io::Result<UnixStream> {
    est_une_socket(rustix::fs::lstat(chemin)?.st_mode)?;
    UnixStream::connect(chemin).await
}

fn est_une_socket(mode: rustix::fs::RawMode) -> io::Result<()> {
    if FileType::from_raw_mode(mode) == FileType::Socket {
        Ok(())
    } else {
        Err(io::Error::new(
            ErrorKind::InvalidInput,
            tr!("pas une socket"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::UnixListener;

    #[tokio::test]
    async fn only_the_socket_itself_is_joined() {
        let d = tempfile::tempdir().unwrap();
        let chemin = |n: &str| d.path().join(n);
        let ecoute = UnixListener::bind(chemin("vraie")).unwrap();
        // Jointe d'abord : un refus échoue ici, sans attendre personne.
        let mut ici = joindre(&chemin("vraie")).await.unwrap();
        ici.write_all(b"bonjour").await.unwrap();
        drop(ici);
        let mut lu = String::new();
        let (mut la, _) = ecoute.accept().await.unwrap();
        la.read_to_string(&mut lu).await.unwrap();
        assert_eq!(lu, "bonjour");

        symlink(chemin("vraie"), chemin("lien")).unwrap();
        std::fs::write(chemin("fichier"), "").unwrap();
        for faux in ["lien", "fichier", "absent"] {
            assert!(joindre(&chemin(faux)).await.is_err(), "{faux}");
        }
        let e = joindre(&chemin("lien")).await.unwrap_err();
        assert_eq!(e.kind(), ErrorKind::InvalidInput);
    }
}
