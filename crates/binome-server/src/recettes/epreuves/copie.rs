//! La copie figée du dossier de travail où tournent les tests d'une version
//! montrée (voir `docs/apercu.md` § 6) : l'agent peut continuer pendant ce
//! temps. Elle sert d'une fois sur l'autre : seul ce qui a changé est recopié,
//! et ce que les outils ont construit y reste.
//!
//! Les tests écrivent dans la copie, liens compris : aucun lien n'est suivi, ni
//! à la lecture ni à l'écriture.

use std::collections::BTreeMap;
use std::ffi::{CStr, CString};
use std::fs::File;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, BufRead, BufReader, Read, Seek, Write};
use std::os::fd::OwnedFd;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use binome_core::essais;
use binome_langue::tr;
use rustix::fs::{AtFlags, FileType, Mode, OFlags, Stat, Timespec, Timestamps};
use rustix::io::Errno;

use crate::code::disque;

/// Ce que les outils refont : ni copié, ni effacé de la copie.
pub(super) const REFAITS: [&str; 6] = [
    ".git",
    ".next",
    ".vite",
    "__pycache__",
    ".mypy_cache",
    ".pytest_cache",
];
/// Le fichier par lequel Cargo, pytest… marquent un dossier à ne pas copier.
const MARQUE_CACHE: &str = "CACHEDIR.TAG";
const PROFONDEUR_MAX: usize = 64;
/// Aucun lien n'est suivi, aucun descripteur ne passe aux programmes lancés.
pub(super) const SANS_SUIVRE: OFlags = OFlags::NOFOLLOW.union(OFlags::CLOEXEC);
/// Le nom d'un fichier en cours de copie.
const TEMPORAIRE: &CStr = c".binome-en-cours-copie";

/// Au plus tant de fichiers et d'octets.
#[derive(Clone, Copy)]
pub(super) struct Bornes {
    pub(super) entrees: usize,
    pub(super) octets: u64,
}

pub(super) const BORNES: Bornes = Bornes {
    entrees: 500_000,
    octets: 5 * 1024 * 1024 * 1024,
};

/// Ce qu'une image ne reçoit pas : l'historique du code.
const HORS_IMAGE: [&str; 1] = [".git"];

struct Copie<'a> {
    /// Les dossiers laissés de côté, en plus des caches marqués.
    laisses: &'a [&'a str],
    /// Ce que valent les noms, tailles et dates de tout ce qui est copié.
    empreinte: DefaultHasher,
    reste: Bornes,
    arret: &'a AtomicBool,
}

/// Rend `cible` pareille à `source`, et une empreinte : la même deux fois, le
/// code n'a pas changé. Une erreur est un texte pour l'humain.
pub(super) fn figer(
    source: &Path,
    cible: &Path,
    bornes: Bornes,
    arret: &AtomicBool,
) -> Result<u64, String> {
    copier(source, cible, "", &REFAITS, bornes, arret)
}

/// Copie `dossier` de `source` au même endroit de `cible`, pour en fabriquer
/// une image.
pub(crate) fn pour_une_image(
    source: &Path,
    cible: &Path,
    dossier: &str,
    arret: &AtomicBool,
) -> Result<(), String> {
    copier(source, cible, dossier, &HORS_IMAGE, BORNES, arret).map(|_| ())
}

fn copier(
    source: &Path,
    cible: &Path,
    dossier: &str,
    laisses: &[&str],
    bornes: Bornes,
    arret: &AtomicBool,
) -> Result<u64, String> {
    let mut c = Copie {
        laisses,
        empreinte: DefaultHasher::new(),
        reste: bornes,
        arret,
    };
    std::fs::create_dir_all(cible)
        .and_then(|()| {
            let de = disque::ouvrir_dossier(source, dossier, false)?;
            let vers = disque::ouvrir_dossier(cible, dossier, true)?;
            c.dossier(&de, &vers, 0)?;
            Ok(c.empreinte.finish())
        })
        .map_err(|e| tr!("La copie du dossier de travail a échoué : {e}."))
}

