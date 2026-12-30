//! Les connaissances d'un projet ouvert (docs/connaissances.md) : un fil à
//! part, à basse priorité, tient l'index à jour ; les questions, de l'humain
//! ou d'un agent, se posent à cet index avec les portées permises.

pub(crate) mod api;
mod fichiers;
pub(crate) mod outils;
mod ouvrier;
mod pdf;
mod resultats;
pub(crate) mod sens;
mod sources;

use binome_langue::{dire, texte};
pub use pdf::texte_pdf;
pub use sens::Charger;

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use binome_connaissances::index::{Compte, Demande, Index, Source, Trouve};
use binome_core::memoire;
use serde::Serialize;

use crate::room::Room;
use sens::{Modele, MoteurSens};

/// L'état de l'index, tel que l'interface le montre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Etat {
    pub(crate) actif: bool,
    pub(crate) passages: u64,
    pub(crate) reste: u64,
    pub(crate) plein: bool,
    pub(crate) sens: &'static str,
    pub(crate) sens_reste: u64,
    pub(crate) ecartes: Vec<Ecarte>,
    pub(crate) erreur: Option<String>,
}

/// Des fichiers qui ne sont pas dans l'index, et pourquoi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Ecarte {
    pub(crate) raison: String,
    pub(crate) nombre: u64,
}

/// Les fichiers à relire.
#[derive(Debug, Default, PartialEq, Eq)]
enum Fichiers {
    #[default]
    Rien,
    Ceux(BTreeSet<String>),
    Tout,
}

/// Ce qui a changé depuis que le fil a regardé.
#[derive(Debug, Default, PartialEq, Eq)]
struct Signal {
    document: bool,
    messages: bool,
    /// Les conversations importées.
    historique: bool,
    fichiers: Fichiers,
    refaire: bool,
    /// Les réglages, les secrets ou le modèle ont pu changer.
    reglages: bool,
}

impl Signal {
    fn tout() -> Signal {
        Signal {
            document: true,
            messages: true,
            historique: true,
            fichiers: Fichiers::Tout,
            refaire: false,
            reglages: true,
        }
    }

    fn ajouter(&mut self, autre: Signal) {
        self.document |= autre.document;
        self.messages |= autre.messages;
        self.historique |= autre.historique;
        self.refaire |= autre.refaire;
        self.reglages |= autre.reglages;
        self.fichiers = match (std::mem::take(&mut self.fichiers), autre.fichiers) {
            (Fichiers::Tout, _) | (_, Fichiers::Tout) => Fichiers::Tout,
            (Fichiers::Rien, f) | (f, Fichiers::Rien) => f,
            (Fichiers::Ceux(mut a), Fichiers::Ceux(b)) => {
                a.extend(b);
                Fichiers::Ceux(a)
            }
        };
    }
}

/// Ce que le fil a constaté.
#[derive(Debug, Default)]
struct Vu {
    /// Il a fini de tout regarder une première fois.
    pret: bool,
    /// Le réglage ferme la recherche.
    eteint: bool,
    sans_modele: bool,
    compte: Compte,
    reste: u64,
    plein: bool,
    ecartes: Vec<Ecarte>,
    erreur: Option<String>,
}

/// Ce que le fil et les questions se partagent.
struct Partage {
    signal: Mutex<Signal>,
    reveil: Condvar,
    ferme: AtomicBool,
    /// Tout ce qui touche au dossier du projet se fait sous ce verrou, le
    /// projet pas encore fermé.
    index: Mutex<Option<Index>>,
    vu: Mutex<Vu>,
    sens: Arc<MoteurSens>,
}

