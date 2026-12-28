//! Un terminal ouvert : son shell, ce qu'il écrit, ce que l'humain y tape, sa
//! taille et sa fin.

use std::collections::HashMap;
use std::convert::Infallible;
use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use binome_agents::acp::AcpCommand;
use binome_langue::tr;
use futures_util::future::maybe_done;
use pty_process::{OwnedReadPty, OwnedWritePty, Size};
use rustix::process::{Pid, Signal};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Child;
use tokio::sync::{mpsc, watch};

use super::Lieu;
use super::tampon::{GARDE, Tampon};
use crate::chat::recettes::Lancement;
use crate::recettes::{retirer_conteneur, signaler};

/// Un terminal n'a jamais plus de lignes ni de colonnes.
const COTE_MAX: u16 = 1000;
/// Laissé au shell pour finir proprement.
const GRACE: Duration = Duration::from_secs(2);
/// Laissé à ses derniers mots, une fois qu'il est fini.
const DERNIERS_MOTS: Duration = Duration::from_millis(300);
/// Ce qu'un terminal fini garde à montrer.
const GARDE_FINI: usize = 65_536;
/// Ce que l'humain a tapé et que le shell n'a pas encore lu.
const FRAPPES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Phase {
    /// Le conteneur se prépare.
    Preparation,
    Ouvert,
    Fini,
}

/// Change à chaque fois qu'une page a quelque chose à montrer.
#[derive(Debug, Clone)]
pub(super) struct Etat {
    pub(super) phase: Phase,
    code: Option<i32>,
    raison: Option<String>,
}

/// Des colonnes et des lignes, dans l'ordre où on les dit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
pub(crate) struct Taille {
    pub(crate) cols: u16,
    pub(crate) rows: u16,
}

impl Taille {
    fn bornee(self) -> Size {
        let c = |n: u16| n.clamp(1, COTE_MAX);
        Size::new(c(self.rows), c(self.cols))
    }
}

pub(super) enum Geste {
    Taper(Vec<u8>),
    Tailler(Taille),
}

pub(crate) struct Session {
    pub(crate) lieu: Lieu,
    nom: String,
    tampon: Mutex<Tampon>,
    pub(super) etat: watch::Sender<Etat>,
    gestes: mpsc::Sender<Geste>,
    arret: watch::Sender<bool>,
}

/// Un shell prêt à s'ouvrir.
pub(super) struct Shell {
    pub(super) programme: AcpCommand,
    pub(super) dossier: PathBuf,
    /// Ce qui retire son conteneur, ou l'arrête dedans.
    pub(super) fermer: Option<AcpCommand>,
    /// Garde ouvert le réseau de son conteneur.
    pub(super) _lancement: Option<Box<Lancement>>,
}

impl Session {
    pub(super) fn nouvelle(lieu: Lieu, nom: &str) -> (Arc<Session>, mpsc::Receiver<Geste>) {
        let (gestes, recus) = mpsc::channel(FRAPPES);
        let s = Session {
            lieu,
            nom: nom.into(),
            tampon: Mutex::default(),
            etat: watch::Sender::new(Etat {
                phase: Phase::Preparation,
                code: None,
                raison: None,
            }),
            gestes,
            arret: watch::Sender::new(false),
        };
        (Arc::new(s), recus)
    }

    pub(super) fn finie(&self) -> bool {
        self.etat.borrow().phase == Phase::Fini
    }

    pub(super) fn arreter(&self) {
        self.arret.send_replace(true);
    }

    pub(super) async fn attendre_la_fin(&self) {
        let mut etat = self.etat.subscribe();
        let _ = etat.wait_for(|e| e.phase == Phase::Fini).await;
    }

    pub(super) fn json(&self) -> Value {
        let e = self.etat.borrow();
        json!({
            "lieu": self.lieu, "nom": self.nom, "phase": e.phase,
            "code": e.code, "raison": e.raison,
        })
    }

    /// Ce qui suit cette place, et où reprendre.
    pub(super) fn suite(&self, depuis: u64) -> Option<(Vec<u8>, u64)> {
        self.tampon.lock().unwrap().suite(depuis)
    }

    pub(super) async fn faire(&self, geste: Geste) {
        // Fini : plus personne ne lit.
        let _ = self.gestes.send(geste).await;
    }

