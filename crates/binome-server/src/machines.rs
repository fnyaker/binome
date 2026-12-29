//! Les machines reliées à ce Binome (`docs/connecteur.md`) : les inscrire avec
//! un code, les montrer, les retirer, et recevoir leur connexion. Celles qui
//! acceptent des projets prennent rang dans les places
//! (`binome-agents/src/places.rs`) : des agents peuvent y travailler.

mod arret;
#[cfg(test)]
mod essai;
pub(crate) mod miroirs;
pub(crate) mod programme;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Extension, Path, State};
use axum::response::Response;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use binome_agents::places::Places;
use binome_connecteur::{
    Accueil, Adieu, Delais, Identite, Lien, Machine, Moyens, Permis, Prise, Registre,
    depuis_messages,
};
use binome_distant::{Comptoir, Distant, ETEINDRE, Offre, SOCKET};
use binome_langue::tr;
use binome_machines::Coeurs;
use binome_store::Store;
use futures_util::{SinkExt, StreamExt, future};
use serde_json::{Value, json};

use crate::acces::Provenance;
use crate::{ApiError, AppState};
use arret::Arret;
use miroirs::{Distance, Miroirs};

/// Le temps d'aller jusqu'au PC, d'y installer Binome s'il le faut, et de
/// coller la commande.
const VIE_CODE: Duration = Duration::from_secs(15 * 60);
/// Un message ne porte qu'un enregistrement TLS, bien plus petit.
const MESSAGE_MAX: usize = 1 << 20;

/// L'accueil des machines, ouvert à la première demande, et les conteneurs
/// qu'elles font tourner.
pub(crate) struct Machines {
    accueil: Mutex<Option<Arc<Accueil>>>,
    comptoir: Arc<Comptoir>,
    miroirs: Arc<Miroirs>,
    /// Les projets qui travaillent sur une machine.
    travaux: Mutex<Vec<Weak<Distance>>>,
    /// Les machines qui s'éteignent, par leur id. Verrou pris avant celui des
    /// `travaux` : un agent ne s'y glisse pas entre les deux.
    arrets: Mutex<HashMap<String, Arc<Arret>>>,
    programme: programme::Programme,
}

impl Default for Machines {
    fn default() -> Self {
        // Lu au démarrage : une mise à jour remplace ensuite ce fichier.
        let binome = std::env::current_exe().unwrap_or_else(|_| "binome".into());
        let passer = "conteneur-distant";
        let comptoir = Comptoir::nouveau(binome, &[passer], &[passer, "--arreter"]);
        Self {
            accueil: Mutex::default(),
            comptoir,
            miroirs: Arc::default(),
            travaux: Mutex::default(),
            arrets: Mutex::default(),
            programme: Default::default(),
        }
    }
}

impl Machines {
    /// Un fichier illisible est une erreur, réessayée la fois suivante : le
    /// remplacer ferait oublier toutes les machines.
    fn accueil(&self, store: &Store) -> Result<Arc<Accueil>, ApiError> {
        let mut garde = self.accueil.lock().unwrap();
        if let Some(a) = &*garde {
            return Ok(a.clone());
        }
        let illisible = |quoi: &str, e: &dyn std::fmt::Display| {
            ApiError::Unavailable(tr!("La liste des machines est illisible ({quoi}) : {e}"))
        };
        let registre = Registre::ouvrir(store.root().join("machines.json"))
            .map_err(|e| illisible("machines.json", &e))?;
        let identite = Identite::du_fichier(&store.root().join("serveur.pem"))
            .map_err(|e| illisible("serveur.pem", &e))?;
        // Une machine n'ouvre ici que les sockets citées par ses conteneurs, que
        // le comptoir vérifie une à une, et ne demande que son propre arrêt.
        let permis = Permis::pour([SOCKET, ETEINDRE]);
        let a = Accueil::nouveau(identite, registre, permis, Delais::default());
        Ok(garde.insert(a).clone())
    }

    pub(crate) fn distant(&self, store: &Store, machine: &str, projet: &str) -> Option<Distant> {
        let lien = self.accueil(store).ok()?.lien(machine)?;
        Some(self.comptoir.chez(machine, lien, projet))
    }

