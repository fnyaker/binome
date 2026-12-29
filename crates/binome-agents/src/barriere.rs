//! La « barrière renforcée » d'un projet (`docs/barriere.md`) : ses conteneurs
//! tournent dans gVisor, qui répond aux programmes à la place du noyau Linux
//! de la machine. Une faille du noyau ne suffit plus pour en sortir.

use std::path::PathBuf;

use binome_langue::tr;

use crate::acp::AcpCommand;
use crate::container::{RunOptions, Runtime, RuntimeKind};
use crate::detect;

/// Ce qu'il faut pour lancer un conteneur derrière la barrière.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Barriere {
    runsc: PathBuf,
    /// gVisor ne sait pas poser de limites sans administrateur : systemd les
    /// pose autour de lui.
    systemd_run: PathBuf,
}

/// Ce moteur, avec la barrière. Rien ne part sans elle quand il manque quelque
/// chose : c'est une erreur, avec quoi faire.
pub fn dresser(moteur: Runtime, dossiers: &[PathBuf]) -> Result<Runtime, String> {
    if moteur.kind != RuntimeKind::Podman || moteur.dedans.is_some() {
        return Err(tr!(
            "« Barrière renforcée » demande Podman comme moteur : change-le, ou coupe ce réglage."
        )
        .into());
    }
    let trouver = |nom: &str| detect::find_command(nom, dossiers);
    let runsc = trouver("runsc").ok_or(
        tr!("« Barrière renforcée » demande gVisor, qui n'est pas installé : lance « sudo binome barriere » sur cette machine, ou coupe ce réglage."),
    )?;
    let systemd_run = trouver("systemd-run").ok_or(tr!(
        "« Barrière renforcée » demande systemd, absent de cette machine : coupe ce réglage."
    ))?;
    Ok(Runtime {
        barriere: Some(Barriere { runsc, systemd_run }),
        ..moteur
    })
}

impl Barriere {
    /// Les options de Podman, avant ce `run`. Le conteneur ouvre et joint des
    /// sockets dans les dossiers qu'on lui monte, et reste dans le groupe où il
    /// est lancé. gVisor a son propre réseau : la seule adresse locale, sauf si
    /// le conteneur prend celui de l'ordinateur.
    pub(crate) fn options(&self, run: &[String]) -> Vec<String> {
        let place = run.iter().position(|a| a == "--network");
        let reseau = match place.and_then(|i| run.get(i + 1)).map(String::as_str) {
            Some("host") => "network=host",
            _ => "network=none",
        };
        [
            "--cgroup-manager",
            "cgroupfs",
            "--runtime",
            &self.runsc.display().to_string(),
            "--runtime-flag",
            "host-uds=all",
            "--runtime-flag",
            "ignore-cgroups",
            "--runtime-flag",
            reseau,
        ]
        .map(String::from)
        .to_vec()
    }

