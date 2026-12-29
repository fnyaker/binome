//! Les routes des cartes pour l'interface (`/api/projects/{id}/cartes/{carte}/…`,
//! jeton exigé) : l'adresse de la page, les erreurs, l'écriture hors de la
//! carte, les demandes aux agents et l'historique. Voir `docs/cartes.md`.

use std::time::Instant;

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use binome_core::memoire::{self, Note};
use binome_core::protocol::ApprovalKind;
use binome_core::{Actor, cartes, ops};
use binome_langue::{dire, tr};
use serde::Deserialize;
use serde_json::{Value, json};

use super::origine::nom_de_carte;
use super::{Erreur, MAX_DEMANDES, acteur, outils};
use crate::acces::{Associe, Provenance};
use crate::bus::{Auteur, Refus as BusRefus};
use crate::chat::Instance;
use crate::chat::canvas::{check_size, designation};
use crate::chat::securite::ARCHIVED_TOOL_TEXT;
use crate::plugins::depot::Depot;
use crate::room::Room;
use crate::{ApiError, AppState};

/// Longueur maximale d'une question d'une carte à un agent.
const MAX_QUESTION: usize = 4000;

/// Une réponse d'erreur : un statut et un texte montré tel quel.
#[derive(Debug)]
pub(crate) struct Refus(pub(crate) StatusCode, pub(crate) String);

impl IntoResponse for Refus {
    fn into_response(self) -> Response {
        (self.0, self.1).into_response()
    }
}

impl From<ApiError> for Refus {
    fn from(e: ApiError) -> Self {
        let r = e.into_response();
        Refus(r.status(), String::new())
    }
}

fn introuvable(carte: &str) -> Refus {
    Refus(
        StatusCode::NOT_FOUND,
        tr!("Carte introuvable : « {carte} »."),
    )
}

fn invalide(texte: impl Into<String>) -> Refus {
    Refus(StatusCode::BAD_REQUEST, texte.into())
}

fn interdit(texte: impl Into<String>) -> Refus {
    Refus(StatusCode::FORBIDDEN, texte.into())
}

/// La salle du projet et la carte demandée.
pub(crate) fn salle_et_carte(
    s: &AppState,
    projet: &str,
    carte: &str,
) -> Result<(std::sync::Arc<Room>, cartes::Carte), Refus> {
    let room = s.room(projet)?;
    let c = room
        .read(|doc| cartes::lire(doc, carte))
        .map_err(|_| introuvable(carte))?;
    Ok((room, c))
}

#[derive(Deserialize)]
pub(crate) struct AdresseQuery {
    hote: Option<String>,
    theme: Option<String>,
    /// Combien de fois la carte s'est figée : au-delà de 0, elle a un nom à
    /// elle, donc son processus dans le navigateur.
    #[serde(default)]
    gels: u32,
}

/// L'adresse de l'origine des cartes pour ce lecteur, sans chemin ; `None` :
/// elle n'est pas démarrée. `local` : son nom sur le PC, d'après le port.
fn origine_pour(
    s: &AppState,
    provenance: Provenance,
    local: impl FnOnce(u16) -> String,
) -> Option<String> {
    let port = s.origine().port()?;
    let distante = match provenance {
        Provenance::Local => None,
        Provenance::Distante => s.acces().actif().map(|a| a.origine_cartes()),
    };
    Some(distante.unwrap_or_else(|| local(port)))
}

/// L'origine des cartes pour qui a ouvert l'interface sur `hote`.
pub(crate) fn origine_vue_de(s: &AppState, provenance: Provenance, hote: &str) -> Option<String> {
    origine_pour(s, provenance, |port| {
        format!("http://{}:{port}", autre_hote(hote))
    })
}

/// L'autre nom local de la machine que celui de l'interface : la carte vit
/// sur un autre site, donc dans un autre processus du navigateur.
fn autre_hote(hote: &str) -> &'static str {
    if hote.starts_with("localhost") {
        "127.0.0.1"
    } else {
        "localhost"
    }
}

