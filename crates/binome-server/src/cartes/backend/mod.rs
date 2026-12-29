//! Le back-end d'une carte (voir `docs/back-end.md`) : quand il démarre, quand
//! il s'arrête, et qui l'appelle. Son lancement est dans `chat/backend.rs`, ses
//! messages dans `messages.rs`.

pub(crate) mod api;
mod journal;
mod messages;
mod vie;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use binome_core::bus::Evenement;
use binome_core::cartes::{self, Backend, Carte};
use binome_core::protocol::ServerMsg;
use binome_langue::tr;
use binome_machines::Vie;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, oneshot, watch};

use crate::bus::Refus;
use crate::reseau::Tache;
use crate::room::{ENGINE_CONN, Room};
use journal::Journal;

/// Un appel : dix secondes si la carte ne dit rien, dix minutes au plus.
const DELAI: u64 = 10_000;
const DELAI_BORNES: std::ops::RangeInclusive<u64> = 100..=600_000;
/// Le temps qu'une page laisse à son back-end pour démarrer : construire l'image
/// prend parfois quelques minutes, et l'humain a peut-être à accepter ses droits.
pub(crate) const PATIENCE: Duration = Duration::from_secs(600);
/// Les appels sans réponse à un même back-end.
const APPELS_MAX: usize = 100;
/// Les questions du bus gardées pendant qu'il démarre.
const QUESTIONS_MAX: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Phase {
    /// Il partira au premier besoin.
    Arrete,
    /// Il attend l'accord de l'humain.
    Accord,
    Preparation,
    Marche,
    /// Il s'est arrêté trop de fois, ou n'a pas pu partir.
    Echec,
    Refuse,
}

impl Phase {
    /// Il ne repartira que si l'on change son code, ou si l'humain le demande.
    fn bloquee(self) -> bool {
        matches!(self, Phase::Echec | Phase::Refuse)
    }
}

/// Où il en est, tel que l'interface le reçoit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Etat {
    pub(crate) phase: Phase,
    /// L'étape en cours, ou pourquoi il ne tourne pas.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) raison: String,
}

impl Etat {
    fn nouveau(phase: Phase, raison: impl Into<String>) -> Etat {
        Etat {
            phase,
            raison: raison.into(),
        }
    }

    /// En mots, pour un agent.
    pub(crate) fn decrire(&self) -> String {
        let dit = match self.phase {
            Phase::Arrete if self.raison.is_empty() => tr!("arrêté, il partira au premier besoin"),
            Phase::Arrete => tr!("arrêté"),
            Phase::Accord => tr!("attend l'accord de l'humain"),
            Phase::Preparation => tr!("démarre"),
            Phase::Marche => tr!("en marche"),
            Phase::Echec => tr!("en échec"),
            Phase::Refuse => tr!("l'humain a refusé ses droits"),
        };
        if self.raison.is_empty() {
            dit.into()
        } else {
            format!("{dit} : {}", self.raison.trim_end_matches('.'))
        }
    }
}

/// Garde une question de plus pour un back-end qui n'écoute pas encore ; au-delà
/// de la limite, elle se perd.
fn garder<T>(questions: &mut Vec<T>, question: T) {
    if questions.len() < QUESTIONS_MAX {
        questions.push(question);
    }
}

type Reponse = Result<Value, String>;

/// Un back-end qui tourne, ou va le faire.
pub(crate) struct Vivant {
    carte: String,
    etat: watch::Sender<Etat>,
    /// Sa carte a changé, ou il faut l'arrêter (`true`).
    ordre: watch::Sender<bool>,
    /// Vers sa socket, une fois qu'il s'y est connecté.
    lien: watch::Sender<Option<mpsc::Sender<String>>>,
    appels: Mutex<HashMap<u64, oneshot::Sender<Reponse>>>,
    suite: AtomicU64,
    abonnes: Mutex<HashSet<String>>,
    questions: Mutex<Vec<Evenement>>,
    usages: Mutex<Usages>,
}

struct Usages {
    nombre: usize,
    dernier: Instant,
}

