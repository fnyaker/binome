use std::os::unix::fs::PermissionsExt;

use super::*;
use crate::Genre;

/// Un faux moteur : un fichier par conteneur qui tourne, une liste d'images par
/// endroit, et le journal de ce qu'on lui demande.
const FAUX: &str = r#"#!/bin/sh
d=$(dirname "$0")
echo "$*" >> "$d/journal"
a_l_image() { grep -qx "$2" "$d/images.$1" 2>/dev/null; }
case "$1" in
info) cat "$d/info" ;;
image) a_l_image dehors "$3" ;;
build) [ ! -e "$d/build-casse" ] || { echo "pas de place" >&2; exit 1; }
  echo "$3" >> "$d/images.dehors" ;;
save) [ ! -e "$d/save-casse" ] || { echo "disque plein" >&2; exit 1; }
  [ ! -e "$d/load-meurt" ] || exec cat /dev/zero
  echo "$2" ;;
run)
  sleep 0.05
  while [ "$1" != --name ]; do shift; done
  [ ! -e "$d/tourne.$2" ] || { echo "déjà là" >&2; exit 125; }
  touch "$d/tourne.$2" ;;
rm) rm -f "$d/tourne.$3" ;;
stop) rm -f "$d/tourne.$4" ;;
exec)
  case "$4" in geler|degeler)
    [ ! -e "$d/gel-casse" ] || { echo "rien ne se fige" >&2; exit 1; }; exit ;;
  esac
  [ -e "$d/tourne.$3" ] || exit 125
  shift 5
  case "$1 $2" in
  "podman image") a_l_image reserve "$4" ;;
  "podman load")
    [ ! -e "$d/load-meurt" ] || { echo "illisible" >&2; exit 1; }
    # Tout est lu, même perdu : sinon « save » meurt parfois en écrivant.
    lu=$(cat); [ -e "$d/load-perd" ] || echo "$lu" >> "$d/images.reserve" ;;
  "podman volume") [ ! -e "$d/dedans-casse" ] || { echo "rien ne va" >&2; exit 1; } ;;
  esac ;;
esac
"#;

const SANS_ADMIN: &str = r#"{"version":{"Version":"5.4.2"},"host":{"cgroupVersion":"v2","cgroupManager":"systemd","cgroupControllers":["cpu","memory"],"security":{"rootless":true},"idMappings":{"uidmap":[{"size":1},{"size":65536}],"gidmap":[{"size":1},{"size":65536}]}}}"#;

struct Essai {
    d: TempDir,
    moteur: Moteur,
    maitres: Arc<Maitres>,
}

impl Essai {
    fn nouveau(delai: Duration) -> Self {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("podman");
        std::fs::write(&path, FAUX).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(d.path().join("info"), SANS_ADMIN).unwrap();
        let porte: Porte = Box::new(|dossier| {
            std::fs::write(dossier.join("proxy.sock"), "")?;
            Ok(Box::new(()))
        });
        Essai {
            moteur: Moteur::new(Genre::Podman, path),
            maitres: Maitres::new(porte, "reserve", delai),
            d,
        }
    }

    fn poser(&self, nom: &str) {
        std::fs::write(self.d.path().join(nom), "").unwrap();
    }

    fn tourne(&self, nom: &str) -> bool {
        self.d.path().join(format!("tourne.{nom}")).exists()
    }

    fn journal(&self) -> Vec<String> {
        let lu = std::fs::read_to_string(self.d.path().join("journal")).unwrap_or_default();
        lu.lines().map(String::from).collect()
    }

    fn nombre(&self, debut: &str) -> usize {
        let journal = self.journal();
        journal.iter().filter(|l| l.starts_with(debut)).count()
    }

    async fn ouvrir(&self, dossiers: &[&str]) -> Result<Bail, String> {
        self.maitres
            .ouvrir(&self.moteur, demande(dossiers), |_| {})
            .await
    }