/// `GET …/adresse?hote=…&theme=…` : l'adresse de la page de la carte.
pub(crate) async fn adresse(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Extension(provenance): Extension<Provenance>,
    appareil: Option<Extension<Associe>>,
    Query(q): Query<AdresseQuery>,
) -> Result<Json<Value>, Refus> {
    let lecteur = appareil.map(|Extension(a)| a);
    let billet = s.origine().billet(&projet, &carte, lecteur);
    let hote = q.hote.as_deref().unwrap_or("localhost");
    let origine = if q.gels > 0 {
        let nom = nom_de_carte(&billet, q.gels);
        origine_pour(&s, provenance, |port| format!("http://{nom}:{port}"))
    } else {
        origine_vue_de(&s, provenance, hote)
    };
    let origine = origine.ok_or_else(|| {
        Refus(
            StatusCode::SERVICE_UNAVAILABLE,
            tr!("L'origine des cartes n'est pas démarrée.").into(),
        )
    })?;
    let theme = match q.theme.as_deref() {
        Some(t @ ("encre" | "papier")) => format!("?theme={t}"),
        _ => String::new(),
    };
    let (room, _) = salle_et_carte(&s, &projet, &carte)?;
    crate::modeles::suivre_le_plugin(&room, &carte);
    let (room, c) = salle_et_carte(&s, &projet, &carte)?;
    let defaut = room
        .chat()
        .effective_project()
        .map_or(cartes::CardNetwork::Ask, |e| e.card_network);
    Ok(Json(json!({
        "adresse": format!("{origine}/c/{billet}{theme}"),
        "reseau": reseau_json(&room.reseau(&c, defaut)),
        "rust": room.module_rust(&carte, &c).map(|vu| vu.etat),
        "plugin": c.manifeste.plugin.as_deref().zip(room.chat().project()).map(|(nom, p)| {
            let (etat, _) = Depot::de(s.store()).pour_la_carte(&p, nom);
            json!({ "nom": nom, "etat": etat })
        }),
    })))
}

/// `GET …/rust` : où en est le module Rust de la carte (`null` sans Rust).
pub(crate) async fn rust(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
) -> Result<Json<Value>, Refus> {
    let (room, c) = salle_et_carte(&s, &projet, &carte)?;
    Ok(Json(json!(room.module_rust(&carte, &c).map(|vu| vu.etat))))
}

/// `GET /api/projects/{id}/rust/crates` : celles que l'humain permet ici.
pub(crate) async fn crates_permises(
    State(s): State<AppState>,
    Path(projet): Path<String>,
) -> Result<Json<Vec<String>>, crate::ApiError> {
    Ok(Json(s.room(&projet)?.chat().reglages_rust().0))
}

/// `POST …/rust` : compile encore, après une compilation ratée.
pub(crate) async fn recompiler(
    s: State<AppState>,
    chemin: Path<(String, String)>,
) -> Result<Json<Value>, Refus> {
    let (room, _) = salle_et_carte(&s, &chemin.0.0, &chemin.0.1)?;
    room.reessayer_rust(&chemin.0.1);
    rust(s, chemin).await
}

/// L'état du réseau d'une carte pour l'interface : `{ sorte, origines }`.
pub fn reseau_json(r: &cartes::Reseau) -> Value {
    use cartes::Reseau::*;
    let (sorte, origines): (&str, &[String]) = match r {
        Aucun => ("aucun", &[]),
        Ferme => ("ferme", &[]),
        Libre(o) => ("libre", o),
        Accorde(o) => ("accorde", o),
        Demande(o) => ("demande", o),
        Refuse(o) => ("refuse", o),
    };
    json!({ "sorte": sorte, "origines": origines })
}

#[derive(Deserialize)]
pub(crate) struct ManifesteRecu {
    #[serde(default)]
    manifeste: Value,
}

/// `POST /api/cartes/manifeste` : l'éditeur fait vérifier et normaliser un
/// manifeste par le moteur avant de l'écrire.
pub(crate) async fn verifier_manifeste(Json(m): Json<ManifesteRecu>) -> Result<Json<Value>, Refus> {
    let manifeste = cartes::Manifest::lire(&m.manifeste).map_err(invalide)?;
    Ok(Json(json!({ "manifeste": manifeste.json() })))
}

#[derive(Deserialize)]
pub(crate) struct ErreurRecue {
    message: Option<String>,
    champ: Option<String>,
    ligne: Option<u32>,
    colonne: Option<u32>,
    pile: Option<String>,
}

/// `POST …/erreurs` : une erreur de la carte ; la première depuis la
/// dernière modification du code prévient l'agent qui l'a créée.
pub(crate) async fn erreur(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Json(e): Json<ErreurRecue>,
) -> Result<StatusCode, Refus> {
    let message = e
        .message
        .filter(|m| !m.trim().is_empty())
        .ok_or_else(|| invalide(tr!("« message » manquant (texte attendu).")))?;
    let (room, c) = salle_et_carte(&s, &projet, &carte)?;
    let erreur = Erreur::nouvelle(
        &message,
        e.champ.as_deref(),
        e.ligne,
        e.colonne,
        e.pile.as_deref(),
    );
    signaler(&room, &carte, &c, erreur);
    Ok(StatusCode::NO_CONTENT)
}

