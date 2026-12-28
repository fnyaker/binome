//! Faire sonner un téléphone, Binome fermé (`docs/sonner.md`). Un appareil
//! s'abonne auprès du service de son navigateur (Google, Apple, Mozilla,
//! Microsoft) et donne l'adresse à Binome, qui y envoie de courtes
//! notifications chiffrées. Tant qu'aucun appareil ne l'a demandé, rien ne sort.

mod chiffre;
mod guet;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use binome_store::ProjectAgent;
use reqwest::Url;
use reqwest::header::{AUTHORIZATION, CONTENT_ENCODING, CONTENT_TYPE};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::acces::Associe;
use crate::resume::regles::{self, Lieu};
use crate::resume::{GARDE, faits};
use crate::room::Room;
use crate::{ApiError, AppState};
use chiffre::{Destinataire, Identite};
use guet::{Avis, Reponse, Suivi, Trace, Vu};

/// Entre deux regards sur les projets ouverts.
const PERIODE: Duration = Duration::from_secs(1);
/// Une page regardée le redit toutes les 20 secondes.
const PRESENCE: Duration = Duration::from_secs(30);
/// Le service garde une notification aussi longtemps si le téléphone est éteint.
const GARDEE: Duration = Duration::from_secs(24 * 3600);
const DELAI: Duration = Duration::from_secs(15);
/// Les attentes avant de réessayer, quand le service est en panne.
const REPRISES: [Duration; 2] = [Duration::from_secs(5), Duration::from_secs(60)];
/// Le plus long texte d'une notification, en caractères.
const MAX_TEXTE: usize = 300;
/// Les services des navigateurs. Le moteur n'écrit à personne d'autre : un
/// appareil ne peut pas lui faire appeler une adresse de son choix.
const SERVICES: [&str; 4] = [
    "fcm.googleapis.com",
    "push.apple.com",
    "push.services.mozilla.com",
    "notify.windows.com",
];

/// Un navigateur abonné.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Abonne {
    /// L'appareil associé ; absent : la machine de Binome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    appareil: Option<String>,
    /// Où lui écrire : secrète, qui l'a peut le faire sonner.
    adresse: String,
    p256dh: String,
    auth: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Fichier {
    /// La clé privée de Binome ; vide : pas encore faite.
    cle: String,
    abonnes: Vec<Abonne>,
}

pub(crate) struct Sonnerie {
    chemin: PathBuf,
    /// `Err` : le fichier est illisible ; on ne l'écrase pas.
    fichier: Mutex<Result<Fichier, String>>,
    /// Un service de plus, pour les tests : le début de ses adresses.
    essai: Mutex<Option<String>>,
    /// Qui regardait Binome, et quand. `None` : la machine même.
    regards: Mutex<HashMap<Option<String>, Instant>>,
    /// Ce que le service a répondu au dernier envoi raté, par adresse.
    erreurs: Mutex<HashMap<String, String>>,
    client: reqwest::Client,
}

fn lire(chemin: &Path) -> Result<Fichier, String> {
    match std::fs::read(chemin) {
        Ok(o) => serde_json::from_slice(&o).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Fichier::default()),
        Err(e) => Err(e.to_string()),
    }
}

/// Écrit pour l'humain seul : la clé et les adresses permettent de sonner.
fn ecrire(chemin: &Path, f: &Fichier) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let tmp = chemin.with_extension("tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true).mode(0o600);
    let mut sortie = options.open(&tmp)?;
    // Un reste d'un arrêt brutal garderait ses droits.
    sortie.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    sortie.write_all(&serde_json::to_vec_pretty(f)?)?;
    std::fs::rename(&tmp, chemin)
}

/// Une adresse d'un des `SERVICES`, en HTTPS ; ou celle du service d'essai.
fn adresse_permise(adresse: &str, essai: Option<&str>) -> Option<Url> {
    let url = Url::parse(adresse).ok()?;
    if essai.is_some_and(|e| adresse.starts_with(e)) {
        return Some(url);
    }
    let hote = url.host_str()?;
    let connu = SERVICES
        .iter()
        .any(|s| hote == *s || hote.strip_suffix(s).is_some_and(|h| h.ends_with('.')));
    let nue = url.username().is_empty() && url.password().is_none() && url.port().is_none();
    (url.scheme() == "https" && connu && nue).then_some(url)
}

