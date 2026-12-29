//! Lancer Git sur le dépôt de Binome, et lui seul : ni configuration de
//! l'utilisateur, ni crochet, ni réseau. Git ne voit jamais le dossier d'un
//! fil ; Binome lui donne les contenus.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

use binome_langue::tr;

use crate::Echec;

/// Le chemin du dépôt.
#[derive(Debug, Clone)]
pub(crate) struct Git(pub(crate) PathBuf);

/// Ce qu'une commande a rendu.
pub(crate) struct Sortie {
    /// `None` : arrêtée par un signal.
    pub(crate) code: Option<i32>,
    pub(crate) sortie: Vec<u8>,
    erreur: String,
}

impl Git {
    pub(crate) fn commande(&self, args: &[&str]) -> Command {
        let mut c = Command::new("git");
        c.env_clear();
        for nom in ["PATH", "TMPDIR"] {
            if let Some(v) = std::env::var_os(nom) {
                c.env(nom, v);
            }
        }
        c.envs([
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_TERMINAL_PROMPT", "0"),
            ("GIT_NO_REPLACE_OBJECTS", "1"),
            ("GIT_AUTHOR_NAME", "Binome"),
            ("GIT_AUTHOR_EMAIL", "binome@localhost"),
            ("GIT_COMMITTER_NAME", "Binome"),
            ("GIT_COMMITTER_EMAIL", "binome@localhost"),
            ("LC_ALL", "C"),
        ]);
        for reglage in [
            "core.hooksPath=/dev/null",
            "gc.auto=0",
            "maintenance.auto=false",
            // Un dossier renommé d'un côté ne déplace pas les fichiers neufs
            // de l'autre.
            "merge.directoryRenames=false",
        ] {
            c.args(["-c", reglage]);
        }
        c.arg("--git-dir").arg(&self.0).args(args);
        c
    }

    /// Lance une commande et rend son code : un échec n'est pas une erreur.
    pub(crate) fn essayer(&self, args: &[&str], entree: &[u8]) -> Result<Sortie, Echec> {
        let mut enfant = lancer(self.commande(args))?;
        let mut stdin = enfant.stdin.take().expect("un tube");
        let sortie = std::thread::scope(|s| {
            s.spawn(move || {
                // Une commande qui finit sans tout lire n'est pas une erreur.
                let _ = stdin.write_all(entree);
            });
            enfant.wait_with_output()
        })?;
        Ok(Sortie {
            code: sortie.status.code(),
            sortie: sortie.stdout,
            erreur: String::from_utf8_lossy(&sortie.stderr).trim().to_string(),
        })
    }

    /// Lance une commande qui doit réussir.
    pub(crate) fn faire(&self, args: &[&str], entree: &[u8]) -> Result<Vec<u8>, Echec> {
        let s = self.essayer(args, entree)?;
        if s.code == Some(0) {
            Ok(s.sortie)
        } else {
            Err(s.echec())
        }
    }

    /// Pareil, pour une réponse d'une ligne.
    pub(crate) fn ligne(&self, args: &[&str]) -> Result<String, Echec> {
        let s = self.faire(args, b"")?;
        Ok(String::from_utf8_lossy(&s).trim().to_string())
    }

    /// Lit des contenus à la suite et les passe à `voir`, dans l'ordre.
    pub(crate) fn contenus(
        &self,
        ids: &[&str],
        mut voir: impl FnMut(usize, Vec<u8>) -> Result<(), Echec>,
    ) -> Result<(), Echec> {
        if ids.is_empty() {
            return Ok(());
        }
        let mut enfant = lancer(self.commande(&["cat-file", "--batch"]))?;
        let mut stdin = enfant.stdin.take().expect("un tube");
        let mut stdout = BufReader::new(enfant.stdout.take().expect("un tube"));
        let demandes = ids.join("\n") + "\n";
        let fait = std::thread::scope(|s| {
            s.spawn(move || {
                let _ = stdin.write_all(demandes.as_bytes());
            });
            // Les tubes se ferment ici même après une erreur : l'écriture
            // s'arrête aussi.
            let mut lire = move || {
                for (i, id) in ids.iter().enumerate() {
                    voir(i, contenu(&mut stdout, id)?)?;
                }
                Ok(())
            };
            let fait = lire();
            drop(lire);
            fait
        });
        let _ = enfant.kill();
        let _ = enfant.wait();
        fait
    }
}