impl Usages {
    fn au_repos(&self, maintenant: Instant, veille: Duration) -> bool {
        self.nombre == 0 && maintenant.saturating_duration_since(self.dernier) >= veille
    }
}

impl Vivant {
    fn nouveau(carte: &str) -> Arc<Vivant> {
        Arc::new(Vivant {
            carte: carte.to_string(),
            etat: watch::Sender::new(Etat::nouveau(Phase::Preparation, "")),
            ordre: watch::Sender::new(false),
            lien: watch::Sender::new(None),
            appels: Mutex::default(),
            suite: AtomicU64::new(1),
            abonnes: Mutex::default(),
            questions: Mutex::default(),
            usages: Mutex::new(Usages {
                nombre: 0,
                dernier: Instant::now(),
            }),
        })
    }

    pub(crate) fn etat(&self) -> Etat {
        self.etat.borrow().clone()
    }

    fn servi(&self) {
        self.usages.lock().unwrap().dernier = Instant::now();
    }

    fn arreter(&self) {
        self.ordre.send_replace(true);
    }

    fn revoir(&self) {
        self.ordre.send_modify(|_| {});
    }

    /// Envoie sans attendre : un back-end qui ne lit plus perd l'événement.
    fn envoyer(&self, message: &Value) {
        if let Some(lien) = &*self.lien.borrow() {
            let _ = lien.try_send(message.to_string());
        }
    }

    /// Le back-end est parti : ce qu'on lui demandait échoue, sans être rejoué.
    /// Un appel arrivé depuis attend le lancement suivant.
    fn couper(&self) {
        if self.lien.send_replace(None).is_none() {
            return;
        }
        self.abonnes.lock().unwrap().clear();
        for (_, reponse) in self.appels.lock().unwrap().drain() {
            let _ = reponse.send(Err(tr!("Le back-end s'est arrêté pendant l'appel.").into()));
        }
    }
}

/// Tant qu'il est gardé, le back-end ne s'arrête pas faute d'usage.
pub(crate) struct Usage(Arc<Vivant>);

impl Usage {
    fn de(v: &Arc<Vivant>) -> Usage {
        v.usages.lock().unwrap().nombre += 1;
        Usage(Arc::clone(v))
    }
}

impl Drop for Usage {
    fn drop(&mut self) {
        let mut u = self.0.usages.lock().unwrap();
        u.nombre -= 1;
        u.dernier = Instant::now();
    }
}

/// Ceux d'un projet.
#[derive(Default)]
pub(crate) struct Backends {
    vivants: Mutex<HashMap<String, (Arc<Vivant>, Tache)>>,
    journaux: Mutex<HashMap<String, Journal>>,
    /// Ceux que l'humain a arrêtés : ils attendent qu'il les relance.
    suspendus: Mutex<HashSet<String>>,
}

impl Backends {
    fn vivant(&self, carte: &str) -> Option<Arc<Vivant>> {
        let vivants = self.vivants.lock().unwrap();
        vivants.get(carte).map(|(v, _)| Arc::clone(v))
    }

    fn noter(&self, carte: &str, ligne: &str) {
        let mut journaux = self.journaux.lock().unwrap();
        journaux
            .entry(carte.to_string())
            .or_default()
            .ajouter(ligne);
    }

    pub(crate) fn fin_du_journal(&self, carte: &str, n: usize) -> String {
        let journaux = self.journaux.lock().unwrap();
        journaux.get(carte).map(|j| j.fin(n)).unwrap_or_default()
    }

    pub(crate) fn journal(&self, carte: &str) -> String {
        let journaux = self.journaux.lock().unwrap();
        journaux.get(carte).map(Journal::texte).unwrap_or_default()
    }
}

/// Le nom du dossier de la carte. Son id vient du document : il ne fait pas un
/// chemin.
fn cle(carte: &str) -> String {
    let octets = Sha256::digest(carte);
    octets[..16].iter().map(|o| format!("{o:02x}")).collect()
}