    /// Le projet dont le dossier est `dossier`, sur la machine de ce nom, et ce
    /// qu'elle offre. Rien si elle n'est plus reliée, ou s'éteint.
    pub(crate) fn rejoindre(
        &self,
        store: &Store,
        nom: &str,
        projet: &str,
        dossier: &std::path::Path,
    ) -> Option<(Arc<Distance>, Moyens)> {
        let machines = self.accueil(store).ok()?.machines();
        let m = machines.into_iter().find(|m| m.active() && m.nom == nom)?;
        let chez = self.distant(store, &m.id, projet)?;
        let miroirs = self.miroirs.clone();
        let d = Arc::new(Distance::nouvelle(
            chez, nom, projet, dossier, store, miroirs,
        ));
        let arrets = self.arrets.lock().unwrap();
        if arrets.contains_key(&m.id) {
            return None;
        }
        let mut travaux = self.travaux.lock().unwrap();
        travaux.retain(|t| t.upgrade().is_some());
        travaux.push(Arc::downgrade(&d));
        Some((d, m.moyens))
    }

    /// Ce qui travaille sur la machine de ce nom, par projet : jamais vide.
    fn travaux(&self, nom: &str) -> BTreeMap<String, Vec<Arc<Distance>>> {
        let mut projets: BTreeMap<_, Vec<_>> = BTreeMap::new();
        let travaux = self.travaux.lock().unwrap();
        let ici = travaux.iter().filter_map(Weak::upgrade);
        for t in ici.filter(|t| t.machine == nom && !t.chez.parti()) {
            projets.entry(t.projet.clone()).or_default().push(t);
        }
        projets
    }

    /// Cette machine a lâché : qui la redemande l'attend, sauf si elle est déjà
    /// revenue.
    pub(crate) fn constater(&self, store: &Store, places: &Places, nom: &str) {
        let Ok(accueil) = self.accueil(store) else {
            return;
        };
        let machines = accueil.machines();
        let revenue = machines
            .iter()
            .find(|m| m.active() && m.nom == nom)
            .is_some_and(|m| {
                // L'ancien lien peut y être encore, fini.
                let vit = accueil.lien(&m.id).is_some_and(|l| l.fini().is_none());
                vit && !self.arrets.lock().unwrap().contains_key(&m.id)
            });
        if !revenue {
            places.eteindre(nom);
        }
    }

    /// Les machines connues prennent rang, éteintes tant qu'elles n'ont pas
    /// rappelé : qui en attend une l'attend au lieu d'être refusé.
    pub(crate) fn ranger(&self, store: &Store, places: &Places) {
        // Rien n'a jamais été relié : rien à ouvrir.
        if !store.root().join("machines.json").exists() {
            return;
        }
        match self.accueil(store) {
            Ok(a) => {
                for m in a.machines().iter().filter(|m| m.active()) {
                    placer(places, m, None, false);
                }
            }
            Err(_) => tracing::warn!("la liste des machines est illisible"),
        }
    }

    /// Le dépôt où se réunit le travail d'un projet. Bloquant.
    pub(crate) fn depot(
        &self,
        store: &Store,
        projet: &str,
    ) -> Result<Arc<binome_partage::Depot>, binome_partage::Echec> {
        self.miroirs.depot(store, projet)
    }

    /// Le projet est supprimé.
    pub(crate) fn oublier_projet(&self, store: &Store, projet: &str) {
        self.miroirs.oublier(store, projet);
    }

    /// Répond à ce qu'une machine ouvre ici, jusqu'à la fin de son lien.
    async fn repondre(&self, s: &AppState, machine: &Machine, lien: &Lien) {
        while let Some(entrant) = lien.accepter().await {
            if entrant.entete.genre == ETEINDRE {
                let forcer = entrant.entete.details["forcer"] == true;
                let arret = eteindre(s, machine, lien, forcer);
                let mut flux = entrant.flux;
                tokio::spawn(async move { arret.raconter(&mut flux).await });
                continue;
            }
            let (comptoir, machine) = (self.comptoir.clone(), machine.id.clone());
            tokio::spawn(async move { comptoir.recevoir(&machine, entrant).await });
        }
    }

    /// Dit au revoir aux machines, qui rappelleront.
    pub(crate) async fn fermer(&self) {
        let accueil = self.accueil.lock().unwrap().clone();
        if let Some(a) = accueil {
            a.fermer().await;
        }
    }
}

