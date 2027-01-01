//! Serveur local de Binome.
//!
//! - `GET  /api/health`                   — sans jeton, pour vérifier que le moteur tourne
//! - `GET  /api/projects`                 — liste des projets
//! - `POST /api/projects`                 — création `{ "name": "…", "modele"?, "options"? }`
//! - `/api/modeles-de-projet…`, `POST /api/projects/{id}/options`, `/api/projects/{id}/modele-de-projet`
//!   — modèles de projet à cocher (voir `docs/modeles-de-projet.md`)
//! - `GET  /api/projects/{id}/journal`    — dernières entrées du journal
//! - `GET  /ws/projects/{id}`             — synchronisation temps réel (voir `binome_core::protocol`)
//! - `POST /api/projects/{id}/mcp?agent=` — serveur MCP des agents (voir [`mcp`])
//! - `GET  /api/harnesses`                — harness et modèles locaux détectés sur le PC
//! - `POST /api/harnesses/scan`           — relance la détection et les connexions
//! - `POST /api/harnesses/{id}/connect`   — nouvelle poignée de main ACP avec un harness
//! - `GET  /api/harnesses/catalogue`, `/api/harnesses/{id}/installation`, `/api/harnesses/{id}/connexion`
//!   — installer un harness et s'y connecter (voir `docs/harness-serveur.md`)
//! - `GET  /api/folders?path=`            — sous-dossiers du dossier personnel (sélecteur, voir `docs/dossiers.md`)
//! - `POST /api/emergency-stop`           — arrêt d'urgence d'un projet ou de tout (voir `docs/securite.md`)
//! - `GET  /api/notifications`          — ce qui attend et ce qui a échoué dans les projets ouverts (voir `docs/notifications.md`)
//! - `GET|PUT|DELETE /api/sonnerie`, `POST /api/sonnerie/essai` — prévenir cet appareil, Binome fermé (voir `docs/sonner.md`)
//! - `GET  /api/projects/{id}/resume`    — `?depuis=&moi=&nom=` : la même chose, ce qui a changé et des chiffres
//! - `GET  /api/diagnostic`             — ce qui marche et ce qui manque sur le PC (voir `docs/diagnostic.md`)
//! - `GET  /api/place`, `POST /api/place/nettoyer` — ce que Binome prend sur le disque (voir `docs/entretien.md`)
//! - `GET  /api/mises-a-jour`, `POST /api/mises-a-jour/verifier`, `PUT /api/mises-a-jour/harness/{id}` — les versions plus récentes, jamais installées seules
//! - `GET`, `DELETE /api/journal-technique`, `GET …/export` — le journal technique, secrets masqués
//! - `GET  /api/connexion` — Internet manque-t-il, et ce qui marche sans lui
//! - `GET  /api/network-lists`            — listes toutes faites du réseau des conteneurs
//! - `GET|PUT|DELETE /api/secrets`        — coffre de secrets (noms seulement en lecture)
//! - `/api/services…`, `POST /api/projects/{id}/services/{service}/mcp?agent=` — services reliés (voir `docs/services-relies.md`)
//! - `GET  /api/projects/{id}/fil`        — une page du fil (`autour`, `avant`, `apres` d'un message, ou la fin d'un `canal`)
//! - `GET  /api/projects/{id}/audit`      — journal d'audit filtré (`agent`, `kind`, `q`, `before`, `limit`)
//! - `GET  /api/projects/{id}/handoffs`   — résumés de passation (`agent`, `limit`, voir `docs/contexte.md`)
//! - `/api/projects/{id}/cartes/{carte}/tunnels?nom=…` — les octets d'un tunnel, en WebSocket (voir `docs/back-end.md` § 4)
//! - `/api/projects/{id}/cartes/{carte}/fichiers/…` — fichiers liés à une carte (voir `docs/cartes.md` § 14)
//! - `/api/projects/{id}/cartes/{carte}/documents/…` — documents échangés entre cartes (voir `docs/back-end.md` § 5)
//! - `POST /api/projects/{id}/fichiers/deposer` — fichier déposé dans le canevas ou collé dans le fil
//! - `/api/projects/{id}/images…`, `/api/projects/{id}/captures…`, `POST /api/captures`
//!   — images jointes et captures d'écran (voir `docs/captures.md`)
//! - `/api/projects/{id}/code/…`          — fichiers, versions et propositions (voir `docs/code.md`)
//! - `/api/projects/{id}/flux/…`            — flux de travail (voir `docs/flux.md`)
//! - `/api/projects/{id}/methodes/…` — manières de faire (voir `docs/methodes.md`)
//! - `/api/projects/{id}/historique/…` — conversations importées (voir `docs/historique.md`)
//! - `/api/projects/{id}/connaissances/…` — recherche, index et mémoire (voir `docs/connaissances.md`)
//! - `/api/projects/{id}/moments…`      — la ligne du temps d'un canevas (voir `docs/reperes.md` § 5)
//! - `GET  /ws/projects/{id}/terminal/{carte}` — un terminal de l'humain (voir `docs/terminal.md`)
//! - `GET  /ws/hublot/{id}/{carte}`       — le bureau d'une carte Hublot, en direct (voir `docs/hublot.md`)
//! - `GET  /ws/navigateur/{id}`           — le navigateur des agents, dans sa carte (voir `docs/navigateur.md`)
//! - `/api/voix…`                         — voix : outils du PC, modèles, transcription (voir `docs/voix.md`), lecture (voir `docs/lecture.md`)
//! - `/api/projects/{id}/code/git…`       — Git dans le dossier du projet (voir `docs/code.md`)
//! - `/api/projects/{id}/code/github…`, `/api/github/connexion` — demandes de fusion (voir `docs/code.md` § 7)
//! - tout le reste                        — interface web embarquée
//!
//! Toutes les routes `/api` (sauf `health`) et `/ws` exigent le jeton de
//! session, en en-tête `x-binome-token` ou en paramètre `?token=`.

mod acces;
mod acteur;
mod approbations;
mod assets;
pub mod atelier;
mod bridge;
mod bus;
mod cadres;
mod calme;
mod cartes;
mod chat;
mod code;
mod coffre;
mod connaissances;
mod connexions;
mod conversation;
mod croquis;
mod depot;
mod diagnostic;
mod documents;
mod echange;
mod entretien;
mod historique;
use binome_langue::tr;
pub use entretien::journal::Journal;
pub use entretien::maj::{Construction, Sources};
mod fichiers;
mod flux;
mod github;
mod harness;
mod hublot;
mod images;
mod langages;
mod langue;
mod machines;
mod maitre;
mod mcp;
mod methodes;
mod modeles;
mod moments;
mod navigateur;
mod notifier;
mod observations;
mod plugins;
mod projets;
mod recettes;
mod reseau;
mod resume;
mod retard;
mod retouche;
mod room;
mod rust;
pub(crate) mod sauvegardes;
mod security;
mod serveurs_essai;
mod sonner;
mod surveillance;
mod terminal;
mod tournois;
mod voix;
mod ws;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::serve::{ListenerExt, TapIo};
use axum::{Json, Router, middleware};
use binome_agents::Agents;
use binome_agents::places::Offre;
use binome_distant::Distant;
use binome_maitre::gestion::Maitres;
use binome_store::folders::{self, Forbidden, Listing};
use binome_store::heritage::{self, Overrides};
use binome_store::permissions;
use binome_store::reseau as regles_reseau;
use binome_store::serveurs_mcp::{self, ServeurMcp};
use binome_store::settings::GitIdentity;
use binome_store::{ExtraFolder, ProjectAgent, ProjectInfo, Settings, Store, StoreError};
use binome_voix::Voice;
use serde::Deserialize;
use tokio::net::{TcpListener, TcpStream};

