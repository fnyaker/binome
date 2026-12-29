//! Lire et écrire les fichiers d'une racine sans jamais en sortir. Un agent
//! en conteneur pose des liens symboliques où il veut, à tout moment : chaque
//! dossier du chemin s'ouvre à partir du précédent, sans suivre de lien, et
//! ce qui s'ouvre est ce qu'on lit ou remplace.

use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::OwnedFd;
use std::path::Path;

use binome_langue::tr;
use rustix::fs::{AtFlags, FileType, Mode, OFlags, RenameFlags, Stat};

/// Le début du nom d'un fichier que Binome est en train d'écrire.
const EN_COURS: &str = ".binome-en-cours-";

/// Deux fichiers se comparent par morceaux de cette taille.
const MORCEAU: usize = 65_536;

/// Un fichier en train d'être écrit par Binome : personne n'a à le voir.
pub(crate) fn est_en_cours(nom: &str) -> bool {
    nom.starts_with(EN_COURS)
}

/// Un fichier ordinaire : sa taille et sa date de changement, en
/// nanosecondes (celle que rien ne peut antidater).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Fiche {
    pub(crate) taille: u64,
    pub(crate) date: i64,
}

pub(crate) fn fiche(s: &Stat) -> Fiche {
    Fiche {
        taille: s.st_size as u64,
        date: s
            .st_ctime
            .saturating_mul(1_000_000_000)
            .saturating_add(s.st_ctime_nsec as i64),
    }
}

pub(crate) fn sorte(s: &Stat) -> FileType {
    FileType::from_raw_mode(s.st_mode)
}

/// Ce qu'on trouve à un chemin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Lu {
    Absent,
    /// Un fichier ordinaire ; ses octets s'il en a `max` au plus.
    Fichier(Fiche, Option<Vec<u8>>),
    /// Un dossier, un lien, un tube…
    Autre,
}

/// Un fichier de la racine, ouvert.
pub(crate) enum Ouvert {
    Absent,
    Fichier(File, Stat),
    /// Un dossier, un lien, un tube…
    Autre,
}

/// De quoi ouvrir un dossier sans jamais suivre de lien.
pub(super) fn dossier() -> OFlags {
    OFlags::from_iter([OFlags::DIRECTORY, OFlags::NOFOLLOW, OFlags::CLOEXEC])
}

/// Le dossier et le nom d'un chemin relatif.
fn couper(relatif: &str) -> (&str, &str) {
    relatif.rsplit_once('/').unwrap_or(("", relatif))
}

/// Ouvre un dossier de la racine (vide : la racine) ; `creer` : crée ceux qui
/// manquent.
pub(crate) fn ouvrir_dossier(racine: &Path, relatif: &str, creer: bool) -> io::Result<OwnedFd> {
    let mut ici = rustix::fs::open(racine, dossier(), Mode::empty())?;
    for nom in relatif.split('/').filter(|n| !n.is_empty()) {
        ici = match rustix::fs::openat(&ici, nom, dossier(), Mode::empty()) {
            Err(e) if creer && e.kind() == ErrorKind::NotFound => {
                rustix::fs::mkdirat(&ici, nom, Mode::from_raw_mode(0o777))?;
                rustix::fs::openat(&ici, nom, dossier(), Mode::empty())?
            }
            autre => autre?,
        };
    }
    Ok(ici)
}

/// Ouvre un fichier ordinaire du dossier `ici` ; un tube n'attend pas.
fn ouvrir_fichier(ici: &OwnedFd, nom: &str) -> io::Result<Option<(File, Stat)>> {
    let options = OFlags::from_iter([OFlags::NOFOLLOW, OFlags::NONBLOCK, OFlags::CLOEXEC]);
    let f = match rustix::fs::openat(ici, nom, options, Mode::empty()) {
        // Un lien, ou une socket.
        Err(rustix::io::Errno::LOOP | rustix::io::Errno::NXIO) => return Ok(None),
        autre => autre?,
    };
    let s = rustix::fs::fstat(&f)?;
    Ok((sorte(&s) == FileType::RegularFile).then(|| (File::from(f), s)))
}

