//! Lit les tests du dossier de travail, sans suivre de lien (voir
//! `docs/qualite.md`).

use std::ffi::CStr;
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::OwnedFd;
use std::path::Path;

use binome_core::essais::{self, Releves, TAILLE_MAX};
use binome_core::recettes::IGNORES;
use rustix::fs::{FileType, Mode, OFlags};

use super::copie::{REFAITS, SANS_SUIVRE, entrees, ouvrir, refait};
use crate::code::disque;

const FICHIERS_MAX: usize = 20_000;
const PROFONDEUR_MAX: usize = 32;

/// Les tests de `source`, par fichier. Ce qui ne se lit pas est passé.
pub(super) fn relever(source: &Path) -> io::Result<Releves> {
    let mut out = Releves::new();
    let de = disque::ouvrir_dossier(source, "", false)?;
    dossier(&de, "", PROFONDEUR_MAX, &mut 0, &mut out)?;
    Ok(out)
}

fn dossier(
    ici: &OwnedFd,
    chemin: &str,
    reste: usize,
    lus: &mut usize,
    out: &mut Releves,
) -> io::Result<()> {
    for (nom, s) in entrees(ici)? {
        let Ok(n) = nom.to_str() else { continue };
        match disque::sorte(&s) {
            FileType::Directory if reste > 0 => {
                if IGNORES.contains(&n) || refait(ici, &nom, &s, &REFAITS)? {
                    continue;
                }
                let dedans = ouvrir(ici, &nom)?;
                dossier(&dedans, &format!("{chemin}{n}/"), reste - 1, lus, out)?;
            }
            FileType::RegularFile if essais::a_lire(n) && s.st_size as u64 <= TAILLE_MAX => {
                *lus += 1;
                if *lus > FICHIERS_MAX {
                    return Ok(());
                }
                if let Some(r) = lire(ici, &nom).ok().and_then(|t| essais::relever(&t)) {
                    out.insert(format!("{chemin}{n}"), r);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn lire(ici: &OwnedFd, nom: &CStr) -> io::Result<String> {
    let lecture = SANS_SUIVRE.union(OFlags::NONBLOCK);
    let f = File::from(rustix::fs::openat(ici, nom, lecture, Mode::empty())?);
    let mut octets = Vec::new();
    f.take(TAILLE_MAX).read_to_end(&mut octets)?;
    Ok(String::from_utf8_lossy(&octets).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn only_the_tests_written_in_the_project_are_read() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        let poser = |chemin: &str, texte: &str| {
            fs::create_dir_all(p.join(chemin).parent().unwrap()).unwrap();
            fs::write(p.join(chemin), texte).unwrap();
        };
        let test = "def test_a():\n    assert x\n";
        poser("de/test_a.py", test);
        poser("de/src/b/test_b.py", test);
        poser("de/src/code.py", "x = 1\n");
        poser("de/node_modules/x/test_c.py", test);
        poser("de/venv/CACHEDIR.TAG", "");
        poser("de/venv/test_d.py", test);
        poser("de/notes.txt", test);
        poser("de/gros.py", &format!("{test}{}", "#".repeat(1024 * 1024)));
        poser("dehors/test_e.py", test);
        symlink(p.join("dehors"), p.join("de/lien")).unwrap();
        symlink(p.join("dehors/test_e.py"), p.join("de/test_e.py")).unwrap();
        poser(
            &format!("de/{}test_f.py", "d/".repeat(PROFONDEUR_MAX)),
            test,
        );
        poser(
            &format!("de/{}test_g.py", "d/".repeat(PROFONDEUR_MAX + 1)),
            test,
        );
        let r = relever(&p.join("de")).unwrap();
        let profond = format!("{}test_f.py", "d/".repeat(PROFONDEUR_MAX));
        assert_eq!(
            r.keys().map(String::as_str).collect::<Vec<_>>(),
            [&*profond, "src/b/test_b.py", "test_a.py"]
        );
        assert!(relever(&p.join("rien")).is_err());
        // Au-delà du nombre de fichiers permis, on s'arrête.
        let de = disque::ouvrir_dossier(&p.join("de"), "", false).unwrap();
        for (deja, voulus) in [(FICHIERS_MAX - 1, 1), (FICHIERS_MAX, 0)] {
            let (mut lus, mut vus) = (deja, Releves::new());
            dossier(&de, "", 0, &mut lus, &mut vus).unwrap();
            assert_eq!(vus.len(), voulus);
        }
    }
}