pub use bridge::mcp_bridge;
pub use cartes::api::reseau_json;
pub use cartes::origine::serve_cards;
pub use connaissances::{Charger as ChargerSens, texte_pdf};
pub use connexions::catalogue::Adresses;
pub use langue::de_depart as langue_de_depart;
pub use reseau::sortie_des_images;
pub use room::Room;

/// État partagé par toutes les requêtes.
#[derive(Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

struct Inner {
    store: Store,
    agents: Agents,
    token: String,
    /// Le jeton de `binome capture`, qui n'ouvre que la route des captures.
    jeton_capture: String,
    rooms: Mutex<HashMap<String, Arc<Room>>>,
    /// Comment lancer le serveur MCP des agents.
    mcp: Arc<mcp::McpLauncher>,
    /// Le modèle de la recherche par le sens (voir `docs/connaissances.md`).
    sens: Arc<connaissances::sens::MoteurSens>,
    /// Le trousseau des secrets.
    coffre: Arc<coffre::Coffre>,
    /// Les conteneurs de projet de cette machine.
    maitres: Arc<Maitres>,
    voice: Arc<Voice>,
    /// Le dossier des modèles quand le réglage `modelsDir` est absent.
    default_models: PathBuf,
    /// L'origine des cartes (port, billets des pages).
    origine: cartes::origine::Origine,
    /// Les sauvegardes en cours et leurs erreurs.
    maj: entretien::maj::Suivi,
    sauvegardes: sauvegardes::Suivi,
    acces: acces::Acces,
    /// Où est l'API de GitHub.
    github: Mutex<String>,
    sonnerie: sonner::Sonnerie,
    harness: harness::Harness,
    machines: Arc<machines::Machines>,
    liaisons: connexions::Liaisons,
    /// Les plugins proposés (`docs/plugins.md` § 7).
    plugins_proposes: Mutex<Arc<[plugins::catalogue::Propose]>>,
}

impl AppState {
    pub fn new(store: Store, token: impl Into<String>) -> Self {
        let agents = Agents::new(store.root());
        Self::with_agents(store, token, agents)
    }

    /// Avec une découverte d'agents donnée (tests, configuration) : la voix
    /// cherche ses outils au même endroit et range ses modèles dans
    /// `~/Binome/modeles`.
    pub fn with_agents(store: Store, token: impl Into<String>, agents: Agents) -> Self {
        let dir = Self::default_models_dir(&store, &agents);
        let voice = Voice::new(
            binome_voix::gestionnaire::Manager::new(binome_voix::catalogue::builtin(), dir),
            binome_voix::outils::builtin(),
            Self::voice_search(&agents),
        );
        Self::with_voice(store, token, agents, voice)
    }

    /// Avec une voix donnée (faux moteur, autre catalogue).
    pub fn with_voice(
        store: Store,
        token: impl Into<String>,
        agents: Agents,
        voice: Arc<Voice>,
    ) -> Self {
        let token = token.into();
        let default_models = voice.manager().dir();
        let acces = acces::Acces::new(&store);
        let proposes = plugins::depot::Depot::de(&store)
            .catalogue()
            .unwrap_or_else(plugins::catalogue::livre);
        let sonnerie = sonner::Sonnerie::new(store.root());
        let harness = harness::Harness::new(&agents);
        let maitres = maitre::maitres(&store);
        Self {
            inner: Arc::new(Inner {
                store,
                agents,
                mcp: Arc::new(mcp::McpLauncher::new(&random_token())),
                coffre: Arc::new(coffre::Coffre::new(Arc::new(
                    binome_store::coffre::TrousseauSysteme::default(),
                ))),
                maitres,
                token,
                jeton_capture: random_token(),
                rooms: Mutex::new(HashMap::new()),
                sens: Arc::new(connaissances::sens::MoteurSens::new(
                    voice.manager().clone(),
                )),
                voice,
                default_models,
                origine: Default::default(),
                sauvegardes: Default::default(),
                maj: Default::default(),
                acces,
                github: Mutex::new(github::API.into()),
                sonnerie,
                harness,
                machines: Default::default(),
                liaisons: Default::default(),
                plugins_proposes: Mutex::new(proposes.into()),
            }),
        }
    }

    /// `~/Binome/modeles`, ou `<projets>/.modeles` sans dossier personnel.
    pub fn default_models_dir(store: &Store, agents: &Agents) -> PathBuf {
        match agents.home() {
            Some(home) => home.join("Binome").join("modeles"),
            None => store.root().join(".modeles"),
        }
    }

    /// Les outils de dictée se cherchent comme les harness.
    pub fn voice_search(agents: &Agents) -> binome_voix::Search {
        let agents = agents.clone();
        Arc::new(move || (agents.search_dirs(), agents.home()))
    }

    pub(crate) fn origine(&self) -> &cartes::origine::Origine {
        &self.inner.origine
    }

    pub(crate) fn maj(&self) -> &entretien::maj::Suivi {
        &self.inner.maj
    }

    pub(crate) fn acces(&self) -> &acces::Acces {
        &self.inner.acces
    }

    pub(crate) fn sonnerie(&self) -> &sonner::Sonnerie {
        &self.inner.sonnerie
    }

    pub(crate) fn harness(&self) -> &harness::Harness {
        &self.inner.harness
    }

    pub(crate) fn liaisons(&self) -> &connexions::Liaisons {
        &self.inner.liaisons
    }

    /// Remplace les adresses des services livrés (tests).
    pub fn set_services(&self, adresses: Adresses) {
        self.inner.liaisons.remplacer(adresses);
    }

    pub(crate) fn machines(&self) -> &Arc<machines::Machines> {
        &self.inner.machines
    }

    /// Le projet `projet` sur la machine `machine`, si elle est reliée : de quoi
    /// y lancer des conteneurs (voir `docs/conteneurs-distants.md`).
    pub fn projet_distant(&self, machine: &str, projet: &str) -> Option<Distant> {
        self.inner.machines.distant(self.store(), machine, projet)
    }

    pub(crate) fn plugins_proposes(&self) -> Arc<[plugins::catalogue::Propose]> {
        self.inner.plugins_proposes.lock().unwrap().clone()
    }

    /// Un autre catalogue de plugins (essais, `BINOME_PLUGINS_PROPOSES`).
    pub fn set_plugins_proposes(&self, json: &str) -> Result<(), String> {
        let lus: Vec<_> = serde_json::from_str(json).map_err(|e| e.to_string())?;
        self.poser_plugins_proposes(lus);
        Ok(())
    }

    pub(crate) fn poser_plugins_proposes(&self, l: Vec<plugins::catalogue::Propose>) {
        *self.inner.plugins_proposes.lock().unwrap() = l.into();
    }

    /// Le port de l'interface ; 0 tant qu'elle n'est pas servie.
    pub(crate) fn port(&self) -> u16 {
        self.inner.mcp.port()
    }

    pub(crate) fn sauvegardes(&self) -> &sauvegardes::Suivi {
        &self.inner.sauvegardes
    }

    pub fn voice(&self) -> &Arc<Voice> {
        &self.inner.voice
    }

    /// Le dossier des modèles suit le réglage `modelsDir`.
    fn apply_models_dir(&self, settings: &Settings) {
        let dir = settings
            .models_dir
            .as_ref()
            .map(PathBuf::from)
            .unwrap_or_else(|| self.inner.default_models.clone());
        self.voice().manager().set_dir(dir);
    }

    /// Le programme que les harness lancent pour parler au serveur MCP des
    /// agents (`<programme> mcp --url … --token …`) : le binaire `binome`
    /// lui-même. Sans lui, les agents n'ont pas d'outils Binome.
    pub fn set_mcp_command(&self, command: impl Into<PathBuf>) {
        self.inner.mcp.set_command(command.into());
    }

    /// Remplace le trousseau des secrets (celui du système par défaut) : un
    /// trousseau en mémoire pour les tests ou `BINOME_TROUSSEAU=memoire`.
    pub fn set_vault(&self, vault: Arc<dyn binome_store::coffre::Trousseau>) {
        self.inner.coffre.set(vault);
    }