/// La page à ouvrir : le projet, et ce qu'il faut y montrer.
fn page(projet: &str, ou: Option<&Lieu>) -> String {
    let mut params = vec![("projet", projet.to_string())];
    if let Some(ou) = ou {
        let ou = serde_json::to_value(ou).unwrap_or_default();
        let mot = |c: &str| ou[c].as_str().unwrap_or_default().to_string();
        params.push(("voir", format!("{}:{}", mot("t"), mot("id"))));
    }
    let url = Url::parse_with_params("https://binome/", params).expect("une adresse fixe");
    format!("/?{}", url.query().unwrap_or_default())
}

/// Ce que lit le service worker (`web/public/sw.js`).
fn contenu(titre: &str, a: &Avis, adresse: &str) -> Vec<u8> {
    let texte: String = a.texte.chars().take(MAX_TEXTE).collect();
    let v = json!({ "titre": titre, "texte": texte, "etiquette": a.etiquette, "adresse": adresse });
    v.to_string().into_bytes()
}

/// Ce que devient un envoi.
#[derive(Debug, PartialEq, Eq)]
enum Envoi {
    Parti,
    /// Le navigateur s'est désabonné : inutile de recommencer.
    Perdu,
    /// Le service est en panne ou débordé : réessayer.
    Plus(String),
    Refuse(String),
}

fn juger(statut: StatusCode) -> Envoi {
    let dit = format!("Le service de notifications a répondu {}.", statut.as_u16());
    match statut.as_u16() {
        200..=299 => Envoi::Parti,
        404 | 410 => Envoi::Perdu,
        408 | 429 | 500..=599 => Envoi::Plus(dit),
        _ => Envoi::Refuse(dit),
    }
}

impl Sonnerie {
    pub(crate) fn new(racine: &Path) -> Self {
        let chemin = racine.join(".sonnerie.json");
        let fichier = lire(&chemin);
        if let Err(e) = &fichier {
            tracing::warn!("abonnements aux notifications illisibles : {e}");
        }
        Self {
            fichier: Mutex::new(fichier),
            chemin,
            essai: Mutex::default(),
            regards: Mutex::default(),
            erreurs: Mutex::default(),
            client: reqwest::Client::builder()
                .timeout(DELAI)
                // Un service connu n'envoie pas ailleurs.
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("un client HTTP"),
        }
    }

    /// Change ce qui est gardé ; rien ne change si l'écriture échoue.
    fn changer<T>(&self, f: impl FnOnce(&mut Fichier) -> T) -> Result<T, ApiError> {
        let mut garde = self.fichier.lock().unwrap();
        let avant = garde.as_ref().map_err(|e| {
            let ou = self.chemin.display();
            ApiError::Unavailable(format!("{ou} est illisible : {e}"))
        })?;
        let mut apres = Fichier {
            cle: avant.cle.clone(),
            abonnes: avant.abonnes.clone(),
        };
        let r = f(&mut apres);
        ecrire(&self.chemin, &apres).map_err(|e| ApiError::Internal(e.into()))?;
        *garde = Ok(apres);
        Ok(r)
    }

    fn abonnes(&self) -> Vec<Abonne> {
        let garde = self.fichier.lock().unwrap();
        garde.as_ref().map_or(Vec::new(), |f| f.abonnes.clone())
    }

    /// La clé de ce Binome, faite à la première demande.
    fn identite(&self) -> Result<Identite, ApiError> {
        let lue = |f: &Fichier| Identite::lire(&f.cle);
        if let Some(i) = self.fichier.lock().unwrap().as_ref().ok().and_then(lue) {
            return Ok(i);
        }
        self.changer(|f| {
            // Deux premières demandes à la fois : la seconde trouve la clé.
            lue(f).unwrap_or_else(|| {
                let i = Identite::nouvelle();
                f.cle = i.secrete.clone();
                // Leur abonnement ne vaut que pour l'ancienne clé.
                f.abonnes.clear();
                i
            })
        })
    }

    fn retirer(&self, adresse: &str) -> Result<(), ApiError> {
        self.erreurs.lock().unwrap().remove(adresse);
        if !self.abonnes().iter().any(|a| a.adresse == adresse) {
            return Ok(());
        }
        self.changer(|f| f.abonnes.retain(|a| a.adresse != adresse))
    }

