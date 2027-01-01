//! Le navigateur des agents quand la machine de Binome n'en a pas (voir
//! `docs/navigateur.md` § 6) : un Chromium dans son conteneur, sans réseau,
//! que le moteur pilote par l'entrée et la sortie de la commande.

use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::time::Instant;

use crate::acp::AcpCommand;
use crate::container::{self, NetworkPlan, RELAY, RunOptions, Runtime, SOCKET_MOUNT, fnv1a};

/// Le profil de Chromium dans le conteneur : il part avec lui.
pub const PROFIL: &str = "/tmp/profil";
const NOM: &str = "navigateur";
/// Chromium et ses polices pèsent près de 500 Mo à télécharger.
const DELAI: Duration = Duration::from_secs(1_800);
/// Un navigateur plus vieux a des failles connues : il se refait.
const VIEILLE: time::Duration = time::Duration::days(30);
/// Sans Internet, la refaire échoue : on n'insiste pas.
const REESSAI: Duration = Duration::from_secs(86_400);

/// Le `Containerfile` : Chromium, des polices, et le relais du réseau.
fn containerfile() -> String {
    format!(
        "FROM docker.io/library/node:22-bookworm-slim\n\
         RUN apt-get update \\\n \
         && apt-get install -y --no-install-recommends chromium fonts-liberation2 fonts-dejavu-core fonts-noto-core fonts-noto-cjk fonts-noto-color-emoji \\\n \
         && rm -rf /var/lib/apt/lists/*\n\
         COPY binome-relais.js /usr/local/bin/binome-relais\n\
         RUN chmod +x /usr/local/bin/binome-relais\n\
         LABEL fr.binome.relais={:016x}\n",
        fnv1a(RELAY.as_bytes())
    )
}

/// Le nom de l'image.
pub fn tag() -> String {
    container::tag_of(NOM, &containerfile())
}

/// L'image, construite si elle manque.
pub async fn ensure_image(runtime: &Runtime, progress: impl Fn(&str)) -> Result<String, String> {
    container::ensure_image_within(runtime, NOM, &containerfile(), progress, DELAI).await
}

/// Une image faite à cette date est-elle à refaire ?
fn vieille(date: &str, maintenant: OffsetDateTime) -> bool {
    let date = date.trim().trim_matches('"');
    OffsetDateTime::parse(date, &Rfc3339).is_ok_and(|d| maintenant - d > VIEILLE)
}

/// Le dernier essai est-il trop récent pour en refaire un ?
fn trop_tot(depuis: Duration) -> bool {
    depuis < REESSAI
}

/// Refait l'image si elle est vieille. L'ancienne sert en attendant, et reste
/// si la neuve ne se construit pas.
pub async fn rafraichir(runtime: &Runtime) {
    static ESSAI: Mutex<Option<Instant>> = Mutex::new(None);
    let image = tag();
    let voir = async |modele: &str| {
        let args = ["image", "inspect", "--format", modele, &image].map(String::from);
        container::engine_output(&runtime.commande(args.to_vec())).await
    };
    let Ok(date) = voir("{{json .Created}}").await else {
        return;
    };
    if !vieille(&date, OffsetDateTime::now_utc()) {
        return;
    }
    {
        let mut essai = ESSAI.lock().unwrap();
        if essai.is_some_and(|e| trop_tot(e.elapsed())) {
            return;
        }
        *essai = Some(Instant::now());
    }
    let ancienne = voir("{{.Id}}").await;
    if let Err(e) = container::rebuild_image(runtime, &image, &containerfile(), DELAI).await {
        tracing::warn!("le navigateur des agents n'a pas pu se mettre à jour : {e}");
        return;
    }
    // Un navigateur ouvert s'en sert peut-être encore : elle reste alors.
    if let Ok(id) = ancienne {
        let args = ["image", "rm", id.trim()].map(String::from);
        let _ = container::engine_output(&runtime.commande(args.to_vec())).await;
    }
}

/// `<moteur> run …` : lance `script` (en shell) avec Chromium et ses `options`
/// pour arguments. Le conteneur n'a ni droits, ni rien du PC que les sockets
/// du moteur : le proxy qui filtre, et les ports du PC qu'on lui relaie.
/// `utilisateur` : voir [`container::utilisateur`].
pub fn command(
    runtime: &Runtime,
    image: &str,
    name: &str,
    utilisateur: Option<String>,
    script: &str,
    options_chromium: Vec<String>,
    options: &RunOptions,
) -> AcpCommand {
    let mut args = container::isole(runtime, name, options);
    args.insert(1, "-i".into());
    if let Some(u) = utilisateur {
        args.extend(["--user".into(), u]);
    }
    if let NetworkPlan::Filtered { dir, relays } = &options.network {
        args.extend(["-v".into(), format!("{}:{SOCKET_MOUNT}", dir.display())]);
        let table = container::proxy_env(relays).pop();
        args.extend(table.into_iter().flat_map(|t| ["-e".into(), t]));
    }
    args.extend(["-w", "/tmp", "-e", "HOME=/tmp", image].map(String::from));
    args.extend(["binome-relais", "sh", "-c", script, "chromium"].map(String::from));
    // Chromium n'a pas ici les droits que demande son bac à sable : le
    // conteneur, qui ne sert qu'à lui, en tient lieu.
    args.extend(["--no-sandbox", "--disable-dev-shm-usage"].map(String::from));
    args.extend(options_chromium);
    container::lancement(runtime, args, options)
}