    pub(crate) fn coffre(&self) -> &Arc<coffre::Coffre> {
        &self.inner.coffre
    }

    fn rooms(&self) -> Vec<Arc<Room>> {
        self.inner.rooms.lock().unwrap().values().cloned().collect()
    }

    /// Les secrets ont changé : chaque projet ouvert relit ce qu'il masque,
    /// et son index avec.
    async fn secrets_changed(&self) {
        for room in self.rooms() {
            room.chat().reload_masque().await;
            room.connaissances.reglages();
        }
    }

    /// Remplace ce qui charge le modèle de la recherche par le sens (tests).
    pub fn set_sens(&self, charger: connaissances::Charger) {
        self.inner.sens.remplacer(charger);
    }

    /// Le modèle de sens arrive ou part : les index ouverts le voient.
    pub(crate) fn modele_de_sens_change(&self) {
        for room in self.rooms() {
            room.savoir_change();
        }
    }

    pub fn mcp_command(&self) -> Option<PathBuf> {
        self.inner.mcp.command()
    }

    pub fn store(&self) -> &Store {
        &self.inner.store
    }

    pub fn agents(&self) -> &Agents {
        &self.inner.agents
    }

    pub fn token(&self) -> &str {
        &self.inner.token
    }

    /// Le jeton qu'un agent a reçu avec ses outils.
    pub(crate) fn jeton_agent(&self, projet: &str, qui: &chat::Instance) -> String {
        self.inner.mcp.jeton(projet, qui)
    }

    /// Le jeton écrit sur le disque pour `binome capture` : il ne sert qu'à
    /// déposer une capture.
    pub fn jeton_capture(&self) -> &str {
        &self.inner.jeton_capture
    }

    /// Le moteur a-t-il reçu les `n` premières écritures de ce navigateur ? Oui
    /// aussi d'un projet fermé : personne n'y écrit.
    pub(crate) fn a_recu(&self, projet: &str, pair: binome_core::loro::PeerID, n: i32) -> bool {
        let salle = self.inner.rooms.lock().unwrap().get(projet).cloned();
        salle.is_none_or(|r| r.read(|d| d.oplog_vv().get(&pair).copied().unwrap_or(0) >= n))
    }

    /// La salle d'un projet, chargée depuis le disque à la première demande.
    pub fn room(&self, id: &str) -> Result<Arc<Room>, ApiError> {
        let mut rooms = self.inner.rooms.lock().unwrap();
        if let Some(r) = rooms.get(id) {
            return Ok(r.clone());
        }
        self.convertir(id)?;
        let room = Room::load(
            &self.inner.store,
            id,
            &self.inner.agents,
            self.inner.mcp.clone(),
            self.inner.coffre.clone(),
            self.inner.maitres.clone(),
            self.inner.sens.clone(),
        )
        .map_err(|e| match e.downcast::<StoreError>() {
            Ok(StoreError::NotFound(id)) | Ok(StoreError::BadId(id)) => ApiError::NotFound(id),
            Ok(e) => ApiError::Internal(e.into()),
            Err(e) => ApiError::Internal(e),
        })?;
        room.chat().donner_machines(self.inner.machines.clone());
        rooms.insert(id.to_string(), room.clone());
        Ok(room)
    }

    /// Comme [`AppState::room`], les secrets du projet déjà masqués : un flux
    /// peut partir avant qu'une interface ou un agent les ait fait lire.
    pub(crate) async fn room_prete(&self, id: &str) -> Result<Arc<Room>, ApiError> {
        let room = self.room(id)?;
        room.chat().ensure_masque().await;
        Ok(room)
    }

    /// Ce que l'ordinateur offre aux conteneurs, d'après les réglages.
    fn regler_les_places(&self, settings: &Settings) {
        let offre = |l| match l {
            heritage::Limit::Auto => Offre::Auto,
            heritage::Limit::Unlimited => Offre::SansLimite,
            heritage::Limit::Fixed(n) => Offre::Valeur(n),
        };
        let places = self.agents().places();
        places.regler_serveur(
            offre(settings.machine_cores),
            offre(settings.machine_memory),
        );
    }

    /// Préparatifs au lancement : réglages appliqués aux agents, corbeille vidée
    /// des projets supprimés il y a plus de 30 jours.
    pub async fn init(&self) {
        match self.store().settings() {
            Ok(settings) => {
                self.apply_models_dir(&settings);
                self.regler_les_places(&settings);
                self.agents()
                    .set_versions(settings.harness_versions.clone())
                    .await;
                self.agents()
                    .set_disabled(settings.disabled_harnesses())
                    .await
            }
            Err(e) => tracing::warn!("réglages illisibles, valeurs par défaut : {e}"),
        }
        self.machines().ranger(self.store(), self.agents().places());
        // Rien ne tourne encore : ces copies restent d'un arrêt brutal.
        let _ = std::fs::remove_dir_all(recettes::dossier_fabriques(self.store()));
        // À côté : un trousseau verrouillé peut faire attendre.
        let s = self.clone();
        tokio::spawn(async move {
            loop {
                s.vider_corbeille().await;
                chat::backend::nettoyer(s.store(), std::time::SystemTime::now());
                tokio::time::sleep(PERIODE_CORBEILLE).await;
            }
        });
        // Un flux peut partir seul (à une heure, à un fichier changé) : son
        // projet est ouvert même si personne ne le regarde.
        for p in self.store().list_projects().unwrap_or_default() {
            if !p.archived
                && (self.store().a_des_flux(&p.id)
                    || chat::backend::a_un_permanent(self.store(), &p.id))
                && let Err(e) = self.room_prete(&p.id).await
            {
                tracing::warn!(projet = %p.id, "flux du projet : {e:?}");
            }
        }
    }

    /// Vérifie `check` avec ce qui ne se partage pas : le dossier personnel du
    /// PC et le dossier des projets.
    fn with_forbidden<T>(&self, check: impl FnOnce(&Forbidden) -> T) -> T {
        let home = self.agents().home();
        let backups = self.dossier_sauvegardes(&self.store().settings().unwrap_or_default());
        check(&Forbidden {
            home: home.as_deref(),
            projects: self.store().root(),
            backups: &backups,
        })
    }

    /// Les agents d'un projet viennent de changer (réglages du projet).
    /// Un projet qui vient d'être archivé voit ses agents arrêtés.
    fn agents_changed(&self, id: &str, archived: bool) {
        let room = self.inner.rooms.lock().unwrap().get(id).cloned();
        if let Some(room) = room {
            if archived {
                room.arreter_les_flux();
                room.chat().archive();
                room.arreter_recettes();
                room.arreter_backends();
                room.fermer_navigateurs();
                room.terminaux.arreter();
            }
            room.revoir_les_terminaux();
            room.revoir_les_langages();
            room.chat().refresh_agents();
            room.savoir_change();
            room.chat().revoir_les_freins();
            room.revoir_les_files();
        }
    }

    /// Le projet dont les flux doivent suivre ce changement d'agents. Fermé, il
    /// ne s'ouvre que pour un nouveau nom : rien d'autre ne presse.
    async fn room_des_noms(
        &self,
        id: &str,
        avant: &[ProjectAgent],
        apres: &[ProjectAgent],
    ) -> Option<Arc<Room>> {
        let noms = |l: &[ProjectAgent]| -> Vec<(String, String)> {
            l.iter().map(|a| (a.id.clone(), a.name.clone())).collect()
        };
        let (avant, apres) = (noms(avant), noms(apres));
        if avant == apres {
            return None;
        }
        if un_renomme(&avant, &apres) {
            return self.room_prete(id).await.ok();
        }
        self.inner.rooms.lock().unwrap().get(id).cloned()
    }

