//! Les places des conteneurs : attendre son tour, puis rendre la place en
//! partant (voir `docs/machines.md`). Le choix est fait par `binome-machines`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use binome_langue::tr;
use binome_machines::{
    Choix, Coeurs, Demande, Genre, Machine, Maximum, Parc, Reponse, Reseau, SERVEUR, Vie,
};
use tokio::sync::oneshot;

use crate::container::{NetworkPlan, RunOptions};

/// Les places de toutes les machines.
#[derive(Debug, Default)]
pub struct Places {
    etat: Mutex<Etat>,
}

#[derive(Debug, Default)]
struct Etat {
    parc: Parc,
    /// Qui réveiller quand une demande en attente est servie.
    reveils: HashMap<String, oneshot::Sender<String>>,
    suite: u64,
}

impl Etat {
    fn reveiller(&mut self, servis: Vec<(String, String)>) {
        for (id, machine) in servis {
            if let Some(reveil) = self.reveils.remove(&id) {
                // Qui n'attend plus rend sa place de lui-même.
                let _ = reveil.send(machine);
            }
        }
    }
}

/// Ce que l'humain règle pour les cœurs ou la mémoire du serveur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offre {
    /// D'après l'ordinateur.
    Auto,
    /// Rien n'attend jamais pour cela.
    SansLimite,
    /// Des cœurs, ou des Mo.
    Valeur(u32),
}

/// Une machine, pour la choisir ou dire où elle en est.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EtatMachine {
    pub nom: String,
    pub allumee: bool,
}

/// Une place sur une machine, rendue quand on la lâche.
#[derive(Debug)]
pub struct Place {
    id: String,
    machine: String,
    places: Arc<Places>,
}

impl Place {
    pub fn machine(&self) -> &str {
        &self.machine
    }
}

/// Le temps d'un travail : la place ne compte plus ensuite, jusqu'au suivant.
#[derive(Debug)]
pub struct AuTravail<'a>(&'a Place);

impl Drop for AuTravail<'_> {
    fn drop(&mut self) {
        let mut etat = self.0.places.etat.lock().unwrap();
        etat.reveils.remove(&self.0.id);
        let servis = etat.parc.suspendre(&self.0.id);
        etat.reveiller(servis);
    }
}

impl Place {
    /// Compte la place le temps d'un travail, en attendant s'il le faut ;
    /// `dire` reçoit alors la raison.
    pub async fn travailler(&self, dire: impl Fn(&str)) -> Result<AuTravail<'_>, String> {
        let (raison, attente) = {
            let mut etat = self.places.etat.lock().unwrap();
            match etat.parc.reprendre(&self.id)? {
                Reponse::Place(_) => return Ok(AuTravail(self)),
                Reponse::Attente(raison) => {
                    let (reveil, attente) = oneshot::channel();
                    etat.reveils.insert(self.id.clone(), reveil);
                    (raison, attente)
                }
            }
        };
        // Abandonner l'attente remet la place au repos.
        let au_travail = AuTravail(self);
        dire(&raison);
        attente.await.map_err(|_| tr!("Attente abandonnée."))?;
        Ok(au_travail)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut etat = self.places.etat.lock().unwrap();
        etat.reveils.remove(&self.id);
        let servis = etat.parc.rendre(&self.id);
        etat.reveiller(servis);
    }
}

impl Places {
    /// Avec une seule machine, le serveur, et ce qu'elle offre.
    pub fn avec_serveur(coeurs: Offre, memoire: Offre) -> Self {
        let places = Self::default();
        places.regler_serveur(coeurs, memoire);
        places
    }

