//! Les bureaux Hublot vus du moteur (`docs/hublot.md`, § 6 et 7). Un **poste**
//! par carte tient seul le tunnel de l'écran : il partage la vidéo entre les
//! pages, garde la main, et y fait passer les agents. Les règles sont dans
//! `binome_hublot::partage` ; ici, ce qui relie.

pub(crate) mod outils;
pub(crate) mod vue;

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::Message;
use binome_core::Actor;
use binome_core::cartes::{self, ECRAN};
use binome_hublot::messages::{VersBureau, VersPage, borner_taille};
use binome_hublot::partage::{Occupe, Partage, Pour, Suite};
use binome_hublot::qualite::Qualite;
use binome_langue::tr;
use serde_json::Value;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;

use crate::cartes::backend::Usage;
use crate::cartes::tunnels::{Envoi, Interne, Reception, Recu};
use crate::chat::Instance;
use crate::reseau::Tache;
use crate::room::Room;

/// Ce qui attend de partir vers le bureau ; au-delà, il ne lit plus.
const VERS_BUREAU: usize = 4096;
/// Ce qu'une page peut avoir à lire, en octets, avant de sauter des images.
const RETARD_PAGE: usize = 4_194_304;
/// Ce qui change avec le temps (un agent qui a fini) se redit à ce rythme.
const REDIRE: Duration = Duration::from_secs(1);
/// Entre deux tunnels d'un même bureau.
const REPRISE: Duration = Duration::from_millis(50);

/// Les postes d'un projet, par carte.
#[derive(Default)]
pub(crate) struct Postes(Mutex<HashMap<String, (Arc<Poste>, Tache)>>);

pub(crate) struct Poste {
    carte: String,
    debut: Instant,
    vers: mpsc::Sender<VersBureau>,
    /// Le bureau est relié.
    ouvert: watch::Sender<bool>,
    dedans: Mutex<Dedans>,
}

#[derive(Default)]
struct Dedans {
    partage: Partage,
    pages: HashMap<u64, Sortie>,
    suivante: u64,
    agents: HashMap<u32, oneshot::Sender<VersPage>>,
    taille: Option<(u16, u16)>,
    /// Quelqu'un regarde en direct, ou a la main : le bureau ne s'éteint pas.
    usage: Option<Usage>,
}

/// Vers une page.
struct Sortie {
    vers: mpsc::UnboundedSender<Message>,
    attend: Arc<AtomicUsize>,
    /// Le dernier état qu'on lui a dit.
    dit: String,
}

impl Sortie {
    fn envoyer(&self, message: Message) {
        self.attend.fetch_add(poids(&message), Ordering::Relaxed);
        let _ = self.vers.send(message);
    }
}

fn poids(m: &Message) -> usize {
    match m {
        Message::Binary(b) => b.len(),
        _ => 0,
    }
}

/// Ce que reçoit une page affichée.
struct Entree {
    page: u64,
    arrivees: mpsc::UnboundedReceiver<Message>,
    attend: Arc<AtomicUsize>,
}

impl Entree {
    async fn suivante(&mut self) -> Option<Message> {
        self.arrivees.recv().await
    }

    fn partie(&self, poids: usize) {
        self.attend.fetch_sub(poids, Ordering::Relaxed);
    }
}

/// `"1280x800"`, dans l'état de la carte.
fn lire_taille(etat: &Value) -> Option<(u16, u16)> {
    let (l, h) = etat["taille"].as_str()?.split_once('x')?;
    let (l, h) = (l.parse().ok()?, h.parse().ok()?);
    let bonne = (320..=3840).contains(&l) && (240..=2160).contains(&h);
    bonne.then(|| borner_taille(l, h))
}

/// Ce que l'état de la carte règle sans rouvrir le bureau.
fn reglages(etat: &Value) -> ((u16, u16), Qualite) {
    let qualite = serde_json::from_value(etat["qualite"].clone());
    (
        lire_taille(etat).unwrap_or((1280, 800)),
        qualite.unwrap_or_default(),
    )
}

impl Poste {
    fn nouveau(carte: &str) -> (Arc<Poste>, mpsc::Receiver<VersBureau>) {
        let (vers, file) = mpsc::channel(VERS_BUREAU);
        let poste = Poste {
            carte: carte.into(),
            debut: Instant::now(),
            vers,
            ouvert: watch::Sender::new(false),
            dedans: Mutex::default(),
        };
        (Arc::new(poste), file)
    }

