//! Lire et écrire un dossier sans jamais en sortir. Un agent en conteneur
//! pose des liens où il veut, à tout moment : chaque dossier du chemin
//! s'ouvre à partir du précédent, sans suivre de lien, et ce qui s'ouvre est
//! ce qu'on lit.

use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::OwnedFd;
use std::path::Path;

use rustix::fs::{AtFlags, FileType, Mode, OFlags, Stat};
use rustix::io::Errno;

/// Le début du nom d'un fichier que Binome est en train d'écrire (le même que
/// dans la carte Code).
pub(crate) const EN_COURS: &str = ".binome-en-cours-";

/// Ce qu'il y a à un chemin.
#[derive(Debug)]
pub(crate) enum Trouve {
    Rien,
    Fichier(File, Stat),
    /// Ce que vise un lien.
    Lien(Vec<u8>),
    Dossier,
    /// Un tube, une socket…
    Autre,
}

fn options_dossier() -> OFlags {
    OFlags::from_iter([OFlags::DIRECTORY, OFlags::NOFOLLOW, OFlags::CLOEXEC])
}

pub(crate) fn racine(dossier: &Path) -> io::Result<OwnedFd> {
    Ok(rustix::fs::open(dossier, options_dossier(), Mode::empty())?)
}

pub(crate) fn sous(ici: &OwnedFd, nom: &str) -> io::Result<OwnedFd> {
    Ok(rustix::fs::openat(
        ici,
        nom,
        options_dossier(),
        Mode::empty(),
    )?)
}

fn couper(relatif: &str) -> (&str, &str) {
    relatif.rsplit_once('/').unwrap_or(("", relatif))
}

/// Le dossier qui contient ce chemin ; `creer` : crée ceux qui manquent.
fn parent(dossier: &Path, relatif: &str, creer: bool) -> io::Result<OwnedFd> {
    let mut ici = racine(dossier)?;
    for nom in couper(relatif).0.split('/').filter(|n| !n.is_empty()) {
        ici = match sous(&ici, nom) {
            Err(e) if creer && e.kind() == ErrorKind::NotFound => {
                rustix::fs::mkdirat(&ici, nom, Mode::from_raw_mode(0o777))?;
                sous(&ici, nom)?
            }
            autre => autre?,
        };
    }
    Ok(ici)
}

/// Les noms d'un dossier ouvert, triés. `Err` dans la liste : un nom qui n'est
/// pas de l'UTF-8.
pub(crate) fn noms(ici: &OwnedFd) -> io::Result<Vec<Result<String, String>>> {
    let mut out = Vec::new();
    for entree in rustix::fs::Dir::read_from(ici)? {
        let entree = entree?;
        let nom = entree.file_name().to_bytes();
        if nom != b"." && nom != b".." {
            let lu = String::from_utf8(nom.to_vec());
            out.push(lu.map_err(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()));
        }
    }
    out.sort();
    Ok(out)
}

/// Ce que porte ce nom dans un dossier ouvert ; un tube n'attend pas.
pub(crate) fn trouver(ici: &OwnedFd, nom: &str) -> io::Result<Trouve> {
    let options = OFlags::from_iter([OFlags::NOFOLLOW, OFlags::NONBLOCK, OFlags::CLOEXEC]);
    let f = match rustix::fs::openat(ici, nom, options, Mode::empty()) {
        Err(Errno::NOENT) => return Ok(Trouve::Rien),
        Err(Errno::NXIO) => return Ok(Trouve::Autre),
        Err(Errno::LOOP) => {
            let cible = rustix::fs::readlinkat(ici, nom, Vec::new())?;
            return Ok(Trouve::Lien(cible.into_bytes()));
        }
        autre => autre?,
    };
    let s = rustix::fs::fstat(&f)?;
    Ok(match FileType::from_raw_mode(s.st_mode) {
        FileType::RegularFile => Trouve::Fichier(File::from(f), s),
        FileType::Directory => Trouve::Dossier,
        _ => Trouve::Autre,
    })
}

/// Ce qu'il y a à un chemin du dossier ; `Err(NotADirectory)` : un fichier ou
/// un lien barre le chemin.
pub(crate) fn chercher(dossier: &Path, relatif: &str) -> io::Result<Trouve> {
    match parent(dossier, relatif, false) {
        Ok(ici) => trouver(&ici, couper(relatif).1),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Trouve::Rien),
        Err(e) => Err(e),
    }
}