/// Ce qui, en changeant, demande un nouveau conteneur.
fn empreinte(c: &Carte) -> String {
    let manifeste = c.manifeste.json();
    json!([manifeste["backend"], manifeste["tunnels"], c.code.backend]).to_string()
}

/// Les droits que l'humain n'a pas encore permis, ou `Err` : ceux qu'il refuse.
fn droits_manquants(c: &Carte, b: &Backend) -> Result<Vec<String>, Vec<String>> {
    let (refuses, reste): (Vec<_>, Vec<_>) = (b.droits().into_iter())
        .filter(|d| !c.backend_accorde.contains(d))
        .partition(|d| c.backend_refuse.contains(d));
    if refuses.is_empty() {
        Ok(reste)
    } else {
        Err(refuses)
    }
}

/// Un droit, dit à l'humain.
fn droit_en_mots(droit: &str) -> String {
    match droit.split_once(':') {
        Some(("image", image)) => tr!("lancer l'image « {image} »"),
        Some(("paquets", paquets)) => {
            tr!("installer dans son bureau {}", paquets.replace(' ', ", "))
        }
        Some(("projet", "lire")) => tr!("lire le dossier du projet").into(),
        Some(("projet", _)) => tr!("lire et modifier le dossier du projet").into(),
        _ if droit == "reseau" => tr!("utiliser le réseau du projet").into(),
        _ => tr!("tourner même quand le projet est fermé").into(),
    }
}

impl Room {
    fn backend_de(&self, carte: &str) -> Option<(Carte, Backend)> {
        let c = self.read(|doc| cartes::lire(doc, carte)).ok()?;
        let b = c.manifeste.backend.clone()?;
        Some((c, b))
    }

    /// Le back-end de la carte, démarré s'il ne l'est pas. À garder tant qu'on
    /// s'en sert.
    pub(crate) fn reveiller_backend(&self, carte: &str) -> Result<Usage, String> {
        if self.backend_de(carte).is_none() {
            return Err(tr!("Cette carte n'a pas de back-end : ajoute « backend » à son manifeste et son code dans le champ backend.").into());
        }
        let (Some(room), false) = (self.me.upgrade(), self.fige()) else {
            return Err(tr!("Le back-end ne part pas : le projet est archivé ou fermé.").into());
        };
        if self.backends.suspendus.lock().unwrap().contains(carte) {
            return Err(tr!(
                "Le back-end a été arrêté à la main : relance-le depuis l'éditeur de la carte."
            )
            .into());
        }
        let mut vivants = self.backends.vivants.lock().unwrap();
        if let Some((v, _)) = vivants.get(carte) {
            let etat = v.etat();
            if etat.phase.bloquee() {
                return Err(tr!("Le back-end ne tourne pas : {}.", etat.decrire()));
            }
            if etat.phase != Phase::Arrete {
                return Ok(Usage::de(v));
            }
        }
        let v = Vivant::nouveau(carte);
        let usage = Usage::de(&v);
        let tache = Tache::lancer(vie::vivre(Arc::downgrade(&room), Arc::clone(&v)));
        vivants.insert(carte.to_string(), (v, tache));
        Ok(usage)
    }

