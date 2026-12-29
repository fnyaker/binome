//! Les recettes du projet en marche (voir `docs/apercu.md`) : lancer,
//! suivre, arrêter, et relancer l'aperçu quand les fichiers changent. Une
//! recette à la fois sous un même nom ; un serveur qui répond reste montré
//! jusqu'à ce que sa nouvelle version réponde à son tour.

pub(crate) mod apercu;
pub(crate) mod api;
pub(crate) mod avis;
pub(crate) mod capture;
pub(crate) mod ecran;
pub(crate) mod epreuves;
pub(crate) mod execution;
mod mise_en_place;
pub(crate) mod montage;
pub(crate) mod outils;
pub(crate) mod prise;
pub(crate) mod services;

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use binome_core::protocol::ServerMsg;
use binome_core::recettes::{self, FICHIER, IGNORES, Recettes, Recharge};
use binome_langue::{dire, texte, tr};
use binome_store::Store;

pub(crate) use execution::{Etat, Execution, retirer_conteneur, signaler};
pub(crate) use outils::rapport;

use crate::chat::Instance;
use crate::room::{ENGINE_CONN, Room};
use crate::surveillance::{Cible as Surveille, Surveillance};

/// Une rafale d'écritures relance une fois, après ce calme.
const CALME: Duration = Duration::from_millis(300);
const ATTENTE_MAX: Duration = Duration::from_secs(3);
/// Au-delà de tant de relances automatiques en une minute, on arrête : une
/// recette qui réécrit ses propres fichiers se relancerait sans fin.
const RELANCES_MAX: usize = 20;
const FENETRE: Duration = Duration::from_secs(60);
/// Au plus tant de dossiers surveillés (inotify a une limite par personne).
const DOSSIERS_MAX: usize = 4000;
/// Un fichier plus gros est comparé par sa taille et sa date.
const LU_MAX: u64 = 4 * 1024 * 1024;

const ARCHIVE: &str = texte!("Le projet est archivé : aucune recette ne se lance.");

/// Le dossier personnel des conteneurs de recettes d'un projet : ce que
/// Cargo, npm… téléchargent y reste d'un lancement à l'autre.
pub(crate) fn dossier_caches(store: &Store, projet: &str) -> PathBuf {
    store.root().join(".conteneurs").join("caches").join(projet)
}

/// Où vivent les copies d'où se fabriquent les images des services de tous les
/// projets, le temps qu'ils tournent.
pub(crate) fn dossier_fabriques(store: &Store) -> PathBuf {
    store.root().join(".conteneurs").join("fabrique")
}

/// Celles d'un projet.
pub(crate) fn dossier_fabrique(store: &Store, projet: &str) -> PathBuf {
    dossier_fabriques(store).join(projet)
}

/// Les recettes d'une salle.
#[derive(Default)]
pub(crate) struct Atelier {
    annonce: Mutex<()>,
    table: Mutex<Table>,
    surveillance: Mutex<Option<Surveillance>>,
    epreuves: epreuves::Epreuves,
}

#[derive(Default)]
struct Table {
    /// La dernière exécution de chaque recette.
    dernieres: BTreeMap<String, Arc<Execution>>,
    /// Les serveurs qui répondent : la version montrée de chacun.
    montrees: BTreeMap<String, Arc<Execution>>,
    /// Le contenu connu des fichiers changés, pour ne relancer que sur un
    /// vrai changement.
    empreintes: HashMap<PathBuf, u64>,
    /// Les avis que des agents attendent, par recette montrée.
    avis: BTreeMap<String, avis::Demande>,
    /// Quand les dernières relances automatiques ont eu lieu.
    relances: VecDeque<Instant>,
}

/// L'empreinte d'un fichier ; 0 s'il n'existe pas.
fn empreinte(chemin: &Path) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let Ok(m) = std::fs::metadata(chemin) else {
        return 0;
    };
    let mut h = DefaultHasher::new();
    if m.len() > LU_MAX {
        (m.len(), m.modified().ok()).hash(&mut h);
    } else {
        std::fs::read(chemin).unwrap_or_default().hash(&mut h);
    }
    h.finish().max(1)
}