    /// Arrêt d'urgence d'un projet (`Some`) ou de toute l'application : les
    /// agents de chaque projet ouvert, puis les conteneurs de Binome. Rend le
    /// nombre d'agents arrêtés et de conteneurs retirés.
    pub async fn emergency_stop(&self, project: Option<&str>) -> (usize, usize) {
        let rooms: Vec<Arc<Room>> = {
            let rooms = self.inner.rooms.lock().unwrap();
            match project {
                Some(id) => rooms.get(id).cloned().into_iter().collect(),
                None => rooms.values().cloned().collect(),
            }
        };
        if project.is_none() {
            self.harness().arreter();
        }
        rooms.iter().for_each(|r| r.arreter_les_flux());
        let agents = rooms.iter().map(|r| r.chat().emergency_stop()).sum();
        for r in &rooms {
            r.arreter_recettes();
            r.suspendre_les_backends();
            r.fermer_navigateurs();
            r.terminaux.arreter();
            r.langages.arreter();
            r.retouches.arreter_tout(r, tr!("Arrêt d'urgence."));
        }
        let containers = chat::securite::sweep_containers(self.agents(), project).await;
        tracing::warn!(?project, agents, containers, "arrêt d'urgence");
        (agents, containers)
    }

    /// Arrête les recettes de tous les projets et attend leur fin.
    async fn eteindre_recettes(&self) {
        let rooms: Vec<Arc<Room>> = self.inner.rooms.lock().unwrap().values().cloned().collect();
        futures_util::future::join_all(rooms.iter().map(|r| async {
            tokio::join!(
                r.eteindre_recettes(),
                r.eteindre_backends(),
                r.terminaux.eteindre(),
                r.langages.eteindre()
            )
        }))
        .await;
        self.inner.maitres.fermer_tout().await;
    }

    /// Ferme et retire la salle d'un projet, si elle est ouverte.
    fn close_room(&self, id: &str, reason: &str) {
        if let Some(room) = self.inner.rooms.lock().unwrap().remove(id) {
            room.close(reason);
        }
    }

    /// Écrit sur disque les projets modifiés.
    pub fn flush_all(&self) {
        let rooms: Vec<_> = self.inner.rooms.lock().unwrap().values().cloned().collect();
        for room in rooms {
            if let Err(e) = room.flush(&self.inner.store) {
                tracing::error!(projet = %room.id, "sauvegarde impossible : {e:#}");
            }
        }
    }
}

/// Un agent a-t-il gardé son id et changé de nom ? Les deux listes : (id, nom).
fn un_renomme(avant: &[(String, String)], apres: &[(String, String)]) -> bool {
    let renomme = |(id, nom): &(String, String)| apres.iter().any(|(i, n)| i == id && n != nom);
    avant.iter().any(renomme)
}

/// La corbeille est regardée au lancement, puis une fois par jour.
const PERIODE_CORBEILLE: std::time::Duration = std::time::Duration::from_secs(86_400);

