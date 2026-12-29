//! Outils de dictée du PC (VoxType, hyprwhspr, Superwhisper…), détectés comme
//! les harness : `PATH`, puis les dossiers d'installation usuels. La liste est
//! une donnée, `outils.json`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use binome_agents::detect;
use binome_langue::tr;
use serde::{Deserialize, Serialize};
use tokio::process::Command;

const BUILTIN: &str = include_str!("outils.json");

/// Où lire le raccourci d'un outil dans sa configuration TOML.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutToml {
    /// Relatif au dossier personnel.
    pub file: String,
    /// Clé booléenne : le raccourci n'est lu que s'il est activé.
    pub enabled: String,
    /// Clé de la touche.
    pub key: String,
    /// Clé de la liste des touches de modification.
    pub modifiers: String,
}

/// Un outil connu.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolSpec {
    pub id: String,
    pub name: String,
    /// Commandes qui signalent l'outil, par ordre de préférence.
    pub commands: Vec<String>,
    /// Chemins (relatifs au dossier personnel) qui doivent exister aussi.
    pub config: Vec<String>,
    /// Service systemd de l'utilisateur, s'il en a un.
    pub service: Option<String>,
    /// Raccourci connu, à afficher.
    pub shortcut: Option<String>,
    pub shortcut_toml: Option<ShortcutToml>,
    /// Arguments qui démarrent ou arrêtent l'enregistrement.
    pub toggle: Option<Vec<String>>,
    /// Dossiers (relatifs au dossier personnel) où l'outil range ses modèles.
    pub model_dirs: Vec<String>,
}

/// La liste livrée.
pub fn builtin() -> Vec<ToolSpec> {
    serde_json::from_str(BUILTIN).expect("outils.json est valide (testé)")
}

/// État du service d'un outil.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ServiceState {
    Active,
    Inactive,
}

/// Un outil trouvé sur le PC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub version: Option<String>,
    /// Le binaire répond, et son service tourne s'il en a un.
    pub working: bool,
    pub service: Option<ServiceState>,
    pub shortcut: Option<String>,
    /// Binome sait déclencher son enregistrement.
    pub controllable: bool,
    #[serde(skip)]
    pub toggle: Option<Vec<String>>,
}

/// Cherche les outils de `specs` dans `dirs` ; `home` : le dossier personnel.
pub async fn detect(specs: &[ToolSpec], dirs: &[PathBuf], home: Option<&Path>) -> Vec<Tool> {
    let mut out = Vec::new();
    for spec in specs {
        let Some(path) = spec
            .commands
            .iter()
            .find_map(|c| detect::find_command(c, dirs))
        else {
            continue;
        };
        let configured = spec
            .config
            .iter()
            .all(|rel| home.is_some_and(|h| h.join(rel).exists()));
        if !configured {
            continue;
        }
        let version = detect::version_of(&path).await;
        let service = match &spec.service {
            Some(name) => Some(service_state(name, dirs).await),
            None => None,
        };
        let shortcut = spec.shortcut.clone().or_else(|| {
            let t = spec.shortcut_toml.as_ref()?;
            read_shortcut(home?, t)
        });
        let working = version.is_some() && service != Some(ServiceState::Inactive);
        out.push(Tool {
            id: spec.id.clone(),
            name: spec.name.clone(),
            path,
            version,
            working,
            service,
            shortcut,
            controllable: working && spec.toggle.is_some(),
            toggle: spec.toggle.clone().filter(|_| working),
        });
    }
    out
}

/// `systemctl --user is-active <service>` : `active` ou non.
async fn service_state(service: &str, dirs: &[PathBuf]) -> ServiceState {
    let Some(systemctl) = detect::find_command("systemctl", dirs) else {
        return ServiceState::Inactive;
    };
    let mut cmd = Command::new(systemctl);
    cmd.args(["--user", "is-active", service])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    let Ok(child) = detect::spawn(&mut cmd).await else {
        return ServiceState::Inactive;
    };
    match tokio::time::timeout(Duration::from_secs(5), child.wait_with_output()).await {
        Ok(Ok(out)) if String::from_utf8_lossy(&out.stdout).trim() == "active" => {
            ServiceState::Active
        }
        _ => ServiceState::Inactive,
    }
}

