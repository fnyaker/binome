//! Les machines reliées à ce Binome (`docs/connecteur.md`) : les inscrire avec
//! un code, les montrer, les retirer, et recevoir leur connexion. Celles qui
//! acceptent des projets prennent rang dans les places
//! (`binome-agents/src/places.rs`) : des agents peuvent y travailler.

pub(crate) mod miroirs;

use std::sync::{Arc, Mutex};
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
use binome_distant::{Comptoir, Distant, Offre, SOCKET};
use binome_machines::Coeurs;
use binome_store::Store;
use futures_util::{SinkExt, StreamExt, future};
use serde_json::{Value, json};

use crate::acces::Provenance;
use crate::{ApiError, AppState};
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
            ApiError::Unavailable(format!(
                "La liste des machines est illisible ({quoi}) : {e}"
            ))
        };
        let registre = Registre::ouvrir(store.root().join("machines.json"))
            .map_err(|e| illisible("machines.json", &e))?;
        let identite = Identite::du_fichier(&store.root().join("serveur.pem"))
            .map_err(|e| illisible("serveur.pem", &e))?;
        // Une machine n'ouvre ici que les sockets citées par ses conteneurs, que
        // le comptoir vérifie une à une.
        let permis = Permis::pour([SOCKET]);
        let a = Accueil::nouveau(identite, registre, permis, Delais::default());
        Ok(garde.insert(a).clone())
    }

    pub(crate) fn distant(&self, store: &Store, machine: &str, projet: &str) -> Option<Distant> {
        let lien = self.accueil(store).ok()?.lien(machine)?;
        Some(self.comptoir.chez(machine, lien, projet))
    }

    /// Le projet dont le dossier est `dossier`, sur la machine de ce nom, et ce
    /// qu'elle offre.
    pub(crate) fn rejoindre(
        &self,
        store: &Store,
        nom: &str,
        projet: &str,
        dossier: &std::path::Path,
    ) -> Option<(Distance, Moyens)> {
        let machines = self.accueil(store).ok()?.machines();
        let m = machines.into_iter().find(|m| m.active() && m.nom == nom)?;
        let chez = self.distant(store, &m.id, projet)?;
        let miroirs = self.miroirs.clone();
        let d = Distance::nouvelle(chez, nom, projet, dossier, store, miroirs);
        Some((d, m.moyens))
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

    /// Le projet est supprimé.
    pub(crate) fn oublier_projet(&self, store: &Store, projet: &str) {
        self.miroirs.oublier(store, projet);
    }

    /// Répond à ce qu'une machine ouvre ici, jusqu'à la fin de son lien.
    async fn repondre(&self, machine: &str, lien: &Lien) {
        while let Some(entrant) = lien.accepter().await {
            let (comptoir, machine) = (self.comptoir.clone(), machine.to_owned());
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

/// Plus de lien avec elle, sauf si elle a déjà rappelé.
fn partir(s: &AppState, accueil: &Accueil, m: &Machine) {
    let places = s.agents().places();
    let connue = places.machines().iter().any(|p| p.nom == m.nom);
    // L'ancien lien peut y être encore, fini.
    if connue && accueil.lien(&m.id).is_none_or(|l| l.fini().is_some()) {
        placer(places, m, None, false);
    }
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/machines", get(lister))
        .route("/api/machines/code", post(inviter))
        .route("/api/machines/{id}", delete(retirer))
}

/// Ce que l'interface montre d'une machine : jamais son empreinte.
fn vue(m: &Machine, reliee: bool) -> Value {
    json!({
        "id": m.id, "nom": m.nom, "inscriteLe": m.inscrite_le, "vueLe": m.vue_le,
        "reliee": reliee, "moyens": m.moyens,
    })
}

fn adresse(s: &AppState) -> Option<String> {
    s.acces().actif().map(|a| a.origine())
}

fn etat(s: &AppState, accueil: &Accueil) -> Json<Value> {
    let machines = accueil.machines();
    let actives = machines.iter().filter(|m| m.active());
    let vues: Vec<Value> = actives
        .map(|m| vue(m, accueil.lien(&m.id).is_some()))
        .collect();
    Json(json!({ "adresse": adresse(s), "machines": vues }))
}

/// `GET /api/machines`.
async fn lister(State(s): State<AppState>) -> Result<Json<Value>, ApiError> {
    let accueil = s.machines().accueil(s.store())?;
    Ok(etat(&s, &accueil))
}

/// `POST /api/machines/code` : la commande à coller sur le PC à relier.
async fn inviter(State(s): State<AppState>) -> Result<Json<Value>, ApiError> {
    let accueil = s.machines().accueil(s.store())?;
    let adresse = adresse(&s).ok_or_else(|| {
        ApiError::Conflict(
            "Un autre PC ne peut pas encore joindre Binome. Ouvre d'abord l'accès dans Réglages, « Appareils », « Accès depuis un téléphone ».".into(),
        )
    })?;
    let invitation = adresse
        .parse()
        .and_then(|a| accueil.inviter(a, VIE_CODE))
        .map_err(|e| ApiError::Internal(e.into()))?
        .to_string();
    Ok(Json(json!({
        // Entre apostrophes : certains terminaux donnent un sens au « # ».
        "commande": format!("binome connecter '{invitation}'"),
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
            .ok_or_else(|| ApiError::Forbidden("L'accès distant est fermé.".into()))?,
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
                s.machines().repondre(&machine.id, &lien),
                arriver(&s, &machine, &lien),
            )
        };
        tokio::select! {
            _ = vivre => {}
            () = coupure => lien.fermer(Adieu::Arret),
        }
        partir(&s, &accueil, &machine);
        tracing::info!(machine = %machine.nom, "machine partie");
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_connecteur::{Adresse, Connecteur, Fin, Inscription, Route};
    use futures_util::future::BoxFuture;

    /// Un PC et son serveur dans le même programme.
    struct Fil(Arc<Accueil>);

    impl Route for Fil {
        fn joindre<'a>(&'a self, _: &'a Adresse) -> BoxFuture<'a, std::io::Result<Box<dyn Prise>>> {
            let (ici, la_bas) = tokio::io::duplex(65_536);
            let accueil = self.0.clone();
            tokio::spawn(async move { accueil.recevoir(la_bas).await.map(|_| ()) });
            Box::pin(future::ok(Box::new(ici) as Box<dyn Prise>))
        }
    }

    #[tokio::test]
    async fn binome_qui_s_arrete_dit_au_revoir() {
        let d = tempfile::tempdir().unwrap();
        let machines = Machines::default();
        // Rien d'ouvert : rien à faire.
        machines.fermer().await;
        let accueil = machines.accueil(&Store::open(d.path()).unwrap());
        let accueil = accueil.unwrap_or_else(|_| panic!("l'accueil s'ouvre"));
        let invitation = accueil.inviter("https://a.b".parse().unwrap(), VIE_CODE);
        let chemin = d.path().join("pc.json");
        Inscription::nouvelle(invitation.unwrap(), "PC")
            .unwrap()
            .garder(&chemin)
            .unwrap();
        let (rien, delais) = (Permis::default(), Delais::default());
        let pc = Connecteur::lancer(chemin, Fil(accueil), Moyens::default(), rien, delais).unwrap();
        let lien = pc.relie().await.unwrap();
        machines.fermer().await;
        assert_eq!(lien.fini(), Some(Fin::Adieu(Adieu::Arret)));
    }
}