    fn ecrire(&self, octets: &[u8]) {
        self.tampon.lock().unwrap().ajouter(octets, GARDE);
        // Rien n'y change : cela réveille les pages qui regardent.
        self.etat.send_modify(|_| {});
    }

    /// Une étape de la préparation, dans le terminal même.
    pub(super) fn noter(&self, etape: &str) {
        self.ecrire(format!("\x1b[2m{etape}\x1b[0m\r\n").as_bytes());
    }

    /// Vit de la préparation à la fin du shell.
    pub(super) async fn vivre(
        &self,
        preparation: impl Future<Output = Result<Shell, String>>,
        taille: Taille,
        gestes: mpsc::Receiver<Geste>,
    ) {
        let mut arret = self.arret.subscribe();
        let prepare = tokio::select! {
            () = demande(&mut arret) => return self.finir(None, None),
            p = preparation => p,
        };
        let ouvert = prepare.and_then(|shell| {
            let (enfant, lire, ecrire) =
                ouvrir(&shell, taille).map_err(|e| tr!("Terminal impossible : {e}."))?;
            Ok((shell, enfant, lire, ecrire))
        });
        let (shell, mut enfant, lire, ecrire) = match ouvert {
            Ok(o) => o,
            Err(raison) => return self.finir(None, Some(raison)),
        };
        self.etat.send_modify(|e| e.phase = Phase::Ouvert);
        let pid = enfant.id();
        let code = {
            // Une fois finie, elle se laisse attendre encore.
            let lecture = maybe_done(self.lire(lire));
            tokio::pin!(lecture);
            let fin = async {
                tokio::select! {
                    () = demande(&mut arret) => {
                        fermer(&mut enfant, pid, shell.fermer.as_ref()).await;
                        None
                    }
                    s = enfant.wait() => {
                        let code = s.ok().and_then(|s| s.code());
                        fermer(&mut enfant, pid, shell.fermer.as_ref()).await;
                        code
                    }
                }
            };
            // La sortie et la frappe s'arrêtent d'elles-mêmes ; seule la fin du
            // programme compte.
            let echanges = async {
                tokio::join!(&mut lecture, frapper(ecrire, gestes));
                std::future::pending::<Infallible>().await
            };
            let code = tokio::select! {
                code = fin => code,
                jamais = echanges => match jamais {},
            };
            let _ = tokio::time::timeout(DERNIERS_MOTS, lecture).await;
            code
        };
        self.finir(code, None);
    }

    async fn lire(&self, mut pty: OwnedReadPty) {
        let mut tampon = vec![0; 16_384];
        // Une erreur (EIO) dit que le shell a fermé son côté.
        while let Ok(n @ 1..) = pty.read(&mut tampon).await {
            self.ecrire(&tampon[..n]);
        }
    }

    fn finir(&self, code: Option<i32>, raison: Option<String>) {
        self.tampon.lock().unwrap().ajouter(&[], GARDE_FINI);
        self.etat.send_modify(|e| {
            e.phase = Phase::Fini;
            e.code = code;
            e.raison = raison;
        });
    }
}

/// Ce que Binome sait pour lui ne regarde pas un shell du PC.
pub(crate) fn a_binome(variable: &OsStr) -> bool {
    variable.to_string_lossy().starts_with("BINOME_")
}

fn ouvrir(
    shell: &Shell,
    taille: Taille,
) -> Result<(Child, OwnedReadPty, OwnedWritePty), pty_process::Error> {
    let (pty, cote_shell) = pty_process::open()?;
    pty.resize(taille.bornee())?;
    let p = &shell.programme;
    let mut commande = pty_process::Command::new(&p.program)
        .args(&p.args)
        .current_dir(&shell.dossier)
        .kill_on_drop(true)
        .env("TERM", "xterm-256color")
        .env("COLORTERM", "truecolor");
    if shell.fermer.is_none() {
        for (nom, _) in std::env::vars_os().filter(|(nom, _)| a_binome(nom)) {
            commande = commande.env_remove(nom);
        }
    }
    let enfant = commande
        .envs(p.env.iter().map(|(k, v)| (k, v)))
        .spawn(cote_shell)?;
    let (lire, ecrire) = pty.into_split();
    Ok((enfant, lire, ecrire))
}