/// Les dossiers à surveiller sous `travail`, sans ce qui se fabrique.
pub(crate) fn dossiers_surveilles(travail: &Path) -> BTreeSet<Surveille> {
    walkdir::WalkDir::new(travail)
        .into_iter()
        .filter_entry(|e| {
            e.depth() == 0
                || (e.file_type().is_dir()
                    && !e.file_name().to_str().is_some_and(|n| IGNORES.contains(&n)))
        })
        .filter_map(Result::ok)
        .take(DOSSIERS_MAX)
        .map(|e| (e.into_path(), false))
        .collect()
}

/// La copie de travail d'un agent (`docs/copies.md`) ou le dossier d'un fil
/// (`docs/partage-fils.md`), quand ses recettes y tournent.
#[derive(Debug, Clone)]
pub(crate) struct Ailleurs {
    pub(crate) dossier: PathBuf,
    /// Le nom de l'agent, ou du fil.
    agent: String,
}

impl Ailleurs {
    /// Le nom de la recette `nom` dans cette copie : celle du projet garde le
    /// sien, et les deux tournent en même temps.
    fn cle(&self, nom: &str) -> String {
        let suffixe = format!(" · {}", self.agent);
        match nom.strip_suffix(&suffixe) {
            Some(_) => nom.to_string(),
            None => format!("{nom}{suffixe}"),
        }
    }
}

impl Table {
    /// Une relance automatique de plus tient-elle dans la limite ?
    fn compter_relance(&mut self, t: Instant) -> bool {
        while self
            .relances
            .front()
            .is_some_and(|r| t.duration_since(*r) >= FENETRE)
        {
            self.relances.pop_front();
        }
        if self.relances.len() >= RELANCES_MAX {
            return false;
        }
        self.relances.push_back(t);
        true
    }

    /// Les serveurs que les changements de fichiers relancent : ceux que
    /// personne n'a arrêtés, même si leur dernière version a échoué.
    fn a_relancer(&self) -> Vec<Arc<Execution>> {
        self.dernieres
            .values()
            .filter(|e| e.definition.serveur && e.definition.recharge == Recharge::Relance)
            // Dès l'arrêt demandé, même si le programme met du temps à finir.
            .filter(|e| !e.arretee())
            // Refaire des images et couper une base à chaque fichier écrit,
            // non : les services se relancent à la main.
            .filter(|e| !e.definition.est_compose())
            // On ne surveille que le projet.
            .filter(|e| e.ailleurs.is_none())
            .cloned()
            .collect()
    }
}

impl Room {
    /// Où tournent les recettes de l'agent, si ce n'est pas dans le projet : sa
    /// copie, ou le dossier de son fil.
    pub(crate) fn ailleurs(&self, agent: &Instance) -> Option<Ailleurs> {
        let chat = self.chat();
        if let Some((dossier, agent)) = chat.dossier_du_fil(agent) {
            return Some(Ailleurs { dossier, agent });
        }
        if !chat.en_copie(agent) {
            return None;
        }
        Some(Ailleurs {
            dossier: chat.code().dossier_copie(&agent.cle()).ok()?,
            agent: chat.nom_instance(agent),
        })
    }

    /// Lance la recette `nom`, pour l'agent `agent` ou pour l'humain. Un
    /// serveur déjà lancé est relancé.
    pub(crate) fn lancer_recette(
        &self,
        nom: &str,
        agent: Option<&Instance>,
    ) -> Result<Arc<Execution>, String> {
        self.lancer_recette_dans(nom, agent, None)
    }

