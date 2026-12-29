//! `binome connecter --installer` : garde ce PC relié sans terminal ouvert, par
//! un service de la session (`docs/connecteur.md`). Rien n'y demande d'être
//! administrateur, sauf installer Podman s'il manque.

use std::io::{BufRead, ErrorKind};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, bail};
use binome_agents::container::{RuntimeChoice, find_runtimes, pick};
use binome_agents::detect::{find_command, search_dirs};
use binome_langue::{dire, texte, tr};
use binome_maitre::machine;

use crate::scripts::DEPENDANCES;

const NOM: &str = "binome-connecteur";
const UNITE: &str = include_str!("../../../../installation/binome-connecteur.service");
/// Le nom que lui donne la commande des Réglages.
const TELECHARGE: &str = "binome-pc";
/// Un programme qui ne convient pas tombe tout de suite.
const TENIR: Duration = Duration::from_secs(3);
const SANS_SESSION: &str = texte!(
    "Ta session n'est pas tenue par systemd : Binome ne peut pas s'y relancer seul. Lance cette commande depuis ta session, sans sudo ; sinon, « binome connecter » relie ce PC tant qu'elle tourne."
);

/// Ce qu'il manque à ce PC pour lancer des conteneurs sans administrateur.
fn manques(dossiers: &[PathBuf]) -> Vec<&'static str> {
    let absent = |nom: &&str| find_command(nom, dossiers).is_none();
    if absent(&"podman") && !absent(&"docker") {
        return vec![];
    }
    // Podman crée ses conteneurs avec les deux premiers, et leur réseau avec
    // le dernier.
    let voulus = ["podman", "newuidmap", "newgidmap", "pasta"];
    voulus.into_iter().filter(absent).collect()
}

/// Propose d'installer ce qui manque. `reponse` : le clavier.
fn completer(
    manques: &[&str],
    dossiers: &[PathBuf],
    reponse: &mut dyn BufRead,
) -> anyhow::Result<()> {
    let dossier = tempfile::tempdir().context("dossier temporaire")?;
    let script = dossier.path().join("dependances.sh");
    std::fs::write(&script, DEPENDANCES)?;
    println!(
        "{}",
        tr!("Il manque à ce PC : {}. À lancer :", manques.join(", "))
    );
    let montre = Command::new("bash")
        .arg(&script)
        .args(["--essai", "--pc"])
        .status()
        .context(tr!("bash introuvable"))?;
    if montre.success() {
        println!("{}", tr!("Le faire maintenant, avec sudo ? Tape « oui » :"));
        let mut dit = String::new();
        reponse.read_line(&mut dit)?;
        if matches!(
            dit.trim().to_lowercase().as_str(),
            "o" | "oui" | "y" | "yes"
        ) {
            let sudo = find_command("sudo", dossiers).context(tr!("sudo introuvable"))?;
            let fait = Command::new(&sudo)
                .arg("bash")
                .arg(&script)
                .arg("--pc")
                .status()
                .with_context(|| sudo.display().to_string())?;
            if fait.success() {
                return Ok(());
            }
        }
    }
    bail!(
        "{}",
        tr!("Installe ce qui manque, puis relance. Rien d'autre n'a été changé.")
    )
}

/// Rend la main quand rien ne manque dans `dossiers`.
fn pourvoir(dossiers: &[PathBuf], reponse: &mut dyn BufRead) -> anyhow::Result<()> {
    let absents = manques(dossiers);
    if absents.is_empty() {
        return Ok(());
    }
    completer(&absents, dossiers, reponse)?;
    let absents = manques(dossiers);
    if !absents.is_empty() {
        bail!("{}", tr!("Il manque toujours : {}.", absents.join(", ")));
    }
    Ok(())
}