/// Tout ce que contient un fichier ouvert, s'il n'a pas plus de `max` octets :
/// il peut grossir pendant qu'on le lit.
pub(crate) fn lire(f: impl Read, max: u64) -> io::Result<Option<Vec<u8>>> {
    let mut octets = Vec::new();
    f.take(max.saturating_add(1)).read_to_end(&mut octets)?;
    Ok((octets.len() as u64 <= max).then_some(octets))
}

pub(crate) fn est_executable(s: &Stat) -> bool {
    Mode::from_raw_mode(s.st_mode).contains(Mode::XUSR)
}

/// Les droits d'un fichier, avec ou sans « exécutable » : pour ceux qui
/// peuvent le lire.
fn droits(anciens: u32, executable: bool) -> Mode {
    let sans = Mode::from_raw_mode(anciens & 0o666);
    if executable {
        sans.union(Mode::from_raw_mode((anciens & 0o444) >> 2))
    } else {
        sans
    }
}

/// Écrit un fichier d'un coup, ses dossiers compris : on lit l'ancien ou le
/// nouveau, jamais une moitié. Un fichier déjà là garde ses droits, sauf
/// « exécutable ».
pub(crate) fn ecrire(
    dossier: &Path,
    relatif: &str,
    octets: &[u8],
    executable: bool,
) -> io::Result<()> {
    ecrire_avec(dossier, relatif, octets, executable, 0o666)
}

/// Comme [`ecrire`], pour le seul compte de Binome quand le fichier est neuf.
pub(crate) fn ecrire_prive(dossier: &Path, relatif: &str, octets: &[u8]) -> io::Result<()> {
    ecrire_avec(dossier, relatif, octets, false, 0o600)
}

fn ecrire_avec(
    dossier: &Path,
    relatif: &str,
    octets: &[u8],
    executable: bool,
    neuf: u32,
) -> io::Result<()> {
    let ici = parent(dossier, relatif, true)?;
    let nom = couper(relatif).1;
    let anciens = match trouver(&ici, nom)? {
        Trouve::Fichier(_, s) => Some(s.st_mode),
        _ => None,
    };
    let temporaire = format!("{EN_COURS}{}", uuid::Uuid::new_v4().simple());
    let options = OFlags::from_iter([
        OFlags::WRONLY,
        OFlags::CREATE,
        OFlags::EXCL,
        OFlags::CLOEXEC,
    ]);
    let f = rustix::fs::openat(&ici, &temporaire, options, Mode::from_raw_mode(neuf))?;
    let poser = || -> io::Result<()> {
        let mut f = File::from(f);
        f.write_all(octets)?;
        let anciens = match anciens {
            Some(a) => a,
            None => rustix::fs::fstat(&f)?.st_mode,
        };
        rustix::fs::fchmod(&f, droits(anciens, executable))?;
        Ok(rustix::fs::renameat(&ici, &temporaire, &ici, nom)?)
    };
    let fait = poser();
    if fait.is_err() {
        let _ = rustix::fs::unlinkat(&ici, &temporaire, AtFlags::empty());
    }
    fait
}

/// Pose un lien là où il n'y a rien.
pub(crate) fn lier(dossier: &Path, relatif: &str, cible: &[u8]) -> io::Result<()> {
    let ici = parent(dossier, relatif, true)?;
    Ok(rustix::fs::symlinkat(cible, &ici, couper(relatif).1)?)
}

/// Efface un fichier, ou un lien et jamais ce qu'il vise.
pub(crate) fn supprimer(dossier: &Path, relatif: &str) -> io::Result<()> {
    let ici = parent(dossier, relatif, false)?;
    Ok(rustix::fs::unlinkat(
        &ici,
        couper(relatif).1,
        AtFlags::empty(),
    )?)
}

/// Efface les dossiers restés vides au-dessus d'un chemin effacé.
pub(crate) fn ranger(dossier: &Path, relatif: &str) {
    let mut ici = relatif;
    while let Some((au_dessus, _)) = ici.rsplit_once('/') {
        let parti = parent(dossier, au_dessus, false).is_ok_and(|p| {
            rustix::fs::unlinkat(&p, couper(au_dessus).1, AtFlags::REMOVEDIR).is_ok()
        });
        if !parti {
            break;
        }
        ici = au_dessus;
    }
}
