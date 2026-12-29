//! Les conversations importées de ChatGPT et de Claude (docs/historique.md) :
//! recevoir une archive, la relire, choisir si les agents la lisent. La
//! recherche, elle, est celle du projet (`connaissances`).

use std::fs::File;
use std::io::{BufReader, Read, Seek};

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, put};
use axum::{Json, Router};
use binome_core::historique::{self, Lue, Message, Service};
use binome_langue::tr;
use binome_store::coffre::Masque;
use binome_store::historique::{Fiche, Historique, Importe, Rangee};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::cartes::api::Refus;
use crate::chat::now_rfc3339;
use crate::connaissances::api::{Rendu, invalide, ouvert, sur};
use crate::echange::archive::{Archive, BORNES, Bornes, MAX_RECU};
use crate::echange::recevoir;
use crate::room::Room;

/// Celles d'un projet, sauf qu'un seul fichier peut tout contenir : rien n'est
/// extrait, chaque conversation se lit puis s'oublie.
const BORNES_ARCHIVE: Bornes = Bornes {
    entrees: u16::MAX as usize,
    fichier: BORNES.total,
    ..BORNES
};
/// Une page de la liste.
const PAGE: u32 = 50;
/// Des messages d'une conversation.
const MESSAGES: u32 = 100;

pub(crate) fn routes() -> Router<AppState> {
    let base = "/api/projects/{id}/historique";
    Router::new()
        .route(
            base,
            get(services)
                .post(importer)
                .layer(DefaultBodyLimit::disable()),
        )
        .route(
            &format!("{base}/services/{{service}}"),
            put(regler).delete(effacer),
        )
        .route(&format!("{base}/conversations"), get(lister))
        .route(&format!("{base}/conversations/{{conversation}}"), get(lire))
}

/// Ce qu'un fichier reçu a donné.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Bilan {
    neuves: u32,
    mises_a_jour: u32,
    connues: u32,
    /// Sans aucun message.
    vides: u32,
    illisibles: u32,
}

/// Le `conversations.json` d'une archive, entier ou en morceaux
/// (`conversations-000.json`), ou un dossier d'une conversation par fichier.
fn est_conversations(nom: &str) -> bool {
    let mut morceaux = nom.rsplit('/');
    let fichier = morceaux.next().unwrap_or_default();
    let dossier = morceaux.next().unwrap_or_default();
    fichier.ends_with(".json")
        && !fichier.starts_with('.')
        && (fichier.starts_with("conversations") || dossier == "conversations")
}