/// Range une erreur d'une carte ; la première depuis la dernière modification
/// du code prévient l'agent qui l'a créée.
pub(crate) fn signaler(room: &Room, carte: &str, c: &cartes::Carte, erreur: Erreur) {
    // Le message dit le champ et la ligne ; la colonne est dans erreurs_carte.
    let lieu = Erreur {
        colonne: None,
        ..erreur.clone()
    }
    .lieu();
    let premiere = room.cartes.erreur(carte, erreur.clone());
    // L'agent qui essaie la carte lit l'erreur dans la réponse de son outil.
    if premiere
        && !room.essais.en_cours(carte)
        && let Some(createur) = &c.createur
    {
        let chat = room.chat();
        if chat
            .project()
            .is_some_and(|p| p.agents.iter().any(|a| &a.id == createur))
        {
            let lieu = if lieu.is_empty() {
                String::new()
            } else {
                format!(" ({lieu})")
            };
            let texte = tr!(
                "@{} La carte « {} » ({carte}) a une erreur : {}{lieu}. Lis le détail avec erreurs_carte et corrige-la avec modifier_carte.",
                chat.agent_name(createur),
                c.element.text.trim(),
                erreur.message
            );
            chat.deliver(
                &Actor::system(),
                &texte,
                &[crate::chat::Instance::principale(createur)],
            );
        }
    }
}

/// Un refus du bus : son statut HTTP. Il est aussi rangé comme une erreur
/// de la carte (champ `bus`) : l'agent qui l'a créée en est prévenu.
pub(crate) fn refus_du_bus(room: &Room, carte: &str, c: &cartes::Carte, r: BusRefus) -> Refus {
    let statut = match &r {
        BusRefus::Invalide(_) => StatusCode::BAD_REQUEST,
        BusRefus::Interdit(_) => StatusCode::FORBIDDEN,
        BusRefus::Debit(_) => StatusCode::TOO_MANY_REQUESTS,
        BusRefus::SansReponse(_) => StatusCode::GATEWAY_TIMEOUT,
        BusRefus::Echec(_) => StatusCode::BAD_GATEWAY,
    };
    // Une question sans réponse, ou refusée par l'autre carte, n'est pas une
    // faute de celle-ci : son code la reçoit et en fait ce qu'il veut.
    let faute = !matches!(r, BusRefus::SansReponse(_) | BusRefus::Echec(_));
    let texte = r.texte();
    if faute {
        let erreur = Erreur::nouvelle(&texte, Some("bus"), None, None, None);
        signaler(room, carte, c, erreur);
    }
    Refus(statut, texte)
}

#[derive(Deserialize)]
pub(crate) struct Emission {
    #[serde(default)]
    sujet: String,
    #[serde(default)]
    donnees: Value,
    portee: Option<String>,
}

/// `POST …/emettre` : `binome.emettre(sujet, donnees, portee?)`. Rend
/// l'événement publié.
pub(crate) async fn emettre(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Json(e): Json<Emission>,
) -> Result<Json<Value>, Refus> {
    let (room, c) = salle_et_carte(&s, &projet, &carte)?;
    emettre_de(&room, &c, e).map(Json)
}

pub(crate) fn emettre_de(room: &Room, c: &cartes::Carte, e: Emission) -> Result<Value, Refus> {
    let (evenement, _) = room
        .publier(Auteur::Carte(c), &e.sujet, e.donnees, e.portee.as_deref())
        .map_err(|r| refus_du_bus(room, &c.element.id, c, r))?;
    Ok(json!(evenement))
}

#[derive(Deserialize)]
pub(crate) struct Appel {
    #[serde(default)]
    sujet: String,
    #[serde(default)]
    donnees: Value,
    portee: Option<String>,
    delai: Option<u64>,
}

/// `POST …/appeler` : `binome.appeler(sujet, donnees, options)`. Attend la
/// première réponse d'une autre carte : `{ donnees }`.
pub(crate) async fn appeler(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Json(a): Json<Appel>,
) -> Result<Json<Value>, Refus> {
    let (room, c) = salle_et_carte(&s, &projet, &carte)?;
    appeler_de(&room, &c, a).await.map(Json)
}

