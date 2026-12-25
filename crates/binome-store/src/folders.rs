//! Dossiers supplémentaires partagés avec les agents, et dossier de travail
//! d'un projet : modèle, validation des noms et des chemins, dossiers vus par
//! un agent. Voir `docs/dossiers.md`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Longueur maximale du nom d'un dossier.
pub const FOLDER_NAME_LIMIT: usize = 64;

/// Où les dossiers supplémentaires sont montés dans le conteneur.
pub const MOUNT_ROOT: &str = "/dossiers";

/// Un dossier du PC partagé avec les agents.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub struct ExtraFolder {
    /// Chemin absolu sur le PC, normalisé à l'enregistrement.
    pub path: String,
    /// Nom court et unique : le dossier est monté sur `/dossiers/<nom>`.
    pub name: String,
    /// Lecture et écriture ; sinon (défaut), lecture seule.
    #[serde(default)]
    pub write: bool,
}

/// Ce qui ne se partage pas : le dossier personnel (en entier, et ses
/// secrets) et le dossier des projets Binome.
#[derive(Debug, Clone, Copy)]
pub struct Forbidden<'a> {
    /// Le dossier personnel, s'il est connu.
    pub home: Option<&'a Path>,
    /// La racine des projets Binome.
    pub projects: &'a Path,
    /// Le dossier des sauvegardes : un agent ne doit pas pouvoir les effacer.
    pub backups: &'a Path,
}

/// Les dossiers du dossier personnel qui gardent des secrets.
const SECRETS: [&str; 2] = [".ssh", ".gnupg"];

/// Le point de montage d'un dossier : `/dossiers/<nom>`.
pub fn mount_point(name: &str) -> String {
    format!("{MOUNT_ROOT}/{name}")
}

/// Vérifie un nom de dossier : non vide, au plus 64 caractères, sans point au
/// début (donc ni `.` ni `..`), sans `/`, `\`, `:`, `,` ni caractère de
/// contrôle. Il sert de nom de dossier dans le conteneur et dans `-v`.
pub fn validate_name(name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("un dossier doit avoir un nom".into());
    }
    if name.chars().count() > FOLDER_NAME_LIMIT {
        return Err(format!(
            "le nom de dossier « {name} » dépasse {FOLDER_NAME_LIMIT} caractères"
        ));
    }
    if name.starts_with('.') {
        return Err(format!(
            "le nom de dossier « {name} » ne peut pas commencer par un point"
        ));
    }
    if name.chars().any(|c| "/\\:,".contains(c) || c.is_control()) {
        return Err(format!(
            "le nom de dossier « {name} » ne peut contenir ni / ni \\ ni : ni , ni caractère de contrôle"
        ));
    }
    Ok(())
}

/// Vérifie un chemin à partager et le rend normalisé (liens symboliques et
/// `..` résolus) : la vérification porte sur le vrai dossier.
pub fn check_path(path: &str, forbidden: &Forbidden) -> Result<PathBuf, String> {
    let path = path.trim();
    if !Path::new(path).is_absolute() {
        return Err(format!("« {path} » n'est pas un chemin absolu"));
    }
    let real = std::fs::canonicalize(path).map_err(|_| format!("« {path} » n'existe pas"))?;
    if !real.is_dir() {
        return Err(format!("« {path} » n'est pas un dossier"));
    }
    let shown = real.display();
    let Some(text) = real.to_str() else {
        return Err(format!("« {shown} » n'est pas un chemin UTF-8"));
    };
    if text.contains(':') {
        return Err(format!(
            "« {text} » contient « : », que les conteneurs ne savent pas monter"
        ));
    }
    if real == Path::new("/") {
        return Err("« / » : tout le PC ne peut pas être partagé".into());
    }
    if let Some(home) = forbidden.home {
        let home = normalized(home);
        if home.starts_with(&real) {
            return Err(format!(
                "« {shown} » : le dossier personnel entier ne peut pas être partagé"
            ));
        }
        if SECRETS.iter().any(|s| real.starts_with(home.join(s))) {
            return Err(format!(
                "« {shown} » : les clés et secrets (~/.ssh, ~/.gnupg) ne peuvent pas être partagés"
            ));
        }
    }
    let projects = normalized(forbidden.projects);
    if real.starts_with(&projects) || projects.starts_with(&real) {
        return Err(format!(
            "« {shown} » : le dossier des projets Binome ne peut pas être partagé"
        ));
    }
    let backups = nearest(forbidden.backups);
    if real.starts_with(&backups) || backups.starts_with(&real) {
        return Err(format!(
            "« {shown} » : le dossier des sauvegardes ne peut pas être partagé"
        ));
    }
    Ok(real)
}