    /// La même commande, dans un groupe qui a ces limites.
    pub(crate) fn limiter(&self, commande: AcpCommand, options: &RunOptions) -> AcpCommand {
        let mut limites = Vec::new();
        if let Some(n) = options.cpus.as_ref().and_then(|c| c.parse::<f64>().ok()) {
            limites.push(format!("CPUQuota={}%", (n * 100.0).round()));
        }
        if let Some(m) = &options.memory {
            // Autant d'échange que de mémoire, comme Podman ; systemd n'écrit
            // ses unités qu'en majuscules.
            let m = m.to_uppercase();
            limites.extend([format!("MemoryMax={m}"), format!("MemorySwapMax={m}")]);
        }
        if limites.is_empty() {
            return commande;
        }
        let avant = ["--user", "--scope", "--quiet", "--collect"].map(String::from);
        let mut args: Vec<String> = avant.to_vec();
        args.extend(limites.into_iter().flat_map(|l| ["-p".into(), l]));
        args.push("--".into());
        args.push(commande.program.display().to_string());
        args.extend(commande.args);
        AcpCommand {
            program: self.systemd_run.clone(),
            args,
            env: commande.env,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::{Dedans, NetworkPlan, Run, run_program};
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    fn podman() -> Runtime {
        Runtime::new(RuntimeKind::Podman, "/x/podman".into())
    }

    fn avec(noms: &[&str]) -> (tempfile::TempDir, Vec<PathBuf>) {
        let d = tempfile::tempdir().unwrap();
        for nom in noms {
            let f = d.path().join(nom);
            std::fs::write(&f, "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let dossiers = vec![d.path().to_path_buf()];
        (d, dossiers)
    }

    #[test]
    fn rien_ne_part_sans_elle() {
        let (_d, tout) = avec(&["runsc", "systemd-run"]);
        assert!(dresser(podman(), &tout).unwrap().barriere.is_some());
        let docker = Runtime::new(RuntimeKind::Docker, "/x/docker".into());
        let dedans = Runtime {
            dedans: Some(Dedans {
                conteneur: "c".into(),
                entree: vec![],
            }),
            ..podman()
        };
        for moteur in [docker, dedans] {
            let non = dresser(moteur, &tout).unwrap_err();
            assert!(non.contains("demande Podman"), "{non}");
        }
        let (_d, sans_gvisor) = avec(&["systemd-run"]);
        let non = dresser(podman(), &sans_gvisor).unwrap_err();
        assert!(non.contains("sudo binome barriere"), "{non}");
        let (_d, sans_systemd) = avec(&["runsc"]);
        let non = dresser(podman(), &sans_systemd).unwrap_err();
        assert!(non.contains("demande systemd"), "{non}");
    }

    fn ligne(options: &RunOptions) -> String {
        let moteur = Runtime {
            barriere: Some(Barriere {
                runsc: "/g/runsc".into(),
                systemd_run: "/s/systemd-run".into(),
            }),
            ..podman()
        };
        let run = Run {
            image: "img",
            name: "c1",
            project_dir: Path::new("/p"),
            home: Path::new("/h"),
            workdir: "/projet",
            env: vec![],
            program: ["sh", "--memory", "9g"].map(String::from).to_vec(),
        };
        let c = run_program(&moteur, run, options);
        format!("{} {}", c.program.display(), c.args.join(" "))
    }

    const GVISOR: &str = "/x/podman --cgroup-manager cgroupfs --runtime /g/runsc --runtime-flag host-uds=all --runtime-flag ignore-cgroups --runtime-flag";

    #[test]
    fn les_limites_se_posent_autour() {
        let avec = RunOptions {
            cpus: Some("1.5".into()),
            memory: Some("512m".into()),
            network: NetworkPlan::Off,
            ..Default::default()
        };
        let l = ligne(&avec);
        let debut = format!(
            "/s/systemd-run --user --scope --quiet --collect -p CPUQuota=150% -p MemoryMax=512M -p MemorySwapMax=512M -- {GVISOR}"
        );
        assert!(
            l.starts_with(&format!("{debut} network=none run --rm -i")),
            "{l}"
        );
        assert!(!l.contains("--cpus") && !l.contains("--memory 512m"), "{l}");
        assert!(l.ends_with("img sh --memory 9g"), "{l}");
        let sans = ligne(&RunOptions {
            network: NetworkPlan::Host,
            ..Default::default()
        });
        assert!(
            sans.starts_with(&format!("{GVISOR} network=host run --rm -i")),
            "{sans}"
        );
    }

    #[test]
    fn seul_un_lancement_change() {
        let (_d, tout) = avec(&["runsc", "systemd-run"]);
        let moteur = dresser(podman(), &tout).unwrap();
        let c = moteur.commande(vec!["exec".into(), "c1".into()]);
        assert_eq!(c.args, ["exec", "c1"]);
        let c = moteur
            .commande(vec!["run".into(), "img".into()])
            .args
            .join(" ");
        assert!(c.ends_with("network=none run img"), "{c}");
        assert_eq!(moteur.commande(vec![]).args, Vec::<String>::new());
    }
}
