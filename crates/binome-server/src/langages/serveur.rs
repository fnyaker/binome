//! Un serveur de langage qui tourne : son programme, et ce qui l'arrête (plus
//! personne ne s'en sert, trop de mémoire, ou l'humain).

use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use binome_agents::detect;
use binome_langue::tr;
use rustix::process::Signal;
use tokio::io::{AsyncRead, AsyncReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::watch;
use tokio::time::Instant;

use super::client::{Client, Reglage};
use crate::depot::lancer::{dernieres, retirer};
use crate::recettes::signaler;

/// Sans demande pendant ce temps, il s'arrête.
const INACTIF: Duration = Duration::from_secs(300);
/// Tous les combien on regarde sa mémoire et son utilité.
const RONDE: Duration = Duration::from_secs(5);
/// Sur le PC, il ne prend pas plus de 2 Gio ; en conteneur, son moteur y veille.
pub(super) const MEMOIRE_MAX: u64 = 2_147_483_648;
/// Un serveur tombé ne repart pas aussitôt.
const REPOS: Duration = Duration::from_secs(60);
/// Ce qu'on garde de ce qu'il dit de ses erreurs.
const PLAINTES: usize = 4096;
/// Ce que rend le shell quand aucun serveur n'est installé dans le conteneur.
pub(super) const ABSENT: i32 = 127;

/// Comment un serveur a fini.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Fin {
    /// Arrêté par Binome : il repartira à la demande.
    Arrete,
    /// Il n'est pas installé.
    Absent,
    Tombe(String),
}

pub(super) struct Serveur {
    pub(super) client: Client,
    /// Son nom, pour l'humain.
    nom: String,
    arret: watch::Sender<bool>,
    fin: watch::Sender<Option<(Fin, Instant)>>,
    servi: Mutex<Instant>,
}

/// Ce qu'il faut lancer.
pub(super) struct Programme {
    pub(super) nom: String,
    pub(super) commande: Command,
    /// Ce qui retire son conteneur.
    pub(super) retirer: Option<Command>,
}

impl Serveur {
    /// Le lance ; `racine` : le dossier du projet, tel qu'il le voit.
    pub(super) async fn lancer(
        p: Programme,
        racine: &Path,
        r: &Reglage,
    ) -> Result<Arc<Serveur>, String> {
        let mut c = p.commande;
        c.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .kill_on_drop(true);
        let mut enfant = detect::spawn(&mut c)
            .await
            .map_err(|e| tr!("Impossible de lancer {} : {e}.", p.nom))?;
        let (client, a_dire) = Client::nouveau(racine, r);
        let serveur = Arc::new(Serveur {
            client,
            nom: p.nom,
            arret: watch::Sender::new(false),
            fin: watch::Sender::new(None),
            servi: Mutex::new(Instant::now()),
        });
        let s = Arc::clone(&serveur);
        tokio::spawn(async move {
            let pid = enfant.id();
            let tubes = enfant
                .stdin
                .take()
                .zip(enfant.stdout.take())
                .zip(enfant.stderr.take());
            let Some(((entree, sortie), erreurs)) = tubes else {
                return;
            };
            let parole = async {
                let mots = plaintes(erreurs);
                let conversation = s.client.parler(BufReader::new(sortie), entree, a_dire);
                tokio::join!(conversation, mots).1
            };
            tokio::pin!(parole);
            let fin = tokio::select! {
                fin = s.veiller(pid) => fin,
                mots = &mut parole => {
                    let code = tokio::time::timeout(REPOS, enfant.wait()).await;
                    match code.ok().and_then(Result::ok).and_then(|c| c.code()) {
                        Some(ABSENT) => Fin::Absent,
                        _ => Fin::Tombe(match dernieres(&mots) {
                            m if m.is_empty() => tr!("{} s'est arrêté.", s.nom),
                            m => tr!("{} s'est arrêté : {m}", s.nom),
                        }),
                    }
                }
            };
            signaler(pid, Signal::KILL);
            let _ = enfant.wait().await;
            if let Some(rm) = p.retirer {
                retirer(rm).await;
            }
            s.fin.send_replace(Some((fin, Instant::now())));
        });
        Ok(serveur)
    }

    /// Rend la main quand il faut l'arrêter.
    async fn veiller(&self, pid: Option<u32>) -> Fin {
        let mut arret = self.arret.subscribe();
        loop {
            tokio::select! {
                _ = arret.wait_for(|a| *a) => return Fin::Arrete,
                () = tokio::time::sleep(RONDE) => {}
            }
            if self.servi.lock().unwrap().elapsed() >= INACTIF {
                return Fin::Arrete;
            }
            if pid.is_some_and(|p| trop_gros(memoire(p))) {
                return Fin::Tombe(tr!("{} a dépassé 2 Gio de mémoire : arrêté.", self.nom));
            }
        }
    }

    pub(super) fn arreter(&self) {
        self.arret.send_replace(true);
    }

    pub(super) async fn attendre_la_fin(&self) {
        let _ = self.fin.subscribe().wait_for(Option::is_some).await;
    }

    /// Quelqu'un s'en sert.
    pub(super) fn servir(&self) {
        *self.servi.lock().unwrap() = Instant::now();
    }

    pub(super) fn fin(&self) -> Option<Fin> {
        self.fin.borrow().clone().map(|(f, _)| f)
    }