    fn maintenant(&self) -> u64 {
        self.debut.elapsed().as_millis() as u64
    }

    fn ouvert(&self) -> bool {
        *self.ouvert.borrow()
    }

    fn vers_le_bureau(&self, messages: impl IntoIterator<Item = VersBureau>) {
        if self.ouvert() {
            for m in messages {
                // Un bureau qui ne lit plus perd la suite.
                let _ = self.vers.try_send(m);
            }
        }
    }

    fn faire(&self, d: &Dedans, suite: Suite) {
        self.vers_le_bureau(suite.bureau);
        for (page, octets) in suite.pages {
            if let Some(p) = d.pages.get(&page) {
                p.envoyer(Message::Binary(octets.into()));
            }
        }
    }

    /// Change quelque chose, puis dit à chacun ce qui a changé.
    fn changer<T>(&self, room: &Room, f: impl FnOnce(&mut Dedans) -> T) -> T {
        let mut d = self.dedans.lock().unwrap();
        let rendu = f(&mut d);
        self.accorder(room, &mut d);
        rendu
    }

    fn accorder(&self, room: &Room, d: &mut MutexGuard<Dedans>) {
        let voulu = self.ouvert() && (d.partage.regarde() || d.partage.humain_a_la_main());
        if !voulu {
            d.usage = None;
        } else if d.usage.is_none() {
            d.usage = room.reveiller_backend(&self.carte).ok();
        }
        self.dire_etats(d);
        let agents: Vec<Instance> = d
            .partage
            .a_prevenir()
            .iter()
            .map(|a| Instance::de_cle(a))
            .collect();
        if !agents.is_empty() {
            room.chat().deliver(
                &Actor::system(),
                tr!("L'humain t'a rendu la main sur le bureau : regarde où il en est (voir_bureau) et continue."),
                &agents,
            );
        }
    }

    fn dire_etats(&self, d: &mut Dedans) {
        let (ouvert, maintenant) = (self.ouvert(), self.maintenant());
        let Dedans { partage, pages, .. } = d;
        for (page, sortie) in pages {
            let etat = partage.etat(*page, ouvert, maintenant).to_string();
            if etat != sortie.dit {
                sortie.envoyer(Message::Text(etat.clone().into()));
                sortie.dit = etat;
            }
        }
    }

    // ---- Les pages

    fn arriver(&self, room: &Room) -> Entree {
        self.changer(room, |d| {
            d.suivante += 1;
            let page = d.suivante;
            let (vers, arrivees) = mpsc::unbounded_channel();
            let attend = Arc::new(AtomicUsize::new(0));
            let sortie = Sortie {
                vers,
                attend: Arc::clone(&attend),
                dit: String::new(),
            };
            d.pages.insert(page, sortie);
            let etat = d.partage.arriver(page);
            // Le texte d'abord : la page n'écoute qu'un bureau qu'elle sait ouvert.
            self.dire_etats(d);
            if let Some(etat) = etat
                && self.ouvert()
            {
                d.pages[&page].envoyer(Message::Binary(etat.into()));
            }
            Entree {
                page,
                arrivees,
                attend,
            }
        })
    }

    fn partir(&self, room: &Room, page: u64) {
        self.changer(room, |d| {
            d.pages.remove(&page);
            let suite = d.partage.partir(page);
            self.faire(d, suite);
        });
    }

    /// Un message binaire d'une page. Illisible, il est ignoré.
    fn de_la_page(&self, room: &Room, page: u64, octets: &[u8]) {
        let Ok(message) = VersBureau::lire(octets) else {
            return;
        };
        if !self.ouvert() {
            return;
        }
        let maintenant = self.maintenant();
        // Les gestes et les accusés ne changent rien pour les autres.
        let regard = matches!(message, VersBureau::Regarder { .. } | VersBureau::Arreter);
        if regard {
            self.changer(room, |d| {
                let suite = d.partage.de_la_page(page, message, maintenant);
                self.faire(d, suite);
            });
        } else {
            let mut d = self.dedans.lock().unwrap();
            let suite = d.partage.de_la_page(page, message, maintenant);
            self.faire(&d, suite);
        }
    }

    fn main(&self, room: &Room, page: u64, prendre: bool, nom: &str) {
        self.changer(room, |d| {
            let messages = if prendre {
                d.partage.prendre(page, nom)
            } else {
                d.partage.rendre(page)
            };
            self.vers_le_bureau(messages);
        });
    }

