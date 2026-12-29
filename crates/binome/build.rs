// Garde dans le programme l'état du dépôt dont il vient, pour dire s'il existe
// plus récent (docs/entretien.md § 2). Hors d'un dépôt : ce que disent
// BINOME_COMMIT et BINOME_COMMIT_DATE (conteneurs/serveur/Containerfile), ou vide.
use std::process::Command;

fn git(args: &[&str]) -> String {
    let sortie = Command::new("git").args(args).output();
    let texte = sortie.ok().filter(|s| s.status.success());
    texte
        .map(|s| String::from_utf8_lossy(&s.stdout).trim().to_string())
        .unwrap_or_default()
}

fn dire(nom: &str, args: &[&str]) {
    println!("cargo:rerun-if-env-changed={nom}");
    let donne = std::env::var(nom).ok().filter(|v| !v.is_empty());
    println!(
        "cargo:rustc-env={nom}={}",
        donne.unwrap_or_else(|| git(args))
    );
}

fn main() {
    dire("BINOME_COMMIT", &["rev-parse", "HEAD"]);
    dire("BINOME_COMMIT_DATE", &["log", "-1", "--format=%cI"]);
    println!("cargo:rerun-if-changed=build.rs");
    // Il change à chaque commit, à chaque `git pull` et à chaque branche.
    let journal = git(&["rev-parse", "--git-path", "logs/HEAD"]);
    if std::path::Path::new(&journal).exists() {
        println!("cargo:rerun-if-changed={journal}");
    }
}
