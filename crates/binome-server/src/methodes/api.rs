//! Les routes des méthodes (docs/methodes.md § 7), jeton exigé.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use binome_langue::{dire, tr};
use binome_store::settings::KnowledgeModel;
use serde::{Deserialize, Serialize};

use super::fiche::{Fiche, Rigueur};
use super::source::{Erreur, Genre, Servie, Source, Version};
use super::{Entree, annoncer, entrees, source, sources};
use crate::AppState;
use crate::acteur::humain;
use crate::cartes::api::Refus;
use crate::connaissances::api::{Rendu, invalide, ouvert, sur};
use crate::mcp;
use crate::room::Room;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Methode {
    source: Genre,
    nom: String,
    description: String,
    mots: Vec<String>,
    outils: Vec<String>,
    rigueur: Rigueur,
    remplacee: bool,
    coupee: bool,
    a_relire: bool,
    probleme: Option<String>,
    fichiers: Vec<String>,
    empreinte: String,
    jetons: usize,
    servie: Option<Servie>,
}

#[derive(Serialize)]
struct Entiere {
    #[serde(flatten)]
    methode: Methode,
    texte: String,
    /// `SKILL.md` tel quel : ce que l'humain relit avant d'accepter.
    brut: String,
    versions: Vec<Version>,
}

#[derive(Serialize)]
struct Outil {
    nom: &'static str,
    libelle: &'static str,
}

#[derive(Serialize)]
struct Retiree {
    source: Genre,
    nom: String,
    version: Version,
}

#[derive(Serialize)]
struct Etat {
    actif: bool,
    sens: &'static str,
    outils: Vec<Outil>,
    methodes: Vec<Methode>,
    retirees: Vec<Retiree>,
}

#[derive(Deserialize)]
struct Saisie {
    description: String,
    mots: Vec<String>,
    outils: Vec<String>,
    rigueur: Rigueur,
    texte: String,
    empreinte: Option<String>,
}

impl From<Erreur> for Refus {
    fn from(e: Erreur) -> Self {
        let statut = match e {
            Erreur::Absente(_) => StatusCode::NOT_FOUND,
            Erreur::Conflit(_) => StatusCode::CONFLICT,
            Erreur::Refus(_) => StatusCode::BAD_REQUEST,
        };
        Refus(statut, e.texte())
    }
}

fn vue(e: Entree) -> Methode {
    let a_relire = e.a_relire();
    let (f, probleme) = match e.lue.fiche {
        Ok(f) => (f, None),
        Err(raison) => (Fiche::default(), Some(raison)),
    };
    Methode {
        source: e.genre,
        nom: e.lue.nom,
        remplacee: e.remplacee,
        coupee: e.coupee,
        a_relire,
        probleme,
        fichiers: e.lue.fichiers,
        empreinte: e.lue.empreinte,
        jetons: f.jetons(),
        servie: e.servie,
        description: f.description,
        mots: f.mots,
        outils: f.outils,
        rigueur: f.rigueur,
    }
}

fn etat(room: &Room) -> Etat {
    let e = room.chat().effective_project();
    let auto = e
        .as_ref()
        .is_some_and(|e| e.knowledge_model == KnowledgeModel::Auto);
    let mut retirees = Vec::new();
    for s in sources(room) {
        let siennes = s.retirees().into_iter();
        retirees.extend(siennes.map(|(nom, version)| Retiree {
            source: s.genre,
            nom,
            version,
        }));
    }
    Etat {
        actif: e.is_some_and(|e| e.methods),
        sens: room.methodes.etat_du_sens(auto),
        outils: mcp::LIBELLES
            .iter()
            .map(|(nom, libelle)| Outil {
                nom,
                libelle: dire(libelle),
            })
            .collect(),
        methodes: entrees(room).into_iter().map(vue).collect(),
        retirees,
    }
}

fn entiere(room: &Room, genre: Genre, nom: &str) -> Rendu<Json<Entiere>> {
    let trouvee = entrees(room)
        .into_iter()
        .find(|e| e.genre == genre && e.lue.nom == nom)
        .ok_or_else(|| {
            Refus(
                StatusCode::NOT_FOUND,
                tr!("Méthode introuvable : « {nom} »."),
            )
        })?;
    Ok(Json(Entiere {
        texte: trouvee
            .lue
            .fiche
            .as_ref()
            .map_or_else(|_| String::new(), |f| f.texte.clone()),
        brut: trouvee.lue.brut.clone(),
        versions: place(room, genre)?.versions(nom),
        methode: vue(trouvee),
    }))
}

fn place(room: &Room, genre: Genre) -> Rendu<Source> {
    source(room, genre).map_err(invalide)
}

type Chemin = Path<(String, Genre, String)>;

async fn tout(State(s): State<AppState>, Path(id): Path<String>) -> Rendu<Json<Etat>> {
    sur(&s, &id, |room| Ok(Json(etat(room)))).await
}

async fn lire(State(s): State<AppState>, Path((id, g, nom)): Chemin) -> Rendu<Json<Entiere>> {
    sur(&s, &id, move |room| entiere(room, g, &nom)).await
}