    /// L'appareil est retiré : son téléphone ne sonne plus.
    pub(crate) fn oublier_appareil(&self, id: &str) -> Result<(), ApiError> {
        let sien = |a: &Abonne| a.appareil.as_deref() == Some(id);
        if !self.abonnes().iter().any(sien) {
            return Ok(());
        }
        self.changer(|f| f.abonnes.retain(|a| !sien(a)))
    }

    /// Cet appareil regarde Binome, ou ne le regarde plus.
    pub(crate) fn noter_regard(&self, de: Option<&Associe>, regarde: bool) {
        let mut regards = self.regards.lock().unwrap();
        let qui = de.map(|Associe(id)| id.clone());
        if regarde {
            regards.insert(qui, Instant::now());
        } else {
            regards.remove(&qui);
        }
    }

    /// L'écran de cet appareil montre déjà Binome.
    fn regarde(&self, appareil: Option<&String>, maintenant: Instant) -> bool {
        let regards = self.regards.lock().unwrap();
        let vu = regards.get(&appareil.cloned());
        vu.is_some_and(|q| maintenant.saturating_duration_since(*q) < PRESENCE)
    }

    async fn envoyer(&self, a: &Abonne, clair: &[u8], presse: bool, sujet: &str) -> Envoi {
        let essai = self.essai.lock().unwrap().clone();
        let Some(url) = adresse_permise(&a.adresse, essai.as_deref()) else {
            return Envoi::Perdu;
        };
        let corps =
            Destinataire::lire(&a.p256dh, &a.auth).and_then(|d| chiffre::chiffrer(&d, clair));
        let Some(corps) = corps else {
            return Envoi::Perdu;
        };
        let Ok(identite) = self.identite() else {
            return Envoi::Refuse("La clé de Binome est illisible.".into());
        };
        let origine = url.origin().ascii_serialization();
        let maintenant = OffsetDateTime::now_utc().unix_timestamp();
        // Le service remplace une notification pas encore remise de même sujet ;
        // il n'en voit qu'une empreinte, propre à cet appareil.
        let sujet = Sha256::digest(format!("{}\n{sujet}", a.auth));
        let sujet: String = sujet[..16].iter().map(|o| format!("{o:02x}")).collect();
        let envoi = self
            .client
            .post(url)
            .header(AUTHORIZATION, identite.autorisation(&origine, maintenant))
            .header(CONTENT_ENCODING, "aes128gcm")
            .header(CONTENT_TYPE, "application/octet-stream")
            .header("ttl", GARDEE.as_secs())
            .header("urgency", if presse { "high" } else { "normal" })
            .header("topic", sujet)
            .body(corps)
            .send();
        match envoi.await {
            Ok(r) => juger(r.status()),
            Err(e) => {
                // Sans l'adresse : elle est secrète.
                tracing::warn!("notification pas partie : {}", e.without_url());
                Envoi::Plus("Le service de notifications est injoignable.".into())
            }
        }
    }

    /// Envoie, réessaie si le service est en panne, et garde ce qu'il a dit.
    async fn insister(&self, a: &Abonne, clair: &[u8], presse: bool, sujet: &str) {
        let mut reprises = REPRISES.iter();
        loop {
            let dit = match self.envoyer(a, clair, presse, sujet).await {
                Envoi::Parti => {
                    self.erreurs.lock().unwrap().remove(&a.adresse);
                    return;
                }
                Envoi::Perdu => {
                    if let Err(e) = self.retirer(&a.adresse) {
                        tracing::warn!("abonnement pas retiré : {e:?}");
                    }
                    return;
                }
                Envoi::Plus(dit) => match reprises.next() {
                    Some(attente) => {
                        tokio::time::sleep(*attente).await;
                        continue;
                    }
                    None => dit,
                },
                Envoi::Refuse(dit) => dit,
            };
            tracing::warn!("notification refusée : {dit}");
            self.erreurs.lock().unwrap().insert(a.adresse.clone(), dit);
            return;
        }
    }
}

fn trace(room: &Room) -> Trace {
    let chat = room.chat();
    let agents = chat.etats_agents().into_iter();
    Trace {
        demandes: chat.en_attente().into_iter().map(|d| d.id).collect(),
        agents: agents.map(|a| (a.id, a.etat, a.pause.is_some())).collect(),
    }
}