    // ---- Le bureau

    fn du_bureau(&self, octets: Bytes) {
        let mut d = self.dedans.lock().unwrap();
        match d.partage.du_bureau(&octets) {
            Pour::Pages(pages) => {
                for page in pages {
                    let Some(p) = d.pages.get(&page) else {
                        continue;
                    };
                    if p.attend.load(Ordering::Relaxed) > RETARD_PAGE {
                        d.partage.deborde(page);
                    } else {
                        p.envoyer(Message::Binary(octets.clone()));
                    }
                }
            }
            Pour::Une(page, octets) => {
                if let Some(p) = d.pages.get(&page) {
                    p.envoyer(Message::Binary(octets.into()));
                }
            }
            Pour::Agent(id, reponse) => {
                if let Some(attend) = d.agents.remove(&id) {
                    let _ = attend.send(reponse);
                }
            }
            Pour::Personne => {}
        }
    }

    fn basculer(&self, room: &Room, ouvert: bool) {
        self.changer(room, |d| {
            self.ouvert.send_replace(ouvert);
            // Ce que des agents attendaient ne viendra plus.
            d.agents.clear();
            d.taille = None;
            if ouvert {
                d.partage.ouvrir();
                self.regler(room, d);
            }
        });
    }

    /// L'état de la carte a pu changer.
    fn regler(&self, room: &Room, d: &mut Dedans) {
        let Ok(c) = room.read(|doc| cartes::lire(doc, &self.carte)) else {
            return;
        };
        let (taille, qualite) = reglages(&Value::Object(c.etat));
        self.vers_le_bureau(d.partage.regler(qualite));
        if d.taille.replace(taille) != Some(taille) {
            self.vers_le_bureau([VersBureau::Taille {
                largeur: taille.0.into(),
                hauteur: taille.1.into(),
            }]);
        }
    }

    // ---- Les agents

    /// Prend la main pour cet agent, ou dit qui l'a.
    fn agir(&self, room: &Room, agent: &Instance) -> Result<(), Occupe> {
        let maintenant = self.maintenant();
        self.changer(room, |d| d.partage.agir(&agent.cle(), maintenant))
    }

    /// La taille de l'écran, si le bureau est ouvert.
    fn taille(&self) -> Option<(u16, u16)> {
        let d = self.dedans.lock().unwrap();
        self.ouvert().then(|| d.partage.taille()).flatten()
    }

    fn servir(&self, room: &Room, agent: &Instance) {
        let maintenant = self.maintenant();
        self.changer(room, |d| d.partage.servir(&agent.cle(), maintenant));
    }

    /// Demande quelque chose au bureau, et attend sa réponse.
    async fn demander(
        &self,
        faire: impl FnOnce(u32) -> VersBureau,
        delai: Duration,
    ) -> Result<VersPage, String> {
        let (vers, reponse) = oneshot::channel();
        {
            let mut d = self.dedans.lock().unwrap();
            if !self.ouvert() {
                return Err(tr!("Le bureau s'est fermé.").into());
            }
            let id = d.partage.demande_d_agent();
            d.agents.insert(id, vers);
            self.vers_le_bureau([faire(id)]);
        }
        match tokio::time::timeout(delai, reponse).await {
            Ok(Ok(VersPage::Reponse {
                erreur: Some(e), ..
            })) => Err(e),
            Ok(Ok(m)) => Ok(m),
            Ok(Err(_)) => Err(tr!("Le bureau s'est fermé avant de répondre.").into()),
            Err(_) => Err(tr!("Le bureau ne répond pas.").into()),
        }
    }
}

/// Tient le tunnel de l'écran tant que la carte est un bureau.
async fn tenir(room: Weak<Room>, poste: Arc<Poste>, mut file: mpsc::Receiver<VersBureau>) {
    loop {
        let Some(salle) = room.upgrade() else { return };
        if let Some(bout) = Interne::ouvrir(&salle, &poste.carte, ECRAN) {
            drop(salle);
            let (envoi, reception) = bout.separer();
            tokio::select! {
                () = emettre(&envoi, &mut file) => {}
                () = recevoir(&room, &poste, reception) => {}
            }
        } else if salle.is_closed() || salle.bureau(&poste.carte).is_err() {
            salle.postes.0.lock().unwrap().remove(&poste.carte);
            return;
        } else {
            drop(salle);
            tokio::time::sleep(REDIRE).await;
            continue;
        }
        let Some(salle) = room.upgrade() else { return };
        poste.basculer(&salle, false);
        drop(salle);
        // Un tunnel qui ne fait que s'ouvrir et se fermer n'occupe pas le moteur.
        tokio::time::sleep(REPRISE).await;
    }
}