/// Attend que l'humain, ou Binome, le ferme.
async fn demande(arret: &mut watch::Receiver<bool>) {
    let _ = arret.wait_for(|a| *a).await;
}

async fn frapper(mut pty: OwnedWritePty, mut gestes: mpsc::Receiver<Geste>) {
    while let Some(geste) = gestes.recv().await {
        match geste {
            Geste::Taper(octets) => {
                if pty.write_all(&octets).await.is_err() {
                    return;
                }
            }
            Geste::Tailler(t) => {
                let _ = pty.resize(t.bornee());
            }
        }
    }
}

/// Ferme le shell et tout ce qu'il a lancé, tâches de fond comprises.
async fn fermer(enfant: &mut Child, pid: Option<u32>, dedans: Option<&AcpCommand>) {
    // Un shell fermé ainsi le dit lui-même à ses tâches.
    signaler_la_session(pid, Signal::HUP);
    let dehors = async {
        let _ = tokio::time::timeout(GRACE, enfant.wait()).await;
        signaler_la_session(pid, Signal::KILL);
        signaler(pid, Signal::KILL);
        let _ = enfant.wait().await;
    };
    let conteneur = async {
        if let Some(c) = dedans {
            retirer_conteneur(c).await;
        }
    };
    tokio::join!(dehors, conteneur);
}

/// Un signal à chaque processus de la session dont le shell est le chef.
fn signaler_la_session(chef: Option<u32>, signal: Signal) {
    // Rangés par session, sans comparaison : une faute d'un signe (`!=`)
    // arrêterait tous les programmes de l'humain.
    let mut sessions = sessions();
    let siens = chef.and_then(|c| sessions.remove(&c));
    for pid in siens.into_iter().flatten() {
        let _ = rustix::process::kill_process(pid, signal);
    }
}

/// Les processus de chaque session.
fn sessions() -> HashMap<u32, Vec<Pid>> {
    let mut rangees: HashMap<u32, Vec<Pid>> = HashMap::new();
    for p in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let nom = p.file_name();
        let pid = nom.to_str().and_then(|n| Pid::from_raw(n.parse().ok()?));
        let stat = std::fs::read_to_string(p.path().join("stat")).unwrap_or_default();
        if let Some((pid, session)) = pid.zip(session_de(&stat)) {
            rangees.entry(session).or_default().push(pid);
        }
    }
    rangees
}