/// Le chemin normalisé, même s'il n'existe pas encore : le plus proche parent
/// qui existe est résolu, la suite est gardée.
fn nearest(path: &Path) -> PathBuf {
    for parent in path.ancestors() {
        if let Ok(real) = std::fs::canonicalize(parent) {
            return path
                .strip_prefix(parent)
                .map_or(path.into(), |r| real.join(r));
        }
    }
    path.to_path_buf()
}

/// `path` (qui peut ne pas exister encore) est dans `dir`, ou est `dir`.
pub(crate) fn is_inside(path: &Path, dir: &Path) -> bool {
    nearest(path).starts_with(nearest(dir))
}

/// Le chemin normalisé, ou tel quel s'il n'existe pas.
fn normalized(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Le chemin normalisé, en texte (il est vérifié UTF-8 par [`check_path`]).
fn checked_text(path: &str, forbidden: &Forbidden) -> Result<String, String> {
    check_path(path, forbidden).map(|p| p.to_string_lossy().into_owned())
}

/// Vérifie une liste de dossiers d'un niveau (application ou projet) et la
/// rend avec les noms nettoyés et les chemins normalisés. Les noms doivent
/// être uniques (casse ignorée). Un dossier dont le chemin figure déjà dans
/// `saved` (la liste enregistrée) n'est pas revérifié : un disque débranché
/// n'empêche pas de changer un autre réglage.
pub fn validate_folders(
    folders: &[ExtraFolder],
    saved: &[ExtraFolder],
    forbidden: &Forbidden,
) -> Result<Vec<ExtraFolder>, String> {
    let mut names = HashSet::new();
    let mut out = Vec::with_capacity(folders.len());
    for f in folders {
        validate_name(&f.name)?;
        let name = f.name.trim().to_string();
        if !names.insert(name.to_lowercase()) {
            return Err(format!(
                "deux dossiers s'appellent « {} »",
                name.to_lowercase()
            ));
        }
        let path = if saved.iter().any(|s| s.path == f.path) {
            f.path.clone()
        } else {
            checked_text(&f.path, forbidden)?
        };
        out.push(ExtraFolder {
            path,
            name,
            write: f.write,
        });
    }
    Ok(out)
}

/// Vérifie le dossier de travail choisi pour un projet (`None` : celui par
/// défaut, `espace-agents`) et le rend normalisé. Inchangé, il n'est pas
/// revérifié.
pub fn validate_workdir(
    workdir: Option<&str>,
    saved: Option<&str>,
    forbidden: &Forbidden,
) -> Result<Option<String>, String> {
    match workdir {
        None => Ok(None),
        Some(dir) if Some(dir) == saved => Ok(Some(dir.to_string())),
        Some(dir) => checked_text(dir, forbidden).map(Some),
    }
}

/// Les dossiers d'un projet : ceux de l'application, puis ceux du projet. Un
/// dossier du projet qui porte le nom d'un dossier de l'application le
/// remplace, à sa place.
pub fn effective(app: &[ExtraFolder], project: &[ExtraFolder]) -> Vec<ExtraFolder> {
    let key = |f: &ExtraFolder| f.name.trim().to_lowercase();
    let mut out: Vec<ExtraFolder> = app
        .iter()
        .map(|a| {
            project
                .iter()
                .find(|p| key(p) == key(a))
                .unwrap_or(a)
                .clone()
        })
        .collect();
    out.extend(
        project
            .iter()
            .filter(|p| !app.iter().any(|a| key(a) == key(p)))
            .cloned(),
    );
    out
}

/// Les dossiers que voit un agent : tous (`None`), ou ceux de la sélection
/// (noms, casse ignorée ; un nom inconnu est ignoré).
pub fn for_agent(folders: Vec<ExtraFolder>, selection: Option<&[String]>) -> Vec<ExtraFolder> {
    let Some(selection) = selection else {
        return folders;
    };
    let wanted: HashSet<String> = selection.iter().map(|n| n.trim().to_lowercase()).collect();
    folders
        .into_iter()
        .filter(|f| wanted.contains(&f.name.trim().to_lowercase()))
        .collect()
}

/// Un dossier revérifié au lancement d'une session.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Checked {
    /// Le dossier, avec son chemin normalisé s'il est valide.
    pub folder: ExtraFolder,
    /// Pourquoi il n'est pas monté (`None` : il l'est).
    pub problem: Option<String>,
}

