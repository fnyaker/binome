//! L'appel depuis l'extérieur (voir `docs/flux.md`, § 4) : une adresse propre
//! à un flux, avec un secret, là où le moteur écoute déjà. L'humain la crée,
//! la change ou la retire ; qui la connaît lance ce flux, et rien d'autre.

use axum::Json;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use binome_flux::declencheurs::Declencheur;
use binome_flux::doc::Fiche;
use binome_flux::modele::lire_champs;
use binome_langue::tr;
use binome_store::appels::Adresse;
use serde_json::{Map, Value, json};

use super::{Lancement, Origine, Quoi, a_declencheur};
use crate::cartes::api::Refus;
use crate::room::Room;
use crate::{AppState, random_token};

/// Le plus gros corps d'un appel : 256 Kio.
pub(crate) const CORPS_MAX: usize = 262_144;
/// Le genre de l'origine d'un tel départ.
const GENRE: &str = "appel_exterieur";

fn refus(texte: impl ToString) -> Refus {
    Refus(StatusCode::CONFLICT, texte.to_string())
}

/// Ce que l'interface sait d'une adresse : jamais son secret.
fn montrer(a: Option<&Adresse>) -> Value {
    a.map_or(
        Value::Null,
        |a| json!({ "cree": a.cree, "dernier": a.dernier }),
    )
}

/// `GET …/flux/{flux}/adresse` : quand elle a été créée et appelée ; `null` :
/// le flux n'en a pas.
pub(crate) async fn lire(
    State(s): State<AppState>,
    Path((projet, flux)): Path<(String, String)>,
) -> Result<Json<Value>, Refus> {
    let adresses = s.store().appels(&projet).map_err(refus)?;
    Ok(Json(montrer(adresses.get(&flux))))
}

/// `POST …/flux/{flux}/adresse` : une nouvelle adresse ; l'ancienne ne vaut
/// plus rien. Son secret n'est donné qu'ici, une fois.
pub(crate) async fn creer(
    State(s): State<AppState>,
    Path((projet, flux)): Path<(String, String)>,
) -> Result<Json<Value>, Refus> {
    let room = s.room_prete(&projet).await?;
    if room.lecture_seule() {
        return Err(refus(tr!("Le projet est ouvert en lecture seule.")));
    }
    let f = room.fiche_flux(&flux).map_err(refus)?;
    let secret = random_token();
    let adresse = Adresse::nouvelle(&secret, &crate::chat::now_rfc3339());
    let mut dit = montrer(Some(&adresse));
    s.store()
        .changer_appels(&projet, |l| drop(l.insert(f.id.clone(), adresse)))
        .map_err(refus)?;
    let chemin = format!("/api/appels/{projet}/{}/{secret}", f.id);
    let mut adresses = vec![format!("http://127.0.0.1:{}{chemin}", s.port())];
    adresses.extend(
        s.acces()
            .actif()
            .map(|a| format!("{}{chemin}", a.origine())),
    );
    dit["adresses"] = json!(adresses);
    Ok(Json(dit))
}

