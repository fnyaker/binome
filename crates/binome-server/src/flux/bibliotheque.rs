//! Les modèles de flux (voir `docs/flux.md`, § 2) : ceux livrés avec Binome, et
//! ceux que l'humain garde dans la bibliothèque des modèles, pour ce projet ou
//! pour tous (voir `docs/modeles.md`).

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use binome_core::Actor;
use binome_core::modeles::{Modele, Niveau, identifiant};
use binome_flux::{Flux, livres};
use binome_langue::tr;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::cartes::api::Refus;
use crate::modeles::{humain, ouvert, ranger, remplace};
use crate::room::Room;

/// Un flux à copier dans un projet.
pub(crate) struct ModeleDeFlux {
    pub(crate) niveau: Niveau,
    pub(crate) id: String,
    pub(crate) version: u32,
    pub(crate) flux: Flux,
}

impl Room {
    /// Les modèles de flux que ce projet voit : les siens, ceux communs à tous,
    /// puis ceux livrés avec Binome.
    pub(crate) fn modeles_de_flux(&self) -> Vec<ModeleDeFlux> {
        let mut out: Vec<ModeleDeFlux> = self
            .tous_les_modeles()
            .into_iter()
            .filter_map(|(niveau, m)| {
                Some(ModeleDeFlux {
                    niveau,
                    flux: Flux::lire(m.flux.as_ref()?).ok()?,
                    id: m.id,
                    version: m.version,
                })
            })
            .collect();
        out.sort_by_key(|m| m.niveau != Niveau::Projet);
        out.extend(livres::livres().into_iter().map(|(id, flux)| ModeleDeFlux {
            niveau: Niveau::Livre,
            id: id.into(),
            version: 1,
            flux,
        }));
        out
    }

    /// Fait d'un flux du projet un modèle ; le même nom en fait une nouvelle
    /// version.
    fn garder_flux(&self, actor: &Actor, id: &str, niveau: Niveau) -> Result<Modele, String> {
        let f = self.fiche_flux(id)?;
        if f.a_valider {
            return Err(tr!("Relis et valide ce flux avant d'en faire un modèle.").into());
        }
        let mut flux = f.flux;
        let id = identifiant(&flux.nom);
        if id.is_empty() {
            return Err(tr!("Donne au flux un nom avec une lettre ou un chiffre.").into());
        }
        if niveau == Niveau::Commun {
            livres::detacher(&mut flux);
        }
        let avant = remplace(self, niveau, &id, true)?;
        let version = avant.map_or(1, |m| m.version.saturating_add(1));
        let titre = (id.as_str(), flux.nom.as_str(), flux.description.as_str());
        ranger(
            self,
            actor,
            niveau,
            Modele::de_flux(titre, version, flux.json()),
        )
    }
}

/// `GET /api/projects/{id}/flux/modeles` : ce qu'on peut copier dans ce projet.
pub(crate) async fn lister(
    State(s): State<AppState>,
    Path(projet): Path<String>,
) -> Result<Json<Value>, Refus> {
    let liste: Vec<Value> = s
        .room(&projet)?
        .modeles_de_flux()
        .into_iter()
        .map(|m| {
            json!({ "niveau": m.niveau, "id": m.id, "version": m.version, "flux": m.flux.interne() })
        })
        .collect();
    Ok(Json(json!(liste)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Demande {
    /// L'id du flux à garder.
    flux: String,
    niveau: Niveau,
}

/// `POST /api/projects/{id}/flux/modeles { flux, niveau }`.
pub(crate) async fn garder(
    State(s): State<AppState>,
    Path(projet): Path<String>,
    Json(d): Json<Demande>,
) -> Result<Json<Value>, Refus> {
    let room = s.room(&projet)?;
    ouvert(&room)?;
    let m = room
        .garder_flux(&humain(), &d.flux, d.niveau)
        .map_err(|e| Refus(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(json!({ "id": m.id, "version": m.version })))
}
