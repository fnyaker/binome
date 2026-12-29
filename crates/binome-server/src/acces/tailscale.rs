//! Tailscale Serve : un nom et un certificat dans le réseau privé de
//! l'humain. Binome lance l'outil `tailscale` du PC quand l'humain active
//! l'accès, jamais avant, et n'utilise jamais Funnel (l'Internet public).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use binome_langue::tr;
use serde_json::Value;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

const DELAI: Duration = Duration::from_secs(20);

pub(super) fn trouver(dossiers: &[PathBuf]) -> Option<PathBuf> {
    dossiers
        .iter()
        .map(|d| d.join("tailscale"))
        .find(|p| p.is_file())
}

/// Lance l'outil : sa sortie, ou ce qu'il a dit en échouant. Il peut attendre
/// l'humain (une adresse à ouvrir pour permettre HTTPS) : après `delai`, ce
/// qu'il a écrit est rendu.
async fn lancer(outil: &Path, args: &[String], delai: Duration) -> Result<String, String> {
    let mut commande = Command::new(outil);
    commande
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut enfant = binome_agents::detect::spawn(&mut commande)
        .await
        .map_err(|e| tr!("tailscale : {e}"))?;
    let (mut o, mut e) = (enfant.stdout.take().unwrap(), enfant.stderr.take().unwrap());
    let (mut sortie, mut erreurs) = (Vec::new(), Vec::new());
    let fini = tokio::time::timeout(delai, async {
        let _ = tokio::join!(o.read_to_end(&mut sortie), e.read_to_end(&mut erreurs));
        enfant.wait().await
    })
    .await;
    let texte = |b: &[u8]| String::from_utf8_lossy(b).trim().to_string();
    if matches!(&fini, Ok(Ok(s)) if s.success()) {
        return Ok(texte(&sortie));
    }
    let dit = [texte(&erreurs), texte(&sortie)]
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    Err(match (dit.is_empty(), fini.is_ok()) {
        (false, _) => tr!("Tailscale a répondu : {dit}"),
        (true, true) => tr!("Tailscale a échoué sans rien dire.").into(),
        (true, false) => tr!("Tailscale ne répond pas.").into(),
    })
}

/// Le nom du PC dans le réseau privé (`pc.exemple.ts.net`), s'il est connecté.
pub(super) async fn nom(outil: &Path) -> Option<String> {
    let args = ["status", "--json"].map(String::from);
    let etat: Value = serde_json::from_str(&lancer(outil, &args, DELAI).await.ok()?).ok()?;
    if etat["BackendState"] != "Running" {
        return None;
    }
    let nom = etat["Self"]["DNSName"].as_str()?.trim_end_matches('.');
    (!nom.is_empty()).then(|| nom.to_string())
}

fn args_publier(port: u16) -> [String; 4] {
    [
        "serve".into(),
        "--bg".into(),
        format!("--https={port}"),
        format!("http://127.0.0.1:{port}"),
    ]
}

/// Les commandes à lancer soi-même, si Binome ne le peut pas.
pub(super) fn commandes(ports: &[u16]) -> Vec<String> {
    ports
        .iter()
        .map(|p| format!("tailscale {}", args_publier(*p).join(" ")))
        .collect()
}

/// Publie chaque port dans le réseau privé, au même numéro. Un échec retire
/// ceux déjà publiés.
pub(super) async fn publier(outil: &Path, ports: &[u16]) -> Result<(), String> {
    for (i, port) in ports.iter().enumerate() {
        if let Err(e) = lancer(outil, &args_publier(*port), DELAI).await {
            let _ = retirer(outil, &ports[..i]).await;
            return Err(e);
        }
    }
    Ok(())
}