    /// Comme [`Room::lancer_recette`], dans la copie d'un agent.
    pub(crate) fn lancer_recette_dans(
        &self,
        nom: &str,
        agent: Option<&Instance>,
        ailleurs: Option<&Ailleurs>,
    ) -> Result<Arc<Execution>, String> {
        if self.lecture_seule() {
            return Err(tr!("Le projet est ouvert en lecture seule.").into());
        }
        if self.is_closed() || self.chat().is_archived() {
            return Err(dire(ARCHIVE).into());
        }
        let recettes = self.recettes_dans(ailleurs)?.ok_or_else(|| {
            tr!("Le projet n'a pas de recettes : écris {FICHIER} (voir lister_recettes).")
        })?;
        let definition = recettes.trouver(nom)?.clone();
        if ailleurs.is_some() && definition.est_compose() {
            return Err(dire(services::PAS_EN_COPIE).into());
        }
        let cle = ailleurs.map_or(nom.to_string(), |a| a.cle(nom));
        let nom = cle.as_str();
        let execution = {
            let mut t = self.atelier.table.lock().unwrap();
            if let Some(d) = t.dernieres.get(nom).filter(|d| !d.etat().finie()) {
                if !definition.serveur && !d.definition.serveur {
                    return Err(tr!("« {nom} » est déjà en cours."));
                }
                if d.etat() != Etat::Prete {
                    d.arreter();
                }
            }
            // Un port fixe ne sert qu'une version à la fois : l'ancienne le
            // rend avant que la nouvelle parte.
            // Des services aussi : leurs conteneurs portent les mêmes noms.
            let seule = definition.port.is_some() || definition.est_compose();
            let avant = if definition.serveur && !seule {
                None
            } else {
                let tient = t.dernieres.get(nom).filter(|d| !d.etat().finie()).cloned();
                t.montrees.remove(nom).or(tient)
            };
            if let Some(a) = &avant {
                a.arreter();
            }
            let e =
                Execution::nouvelle(nom, definition, agent, ailleurs.map(|a| a.dossier.clone()));
            t.dernieres.insert(nom.to_string(), Arc::clone(&e));
            execution::demarrer(self.me.clone(), Arc::clone(&e), recettes, avant);
            e
        };
        self.annoncer_recettes();
        self.regler_recettes();
        Ok(execution)
    }

    /// Arrête la recette `nom`, version montrée comprise. Tournait-elle ?
    pub(crate) fn arreter_recette(&self, nom: &str) -> bool {
        let mut t = self.atelier.table.lock().unwrap();
        let montree = t.montrees.remove(nom);
        t.avis.remove(nom);
        let derniere = t.dernieres.get(nom).cloned();
        drop(t);
        let mut tournait = false;
        for e in montree.iter().chain(&derniere) {
            tournait |= !e.etat().finie();
            e.arreter();
        }
        if let Some(d) = derniere {
            // Une version en échec n'attend plus de changement non plus.
            d.oublier_echec();
        }
        self.annoncer_recettes();
        self.regler_recettes();
        tournait
    }

    /// Arrête ce qui tourne dans les copies de ces agents : elles s'en vont.
    pub(crate) fn arreter_recettes_en_copie(&self, partent: impl Fn(&str) -> bool) {
        let cles: Vec<String> = {
            let t = self.atelier.table.lock().unwrap();
            let en_copie = t.dernieres.values().filter(|e| e.ailleurs.is_some());
            en_copie
                .filter(|e| {
                    !e.etat().finie() && e.agent.as_ref().is_some_and(|a| partent(&a.cle()))
                })
                .map(|e| e.recette.clone())
                .collect()
        };
        for cle in cles {
            self.arreter_recette(&cle);
        }
    }

    /// Arrête toutes les recettes (arrêt d'urgence, archivage, fermeture).
    pub(crate) fn arreter_recettes(&self) {
        self.couper_epreuve(dire(epreuves::ARRETES));
        let noms: Vec<String> = {
            let t = self.atelier.table.lock().unwrap();
            t.dernieres.keys().cloned().collect()
        };
        for nom in noms {
            self.arreter_recette(&nom);
        }
    }

    /// Arrête toutes les recettes et attend leur fin, conteneurs retirés :
    /// aucune application ne survit à Binome.
    pub(crate) async fn eteindre_recettes(&self) {
        let toutes: Vec<_> = {
            let t = self.atelier.table.lock().unwrap();
            let montrees = t.montrees.values().cloned();
            montrees.chain(t.dernieres.values().cloned()).collect()
        };
        let toutes: Vec<_> = toutes.into_iter().chain(self.epreuves_en_cours()).collect();
        self.arreter_recettes();
        for e in toutes {
            e.finie().await;
        }
    }

    /// Une recette ou des tests tournent.
    pub(crate) fn recettes_en_marche(&self) -> bool {
        let t = self.atelier.table.lock().unwrap();
        let en_marche = t.montrees.values().chain(t.dernieres.values());
        let en_marche = en_marche.map(|e| e.etat()).any(|e| !e.finie());
        drop(t);
        en_marche || !self.epreuves_en_cours().is_empty()
    }