    /// Appelle la fonction `nom` du back-end (`binome.backend.appeler`). `delai`
    /// part quand il tourne : le préparer se compte à part, dans `patience`.
    pub(crate) async fn appeler_backend(
        &self,
        carte: &str,
        nom: &str,
        donnees: Value,
        delai: Option<u64>,
        patience: Duration,
    ) -> Result<Value, Refus> {
        let delai = delai.unwrap_or(DELAI);
        if !DELAI_BORNES.contains(&delai) {
            return Err(Refus::Invalide(
                tr!("Le délai d'un appel va de 100 à 600000 millisecondes.").into(),
            ));
        }
        let usage = self.reveiller_backend(carte).map_err(Refus::Interdit)?;
        let v = &usage.0;
        let (n, reponse) = {
            let mut appels = v.appels.lock().unwrap();
            if appels.len() >= APPELS_MAX {
                return Err(Refus::Debit(tr!(
                    "Trop d'appels sans réponse : {APPELS_MAX} au plus."
                )));
            }
            let (tx, rx) = oneshot::channel();
            let n = v.suite.fetch_add(1, Ordering::Relaxed);
            appels.insert(n, tx);
            (n, rx)
        };
        let _attente = AppelEnCours(v, n);
        let appel = json!({ "n": n, "op": "appel", "args": { "nom": nom, "donnees": donnees } });
        let tard = |t: Duration| {
            Refus::SansReponse(tr!(
                "Pas de réponse du back-end à « {nom} » après {} s ({}).",
                t.as_secs_f64(),
                v.etat().decrire()
            ))
        };
        let pret = async {
            let mut lien = v.lien.subscribe();
            let mut etat = v.etat.subscribe();
            tokio::select! {
                l = lien.wait_for(Option::is_some) => l.ok().and_then(|l| l.clone()),
                _ = etat.wait_for(|e| e.phase.bloquee() || e.phase == Phase::Arrete) => None,
            }
        };
        let pret = tokio::time::timeout(patience, pret).await;
        let Some(pret) = pret.map_err(|_| tard(patience))? else {
            return Err(Refus::Echec(tr!(
                "Le back-end ne tourne pas : {}.",
                v.etat().decrire()
            )));
        };
        let echange = async {
            // Un back-end qui ne lit plus fait attendre ici, dans le même délai.
            let _ = pret.send(appel.to_string()).await;
            match reponse.await {
                Ok(r) => r.map_err(Refus::Echec),
                Err(_) => Err(Refus::Echec(tr!("Le back-end s'est arrêté.").into())),
            }
        };
        let delai = Duration::from_millis(delai);
        let fini = tokio::time::timeout(delai, echange).await;
        fini.unwrap_or_else(|_| Err(tard(delai)))
    }

    /// Une page montre la carte : son back-end reste, ou démarre.
    pub(crate) fn backend_vu(&self, carte: &str) {
        // Dire qu'il est là suffit : l'usage compte à partir de maintenant.
        let _ = self.reveiller_backend(carte);
    }

    /// Où en est le back-end de la carte ; `None` : elle n'en a pas.
    pub(crate) fn etat_backend(&self, carte: &str) -> Option<Etat> {
        self.backend_de(carte)?;
        if let Some(v) = self.backends.vivant(carte)
            && v.etat().phase != Phase::Arrete
        {
            return Some(v.etat());
        }
        let a_la_main = self.backends.suspendus.lock().unwrap().contains(carte);
        let raison = if a_la_main { tr!("à la main") } else { "" };
        Some(Etat::nouveau(Phase::Arrete, raison))
    }

    /// Il attend quelqu'un : un accord, un autre code, une relance.
    pub(crate) fn backend_bloque(&self, carte: &str) -> bool {
        self.etat_backend(carte)
            .is_none_or(|e| e.phase.bloquee() || e.phase == Phase::Arrete)
    }

    /// Le repart de zéro, à la demande de l'humain ou de l'agent.
    pub(crate) async fn redemarrer_backend(&self, carte: &str) -> Result<(), String> {
        self.arreter_backend(carte).await;
        self.backends.suspendus.lock().unwrap().remove(carte);
        self.reveiller_backend(carte).map(drop)
    }

    /// L'humain l'arrête : il ne repart qu'à sa demande, ou avec un autre code.
    pub(crate) async fn suspendre_backend(&self, carte: &str) {
        let suspendus = || self.backends.suspendus.lock().unwrap();
        suspendus().insert(carte.to_string());
        self.arreter_backend(carte).await;
        self.dire_backend(carte);
    }

    pub(crate) async fn arreter_backend(&self, carte: &str) {
        let Some(v) = self.backends.vivant(carte) else {
            return;
        };
        v.arreter();
        let mut etat = v.etat.subscribe();
        let fini = etat.wait_for(|e| e.phase == Phase::Arrete || e.phase.bloquee());
        let _ = tokio::time::timeout(vie::ARRET, fini).await;
        let mut vivants = self.backends.vivants.lock().unwrap();
        if vivants.get(carte).is_some_and(|(x, _)| Arc::ptr_eq(x, &v)) {
            vivants.remove(carte);
        }
    }

