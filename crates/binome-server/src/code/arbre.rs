//! Parcourir une racine : ce que `.gitignore` et les dossiers fabriqués
//! écartent ne se voit pas. Aucun lien n'est suivi ; un lien vers un fichier
//! de la même racine se montre, un lien vers dehors non.

use std::collections::BTreeMap;
use std::io::{self, ErrorKind};
use std::os::fd::OwnedFd;
use std::path::Path;

use binome_core::fichiers::{DEBUT_TEXTE, est_image, est_texte};
use ignore::Match;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use rustix::fs::{AtFlags, FileType};
use serde::Serialize;

use super::disque::{self, Fiche};

/// Ce qui se fabrique et ne se montre jamais, même sans `.gitignore`.
const FABRIQUES: [&str; 11] = [
    ".git",
    "node_modules",
    "target",
    ".next",
    ".vite",
    ".cache",
    ".venv",
    "venv",
    "__pycache__",
    ".mypy_cache",
    ".pytest_cache",
];
/// Au plus autant d'entrées parcourues.
const MAX_PARCOURS: usize = 200_000;
const MAX_PROFONDEUR: usize = 64;
/// Un `.gitignore` plus gros n'en est pas un.
const MAX_REGLES: u64 = 256 * 1024;
/// Au plus autant d'entrées dans la liste d'un dossier.
pub(crate) const MAX_ENTREES: usize = 2000;
/// Au-delà de 1 Mio, un fichier se liste mais ne s'ouvre pas.
pub(crate) const MAX_OUVERT: u64 = 1024 * 1024;

/// Les règles `.gitignore` d'une racine, du dossier le plus haut au plus
/// profond.
#[derive(Default)]
struct Regles {
    pile: Vec<Gitignore>,
}

impl Regles {
    /// Ajoute les règles du dossier `ici`, dont le chemin est `relatif`.
    fn entrer(&mut self, ici: &OwnedFd, relatif: &str) {
        let lire = |dossier: &OwnedFd, nom: &str| {
            let lu = disque::debut(dossier, nom, MAX_REGLES).ok().flatten();
            String::from_utf8_lossy(&lu.unwrap_or_default()).into_owned()
        };
        let mut regles = Vec::new();
        if relatif.is_empty() {
            // Les exclusions propres à cette copie du dépôt, moins fortes.
            let info = ouvrir_sous(ici, ".git").and_then(|g| ouvrir_sous(&g, "info"));
            regles.extend(info.map(|i| lire(&i, "exclude")));
        }
        regles.push(lire(ici, ".gitignore"));
        let mut b = GitignoreBuilder::new(Path::new("/").join(relatif));
        for ligne in regles.iter().flat_map(|r| r.lines()) {
            // Une règle illisible est laissée de côté.
            let _ = b.add_line(None, ligne);
        }
        self.pile
            .push(b.build().unwrap_or_else(|_| Gitignore::empty()));
    }

    fn sortir(&mut self) {
        self.pile.pop();
    }

    fn ecarte(&self, relatif: &str, dossier: bool) -> bool {
        let nom = relatif.rsplit('/').next().unwrap_or(relatif);
        if FABRIQUES.contains(&nom) || disque::est_en_cours(nom) {
            return true;
        }
        let chemin = Path::new("/").join(relatif);
        for regles in self.pile.iter().rev() {
            match regles.matched(&chemin, dossier) {
                Match::None => {}
                Match::Ignore(_) => return true,
                Match::Whitelist(_) => return false,
            }
        }
        false
    }
}

fn ouvrir_sous(ici: &OwnedFd, nom: &str) -> io::Result<OwnedFd> {
    let sans_droits = rustix::fs::Mode::empty();
    Ok(rustix::fs::openat(
        ici,
        nom,
        disque::dossier(),
        sans_droits,
    )?)
}

fn joindre(dossier: &str, nom: &str) -> String {
    if dossier.is_empty() {
        nom.to_string()
    } else {
        format!("{dossier}/{nom}")
    }
}

impl Arbre {
    /// Un dossier qui ne s'ouvre pas : disparu entre-temps, il n'y a rien à
    /// en dire ; illisible, le parcours n'a pas tout vu.
    fn manque(&mut self, e: &io::Error) {
        if e.kind() != ErrorKind::NotFound {
            self.tronque = true;
        }
    }
}

/// Un nom qu'un [`Chemin`](binome_core::fichiers::Chemin) sait écrire.
fn est_nom(nom: &str) -> bool {
    nom.trim() == nom && !nom.contains(|c: char| c == '\\' || c.is_control())
}

