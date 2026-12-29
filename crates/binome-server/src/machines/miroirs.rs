//! Le dossier d'un projet échangé avec un PC relié (`docs/miroir.md`), et ce
//! qu'il faut dire à l'agent qui y travaille.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use binome_agents::SessionError;
use binome_distant::Distant;
use binome_langue::{tr, trn};
use binome_miroir::{Echange, Erreur, echanger, sur_un_flux};
use binome_partage::{Depot, Ecart, Limites, Motif, Reunion};
use binome_store::Store;

/// Entre deux échanges d'un tour long.
pub(crate) const PERIODE: Duration = Duration::from_secs(60);

/// Le dépôt où se réunit le travail d'un projet. Aucun conteneur ne le voit.
fn dossier_partage(store: &Store) -> PathBuf {
    store.root().join(".partage")
}

/// Le nom du miroir d'une machine dans ce dépôt.
fn miroir(machine: &str) -> String {
    format!("pc-{machine}")
}

type Verrou = Arc<tokio::sync::Mutex<()>>;

#[derive(Default)]
pub(crate) struct Miroirs {
    depots: Mutex<HashMap<String, Arc<Depot>>>,
    /// Un seul échange à la fois par projet et par machine.
    verrous: Mutex<HashMap<(String, String), Verrou>>,
}

impl Miroirs {
    /// Bloquant.
    pub(super) fn depot(
        &self,
        store: &Store,
        projet: &str,
    ) -> Result<Arc<Depot>, binome_partage::Echec> {
        let mut depots = self.depots.lock().unwrap();
        if let Some(d) = depots.get(projet) {
            return Ok(d.clone());
        }
        let chemin = dossier_partage(store).join(projet);
        std::fs::create_dir_all(&chemin)?;
        let depot = Arc::new(Depot::ouvrir(&chemin, Limites::default())?);
        Ok(depots.entry(projet.into()).or_insert(depot).clone())
    }

    fn verrou(&self, projet: &str, machine: &str) -> Verrou {
        let cle = (projet.to_string(), machine.to_string());
        self.verrous.lock().unwrap().entry(cle).or_default().clone()
    }

    /// Les projets dont `machine` a un miroir. Bloquant.
    pub(crate) fn projets_de(&self, store: &Store, machine: &str) -> Vec<String> {
        let la = std::fs::read_dir(dossier_partage(store)).into_iter();
        let noms = la.flatten().flatten().filter_map(|e| {
            let nom = e.file_name().into_string().ok()?;
            let depot = self.depot(store, &nom).ok()?;
            depot.etat(&miroir(machine)).ok()??;
            Some(nom)
        });
        noms.collect()
    }

    /// Le projet est supprimé.
    pub(crate) fn oublier(&self, store: &Store, projet: &str) {
        self.depots.lock().unwrap().remove(projet);
        let _ = std::fs::remove_dir_all(dossier_partage(store).join(projet));
    }
}

/// Un projet qui travaille sur un PC. Le lâcher arrête ce qu'il y a lancé.
pub(crate) struct Distance {
    pub(crate) chez: Distant,
    pub(crate) machine: String,
    pub(super) projet: String,
    dossier: PathBuf,
    store: Store,
    miroirs: Arc<Miroirs>,
    /// Ce que l'agent doit savoir au tour suivant.
    avis: Mutex<Vec<String>>,
    /// Le dernier échange avant l'arrêt demandé de cette machine a réussi.
    rendu: AtomicBool,
    /// Les fichiers restés là-bas dont il est prévenu.
    dits: Mutex<BTreeSet<String>>,
}

impl Distance {
    /// `dossier` : celui du projet, ici.
    pub(crate) fn nouvelle(
        chez: Distant,
        machine: &str,
        projet: &str,
        dossier: &Path,
        store: &Store,
        miroirs: Arc<Miroirs>,
    ) -> Self {
        Self {
            chez,
            machine: machine.into(),
            projet: projet.into(),
            dossier: dossier.into(),
            store: store.clone(),
            miroirs,
            avis: Mutex::default(),
            rendu: AtomicBool::default(),
            dits: Mutex::default(),
        }
    }