/// Une erreur qui dit que le chemin ne mène à rien.
fn absent(e: &io::Error) -> bool {
    // Un lien au milieu du chemin : « pas un dossier ».
    matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

/// Ouvre un fichier de la racine, pour le lire.
pub(crate) fn ouvrir(racine: &Path, relatif: &str) -> io::Result<Ouvert> {
    let (parent, nom) = couper(relatif);
    let ouvert = ouvrir_dossier(racine, parent, false).and_then(|d| ouvrir_fichier(&d, nom));
    match ouvert {
        Err(e) if absent(&e) => Ok(Ouvert::Absent),
        Err(e) => Err(e),
        Ok(None) => Ok(Ouvert::Autre),
        Ok(Some((f, s))) => Ok(Ouvert::Fichier(f, s)),
    }
}

/// Lit un fichier de la racine, `max` octets au plus.
pub(crate) fn lire(racine: &Path, relatif: &str, max: u64) -> io::Result<Lu> {
    Ok(match ouvrir(racine, relatif)? {
        Ouvert::Absent => Lu::Absent,
        Ouvert::Autre => Lu::Autre,
        Ouvert::Fichier(f, s) => Lu::Fichier(fiche(&s), lire_ouvert(&f, &s, max)?),
    })
}

/// Tout le fichier ouvert, s'il n'a pas plus de `max` octets.
pub(crate) fn lire_ouvert(f: &File, s: &Stat, max: u64) -> io::Result<Option<Vec<u8>>> {
    if s.st_size as u64 > max {
        return Ok(None);
    }
    au_plus(f, max)
}

/// Tout ce que `f` contient, s'il n'a pas plus de `max` octets : il peut
/// grossir pendant qu'on le lit.
fn au_plus(f: impl Read, max: u64) -> io::Result<Option<Vec<u8>>> {
    let mut octets = Vec::new();
    f.take(max + 1).read_to_end(&mut octets)?;
    Ok((octets.len() as u64 <= max).then_some(octets))
}

/// Le début d'un fichier du dossier ouvert `ici`, `max` octets au plus.
pub(crate) fn debut(ici: &OwnedFd, nom: &str, max: u64) -> io::Result<Option<Vec<u8>>> {
    let Some((f, _)) = ouvrir_fichier(ici, nom)? else {
        return Ok(None);
    };
    let mut octets = Vec::new();
    f.take(max).read_to_end(&mut octets)?;
    Ok(Some(octets))
}

/// Écrit un fichier d'un coup : on lit l'ancien ou le nouveau, jamais une
/// moitié. Ses dossiers sont créés, ses droits gardés.
pub(crate) fn ecrire(racine: &Path, relatif: &str, octets: &[u8]) -> io::Result<()> {
    remplacer(racine, relatif, None, |f| f.write_all(octets))
}

/// Remplace un fichier par ce que `remplir` y écrit. `modele` : les droits
/// d'un fichier neuf ; un fichier déjà là n'en prend que « exécutable ».
fn remplacer(
    racine: &Path,
    relatif: &str,
    modele: Option<Mode>,
    remplir: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    let (parent, nom) = couper(relatif);
    let ici = ouvrir_dossier(racine, parent, true)?;
    let droits = match rustix::fs::statat(&ici, nom, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(s) if sorte(&s) == FileType::RegularFile => {
            let anciens = Mode::from_raw_mode(s.st_mode);
            Some(modele.map_or(anciens, |m| avec_execution(anciens, est_executable(m))))
        }
        Ok(_) => return Err(io::Error::other(tr!("ce n'est pas un fichier"))),
        // Pas encore là ; une autre erreur se redira en le posant.
        Err(_) => modele,
    };
    let temporaire = format!("{EN_COURS}{}", binome_core::new_id());
    let options = OFlags::from_iter([
        OFlags::WRONLY,
        OFlags::CREATE,
        OFlags::EXCL,
        OFlags::CLOEXEC,
    ]);
    let f = rustix::fs::openat(&ici, &temporaire, options, Mode::from_raw_mode(0o666))?;
    let pose = || -> io::Result<()> {
        let mut f = File::from(f);
        remplir(&mut f)?;
        if let Some(d) = droits {
            rustix::fs::fchmod(&f, d)?;
        }
        Ok(rustix::fs::renameat(&ici, &temporaire, &ici, nom)?)
    };
    let fait = pose();
    if fait.is_err() {
        let _ = rustix::fs::unlinkat(&ici, &temporaire, AtFlags::empty());
    }
    fait
}

fn est_executable(m: Mode) -> bool {
    m.contains(Mode::XUSR)
}

/// Ces droits, avec ou sans « exécutable » : pour ceux qui peuvent lire.
fn avec_execution(m: Mode, executable: bool) -> Mode {
    let lecture = m.as_raw_mode() & 0o444;
    let sans = Mode::from_raw_mode(m.as_raw_mode() & 0o666);
    if executable {
        sans.union(Mode::from_raw_mode(lecture >> 2))
    } else {
        sans
    }
}

/// Ce qu'il y a à la place d'un fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sinon {
    Rien,
    Dossier,
    /// Un lien, un tube…
    Autre,
}