/// Le dossier des sockets et les ports relayés, en options de lancement.
pub fn reseau(dir: &Path, relays: &[u16]) -> NetworkPlan {
    NetworkPlan::Filtered {
        dir: dir.to_path_buf(),
        relays: relays.to_vec(),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::container::RuntimeKind;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn the_browser_only_has_the_sockets_of_the_engine() {
        let moteur = Runtime::new(RuntimeKind::Docker, "/x/docker".into());
        let options = RunOptions {
            project: "p".into(),
            memory: Some("2g".into()),
            network: reseau(Path::new("/s"), &[7070]),
            ..Default::default()
        };
        let ligne = |u: Option<String>| {
            let o = vec!["--headless".to_string(), "about:blank".into()];
            command(&moteur, "img", "n", u, "S", o, &options)
                .args
                .join(" ")
        };
        let debut = "run -i --rm --init --name n --label fr.binome.projet=p --network none \
             --security-opt label=disable --security-opt no-new-privileges --cap-drop ALL \
             --read-only --tmpfs /tmp --memory 2g";
        let fin = "-v /s:/run/binome -e BINOME_RELAIS=3128=/run/binome/proxy.sock,7070=/run/binome/p7070.sock \
             -w /tmp -e HOME=/tmp img binome-relais sh -c S chromium \
             --no-sandbox --disable-dev-shm-usage --headless about:blank";
        assert_eq!(ligne(None), format!("{debut} {fin}"));
        assert_eq!(
            ligne(Some("5:6".into())),
            format!("{debut} --user 5:6 {fin}")
        );
    }

    #[test]
    fn an_image_is_old_after_a_month() {
        let le = |t: &str| OffsetDateTime::parse(t, &Rfc3339).unwrap();
        let maintenant = le("2027-01-31T00:00:00Z");
        assert!(!vieille("\"2027-01-01T00:00:00Z\"\n", maintenant));
        assert!(vieille("\"2026-12-31T23:59:59.5Z\"\n", maintenant));
        // Un moteur qui le dit autrement : on ne refait pas à chaque fois.
        assert!(!vieille("2020-01-01 00:00:00 +0000 UTC", maintenant));
        assert!(!vieille("", maintenant));
    }

    #[test]
    fn a_rebuild_is_tried_again_after_a_day() {
        assert!(trop_tot(
            Duration::from_secs(86_400) - Duration::from_nanos(1)
        ));
        assert!(!trop_tot(Duration::from_secs(86_400)));
    }

    /// Un moteur dont l'image a l'âge écrit dans `date`.
    #[tokio::test]
    async fn an_old_image_is_rebuilt_once_and_the_old_one_leaves() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("podman");
        let script = r#"#!/bin/sh
d=$(dirname "$0")
case "$1 $2 $4" in
  "image inspect {{json .Created}}") cat "$d/date" ;;
  "image inspect {{.Id}}") echo sha256:vieille ;;
  *) echo "$*" >> "$d/log"; [ "$1" != build ] || [ ! -e "$d/casse" ] ;;
esac
"#;
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let moteur = Runtime::new(RuntimeKind::Podman, path);
        let log = || std::fs::read_to_string(d.path().join("log")).unwrap_or_default();
        // Pas d'image, puis une neuve : rien à faire.
        rafraichir(&moteur).await;
        let neuve = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
        std::fs::write(d.path().join("date"), format!("\"{neuve}\"")).unwrap();
        rafraichir(&moteur).await;
        assert_eq!(log(), "");
        std::fs::write(d.path().join("date"), "\"2020-01-01T00:00:00Z\"").unwrap();
        rafraichir(&moteur).await;
        let faits = log();
        let debut = format!("build --pull --no-cache -t {} -f ", tag());
        assert!(faits.starts_with(&debut), "{faits}");
        assert!(faits.ends_with("\nimage rm sha256:vieille\n"), "{faits}");
        // Le même jour, elle ne se refait pas une seconde fois.
        rafraichir(&moteur).await;
        assert_eq!(log(), faits);
        assert_eq!(ensure_image(&moteur, |_| ()).await, Ok(tag()));
    }

    #[test]
    fn the_image_has_a_browser_its_fonts_and_the_relay() {
        let t = containerfile();
        for voulu in [
            " chromium ",
            "fonts-noto-cjk",
            "fonts-noto-color-emoji",
            "COPY binome-relais.js ",
            "LABEL fr.binome.relais=",
        ] {
            assert!(t.contains(voulu), "{voulu}");
        }
        assert!(tag().starts_with("binome-navigateur:"));
        assert!(crate::images::nom_court(&tag()).is_some());
    }
}