    /// Un serveur répond : il devient la version montrée, l'ancienne s'arrête.
    fn recette_prete(&self, e: &Arc<Execution>) {
        let a_voir = self.version_a_voir(&e.recette);
        let mut t = self.atelier.table.lock().unwrap();
        if e.arretee() {
            return;
        }
        let avant = t.montrees.insert(e.recette.clone(), Arc::clone(e));
        // Relancée, l'application se montre encore à l'humain qui n'a rien dit.
        if let Some(v) = a_voir {
            let demande = avis::Demande::de(&v);
            t.avis.entry(e.recette.clone()).or_insert(demande);
        }
        drop(t);
        if let Some(a) = avant {
            a.arreter();
        }
        self.annoncer_recettes();
    }

    /// Une exécution vient de finir.
    fn recette_finie(&self, e: &Arc<Execution>) {
        {
            let mut t = self.atelier.table.lock().unwrap();
            if t.montrees.get(&e.recette).is_some_and(|m| m.id == e.id) {
                t.montrees.remove(&e.recette);
            }
        }
        self.annoncer_recettes();
        // L'agent qui n'a pas attendu la fin est prévenu.
        if let Some(agent) = e.a_prevenir() {
            self.chat().deliver(
                &binome_core::Actor::system(),
                &outils::rapport(e),
                std::slice::from_ref(&agent),
            );
        }
    }

    /// Le serveur montré de la recette `nom`.
    pub(crate) fn recette_montree(&self, nom: &str) -> Option<Arc<Execution>> {
        self.atelier
            .table
            .lock()
            .unwrap()
            .montrees
            .get(nom)
            .cloned()
    }

    pub(crate) fn derniere_execution(&self, nom: &str) -> Option<Arc<Execution>> {
        self.atelier
            .table
            .lock()
            .unwrap()
            .dernieres
            .get(nom)
            .cloned()
    }

    /// L'état de chaque recette lancée, tel que l'interface le montre.
    pub(crate) fn executions(&self) -> Vec<serde_json::Value> {
        let agents = self.chat().project().map(|p| p.agents).unwrap_or_default();
        let t = self.atelier.table.lock().unwrap();
        t.dernieres
            .values()
            .map(|e| {
                let version = t.montrees.get(&e.recette);
                let montree = version.map(|m| m.id.as_str());
                let demande = t.avis.get(&e.recette);
                let mut v = e.json(montree);
                // Des services, ou une fenêtre sur le bureau, n'en ont pas.
                v["page"] = version.is_some_and(|m| m.cible().is_some()).into();
                v["avis"] = serde_json::json!(demande.map(|d| &d.question));
                v["interlocuteur"] = avis::interlocuteur(&agents, demande, e).map_or(
                    serde_json::Value::Null,
                    |(_, a)| serde_json::json!({ "id": a.id, "nom": a.name, "harness": a.harness }),
                );
                v
            })
            .collect()
    }

    /// L'état des recettes pour qui se connecte ; rien si aucune n'a tourné.
    pub(crate) fn recettes_msg(&self) -> Option<ServerMsg> {
        let executions = self.executions();
        (!executions.is_empty()).then_some(ServerMsg::Recettes { executions })
    }

    /// Une annonce à la fois : sinon un état lu avant un autre pourrait partir
    /// après lui, et l'interface garderait l'ancien.
    fn annoncer_recettes(&self) {
        let _tour = self.atelier.annonce.lock().unwrap();
        let executions = self.executions();
        self.broadcast_json(ENGINE_CONN, &ServerMsg::Recettes { executions });
    }

    /// Surveille le dossier de travail tant qu'un serveur se relance seul.
    fn regler_recettes(&self) {
        let actif = !self.atelier.table.lock().unwrap().a_relancer().is_empty();
        let mut s = self.atelier.surveillance.lock().unwrap();
        // Une salle qui se ferme arrête d'abord ses recettes.
        if !actif {
            *s = None;
            return;
        }
        if s.is_none() {
            let me = self.me.clone();
            // La surveillance a son propre fil : il lance dans celui du moteur.
            let moteur = tokio::runtime::Handle::current();
            let demarree = Surveillance::demarrer(CALME, ATTENTE_MAX, move |lot| {
                let _moteur = moteur.enter();
                if let Some(room) = me.upgrade() {
                    room.recettes_changees(&lot);
                }
            });
            match demarree {
                Ok(n) => *s = Some(n),
                Err(e) => tracing::warn!("aperçu : surveillance impossible : {e}"),
            }
        }
        if let (Some(s), Ok(r)) = (s.as_ref(), self.racines_recettes()) {
            s.regler(dossiers_surveilles(r.travail()));
        }
    }