/// Ce que cette machine offre aux agents, à cet instant.
fn placer(places: &Places, m: &Machine, offre: Option<Offre>, allumee: bool) {
    let machine = binome_machines::Machine {
        coeurs: Coeurs::milliemes(m.moyens.coeurs.saturating_mul(1000)),
        memoire_mo: m.moyens.memoire_mo,
        gpu: false,
        allumee,
        plafonds: Default::default(),
        projets: offre.and_then(|o| o.projets),
    };
    if let Err(e) = places.regler_machine(&m.nom, machine) {
        tracing::warn!("machine sans place : {e}");
    }
}

/// Une machine reliée prend rang si elle accepte des projets, et ce qu'elle a
/// gardé d'une coupure revient.
async fn arriver(s: &AppState, m: &Machine, lien: &Lien) {
    let places = s.agents().places();
    let Ok(offre) = binome_distant::offre(lien).await else {
        return;
    };
    if offre.projets.as_ref().is_some_and(|p| p.is_empty()) {
        return places.oublier_machine(&m.nom);
    }
    placer(places, m, Some(offre), true);
    let (ici, nom) = (s.clone(), m.nom.clone());
    let projets =
        tokio::task::spawn_blocking(move || ici.machines().miroirs.projets_de(ici.store(), &nom));
    for projet in projets.await.unwrap_or_default() {
        if let Ok(room) = s.room_prete(&projet).await {
            room.chat().rattraper(&m.nom).await;
        }
    }
}

/// Vide cette machine pour qu'elle puisse s'éteindre, sans attendre la fin d'un
/// tour. Déjà demandé : recommence ce qui bloque ou, `forcer`, s'en passe.
fn eteindre(s: &AppState, m: &Machine, lien: &Lien, forcer: bool) -> Arc<Arret> {
    let mut arrets = s.machines().arrets.lock().unwrap();
    if let Some(a) = arrets.get(&m.id) {
        a.insister(forcer);
        return a.clone();
    }
    let (arret, mut ordres) = Arret::nouveau();
    arrets.insert(m.id.clone(), arret.clone());
    s.agents().places().eteindre(&m.nom);
    let (s, m, lien, a) = (s.clone(), m.clone(), lien.clone(), arret.clone());
    tokio::spawn(async move {
        let vider = async {
            let _gels = a.vider(&s, &m, &mut ordres).await;
            std::future::pending::<()>().await
        };
        let renonce = tokio::select! {
            () = vider => false,
            () = a.fin.cancelled() => true,
            _ = lien.fin() => false,
        };
        s.machines().arrets.lock().unwrap().remove(&m.id);
        if renonce {
            arriver(&s, &m, &lien).await;
        }
    });
    arret
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/machines", get(lister))
        .route("/api/machines/code", post(inviter))
        .route("/api/machines/{id}", delete(retirer))
        .route(
            "/api/machines/{id}/arret",
            post(demander_arret).delete(renoncer),
        )
}

/// Ce que l'interface montre d'une machine : jamais son empreinte.
fn vue(m: &Machine, reliee: bool, arret: Option<&Arc<Arret>>) -> Value {
    json!({
        "arret": arret.map(|a| a.etat()),
        "id": m.id, "nom": m.nom, "worker": m.worker,
        "inscriteLe": m.inscrite_le, "vueLe": m.vue_le,
        "reliee": reliee, "moyens": m.moyens,
    })
}

fn adresse(s: &AppState) -> Option<String> {
    s.acces().actif().map(|a| a.origine())
}

fn etat(s: &AppState, accueil: &Accueil) -> Json<Value> {
    let machines = accueil.machines();
    let actives = machines.iter().filter(|m| m.active());
    let arrets = s.machines().arrets.lock().unwrap();
    let vues: Vec<Value> = actives
        .map(|m| vue(m, accueil.lien(&m.id).is_some(), arrets.get(&m.id)))
        .collect();
    Json(json!({ "adresse": adresse(s), "machines": vues }))
}

/// `GET /api/machines`.
async fn lister(State(s): State<AppState>) -> Result<Json<Value>, ApiError> {
    let accueil = s.machines().accueil(s.store())?;
    Ok(etat(&s, &accueil))
}

#[derive(Default, serde::Deserialize)]
struct DemandeCode {
    #[serde(default)]
    worker: bool,
}