/// Refuse, avant tout changement, un PC où ça ne marcherait pas.
pub fn verifier(reponse: &mut dyn BufRead) -> anyhow::Result<()> {
    if !cfg!(target_os = "linux") {
        bail!(
            "{}",
            tr!("--installer ne marche que sous Linux : lance « binome connecter », sans lui.")
        );
    }
    if systemctl(&["show-environment"]).is_err() {
        bail!(dire(SANS_SESSION));
    }
    pourvoir(&search_dirs(), reponse)?;
    let moteur = pick(&find_runtimes(&search_dirs()), RuntimeChoice::Auto);
    let moteur = moteur
        .ok()
        .flatten()
        .context(tr!("aucun moteur de conteneurs"))?;
    let question = machine::demander(&moteur);
    let dit = Command::new(&question.program)
        .args(&question.args)
        .output()
        .with_context(|| question.program.display().to_string())?;
    let reponse = String::from_utf8_lossy(&dit.stdout);
    match machine::lire(moteur.kind, &reponse) {
        Ok(_) => Ok(()),
        Err(machine::Refus::Illisible) => bail!(
            "{}",
            tr!(
                "Le moteur de conteneurs ne répond pas : {}",
                String::from_utf8_lossy(&dit.stderr).trim()
            )
        ),
        Err(e @ machine::Refus::TropVieux { .. }) => bail!(
            "{}",
            tr!(
                "{e} Mets la distribution à jour : Debian 13, Ubuntu 25.04, Fedora 41 ou plus récent."
            )
        ),
        Err(e) => bail!(e),
    }
}

/// `systemctl --user`, pour la session de l'humain : ce qu'il a écrit.
fn systemctl(mots: &[&str]) -> anyhow::Result<String> {
    let fait = Command::new("systemctl")
        .arg("--user")
        .args(mots)
        .output()
        .context(tr!("systemctl introuvable"))?;
    if !fait.status.success() {
        bail!(
            "{}",
            tr!(
                "« systemctl --user {} » a échoué : {}",
                mots.join(" "),
                String::from_utf8_lossy(&fait.stderr).trim()
            )
        );
    }
    Ok(String::from_utf8_lossy(&fait.stdout).trim().into())
}

/// Efface ce fichier ou ce dossier, s'il est là.
fn effacer(chemin: &Path) -> anyhow::Result<()> {
    let fait = match std::fs::symlink_metadata(chemin) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(chemin),
        Ok(_) => std::fs::remove_file(chemin),
        Err(e) => Err(e),
    };
    match fait {
        Err(e) if e.kind() != ErrorKind::NotFound => {
            Err(e).with_context(|| tr!("{} impossible à effacer", chemin.display()))
        }
        _ => Ok(()),
    }
}

/// Un programme ou un service, remplacé d'un coup.
fn poser(contenu: &[u8], ou: &Path, mode: u32) -> anyhow::Result<()> {
    let ecrire = || {
        let parent = ou.parent().unwrap_or(Path::new("/"));
        std::fs::create_dir_all(parent)?;
        let f = tempfile::NamedTempFile::new_in(parent)?;
        std::fs::write(f.path(), contenu)?;
        std::fs::set_permissions(f.path(), std::fs::Permissions::from_mode(mode))?;
        f.persist(ou)?;
        std::io::Result::Ok(())
    };
    ecrire().with_context(|| tr!("{} impossible à écrire", ou.display()))
}

/// Le service de ce PC, posé ou non.
pub struct Service {
    dossier: PathBuf,
    unite: PathBuf,
    lien: PathBuf,
}

impl Service {
    /// `dossier` : `~/Binome/connecteur`.
    pub fn nouveau(maison: &Path, dossier: &Path) -> Self {
        Self {
            dossier: dossier.into(),
            unite: maison.join(format!(".config/systemd/user/{NOM}.service")),
            lien: maison.join(".local/bin/binome"),
        }
    }

    fn programme(&self) -> PathBuf {
        self.dossier.join("binome")
    }

    /// L'arrête le temps d'une inscription ; `true` : il tournait.
    pub fn suspendre(&self) -> anyhow::Result<bool> {
        let tournait = systemctl(&["is-active", NOM]).is_ok();
        if tournait {
            systemctl(&["stop", NOM])?;
        }
        Ok(tournait)
    }