    /// Des fichiers ont changé : les serveurs concernés sont relancés.
    fn recettes_changees(&self, lot: &[PathBuf]) {
        let Ok(racines) = self.racines_recettes() else {
            return;
        };
        let travail = racines.travail();
        let a_relancer = {
            let mut t = self.atelier.table.lock().unwrap();
            let changes: Vec<&str> = lot
                .iter()
                .filter(|c| !c.is_dir())
                .filter(|c| {
                    let e = empreinte(c);
                    t.empreintes.insert(c.to_path_buf(), e) != Some(e)
                })
                .filter_map(|c| c.strip_prefix(travail).ok()?.to_str())
                .collect();
            let mut choisies = t.a_relancer();
            choisies.retain(|e| changes.iter().any(|c| recettes::relance(&e.definition, c)));
            choisies
        };
        if !self.chat().is_halted() {
            let actuelles = self.recettes();
            for e in a_relancer {
                self.relancer(&e, &actuelles);
            }
        }
        // Un dossier vient peut-être de naître.
        self.regler_recettes();
    }

    fn relancer(&self, e: &Arc<Execution>, actuelles: &Result<Option<Recettes>, String>) {
        let nouvelle = match actuelles {
            Ok(Some(r)) => r.recettes.get(&e.recette),
            _ => None,
        };
        // Sur le PC, l'humain a accepté cette commande-là : une autre ne part
        // pas toute seule.
        if e.sur_le_pc() && nouvelle != Some(&e.definition) {
            e.noter(tr!(
                "La recette a changé : relance-la toi-même pour lancer la nouvelle commande."
            ));
            return;
        }
        if !self
            .atelier
            .table
            .lock()
            .unwrap()
            .compter_relance(Instant::now())
        {
            e.noter(
                tr!("Trop de relances en une minute : précise « surveille » dans la recette si elle réécrit ses propres fichiers."),
            );
            return;
        }
        if let Err(erreur) = self.lancer_recette(&e.recette, e.agent.as_ref()) {
            e.noter(&erreur);
        }
    }
}

#[cfg(test)]
mod tests {
    use binome_agents::{Agents, Search};
    use binome_core::recettes::Recette;
    use binome_store::settings::ContainerPref;

    use super::*;

    #[test]
    fn a_changed_file_never_restarts_services() {
        let mut t = Table::default();
        for (nom, compose) in [("site", ""), ("services", "compose.yaml")] {
            let r = Recette {
                serveur: true,
                compose: compose.into(),
                ..Recette::default()
            };
            t.dernieres
                .insert(nom.into(), Execution::nouvelle(nom, r, None, None));
        }
        let noms: Vec<String> = t.a_relancer().iter().map(|e| e.recette.clone()).collect();
        assert_eq!(noms, ["site"]);
    }

    #[test]
    fn automatic_restarts_are_counted_over_one_minute() {
        let mut t = Table::default();
        let t0 = Instant::now();
        for i in 0..RELANCES_MAX {
            assert!(t.compter_relance(t0 + Duration::from_millis(i as u64)));
        }
        assert!(!t.compter_relance(t0 + Duration::from_secs(59)));
        assert!(t.compter_relance(t0 + FENETRE), "la première est oubliée");
        assert!(!t.compter_relance(t0 + FENETRE));
    }

    #[test]
    fn only_a_server_that_binome_restarts_follows_the_files() {
        let mut t = Table::default();
        for (nom, serveur, recharge) in [
            ("suit", true, "relance"),
            ("arrete", true, "relance"),
            ("a-la-main", true, "main"),
            ("finit", false, "relance"),
        ] {
            let d =
                serde_json::json!({ "commande": "x", "serveur": serveur, "recharge": recharge });
            let e = Execution::nouvelle(nom, serde_json::from_value(d).unwrap(), None, None);
            t.dernieres.insert(nom.into(), e);
        }
        t.dernieres["arrete"].arreter();
        assert_ne!(t.dernieres["arrete"].etat(), Etat::Arretee, "pas encore");
        let suivies: Vec<_> = t.a_relancer().iter().map(|e| e.recette.clone()).collect();
        assert_eq!(suivies, ["suit"]);
    }