/// Fait un changement au nom de l'humain, et l'annonce.
async fn changer<T: Send + 'static>(
    s: &AppState,
    id: &str,
    f: impl FnOnce(&Room, &str) -> Rendu<T> + Send + 'static,
) -> Rendu<T> {
    let qui = humain().name;
    sur(s, id, move |room| {
        ouvert(room)?;
        let fait = f(room, &qui)?;
        annoncer(room);
        Ok(fait)
    })
    .await
}

async fn ecrire(
    State(s): State<AppState>,
    Path((id, g, nom)): Chemin,
    Json(saisie): Json<Saisie>,
) -> Rendu<Json<Entiere>> {
    changer(&s, &id, move |room, qui| {
        let place = place(room, g)?;
        // Ce que Binome ne connaît pas de l'en-tête reste.
        let avant = place.lire(&nom).and_then(|l| l.fiche.ok());
        let mut f = avant.unwrap_or_else(|| Fiche::nouvelle(&nom));
        f.description = saisie.description;
        f.mots = saisie.mots;
        f.outils = saisie.outils;
        f.rigueur = saisie.rigueur;
        f.texte = saisie.texte;
        f.nettoyer().map_err(invalide)?;
        place.ecrire(&f, saisie.empreinte.as_deref(), qui)?;
        entiere(room, g, &nom)
    })
    .await
}

#[derive(Serialize)]
struct Remettable {
    version: Version,
}

async fn retirer(State(s): State<AppState>, Path((id, g, nom)): Chemin) -> Rendu<Json<Remettable>> {
    changer(&s, &id, move |room, _| {
        let version = place(room, g)?.retirer(&nom)?;
        Ok(Json(Remettable { version }))
    })
    .await
}

#[derive(Deserialize)]
struct Coupee {
    coupee: bool,
}

async fn couper(
    State(s): State<AppState>,
    Path((id, _, nom)): Chemin,
    Json(c): Json<Coupee>,
) -> Rendu<Json<Etat>> {
    changer(&s, &id, move |room, _| {
        place(room, Genre::Projet)?.suivre(|suivi| {
            if c.coupee {
                suivi.coupees.insert(nom);
            } else {
                suivi.coupees.remove(&nom);
            }
        })?;
        Ok(Json(etat(room)))
    })
    .await
}

#[derive(Deserialize)]
struct Vue {
    empreinte: String,
}

async fn accepter(
    State(s): State<AppState>,
    Path((id, g, nom)): Chemin,
    Json(v): Json<Vue>,
) -> Rendu<Json<Entiere>> {
    changer(&s, &id, move |room, qui| {
        place(room, g)?.accepter(&nom, &v.empreinte, qui)?;
        entiere(room, g, &nom)
    })
    .await
}

#[derive(Deserialize)]
struct Copie {
    vers: Genre,
}

async fn copier(
    State(s): State<AppState>,
    Path((id, g, nom)): Chemin,
    Json(c): Json<Copie>,
) -> Rendu<Json<Entiere>> {
    changer(&s, &id, move |room, qui| {
        place(room, c.vers)?.copier(&place(room, g)?, &nom, qui)?;
        entiere(room, c.vers, &nom)
    })
    .await
}

#[derive(Deserialize)]
struct Voulu {
    chemin: String,
}

#[derive(Serialize)]
struct Texte {
    texte: String,
}

async fn fichier(
    State(s): State<AppState>,
    Path((id, g, nom)): Chemin,
    Query(v): Query<Voulu>,
) -> Rendu<Json<Texte>> {
    sur(&s, &id, move |room| {
        let texte = place(room, g)?.fichier(&nom, &v.chemin)?;
        Ok(Json(Texte { texte }))
    })
    .await
}

type CheminVersion = Path<(String, Genre, String, String)>;

async fn version(
    State(s): State<AppState>,
    Path((id, g, nom, v)): CheminVersion,
) -> Rendu<Json<Texte>> {
    sur(&s, &id, move |room| {
        let texte = place(room, g)?.lire_version(&nom, &v)?;
        Ok(Json(Texte { texte }))
    })
    .await
}

async fn remettre(
    State(s): State<AppState>,
    Path((id, g, nom, v)): CheminVersion,
) -> Rendu<Json<Entiere>> {
    changer(&s, &id, move |room, qui| {
        place(room, g)?.remettre(&nom, &v, qui)?;
        entiere(room, g, &nom)
    })
    .await
}

pub(crate) fn routes() -> Router<AppState> {
    let base = "/api/projects/{id}/methodes";
    let une = format!("{base}/{{source}}/{{nom}}");
    Router::new()
        .route(base, get(tout))
        .route(&une, get(lire).put(ecrire).delete(retirer))
        .route(&format!("{une}/coupee"), post(couper))
        .route(&format!("{une}/accepter"), post(accepter))
        .route(&format!("{une}/copier"), post(copier))
        .route(&format!("{une}/fichier"), get(fichier))
        .route(&format!("{une}/versions/{{version}}"), get(version))
        .route(
            &format!("{une}/versions/{{version}}/remettre"),
            post(remettre),
        )
}