    /// Peut-on encore lui demander quelque chose, ou au moins redire pourquoi il
    /// est tombé ? Sinon, il en faut un autre.
    pub(super) fn garde(&self) -> bool {
        match &*self.fin.borrow() {
            None => !*self.arret.borrow(),
            Some((Fin::Arrete, _)) => false,
            Some((_, quand)) => quand.elapsed() < REPOS,
        }
    }
}

/// La fin de ce qu'un programme dit de ses erreurs.
async fn plaintes(mut flux: impl AsyncRead + Unpin) -> String {
    let mut gardees = Vec::new();
    let mut morceau = [0; 1024];
    while let Ok(n @ 1..) = flux.read(&mut morceau).await {
        gardees.extend(&morceau[..n]);
        let trop = gardees.len().saturating_sub(PLAINTES);
        gardees.drain(..trop);
    }
    String::from_utf8_lossy(&gardees).into_owned()
}

fn trop_gros(octets: u64) -> bool {
    octets > MEMOIRE_MAX
}

/// La mémoire que tient un groupe de processus, en octets.
fn memoire(groupe: u32) -> u64 {
    let Ok(tous) = std::fs::read_dir("/proc") else {
        return 0;
    };
    let pages: u64 = tous
        .flatten()
        .filter_map(|p| std::fs::read_to_string(p.path().join("stat")).ok())
        .filter_map(|stat| pages_de(&stat, groupe))
        .sum();
    pages * rustix::param::page_size() as u64
}

/// Les pages en mémoire d'un processus de ce groupe, d'après son `stat`.
fn pages_de(stat: &str, groupe: u32) -> Option<u64> {
    let (_, suite) = stat.rsplit_once(')')?;
    let champs: Vec<&str> = suite.split_whitespace().collect();
    let sien = champs.get(2)?.parse() == Ok(groupe);
    champs.get(21).filter(|_| sien)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_memory_of_a_group_is_counted() {
        let stat =
            |g: u32| format!("7 (a) b) S 1 {g} 9 0 -1 4 0 0 0 0 0 0 0 0 20 0 1 0 5 6000 321 9");
        assert_eq!(pages_de(&stat(42), 42), Some(321));
        assert_eq!(pages_de(&stat(41), 42), None);
        assert_eq!(pages_de("7 (a) S 1", 42), None);
        assert!(!trop_gros(2 << 30) && trop_gros((2 << 30) + 1));
        let moi = rustix::process::getpgrp().as_raw_nonzero().get() as u32;
        let m = memoire(moi);
        assert!((1 << 20..1 << 40).contains(&m), "{m}");
        assert_eq!(memoire(u32::MAX), 0);
    }

    async fn lancer(script: &str) -> Arc<Serveur> {
        let mut commande = Command::new("sh");
        commande.args(["-c", script]);
        let p = Programme {
            nom: "essai".into(),
            commande,
            retirer: None,
        };
        let r = Reglage::default();
        Serveur::lancer(p, Path::new("/p"), &r).await.unwrap()
    }

    async fn fin(s: &Serveur) -> Fin {
        tokio::time::timeout(Duration::from_secs(10), s.attendre_la_fin())
            .await
            .unwrap();
        s.fin().unwrap()
    }

    #[tokio::test]
    async fn how_a_server_ended_is_known() {
        let s = lancer("exit 127").await;
        assert_eq!(fin(&s).await, Fin::Absent);
        assert!(s.garde(), "l'absence se redit un moment");
        let s = lancer("echo la >&2; echo cassé >&2; exit 1").await;
        let dit = "essai s'est arrêté : la / cassé".to_string();
        assert_eq!(fin(&s).await, Fin::Tombe(dit));
        let s = lancer("exit 1").await;
        assert_eq!(fin(&s).await, Fin::Tombe("essai s'est arrêté.".into()));
        let s = lancer("exec sleep 60").await;
        assert!(s.fin().is_none() && s.garde());
        s.arreter();
        assert!(!s.garde());
        assert_eq!(fin(&s).await, Fin::Arrete);
        assert!(!s.garde());
    }

    /// Un serveur sans programme derrière.
    fn seul(fin: Option<(Fin, Instant)>) -> Serveur {
        Serveur {
            client: Client::nouveau(Path::new("/p"), &Reglage::default()).0,
            nom: "essai".into(),
            arret: watch::Sender::new(false),
            fin: watch::Sender::new(fin),
            servi: Mutex::new(Instant::now()),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_fallen_server_is_kept_a_minute() {
        let s = seul(Some((Fin::Absent, Instant::now())));
        tokio::time::advance(Duration::from_secs(59)).await;
        assert!(s.garde());
        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(!s.garde());
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_nobody_uses_stops() {
        let s = seul(None);
        let veille = s.veiller(None);
        tokio::pin!(veille);
        let mut pendant = async |n| tokio::time::timeout(Duration::from_secs(n), &mut veille).await;
        assert!(pendant(202).await.is_err());
        s.servir();
        assert!(pendant(296).await.is_err(), "encore utile");
        assert_eq!(pendant(10).await, Ok(Fin::Arrete));
    }

    #[tokio::test]
    async fn only_the_end_of_the_complaints_is_kept() {
        let long = format!("{}fin", "a".repeat(9000));
        let g = plaintes(long.as_bytes()).await;
        assert_eq!(g.len(), PLAINTES);
        assert!(g.ends_with("afin"));
    }
}