/// Une réponse de `cat-file --batch` : `<id> <sorte> <taille>`, puis le
/// contenu et une fin de ligne.
fn contenu(flux: &mut impl BufRead, id: &str) -> Result<Vec<u8>, Echec> {
    let mut tete = String::new();
    flux.read_line(&mut tete)?;
    let taille = tete
        .strip_prefix(id)
        .and_then(|r| r.trim_end().strip_prefix(" blob "))
        .and_then(|n| n.parse::<u64>().ok())
        .ok_or_else(|| Echec::Git(tr!("contenu absent : {}", tete.trim())))?;
    let mut octets = Vec::new();
    flux.take(taille).read_to_end(&mut octets)?;
    // La fin de ligne manque aussi quand le contenu est coupé.
    flux.read_exact(&mut [0])?;
    Ok(octets)
}

impl Sortie {
    pub(crate) fn echec(self) -> Echec {
        Echec::Git(self.erreur)
    }
}

pub(crate) fn lancer(mut c: Command) -> Result<Child, Echec> {
    c.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    c.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            Echec::GitAbsent
        } else {
            e.into()
        }
    })
}

/// Un `git fast-import` ouvert : des contenus, puis un commit.
pub(crate) struct Import {
    enfant: Child,
    stdin: Option<ChildStdin>,
}

impl Import {
    pub(crate) fn ouvrir(git: &Git) -> Result<Self, Echec> {
        let mut enfant = lancer(git.commande(&[
            "fast-import",
            "--quiet",
            // Coupé en route, rien n'est retenu.
            "--done",
            "--force",
            "--date-format=now",
        ]))?;
        let stdin = enfant.stdin.take();
        Ok(Self { enfant, stdin })
    }

    pub(crate) fn donner(&mut self, tete: &str, octets: &[u8]) -> Result<(), Echec> {
        let taille = octets.len();
        self.ecrire(format!("{tete}data {taille}\n").as_bytes())?;
        self.ecrire(octets)?;
        self.ecrire(b"\n")
    }

    pub(crate) fn ecrire(&mut self, octets: &[u8]) -> Result<(), Echec> {
        let stdin = self.stdin.as_mut().expect("ouvert jusqu'à la fin");
        // Git s'est arrêté : ce qu'il en dit explique mieux.
        stdin.write_all(octets).map_err(|_| self.echec())
    }

    pub(crate) fn finir(mut self) -> Result<(), Echec> {
        self.ecrire(b"done\n")?;
        self.stdin = None;
        if self.enfant.wait()?.success() {
            return Ok(());
        }
        Err(self.echec())
    }

    fn echec(&mut self) -> Echec {
        let mut dit = String::new();
        if let Some(mut s) = self.enfant.stderr.take() {
            let _ = s.read_to_string(&mut dit);
        }
        Echec::Git(dit.trim().to_string())
    }
}

impl Drop for Import {
    /// Rien ne reste d'un import abandonné. Sans cela, seul un processus fini
    /// traînerait jusqu'à la fin de Binome : aucun test ne le voit.
    #[mutants::skip]
    fn drop(&mut self) {
        let _ = self.enfant.kill();
        let _ = self.enfant.wait();
    }
}

/// Crée le dépôt s'il n'existe pas.
pub(crate) fn preparer(chemin: &Path) -> Result<Git, Echec> {
    let git = Git(chemin.to_path_buf());
    if !chemin.join("HEAD").is_file() {
        std::fs::create_dir_all(chemin)?;
        git.faire(
            &[
                "init",
                "--quiet",
                "--bare",
                "--template=",
                "--object-format=sha256",
                "--initial-branch=commun",
            ],
            b"",
        )?;
    }
    Ok(git)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_git_is_told_apart() {
        let sans = lancer(Command::new("un-git-qui-n-existe-pas"));
        assert!(matches!(sans, Err(Echec::GitAbsent)));
        let interdit = lancer(Command::new("/"));
        assert!(matches!(interdit, Err(Echec::Disque(_))));
    }

    #[test]
    fn a_content_is_read_whole_or_refused() {
        let lire = |texte: &str| contenu(&mut texte.as_bytes(), "ab");
        assert_eq!(lire("ab blob 3\nx\ny\n").unwrap(), b"x\ny");
        for mauvais in [
            "ab missing\n",
            "cd blob 1\nx\n",
            "ab tree 1\nx\n",
            "ab blob 3\nxyz",
            "ab blob 3\nx",
            "",
        ] {
            assert!(lire(mauvais).is_err(), "{mauvais:?}");
        }
    }
}
