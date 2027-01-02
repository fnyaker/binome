//! Recherche des commandes installées.
//!
//! Un moteur lancé depuis un menu graphique hérite souvent d'un `PATH`
//! réduit : on ajoute donc les dossiers où les installeurs d'agents
//! déposent habituellement leurs binaires.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::process::Command;

/// Dossiers où chercher les commandes : `PATH` puis les emplacements usuels.
pub fn search_dirs() -> Vec<PathBuf> {
    search_dirs_in(env::var_os("PATH"), dirs::home_dir())
}

/// Comme [`search_dirs`], pour un `PATH` et un dossier personnel donnés.
pub fn search_dirs_in(path: Option<OsString>, home: Option<PathBuf>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = path
        .map(|p| env::split_paths(&p).collect())
        .unwrap_or_default();
    if let Some(home) = home {
        for rel in [
            ".local/bin",
            ".npm-global/bin",
            ".bun/bin",
            ".cargo/bin",
            ".opencode/bin",
            ".claude/local",
            ".volta/bin",
            "bin",
        ] {
            dirs.push(home.join(rel));
        }
    }
    for abs in ["/usr/local/bin", "/opt/homebrew/bin", "/usr/bin"] {
        dirs.push(PathBuf::from(abs));
    }
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|d| seen.insert(d.clone()));
    dirs
}

/// Chemin complet de `name` dans `dirs`, s'il existe et est exécutable.
pub fn find_command(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let candidates: Vec<OsString> = if cfg!(windows) {
        let exts = env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT".into());
        exts.split(';')
            .map(|e| OsString::from(format!("{name}{}", e.to_ascii_lowercase())))
            .collect()
    } else {
        vec![OsString::from(name)]
    };
    dirs.iter()
        .flat_map(|d| candidates.iter().map(move |c| d.join(c)))
        .find(|p| is_executable(p))
}

#[cfg(unix)]
fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata()
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
#[mutants::skip] // jamais compilé sous Linux, où tournent les tests par mutation
fn is_executable(p: &Path) -> bool {
    p.is_file()
}

/// Première ligne de `<commande> --version`, en au plus 5 secondes.
pub async fn version_of(path: &Path) -> Option<String> {
    let mut cmd = Command::new(path);
    cmd.arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let child = spawn(&mut cmd).await.ok()?;
    let out = tokio::time::timeout(Duration::from_secs(5), child.wait_with_output())
        .await
        .ok()?
        .ok()?;
    let text = String::from_utf8_lossy(if out.stdout.is_empty() {
        &out.stderr
    } else {
        &out.stdout
    });
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.chars().take(80).collect())
}

/// Lance un processus. Réessaie, deux secondes au plus, sur « Text file busy » (ETXTBSY),
/// qui survient quand un exécutable vient d'être écrit (mise à jour d'un
/// agent en cours, ou tests).
pub async fn spawn(cmd: &mut Command) -> std::io::Result<tokio::process::Child> {
    for _ in 0..100 {
        match cmd.spawn() {
            Err(e) if is_busy(&e) => tokio::time::sleep(Duration::from_millis(20)).await,
            other => return other,
        }
    }
    cmd.spawn()
}

/// « Text file busy » : l'exécutable est encore ouvert en écriture.
pub(crate) fn is_busy(e: &std::io::Error) -> bool {
    const ETXTBSY: i32 = 26;
    e.raw_os_error() == Some(ETXTBSY)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn finds_only_executables() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("opencode");
        std::fs::write(&exe, "#!/bin/sh\necho 1.2.3\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(dir.path().join("qwen"), "pas exécutable").unwrap();

        let dirs = vec![dir.path().to_path_buf()];
        assert_eq!(find_command("opencode", &dirs), Some(exe));
        assert_eq!(find_command("qwen", &dirs), None);
        assert_eq!(find_command("codex", &dirs), None);
    }

    #[tokio::test]
    async fn reads_version_line() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("fake");
        std::fs::write(&exe, "#!/bin/sh\necho\necho 'fake 1.2.3'\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(version_of(&exe).await.as_deref(), Some("fake 1.2.3"));
    }

    #[test]
    fn search_dirs_put_path_first_then_usual_places_without_duplicates() {
        let path = env::join_paths(["/opt/a", "/opt/b", "/opt/a"]).unwrap();
        let dirs = search_dirs_in(Some(path), Some(PathBuf::from("/home/m")));
        assert_eq!(
            dirs[..2],
            [PathBuf::from("/opt/a"), PathBuf::from("/opt/b")]
        );
        assert_eq!(dirs[2], PathBuf::from("/home/m/.local/bin"));
        assert!(dirs.contains(&PathBuf::from("/home/m/.opencode/bin")));
        assert!(dirs.contains(&PathBuf::from("/usr/local/bin")));
        assert_eq!(dirs.iter().filter(|d| d.ends_with("a")).count(), 1);

        let bare = search_dirs_in(None, None);
        assert_eq!(bare.first(), Some(&PathBuf::from("/usr/local/bin")));
        assert!(search_dirs().contains(&PathBuf::from("/usr/bin")));
    }

    #[test]
    fn only_busy_executables_are_retried() {
        assert!(is_busy(&std::io::Error::from_raw_os_error(26)));
        assert!(!is_busy(&std::io::Error::from_raw_os_error(2)));
    }

    #[tokio::test]
    async fn busy_executable_is_retried_until_released() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("en-cours");
        let mut f = std::fs::File::create(&exe).unwrap();
        f.write_all(b"#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Le fichier reste ouvert en écriture 60 ms : le lancer échoue d'abord en ETXTBSY.
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            drop(f);
        });
        let mut child = spawn(&mut Command::new(&exe)).await.unwrap();
        assert!(child.wait().await.unwrap().success());
        release.join().unwrap();
    }

    #[tokio::test]
    async fn missing_program_fails_without_retrying() {
        let start = std::time::Instant::now();
        let mut cmd = Command::new("/chemin/absent/agent");
        assert!(spawn(&mut cmd).await.is_err());
        // Dix nouvelles tentatives prendraient au moins 200 ms.
        assert!(start.elapsed() < Duration::from_millis(150));
    }
}