    /// Le code ou le manifeste d'une carte a changé.
    pub(crate) fn backend_change(&self, carte: &str, c: &Carte) {
        self.noter_effacee(carte, false);
        self.noter_les_permanents();
        self.backends.suspendus.lock().unwrap().remove(carte);
        if let Some(v) = self.backends.vivant(carte) {
            if v.etat().phase.bloquee() {
                // Un nouveau code a droit à un nouvel essai.
                self.backends.vivants.lock().unwrap().remove(carte);
                self.dire_backend(carte);
            } else {
                v.revoir();
                return;
            }
        }
        let vie = c.manifeste.backend.as_ref().map(|b| b.vie);
        // Poser un bureau l'allume.
        if matches!(vie, Some(Vie::Ouverte | Vie::Toujours)) || c.manifeste.est_hublot() {
            self.backend_vu(carte);
        } else if vie.is_some() {
            self.dire_backend(carte);
        }
    }

    /// La carte est effacée : son back-end s'arrête. Ses données restent 30 jours,
    /// au cas où l'humain annulerait.
    pub(crate) fn backend_efface(&self, carte: &str) {
        if let Some(v) = self.backends.vivant(carte) {
            v.arreter();
        }
        self.noter_effacee(carte, true);
        self.noter_les_permanents();
    }

    fn noter_effacee(&self, carte: &str, oui: bool) {
        let dossier = crate::chat::backend::dossier(self.chat().store(), &self.id);
        if let Err(e) = crate::chat::backend::noter_effacee(&dossier.join(cle(carte)), oui) {
            tracing::warn!("données du back-end de la carte {carte} : {e}");
        }
    }

    /// L'état partagé d'une carte a changé : son back-end le voit comme sa page.
    pub(crate) fn etat_pour_backend(&self, carte: &str) {
        let Some(v) = self.backends.vivant(carte) else {
            return;
        };
        if let Ok(c) = self.read(|doc| cartes::lire(doc, carte)) {
            v.envoyer(&json!({ "evenement": "etat", "etat": c.etat }));
        }
    }

    /// Un événement du bus pour ces cartes. Une question réveille le back-end
    /// qui pourrait y répondre.
    pub(crate) fn evenement_pour_backends(&self, e: &Evenement, cartes: &[Carte], pour: &[String]) {
        let avec = cartes.iter().filter(|c| c.manifeste.backend.is_some());
        for c in avec.filter(|c| pour.contains(&c.element.id)) {
            let id = &c.element.id;
            if e.appel {
                self.backend_vu(id);
            }
            let Some(v) = self.backends.vivant(id) else {
                continue;
            };
            // Tenu jusqu'au bout : un back-end qui écoute au même instant trouve la
            // question déjà gardée.
            let abonnes = v.abonnes.lock().unwrap();
            if abonnes.contains(&e.sujet) {
                v.envoyer(&json!({ "evenement": "bus", "bus": e }));
            } else if e.appel {
                garder(&mut v.questions.lock().unwrap(), e.clone());
            }
        }
    }

    /// Le back-end de chaque carte qui doit tourner sans être regardé.
    pub(crate) fn lancer_les_backends(&self) {
        self.noter_les_permanents();
        for c in self.read(binome_core::bus::cartes_du_projet) {
            let vie = c.manifeste.backend.as_ref().map(|b| b.vie);
            if matches!(vie, Some(Vie::Ouverte | Vie::Toujours)) {
                self.backend_vu(&c.element.id);
            }
        }
    }

    fn noter_les_permanents(&self) {
        let cartes = self.read(binome_core::bus::cartes_du_projet);
        let mut vies = cartes
            .iter()
            .filter_map(|c| Some(c.manifeste.backend.as_ref()?.vie));
        if let Err(e) = self
            .chat()
            .noter_permanent(vies.any(|v| v == Vie::Toujours))
        {
            tracing::warn!("back-ends permanents non notés : {e}");
        }
    }

