//! Un serveur et un PC reliés pour de vrai, dans un même programme. Seul le
//! moteur de conteneurs est faux : le « conteneur » est un processus d'ici.

#[path = "../../binome-connecteur/tests/commun/surveiller.rs"]
mod surveiller;

use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use binome_agents::container::ensure_image_within;
use binome_connecteur::*;
use binome_distant::*;
use binome_maitre::gestion::{Confie, Depart, Maitres, Porte};
use binome_maitre::sous::{Montage, Source, SousConteneur, Vie};
use binome_maitre::{Genre, Moteur};
use futures_util::future::BoxFuture;
use serde_json::json;
use tempfile::TempDir;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt, duplex, empty};
use tokio::net::{UnixListener, UnixStream};
use tokio::time::timeout;

/// Le moteur du PC : il note ce qu'il reçoit, et lance « dedans » sur place.
const DEHORS: &str = r#"#!/bin/sh
d=$(dirname "$0")
echo "$* [$DOCKER_HOST]" >> "$d/journal"
case "$1" in
info) cat "$d/info" ;;
image) grep -qx "$3" "$d/images" ;;
build) echo "$3" >> "$d/images" ;;
save) echo "$2" ;;
run)
  for a in "$@"; do case "$a" in *:/run/binome) echo "${a%:/run/binome}" > "$d/sockets" ;; esac; done ;;
exec)
  shift
  while [ "$1" != binome-maitre ]; do shift; done
  case "$2" in
  geler) [ ! -e "$d/gel-casse" ] || { echo "un programme résiste" >&2; exit 1; }
    kill -STOP $(cat "$d"/dedans/pid.*); exit ;;
  degeler) kill -CONT $(cat "$d"/dedans/pid.*); exit ;;
  esac
  shift 2
  PATH="$d/dedans:$PATH" exec "$@" ;;
esac
"#;

/// Le Podman du conteneur de projet.
const DEDANS: &str = r#"#!/bin/sh
d=$(dirname "$0")
case "$1" in
image) grep -qx "$3" "$d/images" ;;
load) cat >> "$d/images" ;;
rm) while [ -e "$d/rm-lent" ]; do sleep 0.01; done
  echo "$3" >> "$d/retires"; kill -9 "$(cat "$d/pid.$3")" ;;
run)
  echo "$*" >> "$d/lances"
  shift
  while :; do case "$1" in
    --init|-i|--rm) shift ;;
    --name) nom=$2; shift 2 ;;
    -e) case "$2" in *=*) export "$2" ;; esac; shift 2 ;;
    -v) case "$2" in *:/run/binome) S=$2; S=${S#/run/binome}; S=${S%:/run/binome}
      echo "$(cat "$d/../sockets")$S" > "$d/sockets.$nom" ;; esac; shift 2 ;;
    -*) shift 2 ;;
    *) shift; break ;;
  esac; done
  echo $$ > "$d/pid.$nom"
  exec "$@" ;;
esac
"#;

/// Un Podman sans administrateur, qui sait limiter ou non.
fn info(gestion: &str) -> String {
    json!({
        "version": {"Version": "5.4.2"},
        "host": {
            "cgroupVersion": "v2", "cgroupManager": gestion,
            "cgroupControllers": ["cpu", "memory"], "security": {"rootless": true},
            "idMappings": {"uidmap": [{"size": 1}, {"size": 65536}], "gidmap": [{"size": 1}, {"size": 65536}]},
        },
    })
    .to_string()
}

struct Fil(Arc<Accueil>);

impl Route for Fil {
    fn joindre<'a>(&'a self, _: &'a Adresse) -> BoxFuture<'a, std::io::Result<Box<dyn Prise>>> {
        let (ici, la_bas) = duplex(65_536);
        let accueil = self.0.clone();
        tokio::spawn(async move { accueil.recevoir(la_bas).await.map(|_| ()) });
        Box::pin(async { Ok(Box::new(ici) as Box<dyn Prise>) })
    }
}

/// Un projet avec un dossier confié, « foyer ».
struct Prets(PathBuf);

impl Dossiers for Prets {
    fn preparer<'a>(&'a self, _: &'a Lien, _: &'a str) -> BoxFuture<'a, Result<Pret, String>> {
        let confies = vec![Confie {
            hote: self.0.join("foyer"),
            nom: "foyer".into(),
            ecriture: true,
        }];
        let projet = self.0.join("projet");
        Box::pin(async { Ok(Pret { projet, confies }) })
    }

    fn ranger(&self, projet: &str, foyer: &Foyer) -> Result<(), String> {
        match projet.starts_with('p') {
            true => std::fs::write(self.0.join("range"), format!("{projet} {foyer:?}\n")),
            false => return Err("Pas celui-là.".into()),
        }
        .map_err(|e| e.to_string())
    }
}