pub fn router(state: AppState) -> Router {
    let protected = Router::new()
        .route("/api/projects", get(list_projects).post(projets::creer))
        .route("/api/projects/{id}", axum::routing::delete(delete_project))
        .route("/api/projects/{id}/settings", put(project_settings))
        .route("/api/modeles-de-projet", get(projets::lister))
        .route("/api/modeles-de-projet/apercu", post(projets::apercu))
        .route(
            "/api/modeles-de-projet/{id}",
            axum::routing::delete(projets::effacer),
        )
        .route("/api/projects/{id}/options", post(projets::ajouter))
        .route(
            "/api/projects/{id}/modele-de-projet",
            get(projets::recu).post(projets::garder),
        )
        .route("/api/settings", get(get_settings).put(put_settings))
        .route("/api/consigne-agents", get(get_agent_guidance))
        .route("/api/projects/{id}/journal", get(journal))
        .route("/api/harnesses", get(list_agents))
        .route("/api/harnesses/scan", post(scan_agents))
        .route("/api/harnesses/{id}/connect", post(connect_agent))
        .route("/api/folders", get(list_folders))
        .route("/api/emergency-stop", post(emergency_stop))
        .route(
            "/api/projects/{id}/agents/{agent}/pause",
            post(pauser_agent),
        )
        .route(
            "/api/projects/{id}/agents/{agent}/premier-modele",
            post(premier_modele),
        )
        .route("/api/serveurs-mcp/essai", post(serveurs_essai::essayer))
        .route("/api/voix", get(voix::status))
        .route("/api/voix/scan", post(voix::scan))
        .route("/api/voix/modeles/progression", get(voix::progress))
        .route(
            "/api/voix/modeles/{id}",
            post(voix::install).delete(voix::remove),
        )
        .route(
            "/api/voix/transcrire",
            post(voix::transcribe)
                .layer(axum::extract::DefaultBodyLimit::max(voix::MAX_AUDIO_BYTES)),
        )
        .route("/api/voix/lire", post(voix::lire))
        .route("/api/voix/outils/{id}/basculer", post(voix::toggle))
        .route("/api/projects/{id}/audit", get(audit))
        .route(
            "/api/projects/{id}/approbations",
            get(approbations::lister).delete(approbations::oublier),
        )
        .route("/api/projects/{id}/risques", get(chat::risques::lister))
        .route("/api/projects/{id}/handoffs", get(handoffs))
        .route(
            "/api/projects/{id}/handoffs/{passation}/repartir",
            post(repartir),
        )
        .route("/api/projects/{id}/couts", get(couts))
        .route(
            "/api/projects/{id}/agents/{agent}/instantane",
            post(instantane),
        )
        .route("/api/network-lists", get(network_lists))
        .route(
            "/api/cartes/manifeste",
            post(cartes::api::verifier_manifeste),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/adresse",
            get(cartes::api::adresse),
        )
        .route("/api/rust/crates", get(rust::crates_connues))
        .route(
            "/api/projects/{id}/rust/crates",
            get(cartes::api::crates_permises),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/rust",
            get(cartes::api::rust).post(cartes::api::recompiler),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/backend",
            get(cartes::backend::api::etat).post(cartes::backend::api::geste),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/backend/appeler",
            post(cartes::backend::api::appeler),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/erreurs",
            post(cartes::api::erreur),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/modifier",
            post(cartes::api::modifier),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/demander",
            post(cartes::api::demander),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/retenir",
            post(cartes::api::retenir),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/emettre",
            post(cartes::api::emettre),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/appeler",
            post(cartes::api::appeler),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/repondre",
            post(cartes::api::repondre),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/ecouter",
            get(cartes::api::ecouter),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/tunnels",
            get(cartes::tunnels::ouvrir),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/versions",
            get(cartes::api::versions),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/versions/{n}",
            get(cartes::api::version),
        )
        .route("/api/projects/{id}/ranger", post(cadres::ranger_humain))
        .route(
            "/api/projects/{id}/cartes/{carte}/versions/{n}/retour",
            post(cartes::api::retour),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/fichiers/lire",
            get(cartes::fichiers::lire),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/fichiers/url",
            get(cartes::fichiers::url),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/fichiers/lister",
            get(cartes::fichiers::lister),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/fichiers/proposer",
            get(cartes::fichiers::proposer),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/fichiers/motif",
            get(cartes::fichiers::motif),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/fichiers/ecrire",
            post(cartes::fichiers::ecrire).layer(axum::extract::DefaultBodyLimit::max(
                cartes::fichiers::MAX_ECRITURE * 2,
            )),
        )
        .route(
            "/api/projects/{id}/modeles",
            get(modeles::lister).post(modeles::enregistrer),
        )
        .route(
            "/api/projects/{id}/modeles/{niveau}/{modele}",
            axum::routing::delete(modeles::effacer),
        )
        .route(
            "/api/projects/{id}/modeles/{niveau}/{modele}/poser",
            post(modeles::poser),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/modele",
            post(modeles::regler),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/documents/deposer",
            post(cartes::pieces::routes::deposer).layer(axum::extract::DefaultBodyLimit::disable()),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/documents/url",
            get(cartes::pieces::routes::url),
        )
        .route(
            "/api/projects/{id}/fichiers/deposer",
            post(cartes::fichiers::deposer).layer(axum::extract::DefaultBodyLimit::disable()),
        )
        .route(
            "/api/projects/{id}/images",
            get(images::reglages)
                .post(images::ajouter)
                .layer(limite_images()),
        )
        .route("/api/projects/{id}/images/{image}", get(images::lire))
        .route("/api/projects/{id}/recettes", get(recettes::api::lister))
        .route(
            "/api/projects/{id}/recettes/proposer",
            post(recettes::api::proposer),
        )
        .route(
            "/api/projects/{id}/recettes/{nom}",
            put(recettes::api::definir),
        )
        .route(
            "/api/projects/{id}/recettes/{nom}/capture",
            post(recettes::api::capture),
        )
        .route(
            "/api/projects/{id}/recettes/{nom}/lancer",
            post(recettes::api::lancer),
        )
        .route(
            "/api/projects/{id}/recettes/{nom}/arreter",
            post(recettes::api::arreter),
        )
        .route(
            "/api/projects/{id}/recettes/{nom}/services",
            get(recettes::api::services),
        )
        .route(
            "/api/projects/{id}/recettes/{nom}/services/{service}/journal",
            get(recettes::api::journal_service),
        )
        .route(
            "/api/projects/{id}/recettes/{nom}/donnees",
            post(recettes::api::donnees),
        )
        .route(
            "/api/projects/{id}/recettes/{nom}/journal",
            get(recettes::api::journal),
        )
        .route(
            "/api/projects/{id}/apercus/tests/arreter",
            post(recettes::epreuves::api::arreter),
        )
        .route(
            "/api/projects/{id}/apercus/{version}/tester",
            post(recettes::epreuves::api::tester),
        )
        .route(
            "/api/projects/{id}/apercus/{version}/accepter",
            post(recettes::epreuves::api::accepter),
        )
        .route(
            "/api/projects/{id}/apercus/{version}/eprouver",
            post(recettes::epreuves::api::eprouver),
        )
        .route(
            "/api/projects/{id}/qualite",
            get(recettes::epreuves::api::qualite),
        )
        .route(
            "/api/projects/{id}/apercus/{version}/journal",
            get(recettes::epreuves::api::journal),
        )
        .route(
            "/api/projects/{id}/apercus/{version}/image",
            get(recettes::epreuves::api::image),
        )
        .route(
            "/api/projects/{id}/captures/{capture}",
            get(images::lire_capture).delete(images::retirer_capture),
        )
        .route(
            "/api/secrets",
            get(coffre::list).put(coffre::put).delete(coffre::delete),
        )
        .route(
            "/api/projects/{id}/flux/verifier",
            post(flux::api::verifier),
        )
        .route(
            "/api/projects/{id}/flux/avant-push",
            post(flux::api::avant_push),
        )
        .route(
            "/api/projects/{id}/flux/executions",
            get(flux::api::executions),
        )
        .route(
            "/api/projects/{id}/flux/executions/{execution}",
            get(flux::api::execution),
        )
        .route(
            "/api/projects/{id}/flux/executions/{execution}/arreter",
            post(flux::api::arreter),
        )
        .route(
            "/api/projects/{id}/flux/executions/{execution}/relancer",
            post(flux::rejouer::relancer),
        )
        .route(
            "/api/projects/{id}/flux/executions/{execution}/avancer",
            post(flux::rejouer::avancer),
        )
        .route(
            "/api/projects/{id}/flux/executions/{execution}/repondre",
            post(flux::api::repondre),
        )
        .route(
            "/api/projects/{id}/flux/{flux}/lancer",
            post(flux::api::lancer),
        )
        .route(
            "/api/projects/{id}/flux/{flux}/valider",
            post(flux::api::valider),
        )
        .route(
            "/api/projects/{id}/flux/{flux}/versions",
            get(flux::versions::lister),
        )
        .route(
            "/api/projects/{id}/flux/{flux}/versions/{n}",
            get(flux::versions::une),
        )
        .route(
            "/api/projects/{id}/flux/{flux}/versions/{n}/retour",
            post(flux::versions::retour),
        )
        .route(
            "/api/projects/{id}/flux/{flux}/adresse",
            get(flux::appels::lire)
                .post(flux::appels::creer)
                .delete(flux::appels::revoquer),
        )
        .route(
            "/api/projects/{id}/flux/{flux}/etapes/{etape}/essayer",
            post(flux::api::essayer),
        )
        .route(
            "/api/projects/{id}/cartes/{carte}/flux",
            post(flux::api::lancer_de_carte),
        )
        .route(
            "/api/projects/{id}/flux/modeles",
            get(flux::bibliotheque::lister).post(flux::bibliotheque::garder),
        )
        .route("/api/sauvegardes", get(sauvegardes::lister))
        .route("/api/projects/{id}/sauvegardes", post(sauvegardes::faire))
        .route(
            "/api/sauvegardes/{id}/{nom}",
            axum::routing::delete(sauvegardes::supprimer),
        )
        .route(
            "/api/sauvegardes/{id}/{nom}/restaurer",
            post(sauvegardes::restaurer),
        )
        .route("/api/acces", get(acces::api::lire).put(acces::api::regler))
        .route("/api/moi", get(acces::api::moi))
        .route("/api/acces/code", post(acces::api::code))
        .route(
            "/api/acces/appareils/{id}",
            put(acces::api::permettre).delete(acces::api::revoquer),
        )
        .merge(machines::routes())
        .merge(code::api::routes())
        .merge(connaissances::api::routes())
        .merge(historique::routes())
        .merge(methodes::api::routes())
        .merge(croquis::routes())
        .merge(moments::routes())
        .merge(documents::api::routes())
        .merge(retouche::api::routes())
        .merge(tournois::routes())
        .merge(depot::api::routes())
        .merge(github::api::routes())
        .merge(echange::routes())
        .merge(plugins::routes())
        .merge(diagnostic::routes())
        .merge(entretien::routes())
        .merge(resume::routes())
        .merge(sonner::routes())
        .merge(chat::fil::routes())
        .route("/ws/projects/{id}", get(ws::upgrade))
        .merge(terminal::api::routes())
        .merge(harness::routes())
        .merge(connexions::api::routes())
        .merge(langages::routes())
        .route("/ws/voix/{id}", get(conversation::ouvrir))
        .route("/ws/navigateur/{id}", get(navigateur::vue::ouvrir))
        .route("/ws/hublot/{id}/{carte}", get(hublot::vue::ouvrir))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            retard::attendre,
        ))
        .layer(middleware::from_fn(acteur::retenir))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            security::require_token,
        ));
    let mcp = Router::new()
        .route("/api/projects/{id}/mcp", post(mcp_endpoint))
        .route(
            "/api/projects/{id}/services/{service}/mcp",
            post(connexions::relais::recevoir),
        )
        .layer(middleware::from_fn(acteur::retenir))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            security::require_agent_token,
        ));
    let captures = Router::new()
        .route(
            "/api/captures",
            post(images::capturer).layer(limite_images()),
        )
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            security::require_capture_token,
        ));

    Router::new()
        .route("/api/health", get(|| async { "ok" }))
        .route("/api/associer", post(acces::api::associer))
        .route(connexions::api::RETOUR, get(connexions::api::retour))
        .route(binome_connecteur::CHEMIN, get(machines::lien))
        .route(
            "/api/machines/programme/{jeton}",
            get(machines::programme::donner),
        )
        .route(
            "/api/appels/{projet}/{flux}/{secret}",
            post(flux::appels::recevoir).layer(axum::extract::DefaultBodyLimit::max(
                flux::appels::CORPS_MAX,
            )),
        )
        .route("/certificat-binome.crt", get(acces::api::certificat))
        .merge(captures)
        .merge(mcp)
        .merge(protected)
        .fallback(assets::serve)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            security::local_only,
        ))
        .with_state(state)
}