/// Une panique dans une recherche ne condamne pas les suivantes : la base
/// défait seule ce qui n'était pas fini.
pub(crate) fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Partage {
    fn new(sens: Arc<MoteurSens>) -> Self {
        Partage {
            signal: Mutex::default(),
            reveil: Condvar::new(),
            ferme: AtomicBool::new(false),
            index: Mutex::new(None),
            vu: Mutex::default(),
            sens,
        }
    }

    fn est_ferme(&self) -> bool {
        self.ferme.load(Ordering::Acquire)
    }

    fn signaler(&self, s: Signal) {
        verrou(&self.signal).ajouter(s);
        self.reveil.notify_all();
    }

    /// Prend ce qui a changé, sans attendre.
    fn prendre(&self) -> Signal {
        std::mem::take(&mut verrou(&self.signal))
    }

    /// Attend que quelque chose ait changé, ou que le projet se ferme, jusqu'à
    /// `echeance` au plus (`None` : tant qu'il le faut).
    fn attendre(&self, echeance: Option<Instant>) {
        let mut signal = verrou(&self.signal);
        while *signal == Signal::default() && !self.est_ferme() {
            signal = match echeance {
                None => self.reveil.wait(signal).unwrap_or_else(|e| e.into_inner()),
                Some(e) => {
                    let reste = e.saturating_duration_since(Instant::now());
                    if reste.is_zero() {
                        return;
                    }
                    let attendu = self.reveil.wait_timeout(signal, reste);
                    attendu.unwrap_or_else(|e| e.into_inner()).0
                }
            };
        }
    }

    /// Laisse une rafale finir, sauf si le projet se ferme.
    fn souffler(&self, duree: Duration) {
        let fin = Instant::now() + duree;
        let mut signal = verrou(&self.signal);
        while !self.est_ferme() {
            let reste = fin.saturating_duration_since(Instant::now());
            if reste.is_zero() {
                return;
            }
            let attendu = self.reveil.wait_timeout(signal, reste);
            signal = attendu.unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    fn fermer(&self) {
        self.ferme.store(true, Ordering::Release);
        // Sous le verrou du signal : le fil ne s'endort pas entre-temps.
        drop(verrou(&self.signal));
        self.reveil.notify_all();
        *verrou(&self.index) = None;
    }

    fn etat(&self) -> Etat {
        let attend = *verrou(&self.signal) != Signal::default();
        let vu = verrou(&self.vu);
        let Compte {
            passages,
            sans_vecteur,
        } = vu.compte;
        let sens = if vu.eteint || vu.sans_modele {
            "eteint"
        } else {
            match self.sens.modele() {
                Modele::Absent => "absent",
                Modele::Installation => "installation",
                Modele::Pret(_) if sans_vecteur > 0 => "calcul",
                Modele::Pret(_) => "pret",
            }
        };
        let au_moins = u64::from(!vu.eteint && vu.erreur.is_none() && (!vu.pret || attend));
        Etat {
            actif: !vu.eteint,
            passages,
            reste: vu.reste.max(au_moins),
            plein: vu.plein,
            sens,
            sens_reste: if sens == "calcul" { sans_vecteur } else { 0 },
            ecartes: vu.ecartes.clone(),
            erreur: vu.erreur.clone(),
        }
    }
}

/// Une question, et ce que celui qui la pose peut lire.
pub(crate) struct Question<'a> {
    pub(crate) texte: &'a str,
    pub(crate) genres: &'a [String],
    pub(crate) portees: &'a [String],
    pub(crate) debut: Option<&'a str>,
    pub(crate) limite: usize,
}

const ETEINTE: &str = texte!("La recherche dans le projet est désactivée dans les réglages.");

/// Les connaissances d'un projet ouvert.
pub(crate) struct Connaissances {
    partage: Arc<Partage>,
}

impl Connaissances {
    pub(crate) fn new(sens: Arc<MoteurSens>) -> Self {
        Self {
            partage: Arc::new(Partage::new(sens)),
        }
    }

    /// Lance le fil qui tient l'index.
    pub(crate) fn demarrer(&self, room: &Arc<Room>) {
        self.partage.signaler(Signal::tout());
        let souvenirs = room.read(memoire::souvenirs);
        ouvrier::lancer(Arc::clone(&self.partage), Arc::downgrade(room), souvenirs);
    }

    /// Arrête tout de suite ; ensuite, plus rien ne touche au dossier du projet.
    pub(crate) fn fermer(&self) {
        self.partage.fermer();
    }

    /// Le canevas, un document ou la mémoire ont changé.
    pub(crate) fn document(&self) {
        self.partage.signaler(Signal {
            document: true,
            ..Default::default()
        });
    }

    pub(crate) fn messages(&self) {
        self.partage.signaler(Signal {
            messages: true,
            ..Default::default()
        });
    }

    /// Des conversations ont été importées ou effacées (docs/historique.md).
    pub(crate) fn historique(&self) {
        self.partage.signaler(Signal {
            historique: true,
            ..Default::default()
        });
    }

    /// Ces fichiers ont changé ; `None` : tout est à relire.
    pub(crate) fn fichiers(&self, lesquels: Option<Vec<String>>) {
        self.partage.signaler(signal_fichiers(lesquels));
    }

    /// Les réglages, les secrets ou le modèle ont pu changer : le fil compare,
    /// et relit ce qui en dépend.
    pub(crate) fn reglages(&self) {
        self.partage.signaler(Signal {
            reglages: true,
            ..Default::default()
        });
    }

    /// Efface l'index et le refait.
    pub(crate) fn refaire(&self) {
        self.partage.signaler(Signal {
            refaire: true,
            ..Default::default()
        });
    }

    pub(crate) fn etat(&self) -> Etat {
        self.partage.etat()
    }

    /// Les passages qui répondent ; bloque, à lancer hors de l'exécuteur.
    pub(crate) fn chercher(&self, q: &Question) -> Result<Vec<Trouve>, String> {
        let p = &self.partage;
        let (eteint, sans_modele, compte) = {
            let vu = verrou(&p.vu);
            (vu.eteint, vu.sans_modele, vu.compte)
        };
        if eteint {
            return Err(dire(ETEINTE).into());
        }
        let vecteur = match p.sens.modele() {
            Modele::Pret(chemin) if !sans_modele && compte.sans_vecteur < compte.passages => {
                let v = p.sens.question(&chemin, q.texte);
                v.inspect_err(|e| tracing::warn!("sens d'une question : {e}"))
                    .ok()
            }
            _ => None,
        };
        self.avec(|index| {
            index.chercher(&Demande {
                question: q.texte,
                genres: q.genres,
                portees: q.portees,
                debut: q.debut,
                vecteur: vecteur.as_ref(),
                limite: q.limite,
            })
        })
        .map(Option::unwrap_or_default)
    }

    /// Une source, si une de ces portées la permet.
    pub(crate) fn source(&self, cle: &str, portees: &[String]) -> Result<Option<Source>, String> {
        if verrou(&self.partage.vu).eteint {
            return Err(dire(ETEINTE).into());
        }
        self.avec(|index| index.source(cle, portees))
            .map(Option::flatten)
    }

    /// Les sources d'un genre : leur clé et ce que le serveur y a noté.
    fn sources(&self, genre: &str) -> Vec<(String, sources::Donnees)> {
        let lues = self.avec(|index| index.sources(genre));
        let lues = lues.ok().flatten().unwrap_or_default();
        lues.into_iter()
            .map(|(cle, d)| (cle, sources::Donnees::lire(&d)))
            .collect()
    }

    /// `None` : l'index n'est pas encore ouvert.
    fn avec<T>(
        &self,
        f: impl FnOnce(&Index) -> Result<T, binome_connaissances::index::Erreur>,
    ) -> Result<Option<T>, String> {
        let index = verrou(&self.partage.index);
        index.as_ref().map(f).transpose().map_err(|e| e.to_string())
    }
}

fn signal_fichiers(lesquels: Option<Vec<String>>) -> Signal {
    Signal {
        fichiers: lesquels.map_or(Fichiers::Tout, |f| Fichiers::Ceux(f.into_iter().collect())),
        ..Default::default()
    }
}

impl Drop for Connaissances {
    fn drop(&mut self) {
        self.partage.fermer();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::mpsc;

    use binome_voix::gestionnaire::Manager;

    fn sans_modele() -> Arc<MoteurSens> {
        Arc::new(MoteurSens::new(Manager::new(vec![], PathBuf::new())))
    }

    impl Partage {
        /// Un projet sans fil, ni index, ni modèle.
        pub(super) fn essai() -> Partage {
            Partage::new(sans_modele())
        }
    }

    /// Ce que reçoit un fil qui attend sans limite, et si le projet est fermé.
    fn attendant(p: &Arc<Partage>) -> mpsc::Receiver<(Signal, bool)> {
        let (dit, recu) = mpsc::channel();
        let p = Arc::clone(p);
        std::thread::spawn(move || {
            p.attendre(None);
            let _ = dit.send((p.prendre(), p.est_ferme()));
        });
        recu
    }

    const PATIENCE: Duration = Duration::from_secs(20);

    #[test]
    fn the_worker_sleeps_until_something_changes() {
        let c = Connaissances::new(sans_modele());
        let recu = attendant(&c.partage);
        let peu = Duration::from_millis(100);
        assert!(recu.recv_timeout(peu).is_err(), "rien n'a changé");
        c.document();
        let attendu = Signal {
            document: true,
            ..Default::default()
        };
        assert_eq!(recu.recv_timeout(PATIENCE), Ok((attendu, false)));
        assert_eq!(c.partage.prendre(), Signal::default(), "déjà pris");
    }

    #[test]
    fn a_burst_ends_before_the_work_unless_the_project_closes() {
        let p = Partage::essai();
        p.signaler(Signal::tout());
        let (debut, calme) = (Instant::now(), Duration::from_millis(60));
        p.souffler(calme);
        assert!(debut.elapsed() >= calme);
        p.fermer();
        p.souffler(PATIENCE);
        assert!(debut.elapsed() < PATIENCE);
    }

    #[test]
    fn closing_or_leaving_a_project_stops_its_worker() {
        let arrete = Ok((Signal::default(), true));
        let ferme = Connaissances::new(sans_modele());
        let recu = attendant(&ferme.partage);
        ferme.fermer();
        assert_eq!(recu.recv_timeout(PATIENCE), arrete);
        let quitte = Connaissances::new(sans_modele());
        let recu = attendant(&quitte.partage);
        drop(quitte);
        assert_eq!(recu.recv_timeout(PATIENCE), arrete);
    }

    #[test]
    fn changes_add_up_until_someone_looks() {
        let ceux = |f: &[&str]| signal_fichiers(Some(f.iter().map(|f| f.to_string()).collect()));
        let mut s = Signal::default();
        s.ajouter(ceux(&["a"]));
        s.ajouter(Signal {
            document: true,
            ..Default::default()
        });
        s.ajouter(ceux(&["b", "a"]));
        assert_eq!(
            s,
            Signal {
                document: true,
                ..ceux(&["a", "b"])
            }
        );
        s.ajouter(signal_fichiers(None));
        assert_eq!(s.fichiers, Fichiers::Tout);
        s.ajouter(ceux(&["a"]));
        assert_eq!(s.fichiers, Fichiers::Tout);
        assert!(!s.messages && !s.refaire && !s.reglages && !s.historique);
        s.ajouter(Signal {
            messages: true,
            historique: true,
            refaire: true,
            reglages: true,
            ..Default::default()
        });
        assert!(s.messages && s.refaire && s.reglages && s.document && s.historique);
    }
}
