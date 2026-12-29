//! Les outils qu'un plugin donne aux agents : son `mcp.json`, au format Agent
//! Plugins (voir `docs/plugins.md`, § 8). Ils ne tournent que dans le conteneur
//! de l'agent, où le dossier du plugin est monté en lecture seule.

use std::path::{Component, Path, PathBuf};

use binome_langue::tr;
use binome_store::serveurs_mcp::{ServeurMcp, Transport, Variable, valider};
use serde_json::{Map, Value};

/// Le dossier de travail du projet, tel que ses serveurs le trouvent.
const PROJET: &str = "BINOME_PROJET";
const RACINE: &str = "PLUGIN_ROOT";
const DONNEES: &str = "PLUGIN_DATA";

/// Prépare ses dossiers, puis devient le serveur : `$0` est l'endroit d'où il
/// part, `$@` sa commande.
const LANCER: &str = r#"mkdir -p "$PLUGIN_DATA" && cd "$0" && exec "$@""#;

/// Un serveur d'un plugin allumé, prêt pour le conteneur d'un agent.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DuPlugin {
    pub plugin: String,
    /// Le dossier du plugin sur l'ordinateur.
    pub contenu: PathBuf,
    pub serveur: ServeurMcp,
}

/// Où un plugin est monté dans le conteneur d'un agent.
pub(crate) fn racine(plugin: &str) -> String {
    format!("/plugins/{plugin}")
}

/// Les serveurs d'un `mcp.json`, et pourquoi les autres sont laissés de côté.
pub(super) fn lire(v: &Value, dossier: &Path, plugin: &str) -> (Vec<ServeurMcp>, Vec<String>) {
    let tous = v["mcpServers"].as_object().or(v["servers"].as_object());
    let (mut bons, mut refus) = (Vec::new(), Vec::new());
    for (nom, v) in tous.into_iter().flatten().take(super::paquet::MAX_ELEMENTS) {
        match un(nom, v, dossier, plugin) {
            Ok(s) => bons.push(s),
            Err(e) => refus.push(tr!(
                "Serveur MCP « {} » laissé de côté : {e}.",
                super::paquet::borner(nom)
            )),
        }
    }
    (bons, refus)
}

fn un(nom: &str, v: &Value, dossier: &Path, plugin: &str) -> Result<ServeurMcp, String> {
    if v["url"].is_string() {
        return Err(tr!("il est à une adresse, à ajouter soi-même dans les réglages").into());
    }
    let (racine, donnees) = (racine(plugin), format!("/root/.binome-plugins/{plugin}"));
    let etendre = |t: &str| -> Result<String, String> {
        // Les secrets du projet ne se donnent qu'à la main.
        if t.contains("${secret:") {
            return Err(tr!("il demande un secret du projet").into());
        }
        Ok(t.replace("${PLUGIN_ROOT}", &racine)
            .replace("${PLUGIN_DATA}", &donnees))
    };
    let vide = Map::new();
    let mut env = Vec::new();
    for (name, value) in v["env"].as_object().unwrap_or(&vide) {
        if [RACINE, DONNEES, PROJET].contains(&name.as_str()) {
            return Err(tr!("{name} est donné par Binome"));
        }
        env.push(Variable {
            name: name.clone(),
            value: etendre(
                value
                    .as_str()
                    .ok_or(tr!("une variable n'est pas un texte"))?,
            )?,
        });
    }
    for (name, value) in [(RACINE, &racine), (DONNEES, &donnees)] {
        env.push(Variable {
            name: name.into(),
            value: value.clone(),
        });
    }
    env.push(Variable {
        name: PROJET.into(),
        value: "/projet".into(),
    });

    let commande = v["command"].as_str().ok_or(tr!("il n'a pas de commande"))?;
    let commande = match commande.strip_prefix("./") {
        Some(reste) if dedans(reste) && dossier.join(reste).is_file() => {
            format!("{racine}/{reste}")
        }
        None if !commande.is_empty() && !commande.contains(['/', ' ']) => commande.into(),
        _ => return Err(tr!("sa commande n'est ni un programme ni un fichier du plugin").into()),
    };
    let depuis = match v["cwd"].as_str() {
        None => racine.clone(),
        Some(c) => {
            let c = c
                .strip_prefix("./")
                .map_or(c.into(), |r| format!("${{PLUGIN_ROOT}}/{r}"));
            let c = etendre(&c)?;
            let permis = [&racine, &donnees].iter().any(|base| {
                c.strip_prefix(base.as_str())
                    .is_some_and(|r| r.is_empty() || r.strip_prefix('/').is_some_and(dedans))
            });
            if !permis {
                return Err(tr!("il part d'un dossier qui n'est pas au plugin").into());
            }
            c
        }
    };
    let mut args = vec!["-c".into(), LANCER.into(), depuis, commande];
    for a in v["args"].as_array().into_iter().flatten() {
        args.push(etendre(
            a.as_str().ok_or(tr!("un argument n'est pas un texte"))?,
        )?);
    }
    let serveur = ServeurMcp {
        name: nom.into(),
        transport: Transport::Command {
            command: "sh".into(),
            args,
            env,
        },
        everyone: true,
        ports: Vec::new(),
    };
    Ok(valider(&[serveur])?.remove(0))
}