/// Revérifie chaque dossier au lancement : un dossier devenu invalide (disque
/// débranché, dossier supprimé, lien changé) n'est pas monté.
pub fn recheck(folders: Vec<ExtraFolder>, forbidden: &Forbidden) -> Vec<Checked> {
    folders
        .into_iter()
        .map(|folder| match checked_text(&folder.path, forbidden) {
            Ok(path) => Checked {
                folder: ExtraFolder { path, ..folder },
                problem: None,
            },
            Err(problem) => Checked {
                folder,
                problem: Some(problem),
            },
        })
        .collect()
}

/// Au plus autant de sous-dossiers listés par le sélecteur.
pub const BROWSE_LIMIT: usize = 500;

/// Un sous-dossier proposé par le sélecteur.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    /// Chemin normalisé.
    pub path: String,
    /// Pourquoi il ne peut pas être choisi (`None` : il peut l'être).
    pub refused: Option<String>,
}

/// Ce que montre le sélecteur de dossier.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    /// Le dossier affiché, normalisé.
    pub path: String,
    /// Son parent, `None` au dossier personnel (on ne remonte pas plus haut).
    pub parent: Option<String>,
    /// Pourquoi le dossier affiché ne peut pas être choisi (`None` : il peut l'être).
    pub refused: Option<String>,
    pub entries: Vec<Entry>,
}