    /// Change ce que le serveur offre. En automatique : toute sa mémoire, et le
    /// double de ses cœurs, car un conteneur se sert rarement de tous les siens.
    pub fn regler_serveur(&self, coeurs: Offre, memoire: Offre) {
        let coeurs = match coeurs {
            Offre::Auto => {
                let n = std::thread::available_parallelism().map_or(1, |n| n.get());
                u32::try_from(n).unwrap_or(u32::MAX).saturating_mul(2000)
            }
            Offre::SansLimite => u32::MAX,
            Offre::Valeur(n) => n.saturating_mul(1000),
        };
        let memoire_mo = match memoire {
            Offre::Auto => memoire_du_pc().map_or(SANS_LIMITE_MO, |mo| mo.max(MEMOIRE_MIN_MO)),
            Offre::SansLimite => SANS_LIMITE_MO,
            Offre::Valeur(n) => n.into(),
        };
        let machine = Machine {
            coeurs: Coeurs::milliemes(coeurs),
            memoire_mo,
            gpu: true,
            allumee: true,
            plafonds: Default::default(),
            projets: None,
        };
        self.regler_machine(SERVEUR, machine)
            .expect("le nom du serveur est valable");
    }

    /// Ajoute une machine, ou change ce qu'elle offre.
    pub fn regler_machine(&self, nom: &str, machine: Machine) -> Result<(), String> {
        let mut etat = self.etat.lock().unwrap();
        let servis = etat.parc.regler_machine(nom, machine)?;
        etat.reveiller(servis);
        Ok(())
    }

    /// Plus rien ne part vers cette machine, jusqu'à ce qu'elle revienne.
    pub fn eteindre(&self, nom: &str) {
        self.etat.lock().unwrap().parc.couper(nom);
    }

    /// Retire une machine de la liste.
    pub fn oublier_machine(&self, nom: &str) {
        self.etat.lock().unwrap().parc.oublier_machine(nom);
    }

    pub fn machines(&self) -> Vec<EtatMachine> {
        let etat = self.etat.lock().unwrap();
        etat.parc
            .machines()
            .map(|(nom, m)| EtatMachine {
                nom: nom.into(),
                allumee: m.allumee,
            })
            .collect()
    }

    /// La machine éteinte sans laquelle ce choix ne mène nulle part.
    pub fn eteinte(&self, choix: &Choix) -> Option<String> {
        let Choix::Seulement(nom) = choix else {
            return None;
        };
        let etat = self.etat.lock().unwrap();
        let (_, m) = etat.parc.machines().find(|(n, _)| n == nom)?;
        (!m.allumee).then(|| nom.clone())
    }

    /// Prend une place, en l'attendant s'il le faut ; `dire` reçoit alors la
    /// raison. Abandonner l'attente retire la demande.
    pub async fn prendre(
        self: &Arc<Self>,
        demande: Demande,
        dire: impl Fn(&str),
    ) -> Result<Place, String> {
        let (mut place, attente) = {
            let mut etat = self.etat.lock().unwrap();
            etat.suite += 1;
            let id = etat.suite.to_string();
            let reponse = etat.parc.demander(&id, demande)?;
            let mut place = Place {
                id: id.clone(),
                machine: String::new(),
                places: Arc::clone(self),
            };
            match reponse {
                Reponse::Place(machine) => {
                    place.machine = machine;
                    return Ok(place);
                }
                Reponse::Attente(raison) => {
                    let (reveil, attente) = oneshot::channel();
                    etat.reveils.insert(id, reveil);
                    (place, (raison, attente))
                }
            }
        };
        let (raison, attente) = attente;
        dire(&raison);
        place.machine = attente.await.map_err(|_| tr!("Attente abandonnée."))?;
        Ok(place)
    }
}

/// Un petit serveur garde de quoi lancer un agent et une recette.
const MEMOIRE_MIN_MO: u64 = 2048;
/// Sans limite, ou quand la mémoire de l'ordinateur ne se lit pas.
const SANS_LIMITE_MO: u64 = 1 << 30;

