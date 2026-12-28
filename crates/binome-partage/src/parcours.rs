//! Ce qu'un dossier a à partager : ni ce que `.gitignore` écarte, ni ce qui se
//! fabrique, ni ce qui a l'air d'un secret. Aucun lien n'est suivi.

use std::io;
use std::os::fd::OwnedFd;
use std::path::Path;

use ignore::Match;
use ignore::gitignore::{Gitignore, GitignoreBuilder};

use crate::disque::{self, EN_COURS, Trouve};
use crate::{Ecart, Echec, Motif};

/// Ce qui se fabrique, même sans `.gitignore` (la même liste que la carte
/// Code).
const FABRIQUES: [&str; 10] = [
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
/// Au plus autant d'entrées : au-delà, le partage est refusé.
const MAX_ENTREES: usize = 200_000;
const MAX_PROFONDEUR: usize = 64;
/// Un `.gitignore` plus gros n'en est pas un.
const MAX_REGLES: u64 = 262_144;

/// Un nom de fichier qui sert d'habitude à garder un secret (la même liste
/// que l'export d'un projet).
fn a_l_air_secret(nom: &str) -> bool {
    let n = nom.to_lowercase();
    let modele = [".example", ".exemple", ".sample", ".template"]
        .iter()
        .any(|f| n.ends_with(f));
    let env = (n == ".env" || n.starts_with(".env.")) && !modele;
    let exact = [
        ".netrc",
        ".npmrc",
        ".pypirc",
        ".git-credentials",
        ".ssh",
        ".aws",
        ".gnupg",
        ".docker",
        "credentials.json",
        "service-account.json",
        "secrets.json",
        "secrets.yml",
        "secrets.yaml",
        "secrets.toml",
    ];
    let debuts = ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"];
    let fins = [
        ".pem",
        ".key",
        ".p12",
        ".pfx",
        ".jks",
        ".keystore",
        ".kdbx",
        ".ppk",
        ".asc",
    ];
    env || exact.contains(&n.as_str())
        || debuts.iter().any(|d| n.starts_with(d))
        || fins.iter().any(|f| n.ends_with(f))
}

/// Un nom que Binome sait écrire partout.
fn est_nom(nom: &str) -> bool {
    !nom.is_empty()
        && nom != "."
        && nom != ".."
        && nom.trim() == nom
        && !nom.contains(|c: char| c == '\\' || c == '/' || c.is_control())
}

fn est_git(nom: &str) -> bool {
    nom.eq_ignore_ascii_case(".git")
}

/// Un chemin peut-il entrer dans un dossier ? Il vient parfois d'une autre
/// machine : rien n'est supposé juste.
pub(crate) fn chemin_sur(chemin: &str) -> bool {
    chemin.split('/').count() <= MAX_PROFONDEUR
        && chemin.split('/').all(|n| est_nom(n) && !est_git(n))
}

/// Un lien reste-t-il dans le dossier ? Les `..` ne sont permis qu'en tête :
/// après un nom, ce nom pourrait être un lien, et `..` mènerait ailleurs.
pub(crate) fn lien_sur(chemin: &str, cible: &[u8]) -> bool {
    let Ok(cible) = std::str::from_utf8(cible) else {
        return false;
    };
    let mut remonte = 0;
    let mut descendu = false;
    for nom in cible.split('/') {
        match nom {
            "." => {}
            ".." if !descendu => remonte += 1,
            n if est_nom(n) && !est_git(n) => descendu = true,
            _ => return false,
        }
    }
    descendu && remonte <= chemin.matches('/').count()
}

/// Les règles `.gitignore`, du dossier le plus haut au plus profond.
#[derive(Default)]
struct Regles(Vec<Gitignore>);

impl Regles {
    /// Ajoute les règles du dossier `ici`.
    fn entrer(&mut self, ici: &OwnedFd, relatif: &str) {
        let mut b = GitignoreBuilder::new(Path::new("/").join(relatif));
        let mut ajouter = |dossier: &OwnedFd, nom: &str| {
            let Ok(Trouve::Fichier(f, _)) = disque::trouver(dossier, nom) else {
                return;
            };
            let lu = disque::lire(f, MAX_REGLES).ok().flatten();
            for ligne in String::from_utf8_lossy(&lu.unwrap_or_default()).lines() {
                // Une règle illisible est laissée de côté.
                let _ = b.add_line(None, ligne);
            }
        };
        if relatif.is_empty() {
            // Les exclusions propres à cette copie du dépôt, moins fortes.
            let info = disque::sous(ici, ".git").and_then(|g| disque::sous(&g, "info"));
            if let Ok(info) = info {
                ajouter(&info, "exclude");
            }
        }
        ajouter(ici, ".gitignore");
        self.0
            .push(b.build().unwrap_or_else(|_| Gitignore::empty()));
    }

    fn ecarte(&self, relatif: &str, dossier: bool) -> bool {
        let chemin = Path::new("/").join(relatif);
        for regles in self.0.iter().rev() {
            match regles.matched(&chemin, dossier) {
                Match::None => {}
                Match::Ignore(_) => return true,
                Match::Whitelist(_) => return false,
            }
        }
        false
    }
}

/// Reçoit un fichier ou un lien ; rend le motif s'il ne part pas.
type Voir<'a> = dyn FnMut(&str, Trouve) -> Result<Option<Motif>, Echec> + 'a;

/// Parcourt un dossier et passe à `voir` chaque fichier et chaque lien. Ce qui ne part pas est rendu : un
/// dossier écarté compte pour un.
pub(crate) fn parcourir(dossier: &Path, voir: &mut Voir) -> Result<Vec<Ecart>, Echec> {
    let ici = disque::racine(dossier)?;
    let mut p = Parcours {
        voir,
        regles: Regles::default(),
        ecarts: Vec::new(),
        reste: MAX_ENTREES,
    };
    p.descendre(&ici, "")?;
    Ok(p.ecarts)
}

/// Ce qui ne s'ouvre pas : illisible, ou effacé ou remplacé pendant le
/// parcours.
fn manque(e: io::Error) -> Result<Option<Motif>, Echec> {
    match e.kind() {
        io::ErrorKind::PermissionDenied => Ok(Some(Motif::Illisible)),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => Ok(None),
        _ => Err(e.into()),
    }
}

struct Parcours<'a, 'b> {
    voir: &'a mut Voir<'b>,
    regles: Regles,
    ecarts: Vec<Ecart>,
    reste: usize,
}

impl Parcours<'_, '_> {
    fn descendre(&mut self, ici: &OwnedFd, relatif: &str) -> Result<(), Echec> {
        self.regles.entrer(ici, relatif);
        for nom in disque::noms(ici)? {
            self.reste = self.reste.checked_sub(1).ok_or(Echec::TropDeFichiers)?;
            let (nom, lisible) = match nom {
                Ok(n) => (n, true),
                Err(n) => (n, false),
            };
            // Le dépôt de l'utilisateur, et ce que Binome est en train
            // d'écrire : rien à en dire.
            if est_git(&nom) || nom.starts_with(EN_COURS) {
                continue;
            }
            let chemin = if relatif.is_empty() {
                nom.clone()
            } else {
                format!("{relatif}/{nom}")
            };
            let motif = if lisible && est_nom(&nom) {
                self.entree(ici, &nom, &chemin)?
            } else {
                Some(Motif::Nom)
            };
            self.ecarts
                .extend(motif.map(|motif| Ecart { chemin, motif }));
        }
        self.regles.0.pop();
        Ok(())
    }

    fn entree(&mut self, ici: &OwnedFd, nom: &str, chemin: &str) -> Result<Option<Motif>, Echec> {
        let trouve = match disque::trouver(ici, nom) {
            Ok(Trouve::Rien) => return Ok(None),
            Ok(t) => t,
            Err(e) => return manque(e),
        };
        if a_l_air_secret(nom) {
            return Ok(Some(Motif::Secret));
        }
        let est_dossier = matches!(trouve, Trouve::Dossier);
        if FABRIQUES.contains(&nom) || self.regles.ecarte(chemin, est_dossier) {
            return Ok(Some(Motif::Ignore));
        }
        match trouve {
            Trouve::Dossier if self.regles.0.len() >= MAX_PROFONDEUR => Err(Echec::TropDeFichiers),
            Trouve::Dossier => match disque::sous(ici, nom) {
                Ok(sous) => self.descendre(&sous, chemin).map(|()| None),
                Err(e) => manque(e),
            },
            Trouve::Autre => Ok(Some(Motif::Special)),
            fichier => (self.voir)(chemin, fichier),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_that_could_leave_the_folder_is_refused() {
        for (chemin, cible) in [
            ("l", "a"),
            ("l", "./a/b"),
            ("d/l", "../a"),
            ("d/e/l", "../../a/b"),
            ("d/l", "a/./b"),
        ] {
            assert!(lien_sur(chemin, cible.as_bytes()), "{chemin} -> {cible}");
        }
        for (chemin, cible) in [
            ("l", "/etc/passwd"),
            ("l", "../a"),
            ("d/l", "../../a"),
            ("d/l", "a/../b"),
            ("d/l", ".."),
            ("l", "."),
            ("l", ""),
            ("l", "a//b"),
            ("l", ".git/config"),
            ("l", "a\nb"),
        ] {
            assert!(!lien_sur(chemin, cible.as_bytes()), "{chemin} -> {cible}");
        }
        assert!(!lien_sur("l", b"\xff"));
    }

    #[test]
    fn a_path_from_elsewhere_stays_inside_and_out_of_git() {
        for bon in ["a", "a/b.txt", "a b/é", ".gitignore", ".github/x"] {
            assert!(chemin_sur(bon), "{bon}");
        }
        for mauvais in [
            "",
            "/a",
            "a/",
            "a//b",
            "..",
            "a/../b",
            "./a",
            ".git/config",
            "a/.GIT/hooks",
            "a\\b",
            "a\nb",
            " a",
        ] {
            assert!(!chemin_sur(mauvais), "{mauvais:?}");
        }
        assert!(chemin_sur(&["a"; MAX_PROFONDEUR].join("/")));
        assert!(!chemin_sur(&["a"; MAX_PROFONDEUR + 1].join("/")));
    }

    #[test]
    fn what_vanishes_is_no_error_but_a_broken_disk_is() {
        let dit = |k: io::ErrorKind| manque(k.into());
        let motif = dit(io::ErrorKind::PermissionDenied).unwrap();
        assert_eq!(motif, Some(Motif::Illisible));
        for k in [io::ErrorKind::NotFound, io::ErrorKind::NotADirectory] {
            assert_eq!(dit(k).unwrap(), None);
        }
        assert!(dit(io::ErrorKind::Other).is_err());
    }

    #[test]
    fn a_name_that_usually_keeps_a_secret_is_known() {
        for n in [
            ".env",
            ".ENV.local",
            ".npmrc",
            "id_rsa",
            "id_ed25519.pub",
            "x.pem",
            ".ssh",
        ] {
            assert!(a_l_air_secret(n), "{n}");
        }
        for n in [".env.example", ".environment", "env", "cle.txt", "grid_rsa"] {
            assert!(!a_l_air_secret(n), "{n}");
        }
    }
}