    async fn attendre_ferme(&self) {
        for _ in 0..200 {
            if !self.tourne("binome-maitre-p1") {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("toujours ouvert");
    }
}

fn demande(dossiers: &[&str]) -> Ouverture {
    let confie = |nom: &&str| Confie {
        hote: format!("/ici/{nom}").into(),
        nom: nom.to_string(),
        ecriture: *nom != "docs",
    };
    Ouverture {
        id: "p1".into(),
        dossier: "/ici/projet".into(),
        dossiers: dossiers.iter().map(confie).collect(),
    }
}

const COURT: Duration = Duration::from_millis(150);
const LONG: Duration = Duration::from_secs(3600);

#[tokio::test]
async fn it_opens_once_and_closes_after_the_last_use() {
    let e = Essai::nouveau(COURT);
    let dits = Mutex::new(Vec::new());
    let ouvrir = || {
        e.maitres
            .ouvrir(&e.moteur, demande(&["docs", "copies"]), |t| {
                dits.lock().unwrap().push(t.to_string())
            })
    };
    let (un, deux) = tokio::join!(ouvrir(), ouvrir());
    let (un, deux) = (un.unwrap(), deux.unwrap());
    assert_eq!(dits.lock().unwrap().len(), 1, "l'image, une seule fois");
    assert_eq!((e.nombre("build"), e.nombre("run")), (1, 1));
    let run = e.journal().into_iter().find(|l| l.starts_with("run"));
    let run = run.unwrap();
    for morceau in [
        "--name binome-maitre-p1 ",
        "--network none",
        "-v /ici/projet:/projet ",
        ":/run/binome ",
        "-v binome-maitre-reserve:/var/lib/shared:ro ",
        ":/dossiers/docs:ro",
        ":/dossiers/copies",
        "BINOME_RELAIS=3128=/run/binome/maitre/proxy.sock",
    ] {
        assert!(run.contains(morceau), "{morceau} : {run}");
    }
    assert!(un.limites());
    drop(un);
    tokio::time::sleep(COURT * 3).await;
    assert!(e.tourne("binome-maitre-p1"), "l'autre s'en sert");
    drop(deux);
    assert!(e.tourne("binome-maitre-p1"), "il attend un peu");
    e.attendre_ferme().await;
    assert_eq!(e.nombre("stop -t 30 binome-maitre-p1"), 1);
    drop(e.ouvrir(&[]).await.unwrap());
    assert_eq!((e.nombre("build"), e.nombre("run")), (1, 2));
}

/// Le projet est supprimé : son conteneur et son volume aussi, et rien n'est
/// cru encore ouvert.
#[tokio::test]
async fn an_erased_project_starts_afresh() {
    let e = Essai::nouveau(LONG);
    drop(e.ouvrir(&[]).await.unwrap());
    let moteurs = std::slice::from_ref(&e.moteur);
    e.maitres.effacer(moteurs, "p1").await;
    assert!(!e.tourne("binome-maitre-p1"));
    assert_eq!(e.nombre("volume rm binome-maitre-p1"), 1);
    drop(e.ouvrir(&[]).await.unwrap());
    assert_eq!(e.nombre("run"), 2);
}

#[tokio::test]
async fn new_folders_reopen_it_unless_it_is_in_use() {
    let e = Essai::nouveau(LONG);
    let bail = e.ouvrir(&["docs", "copies"]).await.unwrap();
    // Moins de dossiers : il les a déjà.
    drop(e.ouvrir(&["copies"]).await.unwrap());
    let refus = e.ouvrir(&["docs", "neuf"]).await.err().unwrap();
    assert!(refus.contains("arrête ce qui y tourne"), "{refus}");
    let mut deplace = demande(&["docs"]);
    deplace.dossier = "/ailleurs".into();
    let refus = e.maitres.ouvrir(&e.moteur, deplace, |_| {}).await;
    assert!(refus.is_err());
    drop(bail);
    let bail = e.ouvrir(&["docs", "neuf"]).await.unwrap();
    assert_eq!((e.nombre("run"), e.nombre("stop")), (2, 1));
    // Retiré de dehors (arrêt d'urgence) : il se rouvre, même s'il servait.
    std::fs::remove_file(e.d.path().join("tourne.binome-maitre-p1")).unwrap();
    let encore = e.ouvrir(&["docs"]).await.unwrap();
    assert_eq!((e.nombre("run"), e.nombre("stop")), (3, 1));
    drop((bail, encore));
    e.maitres.fermer_tout().await;
    assert!(!e.tourne("binome-maitre-p1"));
}

#[tokio::test]
async fn an_abandoned_opening_closes_too() {
    let e = Essai::nouveau(COURT);
    drop(e.ouvrir(&[]).await.unwrap());
    e.attendre_ferme().await;
    // Le `run` du faux moteur dure 50 ms.
    let presse = tokio::time::timeout(Duration::from_millis(30), e.ouvrir(&[])).await;
    assert!(presse.is_err());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(e.nombre("run"), 2);
    e.attendre_ferme().await;
}

#[tokio::test]
async fn what_fails_is_said_and_leaves_nothing() {
    let e = Essai::nouveau(LONG);
    std::fs::write(e.d.path().join("info"), "?").unwrap();
    assert!(e.ouvrir(&[]).await.err().unwrap().contains("illisible"));
    std::fs::write(e.d.path().join("info"), SANS_ADMIN).unwrap();
    e.poser("build-casse");
    let dit = e.ouvrir(&[]).await.err().unwrap();
    assert!(dit.ends_with("pas de place"), "{dit}");
    std::fs::remove_file(e.d.path().join("build-casse")).unwrap();
    e.poser("dedans-casse");
    let dit = e.ouvrir(&[]).await.err().unwrap();
    assert_eq!(dit, "Conteneur du projet : rien ne va");
    assert!(!e.tourne("binome-maitre-p1"));
    std::fs::remove_file(e.d.path().join("dedans-casse")).unwrap();
    let dit = e.ouvrir(&["a b"]).await;
    assert!(dit.is_ok(), "le nom d'un montage est vérifié ailleurs");
    let mut relatif = demande(&[]);
    relatif.id = "p2".into();
    relatif.dossier = "ici".into();
    let dit = e.maitres.ouvrir(&e.moteur, relatif, |_| {}).await;
    assert!(dit.err().unwrap().contains("ne peut pas être monté"));
}

/// Sans session systemd, Podman ne sait pas limiter un sous-conteneur.
#[tokio::test]
async fn it_says_whether_the_machine_can_limit() {
    for (gestion, limites) in [("systemd", true), ("cgroupfs", false)] {
        let e = Essai::nouveau(LONG);
        let info = SANS_ADMIN.replace("systemd", gestion);
        std::fs::write(e.d.path().join("info"), info).unwrap();
        assert_eq!(e.ouvrir(&[]).await.unwrap().limites(), limites);
    }
}

#[tokio::test]
async fn its_programs_freeze_only_while_it_is_open() {
    let e = Essai::nouveau(Duration::from_millis(1));
    let geler = async |figes| e.maitres.geler(&e.moteur, "p1", figes).await;
    assert_eq!(geler(true).await, Ok(()));
    assert_eq!(e.nombre("exec binome-maitre-p1"), 0);
    let bail = e.ouvrir(&[]).await.unwrap();
    assert_eq!(geler(true).await, Ok(()));
    assert_eq!(e.nombre("exec binome-maitre-p1 binome-maitre geler"), 1);
    e.poser("gel-casse");
    let dit = geler(false).await.unwrap_err();
    assert!(dit.contains("rien ne se fige"), "{dit}");
    assert_eq!(e.nombre("exec binome-maitre-p1 binome-maitre degeler"), 1);
    drop(bail);
    e.attendre_ferme().await;
}

#[tokio::test]
async fn an_image_comes_through_the_shared_store() {
    let e = Essai::nouveau(LONG);
    let bail = e.ouvrir(&[]).await.unwrap();
    let dits = Mutex::new(0);
    bail.apporter("img:1", |_| *dits.lock().unwrap() += 1)
        .await
        .unwrap();
    bail.apporter("img:1", |_| *dits.lock().unwrap() += 1)
        .await
        .unwrap();
    assert_eq!(*dits.lock().unwrap(), 1);
    assert_eq!(e.nombre("save img:1"), 1);
    assert!(!e.tourne("binome-maitre-reserve"), "fermée tout de suite");
    let run = e
        .journal()
        .into_iter()
        .find(|l| l.contains("maitre-reserve:/var/lib/containers"));
    assert!(!run.unwrap().contains("/var/lib/shared"));
    e.poser("save-casse");
    let dit = bail.apporter("img:2", |_| {}).await.unwrap_err();
    assert_eq!(dit, "Copie de l'image img:2 : disque plein");
    std::fs::remove_file(e.d.path().join("save-casse")).unwrap();
    e.poser("load-perd");
    let dit = bail.apporter("img:2", |_| {}).await.unwrap_err();
    assert!(dit.contains("n'est pas arrivée"), "{dit}");
}

/// Celle qui lit s'arrête : celle qui écrit ne reste pas bloquée.
#[tokio::test]
async fn a_copy_ends_with_its_reader() {
    let e = Essai::nouveau(LONG);
    let bail = e.ouvrir(&[]).await.unwrap();
    e.poser("load-meurt");
    let copie = bail.apporter("img:1", |_| {});
    let dit = tokio::time::timeout(Duration::from_secs(20), copie).await;
    let dit = dit.expect("la copie ne finit pas").unwrap_err();
    assert_eq!(dit, "Copie de l'image img:1 : illisible");
}

#[tokio::test]
async fn a_folder_of_the_machine_has_its_place_inside() {
    let e = Essai::nouveau(LONG);
    let mut d = demande(&["copies"]);
    d.dossiers.push(Confie {
        hote: "/ici/projet/donnees".into(),
        nom: "donnees".into(),
        ecriture: true,
    });
    let bail = e.maitres.ouvrir(&e.moteur, d, |_| {}).await.unwrap();
    let ou = |c: &str| bail.source(Path::new(c));
    assert_eq!(ou("/ici/projet"), Some(Source::Projet));
    assert_eq!(
        ou("/ici/projet/web/src"),
        Some(Source::PartieDuProjet("web/src".into()))
    );
    assert_eq!(ou("/ici/copies"), Some(Source::Dossier("copies".into())));
    assert_eq!(
        ou("/ici/copies/a1"),
        Some(Source::Dossier("copies/a1".into()))
    );
    assert_eq!(
        ou("/ici/projet/donnees"),
        Some(Source::Dossier("donnees".into()))
    );
    assert_eq!((ou("/ici"), ou("/ici/projet2")), (None, None));
    let sockets = bail.dossier_de_sockets().unwrap();
    let nom = sockets.path().file_name().unwrap().to_str().unwrap();
    assert_eq!(
        ou(sockets.path().to_str().unwrap()),
        Some(Source::Sockets(nom.into()))
    );
    let droits = std::fs::metadata(sockets.path()).unwrap().permissions();
    assert_eq!(droits.mode() & 0o777, 0o700);

    let depart = bail
        .lancer(&SousConteneur::nouveau("web", "img:1"))
        .unwrap();
    assert_eq!(depart.commande.program, e.moteur.path);
    let avant = "exec -i binome-maitre-p1 binome-maitre dedans podman";
    assert_eq!(
        depart.commande.args.join(" "),
        format!("{avant} run --init --name web -i --rm --network none img:1")
    );
    assert_eq!(depart.retirer.args.join(" "), format!("{avant} rm -f web"));

    let mut sous = SousConteneur::nouveau("web", "img:1");
    sous.env = vec!["CLE".into()];
    let secrets = BTreeMap::from([("CLE".to_string(), "motus".to_string())]);
    let depart = bail.lancer_avec(&sous, &secrets).unwrap();
    let valeur = ("BINOME_SECRET_CLE".to_string(), "motus".to_string());
    assert_eq!(depart.commande.env, [valeur]);
    assert_eq!(depart.retirer.args.join(" "), format!("{avant} rm -f web"));
    assert!(bail.lancer(&SousConteneur::nouveau("-x", "img:1")).is_err());
}