/// Les noms d'un dossier ouvert, triés ; ceux que Binome ne sait pas écrire
/// n'existent pas pour lui.
fn noms(ici: &OwnedFd) -> io::Result<Vec<String>> {
    let mut out: Vec<String> = rustix::fs::Dir::read_from(ici)?
        .filter_map(Result::ok)
        .filter_map(|e| {
            // Le dossier lui-même et celui qui le contient : jamais parcourus.
            if matches!(e.file_name().to_bytes(), b"." | b"..") {
                return None;
            }
            e.file_name().to_str().ok().map(String::from)
        })
        .filter(|n| est_nom(n))
        .collect();
    out.sort();
    Ok(out)
}

/// Ce qu'un parcours a trouvé.
#[derive(Debug, Default)]
pub(crate) struct Arbre {
    /// Les fichiers ordinaires, par chemin dans la racine.
    pub(crate) fichiers: BTreeMap<String, Fiche>,
    /// Les dossiers, celui du départ compris.
    pub(crate) dossiers: Vec<String>,
    /// Les liens, jamais suivis.
    pub(crate) liens: Vec<String>,
    /// Tout n'a pas été vu.
    pub(crate) tronque: bool,
}

/// Parcourt `depart` (vide : toute la racine).
pub(crate) fn parcourir(racine: &Path, depart: &str) -> io::Result<Arbre> {
    parcourir_au_plus(racine, depart, MAX_PARCOURS)
}

fn parcourir_au_plus(racine: &Path, depart: &str, max: usize) -> io::Result<Arbre> {
    let mut arbre = Arbre::default();
    let Some((ici, mut regles)) = entrer(racine, depart)? else {
        return Ok(arbre);
    };
    let mut reste = max;
    descendre(&ici, depart, &mut regles, &mut arbre, &mut reste);
    Ok(arbre)
}

/// Ouvre un dossier de la racine avec les règles de ses parents (pas les
/// siennes) ; `None` s'il est écarté.
fn entrer(racine: &Path, relatif: &str) -> io::Result<Option<(OwnedFd, Regles)>> {
    let mut regles = Regles::default();
    let mut ici = disque::ouvrir_dossier(racine, "", false)?;
    let mut chemin = String::new();
    for nom in relatif.split('/').filter(|n| !n.is_empty()) {
        regles.entrer(&ici, &chemin);
        chemin = joindre(&chemin, nom);
        if regles.ecarte(&chemin, true) {
            return Ok(None);
        }
        ici = ouvrir_sous(&ici, nom)?;
    }
    Ok(Some((ici, regles)))
}

fn descendre(
    ici: &OwnedFd,
    relatif: &str,
    regles: &mut Regles,
    arbre: &mut Arbre,
    reste: &mut usize,
) {
    // Un dossier que l'on ne peut pas lire est comme vide… sans l'être.
    let Ok(noms) = noms(ici) else {
        arbre.tronque = true;
        return;
    };
    arbre.dossiers.push(relatif.to_string());
    regles.entrer(ici, relatif);
    for nom in noms {
        if *reste == 0 {
            arbre.tronque = true;
            break;
        }
        *reste -= 1;
        let Ok(s) = rustix::fs::statat(ici, &nom, AtFlags::SYMLINK_NOFOLLOW) else {
            continue;
        };
        let chemin = joindre(relatif, &nom);
        let sorte = disque::sorte(&s);
        if regles.ecarte(&chemin, sorte == FileType::Directory) {
            continue;
        }
        match sorte {
            FileType::RegularFile => {
                arbre.fichiers.insert(chemin, disque::fiche(&s));
            }
            FileType::Directory if regles.pile.len() < MAX_PROFONDEUR => {
                match ouvrir_sous(ici, &nom) {
                    Ok(sous) => descendre(&sous, &chemin, regles, arbre, reste),
                    Err(e) => arbre.manque(&e),
                }
            }
            FileType::Directory => arbre.tronque = true,
            FileType::Symlink => arbre.liens.push(chemin),
            _ => {}
        }
    }
    regles.sortir();
}