/// Ne publie plus ces ports ; ceux d'autres programmes ne bougent pas.
pub(super) async fn retirer(outil: &Path, ports: &[u16]) -> Result<(), String> {
    let mut r = Ok(());
    for port in ports {
        let args = ["serve".into(), format!("--https={port}"), "off".into()];
        if let Err(e) = lancer(outil, &args, DELAI).await {
            r = Err(e);
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Un faux `tailscale` qui note ses arguments.
    fn outil(dir: &Path, corps: &str) -> PathBuf {
        let p = dir.join("tailscale");
        let log = dir.join("log");
        let texte = format!("#!/bin/sh\necho \"$*\" >> {}\n{corps}\n", log.display());
        std::fs::write(&p, texte).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    fn journal(dir: &Path) -> Vec<String> {
        let t = std::fs::read_to_string(dir.join("log")).unwrap_or_default();
        t.lines().map(String::from).collect()
    }

    #[tokio::test]
    async fn le_nom_vient_de_l_etat_quand_il_est_connecte() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(trouver(&[d.path().into()]), None);
        let dire = |j: &str| outil(d.path(), &format!("echo '{j}'"));
        let o = dire(r#"{"BackendState":"Running","Self":{"DNSName":"pc.x.ts.net."}}"#);
        assert_eq!(
            trouver(&["/absent".into(), d.path().into()]),
            Some(o.clone())
        );
        assert_eq!(nom(&o).await.as_deref(), Some("pc.x.ts.net"));
        assert_eq!(journal(d.path()), ["status --json"]);
        dire(r#"{"BackendState":"Stopped","Self":{"DNSName":"pc.x.ts.net."}}"#);
        assert_eq!(nom(&o).await, None);
        dire(r#"{"BackendState":"Running","Self":{"DNSName":""}}"#);
        assert_eq!(nom(&o).await, None);
        dire("pas du JSON");
        assert_eq!(nom(&o).await, None);
    }

    #[tokio::test]
    async fn les_ports_se_publient_et_un_echec_revient_en_arriere() {
        let d = tempfile::tempdir().unwrap();
        let o = outil(d.path(), "");
        publier(&o, &[7070, 7071]).await.unwrap();
        retirer(&o, &[7070]).await.unwrap();
        assert_eq!(
            journal(d.path()),
            [
                "serve --bg --https=7070 http://127.0.0.1:7070",
                "serve --bg --https=7071 http://127.0.0.1:7071",
                "serve --https=7070 off",
            ]
        );
        assert_eq!(
            commandes(&[7070]),
            ["tailscale serve --bg --https=7070 http://127.0.0.1:7070"]
        );
        std::fs::remove_file(d.path().join("log")).unwrap();
        outil(
            d.path(),
            "case \"$*\" in *--bg*7071*) echo non >&2; exit 1;; esac",
        );
        let e = publier(&o, &[7070, 7071, 7072]).await.unwrap_err();
        assert_eq!(e, "Tailscale a répondu : non");
        assert_eq!(journal(d.path()).last().unwrap(), "serve --https=7070 off");
        assert_eq!(journal(d.path()).len(), 3, "le troisième n'est pas tenté");
        // Un retrait qui échoue n'empêche pas les suivants.
        std::fs::remove_file(d.path().join("log")).unwrap();
        outil(d.path(), "case \"$*\" in *7070*) exit 1;; esac");
        let e = retirer(&o, &[7070, 7071]).await.unwrap_err();
        assert_eq!(e, "Tailscale a échoué sans rien dire.");
        assert_eq!(journal(d.path()).len(), 2);
    }

    #[tokio::test]
    async fn l_adresse_a_ouvrir_revient_a_l_humain() {
        let d = tempfile::tempdir().unwrap();
        let o = outil(d.path(), "echo https://login.exemple/x; exec sleep 30");
        let delai = Duration::from_millis(400);
        let e = lancer(&o, &[], delai).await.unwrap_err();
        assert_eq!(e, "Tailscale a répondu : https://login.exemple/x");
        let o = outil(d.path(), "exec sleep 30");
        assert_eq!(
            lancer(&o, &[], delai).await.unwrap_err(),
            "Tailscale ne répond pas."
        );
        let e = lancer(Path::new("/absent"), &[], delai).await.unwrap_err();
        assert!(e.starts_with("tailscale : "), "{e}");
    }
}