/// `POST /api/machines/code` : la commande à coller sur le PC à relier, ou,
/// `worker`, sur la machine à installer (`docs/workers.md`). Elle télécharge ce
/// Binome ; s'il n'est pas pour Linux, un PC doit déjà avoir le sien.
async fn inviter(
    State(s): State<AppState>,
    corps: Option<Json<DemandeCode>>,
) -> Result<Json<Value>, ApiError> {
    let accueil = s.machines().accueil(s.store())?;
    let adresse = adresse(&s).ok_or_else(|| {
        ApiError::Conflict(
            tr!("Un autre PC ne peut pas encore joindre Binome. Ouvre d'abord l'accès dans Réglages, « Appareils », « Accès depuis un téléphone ».").into(),
        )
    })?;
    let worker = corps.is_some_and(|Json(c)| c.worker);
    let programme = &s.machines().programme;
    let telecharger = if worker || programme.pour_linux() {
        Some(programme.offrir(VIE_CODE).await?)
    } else {
        None
    };
    let invitation = adresse
        .parse()
        .and_then(|a| accueil.inviter(a, VIE_CODE))
        .map_err(|e| ApiError::Internal(e.into()))?
        .to_string();
    // Entre apostrophes : certains terminaux donnent un sens au « # ».
    let telecharge = telecharger.is_some();
    let (fichier, lancer) = if worker {
        ("binome-worker", "sudo ./binome-worker worker --paquets")
    } else {
        ("binome-pc", "./binome-pc connecter --installer")
    };
    let commande = match telecharger {
        None => format!("binome connecter '{invitation}'"),
        // « -k » : le certificat peut être fait maison. L'empreinte, qui vient
        // de cet écran, dit si le programme est le bon.
        Some((jeton, empreinte)) => format!(
            "curl -fSko {fichier} '{adresse}/api/machines/programme/{jeton}' && \
             echo '{empreinte}  {fichier}' | sha256sum -c && \
             chmod +x {fichier} && {lancer} '{invitation}'"
        ),
    };
    Ok(Json(json!({
        "commande": commande,
        "telecharge": telecharge,
        "processeur": std::env::consts::ARCH,
        "invitation": invitation,
        "secondes": VIE_CODE.as_secs(),
    })))
}

/// `DELETE /api/machines/{id}` : coupe la machine, dont la clé ne vaut plus rien.
async fn retirer(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let accueil = s.machines().accueil(s.store())?;
    let retiree = accueil.revoquer(&id).await;
    if !retiree.map_err(|e| ApiError::Unavailable(e.to_string()))? {
        return Err(ApiError::NotFound(id));
    }
    if let Some(m) = accueil.machines().iter().find(|m| m.id == id) {
        s.agents().places().oublier_machine(&m.nom);
    }
    Ok(etat(&s, &accueil))
}

#[derive(Default, serde::Deserialize)]
struct DemandeArret {
    #[serde(default)]
    forcer: bool,
}

/// `POST /api/machines/{id}/arret` : « J'éteins ce PC ».
async fn demander_arret(
    State(s): State<AppState>,
    Path(id): Path<String>,
    corps: Option<Json<DemandeArret>>,
) -> Result<Json<Value>, ApiError> {
    let accueil = s.machines().accueil(s.store())?;
    let machines = accueil.machines();
    let m = machines.iter().find(|m| m.active() && m.id == id);
    let m = m.ok_or_else(|| ApiError::NotFound(id.clone()))?;
    let lien = accueil
        .lien(&id)
        .ok_or_else(|| ApiError::Conflict(tr!("« {} » n'est pas reliée en ce moment.", m.nom)))?;
    let forcer = corps.is_some_and(|Json(c)| c.forcer);
    eteindre(&s, m, &lien, forcer);
    Ok(etat(&s, &accueil))
}

/// `DELETE /api/machines/{id}/arret` : finalement, ce PC continue.
async fn renoncer(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let accueil = s.machines().accueil(s.store())?;
    let arret = s.machines().arrets.lock().unwrap().remove(&id);
    arret.ok_or(ApiError::NotFound(id))?.fin.cancel();
    Ok(etat(&s, &accueil))
}

fn tuyau(ws: WebSocket) -> impl Prise {
    let (ecriture, lecture) = ws.split();
    let lecture = lecture.filter_map(|m| {
        future::ready(match m {
            Ok(Message::Binary(o)) => Some(Ok(o)),
            Ok(_) => None,
            Err(e) => Some(Err(std::io::Error::other(e))),
        })
    });
    let ecriture = ecriture
        .with(|o| future::ok::<_, axum::Error>(Message::Binary(o)))
        .sink_map_err(std::io::Error::other);
    depuis_messages(lecture, ecriture)
}