/// Ces dossiers n'ont-ils rien d'autre que ce que le parcours a vu ?
pub(crate) fn tout_vu(racine: &Path, arbre: &Arbre) -> io::Result<bool> {
    if arbre.tronque {
        return Ok(false);
    }
    for dossier in &arbre.dossiers {
        let ici = disque::ouvrir_dossier(racine, dossier, false)?;
        for entree in rustix::fs::Dir::read_from(&ici)? {
            let entree = entree?;
            let vu = match entree.file_name().to_str() {
                Ok("." | "..") => true,
                Ok(nom) => {
                    let chemin = joindre(dossier, nom);
                    arbre.fichiers.contains_key(&chemin) || arbre.dossiers.contains(&chemin)
                }
                Err(_) => false,
            };
            if !vu {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Ce chemin est-il écarté (lui, ou un de ses dossiers) ?
pub(crate) fn ecarte(racine: &Path, relatif: &str, dossier: bool) -> bool {
    let (parent, _) = relatif.rsplit_once('/').unwrap_or(("", relatif));
    match entrer(racine, parent) {
        Ok(Some((ici, mut regles))) => {
            regles.entrer(&ici, parent);
            regles.ecarte(relatif, dossier)
        }
        Ok(None) => true,
        // Son dossier n'existe plus : les noms suffisent.
        Err(_) => relatif
            .split('/')
            .any(|n| FABRIQUES.contains(&n) || disque::est_en_cours(n)),
    }
}

/// De quoi est fait un fichier, pour l'interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Sorte {
    Texte,
    Image,
    Binaire,
    /// Trop gros pour s'ouvrir.
    Gros,
}

pub(crate) fn sorte(nom: &str, taille: u64, debut: &[u8]) -> Sorte {
    if est_image(nom) {
        Sorte::Image
    } else if taille > MAX_OUVERT {
        Sorte::Gros
    } else if est_texte(debut) {
        Sorte::Texte
    } else {
        Sorte::Binaire
    }
}

/// Une entrée d'un dossier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Entree {
    pub(crate) nom: String,
    pub(crate) chemin: String,
    pub(crate) dossier: bool,
    pub(crate) ecriture: bool,
    pub(crate) taille: u64,
    pub(crate) sorte: Option<Sorte>,
}

/// La liste d'un dossier : les dossiers d'abord, sans tenir compte de la
/// casse. `prefixe` se met devant chaque chemin. Le booléen : tronquée.
pub(crate) fn lister(
    racine: &Path,
    relatif: &str,
    prefixe: &str,
    ecriture: bool,
) -> io::Result<(Vec<Entree>, bool)> {
    let Some((ici, mut regles)) = entrer(racine, relatif)? else {
        return Ok((Vec::new(), false));
    };
    let noms = noms(&ici)?;
    regles.entrer(&ici, relatif);
    let mut out = Vec::new();
    for nom in noms {
        let chemin = joindre(relatif, &nom);
        let Ok(mut s) = rustix::fs::statat(&ici, &nom, AtFlags::SYMLINK_NOFOLLOW) else {
            continue;
        };
        let lien = disque::sorte(&s) == FileType::Symlink;
        if lien {
            let Some(vise) = vise_dedans(racine, &chemin) else {
                continue;
            };
            s = vise;
        }
        let dossier = disque::sorte(&s) == FileType::Directory;
        if !dossier && disque::sorte(&s) != FileType::RegularFile || regles.ecarte(&chemin, dossier)
        {
            continue;
        }
        let taille = if dossier { 0 } else { s.st_size as u64 };
        let sorte = (!dossier).then(|| {
            // Le début suffit ; d'un lien, rien ne se lit.
            let lu = disque::debut(&ici, &nom, DEBUT_TEXTE as u64);
            let debut = lu.ok().flatten().unwrap_or_default();
            sorte(&nom, taille, &debut)
        });
        out.push(Entree {
            chemin: format!("{prefixe}{chemin}"),
            nom,
            dossier,
            ecriture,
            taille,
            sorte,
        });
    }
    out.sort_by_cached_key(|e| (!e.dossier, e.nom.to_lowercase(), e.nom.clone()));
    let tronque = out.len() > MAX_ENTREES;
    out.truncate(MAX_ENTREES);
    Ok((out, tronque))
}

/// Ce que vise un lien, s'il reste dans la racine.
fn vise_dedans(racine: &Path, relatif: &str) -> Option<rustix::fs::Stat> {
    let reel = racine.join(relatif).canonicalize().ok()?;
    let reel = reel.strip_prefix(racine).ok()?.to_str()?;
    let (parent, nom) = reel.rsplit_once('/').unwrap_or(("", reel));
    let ici = disque::ouvrir_dossier(racine, parent, false).ok()?;
    let nom = if nom.is_empty() { "." } else { nom };
    rustix::fs::statat(&ici, nom, AtFlags::SYMLINK_NOFOLLOW).ok()
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    fn banc(fichiers: &[(&str, &str)]) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        for (chemin, texte) in fichiers {
            let p = d.path().join(chemin);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, texte).unwrap();
        }
        d
    }

    fn vus(d: &tempfile::TempDir, depart: &str) -> Vec<String> {
        let a = parcourir(d.path(), depart).unwrap();
        assert!(!a.tronque);
        a.fichiers.into_keys().collect()
    }

    #[test]
    fn ignored_and_built_files_are_not_seen() {
        let d = banc(&[
            (".gitignore", "*.log\n/prive/\n# commentaire\nsortie\n"),
            (".git/info/exclude", "a-moi.txt\n*.garde\n"),
            (".git/HEAD", "x"),
            (".binome/recettes.json", "{}"),
            ("a.rs", "abc"),
            ("a-moi.txt", ""),
            ("a.log", ""),
            ("prive/x", ""),
            ("node_modules/m/x.js", ""),
            ("src/target/x", ""),
            ("src/.gitignore", "!utile.log\ngen.*\n!z.garde\n"),
            ("src/utile.log", ""),
            ("src/z.garde", ""),
            ("src/gen.rs", ""),
            ("src/prive/y", ""),
            ("src/sortie/z", ""),
            ("gen.rs", ""),
            ("z/gen.rs", ""),
        ]);
        assert_eq!(
            vus(&d, ""),
            [
                ".binome/recettes.json",
                ".gitignore",
                "a.rs",
                "gen.rs",
                "src/.gitignore",
                "src/prive/y",
                "src/utile.log",
                "src/z.garde",
                "z/gen.rs",
            ]
        );
        // D'un sous-dossier, les règles du dessus comptent aussi.
        assert_eq!(
            vus(&d, "src"),
            [
                "src/.gitignore",
                "src/prive/y",
                "src/utile.log",
                "src/z.garde"
            ]
        );
        assert!(vus(&d, "prive").is_empty());
        let a = parcourir(d.path(), "").unwrap();
        assert_eq!(a.dossiers, ["", ".binome", "src", "src/prive", "z"]);
        assert_eq!(a.fichiers["a.rs"].taille, 3);
        assert!(a.fichiers["a.rs"].date > 0);
        // Fichier par fichier, la même réponse.
        for (chemin, dossier, attendu) in [
            ("a.rs", false, false),
            ("a.log", false, true),
            ("src/utile.log", false, false),
            ("src/gen.rs", false, true),
            ("prive/x", false, true),
            ("prive", true, true),
            ("prive", false, false),
            ("disparu/node_modules/x", false, true),
            ("disparu/x", false, false),
            ("disparu/.binome-en-cours-1", false, true),
            (".binome-en-cours-1", false, true),
        ] {
            assert_eq!(ecarte(d.path(), chemin, dossier), attendu, "{chemin}");
        }
    }

    #[test]
    fn a_walk_stays_inside_and_ends() {
        let dehors = banc(&[("secret", "secret")]);
        let d = banc(&[("a/b/c", ""), ("d", "")]);
        symlink(dehors.path(), d.path().join("a/trou")).unwrap();
        symlink(dehors.path().join("secret"), d.path().join("lien")).unwrap();
        symlink("..", d.path().join("a/boucle")).unwrap();
        assert_eq!(vus(&d, ""), ["a/b/c", "d"]);
        let a = parcourir(d.path(), "").unwrap();
        assert_eq!(a.liens, ["a/boucle", "a/trou", "lien"]);
        assert!(parcourir(d.path(), "a/trou").is_err());
        assert!(parcourir(d.path(), "absent").is_err());
        let compte = |max: usize| {
            let a = parcourir_au_plus(d.path(), "", max).unwrap();
            (a.fichiers.len(), a.tronque)
        };
        // a, a/b, a/b/c, a/boucle, a/trou, d, lien.
        assert_eq!(compte(7), (2, false));
        assert_eq!(compte(6), (2, true));
        assert_eq!(compte(3), (1, true));
        // Une règle posée par un lien vers dehors ne se lit pas.
        std::fs::write(dehors.path().join("regles"), "d\n").unwrap();
        symlink(dehors.path().join("regles"), d.path().join(".gitignore")).unwrap();
        assert!(vus(&d, "").contains(&"d".to_string()));
    }

    #[test]
    fn a_long_gitignore_is_read_to_its_end() {
        let regles = format!("{}\nx\n", "#".repeat(5000));
        let d = banc(&[(".gitignore", &regles), ("x", ""), ("y", "")]);
        assert_eq!(vus(&d, ""), [".gitignore", "y"]);
    }

    #[test]
    fn a_vanished_folder_is_nothing_an_unreadable_one_is_said() {
        let mut a = Arbre::default();
        a.manque(&ErrorKind::NotFound.into());
        assert!(!a.tronque);
        a.manque(&ErrorKind::PermissionDenied.into());
        assert!(a.tronque);
        a.manque(&ErrorKind::NotFound.into());
        assert!(a.tronque);
    }

    #[test]
    fn too_deep_is_said() {
        let d = tempfile::tempdir().unwrap();
        let fond = |n: usize| vec!["d"; n].join("/");
        disque::ecrire(d.path(), &format!("{}/f", fond(63)), b"").unwrap();
        let a = parcourir(d.path(), "").unwrap();
        assert_eq!((a.fichiers.len(), a.tronque), (1, false));
        disque::ecrire(d.path(), &format!("{}/f", fond(64)), b"").unwrap();
        let a = parcourir(d.path(), "").unwrap();
        assert_eq!((a.fichiers.len(), a.tronque), (1, true));
    }

    #[test]
    fn a_folder_lists_folders_first_and_says_what_each_file_is() {
        let dehors = banc(&[("secret", "s")]);
        let d = banc(&[
            (".gitignore", "cache\n"),
            ("s/zeta/x", ""),
            ("s/Alpha/x", ""),
            ("s/cache/x", ""),
            ("s/b.rs", "fn"),
            ("s/A.md", "é"),
            ("s/img.PNG", "\0"),
            ("s/bin", "a\0b"),
            ("s/vide", ""),
        ]);
        let gros = std::fs::File::create(d.path().join("s/gros")).unwrap();
        gros.set_len(MAX_OUVERT + 1).unwrap();
        let limite = std::fs::File::create(d.path().join("s/limite")).unwrap();
        limite.set_len(MAX_OUVERT).unwrap();
        symlink("b.rs", d.path().join("s/lien")).unwrap();
        symlink("zeta", d.path().join("s/vers")).unwrap();
        symlink(dehors.path(), d.path().join("s/trou")).unwrap();
        let (liste, tronque) = lister(d.path(), "s", "/dossiers/D/", true).unwrap();
        assert!(!tronque);
        let vus: Vec<_> = liste
            .iter()
            .map(|e| (e.nom.as_str(), e.taille, e.sorte))
            .collect();
        assert_eq!(
            vus,
            [
                ("Alpha", 0, None),
                ("vers", 0, None),
                ("zeta", 0, None),
                ("A.md", 2, Some(Sorte::Texte)),
                ("b.rs", 2, Some(Sorte::Texte)),
                ("bin", 3, Some(Sorte::Binaire)),
                ("gros", MAX_OUVERT + 1, Some(Sorte::Gros)),
                ("img.PNG", 1, Some(Sorte::Image)),
                ("lien", 2, Some(Sorte::Texte)),
                ("limite", MAX_OUVERT, Some(Sorte::Binaire)),
                ("vide", 0, Some(Sorte::Texte)),
            ]
        );
        assert_eq!(
            serde_json::to_value(&liste[4]).unwrap(),
            serde_json::json!({ "nom": "b.rs", "chemin": "/dossiers/D/s/b.rs", "dossier": false, "ecriture": true, "taille": 2, "sorte": "texte" })
        );
        assert!(liste[0].dossier);
        assert!(lister(d.path(), "s/cache", "", true).unwrap().0.is_empty());
        assert!(lister(d.path(), "s/trou", "", true).is_err());
        assert!(lister(d.path(), "absent", "", true).is_err());
    }

    #[test]
    fn a_name_that_cannot_be_written_is_not_seen() {
        let d = banc(&[
            ("a\\b", ""),
            (" c", ""),
            ("d ", ""),
            ("e\nf", ""),
            ("g h", ""),
        ]);
        assert_eq!(vus(&d, ""), ["g h"]);
    }

    #[test]
    fn a_huge_folder_is_cut() {
        let d = tempfile::tempdir().unwrap();
        for i in 0..MAX_ENTREES {
            std::fs::write(d.path().join(format!("{i:05}")), "").unwrap();
        }
        assert!(!lister(d.path(), "", "", true).unwrap().1);
        std::fs::write(d.path().join("z"), "").unwrap();
        let (liste, tronque) = lister(d.path(), "", "", true).unwrap();
        assert_eq!((liste.len(), tronque), (MAX_ENTREES, true));
        assert_eq!(liste[0].nom, "00000");
    }
}