/// Le plus gros corps lu pour une image.
fn limite_images() -> axum::extract::DefaultBodyLimit {
    axum::extract::DefaultBodyLimit::max(images::MAX_CORPS)
}

/// Jeton de session aléatoire (244 bits d'entropie).
pub fn random_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

/// Attend qu'on demande au moteur de s'arrêter : Ctrl+C, ou le signal que
/// envoient `kill`, systemd et la fermeture de la session.
pub async fn fin_demandee() {
    use tokio::signal::unix::{SignalKind, signal};
    let attendre = |sorte| async move {
        match signal(sorte) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    tokio::select! {
        () = attendre(SignalKind::interrupt()) => {}
        () = attendre(SignalKind::terminate()) => {}
        () = attendre(SignalKind::hangup()) => {}
    }
}

/// Une écoute où chaque message part aussitôt. Sinon le système garde le second
/// de deux petits messages jusqu'à l'accusé du premier, 40 ms plus tard : un
/// tunnel en envoie sans cesse deux de suite.
fn aussitot(ecoute: TcpListener) -> TapIo<TcpListener, fn(&mut TcpStream)> {
    ecoute.tap_io(|prise| {
        // Au pire, la connexion reste lente.
        let _ = prise.set_nodelay(true);
    })
}

/// Lance le serveur et la sauvegarde périodique, jusqu'à ce qu'on l'arrête.
pub async fn serve(listener: TcpListener, state: AppState) -> anyhow::Result<()> {
    // Les serveurs MCP des agents se connectent au port réellement ouvert.
    state.inner.mcp.set_port(listener.local_addr()?.port());
    state.init().await;
    let saver = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(1000));
        loop {
            tick.tick().await;
            let s = saver.clone();
            let _ = tokio::task::spawn_blocking(move || s.flush_all()).await;
        }
    });

    state.planifier_sauvegardes(sauvegardes::PERIODE);
    state.appliquer_acces().await;
    state.guetter_les_sonneries();

    let arret = state.clone();
    let app = router(state.clone()).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(aussitot(listener), app)
        .with_graceful_shutdown(async move {
            fin_demandee().await;
            // Les applications lancées ne survivent pas à Binome.
            arret.machines().fermer().await;
            tokio::join!(arret.eteindre_recettes(), arret.harness().eteindre());
        })
        .await?;
    state.flush_all();
    Ok(())
}

#[derive(Deserialize)]
pub(crate) struct McpQuery {
    agent: Option<String>,
    /// Le fil où il travaille ; absent : le principal.
    fil: Option<String>,
}

impl McpQuery {
    pub(crate) fn qui(&self) -> chat::Instance {
        let fil = self.fil.as_deref().unwrap_or(chat::MAIN_CHANNEL);
        chat::Instance::new(self.agent.as_deref().unwrap_or_default(), fil)
    }
}

/// Serveur MCP d'un agent du projet : un message JSON-RPC par requête.
async fn mcp_endpoint(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<McpQuery>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let room = s.room(&id)?;
    let qui = q.qui();
    let agents = s.store().project(&id)?.agents;
    if !agents.iter().any(|a| a.id == qui.agent()) || !room.chat().fil_existe(qui.fil()) {
        return Err(ApiError::NotFound(qui.cle()));
    }
    let answer = match serde_json::from_slice::<serde_json::Value>(&body) {
        Ok(message) => mcp::handle(&s, &room, &qui, &message).await,
        Err(e) => Some(mcp::failure(
            serde_json::Value::Null,
            -32700,
            &tr!("JSON illisible : {e}"),
        )),
    };
    Ok(match answer {
        Some(answer) => Json(answer).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    })
}