/// Relit un projet : ce qui attend, ce qui a échoué, qui a répondu depuis
/// `repere`. Rend aussi son nom, secrets masqués.
async fn relire(room: &Room, nom: &str, repere: OffsetDateTime) -> anyhow::Result<(String, Vu)> {
    room.chat().ensure_masque().await;
    let f = faits(room, OffsetDateTime::now_utc() - GARDE)?;
    let agents = room.chat().project().map(|p| p.agents).unwrap_or_default();
    let sous = |id: &str| {
        agents
            .iter()
            .any(|a: &ProjectAgent| a.id == id && a.is_subagent())
    };
    let reponses = f.finis.iter().filter_map(|m| {
        let quand = OffsetDateTime::parse(&m.quand, &Rfc3339).ok()?;
        let compte = m.genre == "agent" && !m.erreur && quand > repere && !sous(&m.auteur);
        compte.then(|| Reponse {
            message: m.id.clone(),
            auteur: m.auteur.clone(),
            nom: f.nom(&m.nom),
            quand,
        })
    });
    let vu = Vu {
        attentes: regles::attentes(&f),
        echecs: regles::echecs(&f),
        reponses: reponses.collect(),
    };
    Ok((f.nom(nom), vu))
}

impl AppState {
    /// Un service de notifications d'essai, au lieu de ceux des navigateurs :
    /// les adresses qui commencent ainsi sont permises (tests).
    pub fn set_sonnerie_essai(&self, debut: impl Into<String>) {
        *self.sonnerie().essai.lock().unwrap() = Some(debut.into());
    }

    /// Ceux qu'on peut faire sonner : un appareil encore associé, l'accès
    /// ouvert ; et la machine de Binome.
    fn joignables(&self) -> Vec<Abonne> {
        let mut l = self.sonnerie().abonnes();
        l.retain(|a| {
            a.appareil
                .as_deref()
                .is_none_or(|id| self.acces().admet(id))
        });
        l
    }

    /// Guette les projets ouverts tant que le moteur tourne.
    pub(crate) fn guetter_les_sonneries(&self) {
        let s = self.clone();
        tokio::spawn(async move {
            let mut suivis = HashMap::new();
            loop {
                tokio::time::sleep(PERIODE).await;
                s.guetter(&mut suivis).await;
            }
        });
    }

    async fn guetter(&self, suivis: &mut HashMap<String, Suivi>) {
        let abonnes = self.joignables();
        if abonnes.is_empty() {
            // Au prochain abonné, ce qui est déjà là ne sonnera pas.
            return suivis.clear();
        }
        let rooms = self.rooms();
        suivis.retain(|id, _| rooms.iter().any(|r| r.id == *id));
        for room in rooms {
            let maintenant = Instant::now();
            let suivi = suivis
                .entry(room.id.clone())
                .or_insert_with(|| Suivi::nouveau(maintenant, OffsetDateTime::now_utc()));
            if !suivi.a_lire(trace(&room), maintenant) {
                continue;
            }
            // Supprimé à l'instant : rien à en dire.
            let Ok(projet) = self.store().project(&room.id) else {
                continue;
            };
            let (nom, vu) = match relire(&room, &projet.name, suivi.repere()).await {
                Ok(lu) => lu,
                Err(e) => {
                    tracing::warn!(projet = %room.id, "projet illisible pour ses notifications : {e:#}");
                    continue;
                }
            };
            for avis in suivi.nouveautes(vu, maintenant) {
                let clair = Arc::new(contenu(&nom, &avis, &page(&room.id, avis.ou.as_ref())));
                let sujet = format!("{}/{}", room.id, avis.etiquette);
                self.sonner(&abonnes, &clair, avis.presse, &sujet);
            }
        }
    }

    /// Sonne chez chacun, sauf sur l'écran qui montre déjà Binome.
    fn sonner(&self, abonnes: &[Abonne], clair: &Arc<Vec<u8>>, presse: bool, sujet: &str) {
        for a in abonnes {
            if self.sonnerie().regarde(a.appareil.as_ref(), Instant::now()) {
                continue;
            }
            let (s, a, clair, sujet) = (self.clone(), a.clone(), clair.clone(), sujet.to_string());
            tokio::spawn(async move { s.sonnerie().insister(&a, &clair, presse, &sujet).await });
        }
    }
}

// ---- Les routes -------------------------------------------------------------------

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/sonnerie", get(etat).put(abonner).delete(desabonner))
        .route("/api/sonnerie/essai", post(essayer))
}

type De = Option<Extension<Associe>>;