struct Monde {
    d: TempDir,
    pc: Connecteur,
    lien_du_pc: Lien,
    lien: Lien,
    machine: String,
    comptoir: Arc<Comptoir>,
    atelier: Arc<Atelier>,
}

/// Un projet dont le conteneur aurait un nom trop long.
const LONG: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

const PLAFOND: Limites = Limites {
    moyens: Moyens {
        coeurs: 4,
        memoire_mo: 4096,
    },
    strictes: true,
};

impl Monde {
    async fn nouveau() -> Self {
        Self::avec("systemd", PLAFOND).await
    }

    async fn avec(gestion: &str, limites: Limites) -> Self {
        surveiller::surveiller(Duration::from_secs(60));
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("dedans")).unwrap();
        for (ou, script) in [("podman", DEHORS), ("dedans/podman", DEDANS)] {
            let ou = d.path().join(ou);
            std::fs::write(&ou, script).unwrap();
            std::fs::set_permissions(ou, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::fs::write(d.path().join("info"), info(gestion)).unwrap();
        let moteur = Moteur::new(Genre::Podman, d.path().join("podman"));
        let dossiers = Prets(d.path().into());
        Self::relier(d, moteur, Box::new(dossiers), limites).await
    }

    async fn relier(
        d: TempDir,
        moteur: Moteur,
        dossiers: Box<dyn Dossiers>,
        limites: Limites,
    ) -> Self {
        let serveur = Accueil::nouveau(
            Identite::nouvelle().unwrap(),
            Registre::ouvrir(d.path().join("machines.json")).unwrap(),
            Permis::pour([SOCKET]),
            Delais::default(),
        );
        let invitation = serveur.inviter("https://a.b".parse().unwrap(), Duration::from_secs(60));
        let chemin = d.path().join("pc.json");
        let inscription = Inscription::nouvelle(invitation.unwrap(), "PC").unwrap();
        inscription.garder(&chemin).unwrap();
        let permis = ["p1", "-a", LONG].map(String::from);
        let p1 = Conditions::from([("projet".into(), permis.into())]);
        let permis = Permis {
            genres: [
                (CONTENEUR.into(), p1.clone()),
                (DOSSIER.into(), p1),
                (OFFRE.into(), Conditions::new()),
            ]
            .into(),
            debit: None,
        };
        let route = Fil(serveur.clone());
        let pc =
            Connecteur::lancer(chemin, route, limites.moyens, permis, Delais::default()).unwrap();
        let lien_du_pc = pc.relie().await.unwrap();
        let machine = serveur.machines()[0].id.clone();
        let lien = serveur.attendre(&machine).await;

        let porte: Porte = Box::new(|_| Ok(Box::new(())));
        let atelier = Atelier::nouveau(
            moteur,
            Maitres::new(porte, "reserve", Duration::from_secs(3600)),
            dossiers,
            limites,
        );
        let comptoir = Comptoir::nouveau("/binome".into(), &["passer"], &["arreter", "x"]);
        let (a, l) = (atelier.clone(), lien_du_pc.clone());
        tokio::spawn(async move {
            while let Some(e) = l.accepter().await {
                let (a, l) = (a.clone(), l.clone());
                tokio::spawn(async move { recevoir(&a, &l, e).await });
            }
        });
        let (c, l, m) = (comptoir.clone(), lien.clone(), machine.clone());
        tokio::spawn(async move {
            while let Some(e) = l.accepter().await {
                let (c, m) = (c.clone(), m.clone());
                tokio::spawn(async move { c.recevoir(&m, e).await });
            }
        });
        Monde {
            d,
            pc,
            lien_du_pc,
            lien,
            machine,
            comptoir,
            atelier,
        }
    }

    fn chez(&self, projet: &str) -> Distant {
        self.comptoir.chez(&self.machine, self.lien.clone(), projet)
    }

    fn lu(&self, nom: &str) -> String {
        std::fs::read_to_string(self.d.path().join(nom)).unwrap_or_default()
    }

    /// Attend que ce fichier dise quelque chose.
    async fn attendre(&self, nom: &str) -> String {
        for _ in 0..500 {
            let lu = self.lu(nom);
            if lu.ends_with('\n') {
                return lu.trim_end().into();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("rien dans {nom}");
    }

    /// Attend que le serveur ait oublié tous les conteneurs.
    async fn finis(&self) {
        while !self.comptoir.conteneurs().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Le processus de ce conteneur.
    async fn pid(&self, nom: &str) -> String {
        self.attendre(&format!("dedans/pid.{nom}")).await
    }
}

/// Le PC : `binome-miroir` et le reste de `binome connecter` sont ailleurs.
async fn recevoir(a: &Atelier, l: &Lien, mut e: Entrant) {
    match e.entete.genre.as_str() {
        OFFRE => {
            let projets = Some(["p1".to_string()].into());
            let _ = Trame::Offre(Offre { projets }).ecrire(&mut e.flux).await;
        }
        DOSSIER => {
            let _ = e.flux.write_all(b"miroir").await;
            let _ = e.flux.shutdown().await;
        }
        _ => a.servir(l, e).await,
    }
}

fn vit(pid: &str) -> bool {
    // Un processus mort peut rester en liste jusqu'à ce qu'on lise son code.
    let etat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    etat.rsplit(')')
        .next()
        .is_some_and(|e| !e.is_empty() && !e.starts_with(" Z"))
}

async fn attendre_mort(pid: &str) {
    for _ in 0..500 {
        if !vit(pid) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{pid} tourne toujours");
}

fn sous(nom: &str, script: &str) -> SousConteneur {
    SousConteneur {
        programme: ["sh", "-c", script].map(String::from).to_vec(),
        cpus: Some("1".into()),
        memoire: Some("512m".into()),
        ..SousConteneur::nouveau(nom, "img:1")
    }
}

fn socket(d: &Depart) -> PathBuf {
    assert_eq!(d.commande.program, Path::new("/binome"));
    assert_eq!(d.commande.args[0], "passer");
    assert_eq!(d.retirer.args[..2], ["arreter", "x"]);
    assert_eq!(d.retirer.args[2..], d.commande.args[1..2]);
    d.commande.args[1].clone().into()
}

fn secrets(liste: &[(&str, &str)]) -> Secrets {
    let paires = liste.iter().map(|(n, v)| (n.to_string(), v.to_string()));
    Secrets(paires.collect())
}

/// Le code, la sortie et les erreurs.
async fn suivre(d: &Depart, s: Secrets, e: impl AsyncRead + Unpin) -> (i32, Vec<u8>, String) {
    let (mut sortie, mut erreurs) = (Vec::new(), Vec::new());
    let ici = socket(d);
    let fin = passer(&ici, s, e, &mut sortie, &mut erreurs);
    let code = timeout(Duration::from_secs(30), fin).await.expect("fini");
    (code, sortie, String::from_utf8(erreurs).unwrap())
}

async fn lancer(m: &Monde, sous: SousConteneur) -> (i32, String, String) {
    let d = m.chez("p1");
    let (code, sortie, erreurs) =
        suivre(&d.lancer(sous, None).unwrap(), Secrets::default(), empty()).await;
    (code, String::from_utf8(sortie).unwrap(), erreurs)
}

#[tokio::test]
async fn l_entree_la_sortie_et_le_code_traversent() {
    let m = Monde::nouveau().await;
    let chez = m.chez("p1");
    let script = "cat; echo raté >&2; exit 3";
    let depart = chez.lancer(sous("a", script), None).unwrap();
    // Bien plus que la fenêtre.
    let entree: Vec<u8> = (0..1_000_000u32).map(|i| (i * 7 / 3) as u8).collect();
    let (code, sortie, erreurs) = suivre(&depart, Secrets::default(), &*entree).await;
    assert_eq!((code, erreurs.lines().last()), (3, Some("raté")));
    assert!(sortie == entree);

    // Le conteneur de projet porte un nom à part de ceux de ce PC.
    assert!(m.lu("journal").contains("--name binome-maitre-distant-p1 "));
    assert_eq!(
        m.lu("dedans/lances").trim(),
        format!(
            "run --init --name a -i --rm --network none --cpus 1 --memory 512m img:1 sh -c {script}"
        )
    );
    assert_eq!(m.lu("dedans/retires"), "");
    // La commande ne sert qu'une fois.
    m.finis().await;
    assert!(!socket(&depart).exists());
    let (code, _, erreurs) = suivre(&depart, Secrets::default(), empty()).await;
    assert_eq!(code, ECHEC);
    assert!(erreurs.contains("coupée"), "{erreurs}");
}

#[tokio::test]
async fn un_programme_qui_ferme_son_entree_finit_quand_meme() {
    let m = Monde::nouveau().await;
    let chez = m.chez("p1");
    let script = "exec 0<&-; sleep 0.3; echo fini; kill -9 $$";
    let depart = chez.lancer(sous("a", script), None).unwrap();
    let sans_fin = tokio::io::repeat(b'x');
    let (code, sortie, _) = suivre(&depart, Secrets::default(), sans_fin).await;
    assert_eq!((code, &*sortie), (128 + 9, &b"fini\n"[..]));
}

#[tokio::test]
async fn un_secret_arrive_au_programme_sans_que_le_moteur_du_pc_le_voie() {
    let m = Monde::nouveau().await;
    let mut s = sous("a", "echo \"$DOCKER_HOST/$A/$ABSENT\"");
    s.env = ["DOCKER_HOST", "A=1", "ABSENT"].map(String::from).to_vec();
    let chez = m.chez("p1");
    let depart = chez.lancer(s, None).unwrap();
    assert_eq!(depart.commande.args[2..], ["DOCKER_HOST", "ABSENT"]);
    let donnes = secrets(&[("DOCKER_HOST", "motus")]);
    let (code, sortie, _) = suivre(&depart, donnes, empty()).await;
    assert_eq!((code, &*sortie), (0, &b"motus/1/\n"[..]));
    let journal = m.lu("journal");
    assert!(journal.contains("BINOME_SECRET_DOCKER_HOST"));
    assert!(!journal.contains("motus"), "{journal}");
}

#[tokio::test]
async fn arreter_retire_le_conteneur_meme_s_il_ne_lit_plus_rien() {
    let m = Monde::nouveau().await;
    let chez = m.chez("p1");
    let depart = chez.lancer(sous("a", "exec sleep 1000"), None).unwrap();
    let ici = socket(&depart);
    let suivi = tokio::spawn(async move {
        let sans_fin = tokio::io::repeat(b'x');
        suivre(&depart, Secrets::default(), sans_fin).await
    });
    let pid = m.pid("a").await;
    // Le temps de remplir la fenêtre.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(vit(&pid) && !suivi.is_finished());
    arreter(&ici).await;
    let (code, _, erreurs) = suivi.await.unwrap();
    assert_eq!(code, ECHEC);
    assert!(erreurs.contains("coupée"), "{erreurs}");
    attendre_mort(&pid).await;
    assert_eq!(m.attendre("dedans/retires").await, "a");
    // Une deuxième fois ne gêne personne.
    arreter(&ici).await;
}

#[tokio::test]
async fn la_commande_tuee_le_lien_coupe_ou_le_projet_lache_arretent_le_conteneur() {
    let m = Monde::nouveau().await;
    let partir = async |chez: &Distant, nom: &'static str| {
        let depart = chez.lancer(sous(nom, "exec sleep 1000"), None).unwrap();
        let suivi = tokio::spawn(async move { suivre(&depart, Secrets::default(), empty()).await });
        (m.pid(nom).await, suivi)
    };
    let chez = m.chez("p1");
    let (pid, suivi) = partir(&chez, "tuee").await;
    suivi.abort();
    attendre_mort(&pid).await;

    let (pid, suivi) = partir(&chez, "lachee").await;
    chez.arreter();
    assert!(chez.parti());
    attendre_mort(&pid).await;
    assert_eq!(suivi.await.unwrap().0, ECHEC);

    let chez = m.chez("p1");
    let (pid, suivi) = partir(&chez, "coupee").await;
    m.pc.arreter().await;
    attendre_mort(&pid).await;
    assert_eq!(suivi.await.unwrap().0, ECHEC);
    let (code, _, erreurs) = lancer(&m, sous("b", "true")).await;
    assert_eq!(code, ECHEC);
    assert!(erreurs.contains("n'a pas répondu"), "{erreurs}");
    m.atelier.fermer().await;
    assert!(m.lu("journal").contains("stop -t"));
}

/// Sinon le PC laisserait repartir ses conteneurs figés, en fermant, avant de les
/// avoir retirés : ce qu'ils écriraient là se perdrait.
#[tokio::test]
async fn une_machine_reste_occupee_tant_qu_un_conteneur_s_y_retire() {
    let m = Monde::nouveau().await;
    let chez = m.chez("p1");
    let depart = chez.lancer(sous("a", "exec sleep 1000"), None).unwrap();
    let suivi = tokio::spawn(async move { suivre(&depart, Secrets::default(), empty()).await });
    let pid = m.pid("a").await;
    std::fs::write(m.d.path().join("dedans/rm-lent"), "").unwrap();
    drop(chez);
    // Ici, sa commande a fini tout de suite.
    assert_eq!(suivi.await.unwrap().0, ECHEC);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(m.comptoir.occupe(&m.machine));
    std::fs::remove_file(m.d.path().join("dedans/rm-lent")).unwrap();
    m.finis().await;
    assert!(m.lu("dedans/retires").contains('a'));
    attendre_mort(&pid).await;
}

#[tokio::test]
async fn un_projet_se_fige_tant_qu_on_le_demande() {
    let m = Monde::nouveau().await;
    let chez = m.chez("p1");
    let depart = chez.lancer(sous("a", "exec sleep 1000"), None).unwrap();
    let suivi = tokio::spawn(async move { suivre(&depart, Secrets::default(), empty()).await });
    let pid = m.pid("a").await;
    let fige = || {
        let etat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
        etat.contains(") T ")
    };
    let attendre = async |voulu| {
        for _ in 0..500 {
            if fige() == voulu {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("figé attendu : {voulu}");
    };
    let gel = chez.geler().await.unwrap();
    attendre(true).await;
    drop(gel);
    attendre(false).await;

    std::fs::write(m.d.path().join("gel-casse"), "").unwrap();
    let dit = chez.geler().await.err().unwrap();
    assert!(dit.contains("un programme résiste"), "{dit}");
    std::fs::remove_file(m.d.path().join("gel-casse")).unwrap();

    // Figé, il se retire quand même.
    let _gel = chez.geler().await.unwrap();
    assert!(m.comptoir.occupe(&m.machine) && !m.comptoir.occupe("autre"));
    assert!(chez.occupe() && !m.chez("p2").occupe());
    assert!(!chez.parti());
    let autre = m.chez("p1");
    drop(chez);
    attendre_mort(&pid).await;
    assert_eq!(suivi.await.unwrap().0, ECHEC);
    m.finis().await;
    assert!(!m.comptoir.occupe(&m.machine) && !autre.occupe());

    let refus = m.chez("inconnu").geler().await.err().unwrap();
    assert!(refus.contains("n'accepte pas"), "{refus}");
    m.pc.arreter().await;
    m.lien.fin().await;
    assert!(autre.parti());
}

#[tokio::test]
async fn des_dossiers_vides_ne_gardent_pas_de_configuration() {
    let d = tempfile::tempdir().unwrap();
    let foyer = Foyer {
        harness: "pi".into(),
        fichiers: Default::default(),
    };
    let dit = DossiersVides(d.path().into()).ranger("p1", &foyer);
    assert!(dit.unwrap_err().contains("ne garde pas"));
}

#[tokio::test]
async fn le_pc_ne_lance_que_ce_qu_il_accepte() {
    let m = Monde::nouveau().await;
    let autre = m.chez("p2").lancer(sous("a", "true"), None).unwrap();
    let (code, _, dit) = suivre(&autre, Secrets::default(), empty()).await;
    // Le projet est lâché aussitôt : la commande n'existe déjà plus.
    assert_eq!(code, ECHEC);
    assert!(dit.contains("coupée"), "{dit}");
    let p2 = m.chez("p2");
    let autre = p2.lancer(sous("a", "true"), None).unwrap();
    let (_, _, dit) = suivre(&autre, Secrets::default(), empty()).await;
    assert!(
        dit.contains("n'accepte pas de conteneur de ce projet"),
        "{dit}"
    );

    let refuse = async |change: &dyn Fn(&mut SousConteneur), mot: &str| {
        let mut s = sous("a", "true");
        change(&mut s);
        let (code, _, dit) = lancer(&m, s).await;
        assert_eq!(code, ECHEC);
        assert!(dit.contains(mot), "« {mot} » : {dit}");
    };
    let monter = |source: Source| Montage {
        source,
        cible: "/m".into(),
        ecriture: true,
    };
    refuse(&|s| s.cpus = Some("5".into()), "4 cœurs et 4096 Mo").await;
    refuse(&|s| s.memoire = None, "limités").await;
    refuse(&|s| s.detache = true, "service").await;
    refuse(&|s| s.vie = Vie::Garde, "service").await;
    refuse(&|s| s.groupe = Some("g".into()), "service").await;
    refuse(&|s| s.nom = "-v".into(), "nom possible").await;
    let dehors = [
        Source::Dossier("autre/a".into()),
        Source::Sockets("maitre".into()),
    ];
    for source in dehors {
        refuse(&|s| s.montages = vec![monter(source.clone())], "/m").await;
    }
    assert_eq!(m.lu("dedans/lances"), "");

    let mut s = sous("a", "echo oui");
    s.sockets = Some("maitre".into());
    s.montages = [
        Source::Dossier("foyer/a".into()),
        Source::Projet,
        Source::PartieDuProjet("src".into()),
        Source::Volume("v".into()),
    ]
    .map(monter)
    .to_vec();
    assert_eq!(lancer(&m, s).await, (0, "oui\n".into(), String::new()));
    let lances = m.lu("dedans/lances");
    // Les sockets d'un autre ne se demandent pas.
    assert!(!lances.contains("/run/binome"), "{lances}");
    assert!(lances.contains("-v /dossiers/foyer/a:/m"), "{lances}");
}

#[tokio::test]
async fn le_pc_dit_ce_qu_il_accepte_et_ouvre_son_miroir() {
    let m = Monde::nouveau().await;
    let projets = Some(["p1".to_string()].into());
    assert_eq!(offre(&m.lien).await.unwrap(), Offre { projets });
    let mut lu = String::new();
    let mut flux = m.chez("p1").dossier().await.unwrap();
    flux.read_to_string(&mut lu).await.unwrap();
    assert_eq!(lu, "miroir");
    assert!(m.chez("p2").dossier().await.is_err());
    // Le serveur, lui, n'a rien à offrir.
    let rien = Some(Default::default());
    assert_eq!(offre(&m.lien_du_pc).await.unwrap().projets, rien);
    m.pc.arreter().await;
    assert!(offre(&m.lien).await.is_err());
}

#[tokio::test]
async fn la_configuration_d_un_harness_se_range_sur_le_pc() {
    let m = Monde::nouveau().await;
    let foyer = |harness: &str| Foyer {
        harness: harness.into(),
        fichiers: [("a/b".to_string(), "motus".to_string())].into(),
    };
    m.chez("p1").ranger(foyer("claude")).await.unwrap();
    assert_eq!(m.lu("range"), "p1 Foyer(\"claude\", [\"a/b\"])\n");
    let dit = m.chez("p1").ranger(foyer("../x")).await.unwrap_err();
    assert!(dit.contains("n'est pas"), "{dit}");
    assert!(m.chez("p2").ranger(foyer("claude")).await.is_err());
    for faux in ["-a", LONG] {
        let dit = m.chez(faux).ranger(foyer("claude")).await.unwrap_err();
        assert!(dit.contains("pas un projet"), "{dit}");
        let chez = m.chez(faux);
        let depart = chez.lancer(sous("a", "true"), None).unwrap();
        let (_, _, dit) = suivre(&depart, Secrets::default(), empty()).await;
        assert!(dit.contains("pas un projet"), "{dit}");
    }
}

#[tokio::test]
async fn les_places_se_rendent_a_la_fin() {
    let m = Monde::nouveau().await;
    let chez = m.chez("p1");
    let gros = |nom, script| SousConteneur {
        cpus: Some("3".into()),
        ..sous(nom, script)
    };
    let depart = chez.lancer(gros("a", "exec cat"), None).unwrap();
    let (tenir, entree) = duplex(64);
    let suivi = tokio::spawn(async move { suivre(&depart, Secrets::default(), entree).await });
    m.pid("a").await;
    let (_, _, dit) = lancer(&m, gros("b", "true")).await;
    assert!(dit.contains("n'y tient pas"), "{dit}");
    drop(tenir);
    assert_eq!(suivi.await.unwrap().0, 0);
    assert_eq!(lancer(&m, gros("b", "true")).await.0, 0);
}

#[tokio::test]
async fn un_moteur_qui_ne_limite_rien_ne_sert_que_si_tout_est_offert() {
    let m = Monde::avec("cgroupfs", PLAFOND).await;
    let (_, _, dit) = lancer(&m, sous("a", "true")).await;
    assert!(dit.contains("ne sait pas limiter"), "{dit}");
    let tout = Limites {
        strictes: false,
        ..PLAFOND
    };
    let m = Monde::avec("cgroupfs", tout).await;
    assert_eq!(lancer(&m, sous("a", "true")).await.0, 0);
}

#[tokio::test]
async fn les_sockets_citees_menent_au_serveur_et_pas_les_autres() {
    let m = Monde::nouveau().await;
    let ici = tempfile::tempdir().unwrap();
    for nom in ["proxy.sock", "secret.sock"] {
        let ecoute = UnixListener::bind(ici.path().join(nom)).unwrap();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = ecoute.accept().await {
                tokio::spawn(async move {
                    let mut lu = Vec::new();
                    s.read_to_end(&mut lu).await.unwrap();
                    lu.extend(b" recu");
                    s.write_all(&lu).await.unwrap();
                });
            }
        });
    }
    let chez = m.chez("p1");
    let citees = ["proxy.sock".to_string()];
    let depart = chez
        .lancer(sous("a", "exec sleep 1000"), Some((ici.path(), &citees)))
        .unwrap();
    let commande = socket(&depart);
    let suivi = tokio::spawn(async move { suivre(&depart, Secrets::default(), empty()).await });
    let la_bas = PathBuf::from(m.attendre("dedans/sockets.a").await);

    let essayer = async |texte: &[u8]| {
        let mut s = UnixStream::connect(la_bas.join("proxy.sock")).await?;
        s.write_all(texte).await?;
        s.shutdown().await?;
        let mut lu = Vec::new();
        s.read_to_end(&mut lu).await?;
        std::io::Result::Ok(String::from_utf8(lu).unwrap())
    };
    let (a, b) = tokio::join!(essayer(b"un"), essayer(b"deux"));
    assert_eq!(
        (a.unwrap(), b.unwrap()),
        ("un recu".into(), "deux recu".into())
    );
    assert!(!la_bas.join("secret.sock").exists());

    // Un PC qui triche en ouvrant lui-même un flux.
    let tricher = async |details: serde_json::Value| {
        let entete = Entete {
            genre: SOCKET.into(),
            details,
        };
        let mut f = m.lien_du_pc.ouvrir(entete).await.unwrap();
        let _ = f.write_all(b"x").await;
        let _ = f.shutdown().await;
        let mut lu = Vec::new();
        f.read_to_end(&mut lu).await.map(|_| lu)
    };
    let id = m.comptoir.conteneurs()[0].clone();
    let demande = |projet: &str, id: &str, socket: &str| json!({ "projet": projet, "conteneur": id, "socket": socket });
    assert_eq!(
        tricher(demande("p1", &id, "proxy.sock")).await.unwrap(),
        b"x recu"
    );
    for faux in [
        demande("p1", &id, "secret.sock"),
        demande("p1", &id, "../proxy.sock"),
        demande("p2", &id, "proxy.sock"),
        demande("p1", "autre", "proxy.sock"),
        json!(null),
    ] {
        let vu = tricher(faux.clone()).await;
        assert_eq!(vu.unwrap_err().kind(), ErrorKind::UnexpectedEof, "{faux}");
    }

    // Une connexion ouverte ne survit pas au conteneur.
    let mut ouverte = UnixStream::connect(la_bas.join("proxy.sock"))
        .await
        .unwrap();
    ouverte.write_all(b"x").await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    arreter(&commande).await;
    suivi.await.unwrap();
    let mut lu = Vec::new();
    let _ = timeout(Duration::from_secs(5), ouverte.read_to_end(&mut lu))
        .await
        .unwrap();
    assert_eq!(lu, b"");
    m.finis().await;
    let vu = tricher(demande("p1", &id, "proxy.sock")).await;
    assert!(vu.is_err());

    let hors = ["../x".to_string()];
    let depart = chez
        .lancer(sous("b", "true"), Some((ici.path(), &hors)))
        .unwrap();
    let (_, _, dit) = suivre(&depart, Secrets::default(), empty()).await;
    assert!(dit.contains("nom de socket"), "{dit}");
}

#[tokio::test]
async fn le_pc_fabrique_l_image_qui_lui_manque() {
    let m = Monde::nouveau().await;
    let texte = "FROM scratch\n";
    // Le nom que le serveur calcule de son côté.
    let la_bas = Moteur::new(Genre::Podman, m.d.path().join("podman"));
    let delai = Duration::from_secs(10);
    let etiquette = ensure_image_within(&la_bas, "pi", texte, |_| {}, delai)
        .await
        .unwrap();
    std::fs::remove_file(m.d.path().join("images")).unwrap();

    let image = Image {
        nom: "pi".into(),
        containerfile: texte.into(),
        etiquette: etiquette.clone(),
    };
    let dits = Mutex::new(Vec::new());
    let dire = |t: &str| dits.lock().unwrap().push(t.to_string());
    let chez = m.chez("p1");
    chez.apporter(image.clone(), dire).await.unwrap();
    assert!(dits.lock().unwrap()[0].contains(&etiquette));
    assert_eq!(m.lu("dedans/images").trim(), etiquette);
    let avant = dits.lock().unwrap().len();
    chez.apporter(image.clone(), dire).await.unwrap();
    assert_eq!(dits.lock().unwrap().len(), avant);

    let autre = Image {
        etiquette: "binome-pi:autre".into(),
        ..image.clone()
    };
    let dit = chez.apporter(autre, dire).await.unwrap_err();
    assert!(dit.contains("même version"), "{dit}");
    let option = Image {
        nom: "a b".into(),
        ..image.clone()
    };
    let dit = chez.apporter(option, dire).await.unwrap_err();
    assert!(dit.contains("nom d'image"), "{dit}");
    assert!(m.chez("p2").apporter(image, dire).await.is_err());
}

/// Un serveur qui n'attend pas les places annoncées remplirait la mémoire du
/// PC.
#[tokio::test]
async fn un_serveur_qui_deborde_ou_se_tait_est_raccroche() {
    let m = Monde::nouveau().await;
    let ouvrir = async |premiere: Trame| {
        let entete = Entete {
            genre: CONTENEUR.into(),
            details: json!({ "projet": "p1" }),
        };
        let mut f = m.lien.ouvrir(entete).await.unwrap();
        premiere.ecrire(&mut f).await.unwrap();
        f
    };
    let travail = |nom: &str| {
        Trame::Travail(Box::new(Travail {
            id: "t".into(),
            sous: sous(nom, "exec sleep 1000"),
            secrets: Secrets::default(),
            sockets: vec![],
        }))
    };
    let mut f = ouvrir(travail("a")).await;
    let pid = m.pid("a").await;
    // Juste la fenêtre, puis un octet de trop.
    for _ in 0..16 {
        Trame::Entree(vec![0; 16 * 1024])
            .ecrire(&mut f)
            .await
            .unwrap();
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(vit(&pid));
    // Le tuyau du programme en a déjà avalé une partie.
    for _ in 0..16 {
        let _ = Trame::Entree(vec![0; 16 * 1024]).ecrire(&mut f).await;
    }
    attendre_mort(&pid).await;

    let mut f = ouvrir(Trame::FinEntree).await;
    let dit = Trame::lire(&mut f).await.unwrap();
    assert!(matches!(dit, Some(Trame::Refus(t)) if t.contains("version")));
}

/// Avec un vrai moteur : `BINOME_ESSAI_MOTEUR=docker=/usr/bin/docker` (ou
/// `podman=…`), et `BINOME_ESSAI_DOSSIER`, un dossier que le moteur voit au même
/// endroit.
#[tokio::test]
#[ignore = "demande un vrai moteur de conteneurs"]
async fn un_vrai_moteur_lance_arrete_et_relie_les_sockets() {
    let choix = std::env::var("BINOME_ESSAI_MOTEUR").unwrap();
    let (genre, chemin) = choix.split_once('=').unwrap();
    let genre = match genre {
        "podman" => Genre::Podman,
        _ => Genre::Docker,
    };
    let d = match std::env::var("BINOME_ESSAI_DOSSIER") {
        Ok(ou) => tempfile::tempdir_in(ou).unwrap(),
        Err(_) => tempfile::tempdir().unwrap(),
    };
    let moteur = Moteur::new(genre, chemin.into());
    let texte = "FROM docker.io/library/python:3-alpine\n";
    let delai = Duration::from_secs(600);
    let fabriquer = ensure_image_within(&moteur, "distant", texte, |_| {}, delai);
    let etiquette = fabriquer.await.unwrap();
    let image = Image {
        nom: "distant".into(),
        containerfile: texte.into(),
        etiquette: etiquette.clone(),
    };
    let projets = d.path().join("projets");
    let limites = Limites {
        strictes: false,
        ..PLAFOND
    };
    let dossiers = Box::new(DossiersVides(projets.clone()));
    let m = Monde::relier(d, moteur, dossiers, limites).await;
    let chez = m.chez("p1");
    chez.apporter(image, |t| println!("{t}")).await.unwrap();

    let ici = tempfile::tempdir().unwrap();
    let ecoute = UnixListener::bind(ici.path().join("proxy.sock")).unwrap();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = ecoute.accept().await {
            let mut lu = [0; 6];
            s.read_exact(&mut lu).await.unwrap();
            s.write_all(b"depuis le serveur").await.unwrap();
        }
    });
    let vrai = |nom: &str, script: &str| SousConteneur {
        image: etiquette.clone(),
        montages: vec![Montage {
            source: Source::Projet,
            cible: "/projet".into(),
            ecriture: true,
        }],
        env: vec!["DOCKER_HOST".into()],
        ..sous(nom, script)
    };
    let script = "cat > /projet/recu; echo $DOCKER_HOST; ls /run/binome; python3 -c '
import socket
s = socket.socket(socket.AF_UNIX)
s.connect(\"/run/binome/proxy.sock\")
s.sendall(b\"coucou\")
print(s.recv(99).decode())'; echo mal >&2; exit 7";
    let citees = ["proxy.sock".to_string()];
    let depart = chez
        .lancer(vrai("a", script), Some((ici.path(), &citees)))
        .unwrap();
    let entree = vec![b'x'; 700_000];
    let (code, sortie, erreurs) =
        suivre(&depart, secrets(&[("DOCKER_HOST", "motus")]), &*entree).await;
    println!("{erreurs}");
    let sortie = String::from_utf8(sortie).unwrap();
    assert_eq!(
        (code, sortie.as_str()),
        (7, "motus\nproxy.sock\ndepuis le serveur\n")
    );
    assert_eq!(erreurs.lines().last(), Some("mal"));
    let recu = std::fs::read(projets.join("p1/recu")).unwrap();
    assert!(recu == entree);

    let depart = chez
        .lancer(vrai("b", "touch /projet/parti; (while :; do echo a >> /projet/compte; sleep 0.05; done) & exec sleep 1000"), None)
        .unwrap();
    let commande = socket(&depart);
    let suivi = tokio::spawn(async move { suivre(&depart, Secrets::default(), empty()).await });
    while !projets.join("p1/parti").exists() {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // Figé, plus rien n'avance ; relâché, il reprend ; figé, il se retire.
    let compte = || std::fs::read_to_string(projets.join("p1/compte")).unwrap_or_default();
    let attendre = async || {
        let avant = compte().len();
        while compte().len() == avant {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    attendre().await;
    let gel = chez.geler().await.unwrap();
    let avant = compte();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(compte(), avant);
    drop(gel);
    attendre().await;
    let _gel = chez.geler().await.unwrap();
    let debut = std::time::Instant::now();
    arreter(&commande).await;
    assert_eq!(suivi.await.unwrap().0, ECHEC);
    // Le nom est libre dès que le conteneur est retiré.
    let mut dernier = (ECHEC, vec![], String::new());
    for _ in 0..20 {
        let depart = chez.lancer(vrai("b", "echo encore"), None).unwrap();
        dernier = suivre(&depart, Secrets::default(), empty()).await;
        if dernier.0 == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    println!("retiré et relancé en {:?}", debut.elapsed());
    assert_eq!(
        (dernier.0, &*dernier.1),
        (0, &b"encore\n"[..]),
        "{}",
        dernier.2
    );
    m.atelier.fermer().await;
}