/// Toute la mémoire de cet ordinateur, en Mo ; `None` si elle ne se lit pas.
pub fn memoire_du_pc() -> Option<u64> {
    memoire_mo(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

/// La mémoire totale, d'après `/proc/meminfo`.
fn memoire_mo(meminfo: &str) -> Option<u64> {
    let ligne = meminfo.lines().find_map(|l| l.strip_prefix("MemTotal:"))?;
    let ko: u64 = ligne.trim().strip_suffix("kB")?.trim().parse().ok()?;
    Some(ko / 1024)
}

impl RunOptions {
    /// La demande de ce lancement : ses limites deviennent un maximum.
    pub fn demande(&self, genre: Genre, agent: Option<&str>, image: &str, vie: Vie) -> Demande {
        let coeurs = self.cpus.as_deref().and_then(|c| c.parse::<f64>().ok());
        let memoire = self.memory.as_deref().and_then(|m| m.strip_suffix('m'));
        Demande {
            projet: self.project.clone(),
            agent: agent.map(Into::into),
            genre,
            image: image.into(),
            commande: Vec::new(),
            // Seul un agent sait travailler ailleurs : il dit sa machine.
            machine: Choix::Seulement(SERVEUR.into()),
            besoins: None,
            maximum: Maximum {
                coeurs: coeurs.and_then(|c| Coeurs::try_from(c).ok()),
                memoire_mo: memoire.and_then(|m| m.parse().ok()),
            },
            reseau: match self.network {
                NetworkPlan::Host => Reseau::Illimite,
                NetworkPlan::Filtered { .. } => Reseau::Filtre,
                NetworkPlan::Off => Reseau::Aucun,
            },
            vie,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn la_memoire_du_pc_se_lit() {
        let total = std::fs::read_to_string("/proc/meminfo").ok();
        let mo = memoire_du_pc();
        assert_eq!(mo, total.and_then(|t| memoire_mo(&t)));
        assert!(mo.is_none_or(|n| n > 100), "{mo:?}");
    }

    /// Un serveur où deux fils tiennent.
    fn petit() -> Arc<Places> {
        Arc::new(Places::avec_serveur(Offre::Valeur(1), Offre::Valeur(2048)))
    }

    fn demande() -> Demande {
        let options = RunOptions {
            project: "p".into(),
            ..Default::default()
        };
        options.demande(Genre::Fil, Some("a"), "i", Vie::Ouverte)
    }

    async fn vite<T>(f: impl Future<Output = T>) -> T {
        let delai = Duration::from_secs(10);
        tokio::time::timeout(delai, f).await.expect("trop long")
    }

    #[tokio::test]
    async fn une_place_rendue_sert_celui_qui_attend() {
        let places = petit();
        let muet = |r: &str| panic!("attente : {r}");
        let a = vite(places.prendre(demande(), muet)).await.unwrap();
        let _b = vite(places.prendre(demande(), muet)).await.unwrap();
        assert_eq!(a.machine(), SERVEUR);
        let (dit, entendu) = std::sync::mpsc::channel();
        let autres = Arc::clone(&places);
        let c = tokio::spawn(async move {
            autres
                .prendre(demande(), |r| dit.send(r.to_string()).unwrap())
                .await
        });
        let raison = vite(async {
            loop {
                if let Ok(r) = entendu.try_recv() {
                    break r;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        });
        assert_eq!(
            raison.await,
            "« serveur » n'a plus que 0 cœurs libres, il en faut 0,5"
        );
        drop(a);
        let c = vite(c).await.unwrap().unwrap();
        assert_eq!(c.machine(), SERVEUR);
    }

    #[tokio::test]
    async fn une_attente_abandonnee_ne_garde_rien() {
        let places = petit();
        let a = vite(places.prendre(demande(), |_| {})).await.unwrap();
        let b = vite(places.prendre(demande(), |_| {})).await.unwrap();
        let court = Duration::from_millis(20);
        let c = tokio::time::timeout(court, places.prendre(demande(), |_| {})).await;
        assert!(c.is_err());
        {
            let etat = places.etat.lock().unwrap();
            assert!(etat.reveils.is_empty() && etat.parc.en_attente().is_empty());
        }
        drop((a, b));
        let etat = places.etat.lock().unwrap();
        assert_eq!(etat.parc.pris(SERVEUR), (Coeurs::default(), 0));
    }

    #[tokio::test]
    async fn une_place_au_repos_sert_aux_autres_et_se_reprend() {
        let places = petit();
        let a = vite(places.prendre(demande(), |_| {})).await.unwrap();
        let b = vite(places.prendre(demande(), |_| {})).await.unwrap();
        // Déjà comptée : le travail part tout de suite, puis la laisse.
        let muet = |r: &str| panic!("attente : {r}");
        drop(vite(a.travailler(muet)).await.unwrap());
        let c = vite(places.prendre(demande(), muet)).await.unwrap();

        let dit = std::cell::RefCell::new(String::new());
        let reprise = a.travailler(|r| *dit.borrow_mut() = r.to_string());
        let court = tokio::time::timeout(Duration::from_millis(20), reprise).await;
        assert!(court.is_err());
        assert!(dit.borrow().contains("0 cœurs libres"), "{}", dit.borrow());
        // Attente abandonnée : elle ne prend pas la place qui se libère.
        assert!(places.etat.lock().unwrap().reveils.is_empty());
        drop(b);
        let pris = || places.etat.lock().unwrap().parc.pris(SERVEUR);
        assert_eq!(pris(), (Coeurs::milliemes(500), 1024));

        let d = vite(places.prendre(demande(), muet)).await.unwrap();
        let liberer = async {
            tokio::task::yield_now().await;
            drop(c);
        };
        let (reprise, ()) = vite(async { tokio::join!(a.travailler(|_| {}), liberer) }).await;
        assert_eq!(pris(), (Coeurs::milliemes(1000), 2048));
        drop((reprise, d));
        assert_eq!(pris(), (Coeurs::default(), 0));
    }

    #[tokio::test]
    async fn agrandir_une_machine_sert_l_attente_et_l_impossible_est_dit() {
        let places = Arc::new(Places::avec_serveur(Offre::Valeur(1), Offre::Valeur(1024)));
        let _a = vite(places.prendre(demande(), |_| {})).await.unwrap();
        let mut grosse = demande();
        let mut besoins = Genre::Bureau.besoins();
        besoins.gpu = true;
        besoins.memoire_mo = 1025;
        grosse.besoins = Some(besoins);
        let refus = vite(places.prendre(grosse, |_| {})).await.unwrap_err();
        assert!(refus.contains("il en faut 1 et 1025"), "{refus}");
        let plus = async {
            tokio::task::yield_now().await;
            let grand = Machine {
                coeurs: Coeurs::milliemes(1000),
                memoire_mo: 2048,
                gpu: false,
                allumee: true,
                plafonds: Default::default(),
                projets: None,
            };
            places.regler_machine(SERVEUR, grand).unwrap();
        };
        let (b, ()) = vite(async { tokio::join!(places.prendre(demande(), |_| {}), plus) }).await;
        assert!(b.is_ok());
    }

    #[test]
    fn une_machine_eteinte_ne_bloque_que_qui_ne_veut_qu_elle() {
        let places = petit();
        let pc = |allumee| Machine {
            coeurs: Coeurs::milliemes(1000),
            memoire_mo: 2048,
            gpu: false,
            allumee,
            plafonds: Default::default(),
            projets: None,
        };
        places.regler_machine("pc", pc(false)).unwrap();
        let etat = |nom: &str, allumee| EtatMachine {
            nom: nom.into(),
            allumee,
        };
        assert_eq!(places.machines(), [etat("pc", false), etat(SERVEUR, true)]);
        let seulement = |nom: &str| Choix::Seulement(nom.into());
        assert_eq!(places.eteinte(&seulement("pc")).as_deref(), Some("pc"));
        for autre in [
            Choix::Auto,
            Choix::Prefere("pc".into()),
            seulement(SERVEUR),
            seulement("partie"),
        ] {
            assert_eq!(places.eteinte(&autre), None, "{autre:?}");
        }
        places.regler_machine("pc", pc(true)).unwrap();
        assert_eq!(places.eteinte(&seulement("pc")), None);
        places.eteindre("pc");
        assert_eq!(places.eteinte(&seulement("pc")).as_deref(), Some("pc"));
        places.eteindre("inconnue");
        assert_eq!(places.machines().len(), 2);
        places.oublier_machine("pc");
        assert_eq!(places.machines().len(), 1);
    }

    #[test]
    fn le_serveur_offre_ce_que_l_humain_regle() {
        let places = Places::avec_serveur(Offre::Auto, Offre::Auto);
        let offre = || {
            let etat = places.etat.lock().unwrap();
            let (nom, m) = etat.parc.machines().next().unwrap();
            assert!(nom == SERVEUR && m.allumee);
            (m.coeurs.en_milliemes(), m.memoire_mo)
        };
        let coeurs = std::thread::available_parallelism().unwrap().get() as u32;
        let (c, m) = offre();
        assert_eq!(c, coeurs * 2000);
        assert!((MEMOIRE_MIN_MO..SANS_LIMITE_MO).contains(&m), "{m}");
        places.regler_serveur(Offre::SansLimite, Offre::SansLimite);
        assert_eq!(offre(), (u32::MAX, 1_073_741_824));
        places.regler_serveur(Offre::Valeur(3), Offre::Valeur(4096));
        assert_eq!(offre(), (3000, 4096));
        let texte = "MemFree: 1 kB\nMemTotal:       16384000 kB\n";
        assert_eq!(memoire_mo(texte), Some(16_000));
        assert_eq!(memoire_mo("MemTotal: beaucoup"), None);
    }

    #[tokio::test]
    async fn tous_les_projets_partagent_les_memes_places() {
        let agents = crate::Agents::new(".");
        let place = vite(agents.places().prendre(demande(), |_| {})).await;
        assert!(place.is_ok());
        let autre = agents.clone();
        let etat = autre.places().etat.lock().unwrap();
        assert_eq!(etat.parc.pris(SERVEUR), (Coeurs::milliemes(500), 1024));
    }

    #[test]
    fn les_limites_d_un_lancement_deviennent_un_maximum() {
        let mut o = RunOptions {
            project: "p".into(),
            cpus: Some("4".into()),
            memory: Some("4096m".into()),
            ..Default::default()
        };
        let d = o.demande(Genre::Fil, Some("a"), "img", Vie::Ouverte);
        assert_eq!((d.projet.as_str(), d.agent.as_deref()), ("p", Some("a")));
        assert_eq!(
            (d.image.as_str(), d.genre, d.vie),
            ("img", Genre::Fil, Vie::Ouverte)
        );
        assert_eq!(d.maximum.coeurs, Some(Coeurs::milliemes(4000)));
        assert_eq!(d.maximum.memoire_mo, Some(4096));
        assert_eq!(d.reseau, Reseau::Illimite);
        // Qui ne sait pas travailler ailleurs reste ici sans le demander.
        assert_eq!(d.machine, Choix::Seulement(SERVEUR.into()));
        (o.cpus, o.memory, o.network) = (None, None, NetworkPlan::Off);
        let d = o.demande(Genre::Outil, None, "img", Vie::Tour);
        assert_eq!((d.maximum, d.reseau), (Maximum::default(), Reseau::Aucun));
        o.network = NetworkPlan::Filtered {
            dir: "/x".into(),
            relays: vec![],
        };
        let d = o.demande(Genre::Outil, None, "img", Vie::Tour);
        assert_eq!(d.reseau, Reseau::Filtre);
    }
}