fn stocke(e: impl std::fmt::Display) -> Refus {
    Refus(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

/// Range ce que contient `f` ; un refus ne laisse rien.
fn ranger(base: &mut Historique, mut f: File, bornes: Bornes) -> Result<Bilan, String> {
    let dit = |e: &dyn std::fmt::Display| tr!("Import impossible : {e}.");
    let mut import = base.importer().map_err(|e| dit(&e))?;
    let mut bilan = Bilan::default();
    let mut recevoir = |lue: Lue| {
        let compte = match lue {
            Lue::Vide => &mut bilan.vides,
            Lue::Illisible => &mut bilan.illisibles,
            Lue::Conversation(c) => match import.ranger(&c).map_err(|e| dit(&e))? {
                Rangee::Neuve => &mut bilan.neuves,
                Rangee::MiseAJour => &mut bilan.mises_a_jour,
                Rangee::Connue => &mut bilan.connues,
            },
        };
        *compte += 1;
        Ok(())
    };
    let mut debut = Vec::new();
    (&f).take(2).read_to_end(&mut debut).map_err(|e| dit(&e))?;
    f.rewind().map_err(|e| dit(&e))?;
    if debut == b"PK" {
        let mut a = Archive::parcourir(BufReader::new(f), bornes).map_err(|_| {
            tr!("Cette archive est abîmée, ou trop grosse pour s'ouvrir ici : décompresse-la et choisis ses fichiers « conversations.json ».")
        })?;
        for i in a.choisir(est_conversations) {
            a.suivre(i, |r| historique::lire(r, &mut recevoir))?;
        }
    } else {
        historique::lire(f, &mut recevoir)?;
    }
    if bilan.neuves + bilan.mises_a_jour + bilan.connues == 0 {
        return Err(tr!("Aucune conversation dans ce fichier : choisis l'archive reçue de ChatGPT ou de Claude, ou son « conversations.json ».").into());
    }
    import.finir(&now_rfc3339()).map_err(|e| dit(&e))?;
    Ok(bilan)
}

/// `POST …/historique` (le fichier lui-même).
async fn importer(
    State(s): State<AppState>,
    Path(id): Path<String>,
    corps: Body,
) -> Rendu<Json<Bilan>> {
    // Avant de recevoir des gigaoctets pour rien.
    sur(&s, &id, ouvert).await?;
    let vers = tempfile::tempfile_in(s.store().root()).map_err(stocke)?;
    let mut f = recevoir(corps, vers, MAX_RECU).await?;
    sur(&s, &id, move |room| {
        ouvert(room)?;
        f.rewind().map_err(stocke)?;
        let base = room.chat().store().historique_a_remplir(&room.id);
        let bilan = ranger(&mut base.map_err(stocke)?, f, BORNES_ARCHIVE).map_err(invalide)?;
        room.connaissances.historique();
        Ok(Json(bilan))
    })
    .await
}

/// La base de ce projet, si quelque chose y a été importé.
fn base(room: &Room) -> Rendu<Option<Historique>> {
    room.chat().store().historique(&room.id).map_err(stocke)
}

fn rien() -> Refus {
    let texte = tr!("Cette conversation n'est plus dans le projet.");
    Refus(StatusCode::NOT_FOUND, texte.into())
}

/// `GET …/historique` : ce qui a été importé, par service.
async fn services(State(s): State<AppState>, Path(id): Path<String>) -> Rendu<Json<Vec<Importe>>> {
    sur(&s, &id, |room| {
        let services = base(room)?.map(|b| b.services()).transpose();
        Ok(Json(services.map_err(stocke)?.unwrap_or_default()))
    })
    .await
}

#[derive(Deserialize)]
struct Reglage {
    agents: bool,
}

/// Fait `f` avec la base et ce service ; `false` : rien n'en a été importé.
async fn changer(
    s: &AppState,
    id: &str,
    service: String,
    f: impl FnOnce(&mut Historique, Service) -> binome_store::Result<bool> + Send + 'static,
) -> Rendu<StatusCode> {
    sur(s, id, move |room| {
        ouvert(room)?;
        let absent = || {
            let texte = tr!("Rien n'a été importé de ce service.");
            Refus(StatusCode::NOT_FOUND, texte.into())
        };
        let service = Service::lire(&service).ok_or_else(absent)?;
        let mut b = base(room)?.ok_or_else(absent)?;
        if !f(&mut b, service).map_err(stocke)? {
            return Err(absent());
        }
        room.connaissances.historique();
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

/// `PUT …/historique/services/{service}` : les agents peuvent le lire, ou non.
async fn regler(
    State(s): State<AppState>,
    Path((id, service)): Path<(String, String)>,
    Json(r): Json<Reglage>,
) -> Rendu<StatusCode> {
    changer(&s, &id, service, move |b, service| {
        b.ouvrir_aux_agents(service, r.agents)
    })
    .await
}

/// `DELETE …/historique/services/{service}`.
async fn effacer(
    State(s): State<AppState>,
    Path((id, service)): Path<(String, String)>,
) -> Rendu<StatusCode> {
    changer(&s, &id, service, Historique::effacer).await
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    apres: u32,
}

/// `GET …/historique/conversations?apres=` : une page, la plus récente d'abord.
async fn lister(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<Page>,
) -> Rendu<Json<Vec<Fiche>>> {
    sur(&s, &id, move |room| {
        let liste = base(room)?
            .map(|b| b.liste(None, q.apres, PAGE))
            .transpose();
        let mut liste = liste.map_err(stocke)?.unwrap_or_default();
        let masque = room.chat().masque();
        liste
            .iter_mut()
            .for_each(|f| f.titre = masque.mask(&f.titre));
        Ok(Json(liste))
    })
    .await
}

#[derive(Deserialize)]
struct Depuis {
    /// Le rang du premier message, à partir de 1.
    #[serde(default)]
    de: u32,
}

#[derive(Serialize)]
struct Lecture {
    #[serde(flatten)]
    fiche: Fiche,
    de: u32,
    suite: Vec<Message>,
}

/// Ce que le coffre garde ne se montre pas, même venu d'ailleurs.
fn masquer(m: &mut Message, masque: &Masque) {
    m.texte = masque.mask(&m.texte);
    for p in &mut m.pieces {
        p.nom = masque.mask(&p.nom);
        p.texte = p.texte.as_deref().map(|t| masque.mask(t));
    }
}

/// `GET …/historique/conversations/{conversation}?de=` : cent messages.
async fn lire(
    State(s): State<AppState>,
    Path((id, conversation)): Path<(String, i64)>,
    Query(q): Query<Depuis>,
) -> Rendu<Json<Lecture>> {
    sur(&s, &id, move |room| {
        let b = base(room)?.ok_or_else(rien)?;
        let mut fiche = b.conversation(conversation).map_err(stocke)?;
        let fiche = fiche.as_mut().ok_or_else(rien)?;
        let de = q.de.max(1);
        let mut suite = b.messages(conversation, de, MESSAGES).map_err(stocke)?;
        let masque = room.chat().masque();
        fiche.titre = masque.mask(&fiche.titre);
        suite.iter_mut().for_each(|m| masquer(m, &masque));
        Ok(Json(Lecture {
            fiche: fiche.clone(),
            de,
            suite,
        }))
    })
    .await
}

#[cfg(test)]
mod tests;
