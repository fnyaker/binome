//! La ligne du temps d'un canevas (docs/reperes.md § 5) : les moments du
//! journal, le canevas à l'un d'eux, sans code ni état, et de quoi y revenir.
//!
//! Le journal garde, pour chaque entrée, sa mise à jour Loro : la version du
//! document à ce moment est la réunion de toutes celles d'avant. Tout se relit
//! dans une copie : le projet ne s'arrête pas.

use std::collections::BTreeMap;
use std::sync::Mutex;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use binome_core::loro::{Counter, LoroDoc, PeerID, VersionVector};
use binome_core::moments::{self, Passe, Relecture};
use binome_core::protocol::Version;
use binome_core::schema::ROOT_CANVAS;
use binome_core::{CoreError, ops};
use binome_langue::tr;
use binome_store::coffre::Masque;
use binome_store::{Journal, JournalEntry};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::cartes::api::Refus;
use crate::connaissances::api::{Rendu, humain, sur};
use crate::room::Room;

/// Moments rendus d'un coup, par défaut et au plus (à une page près).
const LIMITE: usize = 200;
const MAX_LIMITE: usize = 500;
/// Entrées du journal relues au plus pour une demande.
const MAX_RELUES: usize = 1000;
/// Éléments touchés cités par moment.
const MAX_TOUCHES: usize = 100;
/// Éléments d'un canevas passé, et caractères de chacun.
const MAX_ELEMENTS: usize = 2000;
const MAX_TEXTE: usize = 4000;

/// Une entrée du journal, et le bout de chaque auteur qu'elle a écrit.
type Bouts = (i64, Vec<(PeerID, Counter)>);

/// Pour chaque entrée du journal, où en étaient les pairs qu'elle cite.
#[derive(Default)]
pub(crate) struct Frise(Mutex<Vec<Bouts>>);

impl Frise {
    /// Lit ce que le journal a de plus. La dernière entrée connue se relit :
    /// une frappe l'allonge.
    fn completer(&self, journal: &Journal) -> anyhow::Result<()> {
        let mut lues = self.0.lock().unwrap();
        let depuis = lues.pop().map_or(0, |(seq, _)| seq);
        journal.mises_a_jour(depuis, |seq, maj| {
            // Une entrée illisible ne change rien à la version.
            let fins = LoroDoc::decode_import_blob_meta(maj, false)
                .map(|m| m.partial_end_vv.iter().map(|(&p, &c)| (p, c)).collect())
                .unwrap_or_default();
            lues.push((seq, fins));
        })?;
        Ok(())
    }

    /// La version du document après l'entrée `seq` et toutes celles d'avant.
    fn version(&self, seq: i64) -> VersionVector {
        let mut v: BTreeMap<PeerID, Counter> = BTreeMap::new();
        for (_, fins) in self.0.lock().unwrap().iter().take_while(|e| e.0 <= seq) {
            for &(pair, fin) in fins {
                let la = v.entry(pair).or_default();
                *la = fin.max(*la);
            }
        }
        v.into_iter().collect()
    }
}

/// Une modification du journal.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Moment {
    id: i64,
    quand: String,
    auteur_id: String,
    auteur: String,
    /// `human`, `agent` ou `system`.
    sorte: String,
    resume: String,
    /// Les éléments touchés.
    elements: Vec<String>,
}

#[derive(Serialize)]
struct Page {
    /// Du plus ancien au plus récent.
    moments: Vec<Moment>,
    /// De quoi demander ceux d'avant ; `null` : il n'y en a plus.
    avant: Option<i64>,
    /// Il y en a eu d'autres, que l'historique ne sait plus rejouer.
    perdus: bool,
    /// Les opérations reçues du navigateur qui demande, s'il s'est nommé : ce
    /// qu'il vient d'écrire arrive par le WebSocket, parfois après sa demande.
    recus: Option<Counter>,
}

#[derive(Serialize)]
struct Element {
    id: String,
    genre: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    texte: String,
    cible: Option<String>,
    modele: Option<String>,
    /// Ce que ce moment lui a fait : `neuf`, `change` ou `parti`.
    marque: Option<&'static str>,
}

#[derive(Serialize)]
struct Vue {
    /// Le nom du canevas alors ; `null` : il n'existait pas.
    canevas: Option<String>,
    /// Du fond au devant, avec ceux que ce moment a retirés.
    elements: Vec<Element>,
    /// Combien d'autres il y en avait.
    reste: usize,
}