    /// Le même, vu d'un vrai Binome qu'on quitte : crates/binome/tests/arret.rs.
    #[tokio::test]
    async fn closing_binome_waits_for_every_recipe_to_end() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(d.path()).unwrap();
        let mut reglages = store.settings().unwrap();
        reglages.containers = ContainerPref::Off;
        store.save_settings(&reglages).unwrap();
        let id = store.create_project("Appli").unwrap().id;
        let fichier = d.path().join(&id).join("espace-agents").join(FICHIER);
        std::fs::create_dir_all(fichier.parent().unwrap()).unwrap();
        let texte = r#"{"version":1,"recettes":{"a":{"commande":"sleep 300"},"b":{"commande":"sleep 300"}}}"#;
        std::fs::write(fichier, texte).unwrap();
        let etat = crate::AppState::with_agents(
            store,
            "jeton",
            Agents::with_search(d.path(), Search::default()),
        );
        let salle = etat.room(&id).unwrap();
        assert!(!salle.recettes_en_marche());
        let lancees = ["a", "b"].map(|nom| salle.lancer_recette(nom, None).unwrap());
        assert!(salle.recettes_en_marche());
        // Une borne : sans arrêt, on attendrait la fin des cinq minutes.
        let fin = tokio::time::timeout(Duration::from_secs(20), etat.eteindre_recettes());
        assert!(fin.await.is_ok(), "les recettes tournent encore");
        assert_eq!(lancees.map(|e| e.etat()), [Etat::Arretee; 2]);
        assert!(!salle.recettes_en_marche());
    }

    #[test]
    fn a_big_file_is_compared_by_its_size_and_date() {
        use std::os::unix::fs::FileExt;
        assert_eq!(LU_MAX, 4_194_304);
        let d = tempfile::tempdir().unwrap();
        let change = |taille: u64| {
            let f = d.path().join("a");
            let gros = std::fs::File::create(&f).unwrap();
            gros.set_len(taille).unwrap();
            let date = std::time::SystemTime::UNIX_EPOCH;
            gros.set_modified(date).unwrap();
            let avant = empreinte(&f);
            gros.write_at(b"x", 0).unwrap();
            gros.set_modified(date).unwrap();
            empreinte(&f) != avant
        };
        assert!(change(LU_MAX), "lu en entier");
        assert!(!change(LU_MAX + 1), "même taille, même date");
    }

    #[test]
    fn a_fingerprint_follows_the_content() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a");
        assert_eq!(empreinte(&f), 0);
        std::fs::write(&f, "un").unwrap();
        let un = empreinte(&f);
        assert_ne!(un, 0);
        std::fs::write(&f, "un").unwrap();
        assert_eq!(empreinte(&f), un, "réécrit à l'identique");
        std::fs::write(&f, "de").unwrap();
        assert_ne!(empreinte(&f), un);
        // Un gros fichier : la taille et la date suffisent.
        let gros = std::fs::File::create(&f).unwrap();
        gros.set_len(LU_MAX + 1).unwrap();
        let avant = empreinte(&f);
        gros.set_len(LU_MAX + 2).unwrap();
        assert_ne!(empreinte(&f), avant);
    }

    #[test]
    fn built_folders_are_not_watched() {
        let d = tempfile::tempdir().unwrap();
        for s in ["src/a", "target/debug", "web/node_modules/x"] {
            std::fs::create_dir_all(d.path().join(s)).unwrap();
        }
        std::fs::write(d.path().join("src/f.rs"), "").unwrap();
        let vus: Vec<String> = dossiers_surveilles(d.path())
            .into_iter()
            .map(|(p, r)| {
                assert!(!r, "chaque dossier est surveillé pour lui-même");
                let p = p.strip_prefix(d.path()).unwrap();
                p.to_str().unwrap().to_string()
            })
            .collect();
        assert_eq!(vus, ["", "src", "src/a", "web"]);
    }

    #[tokio::test]
    async fn copies_left_by_a_crash_go_at_the_start() {
        let d = tempfile::tempdir().unwrap();
        let conteneurs = d.path().join(".conteneurs");
        let (reste, caches) = (conteneurs.join("fabrique/x"), conteneurs.join("caches/p"));
        for dossier in [&reste, &caches] {
            std::fs::create_dir_all(dossier).unwrap();
        }
        let store = Store::open(d.path()).unwrap();
        let ailleurs = Search {
            dirs: vec![],
            home: None,
            servers: Vec::new(),
        };
        let agents = Agents::with_search(store.root(), ailleurs);
        crate::AppState::with_agents(store, "j", agents)
            .init()
            .await;
        assert!(!reste.exists() && caches.exists());
    }
}