    /// Ramène le travail fait là-bas, et y porte celui fait ici. `secrets` :
    /// les valeurs qui ne doivent pas partir. Rien ne se perd sur un échec : le
    /// prochain échange reprend.
    pub(crate) async fn echanger(&self, qui: &str, secrets: Vec<String>) -> Result<(), String> {
        if self.rendu.load(Ordering::Acquire) {
            return Ok(());
        }
        let fait = self.dernier(qui, secrets).await?;
        let avis = avis(&fait, &mut self.dits.lock().unwrap());
        // Seul le dernier état compte : le précédent est peut-être réglé.
        *self.avis.lock().unwrap() = avis;
        Ok(())
    }

    /// Comme [`Distance::echanger`] ; dit ce qui s'est passé au lieu de le
    /// garder pour l'agent.
    pub(super) async fn dernier(&self, qui: &str, secrets: Vec<String>) -> Result<Echange, String> {
        let verrou = self.miroirs.verrou(&self.projet, &self.machine);
        let garde = verrou.lock_owned().await;
        let flux = self.chez.dossier().await?;
        let (miroirs, store) = (self.miroirs.clone(), self.store.clone());
        let (projet, dossier) = (self.projet.clone(), self.dossier.clone());
        let (id, message) = (
            miroir(&self.machine),
            format!("{qui}, sur {}", self.machine),
        );
        let echange = sur_un_flux(flux, move |de, vers| {
            // Tenu par le travail lui-même : l'appel peut être abandonné avant
            // qu'il s'arrête.
            let _garde = garde;
            let depot = miroirs.depot(&store, &projet)?;
            depot.taire(secrets);
            echanger(&depot, &id, &dossier, &message, de, vers)
        });
        echange.await.map_err(|e: Erreur| e.to_string())
    }

    /// La machine va s'arrêter ; `tout` : ce qui y était est ici.
    pub(super) fn rendre(&self, tout: bool) {
        self.rendu.store(tout, Ordering::Release);
    }

    /// Une erreur pendant qu'il travaillait là-bas : la machine partie
    /// l'explique mieux que ce qu'en dit le harness.
    pub(crate) fn expliquer(&self, e: SessionError) -> SessionError {
        if self.chez.parti() {
            SessionError::Machine(self.machine.clone())
        } else {
            e
        }
    }

    /// Ce que l'agent doit lire au début de son tour, une fois.
    pub(crate) fn avis(&self) -> Vec<String> {
        std::mem::take(&mut self.avis.lock().unwrap())
    }

    /// Ce que la consigne d'un agent dit de son lieu de travail.
    pub(crate) fn consigne(&self) -> String {
        tr!(
            " Tu travailles sur un autre ordinateur, « {} », dans une copie du dossier du projet : Binome échange les changements avec le projet au début et à la fin de chaque tour, et chaque minute entre les deux. Les outils de Binome lisent le projet : ils peuvent avoir une minute de retard sur toi. Les fichiers ignorés par Git et les secrets ne sont pas dans cette copie, ni l'historique Git : installe toi-même les dépendances.",
            self.machine
        )
    }
}

pub(crate) fn liste(chemins: &[String]) -> String {
    const MAX: usize = 20;
    let fichiers = chemins[..chemins.len().min(MAX)].join(", ");
    if chemins.len() <= MAX {
        return fichiers;
    }
    trn!(
        chemins.len() - MAX,
        "{fichiers} et {n} autre",
        "{fichiers} et {n} autres"
    )
}