impl From<anyhow::Error> for Refus {
    fn from(e: anyhow::Error) -> Self {
        match e.downcast::<CoreError>() {
            Ok(CoreError::Refus(t)) => Refus(StatusCode::CONFLICT, t),
            Ok(CoreError::NotFound(_)) => Refus(
                StatusCode::NOT_FOUND,
                tr!("Ce canevas n'existe plus.").into(),
            ),
            Ok(e) => crate::ApiError::Internal(e.into()).into(),
            Err(e) => crate::ApiError::Internal(e).into(),
        }
    }
}

/// Les moments du projet, ou d'un canevas, d'avant `avant`.
fn page(room: &Room, canevas: Option<&str>, limite: usize, avant: i64) -> anyhow::Result<Page> {
    let masque = room.chat().masque();
    let instantane = room.snapshot()?;
    let (mut trouves, mut debut, mut relues) = (Vec::new(), avant, 0);
    let mut perdus = false;
    while !perdus && trouves.len() < limite && relues < MAX_RELUES {
        let mut bloc = {
            let journal = room.journal();
            room.frise.completer(&journal)?;
            journal.entrees_avant(debut, limite)?
        };
        bloc.reverse();
        let Some(premiere) = bloc.first() else { break };
        debut = premiere.seq;
        relues += bloc.len();
        let relecture = Relecture::new(&instantane)?;
        let mut ici = Vec::new();
        perdus = match relecture.aller(&room.frise.version(debut - 1)) {
            Err(CoreError::Refus(_)) => true,
            r => r.map(|_| false)?,
        };
        let mut places = moments::places(relecture.doc());
        for e in bloc {
            let touches = match relecture.aller(&room.frise.version(e.seq)) {
                Err(CoreError::Refus(_)) => continue,
                r => r?,
            };
            let mut elements = Vec::new();
            for id in touches {
                let apres = moments::place(relecture.doc(), &id);
                let avant = match &apres {
                    Some(c) => places.insert(id.clone(), c.clone()),
                    None => places.remove(&id),
                };
                let la = [avant, apres];
                let concerne = match canevas {
                    Some(c) => la.iter().flatten().any(|p| p == c),
                    None => la.iter().any(Option::is_some),
                };
                if concerne {
                    elements.push(id);
                }
            }
            if canevas.is_none() || !elements.is_empty() {
                elements.truncate(MAX_TOUCHES);
                ici.push(moment(e, elements, &masque));
            }
        }
        ici.append(&mut trouves);
        trouves = ici;
    }
    let encore = !perdus && !room.journal().entrees_avant(debut, 1)?.is_empty();
    Ok(Page {
        moments: trouves,
        avant: encore.then_some(debut),
        perdus,
        recus: None,
    })
}

fn moment(e: JournalEntry, elements: Vec<String>, masque: &Masque) -> Moment {
    Moment {
        id: e.seq,
        quand: e.at,
        auteur_id: e.actor_id,
        auteur: masque.mask(&e.actor_name),
        sorte: e.actor_kind,
        resume: masque.mask(&e.summary),
        elements,
    }
}

/// Le moment demandé existe : le journal est lu jusqu'à lui.
fn exister(room: &Room, moment: i64) -> Rendu<()> {
    let journal = room.journal();
    room.frise.completer(&journal)?;
    let la = journal
        .entrees_avant(moment.saturating_add(1), 1)
        .map_err(anyhow::Error::from)?;
    if la.first().is_none_or(|e| e.seq != moment) {
        return Err(Refus(
            StatusCode::NOT_FOUND,
            tr!("Ce moment n'existe pas.").into(),
        ));
    }
    Ok(())
}