async fn emettre(envoi: &Envoi, file: &mut mpsc::Receiver<VersBureau>) {
    while let Some(m) = file.recv().await {
        if !envoi.envoyer(m.en_octets().into()).await {
            return;
        }
    }
}

async fn recevoir(room: &Weak<Room>, poste: &Poste, mut reception: Reception) {
    let mut redire = tokio::time::interval(REDIRE);
    loop {
        tokio::select! {
            r = reception.suivant() => match r {
                None => return,
                Some(Recu::Message(m)) => poste.du_bureau(m),
                Some(Recu::Ouvert(oui)) => {
                    let Some(salle) = room.upgrade() else { return };
                    poste.basculer(&salle, oui);
                }
            },
            _ = redire.tick() => poste.dire_etats(&mut poste.dedans.lock().unwrap()),
        }
    }
}

impl Room {
    /// La carte est-elle un bureau ?
    fn bureau(&self, carte: &str) -> Result<(), String> {
        match self.read(|doc| cartes::lire(doc, carte)) {
            Ok(c) if c.manifeste.est_hublot() => Ok(()),
            Ok(_) => Err(tr!("Cette carte n'est pas un bureau Hublot.").into()),
            Err(e) => Err(e.to_string()),
        }
    }

    /// Le poste d'une carte Hublot.
    pub(crate) fn poste(&self, carte: &str) -> Result<Arc<Poste>, String> {
        self.bureau(carte)?;
        let room = self.me.upgrade().filter(|r| !r.is_closed());
        let room = room.ok_or(tr!("Le projet est fermé."))?;
        let mut postes = self.postes.0.lock().unwrap();
        if let Some((poste, _)) = postes.get(carte) {
            return Ok(Arc::clone(poste));
        }
        let (poste, file) = Poste::nouveau(carte);
        let tache = Tache::lancer(tenir(Arc::downgrade(&room), Arc::clone(&poste), file));
        postes.insert(carte.into(), (Arc::clone(&poste), tache));
        Ok(poste)
    }

    /// L'état d'une carte a changé : son bureau suit ses réglages.
    pub(crate) fn regler_bureau(&self, carte: &str) {
        let poste = {
            let postes = self.postes.0.lock().unwrap();
            postes.get(carte).map(|(p, _)| Arc::clone(p))
        };
        if let Some(poste) = poste {
            poste.changer(self, |d| poste.regler(self, d));
        }
    }
}

#[cfg(test)]
mod tests {
    use binome_agents::{Agents, Search};

    use super::*;

    /// Un bureau et une page qui le regarde en direct.
    fn regarde() -> (Arc<Poste>, Entree) {
        let (poste, _) = Poste::nouveau("bureau");
        let (vers, arrivees) = mpsc::unbounded_channel();
        let attend = Arc::new(AtomicUsize::new(0));
        let entree = Entree {
            page: 1,
            arrivees,
            attend: Arc::clone(&attend),
        };
        let sortie = Sortie {
            vers,
            attend,
            dit: String::new(),
        };
        let mut d = poste.dedans.lock().unwrap();
        d.pages.insert(1, sortie);
        d.partage.arriver(1);
        let regarder = VersBureau::Regarder {
            codecs: vec![binome_hublot::messages::Codec::H264],
            qualite: Qualite::default(),
        };
        d.partage.de_la_page(1, regarder, 0);
        drop(d);
        (poste, entree)
    }

    /// Un projet et sa carte Hublot.
    pub(super) fn projet_avec_bureau(dossier: &std::path::Path) -> (Arc<Room>, String) {
        let store = binome_store::Store::open(dossier).unwrap();
        let id = store.create_project("Projet").unwrap().id;
        // Sans moteur de conteneurs, même s'il y en a un sur la machine.
        let agents = Agents::with_search(store.root(), Search::default());
        let etat = crate::AppState::with_agents(store, "jeton", agents);
        let room = etat.room(&id).unwrap();
        let carte = room
            .edit(&Actor::system(), "carte", |doc| {
                let hublot = serde_json::json!({ "backend": { "hublot": {} }, "tunnels": { "ecran": "complet" } });
                let m = cartes::Manifest::lire(&hublot).unwrap();
                let place = (0.0, 0.0, 10.0, 10.0);
                cartes::creer(doc, "root", place, "t", &Default::default(), &m, None)
            })
            .unwrap();
        (room, carte)
    }