fn etat(ici: &OwnedFd, nom: &CStr) -> io::Result<Option<Stat>> {
    match rustix::fs::statat(ici, nom, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(s) => Ok(Some(s)),
        Err(Errno::NOENT) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn entrees(ici: &OwnedFd) -> io::Result<BTreeMap<CString, Stat>> {
    let mut out = BTreeMap::new();
    for e in rustix::fs::Dir::read_from(ici)? {
        let nom = e?.file_name().to_owned();
        if nom.as_c_str() == c"." || nom.as_c_str() == c".." {
            continue;
        }
        // Disparu entre-temps : il n'y est plus.
        if let Some(s) = etat(ici, &nom)? {
            out.insert(nom, s);
        }
    }
    Ok(out)
}

fn est_dossier(s: &Stat) -> bool {
    disque::sorte(s) == FileType::Directory
}

pub(super) fn ouvrir(ici: &OwnedFd, nom: &CStr) -> io::Result<OwnedFd> {
    Ok(rustix::fs::openat(
        ici,
        nom,
        SANS_SUIVRE.union(OFlags::DIRECTORY),
        Mode::empty(),
    )?)
}

/// Un dossier que les outils refont : l'un de `laisses`, ou un cache marqué.
pub(super) fn refait(ici: &OwnedFd, nom: &CStr, s: &Stat, laisses: &[&str]) -> io::Result<bool> {
    if !est_dossier(s) {
        return Ok(false);
    }
    if nom.to_str().is_ok_and(|n| laisses.contains(&n)) {
        return Ok(true);
    }
    let marque = CString::new(MARQUE_CACHE).expect("sans zéro");
    Ok(etat(&ouvrir(ici, nom)?, &marque)?.is_some())
}

/// Efface une entrée et tout ce qu'elle contient, sans suivre de lien.
fn effacer(ici: &OwnedFd, nom: &CStr, s: &Stat) -> io::Result<()> {
    if !est_dossier(s) {
        return Ok(rustix::fs::unlinkat(ici, nom, AtFlags::empty())?);
    }
    let dedans = ouvrir(ici, nom)?;
    for (n, s) in entrees(&dedans)? {
        effacer(&dedans, &n, &s)?;
    }
    Ok(rustix::fs::unlinkat(ici, nom, AtFlags::REMOVEDIR)?)
}

/// Même sorte, même taille, même date : le même fichier.
fn pareil(a: &Stat, b: &Stat) -> bool {
    disque::sorte(b) == FileType::RegularFile
        && (a.st_size, a.st_mtime, a.st_mtime_nsec) == (b.st_size, b.st_mtime, b.st_mtime_nsec)
}

impl Copie<'_> {
    /// Une entrée de plus tient-elle dans les bornes ?
    fn compter(&mut self, octets: u64) -> io::Result<()> {
        if self.arret.load(Ordering::Relaxed) {
            return Err(io::Error::other(tr!("elle a été arrêtée")));
        }
        let trop = || io::Error::other(tr!("il est trop gros (5 Go ou 500 000 fichiers au plus)"));
        self.reste.entrees = self.reste.entrees.checked_sub(1).ok_or_else(trop)?;
        self.reste.octets = self.reste.octets.checked_sub(octets).ok_or_else(trop)?;
        Ok(())
    }

    fn dossier(&mut self, de: &OwnedFd, vers: &OwnedFd, profondeur: usize) -> io::Result<()> {
        if profondeur > PROFONDEUR_MAX {
            return Err(io::Error::other(tr!("ses dossiers sont trop imbriqués")));
        }
        let voulues = entrees(de)?;
        let mut la = entrees(vers)?;
        for (nom, s) in &la {
            if !voulues.contains_key(nom) && !refait(vers, nom, s, self.laisses)? {
                effacer(vers, nom, s)?;
            }
        }
        for (nom, s) in &voulues {
            if nom.to_str().is_ok_and(disque::est_en_cours) || refait(de, nom, s, self.laisses)? {
                continue;
            }
            (profondeur, nom).hash(&mut self.empreinte);
            // Un dossier change de date quand un outil y range un cache.
            if !est_dossier(s) {
                (s.st_size, s.st_mtime, s.st_mtime_nsec).hash(&mut self.empreinte);
            }
            let mut deja = la.remove(nom);
            let sorte = disque::sorte(s);
            if let Some(d) = deja.filter(|d| disque::sorte(d) != sorte) {
                effacer(vers, nom, &d)?;
                deja = None;
            }
            match sorte {
                FileType::Directory => {
                    self.compter(0)?;
                    if deja.is_none() {
                        rustix::fs::mkdirat(vers, nom, Mode::from_raw_mode(0o777))?;
                    }
                    self.dossier(&ouvrir(de, nom)?, &ouvrir(vers, nom)?, profondeur + 1)?;
                }
                FileType::RegularFile => {
                    self.compter(s.st_size as u64)?;
                    if !deja.is_some_and(|d| pareil(s, &d)) {
                        fichier(de, vers, nom, deja.as_ref())?;
                    }
                }
                FileType::Symlink => {
                    self.compter(0)?;
                    lien(de, vers, nom, deja.is_some())?;
                }
                // Une socket, un tube : rien à tester.
                _ => {}
            }
        }
        Ok(())
    }
}

/// La date d'un fichier réécrit dans la copie : après celle d'avant, d'une
/// seconde au moins. Cargo et Python reconnaissent un changement à la date.
fn plus_tard(deja: &Stat) -> Timespec {
    let maintenant = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Timespec {
        tv_sec: (maintenant.as_secs() as i64).max(deja.st_mtime + 1),
        tv_nsec: maintenant.subsec_nanos().into(),
    }
}

fn dater(f: &File, date: Timespec) -> io::Result<()> {
    let dates = Timestamps {
        last_access: date,
        last_modification: date,
    };
    Ok(rustix::fs::futimens(f, &dates)?)
}

fn lire_ici(ici: &OwnedFd, nom: &CStr) -> io::Result<File> {
    // Un tube apparu entre-temps ne bloque pas.
    let lecture = SANS_SUIVRE.union(OFlags::NONBLOCK);
    Ok(rustix::fs::openat(ici, nom, lecture, Mode::empty())?.into())
}

/// Le fichier temporaire, vide, où écrire ce qui remplacera une entrée.
fn temporaire(vers: &OwnedFd) -> io::Result<File> {
    if let Some(reste) = etat(vers, TEMPORAIRE)? {
        effacer(vers, TEMPORAIRE, &reste)?;
    }
    let neuf = OFlags::CREATE.union(OFlags::EXCL);
    let ecriture = SANS_SUIVRE.union(OFlags::WRONLY).union(neuf);
    let droits = Mode::from_raw_mode(0o600);
    Ok(rustix::fs::openat(vers, TEMPORAIRE, ecriture, droits)?.into())
}

/// Le dossier d'un fichier de la copie, et son nom, sans suivre de lien.
fn situer(cible: &Path, chemin: &str) -> io::Result<(OwnedFd, CString)> {
    let mut ici = disque::ouvrir_dossier(cible, "", false)?;
    let (dossiers, nom) = chemin.rsplit_once('/').unwrap_or(("", chemin));
    for d in dossiers.split('/').filter(|d| !d.is_empty()) {
        if d == ".." {
            return Err(Errno::INVAL.into());
        }
        ici = ouvrir(&ici, &CString::new(d)?)?;
    }
    Ok((ici, CString::new(nom)?))
}

/// Le texte d'un fichier de la copie.
pub(super) fn lire(cible: &Path, chemin: &str) -> io::Result<String> {
    let (ici, nom) = situer(cible, chemin)?;
    let mut f = lire_ici(&ici, &nom)?;
    if !f.metadata()?.is_file() || f.metadata()?.len() > essais::TAILLE_MAX {
        return Err(Errno::INVAL.into());
    }
    let mut texte = String::new();
    f.read_to_string(&mut texte)?;
    Ok(texte)
}

/// Réécrit un fichier de la copie, qui garde ses droits.
pub(super) fn reecrire(cible: &Path, chemin: &str, texte: &str) -> io::Result<()> {
    let (ici, nom) = situer(cible, chemin)?;
    let s = etat(&ici, &nom)?.ok_or(Errno::NOENT)?;
    if disque::sorte(&s) != FileType::RegularFile {
        return Err(Errno::INVAL.into());
    }
    let mut neuf = temporaire(&ici)?;
    neuf.write_all(texte.as_bytes())?;
    rustix::fs::fchmod(&neuf, Mode::from_raw_mode(s.st_mode))?;
    dater(&neuf, plus_tard(&s))?;
    Ok(rustix::fs::renameat(&ici, TEMPORAIRE, &ici, &nom)?)
}

/// Le même contenu, malgré des dates différentes ?
fn memes_octets(a: &File, b: &File) -> io::Result<bool> {
    let (mut a, mut b) = (BufReader::new(a), BufReader::new(b));
    loop {
        let (x, y) = (a.fill_buf()?, b.fill_buf()?);
        let n = x.len().min(y.len());
        if x[..n] != y[..n] {
            return Ok(false);
        }
        if n == 0 {
            return Ok(x.len() == y.len());
        }
        a.consume(n);
        b.consume(n);
    }
}

/// Copie un fichier, sa date et ses droits compris. `deja` : celui d'avant.
/// Plus récent (un défaut glissé, voir `detection`), il ne rajeunit jamais :
/// ce qui en a été construit passerait pour à jour.
fn fichier(de: &OwnedFd, vers: &OwnedFd, nom: &CStr, deja: Option<&Stat>) -> io::Result<()> {
    let mut source = match lire_ici(de, nom) {
        // Effacé pendant la copie.
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        autre => autre?,
    };
    let s = rustix::fs::fstat(&source)?;
    let mut date = Timespec {
        tv_sec: s.st_mtime,
        tv_nsec: s.st_mtime_nsec as _,
    };
    if let Some(d) = deja.filter(|d| (d.st_mtime, d.st_mtime_nsec) > (s.st_mtime, s.st_mtime_nsec))
    {
        if (d.st_size, d.st_mode) == (s.st_size, s.st_mode)
            && memes_octets(&source, &lire_ici(vers, nom)?)?
        {
            return Ok(());
        }
        source.rewind()?;
        date = plus_tard(d);
    }
    let mut neuf = temporaire(vers)?;
    io::copy(&mut source, &mut neuf)?;
    rustix::fs::fchmod(&neuf, Mode::from_raw_mode(s.st_mode))?;
    dater(&neuf, date)?;
    Ok(rustix::fs::renameat(vers, TEMPORAIRE, vers, nom)?)
}

/// Refait un lien, sans regarder où il mène.
fn lien(de: &OwnedFd, vers: &OwnedFd, nom: &CStr, deja: bool) -> io::Result<()> {
    let vise = match rustix::fs::readlinkat(de, nom, Vec::new()) {
        Err(Errno::NOENT) => return Ok(()),
        autre => autre?,
    };
    if deja {
        if rustix::fs::readlinkat(vers, nom, Vec::new())? == vise {
            return Ok(());
        }
        rustix::fs::unlinkat(vers, nom, AtFlags::empty())?;
    }
    Ok(rustix::fs::symlinkat(&vise, vers, nom)?)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

    use super::*;

    struct Banc {
        d: tempfile::TempDir,
    }

    impl Banc {
        fn neuf() -> Banc {
            let d = tempfile::tempdir().unwrap();
            fs::create_dir(d.path().join("de")).unwrap();
            Banc { d }
        }

        fn poser(&self, chemin: &str, texte: &str) {
            let p = self.d.path().join(chemin);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, texte).unwrap();
        }

        fn lu(&self, chemin: &str) -> Option<String> {
            fs::read_to_string(self.d.path().join(chemin)).ok()
        }

        fn essayer(&self, bornes: Bornes) -> Result<u64, String> {
            let p = self.d.path();
            figer(
                &p.join("de"),
                &p.join("a/vers"),
                bornes,
                &AtomicBool::new(false),
            )
        }

        fn figer(&self) -> u64 {
            self.essayer(BORNES).unwrap()
        }
    }

    #[test]
    fn an_image_gets_its_folder_and_never_a_link_target() {
        let b = Banc::neuf();
        for f in [
            "web/.next/x",
            "web/.git/config",
            "web/target/CACHEDIR.TAG",
            "autre",
        ] {
            b.poser(&format!("de/{f}"), "x");
        }
        b.poser("dehors/web/garde", "g");
        let p = b.d.path();
        let copier = |vers: &str, dossier: &str| {
            fs::create_dir_all(p.join(vers)).unwrap();
            pour_une_image(
                &p.join("de"),
                &p.join(vers),
                dossier,
                &AtomicBool::new(false),
            )
        };
        copier("c", "web").unwrap();
        assert_eq!(b.lu("c/web/.next/x").unwrap(), "x");
        for absent in ["web/.git", "web/target", "autre"] {
            assert!(!p.join("c").join(absent).exists(), "{absent}");
        }
        // Un lien posé au milieu du chemin, d'un côté ou de l'autre.
        symlink(p.join("dehors"), p.join("de/lien")).unwrap();
        assert!(copier("c", "lien/web").is_err());
        fs::create_dir(p.join("d")).unwrap();
        symlink(p.join("dehors/web"), p.join("d/web")).unwrap();
        assert!(copier("d", "web").is_err());
        assert_eq!(b.lu("dehors/web/garde").unwrap(), "g");
    }

    #[test]
    fn a_copy_follows_the_source_and_keeps_what_was_built() {
        let b = Banc::neuf();
        b.poser("de/src/a.rs", "un");
        b.poser("de/b", "b");
        b.poser("de/node_modules/x/i.js", "x");
        b.poser("de/target/CACHEDIR.TAG", "");
        b.poser("de/target/gros", "gros");
        b.poser("de/.git/config", "g");
        b.poser("de/.binome-en-cours-1", "moitié");
        fs::set_permissions(b.d.path().join("de/b"), fs::Permissions::from_mode(0o750)).unwrap();
        b.figer();
        assert_eq!(b.lu("a/vers/src/a.rs").unwrap(), "un");
        assert_eq!(b.lu("a/vers/node_modules/x/i.js").unwrap(), "x");
        for absent in ["target", ".git", ".binome-en-cours-1"] {
            assert!(!b.d.path().join("a/vers").join(absent).exists(), "{absent}");
        }
        let (de, vers) = (
            b.d.path().join("de/b").metadata().unwrap(),
            b.d.path().join("a/vers/b").metadata().unwrap(),
        );
        assert_eq!(vers.mode() & 0o777, 0o750);
        assert_eq!(de.modified().unwrap(), vers.modified().unwrap());

        // Les tests construisent et laissent des traces dans la copie.
        b.poser("a/vers/target/CACHEDIR.TAG", "");
        b.poser("a/vers/target/binaire", "ok");
        b.poser("a/vers/__pycache__/a", "ok");
        b.poser("a/vers/trace/x", "x");
        b.poser("de/src/a.rs", "deux !");
        fs::remove_file(b.d.path().join("de/b")).unwrap();
        b.poser("de/b/c", "un dossier maintenant");
        b.figer();
        assert_eq!(b.lu("a/vers/src/a.rs").unwrap(), "deux !");
        assert_eq!(b.lu("a/vers/b/c").unwrap(), "un dossier maintenant");
        assert_eq!(b.lu("a/vers/target/binaire").unwrap(), "ok");
        assert_eq!(b.lu("a/vers/__pycache__/a").unwrap(), "ok");
        assert!(!b.d.path().join("a/vers/trace").exists());
    }

    #[test]
    fn a_rewritten_file_never_gets_younger() {
        let b = Banc::neuf();
        let vers = b.d.path().join("a/vers");
        let date = || {
            vers.join("src/a.rs")
                .metadata()
                .unwrap()
                .modified()
                .unwrap()
        };
        b.poser("de/src/a.rs", "a == b");
        fs::set_permissions(
            b.d.path().join("de/src/a.rs"),
            fs::Permissions::from_mode(0o750),
        )
        .unwrap();
        b.figer();
        assert_eq!(lire(&vers, "src/a.rs").unwrap(), "a == b");
        let mut avant = date();
        // Même taille, coup sur coup : Python compare des secondes.
        for texte in ["a != b", "a == b"] {
            reecrire(&vers, "src/a.rs", texte).unwrap();
            assert!(
                date().duration_since(UNIX_EPOCH).unwrap().as_secs()
                    > avant.duration_since(UNIX_EPOCH).unwrap().as_secs()
            );
            avant = date();
        }
        assert_eq!(
            vers.join("src/a.rs").metadata().unwrap().mode() & 0o777,
            0o750
        );
        // Remis comme avant : il garde sa date.
        b.figer();
        assert_eq!(date(), avant);
        // Resté abîmé, ou changé entre-temps : réécrit, et daté après.
        reecrire(&vers, "src/a.rs", "a != b").unwrap();
        avant = date();
        b.figer();
        assert_eq!(lire(&vers, "src/a.rs").unwrap(), "a == b");
        assert!(date() > avant);
        // Des droits différents se recopient aussi.
        fs::set_permissions(vers.join("src/a.rs"), fs::Permissions::from_mode(0o700)).unwrap();
        b.figer();
        assert_eq!(
            vers.join("src/a.rs").metadata().unwrap().mode() & 0o777,
            0o750
        );
    }

    #[test]
    fn a_file_of_the_copy_is_reached_without_following_links() {
        let b = Banc::neuf();
        b.poser("dehors/a", "secret");
        b.poser("de/ok", "ok");
        b.figer();
        let vers = b.d.path().join("a/vers");
        std::os::unix::fs::symlink(b.d.path().join("dehors"), vers.join("d")).unwrap();
        std::os::unix::fs::symlink(b.d.path().join("dehors/a"), vers.join("l")).unwrap();
        fs::create_dir(vers.join("vrai")).unwrap();
        for chemin in ["d/a", "l", "vrai/../ok", "absent", "vrai"] {
            assert!(lire(&vers, chemin).is_err(), "{chemin}");
            assert!(reecrire(&vers, chemin, "x").is_err(), "{chemin}");
        }
        assert_eq!(b.lu("dehors/a").unwrap(), "secret");
        fs::write(vers.join("ok"), "x".repeat(essais::TAILLE_MAX as usize)).unwrap();
        assert!(lire(&vers, "ok").is_ok());
        fs::write(vers.join("ok"), "x".repeat(essais::TAILLE_MAX as usize + 1)).unwrap();
        assert!(lire(&vers, "ok").is_err());
    }

    #[test]
    fn contents_are_compared_to_the_end() {
        let d = tempfile::tempdir().unwrap();
        let f = |nom: &str, t: &str| {
            fs::write(d.path().join(nom), t).unwrap();
            File::open(d.path().join(nom)).unwrap()
        };
        let long = "x".repeat(20_000);
        assert!(memes_octets(&f("a", &long), &f("b", &long)).unwrap());
        assert!(!memes_octets(&f("a", &long), &f("b", &format!("{}y", &long[1..]))).unwrap());
        assert!(!memes_octets(&f("a", &long), &f("b", &long[1..])).unwrap());
        assert!(memes_octets(&f("a", ""), &f("b", "")).unwrap());
    }

    #[test]
    fn an_unchanged_file_is_not_copied_again() {
        let b = Banc::neuf();
        b.poser("de/a", "un");
        let empreinte = b.figer();
        let ino = || b.d.path().join("a/vers/a").metadata().unwrap().ino();
        let avant = ino();
        assert_eq!(b.figer(), empreinte);
        assert_eq!(ino(), avant);
        // Ce que les outils refont ne change pas le code ; un fichier de plus, si.
        b.poser("de/target/CACHEDIR.TAG", "");
        b.poser("de/src/x", "x");
        let empreinte = b.figer();
        fs::create_dir(b.d.path().join("de/src/.git")).unwrap();
        assert_eq!(b.figer(), empreinte);
        b.poser("de/z", "");
        assert_ne!(b.figer(), empreinte);
        let avant = ino();
        b.figer();
        assert_eq!(ino(), avant);
        // Abîmé par un test : sa date le dit, il est refait.
        b.poser("a/vers/a", "XX");
        b.figer();
        assert_eq!(b.lu("a/vers/a").unwrap(), "un");
        // Même date, autre taille ; même taille, autre date.
        let date = b.d.path().join("de/a").metadata().unwrap().modified();
        b.poser("a/vers/a", "plus long");
        let f = File::options()
            .write(true)
            .open(b.d.path().join("a/vers/a"))
            .unwrap();
        let date = date.unwrap();
        f.set_modified(date).unwrap();
        b.figer();
        assert_eq!(b.lu("a/vers/a").unwrap(), "un");
        // Refait avec la date du projet : il n'y avait rien de plus récent.
        let refait = b.d.path().join("a/vers/a").metadata().unwrap();
        assert_eq!(refait.modified().unwrap(), date);
    }

    #[test]
    fn links_are_copied_never_followed() {
        let b = Banc::neuf();
        b.poser("dehors/secret", "secret");
        let p = b.d.path().to_path_buf();
        b.poser("de/src/a", "a");
        symlink("src/a", p.join("de/lien")).unwrap();
        symlink("src", p.join("de/dossier")).unwrap();
        b.figer();
        assert_eq!(
            fs::read_link(p.join("a/vers/lien")).unwrap(),
            Path::new("src/a")
        );
        assert!(p.join("a/vers/dossier").is_symlink());
        // Les tests ont remplacé un dossier par un lien vers dehors.
        fs::remove_dir_all(p.join("a/vers/src")).unwrap();
        symlink(p.join("dehors"), p.join("a/vers/src")).unwrap();
        symlink(p.join("dehors"), p.join("a/vers/autre")).unwrap();
        symlink(
            p.join("dehors/secret"),
            p.join("a/vers/.binome-en-cours-copie"),
        )
        .unwrap();
        fs::remove_file(p.join("de/lien")).unwrap();
        symlink("src", p.join("de/lien")).unwrap();
        b.poser("de/neuf", "n");
        b.figer();
        assert_eq!(b.lu("a/vers/src/a").unwrap(), "a");
        assert!(!p.join("a/vers/src").is_symlink());
        assert!(!p.join("a/vers/autre").is_symlink());
        assert_eq!(
            fs::read_link(p.join("a/vers/lien")).unwrap(),
            Path::new("src")
        );
        assert_eq!(fs::read_dir(p.join("dehors")).unwrap().count(), 1);
        assert_eq!(b.lu("dehors/secret").unwrap(), "secret");
    }

    #[test]
    fn only_a_real_folder_opens_as_one() {
        let b = Banc::neuf();
        b.poser("de/f", "x");
        b.poser("de/d/f", "x");
        symlink("d", b.d.path().join("de/lien")).unwrap();
        let ici = disque::ouvrir_dossier(&b.d.path().join("de"), "", false).unwrap();
        assert!(ouvrir(&ici, c"d").is_ok());
        assert!(ouvrir(&ici, c"lien").is_err());
        assert!(ouvrir(&ici, c"f").is_err());
        // Un fichier effacé pendant la copie ne l'arrête pas.
        let vers = ouvrir(&ici, c"d").unwrap();
        assert!(fichier(&ici, &vers, c"efface", None).is_ok());
        assert_eq!(b.lu("de/d/efface"), None);
        // Devenu un lien ou un dossier, il ne passe pas pour effacé.
        assert!(fichier(&ici, &vers, c"lien", None).is_err());
    }

    #[test]
    fn a_copy_has_limits_and_can_be_stopped() {
        let b = Banc::neuf();
        b.poser("de/a", "1234");
        b.poser("de/b", "1234");
        let juste = Bornes {
            entrees: 2,
            octets: 8,
        };
        assert!(b.essayer(juste).is_ok());
        for trop in [
            Bornes {
                entrees: 1,
                ..juste
            },
            Bornes { octets: 7, ..juste },
        ] {
            let e = b.essayer(trop).unwrap_err();
            assert!(e.contains("trop gros"), "{e}");
        }
        assert_eq!(BORNES.octets, 5_368_709_120);
        let p = b.d.path();
        let e = figer(
            &p.join("de"),
            &p.join("a/vers"),
            BORNES,
            &AtomicBool::new(true),
        );
        assert!(e.unwrap_err().contains("arrêtée"));
        assert!(b.essayer(BORNES).is_ok());
        let e = figer(
            &p.join("rien"),
            &p.join("x"),
            BORNES,
            &AtomicBool::new(false),
        );
        assert!(e.unwrap_err().starts_with("La copie du dossier de travail"));
        // Des dossiers sans fin ne font pas déborder la pile.
        let profond = |n: usize| "d/".repeat(n);
        b.poser(&format!("de/{}f", profond(PROFONDEUR_MAX)), "x");
        assert!(b.essayer(BORNES).is_ok());
        b.poser(&format!("de/{}f", profond(PROFONDEUR_MAX + 1)), "x");
        assert!(b.essayer(BORNES).unwrap_err().contains("imbriqués"));
    }
}