pub(crate) async fn appeler_de(room: &Room, c: &cartes::Carte, a: Appel) -> Result<Value, Refus> {
    let reponse = room
        .appeler(
            Auteur::Carte(c),
            &a.sujet,
            a.donnees,
            a.portee.as_deref(),
            a.delai,
        )
        .await
        .map_err(|r| refus_du_bus(room, &c.element.id, c, r))?;
    Ok(json!({ "donnees": reponse }))
}

#[derive(Deserialize)]
pub(crate) struct Reponse {
    appel: u64,
    #[serde(default)]
    donnees: Value,
    /// La carte n'a pas su répondre, et pourquoi.
    erreur: Option<String>,
}

/// `POST …/repondre` : la réponse d'une carte (`binome.repondre`). `prise` :
/// `false` si une autre l'a devancée.
pub(crate) async fn repondre(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Json(r): Json<Reponse>,
) -> Result<Json<Value>, Refus> {
    let (room, c) = salle_et_carte(&s, &projet, &carte)?;
    repondre_de(&room, &c, r).map(Json)
}

pub(crate) fn repondre_de(room: &Room, c: &cartes::Carte, r: Reponse) -> Result<Value, Refus> {
    let prise = room
        .repondre(c, r.appel, r.erreur.map_or(Ok(r.donnees), Err))
        .map_err(|r| refus_du_bus(room, &c.element.id, c, r))?;
    Ok(json!({ "prise": prise }))
}

#[derive(Deserialize)]
pub(crate) struct Ecoute {
    #[serde(default)]
    sujet: String,
    /// Combien d'événements passés rendre aussi.
    #[serde(default)]
    historique: usize,
}

/// `GET …/ecouter?sujet=…&historique=n` : `binome.ecouter(sujet, f)` et
/// `binome.historique(sujet, n)`. Rend la dernière valeur du sujet que la
/// carte peut voir (`null` : aucune) et ses derniers événements.
pub(crate) async fn ecouter(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Query(q): Query<Ecoute>,
) -> Result<Json<Value>, Refus> {
    let (room, c) = salle_et_carte(&s, &projet, &carte)?;
    ecouter_de(&room, &c, q).map(Json)
}

pub(crate) fn ecouter_de(room: &Room, c: &cartes::Carte, q: Ecoute) -> Result<Value, Refus> {
    let (derniere, historique) = room
        .sujet_pour(c, &q.sujet, q.historique)
        .map_err(|r| refus_du_bus(room, &c.element.id, c, r))?;
    Ok(json!({ "derniere": derniere, "historique": historique }))
}

#[derive(Deserialize)]
pub(crate) struct Modification {
    element: String,
    #[serde(default)]
    champs: serde_json::Map<String, Value>,
}

/// Les champs qu'une carte peut changer à un élément.
#[derive(Default)]
struct Champs {
    texte: Option<String>,
    x: Option<f64>,
    y: Option<f64>,
    w: Option<f64>,
    h: Option<f64>,
}

fn lire_champs(champs: &serde_json::Map<String, Value>) -> Result<Champs, String> {
    if champs.is_empty() {
        return Err(tr!("Rien à modifier : donne texte, x, y, largeur ou hauteur.").into());
    }
    let mut out = Champs::default();
    for (cle, valeur) in champs {
        let nombre = || {
            valeur
                .as_f64()
                .map(Some)
                .ok_or_else(|| tr!("« {cle} » doit être un nombre."))
        };
        match cle.as_str() {
            "texte" => {
                out.texte = Some(
                    valeur
                        .as_str()
                        .ok_or(tr!("« texte » doit être un texte."))?
                        .to_string(),
                )
            }
            "x" => out.x = nombre()?,
            "y" => out.y = nombre()?,
            "largeur" => out.w = nombre()?,
            "hauteur" => out.h = nombre()?,
            autre => {
                return Err(tr!(
                    "Champ inconnu : « {autre} » (texte, x, y, largeur ou hauteur)."
                ));
            }
        }
    }
    check_size(out.w)?;
    check_size(out.h)?;
    Ok(out)
}

/// `POST …/modifier` : `canevas.modifier` d'une carte. L'élément doit être
/// dans `manifeste.modifie` ; l'humain approuve (catégorie « Écriture d'une
/// carte », au nom de l'agent créateur).
pub(crate) async fn modifier(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Json(m): Json<Modification>,
) -> Result<StatusCode, Refus> {
    let (room, c) = salle_et_carte(&s, &projet, &carte)?;
    modifier_de(&room, &c, m).await
}