/// Ouvre le fichier d'un chemin.
fn ordinaire(racine: &Path, relatif: &str) -> io::Result<Result<(File, Stat), Sinon>> {
    let (parent, nom) = couper(relatif);
    let ouvert = ouvrir_dossier(racine, parent, false).and_then(|d| ouvrir_fichier(&d, nom));
    match ouvert {
        Err(e) if absent(&e) => Ok(Err(Sinon::Rien)),
        Err(e) => Err(e),
        Ok(None) if ouvrir_dossier(racine, relatif, false).is_ok() => Ok(Err(Sinon::Dossier)),
        Ok(None) => Ok(Err(Sinon::Autre)),
        Ok(Some(f)) => Ok(Ok(f)),
    }
}

/// Copie un fichier d'une racine dans une autre, au même chemin, avec ses
/// droits. `false` : il n'y a plus de fichier à copier.
pub(crate) fn copier(de: &Path, vers: &Path, relatif: &str) -> io::Result<bool> {
    let Ok((mut source, s)) = ordinaire(de, relatif)? else {
        return Ok(false);
    };
    let droits = Mode::from_raw_mode(s.st_mode & 0o777);
    // Le système partage les blocs du disque quand il sait le faire.
    remplacer(vers, relatif, Some(droits), |f| {
        io::copy(&mut source, f).map(drop)
    })?;
    Ok(true)
}