/// Les sous-dossiers de `path` (le dossier personnel par défaut), pour le
/// sélecteur : seulement dans le dossier personnel, sans fichiers, sans
/// dossiers cachés, ni liens qui en sortent.
pub fn browse(path: Option<&str>, forbidden: &Forbidden) -> Result<Listing, String> {
    let home = normalized(forbidden.home.ok_or("le dossier personnel est inconnu")?);
    let dir = match path.map(str::trim) {
        None => home.clone(),
        Some(p) if !Path::new(p).is_absolute() => {
            return Err(format!("« {p} » n'est pas un chemin absolu"));
        }
        Some(p) => std::fs::canonicalize(p).map_err(|_| format!("« {p} » n'existe pas"))?,
    };
    if !dir.starts_with(&home) {
        return Err(format!(
            "« {} » est hors du dossier personnel",
            dir.display()
        ));
    }
    if !dir.is_dir() {
        return Err(format!(
            "« {} » n'est pas un dossier",
            path.unwrap_or_default().trim()
        ));
    }
    let mut entries: Vec<Entry> = std::fs::read_dir(&dir)
        .map_err(|e| format!("« {} » est illisible : {e}", dir.display()))?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if name.starts_with('.') {
                return None;
            }
            let real = std::fs::canonicalize(entry.path()).ok()?;
            if !real.is_dir() || !real.starts_with(&home) {
                return None;
            }
            let path = real.to_str()?.to_string();
            let refused = check_path(&path, forbidden).err();
            Some(Entry {
                name,
                path,
                refused,
            })
        })
        .collect();
    entries.sort_by_key(|e| e.name.to_lowercase());
    entries.truncate(BROWSE_LIMIT);
    let parent = if dir == home {
        None
    } else {
        dir.parent().map(|p| p.to_string_lossy().into_owned())
    };
    let path = dir.to_string_lossy().into_owned();
    Ok(Listing {
        refused: check_path(&path, forbidden).err(),
        path,
        parent,
        entries,
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// Un faux PC : un dossier personnel avec `Documents`, `.ssh`, `.gnupg`,
    /// et la racine des projets Binome dans `Binome/projets`.
    struct Pc {
        _dir: tempfile::TempDir,
        root: PathBuf,
        home: PathBuf,
        projects: PathBuf,
        backups: PathBuf,
    }

    impl Pc {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().canonicalize().unwrap();
            let home = root.join("maison");
            for sub in [
                "Documents/notes",
                ".ssh",
                ".gnupg/private",
                "Binome/projets/p1",
            ] {
                std::fs::create_dir_all(home.join(sub)).unwrap();
            }
            std::fs::write(home.join("Documents/fichier.txt"), "x").unwrap();
            let projects = home.join("Binome/projets");
            let backups = home.join("Copies/sauvegardes");
            Self {
                _dir: dir,
                root,
                home,
                projects,
                backups,
            }
        }

        fn forbidden(&self) -> Forbidden<'_> {
            Forbidden {
                home: Some(&self.home),
                projects: &self.projects,
                backups: &self.backups,
            }
        }

        fn at(&self, rel: &str) -> String {
            self.home.join(rel).to_str().unwrap().to_string()
        }

        fn check(&self, path: &str) -> Result<PathBuf, String> {
            check_path(path, &self.forbidden())
        }
    }

    fn folder(path: &str, name: &str, write: bool) -> ExtraFolder {
        ExtraFolder {
            path: path.into(),
            name: name.into(),
            write,
        }
    }

    fn names(listing: &Listing) -> Vec<&str> {
        listing.entries.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn the_picker_starts_at_home_and_lists_visible_folders_only() {
        let pc = Pc::new();
        std::fs::create_dir(pc.home.join("archives")).unwrap();
        let listing = browse(None, &pc.forbidden()).unwrap();
        assert_eq!(listing.path, pc.home.to_str().unwrap());
        assert_eq!(listing.parent, None, "on ne remonte pas au-dessus");
        let refus = listing.refused.as_deref().unwrap_or_default();
        assert!(refus.contains("personnel entier"), "{refus}");
        let documents = browse(Some(&pc.at("Documents")), &pc.forbidden()).unwrap();
        assert_eq!(documents.refused, None);
        // Triés sans tenir compte de la casse ; ni fichiers ni dossiers cachés.
        assert_eq!(names(&listing), ["archives", "Binome", "Documents"]);
        let docs = &listing.entries[2];
        assert_eq!(docs.path, pc.home.join("Documents").to_str().unwrap());
        assert_eq!(docs.refused, None);
        let binome = &listing.entries[1];
        assert!(
            binome
                .refused
                .as_deref()
                .is_some_and(|r| r.contains("le dossier des projets Binome")),
            "{binome:?}"
        );
    }

    #[test]
    fn the_picker_goes_down_and_up_inside_home() {
        let pc = Pc::new();
        let docs = browse(Some(&pc.at("Documents")), &pc.forbidden()).unwrap();
        assert_eq!(docs.path, pc.home.join("Documents").to_str().unwrap());
        assert_eq!(docs.parent.as_deref(), pc.home.to_str());
        assert_eq!(names(&docs), ["notes"], "le fichier n'est pas listé");
        let detour = browse(Some(&pc.at("Documents/notes/..")), &pc.forbidden()).unwrap();
        assert_eq!(detour, docs);
        let notes = browse(Some(&pc.at("Documents/notes")), &pc.forbidden()).unwrap();
        assert!(notes.entries.is_empty());
        assert_eq!(notes.parent.as_deref(), Some(docs.path.as_str()));
    }

    #[test]
    fn the_picker_stays_in_home() {
        let pc = Pc::new();
        let outside = pc.root.to_str().unwrap();
        assert_eq!(
            browse(Some(outside), &pc.forbidden()).unwrap_err(),
            format!("« {outside} » est hors du dossier personnel")
        );
        assert!(browse(Some(&pc.at("..")), &pc.forbidden()).is_err());
        assert!(browse(Some("/"), &pc.forbidden()).is_err());
        assert_eq!(
            browse(Some("Documents"), &pc.forbidden()).unwrap_err(),
            "« Documents » n'est pas un chemin absolu"
        );
        let missing = pc.at("absent");
        assert_eq!(
            browse(Some(&missing), &pc.forbidden()).unwrap_err(),
            format!("« {missing} » n'existe pas")
        );
        let file = pc.at("Documents/fichier.txt");
        assert_eq!(
            browse(Some(&file), &pc.forbidden()).unwrap_err(),
            format!("« {file} » n'est pas un dossier")
        );
        // Un lien vers l'extérieur n'est pas proposé, ni suivi.
        std::fs::create_dir(pc.root.join("dehors")).unwrap();
        std::os::unix::fs::symlink(pc.root.join("dehors"), pc.home.join("sortie")).unwrap();
        std::os::unix::fs::symlink(pc.home.join("Documents"), pc.home.join("raccourci")).unwrap();
        let listing = browse(None, &pc.forbidden()).unwrap();
        assert_eq!(names(&listing), ["Binome", "Documents", "raccourci"]);
        assert_eq!(
            listing.entries[2].path,
            pc.home.join("Documents").to_str().unwrap(),
            "un lien est donné par son vrai chemin"
        );
        assert!(browse(Some(&pc.at("sortie")), &pc.forbidden()).is_err());
        // Un lien vers un secret est caché comme le secret lui-même : il est refusé.
        std::os::unix::fs::symlink(pc.home.join(".ssh"), pc.home.join("cles")).unwrap();
        let listing = browse(None, &pc.forbidden()).unwrap();
        let cles = listing.entries.iter().find(|e| e.name == "cles").unwrap();
        assert!(cles.refused.as_deref().unwrap().contains("secrets"));
    }

    #[test]
    fn the_picker_needs_a_known_home_and_lists_at_most_500_folders() {
        let pc = Pc::new();
        let forbidden = Forbidden {
            home: None,
            projects: &pc.projects,
            backups: &pc.backups,
        };
        assert_eq!(
            browse(None, &forbidden).unwrap_err(),
            "le dossier personnel est inconnu"
        );
        let many = pc.home.join("Documents/beaucoup");
        for i in 0..BROWSE_LIMIT + 1 {
            std::fs::create_dir_all(many.join(format!("d{i:04}"))).unwrap();
        }
        let listing = browse(many.to_str(), &pc.forbidden()).unwrap();
        assert_eq!(listing.entries.len(), 500);
        assert_eq!(listing.entries[499].name, "d0499");
    }

    #[test]
    fn the_mount_point_is_under_dossiers() {
        assert_eq!(MOUNT_ROOT, "/dossiers");
        assert_eq!(mount_point("Docs"), "/dossiers/Docs");
    }

    #[test]
    fn the_json_is_path_name_write_and_read_only_by_default() {
        let f = folder("/a", "A", true);
        assert_eq!(
            serde_json::to_value(&f).unwrap(),
            serde_json::json!({ "path": "/a", "name": "A", "write": true })
        );
        let read_only: ExtraFolder =
            serde_json::from_str(r#"{ "path": "/a", "name": "A" }"#).unwrap();
        assert!(!read_only.write, "lecture seule par défaut");
    }

    #[test]
    fn a_safe_name_is_accepted() {
        for name in [
            "Docs",
            "Mes documents",
            "été-2026_v1.2",
            "a",
            &"x".repeat(64),
        ] {
            assert_eq!(validate_name(name), Ok(()), "{name}");
        }
    }

    #[test]
    fn an_unsafe_name_is_refused_with_a_reason() {
        assert_eq!(
            validate_name("  ").unwrap_err(),
            "un dossier doit avoir un nom"
        );
        assert_eq!(
            validate_name(&"x".repeat(65)).unwrap_err(),
            "le nom de dossier « xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx » dépasse 64 caractères"
        );
        // 64 caractères, pas 64 octets.
        assert_eq!(validate_name(&"é".repeat(64)), Ok(()));
        for name in [".", "..", ".cache"] {
            assert_eq!(
                validate_name(name).unwrap_err(),
                format!("le nom de dossier « {name} » ne peut pas commencer par un point"),
            );
        }
        for name in ["a/b", "a\\b", "a:b", "a,b", "a\nb", "a\u{7f}b", "/"] {
            assert_eq!(
                validate_name(name).unwrap_err(),
                format!(
                    "le nom de dossier « {name} » ne peut contenir ni / ni \\ ni : ni , ni caractère de contrôle"
                ),
                "{name:?}"
            );
        }
    }

    #[test]
    fn a_folder_of_the_home_is_normalized() {
        let pc = Pc::new();
        assert_eq!(pc.check(&pc.at("Documents")), Ok(pc.home.join("Documents")));
        // `..` et une barre finale sont résolus.
        assert_eq!(
            pc.check(&pc.at("Documents/notes/../notes/")),
            Ok(pc.home.join("Documents/notes"))
        );
        // Les espaces autour sont ignorés.
        assert_eq!(
            pc.check(&format!("  {}  ", pc.at("Documents"))),
            Ok(pc.home.join("Documents"))
        );
        // Hors du dossier personnel, c'est permis (un disque externe).
        std::fs::create_dir(pc.root.join("disque")).unwrap();
        let disk = pc.root.join("disque");
        assert_eq!(pc.check(disk.to_str().unwrap()), Ok(disk));
    }

    #[test]
    fn a_relative_missing_or_non_folder_path_is_refused() {
        let pc = Pc::new();
        assert_eq!(
            pc.check("Documents").unwrap_err(),
            "« Documents » n'est pas un chemin absolu"
        );
        assert_eq!(pc.check("").unwrap_err(), "«  » n'est pas un chemin absolu");
        let missing = pc.at("absent");
        assert_eq!(
            pc.check(&missing).unwrap_err(),
            format!("« {missing} » n'existe pas")
        );
        let file = pc.at("Documents/fichier.txt");
        assert_eq!(
            pc.check(&file).unwrap_err(),
            format!("« {file} » n'est pas un dossier")
        );
    }

    #[test]
    fn the_whole_pc_or_home_is_refused() {
        let pc = Pc::new();
        assert_eq!(
            pc.check("/").unwrap_err(),
            "« / » : tout le PC ne peut pas être partagé"
        );
        let home = pc.home.to_str().unwrap();
        let message =
            |p: &str| format!("« {p} » : le dossier personnel entier ne peut pas être partagé");
        assert_eq!(pc.check(home).unwrap_err(), message(home));
        // Ce qui contient le dossier personnel aussi.
        let above = pc.root.to_str().unwrap();
        assert_eq!(pc.check(above).unwrap_err(), message(above));
        // Par un détour : la vérification porte sur le vrai dossier.
        let detour = pc.at("Documents/..");
        assert_eq!(pc.check(&detour).unwrap_err(), message(home));
    }

    #[test]
    fn the_secrets_are_refused_even_through_a_link() {
        let pc = Pc::new();
        for secret in [".ssh", ".gnupg", ".gnupg/private"] {
            let path = pc.at(secret);
            let real = pc.home.join(secret);
            assert_eq!(
                pc.check(&path).unwrap_err(),
                format!(
                    "« {} » : les clés et secrets (~/.ssh, ~/.gnupg) ne peuvent pas être partagés",
                    real.display()
                ),
            );
        }
        let link = pc.home.join("Documents/cles");
        std::os::unix::fs::symlink(pc.home.join(".ssh"), &link).unwrap();
        let error = pc.check(link.to_str().unwrap()).unwrap_err();
        assert!(error.contains("les clés et secrets"), "{error}");
        // Un dossier dont le nom ressemble n'est pas un secret.
        std::fs::create_dir(pc.home.join(".sshx")).unwrap();
        assert!(pc.check(&pc.at(".sshx")).is_ok());
    }

    #[test]
    fn the_projects_of_binome_are_refused_inside_and_above() {
        let pc = Pc::new();
        let message = |p: &Path| {
            format!(
                "« {} » : le dossier des projets Binome ne peut pas être partagé",
                p.display()
            )
        };
        for path in [
            pc.projects.clone(),
            pc.projects.join("p1"),
            pc.home.join("Binome"),
        ] {
            assert_eq!(
                pc.check(path.to_str().unwrap()).unwrap_err(),
                message(&path)
            );
        }
        // Par un lien, le vrai dossier est vérifié.
        let link = pc.home.join("Documents/projets");
        std::os::unix::fs::symlink(&pc.projects, &link).unwrap();
        assert_eq!(
            pc.check(link.to_str().unwrap()).unwrap_err(),
            message(&pc.projects)
        );
        // Une racine donnée par un chemin non normalisé est normalisée aussi.
        let odd = pc.home.join("Documents/../Binome/projets");
        let forbidden = Forbidden {
            home: Some(&pc.home),
            projects: &odd,
            backups: &pc.backups,
        };
        assert!(check_path(pc.projects.join("p1").to_str().unwrap(), &forbidden).is_err());
    }

    #[test]
    fn the_backups_cannot_be_shared() {
        let pc = Pc::new();
        let ailleurs = pc.home.join("Copies");
        std::fs::create_dir_all(&ailleurs).unwrap();
        let refus = |p: &Path| pc.check(p.to_str().unwrap()).unwrap_err();
        let message = |p: &Path| {
            format!(
                "« {} » : le dossier des sauvegardes ne peut pas être partagé",
                p.display()
            )
        };
        // Pas encore créé : son parent le contiendrait.
        assert_eq!(refus(&ailleurs), message(&ailleurs));
        let dedans = pc.backups.join("p1");
        std::fs::create_dir_all(&dedans).unwrap();
        for p in [&ailleurs, &pc.backups, &dedans] {
            assert_eq!(refus(p), message(p));
        }
        let voisin = pc.home.join("Copies/sauvegardes-anciennes");
        std::fs::create_dir_all(&voisin).unwrap();
        assert!(pc.check(voisin.to_str().unwrap()).is_ok());
    }

    #[test]
    fn without_a_known_home_only_the_home_rules_are_skipped() {
        let pc = Pc::new();
        let forbidden = Forbidden {
            home: None,
            projects: &pc.projects,
            backups: &pc.backups,
        };
        assert!(check_path(pc.home.to_str().unwrap(), &forbidden).is_err());
        assert!(check_path(&pc.at(".ssh"), &forbidden).is_ok());
        assert_eq!(
            check_path("/", &forbidden).unwrap_err(),
            "« / » : tout le PC ne peut pas être partagé"
        );
        // Un dossier personnel qui n'existe pas : comparé tel quel.
        let ghost = pc.root.join("fantome");
        let forbidden = Forbidden {
            home: Some(&ghost),
            projects: &pc.projects,
            backups: &pc.backups,
        };
        assert!(check_path(&pc.at("Documents"), &forbidden).is_ok());
    }

    #[test]
    fn a_colon_cannot_be_mounted() {
        let pc = Pc::new();
        std::fs::create_dir(pc.home.join("a:b")).unwrap();
        let path = pc.at("a:b");
        assert_eq!(
            pc.check(&path).unwrap_err(),
            format!("« {path} » contient « : », que les conteneurs ne savent pas monter")
        );
        // Par un lien sans « : », le vrai chemin en a un.
        let link = pc.home.join("Documents/lien");
        std::os::unix::fs::symlink(pc.home.join("a:b"), &link).unwrap();
        assert!(
            pc.check(link.to_str().unwrap())
                .unwrap_err()
                .contains("« : »")
        );
    }

    #[test]
    fn a_path_that_is_not_utf8_is_refused() {
        use std::os::unix::ffi::OsStrExt;
        let pc = Pc::new();
        let odd = pc.home.join(std::ffi::OsStr::from_bytes(b"Documents/\xff"));
        std::fs::create_dir(&odd).unwrap();
        let link = pc.home.join("Documents/lien");
        std::os::unix::fs::symlink(&odd, &link).unwrap();
        assert_eq!(
            pc.check(link.to_str().unwrap()).unwrap_err(),
            format!("« {} » n'est pas un chemin UTF-8", odd.display())
        );
    }

    #[test]
    fn a_list_is_normalized_with_unique_names() {
        let pc = Pc::new();
        let list = vec![
            folder(&pc.at("Documents/notes/.."), "  Docs ", false),
            folder(&pc.at("Documents/notes"), "Notes", true),
        ];
        assert_eq!(
            validate_folders(&list, &[], &pc.forbidden()),
            Ok(vec![
                folder(pc.home.join("Documents").to_str().unwrap(), "Docs", false),
                folder(
                    pc.home.join("Documents/notes").to_str().unwrap(),
                    "Notes",
                    true
                ),
            ])
        );
        let twice = vec![
            folder(&pc.at("Documents"), "Docs", false),
            folder(&pc.at("Documents/notes"), "docs", false),
        ];
        assert_eq!(
            validate_folders(&twice, &[], &pc.forbidden()).unwrap_err(),
            "deux dossiers s'appellent « docs »"
        );
        let bad_name = vec![folder(&pc.at("Documents"), "a/b", false)];
        assert!(validate_folders(&bad_name, &[], &pc.forbidden()).is_err());
        let bad_path = vec![folder(&pc.at(".ssh"), "Clés", false)];
        assert!(validate_folders(&bad_path, &[], &pc.forbidden()).is_err());
        assert_eq!(validate_folders(&[], &[], &pc.forbidden()), Ok(vec![]));
    }

    #[test]
    fn a_folder_already_saved_is_not_checked_again() {
        let pc = Pc::new();
        let gone = pc.at("Disque");
        let saved = vec![folder(&gone, "Disque", false)];
        // Le disque est débranché : renommer ou changer le droit reste possible.
        let renamed = vec![folder(&gone, "Externe", true)];
        assert_eq!(
            validate_folders(&renamed, &saved, &pc.forbidden()),
            Ok(renamed.clone())
        );
        // Mais un chemin nouveau est vérifié, et son nom aussi.
        let other = vec![folder(&pc.at("Ailleurs"), "Externe", true)];
        assert!(validate_folders(&other, &saved, &pc.forbidden()).is_err());
        let unsafe_name = vec![folder(&gone, "..", false)];
        assert!(validate_folders(&unsafe_name, &saved, &pc.forbidden()).is_err());
    }

    #[test]
    fn the_workdir_is_checked_like_a_folder_unless_unchanged() {
        let pc = Pc::new();
        let f = pc.forbidden();
        assert_eq!(validate_workdir(None, None, &f), Ok(None));
        assert_eq!(validate_workdir(None, Some("/ancien"), &f), Ok(None));
        let docs = pc.home.join("Documents").to_str().unwrap().to_string();
        assert_eq!(
            validate_workdir(Some(&pc.at("Documents/notes/..")), None, &f),
            Ok(Some(docs.clone()))
        );
        assert!(validate_workdir(Some(&pc.at(".ssh")), None, &f).is_err());
        assert!(validate_workdir(Some(pc.home.to_str().unwrap()), None, &f).is_err());
        // Inchangé : gardé tel quel, même s'il a disparu.
        let gone = pc.at("Disparu");
        assert_eq!(
            validate_workdir(Some(&gone), Some(&gone), &f),
            Ok(Some(gone.clone()))
        );
        assert!(validate_workdir(Some(&gone), Some(&docs), &f).is_err());
    }

    #[test]
    fn the_project_adds_to_the_app_and_replaces_a_same_name() {
        let app = vec![folder("/a", "A", false), folder("/b", "B", false)];
        let project = vec![folder("/c", "C", true), folder("/b2", "b", true)];
        assert_eq!(
            effective(&app, &project),
            vec![
                folder("/a", "A", false),
                folder("/b2", "b", true),
                folder("/c", "C", true),
            ]
        );
        assert_eq!(effective(&app, &[]), app);
        assert_eq!(effective(&[], &project), project);
    }

    #[test]
    fn an_agent_sees_all_folders_or_its_selection() {
        let all = vec![
            folder("/a", "A", false),
            folder("/b", "B", true),
            folder("/c", "C", false),
        ];
        assert_eq!(for_agent(all.clone(), None), all);
        let pick = ["c".to_string(), "A".to_string(), "inconnu".to_string()];
        assert_eq!(
            for_agent(all.clone(), Some(&pick)),
            vec![folder("/a", "A", false), folder("/c", "C", false)]
        );
        assert!(for_agent(all, Some(&[])).is_empty());
    }

    #[test]
    fn at_launch_an_invalid_folder_is_kept_aside_with_its_reason() {
        let pc = Pc::new();
        let list = vec![
            folder(&pc.at("Documents/notes/.."), "Docs", true),
            folder(&pc.at("Disparu"), "Disque", false),
        ];
        let checked = recheck(list, &pc.forbidden());
        assert_eq!(
            checked,
            vec![
                Checked {
                    folder: folder(pc.home.join("Documents").to_str().unwrap(), "Docs", true),
                    problem: None,
                },
                Checked {
                    folder: folder(&pc.at("Disparu"), "Disque", false),
                    problem: Some(format!("« {} » n'existe pas", pc.at("Disparu"))),
                },
            ]
        );
    }
}