async fn list_projects(State(s): State<AppState>) -> Result<Json<Vec<ProjectInfo>>, ApiError> {
    Ok(Json(s.store().list_projects()?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectSettings {
    agents: Vec<ProjectAgent>,
    /// Les réglages que le projet remplace, à plat.
    #[serde(flatten)]
    overrides: Overrides,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    accent: Option<String>,
    #[serde(default)]
    extra_folders: Vec<ExtraFolder>,
    #[serde(default)]
    workdir: Option<String>,
    #[serde(default)]
    mcp_servers: Vec<ServeurMcp>,
}

async fn project_settings(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(mut body): Json<ProjectSettings>,
) -> Result<Json<ProjectInfo>, ApiError> {
    binome_store::settings::validate_agents(&body.agents).map_err(ApiError::BadRequest)?;
    heritage::validate_overrides(&body.overrides, false).map_err(ApiError::BadRequest)?;
    regles_reseau::normalize_overrides(&mut body.overrides).map_err(ApiError::BadRequest)?;
    permissions::normalize_overrides(&mut body.overrides).map_err(ApiError::BadRequest)?;
    for agent in &mut body.agents {
        heritage::validate_overrides(&agent.overrides, true).map_err(ApiError::BadRequest)?;
        regles_reseau::normalize_overrides(&mut agent.overrides).map_err(ApiError::BadRequest)?;
        permissions::normalize_overrides(&mut agent.overrides).map_err(ApiError::BadRequest)?;
    }
    binome_store::settings::validate_accent(body.accent.as_deref())
        .map_err(ApiError::BadRequest)?;
    let current = s.store().project(&id)?;
    let workdir = body.workdir.filter(|w| !w.trim().is_empty());
    let (extra_folders, workdir) = s
        .with_forbidden(|f| {
            Ok::<_, String>((
                folders::validate_folders(&body.extra_folders, &current.extra_folders, f)?,
                folders::validate_workdir(workdir.as_deref(), current.workdir.as_deref(), f)?,
            ))
        })
        .map_err(ApiError::BadRequest)?;
    let mcp_servers = serveurs_mcp::valider(&body.mcp_servers).map_err(ApiError::BadRequest)?;
    let archiving = body.archived && !current.archived;
    let avant = current.agents.clone();
    let info = s.store().update_project(&id, |p| {
        p.agents = body.agents;
        p.pauses
            .retain(|id, _| p.agents.iter().any(|a| &a.id == id));
        p.overrides = body.overrides;
        p.archived = body.archived;
        p.accent = body.accent;
        p.extra_folders = extra_folders;
        p.workdir = workdir;
        p.mcp_servers = mcp_servers;
    })?;
    if let Some(room) = s.room_des_noms(&id, &avant, &info.agents).await {
        room.agents_ont_change(&avant, &info.agents);
    }
    s.agents_changed(&id, archiving);
    Ok(Json(info))
}

/// Le fil où travaille un agent ; absent : le principal.
#[derive(Deserialize)]
struct DuFil {
    fil: Option<String>,
}

/// Garde un instantané d'un agent (`docs/contexte.md`).
async fn instantane(
    State(s): State<AppState>,
    Path((id, agent)): Path<(String, String)>,
    Query(q): Query<DuFil>,
) -> Result<StatusCode, ApiError> {
    let room = s.room_prete(&id).await?;
    room.chat()
        .instantane(&agent, q.fil.as_deref())
        .map_err(ApiError::BadRequest)?;
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize)]
struct Repartir {
    /// Dans un nouvel agent, au lieu de celui qui a écrit le résumé.
    #[serde(default)]
    nouveau: bool,
    /// Le fil où il repart ; absent, ou pour un nouvel agent : le principal.
    #[serde(default)]
    fil: Option<String>,
}

/// Repart d'un résumé gardé ; rend le nom de l'agent qui en repart.
async fn repartir(
    State(s): State<AppState>,
    Path((id, passation)): Path<(String, String)>,
    Json(r): Json<Repartir>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let room = s.room_prete(&id).await?;
    let nom = room
        .chat()
        .repartir(&passation, r.nouveau, r.fil.as_deref())
        .map_err(ApiError::BadRequest)?;
    Ok(Json(serde_json::json!({ "agent": nom })))
}

#[derive(Deserialize)]
struct Pauser {
    pause: bool,
}

/// Met un agent en pause ou l'en sort (`docs/pannes.md`).
async fn pauser_agent(
    State(s): State<AppState>,
    Path((id, agent)): Path<(String, String)>,
    Json(p): Json<Pauser>,
) -> Result<StatusCode, ApiError> {
    let room = s.room_prete(&id).await?;
    room.chat()
        .pauser(&agent, p.pause)
        .map_err(ApiError::BadRequest)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct PeriodeDesCouts {
    #[serde(default)]
    periode: binome_store::conso::Periode,
}

/// Ce que les agents ont dépensé (`docs/couts.md`).
async fn couts(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<PeriodeDesCouts>,
) -> Result<Json<chat::couts::Couts>, ApiError> {
    Ok(Json(s.room(&id)?.chat().couts(q.periode)?))
}

/// Un agent sur un modèle de secours revient au sien.
async fn premier_modele(
    State(s): State<AppState>,
    Path((id, agent)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    s.room(&id)?.chat().premier_modele(&agent);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct DeleteProject {
    confirm: String,
}

/// Supprime un projet (mis à la corbeille 30 jours), sur saisie de la phrase
/// de confirmation.
async fn delete_project(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<DeleteProject>,
) -> Result<StatusCode, ApiError> {
    let info = s.store().project(&id)?;
    if !binome_store::settings::confirms_delete(&info.name, &body.confirm) {
        return Err(ApiError::BadRequest(tr!(
            "tapez « {} » pour confirmer",
            binome_store::settings::delete_phrase(&info.name)
        )));
    }
    s.close_room(&id, tr!("projet supprimé"));
    // L'index se refait : il n'attend pas dans la corbeille.
    if let Ok(index) = s.store().dossier_connaissances(&id) {
        let _ = std::fs::remove_dir_all(index);
    }
    s.store().trash_project(&id)?;
    // Ses caches se retéléchargent ; ses fichiers, eux, restent 30 jours.
    let _ = std::fs::remove_dir_all(recettes::dossier_caches(s.store(), &id));
    let _ = std::fs::remove_dir_all(rust::dossier(s.store(), &id));
    let _ = std::fs::remove_dir_all(depot::dossier_nu(s.store(), &id));
    let _ = std::fs::remove_dir_all(recettes::epreuves::dossier_copie(s.store(), &id));
    s.machines().oublier_projet(s.store(), &id);
    let moteurs = s.agents().snapshot().await.container_runtimes;
    s.inner.maitres.effacer(&moteurs, &id).await;
    if let Err(e) = s.store().changer_appels(&id, |l| l.clear()) {
        tracing::warn!("adresses de flux du projet supprimé : {e}");
    }
    tracing::info!(projet = %id, nom = %info.name, "projet supprimé");
    Ok(StatusCode::NO_CONTENT)
}

async fn get_settings(State(s): State<AppState>) -> Result<Json<Settings>, ApiError> {
    Ok(Json(s.store().settings()?))
}

/// La consigne que Binome donne d'office aux agents, que les réglages montrent
/// et laissent récrire.
async fn get_agent_guidance() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "texte": heritage::default_agent_guidance() }))
}

/// Enregistre les réglages et les applique : un agent coché est contacté.
async fn put_settings(
    State(s): State<AppState>,
    Json(mut settings): Json<Settings>,
) -> Result<Json<Settings>, ApiError> {
    langue::verifier(settings.language.as_deref()).map_err(ApiError::BadRequest)?;
    binome_store::settings::validate_accent(settings.accent.as_deref())
        .map_err(ApiError::BadRequest)?;
    heritage::validate_limits(settings.cpus, settings.memory).map_err(ApiError::BadRequest)?;
    heritage::validate_machine(&settings).map_err(ApiError::BadRequest)?;
    binome_store::contexte::validate_settings(&settings).map_err(ApiError::BadRequest)?;
    heritage::validate_observation_delay(settings.observation_delay)
        .map_err(ApiError::BadRequest)?;
    heritage::validate_bus_rate(settings.bus_rate).map_err(ApiError::BadRequest)?;
    heritage::validate_agent_guidance(&settings.agent_guidance).map_err(ApiError::BadRequest)?;
    heritage::validate_images(&settings).map_err(ApiError::BadRequest)?;
    heritage::validate_knowledge_exclude(&settings.knowledge_exclude)
        .map_err(ApiError::BadRequest)?;
    heritage::CODE_HISTORY
        .verifier(settings.code_history)
        .map_err(ApiError::BadRequest)?;
    heritage::RESERVE_MINUTES
        .verifier(settings.reserve_minutes)
        .map_err(ApiError::BadRequest)?;
    heritage::validate_flows(&settings).map_err(ApiError::BadRequest)?;
    heritage::validate_rust(&settings).map_err(ApiError::BadRequest)?;
    heritage::PREVIEW_PENDING
        .verifier(settings.preview_pending)
        .map_err(ApiError::BadRequest)?;
    heritage::DEFECT_MINUTES
        .verifier(settings.defect_minutes)
        .map_err(ApiError::BadRequest)?;
    binome_store::secours::validate(&settings).map_err(ApiError::BadRequest)?;
    binome_store::conso::validate(&settings).map_err(ApiError::BadRequest)?;
    binome_store::roles::validate(&settings.roles).map_err(ApiError::BadRequest)?;
    binome_core::fichiers::verifier_dossier_depot(&settings.drop_folder)
        .map_err(ApiError::BadRequest)?;
    binome_store::settings::validate_voice(&settings).map_err(ApiError::BadRequest)?;
    binome_store::settings::validate_backups(&settings, s.store().root())
        .map_err(ApiError::BadRequest)?;
    binome_store::settings::validate_journal(&settings).map_err(ApiError::BadRequest)?;
    binome_store::settings::validate_shortcuts(&settings).map_err(ApiError::BadRequest)?;
    regles_reseau::normalize_settings(&mut settings).map_err(ApiError::BadRequest)?;
    permissions::normalize_settings(&mut settings).map_err(ApiError::BadRequest)?;
    settings.image_models = binome_store::modeles_image::valider(&settings.image_models)
        .map_err(ApiError::BadRequest)?;
    let saved = s.store().settings()?;
    // Une page d'avant ce réglage ne l'efface pas.
    settings.language = settings.language.or(saved.language.clone());
    settings.mcp_servers =
        serveurs_mcp::valider_reglages(&settings.mcp_servers, &saved.mcp_servers)
            .map_err(ApiError::BadRequest)?;
    // Les secrets se règlent par `/api/secrets` : une page restée ouverte
    // n'efface pas ceux ajoutés depuis.
    settings.secrets = saved.secrets.clone();
    // De même pour l'accès distant, réglé par `/api/acces`, sur la machine.
    settings.remote = saved.remote.clone();
    // Et pour l'auteur des commits, demandé au premier commit : il ne s'oublie
    // que si on le vide.
    settings.git_identity = match settings.git_identity {
        None => saved.git_identity.clone(),
        Some(i) if i.name.is_empty() && i.email.is_empty() => None,
        Some(i) => Some(GitIdentity::new(&i.name, &i.email).map_err(ApiError::BadRequest)?),
    };
    // Et pour les versions des harness, choisies par `/api/mises-a-jour`.
    settings.harness_versions = saved.harness_versions.clone();
    settings.extra_folders = s
        .with_forbidden(|f| {
            folders::validate_folders(&settings.extra_folders, &saved.extra_folders, f)
        })
        .map_err(ApiError::BadRequest)?;
    s.store().save_settings(&settings)?;
    langue::poser(&settings);
    s.apply_models_dir(&settings);
    s.regler_les_places(&settings);
    if let Some(j) = s.coffre().journal() {
        j.regler(settings.journal_size);
    }
    for room in s.rooms() {
        room.savoir_change();
    }
    let ouverts: Vec<_> = s.inner.rooms.lock().unwrap().values().cloned().collect();
    for r in &ouverts {
        r.chat().revoir_les_freins();
        r.revoir_les_terminaux();
        r.revoir_les_langages();
    }
    s.agents().set_disabled(settings.disabled_harnesses()).await;
    let agents = s.agents().clone();
    tokio::spawn(async move { agents.connect_idle().await });
    Ok(Json(settings))
}

#[derive(Deserialize)]
struct EmergencyStop {
    /// Absent : toute l'application.
    #[serde(default)]
    project: Option<String>,
}

/// Arrêt d'urgence : `{ "project": id }` ou `{}` pour toute l'application.
async fn emergency_stop(
    State(s): State<AppState>,
    Json(body): Json<EmergencyStop>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if let Some(id) = &body.project {
        s.store().project(id)?;
    }
    let (agents, containers) = s.emergency_stop(body.project.as_deref()).await;
    Ok(Json(
        serde_json::json!({ "agents": agents, "containers": containers }),
    ))
}

#[derive(Deserialize)]
struct FolderQuery {
    path: Option<String>,
}

/// Les sous-dossiers d'un dossier du dossier personnel, pour le sélecteur.
async fn list_folders(
    State(s): State<AppState>,
    Query(q): Query<FolderQuery>,
) -> Result<Json<Listing>, ApiError> {
    s.with_forbidden(|f| folders::browse(q.path.as_deref(), f))
        .map(Json)
        .map_err(ApiError::BadRequest)
}

#[derive(Deserialize)]
struct Limit {
    limit: Option<usize>,
}

async fn journal(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<Limit>,
) -> Result<Json<Vec<binome_store::JournalEntry>>, ApiError> {
    s.store().project(&id)?;
    let entries = s
        .store()
        .journal(&id)?
        .recent(q.limit.unwrap_or(50).min(500))?;
    Ok(Json(entries))
}

/// Le journal d'audit d'un projet, filtré, la plus récente entrée d'abord.
async fn audit(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(filter): Query<binome_store::AuditFilter>,
) -> Result<Json<Vec<binome_store::AuditEntry>>, ApiError> {
    s.store().project(&id)?;
    Ok(Json(s.store().journal(&id)?.audit_entries(&filter)?))
}

#[derive(Deserialize)]
struct HandoffQuery {
    agent: Option<String>,
    limit: Option<usize>,
}

/// Les résumés de passation d'un projet (d'un agent), le plus récent d'abord.
async fn handoffs(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<HandoffQuery>,
) -> Result<Json<Vec<binome_store::passations::Handoff>>, ApiError> {
    s.store().project(&id)?;
    let limit = q.limit.unwrap_or(binome_store::passations::DEFAULT_LIMIT);
    Ok(Json(
        s.store()
            .journal(&id)?
            .handoffs(q.agent.as_deref(), limit)?,
    ))
}

/// Les listes toutes faites du réseau des conteneurs.
async fn network_lists() -> Json<&'static regles_reseau::Catalog> {
    Json(regles_reseau::catalog())
}