/// Ce chemin reste-t-il dans son dossier ?
fn dedans(chemin: &str) -> bool {
    Path::new(chemin)
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn essai(v: Value) -> Result<ServeurMcp, String> {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("bin")).unwrap();
        std::fs::write(d.path().join("bin/radar"), "").unwrap();
        let v = json!({ "mcpServers": { "radar": v } });
        let (mut bons, mut refus) = lire(&v, d.path(), "meteo");
        match refus.pop() {
            Some(r) => Err(r),
            None => Ok(bons.remove(0)),
        }
    }

    fn commande(s: &ServeurMcp) -> (Vec<&str>, Vec<(&str, &str)>) {
        let Transport::Command { command, args, env } = &s.transport else {
            panic!("{s:?}");
        };
        assert_eq!(
            (command.as_str(), &args[..2]),
            ("sh", &["-c".to_string(), LANCER.into()][..])
        );
        (
            args[2..].iter().map(String::as_str).collect(),
            env.iter().map(|v| (&*v.name, &*v.value)).collect(),
        )
    }

    #[test]
    fn a_bundled_program_starts_from_the_plugin() {
        let s = essai(
            json!({ "command": "./bin/radar", "args": ["--d", "${PLUGIN_ROOT}/d:${PLUGIN_DATA}"],
            "env": { "CACHE": "${PLUGIN_DATA}/c" } }),
        )
        .unwrap();
        assert_eq!((s.name.as_str(), s.everyone), ("radar", true));
        let (args, env) = commande(&s);
        assert_eq!(
            args,
            [
                "/plugins/meteo",
                "/plugins/meteo/bin/radar",
                "--d",
                "/plugins/meteo/d:/root/.binome-plugins/meteo"
            ]
        );
        assert_eq!(
            env,
            [
                ("CACHE", "/root/.binome-plugins/meteo/c"),
                ("PLUGIN_ROOT", "/plugins/meteo"),
                ("PLUGIN_DATA", "/root/.binome-plugins/meteo"),
                ("BINOME_PROJET", "/projet"),
            ]
        );
    }

    #[test]
    fn it_can_start_elsewhere_in_its_own_folders() {
        for (cwd, depuis) in [
            ("./bin", "/plugins/meteo/bin"),
            ("${PLUGIN_ROOT}", "/plugins/meteo"),
            ("${PLUGIN_DATA}/x", "/root/.binome-plugins/meteo/x"),
        ] {
            let s = essai(json!({ "command": "uvx", "cwd": cwd })).unwrap();
            assert_eq!(commande(&s).0, [depuis, "uvx"]);
        }
        for cwd in [
            "/etc",
            "../x",
            "./../x",
            "${PLUGIN_ROOT}/../x",
            "${PLUGIN_ROOT}x",
        ] {
            let dit = essai(json!({ "command": "uvx", "cwd": cwd })).unwrap_err();
            assert!(
                dit.contains("dossier qui n'est pas au plugin"),
                "{cwd} : {dit}"
            );
        }
    }

    #[test]
    fn what_a_plugin_cannot_ask_is_said() {
        for (v, quoi) in [
            (json!({}), "il n'a pas de commande"),
            (json!({ "url": "https://a.fr" }), "il est à une adresse"),
            (json!({ "command": "" }), "ni un programme"),
            (json!({ "command": "/bin/sh" }), "ni un programme"),
            (json!({ "command": "rm -r" }), "ni un programme"),
            (json!({ "command": "./bin/absent" }), "ni un programme"),
            (
                json!({ "command": "./bin/../bin/radar" }),
                "ni un programme",
            ),
            (json!({ "command": "a", "args": [1] }), "un argument"),
            (json!({ "command": "a", "env": { "A": 1 } }), "une variable"),
            (
                json!({ "command": "a", "env": { "PLUGIN_ROOT": "" } }),
                "PLUGIN_ROOT est donné",
            ),
            (
                json!({ "command": "a", "env": { "BINOME_PROJET": "" } }),
                "BINOME_PROJET est donné",
            ),
            (
                json!({ "command": "a", "args": ["${secret:CLE}"] }),
                "un secret",
            ),
            (
                json!({ "command": "a", "env": { "A": "${secret:CLE}" } }),
                "un secret",
            ),
            (json!({ "command": "a", "env": { "é": "" } }), "é"),
        ] {
            let dit = essai(v.clone()).unwrap_err();
            assert!(dit.starts_with("Serveur MCP « radar » laissé de côté : "));
            assert!(dit.contains(quoi), "{v} : {dit}");
        }
    }

    #[test]
    fn the_starting_line_makes_its_folder_and_becomes_the_server() {
        let d = tempfile::tempdir().unwrap();
        let donnees = d.path().join("a/b");
        let sortie = std::process::Command::new("sh")
            .args([
                "-c",
                LANCER,
                "/usr",
                "sh",
                "-c",
                "pwd; echo $1",
                "x",
                "un mot",
            ])
            .env("PLUGIN_DATA", &donnees)
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&sortie.stdout), "/usr\nun mot\n");
        assert!(donnees.is_dir());
    }
}