/// Ce que l'agent doit régler pour que son travail entre dans le projet.
pub(crate) fn a_regler(reunion: &Reunion) -> Vec<String> {
    let mut avis = Vec::new();
    match reunion {
        Reunion::Rien | Reunion::Faite(_) => {}
        Reunion::Conflits(c) => {
            avis.push(
                tr!("Message de Binome : le projet a changé en même temps que toi, aux mêmes endroits. Ton travail n'y entrera qu'une fois cela réglé.").into(),
            );
            if !c.marques.is_empty() {
                avis.push(tr!(
                    "Les deux versions sont entre des marques (<<<<<<<, >>>>>>>) dans : {}. Garde ce qui convient et retire les marques.",
                    liste(&c.marques)
                ));
            }
            if !c.gardes.is_empty() {
                avis.push(tr!(
                    "Impossibles à mélanger, ta version est gardée : {}. Vérifie qu'elle convient.",
                    liste(&c.gardes)
                ));
            }
        }
        Reunion::Marques(chemins) => avis.push(tr!(
            "Message de Binome : ton travail n'entre pas dans le projet tant qu'il reste des marques de conflit (<<<<<<<, >>>>>>>) dans : {}.",
            liste(chemins)
        )),
    }
    avis
}

/// Les fichiers restés sur place que l'agent ne connaît pas encore. `dits` :
/// ceux dont il est déjà prévenu.
pub(crate) fn restes(ecarts: &[Ecart], dits: &mut BTreeSet<String>) -> Vec<String> {
    let restes = ecarts.iter().filter(|e| e.motif != Motif::Ignore);
    restes
        .filter(|e| dits.insert(e.chemin.clone()))
        .map(|e| e.chemin.clone())
        .collect()
}