/// La connexion d'une machine, sans jeton : elle prouve qui elle est à
/// l'intérieur. Fermer l'accès la coupe, sauf si elle vient de ce PC.
pub(crate) async fn lien(
    State(s): State<AppState>,
    Extension(provenance): Extension<Provenance>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let accueil = s.machines().accueil(s.store())?;
    let mut coupure = match provenance {
        Provenance::Local => Box::pin(future::pending()),
        Provenance::Distante => s
            .acces()
            .fermeture()
            .ok_or_else(|| ApiError::Forbidden(tr!("L'accès distant est fermé.").into()))?,
    };
    let ws = ws.max_message_size(MESSAGE_MAX).max_frame_size(MESSAGE_MAX);
    Ok(ws.on_upgrade(async move |ws| {
        let recue = tokio::select! {
            r = accueil.recevoir(tuyau(ws)) => r,
            () = &mut coupure => return,
        };
        let (machine, lien) = match recue {
            Ok(r) => r,
            // Sans jeton, n'importe qui peut appeler : pas de quoi remplir le journal.
            Err(e) => return tracing::debug!("une machine n'est pas entrée : {e}"),
        };
        tracing::info!(machine = %machine.nom, "machine reliée");
        let vivre = async {
            tokio::join!(
                s.machines().repondre(&s, &machine, &lien),
                arriver(&s, &machine, &lien),
            )
        };
        tokio::select! {
            _ = vivre => {}
            () = coupure => lien.fermer(Adieu::Arret),
        }
        let places = s.agents().places();
        s.machines().constater(s.store(), places, &machine.nom);
        tracing::info!(machine = %machine.nom, "machine partie");
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_connecteur::Fin;
    use binome_machines::Choix;
    use essai::relier;

    fn ouvrir(machines: &Machines, store: &Store) -> Arc<Accueil> {
        let accueil = machines.accueil(store);
        accueil.unwrap_or_else(|_| panic!("l'accueil s'ouvre"))
    }

    #[tokio::test]
    async fn binome_qui_s_arrete_dit_au_revoir() {
        let d = tempfile::tempdir().unwrap();
        let machines = Machines::default();
        // Rien d'ouvert : rien à faire.
        machines.fermer().await;
        let accueil = ouvrir(&machines, &Store::open(d.path()).unwrap());
        let (_pc, lien) = relier(&accueil, d.path(), "PC", Permis::default()).await;
        machines.fermer().await;
        assert_eq!(lien.fini(), Some(Fin::Adieu(Adieu::Arret)));
    }

    /// Chaque machine répond d'elle seule.
    #[tokio::test]
    async fn une_machine_partie_ou_qui_s_eteint_ne_travaille_plus() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(d.path()).unwrap();
        let (machines, places) = (Machines::default(), Places::default());
        let accueil = ouvrir(&machines, &store);
        let (_tour, _lien) = relier(&accueil, d.path(), "tour", Permis::default()).await;
        let (salon, _lien) = relier(&accueil, d.path(), "salon", Permis::default()).await;
        for m in accueil.machines() {
            accueil.attendre(&m.id).await;
            placer(&places, &m, None, true);
        }
        let eteintes = || {
            ["tour", "salon"].map(|nom| {
                machines.constater(&store, &places, nom);
                places.eteinte(&Choix::Seulement(nom.into())).is_some()
            })
        };
        let occupees =
            || ["tour", "salon"].map(|nom| machines.travaux(nom).into_keys().collect::<Vec<_>>());
        let rejoindre = |nom| machines.rejoindre(&store, nom, "p1", d.path());
        assert_eq!(eteintes(), [false, false]);
        assert_eq!(occupees(), [vec![], vec![] as Vec<String>]);
        let _la_bas = rejoindre("salon").unwrap();
        assert_eq!(occupees(), [vec![], vec!["p1".to_string()]]);

        salon.arreter().await;
        accueil
            .lien(&accueil.machines()[1].id)
            .map(|l| async move { l.fin().await });
        assert_eq!(eteintes(), [false, true]);
        assert_eq!(occupees(), [vec![], vec![] as Vec<String>]);
        assert!(rejoindre("salon").is_none());

        // Reliée encore, mais son humain l'éteint.
        let tour = accueil.machines()[0].id.clone();
        machines
            .arrets
            .lock()
            .unwrap()
            .insert(tour, Arret::nouveau().0);
        assert!(rejoindre("tour").is_none());
        assert_eq!(eteintes(), [true, true]);
    }
}