    /// Arrête tout (arrêt d'urgence, archivage, fermeture).
    pub(crate) fn arreter_backends(&self) {
        for (v, _) in self.backends.vivants.lock().unwrap().values() {
            v.arreter();
        }
    }

    /// Arrêt d'urgence : aucun ne repart de lui-même, page affichée ou non.
    pub(crate) fn suspendre_les_backends(&self) {
        let cartes: Vec<String> = {
            let vivants = self.backends.vivants.lock().unwrap();
            vivants.keys().cloned().collect()
        };
        self.backends.suspendus.lock().unwrap().extend(cartes);
        self.arreter_backends();
    }

    /// Arrête tout et attend, conteneurs retirés.
    pub(crate) async fn eteindre_backends(&self) {
        self.arreter_backends();
        let cartes: Vec<String> = {
            let vivants = self.backends.vivants.lock().unwrap();
            vivants.keys().cloned().collect()
        };
        futures_util::future::join_all(cartes.iter().map(|c| self.arreter_backend(c))).await;
    }

    fn poser_etat(&self, v: &Vivant, etat: Etat) {
        let change = v.etat.send_if_modified(|e| {
            let change = *e != etat;
            *e = etat;
            change
        });
        if change {
            self.dire_backend(&v.carte);
        }
    }

    /// Dit à l'interface où en est le back-end d'une carte.
    fn dire_backend(&self, carte: &str) {
        self.broadcast_json(
            ENGINE_CONN,
            &ServerMsg::Backend {
                carte: carte.to_string(),
                etat: json!(self.etat_backend(carte)),
            },
        );
    }
}

/// Un appel qu'on cesse d'attendre n'est plus attendu.
struct AppelEnCours<'a>(&'a Vivant, u64);