async fn list_agents(State(s): State<AppState>) -> Json<binome_agents::Discovery> {
    Json(s.agents().snapshot().await)
}

/// Relance la détection en arrière-plan ; l'interface interroge ensuite
/// `GET /api/harnesses` pour suivre les connexions.
async fn scan_agents(State(s): State<AppState>) -> StatusCode {
    s.relire_tous_les_comptes();
    let agents = s.agents().clone();
    tokio::spawn(async move { agents.scan_and_connect().await });
    StatusCode::ACCEPTED
}

async fn connect_agent(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<binome_agents::AgentStatus>, ApiError> {
    s.agents()
        .connect(&id)
        .await
        .map(Json)
        .ok_or(ApiError::NotFound(id))
}

#[derive(Debug)]
pub enum ApiError {
    NotFound(String),
    BadRequest(String),
    /// Personne ne peut le faire (un modèle livré, un projet archivé).
    Forbidden(String),
    /// L'état ne permet pas la demande (aucun modèle de transcription…).
    Conflict(String),
    /// Un moteur de transcription ne répond pas (modèle illisible…) ; le
    /// message est montré.
    EngineDown(String),
    /// Un service du PC est injoignable (le trousseau) : le message le dit.
    Unavailable(String),
    Internal(anyhow::Error),
}

impl From<StoreError> for ApiError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::NotFound(id) | StoreError::BadId(id) => ApiError::NotFound(id),
            StoreError::ReadOnly(_) => ApiError::Conflict(e.to_string()),
            e => ApiError::Internal(e.into()),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match self {
            ApiError::NotFound(id) => {
                (StatusCode::NOT_FOUND, tr!("introuvable : {id}")).into_response()
            }
            ApiError::BadRequest(m) => (StatusCode::BAD_REQUEST, m).into_response(),
            ApiError::Forbidden(m) => (StatusCode::FORBIDDEN, m).into_response(),
            ApiError::Conflict(m) => (StatusCode::CONFLICT, m).into_response(),
            ApiError::EngineDown(m) => (StatusCode::SERVICE_UNAVAILABLE, m).into_response(),
            ApiError::Unavailable(m) => (StatusCode::INTERNAL_SERVER_ERROR, m).into_response(),
            ApiError::Internal(e) => {
                tracing::error!("{e:#}");
                (StatusCode::INTERNAL_SERVER_ERROR, "erreur interne").into_response()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn small_messages_leave_at_once() {
        use axum::serve::Listener;
        let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let adresse = ecoute.local_addr().unwrap();
        let mut ecoute = super::aussitot(ecoute);
        let _client = tokio::net::TcpStream::connect(adresse).await.unwrap();
        assert!(ecoute.accept().await.0.nodelay().unwrap());
    }

    #[test]
    fn only_an_agent_that_keeps_its_id_is_renamed() {
        let noms = |l: &[(&str, &str)]| -> Vec<(String, String)> {
            l.iter().map(|(i, n)| ((*i).into(), (*n).into())).collect()
        };
        let avant = noms(&[("a", "Zoé"), ("b", "Max")]);
        let renomme = |apres| super::un_renomme(&avant, &noms(apres));
        assert!(renomme(&[("a", "Zoé"), ("b", "Léa")]));
        // Parti, arrivé, ou remplacé par un autre du même nom : rien à suivre.
        assert!(!renomme(&[("a", "Zoé")]));
        assert!(!renomme(&[("a", "Zoé"), ("b", "Max"), ("c", "Léa")]));
        assert!(!renomme(&[("a", "Zoé"), ("c", "Max")]));
    }

    #[test]
    fn the_agents_are_those_of_the_engine() {
        let d = tempfile::tempdir().unwrap();
        let store = binome_store::Store::open(d.path()).unwrap();
        let s = super::AppState::new(store, "jeton");
        assert!(std::ptr::eq(s.agents(), s.agents()));
    }

    #[test]
    fn random_tokens_are_long_hex_and_distinct() {
        let a = super::random_token();
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, super::random_token());
    }

    #[test]
    fn each_api_error_has_its_status() {
        use super::ApiError;
        use axum::response::IntoResponse;
        let status = |e: ApiError| e.into_response().status().as_u16();
        assert_eq!(status(ApiError::NotFound("x".into())), 404);
        assert_eq!(status(ApiError::BadRequest("x".into())), 400);
        assert_eq!(status(ApiError::Forbidden("x".into())), 403);
        assert_eq!(status(ApiError::Conflict("x".into())), 409);
        // Un moteur de transcription qui ne répond pas : 503 ; le trousseau
        // injoignable garde son 500 (voir docs/securite.md).
        assert_eq!(status(ApiError::EngineDown("x".into())), 503);
        assert_eq!(status(ApiError::Unavailable("x".into())), 500);
        assert_eq!(status(ApiError::Internal(anyhow::anyhow!("x"))), 500);
    }
}