    pub fn reprendre(&self) -> anyhow::Result<()> {
        systemctl(&["start", NOM]).map(drop)
    }

    /// Il tourne, et tourne encore un peu après.
    fn tient(&self) -> bool {
        let numero = || systemctl(&["show", "-p", "MainPID", "--value", NOM]).ok();
        // Les pannes d'avant ne comptent plus contre lui.
        let _ = systemctl(&["reset-failed", NOM]);
        if systemctl(&["daemon-reload"])
            .and_then(|_| systemctl(&["restart", NOM]))
            .is_err()
        {
            return false;
        }
        let debut = numero();
        std::thread::sleep(TENIR);
        systemctl(&["is-active", NOM]).is_ok() && numero() == debut
    }

    /// Pose ce programme et son service, et le démarre. L'ancien revient si le
    /// nouveau ne tient pas.
    pub fn installer(&self) -> anyhow::Result<()> {
        let ici = std::env::current_exe().context(tr!("chemin de binome introuvable"))?;
        let neuf = std::fs::read(&ici).with_context(|| ici.display().to_string())?;
        let avant = std::fs::read(self.programme())
            .and_then(|p| Ok((p, std::fs::read(&self.unite)?)))
            .ok();
        let changer = |programme: &[u8], unite: &[u8]| {
            poser(programme, &self.programme(), 0o700)?;
            poser(unite, &self.unite, 0o644)?;
            anyhow::Ok(self.tient())
        };
        if !changer(&neuf, UNITE.as_bytes())? {
            let journal = tr!("Pour comprendre : journalctl --user -u {NOM} -n 50");
            let Some((programme, unite)) = avant else {
                systemctl(&["stop", NOM])?;
                bail!(
                    "{}",
                    tr!("Le service ne démarre pas ; il est arrêté. {journal}")
                );
            };
            if changer(&programme, &unite)? {
                bail!(
                    "{}",
                    tr!(
                        "La nouvelle version ne démarre pas : l'ancienne est revenue, et ce PC est relié. {journal}"
                    )
                );
            }
            bail!(
                "{}",
                tr!("La nouvelle version ne démarre pas, et l'ancienne non plus. {journal}")
            );
        }
        systemctl(&["enable", NOM])?;
        // Une commande à l'humain, s'il n'a pas déjà la sienne.
        if std::fs::symlink_metadata(&self.lien).is_err()
            && let Some(parent) = self.lien.parent()
        {
            let _ = std::fs::create_dir_all(parent);
            let _ = symlink(self.programme(), &self.lien);
        }
        if ici.file_name().is_some_and(|n| n == TELECHARGE) {
            let _ = std::fs::remove_file(&ici);
        }
        let programme = self.programme();
        let p = programme.display();
        println!(
            "{}",
            tr!(
                "Ce PC est relié, et le sera à chaque ouverture de ta session. Tu peux fermer ce terminal.\n  Avant de l'éteindre, au besoin : {p} connecter --eteindre\n  Pour tout défaire : {p} connecter --retirer"
            )
        );
        Ok(())
    }