pub(crate) async fn modifier_de(
    room: &Room,
    c: &cartes::Carte,
    m: Modification,
) -> Result<StatusCode, Refus> {
    if room.chat().is_archived() {
        return Err(interdit(dire(ARCHIVED_TOOL_TEXT)));
    }
    if !c.manifeste.peut_modifier(&m.element) {
        return Err(interdit(tr!(
            "La carte n'a pas le droit de modifier « {} » : ajoute-le à manifeste.modifie.",
            m.element
        )));
    }
    let cible = room
        .read(|doc| ops::element_info(doc, &m.element))
        .map_err(|_| {
            Refus(
                StatusCode::NOT_FOUND,
                tr!("Élément introuvable : « {} ».", m.element),
            )
        })?;
    if cible.kind == binome_core::schema::kind::CARTE {
        return Err(interdit(tr!("Une carte ne modifie pas une autre carte.")));
    }
    let champs = lire_champs(&m.champs).map_err(invalide)?;
    let titre = tr!(
        "La carte « {} » veut modifier {}",
        c.element.text.trim(),
        designation(&cible)
    );
    let agent = Instance::principale(c.createur.as_deref().unwrap_or_default());
    room.chat()
        .approve(&agent, ApprovalKind::Card, &titre)
        .await
        .map_err(interdit)?;
    let id = m.element.as_str();
    room.edit(
        &acteur(&c.element.id, &c.element.text),
        tr!("élément modifié par une carte"),
        |doc| {
            if let Some(t) = &champs.texte {
                ops::set_element_text(doc, id, t)?;
            }
            if champs.x.is_some() || champs.y.is_some() {
                binome_core::cadres::deplacer(
                    doc,
                    id,
                    champs.x.unwrap_or(cible.x),
                    champs.y.unwrap_or(cible.y),
                )?;
            }
            if champs.w.is_some() || champs.h.is_some() {
                ops::resize_element(
                    doc,
                    id,
                    champs.w.unwrap_or(cible.w),
                    champs.h.unwrap_or(cible.h),
                )?;
            }
            Ok(())
        },
    )
    .map_err(|e| {
        Refus(
            StatusCode::INTERNAL_SERVER_ERROR,
            tr!("Modification impossible : {e}"),
        )
    })?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(crate) struct ARetenir {
    #[serde(default)]
    titre: String,
    #[serde(default)]
    texte: String,
    /// La note à corriger ; absente : une note de plus.
    id: Option<String>,
}

/// `POST …/retenir` : `binome.memoire.retenir`. Le manifeste a `memoire` ;
/// l'humain approuve (catégorie « Écriture d'une carte »), sauf pour une carte
/// livrée avec Binome et restée telle quelle : elle n'écrit qu'à son geste.
pub(crate) async fn retenir(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Json(d): Json<ARetenir>,
) -> Result<Json<Value>, Refus> {
    let (room, c) = salle_et_carte(&s, &projet, &carte)?;
    retenir_de(&room, &c, d).await.map(Json)
}

pub(crate) async fn retenir_de(
    room: &Room,
    c: &cartes::Carte,
    d: ARetenir,
) -> Result<Value, Refus> {
    if room.lecture_seule() || room.chat().is_archived() {
        return Err(interdit(dire(ARCHIVED_TOOL_TEXT)));
    }
    if !c.manifeste.memoire {
        return Err(interdit(tr!(
            "La carte n'a pas le droit d'écrire dans la mémoire du projet : ajoute « memoire » à son manifeste."
        )));
    }
    room.chat().ensure_masque().await;
    let masque = room.chat().masque();
    let (titre, texte) = (masque.mask(&d.titre), masque.mask(&d.texte));
    if !room.read(|doc| binome_core::modeles::livree(doc, c)) {
        let demande = tr!(
            "La carte « {} » veut écrire dans la mémoire du projet",
            c.element.text.trim()
        );
        let agent = Instance::principale(c.createur.as_deref().unwrap_or_default());
        room.chat()
            .approve_detail(
                &agent,
                ApprovalKind::Card,
                &demande,
                &format!("{titre}\n\n{texte}"),
            )
            .await
            .map_err(interdit)?;
    }
    let acteur = acteur(&c.element.id, &c.element.text);
    let note = Note {
        id: d.id.as_deref(),
        titre: &titre,
        texte: &texte,
        epingle: None,
        auteur: &acteur.name,
        quand: &crate::chat::now_rfc3339(),
    };
    // Comme un agent : une note épinglée par l'humain ne se change pas.
    let souvenir = room
        .edit(
            &acteur,
            tr!("mémoire : note écrite par une carte"),
            |doc| memoire::retenir(doc, &note, true),
        )
        .map_err(|e| invalide(e.to_string()))?;
    Ok(json!({ "id": souvenir.id }))
}

#[derive(Deserialize)]
pub(crate) struct Demande {
    #[serde(default)]
    question: String,
    agent: Option<String>,
}

/// `POST …/demander` : `binome.demander(question, agent?)`. La question part
/// dans le fil au nom de la carte, vers l'agent nommé, sinon son créateur,
/// sinon le premier agent du projet. 5 par minute au plus.
pub(crate) async fn demander(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Json(d): Json<Demande>,
) -> Result<StatusCode, Refus> {
    let (room, c) = salle_et_carte(&s, &projet, &carte)?;
    demander_de(&room, &c, d)
}

pub(crate) fn demander_de(room: &Room, c: &cartes::Carte, d: Demande) -> Result<StatusCode, Refus> {
    let question = d.question.trim();
    if question.is_empty() || question.chars().count() > MAX_QUESTION {
        return Err(invalide(tr!(
            "La question doit faire de 1 à {MAX_QUESTION} caractères."
        )));
    }
    let agents = room.chat().project().map(|p| p.agents).unwrap_or_default();
    let agent = match d.agent.as_deref().map(str::trim) {
        Some(nom) if !nom.is_empty() => agents
            .iter()
            .find(|a| a.id == nom || a.name.to_lowercase() == nom.to_lowercase())
            .ok_or_else(|| invalide(tr!("Agent inconnu : « {nom} ».")))?,
        _ => agents
            .iter()
            .find(|a| Some(&a.id) == c.createur.as_ref())
            .or(agents.first())
            .ok_or_else(|| invalide(tr!("Le projet n'a aucun agent.")))?,
    };
    if !room.cartes.demande_permise(&c.element.id, Instant::now()) {
        return Err(Refus(
            StatusCode::TOO_MANY_REQUESTS,
            tr!("Trop de demandes : {MAX_DEMANDES} par minute au plus."),
        ));
    }
    let texte = tr!("[carte « {} »] {question}", c.element.text.trim());
    if !room.chat().deliver(
        &acteur(&c.element.id, &c.element.text),
        &texte,
        &[Instance::principale(&agent.id)],
    ) {
        return Err(Refus(
            StatusCode::CONFLICT,
            tr!("La question n'est pas partie : le projet est archivé ou arrêté.").into(),
        ));
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `GET …/versions` : l'historique du code, la plus récente d'abord.
pub(crate) async fn versions(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
) -> Result<Json<Value>, Refus> {
    let (room, _) = salle_et_carte(&s, &projet, &carte)?;
    let liste = room
        .journal()
        .card_versions(&carte)
        .map_err(|e| Refus(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!(liste)))
}

/// `GET …/versions/{n}` : une version et son code.
pub(crate) async fn version(
    State(s): State<AppState>,
    Path((projet, carte, n)): Path<(String, String, u32)>,
) -> Result<Json<Value>, Refus> {
    let (room, _) = salle_et_carte(&s, &projet, &carte)?;
    let version = room.journal().card_version(&carte, n).ok().flatten();
    version
        .map(|v| Json(json!(v)))
        .ok_or_else(|| Refus(StatusCode::NOT_FOUND, tr!("Pas de version {n}.")))
}

#[derive(Deserialize, Default)]
pub(crate) struct Humain {
    nom: Option<String>,
}

/// `POST …/versions/{n}/retour` : l'humain remet la carte à une version.
pub(crate) async fn retour(
    State(s): State<AppState>,
    Path((projet, carte, n)): Path<(String, String, u32)>,
    body: Option<Json<Humain>>,
) -> Result<StatusCode, Refus> {
    let (room, _) = salle_et_carte(&s, &projet, &carte)?;
    let nom = body.and_then(|Json(h)| h.nom).unwrap_or_default();
    let humain = crate::acteur::nomme(&nom);
    outils::retour(&room, &humain, &carte, n).map_err(|e| Refus(StatusCode::NOT_FOUND, e))?;
    Ok(StatusCode::OK)
}