/// `DELETE …/flux/{flux}/adresse` : l'adresse ne vaut plus rien.
pub(crate) async fn revoquer(
    State(s): State<AppState>,
    Path((projet, flux)): Path<(String, String)>,
) -> Result<StatusCode, Refus> {
    s.store()
        .changer_appels(&projet, |l| drop(l.remove(&flux)))
        .map_err(refus)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/appels/{projet}/{flux}/{secret}`, sans autre jeton : le secret
/// en tient lieu. Un projet, un flux ou un secret inconnu : la même réponse.
pub(crate) async fn recevoir(
    State(s): State<AppState>,
    Path((projet, flux, secret)): Path<(String, String, String)>,
    corps: Result<Bytes, BytesRejection>,
) -> Response {
    let connue = s
        .store()
        .appels(&projet)
        .is_ok_and(|l| l.get(&flux).is_some_and(|a| a.est(&secret)));
    let inconnue = || Refus(StatusCode::NOT_FOUND, tr!("Adresse inconnue.").into());
    if !connue {
        return inconnue().into_response();
    }
    let corps = match corps {
        Ok(c) => c,
        Err(e) => {
            let trop = e.status() == StatusCode::PAYLOAD_TOO_LARGE;
            let texte = if trop {
                tr!("Le corps dépasse 256 Kio.")
            } else {
                tr!("Le corps n'est pas arrivé en entier.")
            };
            return Refus(e.status(), texte.into()).into_response();
        }
    };
    let Ok(room) = s.room_prete(&projet).await else {
        return inconnue().into_response();
    };
    match room.appeler_de_l_exterieur(&flux, &corps) {
        Ok(execution) => {
            noter(&s, &projet, &flux);
            let dit = Json(json!({ "execution": execution }));
            (StatusCode::ACCEPTED, dit).into_response()
        }
        Err(r) if r.0 == StatusCode::TOO_MANY_REQUESTS => {
            ([(header::RETRY_AFTER, "60")], r).into_response()
        }
        Err(r) => r.into_response(),
    }
}

/// Retient le dernier appel, à la minute près : le fichier ne s'écrit pas à
/// chacun.
fn noter(s: &AppState, projet: &str, flux: &str) {
    let maintenant = crate::chat::now_rfc3339();
    let note = s.store().changer_appels(projet, |l| {
        if let Some(a) = l.get_mut(flux) {
            let meme = |d: &String| d.get(..16) == maintenant.get(..16);
            if !a.dernier.as_ref().is_some_and(meme) {
                a.dernier = Some(maintenant);
            }
        }
    });
    if let Err(e) = note {
        tracing::warn!("appel reçu non noté : {e}");
    }
}

/// L'entrée du flux : les champs qu'il déclare, pris dans le corps, et le corps
/// entier.
fn entree(f: &Fiche, corps: &[u8]) -> Result<Value, String> {
    let corps: Value = match corps.trim_ascii() {
        [] => json!({}),
        c => serde_json::from_slice(c).map_err(|e| tr!("Le corps n'est pas du JSON : {e}."))?,
    };
    let champs = f.flux.entree();
    let mut donnees = Map::new();
    for c in &champs {
        if let Some(v) = corps.get(&c.nom) {
            donnees.insert(c.nom.clone(), v.clone());
        }
    }
    donnees.entry("corps").or_insert(corps);
    let donnees = Value::Object(donnees);
    lire_champs(&champs, &donnees)?;
    Ok(donnees)
}

impl Room {
    /// Lance le flux ; `Err` : ce que répond l'adresse.
    fn appeler_de_l_exterieur(&self, flux: &str, corps: &[u8]) -> Result<String, Refus> {
        let f = self
            .fiche_flux(flux)
            .map_err(|_| Refus(StatusCode::NOT_FOUND, tr!("Adresse inconnue.").into()))?;
        if !a_declencheur(&f, |d| matches!(d, Declencheur::AppelExterieur {})) {
            return Err(refus(tr!(
                "Ce flux est hors service, ou n'attend plus d'appel de l'extérieur."
            )));
        }
        if self.chat().is_archived() || self.chat().is_halted() {
            return Err(refus(tr!("Rien ne part de ce projet pour l'instant.")));
        }
        if !self.valide(&f) {
            return Err(refus(tr!("Ce flux attend d'être validé dans Binome.")));
        }
        let donnees = entree(&f, corps).map_err(|e| Refus(StatusCode::BAD_REQUEST, e))?;
        if !self.compter_depart(&f) {
            return Err(Refus(
                StatusCode::TOO_MANY_REQUESTS,
                tr!("Trop d'appels en une minute.").into(),
            ));
        }
        let l = Lancement::de(Origine::de(GENRE, ""));
        let e = self.lancer_flux(Quoi::Fiche(Box::new(f)), donnees, l);
        Ok(e.map_err(refus)?.id.clone())
    }

    /// Oublie les adresses des flux qui n'existent plus.
    pub(super) fn ranger_les_adresses(&self, existants: &[&str]) {
        let store = self.chat().store().clone();
        let garder = store.changer_appels(&self.id, |l| {
            l.retain(|flux, _| existants.contains(&flux.as_str()));
        });
        if let Err(e) = garder {
            tracing::warn!("adresses de flux : {e}");
        }
    }
}