/// La session d'un processus, d'après son `/proc/<pid>/stat`. Son nom, entre
/// parenthèses, peut contenir des espaces et des parenthèses.
fn session_de(stat: &str) -> Option<u32> {
    let (_, suite) = stat.rsplit_once(')')?;
    suite.split_whitespace().nth(3)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_session_of_a_process_is_read_past_its_name() {
        assert_eq!(session_de("12 (a) b) (c) S 1 11 10 34816 12"), Some(10));
        assert_eq!(session_de("12 (sh) S 1"), None);
        assert_eq!(session_de(""), None);
    }

    #[test]
    fn the_shell_does_not_see_what_binome_keeps_for_itself() {
        assert!(a_binome(OsStr::new("BINOME_TOKEN")));
        assert!(!a_binome(OsStr::new("PATH")) && !a_binome(OsStr::new("MON_BINOME_")));
    }

    #[test]
    fn a_size_stays_within_reason() {
        let t = |cols, rows| format!("{:?}", Taille { cols, rows }.bornee());
        assert_eq!(t(0, 0), t(1, 1));
        assert_eq!(t(5000, 24), t(1000, 24));
        assert_ne!(t(80, 24), t(24, 80));
    }

    fn shell(script: &str) -> Shell {
        Shell {
            programme: AcpCommand {
                program: "/bin/sh".into(),
                args: vec!["-c".into(), script.into()],
                env: vec![("MOT".into(), "vu".into())],
            },
            dossier: std::env::temp_dir(),
            fermer: None,
            _lancement: None,
        }
    }

    const T: Taille = Taille { cols: 91, rows: 17 };

    fn vivre(s: &Arc<Session>, shell: Shell, g: mpsc::Receiver<Geste>) {
        let s = Arc::clone(s);
        tokio::spawn(async move { s.vivre(async { Ok(shell) }, T, g).await });
    }

    async fn attendre(s: &Session, mot: &str) -> String {
        let mut etat = s.etat.subscribe();
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let (octets, _) = s.suite(0).unwrap_or_default();
                let texte = String::from_utf8_lossy(&octets).into_owned();
                if texte.contains(mot) {
                    return texte;
                }
                etat.changed().await.unwrap();
            }
        })
        .await
        .unwrap_or_else(|_| panic!("« {mot} » n'est pas venu"))
    }

    async fn borne<T>(quoi: impl Future<Output = T>) -> T {
        let dit = tokio::time::timeout(Duration::from_secs(10), quoi).await;
        dit.expect("ça ne finit pas")
    }

    async fn fin(s: &Session) {
        borne(s.attendre_la_fin()).await;
    }

    fn vit(pid: &str) -> bool {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        let etat = stat.rsplit_once(')').map(|(_, s)| s.trim_start());
        etat.is_some_and(|e| !e.starts_with('Z'))
    }

    #[tokio::test]
    async fn the_human_types_and_the_shell_knows_its_size() {
        let (s, g) = Session::nouvelle(Lieu::Pc, "PC");
        assert_eq!(s.json()["phase"], "preparation");
        let script = "echo $MOT $TERM; stty size; read a; echo lu-$a; read b; stty size; exit 3";
        vivre(&s, shell(script), g);
        let debut = attendre(&s, "17 91").await;
        assert!(debut.contains("vu xterm-256color"), "{debut}");
        assert_eq!(s.json()["phase"], "ouvert");
        assert!(!s.finie());
        s.faire(Geste::Taper(b"ici\n".to_vec())).await;
        attendre(&s, "lu-ici").await;
        s.faire(Geste::Tailler(Taille { cols: 50, rows: 9 })).await;
        s.faire(Geste::Taper(b"\n".to_vec())).await;
        attendre(&s, "9 50").await;
        fin(&s).await;
        assert!(s.finie());
        assert_eq!(s.json()["code"], 3);
        s.faire(Geste::Taper(b"personne".to_vec())).await;
    }

    #[tokio::test]
    async fn closing_stops_the_shell_and_what_it_started() {
        let (s, g) = Session::nouvelle(Lieu::Pc, "PC");
        // Une tâche qui ignore la fermeture, dans son propre groupe.
        let script = "set -m; (trap '' HUP; while :; do sleep 1; done) & echo tache=$!.; wait";
        vivre(&s, shell(script), g);
        let dit = attendre(&s, ".").await;
        let pid = dit.split("tache=").nth(1).unwrap();
        let pid = pid.split('.').next().unwrap().to_string();
        assert!(vit(&pid));
        s.arreter();
        fin(&s).await;
        assert_eq!(s.json()["code"], Value::Null);
        for _ in 0..100 {
            if !vit(&pid) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("la tâche {pid} vit encore");
    }

    #[test]
    fn a_step_of_the_preparation_is_written_in_the_terminal() {
        let (s, _g) = Session::nouvelle(Lieu::Projet, "x");
        s.noter("Image prête");
        let (octets, place) = s.suite(0).unwrap();
        assert_eq!(octets, b"\x1b[2mImage pr\xc3\xaate\x1b[0m\r\n");
        assert_eq!(s.suite(place), None);
    }

    #[tokio::test]
    async fn a_terminal_that_cannot_open_says_why() {
        let (s, g) = Session::nouvelle(Lieu::Pc, "PC");
        s.vivre(async { Err("Pas d'image.".into()) }, T, g).await;
        assert_eq!(s.json()["raison"], "Pas d'image.");
        assert!(s.finie());
        let (s, g) = Session::nouvelle(Lieu::Pc, "PC");
        let mut absent = shell("");
        absent.programme.program = "/nulle/part".into();
        s.vivre(async { Ok(absent) }, T, g).await;
        let raison = s.json()["raison"].as_str().unwrap().to_string();
        assert!(raison.starts_with("Terminal impossible"), "{raison}");
        // Arrêté pendant la préparation, il ne s'ouvre jamais.
        let (s, g) = Session::nouvelle(Lieu::Pc, "PC");
        s.arreter();
        borne(s.vivre(std::future::pending(), T, g)).await;
        assert_eq!(s.json()["raison"], Value::Null);
        assert!(s.finie());
    }
}