fn id_de(de: &De) -> Option<String> {
    de.as_ref().map(|Extension(Associe(id))| id.clone())
}

/// `GET /api/sonnerie` : la clé à donner au navigateur, et les abonnements de
/// cet appareil avec ce que le service a répondu de travers.
async fn etat(State(s): State<AppState>, de: De) -> Result<Json<Value>, ApiError> {
    let cle = s.sonnerie().identite()?.publique();
    let moi = id_de(&de);
    let miens: Vec<_> = {
        let erreurs = s.sonnerie().erreurs.lock().unwrap();
        let siens = s
            .sonnerie()
            .abonnes()
            .into_iter()
            .filter(|a| a.appareil == moi);
        siens
            .map(|a| json!({ "erreur": erreurs.get(&a.adresse), "adresse": a.adresse }))
            .collect()
    };
    Ok(Json(json!({ "cle": cle, "abonnements": miens })))
}

#[derive(Deserialize)]
struct Demande {
    adresse: String,
    p256dh: String,
    auth: String,
}

/// `PUT /api/sonnerie` : cet appareil veut être prévenu. Un appareil n'a qu'un
/// abonnement : le nouveau remplace l'ancien.
async fn abonner(
    State(s): State<AppState>,
    de: De,
    Json(d): Json<Demande>,
) -> Result<StatusCode, ApiError> {
    let essai = s.sonnerie().essai.lock().unwrap().clone();
    if adresse_permise(&d.adresse, essai.as_deref()).is_none() {
        return Err(ApiError::BadRequest(
            "Binome ne connaît pas le service de notifications de ce navigateur. Essaie avec Chrome, Edge, Firefox ou Safari.".into(),
        ));
    }
    if Destinataire::lire(&d.p256dh, &d.auth).is_none() {
        return Err(ApiError::BadRequest(
            "Les clés de ce navigateur ne se lisent pas.".into(),
        ));
    }
    let neuf = Abonne {
        appareil: id_de(&de),
        adresse: d.adresse,
        p256dh: d.p256dh,
        auth: d.auth,
    };
    // Une clé refaite efface les abonnements : elle doit être là avant.
    s.sonnerie().identite()?;
    s.sonnerie().changer(|f| {
        f.abonnes.retain(|a| {
            let meme = a.appareil.is_some() && a.appareil == neuf.appareil;
            a.adresse != neuf.adresse && !meme
        });
        f.abonnes.push(neuf);
    })?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Laquelle {
    adresse: String,
}

fn sien(s: &AppState, de: &De, adresse: &str) -> Option<Abonne> {
    let moi = id_de(de);
    let mut tous = s.sonnerie().abonnes().into_iter();
    tous.find(|a| a.appareil == moi && a.adresse == adresse)
}

/// `DELETE /api/sonnerie` : cet appareil ne veut plus être prévenu.
async fn desabonner(
    State(s): State<AppState>,
    de: De,
    Json(l): Json<Laquelle>,
) -> Result<StatusCode, ApiError> {
    if sien(&s, &de, &l.adresse).is_some() {
        s.sonnerie().retirer(&l.adresse)?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/sonnerie/essai` : une notification tout de suite, même si l'écran
/// montre Binome.
async fn essayer(
    State(s): State<AppState>,
    de: De,
    Json(l): Json<Laquelle>,
) -> Result<StatusCode, ApiError> {
    let perdu = || {
        ApiError::Conflict(
            "Cet appareil n'est plus abonné : éteins puis rallume le réglage.".into(),
        )
    };
    let a = sien(&s, &de, &l.adresse).ok_or_else(perdu)?;
    let avis = Avis {
        etiquette: "essai".into(),
        texte: "Ce téléphone sonnera quand un agent a fini ou t'attend.".into(),
        ou: None,
        presse: true,
    };
    let clair = contenu("Binome", &avis, "/");
    match s.sonnerie().envoyer(&a, &clair, true, "essai").await {
        Envoi::Parti => {
            s.sonnerie().erreurs.lock().unwrap().remove(&a.adresse);
            Ok(StatusCode::NO_CONTENT)
        }
        Envoi::Perdu => {
            s.sonnerie().retirer(&a.adresse)?;
            Err(perdu())
        }
        Envoi::Plus(dit) | Envoi::Refuse(dit) => Err(ApiError::Unavailable(dit)),
    }
}

#[cfg(test)]
mod tests;