/// Le même contenu et le même droit de s'exécuter dans les deux racines ? Rien
/// des deux côtés, ou un dossier des deux côtés : pareils aussi.
pub(crate) fn pareils(a: &Path, b: &Path, relatif: &str) -> io::Result<bool> {
    let ((mut f, s), (mut g, t)) = match (ordinaire(a, relatif)?, ordinaire(b, relatif)?) {
        (Ok(f), Ok(g)) => (f, g),
        (Err(x), Err(y)) => return Ok(x == y && x != Sinon::Autre),
        _ => return Ok(false),
    };
    let executable = |s: &Stat| est_executable(Mode::from_raw_mode(s.st_mode));
    if s.st_size != t.st_size || executable(&s) != executable(&t) {
        return Ok(false);
    }
    let (mut x, mut y) = (vec![0; MORCEAU], vec![0; MORCEAU]);
    // Bornée par la taille : un fichier qui grossit pendant ce temps finit aussi.
    for _ in (0..s.st_size).step_by(MORCEAU) {
        let n = plein(&mut f, &mut x)?;
        if n != plein(&mut g, &mut y)? || x[..n] != y[..n] {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Remplit `tampon` tant qu'il reste de quoi lire.
fn plein(f: &mut File, tampon: &mut [u8]) -> io::Result<usize> {
    let max = tampon.len() as u64;
    let mut reste = &mut *tampon;
    let lus = io::copy(&mut f.take(max), &mut reste)?;
    Ok(lus as usize)
}

/// Ce fichier s'exécute-t-il ? `None` : ce n'en est pas un.
pub(crate) fn executable(racine: &Path, relatif: &str) -> io::Result<Option<bool>> {
    let f = ordinaire(racine, relatif)?.ok();
    Ok(f.map(|(_, s)| est_executable(Mode::from_raw_mode(s.st_mode))))
}

/// Rend un fichier exécutable, ou non.
pub(crate) fn rendre_executable(racine: &Path, relatif: &str, oui: bool) -> io::Result<()> {
    if let Ok((f, s)) = ordinaire(racine, relatif)? {
        rustix::fs::fchmod(&f, avec_execution(Mode::from_raw_mode(s.st_mode), oui))?;
    }
    Ok(())
}

/// Refait un lien d'une racine dans une autre, s'il est relatif : un lien
/// absolu ramènerait à l'original.
pub(crate) fn copier_lien(de: &Path, vers: &Path, relatif: &str) -> io::Result<()> {
    let (parent, nom) = couper(relatif);
    let la = ouvrir_dossier(de, parent, false)?;
    let cible = rustix::fs::readlinkat(&la, nom, Vec::new())?;
    if cible.to_bytes().starts_with(b"/") {
        return Ok(());
    }
    let ici = ouvrir_dossier(vers, parent, true)?;
    Ok(rustix::fs::symlinkat(&cible, &ici, nom)?)
}

/// Efface un fichier (ou un lien, jamais ce qu'il vise).
pub(crate) fn supprimer(racine: &Path, relatif: &str) -> io::Result<()> {
    let (parent, nom) = couper(relatif);
    let ici = ouvrir_dossier(racine, parent, false)?;
    Ok(rustix::fs::unlinkat(&ici, nom, AtFlags::empty())?)
}

/// Efface un dossier vide.
pub(crate) fn supprimer_dossier(racine: &Path, relatif: &str) -> io::Result<()> {
    let (parent, nom) = couper(relatif);
    let ici = ouvrir_dossier(racine, parent, false)?;
    Ok(rustix::fs::unlinkat(&ici, nom, AtFlags::REMOVEDIR)?)
}

/// Renomme sans jamais remplacer ce qui porte déjà le nouveau nom.
pub(crate) fn renommer(racine: &Path, de: &str, vers: &str) -> io::Result<()> {
    let (parent_de, nom_de) = couper(de);
    let (parent_vers, nom_vers) = couper(vers);
    let la = ouvrir_dossier(racine, parent_de, false)?;
    let ici = ouvrir_dossier(racine, parent_vers, true)?;
    Ok(rustix::fs::renameat_with(
        &la,
        nom_de,
        &ici,
        nom_vers,
        RenameFlags::NOREPLACE,
    )?)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    fn banc() -> (tempfile::TempDir, tempfile::TempDir) {
        let (racine, dehors) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::write(dehors.path().join("secret"), "secret").unwrap();
        symlink(dehors.path(), racine.path().join("trou")).unwrap();
        symlink(dehors.path().join("secret"), racine.path().join("lien")).unwrap();
        (racine, dehors)
    }

    fn texte(l: Lu) -> Option<String> {
        match l {
            Lu::Fichier(_, Some(o)) => Some(String::from_utf8(o).unwrap()),
            _ => None,
        }
    }

    #[test]
    fn a_file_is_written_whole_then_read() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        assert_eq!(lire(r, "a/b/c.txt", 9).unwrap(), Lu::Absent);
        assert!(!r.join("a").exists(), "lire ne crée rien");
        // Une vraie erreur n'est pas une absence.
        assert!(lire(r, &"x".repeat(300), 9).is_err());
        ecrire(r, "a/b/c.txt", b"123456789").unwrap();
        let Lu::Fichier(f, Some(o)) = lire(r, "a/b/c.txt", 9).unwrap() else {
            panic!()
        };
        assert_eq!((f.taille, o.as_slice()), (9, b"123456789".as_slice()));
        let il_y_a = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos() as i64
            - f.date;
        assert!((0..10_000_000_000).contains(&il_y_a), "{il_y_a}");
        assert!(matches!(lire(r, "a/b/c.txt", 8).unwrap(), Lu::Fichier(f, None) if f.taille == 9));
        // Ses droits restent, et rien ne traîne.
        let script = r.join("a/b/c.txt");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o750)).unwrap();
        ecrire(r, "a/b/c.txt", b"x").unwrap();
        assert_eq!(
            script.metadata().unwrap().permissions().mode() & 0o777,
            0o750
        );
        assert_eq!(std::fs::read_dir(r.join("a/b")).unwrap().count(), 1);
        assert_eq!(lire(r, "a/b", 9).unwrap(), Lu::Autre);
        assert_eq!(lire(r, "a/b/c.txt/d", 9).unwrap(), Lu::Absent);
        assert!(ecrire(r, "a/b", b"x").is_err(), "un dossier");
        assert_eq!(std::fs::read_dir(r.join("a")).unwrap().count(), 1);
        let bout = debut(&ouvrir_dossier(r, "a/b", false).unwrap(), "c.txt", 9).unwrap();
        assert_eq!(bout.unwrap(), b"x");
    }

    #[test]
    fn no_link_is_ever_followed() {
        let (racine, dehors) = banc();
        let r = racine.path();
        assert_eq!(lire(r, "trou/secret", 99).unwrap(), Lu::Absent);
        assert_eq!(lire(r, "lien", 99).unwrap(), Lu::Autre);
        let ici = ouvrir_dossier(r, "", false).unwrap();
        assert_eq!(debut(&ici, "lien", 9).unwrap(), None);
        assert!(ouvrir_dossier(r, "trou", false).is_err());
        assert!(ecrire(r, "trou/secret", b"x").is_err());
        assert!(ecrire(r, "trou/neuf", b"x").is_err());
        assert!(ecrire(r, "trou/sous/neuf", b"x").is_err());
        assert!(ecrire(r, "lien", b"x").is_err());
        assert!(supprimer(r, "trou/secret").is_err());
        std::fs::write(r.join("a"), "a").unwrap();
        assert!(renommer(r, "a", "trou/a").is_err());
        assert!(renommer(r, "trou/secret", "b").is_err());
        assert_eq!(std::fs::read_dir(dehors.path()).unwrap().count(), 1);
        assert_eq!(
            std::fs::read_to_string(dehors.path().join("secret")).unwrap(),
            "secret"
        );
        // Effacer un lien n'efface que lui.
        supprimer(r, "lien").unwrap();
        assert!(dehors.path().join("secret").exists());
        assert!(!r.join("lien").is_symlink());
    }

    #[test]
    fn a_file_that_grows_is_not_cut_in_silence() {
        assert_eq!(au_plus(&b"1234"[..], 4).unwrap().unwrap(), b"1234");
        assert_eq!(au_plus(&b"12345"[..], 4).unwrap(), None);
        assert_eq!(au_plus(&b""[..], 0).unwrap().unwrap(), b"");
    }

    #[test]
    fn a_failed_write_leaves_nothing() {
        let d = tempfile::tempdir().unwrap();
        assert!(ecrire(d.path(), &"x".repeat(300), b"x").is_err());
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_pipe_never_blocks() {
        let d = tempfile::tempdir().unwrap();
        let tube = d.path().join("tube");
        rustix::fs::mknodat(
            rustix::fs::CWD,
            &tube,
            FileType::Fifo,
            Mode::from_raw_mode(0o600),
            0,
        )
        .unwrap();
        assert_eq!(lire(d.path(), "tube", 9).unwrap(), Lu::Autre);
    }

    #[test]
    fn renaming_never_replaces() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        ecrire(r, "a", b"a").unwrap();
        ecrire(r, "b", b"b").unwrap();
        let e = renommer(r, "a", "b").unwrap_err();
        assert_eq!(e.kind(), ErrorKind::AlreadyExists);
        renommer(r, "a", "x/y/a").unwrap();
        assert_eq!(texte(lire(r, "x/y/a", 9).unwrap()).unwrap(), "a");
        assert_eq!(lire(r, "a", 9).unwrap(), Lu::Absent);
        assert!(supprimer_dossier(r, "x").is_err(), "pas vide");
        supprimer(r, "x/y/a").unwrap();
        supprimer_dossier(r, "x/y").unwrap();
        assert!(!r.join("x/y").exists());
        assert!(supprimer(r, "x/y/a").is_err());
        assert!(est_en_cours(&format!("{EN_COURS}1")) && !est_en_cours(".binome"));
    }

    fn droits(p: &Path) -> u32 {
        p.metadata().unwrap().permissions().mode() & 0o777
    }

    fn regler(p: &Path, droits: u32) {
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(droits)).unwrap();
    }

    #[test]
    fn a_copy_keeps_the_rights_and_an_existing_file_only_takes_execution() {
        let (de, vers) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (de, vers) = (de.path(), vers.path());
        ecrire(de, "a/s.sh", b"#!").unwrap();
        regler(&de.join("a/s.sh"), 0o700);
        assert!(copier(de, vers, "a/s.sh").unwrap());
        assert_eq!(texte(lire(vers, "a/s.sh", 9).unwrap()).unwrap(), "#!");
        assert_eq!(droits(&vers.join("a/s.sh")), 0o700);
        assert!(pareils(de, vers, "a/s.sh").unwrap());
        // Déjà là : ses droits restent, sauf « exécutable ».
        regler(&vers.join("a/s.sh"), 0o640);
        assert!(!pareils(de, vers, "a/s.sh").unwrap(), "plus exécutable");
        assert_eq!(executable(vers, "a/s.sh").unwrap(), Some(false));
        assert!(copier(de, vers, "a/s.sh").unwrap());
        assert_eq!(droits(&vers.join("a/s.sh")), 0o750);
        assert_eq!(executable(vers, "a/s.sh").unwrap(), Some(true));
        rendre_executable(vers, "a/s.sh", false).unwrap();
        assert_eq!(droits(&vers.join("a/s.sh")), 0o640);
        // Rien à copier : rien n'est créé.
        assert!(!copier(de, vers, "b/absent").unwrap());
        assert!(!copier(de, vers, "a").unwrap());
        assert!(!vers.join("b").exists());
        assert_eq!(executable(de, "a").unwrap(), None);
        rendre_executable(de, "absent", true).unwrap();
    }

    #[test]
    fn two_files_are_compared_to_their_end() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (a, b) = (a.path(), b.path());
        assert!(pareils(a, b, "f").unwrap(), "absent des deux");
        for taille in [0, 1, MORCEAU, MORCEAU + 1, 3 * MORCEAU] {
            let mut octets = vec![7; taille];
            ecrire(a, "f", &octets).unwrap();
            ecrire(b, "f", &octets).unwrap();
            assert!(pareils(a, b, "f").unwrap(), "{taille}");
            if let Some(dernier) = octets.last_mut() {
                *dernier = 8;
                ecrire(b, "f", &octets).unwrap();
                assert!(!pareils(a, b, "f").unwrap(), "{taille}");
            }
        }
        ecrire(b, "f", b"court").unwrap();
        assert!(!pareils(a, b, "f").unwrap());
        supprimer(b, "f").unwrap();
        assert!(!pareils(a, b, "f").unwrap());
        assert!(!pareils(b, a, "f").unwrap());
        std::fs::create_dir(a.join("d")).unwrap();
        assert!(!pareils(a, b, "d").unwrap(), "un dossier et rien");
        std::fs::create_dir(b.join("d")).unwrap();
        assert!(pareils(a, b, "d").unwrap());
        // Un lien n'est jamais pareil.
        for r in [a, b] {
            symlink("d", r.join("l")).unwrap();
        }
        assert!(!pareils(a, b, "l").unwrap());
    }

    #[test]
    fn only_a_relative_link_is_made_again() {
        let (racine, _dehors) = banc();
        let vers = tempfile::tempdir().unwrap();
        let r = racine.path();
        std::fs::create_dir(r.join("a")).unwrap();
        symlink("../b", r.join("a/l")).unwrap();
        copier_lien(r, vers.path(), "a/l").unwrap();
        let refait = std::fs::read_link(vers.path().join("a/l")).unwrap();
        assert_eq!(refait, Path::new("../b"));
        copier_lien(r, vers.path(), "lien").unwrap();
        assert!(!vers.path().join("lien").is_symlink());
        assert!(copier_lien(r, vers.path(), "absent").is_err());
    }

    #[test]
    fn big_files_are_compared_to_their_end() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut texte = vec![b'x'; MORCEAU + 1];
        std::fs::write(a.path().join("f"), &texte).unwrap();
        std::fs::write(b.path().join("f"), &texte).unwrap();
        assert!(pareils(a.path(), b.path(), "f").unwrap());
        texte[MORCEAU] = b'y';
        std::fs::write(b.path().join("f"), &texte).unwrap();
        assert!(!pareils(a.path(), b.path(), "f").unwrap());
        // Deux fichiers vides aussi.
        std::fs::write(a.path().join("f"), "").unwrap();
        std::fs::write(b.path().join("f"), "").unwrap();
        assert!(pareils(a.path(), b.path(), "f").unwrap());
    }

    #[test]
    fn a_disk_error_is_not_a_missing_file() {
        let d = tempfile::tempdir().unwrap();
        let long = "x".repeat(300);
        assert!(copier(d.path(), d.path(), &long).is_err());
        assert!(!copier(d.path(), d.path(), "rien").unwrap());
    }
}