/// Le raccourci lu dans la configuration TOML : `MOD+MOD+TOUCHE`.
fn read_shortcut(home: &Path, t: &ShortcutToml) -> Option<String> {
    let text = std::fs::read_to_string(home.join(&t.file)).ok()?;
    let doc: toml::Table = text.parse().ok()?;
    let at = |path: &str| -> Option<&toml::Value> {
        let mut keys = path.split('.');
        let mut value = doc.get(keys.next()?)?;
        for k in keys {
            value = value.get(k)?;
        }
        Some(value)
    };
    if at(&t.enabled)?.as_bool() != Some(true) {
        return None;
    }
    let key = at(&t.key)?.as_str()?;
    let mut parts: Vec<&str> = at(&t.modifiers)
        .and_then(|m| m.as_array())
        .map(|m| m.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();
    parts.push(key);
    Some(parts.join("+"))
}

/// Démarre ou arrête l'enregistrement de l'outil.
pub async fn toggle(tool: &Tool) -> Result<(), String> {
    let Some(args) = &tool.toggle else {
        return Err(tr!(
            "{} ne se déclenche pas depuis Binome : utilise son raccourci",
            tool.name
        ));
    };
    let mut cmd = Command::new(&tool.path);
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let failed = |e: String| format!("{} : {e}", tool.name);
    let child = detect::spawn(&mut cmd)
        .await
        .map_err(|e| failed(e.to_string()))?;
    let out = tokio::time::timeout(Duration::from_secs(5), child.wait_with_output())
        .await
        .map_err(|_| failed(tr!("pas de réponse en 5 secondes").into()))?
        .map_err(|e| failed(e.to_string()))?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let why = if err.is_empty() {
        format!("code {}", out.status.code().unwrap_or(-1))
    } else {
        err
    };
    Err(tr!("{} a échoué : {why}", tool.name))
}

#[cfg(test)]
#[cfg(unix)]
pub(crate) mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    pub(crate) fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    /// Un faux `systemctl` : les services de `active` tournent.
    pub(crate) fn systemctl(dir: &Path, active: &[&str]) {
        let cases: String = active
            .iter()
            .map(|s| format!("{s}) echo active ;; "))
            .collect();
        script(
            dir,
            "systemctl",
            &format!(
                "[ \"$1 $2\" = \"--user is-active\" ] || exit 9\ncase \"$3\" in {cases}*) echo inactive; exit 3 ;; esac"
            ),
        );
    }

    struct Pc {
        bin: tempfile::TempDir,
        home: tempfile::TempDir,
    }

    impl Pc {
        fn new() -> Self {
            Pc {
                bin: tempfile::tempdir().unwrap(),
                home: tempfile::tempdir().unwrap(),
            }
        }
        async fn detect(&self) -> Vec<Tool> {
            detect(
                &builtin(),
                &[self.bin.path().to_path_buf()],
                Some(self.home.path()),
            )
            .await
        }
        fn write(&self, rel: &str, text: &str) {
            let p = self.home.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
    }

    #[test]
    fn the_shipped_list_is_the_one_of_the_documentation() {
        let ids: Vec<String> = builtin().into_iter().map(|t| t.id).collect();
        assert_eq!(
            ids,
            [
                "voxtype",
                "hyprwhspr",
                "omarchy-dictate",
                "superwhisper",
                "hex"
            ]
        );
        let vox = &builtin()[0];
        assert_eq!(
            vox.toggle.as_deref(),
            Some(&["record".to_string(), "toggle".to_string()][..])
        );
        assert_eq!(vox.service.as_deref(), Some("voxtype"));
        assert_eq!(builtin()[4].config, [".config/hex"]);
    }

    #[tokio::test]
    async fn nothing_is_found_on_an_empty_pc() {
        assert!(Pc::new().detect().await.is_empty());
    }

    #[tokio::test]
    async fn a_tool_works_when_it_answers_and_its_service_runs() {
        let pc = Pc::new();
        let path = script(pc.bin.path(), "voxtype", "echo 'voxtype 0.7.5'");
        script(pc.bin.path(), "hyprwhspr", "echo 'hyprwhspr 1.46.0'");
        systemctl(pc.bin.path(), &["voxtype"]);
        let tools = pc.detect().await;
        assert_eq!(tools.len(), 2);
        let vox = &tools[0];
        assert_eq!(vox.id, "voxtype");
        assert_eq!(vox.name, "VoxType");
        assert_eq!(vox.path, path);
        assert_eq!(vox.version.as_deref(), Some("voxtype 0.7.5"));
        assert_eq!(vox.service, Some(ServiceState::Active));
        assert!(vox.working);
        assert!(vox.controllable);
        // Service arrêté : trouvé, pas fonctionnel ; rien à déclencher.
        let hypr = &tools[1];
        assert_eq!(hypr.service, Some(ServiceState::Inactive));
        assert!(!hypr.working);
        assert!(!hypr.controllable);
        assert_eq!(hypr.toggle, None);
    }

    #[tokio::test]
    async fn without_systemctl_a_service_is_inactive() {
        let pc = Pc::new();
        script(pc.bin.path(), "voxtype", "echo 'voxtype 0.7.5'");
        let tools = pc.detect().await;
        assert_eq!(tools[0].service, Some(ServiceState::Inactive));
        assert!(!tools[0].working);
        // Un outil qui ne marche pas ne se pilote pas.
        assert!(!tools[0].controllable);
        assert_eq!(tools[0].toggle, None);
    }

    #[tokio::test]
    async fn a_silent_binary_does_not_work() {
        let pc = Pc::new();
        script(pc.bin.path(), "omarchy-cmd-dictate", "exit 0");
        let tools = pc.detect().await;
        assert_eq!(tools[0].id, "omarchy-dictate");
        assert_eq!(tools[0].version, None);
        assert_eq!(tools[0].service, None);
        assert!(!tools[0].working);
        script(pc.bin.path(), "omarchy-cmd-dictate", "echo 1.0");
        assert!(pc.detect().await[0].working);
    }

    #[tokio::test]
    async fn some_tools_need_their_configuration_too() {
        let pc = Pc::new();
        // `hex` est aussi un éditeur hexadécimal courant : sans sa configuration, ce n'est pas Hex.
        script(pc.bin.path(), "hex", "echo 'hex 1.0'");
        script(pc.bin.path(), "superwhisper", "echo 'superwhisper 2.0'");
        assert!(pc.detect().await.is_empty());
        std::fs::create_dir_all(pc.home.path().join(".config/hex")).unwrap();
        let tools = pc.detect().await;
        assert_eq!(
            tools.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            ["hex"]
        );
        assert!(tools[0].working);
        // Sans dossier personnel, la configuration ne peut pas être là.
        let none = detect(&builtin(), &[pc.bin.path().to_path_buf()], None).await;
        assert!(none.is_empty());
    }

    #[tokio::test]
    async fn the_voxtype_shortcut_is_read_when_enabled() {
        let pc = Pc::new();
        script(pc.bin.path(), "voxtype", "echo 'voxtype 0.7.5'");
        assert_eq!(pc.detect().await[0].shortcut, None);
        pc.write(
            ".config/voxtype/config.toml",
            "[hotkey]\nenabled = true\nkey = \"SCROLLLOCK\"\nmodifiers = [\"LEFTCTRL\", \"LEFTALT\"]\n",
        );
        assert_eq!(
            pc.detect().await[0].shortcut.as_deref(),
            Some("LEFTCTRL+LEFTALT+SCROLLLOCK")
        );
        pc.write(
            ".config/voxtype/config.toml",
            "[hotkey]\nenabled = true\nkey = \"F9\"\n",
        );
        assert_eq!(pc.detect().await[0].shortcut.as_deref(), Some("F9"));
        pc.write(
            ".config/voxtype/config.toml",
            "[hotkey]\nenabled = false\nkey = \"F9\"\n",
        );
        assert_eq!(pc.detect().await[0].shortcut, None);
        pc.write(".config/voxtype/config.toml", "pas du toml = = =");
        assert_eq!(pc.detect().await[0].shortcut, None);
        pc.write(".config/voxtype/config.toml", "[hotkey]\nenabled = true\n");
        assert_eq!(pc.detect().await[0].shortcut, None);
    }

    #[tokio::test]
    async fn a_known_shortcut_is_shown() {
        let pc = Pc::new();
        script(pc.bin.path(), "superwhisper", "echo 'superwhisper 2.0'");
        std::fs::create_dir_all(pc.home.path().join(".config/superwhisper")).unwrap();
        let mut specs = builtin();
        specs[3].shortcut = Some("Super+Espace".into());
        let tools = detect(&specs, &[pc.bin.path().to_path_buf()], Some(pc.home.path())).await;
        assert_eq!(tools[0].shortcut.as_deref(), Some("Super+Espace"));
    }

    #[tokio::test]
    async fn the_record_command_is_launched() {
        let pc = Pc::new();
        let log = pc.home.path().join("appels");
        script(
            pc.bin.path(),
            "voxtype",
            &format!(
                "[ \"$1\" = --version ] && {{ echo 'voxtype 0.7.5'; exit 0; }}\necho \"$@\" >> {}",
                log.display()
            ),
        );
        systemctl(pc.bin.path(), &["voxtype"]);
        let vox = pc.detect().await.remove(0);
        toggle(&vox).await.unwrap();
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "record toggle\n");

        let failing = Tool {
            path: script(pc.bin.path(), "casse", "echo non >&2; exit 2"),
            ..vox.clone()
        };
        assert_eq!(
            toggle(&failing).await.unwrap_err(),
            "VoxType a échoué : non"
        );
        let silent = Tool {
            path: script(pc.bin.path(), "muet", "exit 1"),
            ..vox.clone()
        };
        assert_eq!(
            toggle(&silent).await.unwrap_err(),
            "VoxType a échoué : code 1"
        );
        let missing = Tool {
            path: pc.bin.path().join("absent"),
            ..vox.clone()
        };
        assert!(
            toggle(&missing)
                .await
                .unwrap_err()
                .starts_with("VoxType : ")
        );
        let fixed = Tool {
            toggle: None,
            ..vox
        };
        assert_eq!(
            toggle(&fixed).await.unwrap_err(),
            "VoxType ne se déclenche pas depuis Binome : utilise son raccourci"
        );
    }

    #[tokio::test]
    async fn a_service_state_needs_the_exact_answer() {
        let dir = tempfile::tempdir().unwrap();
        script(dir.path(), "systemctl", "echo activating");
        assert_eq!(
            service_state("x", &[dir.path().to_path_buf()]).await,
            ServiceState::Inactive
        );
        script(dir.path(), "systemctl", "echo active");
        assert_eq!(
            service_state("x", &[dir.path().to_path_buf()]).await,
            ServiceState::Active
        );
    }

    #[test]
    fn a_shortcut_needs_a_readable_file() {
        let home = tempfile::tempdir().unwrap();
        let t = builtin()[0].shortcut_toml.clone().unwrap();
        assert_eq!(read_shortcut(home.path(), &t), None);
    }
}