    /// Défait tout, sauf les copies des projets : du travail peut n'être pas
    /// encore parti au serveur.
    pub fn retirer(&self) -> anyhow::Result<()> {
        if self.unite.exists() {
            systemctl(&["disable", "--now", NOM])?;
            effacer(&self.unite)?;
            systemctl(&["daemon-reload"])?;
        }
        if std::fs::read_link(&self.lien).is_ok_and(|vers| vers == self.programme()) {
            effacer(&self.lien)?;
        }
        // La clé de ce PC, ses choix, et la connexion des harness.
        for nom in [
            "binome",
            "machine.json",
            "nouvelle.json",
            "offre.json",
            "commande.sock",
            "foyers",
        ] {
            effacer(&self.dossier.join(nom))?;
        }
        println!(
            "{}",
            tr!("Ce PC n'est plus relié. Retire-le aussi dans Binome : Réglages, « Machines ».")
        );
        let projets = self.dossier.join("projets");
        if projets.exists() {
            println!(
                "{}",
                tr!(
                    "Restent les copies des projets, à effacer si tout est bien arrivé au serveur : {}",
                    projets.display()
                )
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ce_qui_manque_se_dit() {
        let d = tempfile::tempdir().unwrap();
        let dit = || manques(&[d.path().into()]).join(" ");
        let poser = |nom| poser(b"#!/bin/sh\n", &d.path().join(nom), 0o755).unwrap();
        assert_eq!(dit(), "podman newuidmap newgidmap pasta");
        poser("docker");
        assert_eq!(dit(), "");
        // Podman passe avant Docker : c'est lui qui servira.
        poser("podman");
        poser("newuidmap");
        assert_eq!(dit(), "newgidmap pasta");
        poser("newgidmap");
        poser("pasta");
        assert_eq!(dit(), "");
    }

    /// Rien ne s'installe sans un oui, et sudo peut échouer.
    #[test]
    fn ce_qui_manque_ne_s_installe_qu_apres_un_oui() {
        let _seul = crate::PROGRAMMES.lock().unwrap_or_else(|e| e.into_inner());
        let d = tempfile::tempdir().unwrap();
        let ici = d.path();
        for nom in ["podman", "newuidmap", "newgidmap"] {
            poser(b"#!/bin/sh\n", &ici.join(nom), 0o755).unwrap();
        }
        let journal = ici.join("journal");
        let sudo = |fait: &str| {
            let script = format!(
                "#!/bin/sh\ncd {}\necho \"$*\" >> journal\n{fait}\n",
                ici.display()
            );
            poser(script.as_bytes(), &ici.join("sudo"), 0o755).unwrap();
        };
        let dire =
            |mot: &str| pourvoir(&[ici.into()], &mut mot.as_bytes()).map_err(|e| e.to_string());
        let refus = |mot: &str, voulu: &str| {
            let dit = dire(mot).unwrap_err();
            assert!(dit.contains(voulu), "{voulu} : {dit}");
        };
        sudo("exit 1");
        refus("", "Installe ce qui manque");
        refus("non\n", "Installe ce qui manque");
        assert!(!journal.exists());
        refus("Oui\n", "Installe ce qui manque");
        let lance = std::fs::read_to_string(&journal).unwrap();
        assert!(lance.starts_with("bash ") && lance.ends_with("dependances.sh --pc\n"));
        sudo("exit 0");
        refus("o\n", "Il manque toujours : pasta.");
        sudo("cp newuidmap pasta");
        assert_eq!(dire("yes\n"), Ok(()));
        // Plus rien ne manque : plus de question.
        std::fs::remove_file(&journal).unwrap();
        assert_eq!(dire(""), Ok(()));
        assert!(!journal.exists());
    }

    #[test]
    fn effacer_prend_un_fichier_un_dossier_ou_rien() {
        let d = tempfile::tempdir().unwrap();
        let (f, plein) = (d.path().join("f"), d.path().join("plein"));
        poser(b"a", &f, 0o600).unwrap();
        poser(b"a", &plein.join("x"), 0o600).unwrap();
        for ou in [&f, &plein, &f] {
            effacer(ou).unwrap();
            assert!(!ou.exists());
        }
        poser(b"a", &f, 0o600).unwrap();
        assert!(effacer(&f.join("dedans")).is_err());
    }

    /// Les chemins de l'unité sont ceux d'ici.
    #[test]
    fn le_service_lance_le_programme_pose() {
        let s = Service::nouveau(Path::new("%h"), Path::new("%h/Binome/connecteur"));
        let p = s.programme().display().to_string();
        assert!(UNITE.contains(&format!("\nExecStart={p} connecter\n")));
        assert!(UNITE.contains(&format!("\nExecStop=-{p} connecter --eteindre\n")));
        let definitif = super::super::Definitif::CODE;
        assert!(UNITE.contains(&format!("\nRestartPreventExitStatus={definitif}\n")));
    }
}
