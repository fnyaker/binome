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
    let mut dirs: Vec<PathBuf> = env::var_os("PATH")
        .map(|p| env::split_paths(&p).collect())
        .unwrap_or_default();
    if let Some(home) = dirs::home_dir() {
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

/// Lance un processus. Réessaie brièvement sur « Text file busy » (ETXTBSY),
/// qui survient quand un exécutable vient d'être écrit (mise à jour d'un
/// agent en cours, ou tests).
pub async fn spawn(cmd: &mut Command) -> std::io::Result<tokio::process::Child> {
    const ETXTBSY: i32 = 26;
    let mut tries = 0;
    loop {
        match cmd.spawn() {
            Err(e) if e.raw_os_error() == Some(ETXTBSY) && cfg!(unix) && tries < 10 => {
                tries += 1;
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            other => return other,
        }
    }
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
}