    /// Une image clé de cette taille.
    fn image(octets: usize) -> Bytes {
        let mut m = vec![0; octets];
        m[0] = 1;
        m[2] = 1;
        m.into()
    }

    #[test]
    fn a_page_that_reads_too_slowly_skips_images_then_comes_back() {
        let (poste, mut entree) = regarde();
        // Juste à la limite, elle suit encore ; au-delà, elle saute.
        for octets in [RETARD_PAGE, 100, 200] {
            poste.du_bureau(image(octets));
        }
        let mut recues = Vec::new();
        while let Ok(m) = entree.arrivees.try_recv() {
            recues.push(poids(&m));
        }
        assert_eq!(recues, [RETARD_PAGE, 100]);

        // Tout est parti : elle dit où elle en est, et reprend à une image clé.
        recues.into_iter().for_each(|n| entree.partie(n));
        let recu = VersBureau::Recu {
            numero: 2,
            octets: 100,
            ms: 1,
        };
        poste.dedans.lock().unwrap().partage.de_la_page(1, recu, 1);
        poste.du_bureau(image(300));
        assert_eq!(entree.arrivees.try_recv().map(|m| poids(&m)), Ok(300));
        assert_eq!(poids(&Message::Text("état".into())), 0);
    }

    #[test]
    fn the_time_of_a_desk_counts_from_its_opening() {
        let avant = Duration::from_secs(5);
        let (poste, _) = Poste::nouveau("bureau");
        let mut poste = Arc::into_inner(poste).unwrap();
        poste.debut = Instant::now().checked_sub(avant).unwrap();
        assert!((5000..60_000).contains(&poste.maintenant()));
    }

    #[test]
    fn a_screen_out_of_bounds_is_not_taken() {
        let taille = |t: &str| lire_taille(&serde_json::json!({ "taille": t }));
        assert_eq!(taille("1024x769"), Some((1024, 768)));
        for bonne in ["320x240", "3840x2160"] {
            assert!(taille(bonne).is_some(), "{bonne}");
        }
        for t in [
            "318x800",
            "1280x238",
            "3842x800",
            "1280x2162",
            "1280",
            "axb",
        ] {
            assert_eq!(taille(t), None, "{t}");
        }
    }

    #[tokio::test]
    async fn a_desk_stays_awake_while_someone_watches_or_holds_it() {
        let dossier = tempfile::tempdir().unwrap();
        let (room, carte) = projet_avec_bureau(dossier.path());
        let (poste, _) = Poste::nouveau(&carte);
        let tenu = || poste.dedans.lock().unwrap().usage.is_some();
        let entree = poste.arriver(&room);
        assert_ne!(poste.arriver(&room).page, entree.page);
        let dire = |m: VersBureau| poste.de_la_page(&room, entree.page, &m.en_octets());
        let regarder = || VersBureau::Regarder {
            codecs: vec![binome_hublot::messages::Codec::H264],
            qualite: Qualite::default(),
        };
        // Fermé, il n'y a rien à tenir.
        poste.main(&room, entree.page, true, "Maître");
        assert!(!tenu());
        poste.main(&room, entree.page, false, "Maître");
        poste.ouvert.send_replace(true);
        poste.changer(&room, |_| ());
        assert!(!tenu());
        dire(regarder());
        assert!(tenu());
        dire(VersBureau::Arreter);
        assert!(!tenu());
        poste.main(&room, entree.page, true, "Maître");
        assert!(tenu());
        poste.partir(&room, entree.page);
        assert!(!tenu());
    }

    #[tokio::test]
    async fn the_desk_of_a_deleted_card_goes_away() {
        let dossier = tempfile::tempdir().unwrap();
        let (room, carte) = projet_avec_bureau(dossier.path());
        room.poste(&carte).unwrap();
        let postes = || room.postes.0.lock().unwrap().len();
        assert_eq!(postes(), 1);
        room.edit(&Actor::system(), "effacer", |doc| {
            binome_core::ops::delete_element(doc, &carte)
        })
        .unwrap();
        for _ in 0..100 {
            if postes() == 0 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("le poste reste après sa carte");
    }
}
