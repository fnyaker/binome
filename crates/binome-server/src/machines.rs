//! Les machines reliées à ce Binome (`docs/connecteur.md`) : les inscrire avec
//! un code, les montrer, les retirer, et recevoir leur connexion.
//!
//! Aucune ne reçoit encore de travail d'elle-même : elles ne sont pas dans les
//! places (`binome-agents/src/places.rs`). `AppState::projet_distant` y lance
//! un conteneur.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Extension, Path, State};
use axum::response::Response;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use binome_connecteur::{
    Accueil, Adieu, Delais, Identite, Lien, Machine, Permis, Prise, Registre, depuis_messages,
};
use binome_distant::{Comptoir, Distant, SOCKET};
use binome_store::Store;
use futures_util::{SinkExt, StreamExt, future};
use serde_json::{Value, json};

use crate::acces::Provenance;
use crate::{ApiError, AppState};

/// Le temps d'aller jusqu'au PC, d'y installer Binome s'il le faut, et de
/// coller la commande.
const VIE_CODE: Duration = Duration::from_secs(15 * 60);
/// Un message ne porte qu'un enregistrement TLS, bien plus petit.
const MESSAGE_MAX: usize = 1 << 20;

/// L'accueil des machines, ouvert à la première demande, et les conteneurs
/// qu'elles font tourner.
pub(crate) struct Machines(Mutex<Option<Arc<Accueil>>>, Arc<Comptoir>);

impl Default for Machines {
    fn default() -> Self {
        // Lu au démarrage : une mise à jour remplace ensuite ce fichier.
        let binome = std::env::current_exe().unwrap_or_else(|_| "binome".into());
        let passer = "conteneur-distant";
        let comptoir = Comptoir::nouveau(binome, &[passer], &[passer, "--arreter"]);
        Self(Mutex::default(), comptoir)
    }
}

impl Machines {
    /// Un fichier illisible est une erreur, réessayée la fois suivante : le
    /// remplacer ferait oublier toutes les machines.
    fn accueil(&self, store: &Store) -> Result<Arc<Accueil>, ApiError> {
        let mut garde = self.0.lock().unwrap();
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
        Some(self.1.chez(machine, lien, projet))
    }

    /// Répond à ce qu'une machine ouvre ici, jusqu'à la fin de son lien.
    async fn repondre(&self, machine: &str, lien: &Lien) {
        while let Some(entrant) = lien.accepter().await {
            let (comptoir, machine) = (self.1.clone(), machine.to_owned());
            tokio::spawn(async move { comptoir.recevoir(&machine, entrant).await });
        }
    }

    /// Dit au revoir aux machines, qui rappelleront.
    pub(crate) async fn fermer(&self) {
        let accueil = self.0.lock().unwrap().clone();
        if let Some(a) = accueil {
            a.fermer().await;
        }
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
        tokio::select! {
            () = s.machines().repondre(&machine.id, &lien) => {}
            () = coupure => lien.fermer(Adieu::Arret),
        }
        tracing::info!(machine = %machine.nom, "machine partie");
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_connecteur::{Adresse, Connecteur, Fin, Inscription, Moyens, Route};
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