impl Drop for AppelEnCours<'_> {
    fn drop(&mut self) {
        self.0.appels.lock().unwrap().remove(&self.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn carte(accorde: &[&str], refuse: &[&str]) -> Carte {
        let doc = binome_core::loro::LoroDoc::new();
        binome_core::ops::init_project(&doc, "p").unwrap();
        let place = (0.0, 0.0, 10.0, 10.0);
        let (code, m) = Default::default();
        let id = cartes::creer(&doc, "root", place, "t", &code, &m, None).unwrap();
        let mut c = cartes::lire(&doc, &id).unwrap();
        c.backend_accorde = accorde.iter().map(|t| t.to_string()).collect();
        c.backend_refuse = refuse.iter().map(|t| t.to_string()).collect();
        c
    }

    #[test]
    fn a_right_is_asked_once_and_a_refusal_holds() {
        let b = Backend::lire(&json!({ "langage": "python", "reseau": true, "projet": "lire" }));
        let b = b.unwrap();
        let manque = |a: &[&str], r: &[&str]| droits_manquants(&carte(a, r), &b);
        assert_eq!(
            manque(&[], &["toujours"]),
            Ok(vec!["reseau".into(), "projet:lire".into()])
        );
        assert_eq!(manque(&["reseau"], &[]), Ok(vec!["projet:lire".into()]));
        assert_eq!(manque(&["reseau", "projet:lire"], &[]), Ok(vec![]));
        assert_eq!(
            manque(&["projet:lire"], &["reseau"]),
            Err(vec!["reseau".into()])
        );
        // Un accord donné après un refus l'emporte.
        assert_eq!(manque(&["reseau", "projet:lire"], &["reseau"]), Ok(vec![]));
    }

    #[test]
    fn each_right_is_said_in_words() {
        for (droit, dit) in [
            ("image:a:1", "lancer l'image « a:1 »"),
            ("paquets:a b", "installer dans son bureau a, b"),
            ("projet:lire", "lire le dossier du projet"),
            ("projet:ecrire", "lire et modifier le dossier du projet"),
            ("reseau", "utiliser le réseau du projet"),
            ("toujours", "tourner même quand le projet est fermé"),
        ] {
            assert_eq!(droit_en_mots(droit), dit);
        }
    }

    /// Un projet dont une carte a ce back-end : son dossier, et son nom.
    pub(super) fn banc(backend: Value) -> (tempfile::TempDir, Arc<Room>, String) {
        let d = tempfile::tempdir().unwrap();
        let store = binome_store::Store::open(d.path()).unwrap();
        let projet = store.create_project("P").unwrap().id;
        let room = crate::AppState::new(store, "jeton").room(&projet).unwrap();
        let m = cartes::Manifest::lire(&json!({ "backend": backend })).unwrap();
        let place = (0.0, 0.0, 10.0, 10.0);
        let id = room.edit(&binome_core::Actor::system(), "carte", |doc| {
            cartes::creer(doc, "root", place, "C", &Default::default(), &m, None)
        });
        (d, room, id.unwrap())
    }

    #[test]
    fn a_call_given_up_is_no_longer_expected() {
        let v = Vivant::nouveau("c");
        for n in [1, 2] {
            v.appels.lock().unwrap().insert(n, oneshot::channel().0);
        }
        drop(AppelEnCours(&v, 1));
        let restent: Vec<u64> = v.appels.lock().unwrap().keys().copied().collect();
        assert_eq!(restent, [2]);
    }

    #[test]
    fn a_backend_rests_when_nobody_needs_it() {
        let t = Instant::now();
        let u = |nombre| Usages { nombre, dernier: t };
        let veille = Duration::from_secs(60);
        assert!(!u(0).au_repos(t + veille - Duration::from_secs(1), veille));
        assert!(u(0).au_repos(t + veille, veille));
        assert!(!u(1).au_repos(t + veille * 2, veille));
        let v = Vivant::nouveau("c");
        let (a, b) = (Usage::de(&v), Usage::de(&v));
        drop(a);
        assert_eq!(v.usages.lock().unwrap().nombre, 1);
        drop(b);
        assert_eq!(v.usages.lock().unwrap().nombre, 0);
        // S'en être servi le garde un moment de plus.
        let avant = v.usages.lock().unwrap().dernier;
        std::thread::sleep(Duration::from_millis(2));
        v.servi();
        assert!(v.usages.lock().unwrap().dernier > avant);
    }

    #[test]
    fn a_hundred_questions_wait_for_a_backend() {
        let mut file = Vec::new();
        for n in 1..=QUESTIONS_MAX + 1 {
            garder(&mut file, n);
        }
        assert_eq!((file.len(), file.last()), (100, Some(&100)));
    }

    #[tokio::test]
    async fn closing_binome_waits_for_the_backends() {
        let dossier = tempfile::tempdir().unwrap();
        let store = binome_store::Store::open(dossier.path()).unwrap();
        let id = store.create_project("Projet").unwrap().id;
        let room = crate::AppState::new(store, "jeton").room(&id).unwrap();
        let v = Vivant::nouveau("c");
        let tache = Tache::lancer({
            let v = Arc::clone(&v);
            async move {
                let mut ordre = v.ordre.subscribe();
                ordre.wait_for(|arret| *arret).await.unwrap();
                v.etat.send_replace(Etat::nouveau(Phase::Arrete, ""));
            }
        });
        let vivants = || room.backends.vivants.lock().unwrap();
        vivants().insert("c".into(), (Arc::clone(&v), tache));
        room.eteindre_backends().await;
        assert!(vivants().is_empty());
        assert_eq!(v.etat().phase, Phase::Arrete);
    }

    #[test]
    fn the_state_is_said_in_words() {
        let dit = |p, r: &str| Etat::nouveau(p, r).decrire();
        assert_eq!(dit(Phase::Arrete, "à la main."), "arrêté : à la main");
        assert_eq!(dit(Phase::Marche, ""), "en marche");
        assert_eq!(dit(Phase::Echec, "code 1."), "en échec : code 1");
        assert_eq!(cle("../x").len(), 32);
        assert!(cle("../x").chars().all(|c| c.is_ascii_hexdigit()));
    }
}