/// Ce que cet échange demande à l'agent.
fn avis(fait: &Echange, dits: &mut BTreeSet<String>) -> Vec<String> {
    let mut avis = a_regler(&fait.reunion);
    let neufs = restes(&fait.ecarts, dits);
    if !neufs.is_empty() {
        avis.push(tr!(
            "Message de Binome : ces fichiers restent sur l'ordinateur où tu travailles et n'entrent pas dans le projet (trop gros, secrets, ou d'un genre qui ne se partage pas) : {}.",
            liste(&neufs)
        ));
    }
    avis
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_partage::Conflits;

    fn fait(reunion: Reunion, ecarts: &[(&str, Motif)]) -> Echange {
        let ecart = |(chemin, motif): &(&str, Motif)| Ecart {
            chemin: chemin.to_string(),
            motif: *motif,
        };
        Echange {
            reunion,
            portes: vec![],
            ecarts: ecarts.iter().map(ecart).collect(),
            remis: vec![],
        }
    }

    #[test]
    fn chaque_pc_retrouve_son_miroir() {
        // Le nom reste sur le disque.
        assert_eq!(miroir("m1"), "pc-m1");
        let racine = tempfile::tempdir().unwrap();
        let store = Store::open(racine.path()).unwrap();
        let projet = tempfile::tempdir().unwrap();
        let miroirs = Miroirs::default();
        let depot = miroirs.depot(&store, "p").unwrap();
        depot.ouvrir_ailleurs(&miroir("m1"), projet.path()).unwrap();
        assert_eq!(miroirs.projets_de(&store, "m1"), ["p"]);
        assert!(miroirs.projets_de(&store, "m2").is_empty());
        miroirs.oublier(&store, "p");
        assert!(miroirs.projets_de(&store, "m1").is_empty());
    }

    #[test]
    fn un_seul_echange_a_la_fois_par_projet_et_par_pc() {
        let miroirs = Miroirs::default();
        let tenu = miroirs.verrou("p", "m1");
        let _garde = tenu.try_lock().unwrap();
        assert!(miroirs.verrou("p", "m1").try_lock().is_err());
        assert!(miroirs.verrou("p", "m2").try_lock().is_ok());
        assert!(miroirs.verrou("q", "m1").try_lock().is_ok());
    }

    #[test]
    fn l_agent_n_apprend_que_ce_qui_lui_demande_quelque_chose() {
        let mut dits = BTreeSet::new();
        let mut dit = |r, e: &[_]| avis(&fait(r, e), &mut dits).join("\n");
        assert_eq!(dit(Reunion::Rien, &[]), "");
        let ignore = [("node_modules", Motif::Ignore)];
        assert_eq!(dit(Reunion::Faite(vec!["a".into()]), &ignore), "");
        let marques = dit(Reunion::Marques(vec!["a".into(), "b".into()]), &[]);
        assert!(marques.ends_with("dans : a, b."), "{marques}");
        let conflits = |marques: &[&str], gardes: &[&str]| {
            let textes = |l: &[&str]| l.iter().map(|t| t.to_string()).collect();
            Reunion::Conflits(Conflits {
                marques: textes(marques),
                gardes: textes(gardes),
            })
        };
        let deux = dit(conflits(&["x"], &["y.png"]), &[]);
        assert!(deux.contains("dans : x.") && deux.contains("gardée : y.png."));
        assert!(!dit(conflits(&["x"], &[]), &[]).contains("gardée"));
        assert!(!dit(conflits(&[], &["y"]), &[]).contains("<<<"));
        // Un fichier resté là-bas n'est dit qu'une fois.
        let gros = [("film.mp4", Motif::TropGros)];
        assert!(dit(Reunion::Rien, &gros).contains(": film.mp4."));
        assert_eq!(dit(Reunion::Rien, &gros), "");
    }

    #[tokio::test]
    async fn le_travail_revient_et_l_agent_apprend_ce_qui_manque() {
        let d = tempfile::tempdir().unwrap();
        let projet = d.path().join("projet");
        std::fs::create_dir(&projet).unwrap();
        std::fs::write(projet.join("a.txt"), "un\n").unwrap();
        let (pc, chez) = super::super::essai::pc(d.path(), "p1").await;
        let store = Store::open(d.path().join("donnees")).unwrap();
        let distance = Distance::nouvelle(chez, "m1", "p1", &projet, &store, Arc::default());
        assert!(distance.consigne().contains("« m1 »"));
        let echanger = || distance.echanger("Claude", vec![]);
        echanger().await.unwrap();
        assert!(distance.avis().is_empty());
        let la_bas = d.path().join("pc/p1/dossier");
        assert_eq!(
            std::fs::read_to_string(la_bas.join("a.txt")).unwrap(),
            "un\n"
        );

        std::fs::write(la_bas.join("b.txt"), "fait\n").unwrap();
        std::fs::write(la_bas.join(".env"), "CLE=1\n").unwrap();
        echanger().await.unwrap();
        assert_eq!(
            std::fs::read_to_string(projet.join("b.txt")).unwrap(),
            "fait\n"
        );
        // Dit une seule fois.
        let avis = distance.avis();
        assert!(avis.len() == 1 && avis[0].contains(".env"), "{avis:?}");
        assert!(distance.avis().is_empty());

        // Tout est rendu : plus rien ne part ni ne revient, sauf si le PC reste.
        std::fs::write(la_bas.join("c.txt"), "tard\n").unwrap();
        distance.rendre(true);
        echanger().await.unwrap();
        assert!(!projet.join("c.txt").exists());
        distance.rendre(false);
        echanger().await.unwrap();
        assert!(projet.join("c.txt").exists());

        // Une erreur de l'agent reste la sienne, tant que le PC est là.
        let sienne = || SessionError::Timeout(1);
        assert!(matches!(
            distance.expliquer(sienne()),
            SessionError::Timeout(1)
        ));
        pc.arreter().await;
        assert!(echanger().await.is_err());
        let dite = distance.expliquer(sienne());
        assert!(matches!(dite, SessionError::Machine(m) if m == "m1"));
    }

    #[test]
    fn une_longue_liste_se_resume() {
        let noms = |n: usize| (0..n).map(|i| i.to_string()).collect::<Vec<_>>();
        assert!(liste(&noms(20)).ends_with(", 19"));
        assert!(liste(&noms(23)).ends_with(", 19 et 3 autres"));
    }

    #[test]
    fn un_projet_supprime_ne_laisse_rien() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(d.path()).unwrap();
        let miroirs = Miroirs::default();
        assert!(miroirs.projets_de(&store, "pc").is_empty());
        miroirs.depot(&store, "p1").unwrap();
        assert!(d.path().join(".partage/p1").exists());
        // Un dépôt où cette machine n'a pas de miroir ne compte pas.
        assert!(miroirs.projets_de(&store, "pc").is_empty());
        miroirs.oublier(&store, "p1");
        assert!(!d.path().join(".partage/p1").exists());
    }
}