/// Le canevas à ce moment, et ce que ce moment y a fait.
fn vue(room: &Room, moment: i64, canevas: &str) -> anyhow::Result<Vue> {
    let relecture = Relecture::new(&room.snapshot()?)?;
    let elements = || moments::elements(relecture.doc(), canevas);
    let avant = match relecture.aller(&room.frise.version(moment - 1)) {
        // Le premier moment gardé : rien à quoi le comparer.
        Err(CoreError::Refus(_)) => None,
        r => r.map(|_| Some(elements()))?,
    };
    let touches = relecture.aller(&room.frise.version(moment))?;
    let apres = elements();
    let masque = room.chat().masque();
    let montrer = |e: Passe, marque| Element {
        texte: masque.mask(&e.texte).chars().take(MAX_TEXTE).collect(),
        id: e.id,
        genre: e.genre,
        x: e.x,
        y: e.y,
        w: e.w,
        h: e.h,
        cible: e.cible,
        modele: e.modele,
        marque,
    };
    let la = |l: &[Passe], id: &str| l.iter().any(|e| e.id == id);
    let partis: Vec<Passe> = avant
        .iter()
        .flatten()
        .filter(|e| !e.cachee && !la(&apres, &e.id))
        .cloned()
        .collect();
    let marque = |e: &Passe| match &avant {
        Some(l) if !la(l, &e.id) => Some("neuf"),
        Some(_) if touches.contains(&e.id) => Some("change"),
        _ => None,
    };
    // Un cadre plié montre son titre, pas ce qu'il contient.
    let apres: Vec<Passe> = apres.into_iter().filter(|e| !e.cachee).collect();
    let reste = apres.len().saturating_sub(MAX_ELEMENTS);
    let elements = partis
        .into_iter()
        .take(MAX_ELEMENTS)
        .map(|e| montrer(e, Some("parti")))
        .chain(apres.into_iter().skip(reste).map(|e| {
            let m = marque(&e);
            montrer(e, m)
        }))
        .collect();
    Ok(Vue {
        canevas: ops::canvas_name(relecture.doc(), canevas)
            .ok()
            .map(|n| masque.mask(&n)),
        elements,
        reste,
    })
}

#[derive(Deserialize)]
struct Demande {
    canevas: Option<String>,
    limite: Option<usize>,
    avant: Option<i64>,
    pair: Option<PeerID>,
}

/// `GET /api/projects/{id}/moments?canevas=&limite=&avant=&pair=`.
async fn lister(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<Demande>,
) -> Rendu<Json<Page>> {
    sur(&s, &id, move |room| {
        let limite = q.limite.unwrap_or(LIMITE).clamp(1, MAX_LIMITE);
        let avant = q.avant.unwrap_or(i64::MAX);
        // Compté avant : la page aura au moins cela. Dans le journal et non dans
        // le document, qui reçoit un geste un instant plus tôt.
        let recus = match q.pair {
            Some(p) => {
                room.frise.completer(&room.journal())?;
                Some(room.frise.version(i64::MAX).get(&p).copied().unwrap_or(0))
            }
            None => None,
        };
        let page = page(room, q.canevas.as_deref(), limite, avant)?;
        Ok(Json(Page { recus, ..page }))
    })
    .await
}

/// `GET /api/projects/{id}/moments/{moment}?canevas=`.
async fn montrer(
    State(s): State<AppState>,
    Path((id, moment)): Path<(String, i64)>,
    Query(q): Query<Demande>,
) -> Rendu<Json<Vue>> {
    sur(&s, &id, move |room| {
        exister(room, moment)?;
        let canevas = q.canevas.as_deref().unwrap_or(ROOT_CANVAS);
        Ok(Json(vue(room, moment, canevas)?))
    })
    .await
}

#[derive(Deserialize)]
struct Reprise {
    canevas: String,
    #[serde(default)]
    nom: String,
}

/// Les éléments du canevas repris, et de quoi annuler.
#[derive(Serialize)]
struct Repris {
    elements: Vec<String>,
    avant: Vec<Version>,
    apres: Vec<Version>,
}

/// `POST /api/projects/{id}/moments/{moment}/reprendre { canevas, nom }`.
async fn reprendre(
    State(s): State<AppState>,
    Path((id, moment)): Path<(String, i64)>,
    Json(d): Json<Reprise>,
) -> Rendu<Json<Repris>> {
    sur(&s, &id, move |room| {
        if room.lecture_seule() || room.chat().is_archived() {
            return Err(Refus(
                StatusCode::FORBIDDEN,
                tr!("Ce projet est archivé ou en lecture seule : le passé s'y regarde, sans y revenir.")
                    .into(),
            ));
        }
        exister(room, moment)?;
        let instantane = room.snapshot()?;
        let relecture = Relecture::new(&instantane).map_err(anyhow::Error::from)?;
        relecture
            .aller(&room.frise.version(moment))
            .map_err(anyhow::Error::from)?;
        let (elements, avant, apres) =
            room.edit_entre(&humain(&d.nom), tr!("retour à un moment passé"), |doc| {
                moments::reprendre(doc, relecture.doc(), &d.canevas)
            })?;
        Ok(Json(Repris {
            elements,
            avant,
            apres,
        }))
    })
    .await
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/projects/{id}/moments", get(lister))
        .route("/api/projects/{id}/moments/{moment}", get(montrer))
        .route(
            "/api/projects/{id}/moments/{moment}/reprendre",
            post(reprendre),
        )
}
