//! Les fichiers liés aux cartes côté moteur (voir `docs/cartes.md`, § 14) :
//! les routes de l'interface (`binome.fichiers.*`, dépôt d'un fichier), la
//! surveillance des fichiers que les cartes lisent, et les gros fichiers
//! servis par l'origine des cartes. Les règles des chemins et des motifs sont
//! dans `binome_core::fichiers`, le disque dans `crate::fichiers`.

use std::collections::BTreeSet;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use axum::Json;
use axum::body::Body;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use binome_core::cartes::{self, Carte};
use binome_core::fichiers::{Chemin, Motif, Racine};
use binome_core::modeles::{self, Modele, Niveau};
use binome_core::protocol::{ApprovalKind, ChangementFichier, FichiersCarte, ServerMsg};
use binome_core::{bus, ops};
use binome_langue::{dire, tr};
use serde::Deserialize;
use serde_json::{Value, json};

use super::api::{Refus, salle_et_carte};
use crate::AppState;
use crate::acces::Associe;
use crate::chat::Instance;
use crate::chat::securite::ARCHIVED_TOOL_TEXT;
use crate::fichiers::{Contenu, Depot, Racines, deposer as copier_depot, lire_contenu};
use crate::room::{ENGINE_CONN, Room};
use crate::surveillance::Surveillance;

/// Au-delà de 1 Mio, un fichier ne passe plus par `postMessage` : la carte
/// le lit par une adresse de l'origine des cartes.
pub(crate) const SEUIL_MESSAGE: u64 = 1024 * 1024;
/// Au plus 64 Mio écrits d'un coup par une carte : une photo et ses calques.
pub(crate) const MAX_ECRITURE: usize = 64 * 1024 * 1024;
/// Au plus 2 Gio par fichier déposé.
pub(crate) const MAX_DEPOT: u64 = 2 * 1024 * 1024 * 1024;
/// Le calme qui clôt une rafale de changements, et l'attente maximale.
const CALME: Duration = Duration::from_millis(150);
const ATTENTE_MAX: Duration = Duration::from_secs(1);

/// La surveillance du disque d'un projet, démarrée à la première carte qui
/// lit des fichiers.
#[derive(Default)]
pub(crate) struct Liens {
    surveillance: Mutex<Option<Surveillance>>,
}

/// `texte` a-t-il le début de `modele`, jusqu'à son nom, écrit `\0` ?
fn commence_comme(texte: &str, modele: &str) -> bool {
    modele
        .split_once('\0')
        .is_some_and(|(debut, _)| texte.starts_with(debut))
}

fn statut(texte: String) -> Refus {
    // Le même texte que `Racines::lire_chemin`, dans la langue de Binome.
    let code = if commence_comme(&texte, &tr!("Fichier introuvable : « {} ».", '\0')) {
        StatusCode::NOT_FOUND
    } else {
        StatusCode::FORBIDDEN
    };
    Refus(code, texte)
}

fn invalide(texte: impl Into<String>) -> Refus {
    Refus(StatusCode::BAD_REQUEST, texte.into())
}

/// Un nom d'une adresse : tout ce qui n'est pas sûr est encodé (`%XX`).
pub(crate) fn encoder(nom: &str) -> String {
    nom.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// L'adresse d'un fichier sur l'origine des cartes : `/f/{jeton}/projet/…`
/// ou `/f/{jeton}/dossiers/<nom>/…`, relative à la page de la carte.
pub(crate) fn adresse_fichier(jeton: &str, chemin: &Chemin) -> String {
    let racine = match &chemin.racine {
        Racine::Travail => "projet".to_string(),
        Racine::Dossier(nom) => format!("dossiers/{}", encoder(nom)),
    };
    let relatif: Vec<String> = chemin.relatif.split('/').map(encoder).collect();
    format!("/f/{jeton}/{racine}/{}", relatif.join("/"))
}

impl Room {
    /// Les racines que voit une carte : celles de son agent créateur.
    pub(crate) fn racines_carte(&self, carte: &Carte) -> Result<Racines, String> {
        self.racines_de(carte.createur.as_deref())
    }

    pub(crate) fn racines_de(&self, createur: Option<&str>) -> Result<Racines, String> {
        let (travail, dossiers) = self.chat().lieux_carte(createur)?;
        let dossiers: Vec<(String, PathBuf, bool)> = dossiers
            .into_iter()
            .filter(|d| d.problem.is_none())
            .map(|d| (d.folder.name, PathBuf::from(d.folder.path), d.folder.write))
            .collect();
        Racines::nouvelles(&travail, &dossiers)
    }

    /// Les racines où travaille un agent : dans sa copie ou le dossier de son fil, il y lit et y écrit,
    /// et le reste ne se change pas, comme dans sa session.
    pub(crate) fn racines_agent(&self, agent: &Instance) -> Result<Racines, String> {
        let racines = self.racines_de(Some(agent))?;
        match self.ailleurs(agent) {
            Some(copie) => racines.en_copie(&copie.dossier),
            None => Ok(racines),
        }
    }

    /// Les cartes du projet qui lisent ou écrivent des fichiers, avec leurs racines.
    fn cartes_a_fichiers(&self) -> Vec<(Carte, Racines)> {
        self.read(bus::cartes_du_projet)
            .into_iter()
            .filter(|c| c.manifeste.a_des_fichiers())
            .filter_map(|c| self.racines_carte(&c).ok().map(|r| (c, r)))
            .collect()
    }

    /// Règle la surveillance du disque sur les motifs des cartes : elle
    /// démarre à la première carte qui lit des fichiers.
    pub(crate) fn regler_fichiers(&self) {
        let mut cibles = BTreeSet::new();
        for (carte, racines) in self.cartes_a_fichiers() {
            cibles.extend(
                carte
                    .manifeste
                    .motifs_lus()
                    .filter_map(|m| racines.a_surveiller(m)),
            );
        }
        let mut s = self.liens.surveillance.lock().unwrap();
        if s.is_none() && !cibles.is_empty() {
            let me = self.me.clone();
            let demarree = Surveillance::demarrer(CALME, ATTENTE_MAX, move |lot| {
                if let Some(room) = me.upgrade() {
                    room.fichiers_changes(&lot);
                }
            });
            match demarree {
                Ok(n) => *s = Some(n),
                Err(e) => tracing::warn!("surveillance des fichiers impossible : {e}"),
            }
        }
        if let Some(s) = s.as_ref() {
            s.regler(cibles);
        }
    }

    /// Des fichiers ont changé sur le disque : chaque carte qui les lit en
    /// est prévenue (un message `fichiers` sur le WebSocket).
    pub(crate) fn fichiers_changes(&self, lot: &[PathBuf]) {
        let changements: Vec<FichiersCarte> = self
            .cartes_a_fichiers()
            .into_iter()
            .filter_map(|(carte, racines)| {
                let chemins: BTreeSet<(String, bool)> = lot
                    .iter()
                    .flat_map(|abs| {
                        racines
                            .chemins_de(abs)
                            .into_iter()
                            .map(move |c| (c, abs.exists()))
                    })
                    .filter(|(c, _)| carte.manifeste.peut_lire_fichier(c))
                    .map(|(c, existe)| (c.texte(), existe))
                    .collect();
                (!chemins.is_empty()).then(|| FichiersCarte {
                    carte: carte.element.id.clone(),
                    chemins: chemins
                        .into_iter()
                        .map(|(chemin, existe)| ChangementFichier { chemin, existe })
                        .collect(),
                })
            })
            .collect();
        if !changements.is_empty() {
            self.broadcast_json(ENGINE_CONN, &ServerMsg::Fichiers { changements });
        }
        // Un dossier attendu vient peut-être de naître.
        self.regler_fichiers();
    }

    /// Le vrai chemin d'un fichier que la carte `id` lit, demandé par
    /// l'origine des cartes (`projet/…` ou `dossiers/<nom>/…`).
    pub(crate) fn fichier_a_servir(&self, id: &str, chemin: &str) -> Result<PathBuf, String> {
        let carte = self
            .read(|doc| cartes::lire(doc, id))
            .map_err(|e| e.to_string())?;
        let chemin = Chemin::lire(&format!("/{chemin}"))?;
        if !carte.manifeste.peut_lire_fichier(&chemin) {
            return Err(tr!("hors du manifeste").into());
        }
        self.racines_carte(&carte)?.lire_chemin(&chemin)
    }
}

/// Sert un fichier par morceaux de 64 Kio, avec son type et sans rien
/// qu'il puisse exécuter.
pub(crate) async fn servir(chemin: &FsPath) -> Response {
    let Ok(fichier) = tokio::fs::File::open(chemin).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let morceaux = futures_util::stream::unfold(fichier, |mut f| async move {
        use tokio::io::AsyncReadExt;
        let mut tampon = vec![0u8; 64 * 1024];
        match f.read(&mut tampon).await {
            Ok(0) => None,
            Ok(n) => {
                tampon.truncate(n);
                Some((Ok::<_, std::io::Error>(axum::body::Bytes::from(tampon)), f))
            }
            Err(e) => Some((Err(e), f)),
        }
    });
    let mime = mime_guess::from_path(chemin).first_or_octet_stream();
    let mut r = Body::from_stream(morceaux).into_response();
    let h = r.headers_mut();
    if let Ok(v) = HeaderValue::from_str(mime.as_ref()) {
        h.insert(header::CONTENT_TYPE, v);
    }
    h.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox; default-src 'none'"),
    );
    r
}

/// Un chemin demandé par une carte, qu'elle a le droit de lire.
fn chemin_lu(carte: &Carte, texte: &str) -> Result<Chemin, Refus> {
    let chemin = Chemin::lire(texte).map_err(invalide)?;
    if !carte.manifeste.peut_lire_fichier(&chemin) {
        return Err(Refus(
            StatusCode::FORBIDDEN,
            tr!(
                "La carte n'a pas le droit de lire « {} » : ajoute un motif à manifeste.fichiers.",
                chemin.texte()
            ),
        ));
    }
    Ok(chemin)
}

#[derive(Deserialize)]
pub(crate) struct DemandeChemin {
    #[serde(default)]
    chemin: String,
}

/// La carte, ses racines et le vrai chemin d'un fichier qu'elle lit.
fn fichier_lu(
    s: &AppState,
    projet: &str,
    carte: &str,
    texte: &str,
) -> Result<(Carte, Chemin, PathBuf), Refus> {
    let (room, c) = salle_et_carte(s, projet, carte)?;
    let chemin = chemin_lu(&c, texte)?;
    let racines = room.racines_carte(&c).map_err(statut)?;
    let reel = racines.lire_chemin(&chemin).map_err(statut)?;
    Ok((c, chemin, reel))
}

/// Le vrai chemin d'un fichier que la carte a le droit de lire.
pub(crate) fn fichier_de(room: &Room, c: &Carte, chemin: &Chemin) -> Result<PathBuf, Refus> {
    let chemin = chemin_lu(c, &chemin.texte())?;
    let racines = room.racines_carte(c).map_err(statut)?;
    racines.lire_chemin(&chemin).map_err(statut)
}

/// `GET …/fichiers/lire?chemin=` : `binome.fichiers.lire`. Un texte, des
/// octets en base64, ou, pour un gros fichier, son adresse.
pub(crate) async fn lire(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    appareil: Option<Extension<Associe>>,
    Query(q): Query<DemandeChemin>,
) -> Result<Json<Value>, Refus> {
    let (_, chemin, reel) = fichier_lu(&s, &projet, &carte, &q.chemin)?;
    let contenu = lire_contenu(&reel, SEUIL_MESSAGE).map_err(statut)?;
    Ok(Json(match contenu {
        Contenu::Texte(texte) => json!({ "sorte": "texte", "texte": texte }),
        Contenu::Binaire(octets) => json!({
            "sorte": "binaire",
            "base64": base64::engine::general_purpose::STANDARD.encode(octets),
        }),
        Contenu::Gros { taille, texte } => {
            let jeton = s
                .origine()
                .jeton_fichiers(&projet, &carte, appareil.map(|Extension(a)| a));
            json!({
                "sorte": "url",
                "url": adresse_fichier(&jeton, &chemin),
                "taille": taille,
                "texte": texte,
            })
        }
    }))
}

/// `GET …/fichiers/url?chemin=` : `binome.fichiers.url`, l'adresse d'un
/// fichier pour `<img>`, `<video>` ou une bibliothèque qui charge elle-même.
pub(crate) async fn url(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    appareil: Option<Extension<Associe>>,
    Query(q): Query<DemandeChemin>,
) -> Result<Json<Value>, Refus> {
    let (_, chemin, _) = fichier_lu(&s, &projet, &carte, &q.chemin)?;
    let jeton = s
        .origine()
        .jeton_fichiers(&projet, &carte, appareil.map(|Extension(a)| a));
    Ok(Json(json!({ "url": adresse_fichier(&jeton, &chemin) })))
}

#[derive(Deserialize)]
pub(crate) struct DemandeMotif {
    #[serde(default)]
    motif: String,
}

/// `GET …/fichiers/lister?motif=` : les fichiers qui suivent le motif et le
/// manifeste, avec leur taille.
pub(crate) async fn lister(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Query(q): Query<DemandeMotif>,
) -> Result<Json<Value>, Refus> {
    let (room, c) = salle_et_carte(&s, &projet, &carte)?;
    lister_de(&room, &c, q).map(Json)
}

pub(crate) fn lister_de(room: &Room, c: &Carte, q: DemandeMotif) -> Result<Value, Refus> {
    let motif = Motif::lire(&q.motif).map_err(invalide)?;
    let racines = room.racines_carte(c).map_err(statut)?;
    let liste: Vec<Value> = racines
        .lister(&motif, &|ch| c.manifeste.peut_lire_fichier(ch))
        .into_iter()
        .map(|(ch, taille)| json!({ "chemin": ch.texte(), "taille": taille }))
        .collect();
    Ok(json!({ "fichiers": liste }))
}

/// `GET …/fichiers/proposer?motif=` : les fichiers que l'humain peut donner à
/// un paramètre de la carte, avant que son manifeste ne les lise. La route est
/// à l'interface : le pont n'y mène pas.
pub(crate) async fn proposer(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Query(q): Query<DemandeMotif>,
) -> Result<Json<Value>, Refus> {
    let (room, c) = salle_et_carte(&s, &projet, &carte)?;
    let motif = Motif::lire(&q.motif).map_err(invalide)?;
    let racines = room.racines_carte(&c).map_err(statut)?;
    let liste: Vec<String> = racines
        .lister(&motif, &|_| true)
        .into_iter()
        .map(|(ch, _)| ch.texte())
        .collect();
    Ok(Json(json!({ "fichiers": liste })))
}

/// `GET …/fichiers/motif?motif=` : un motif vérifié et son expression
/// régulière, pour que la carte filtre elle-même ses changements
/// (`binome.fichiers.surChangement`).
pub(crate) async fn motif(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Query(q): Query<DemandeMotif>,
) -> Result<Json<Value>, Refus> {
    salle_et_carte(&s, &projet, &carte)?;
    let m = Motif::lire(&q.motif).map_err(invalide)?;
    Ok(Json(
        json!({ "motif": m.texte(), "expression": m.expression() }),
    ))
}

#[derive(Deserialize)]
pub(crate) struct Ecriture {
    #[serde(default)]
    chemin: String,
    texte: Option<String>,
    base64: Option<String>,
}

/// `POST …/fichiers/ecrire { chemin, texte | base64 }` :
/// `binome.fichiers.ecrire`. Le chemin doit suivre `manifeste.fichiersEcrits`
/// et son dossier être en écriture ; l'humain approuve (« Écriture d'une
/// carte », au nom de l'agent créateur), sauf un fichier qu'il lui a confié.
pub(crate) async fn ecrire(
    State(s): State<AppState>,
    Path((projet, carte)): Path<(String, String)>,
    Json(e): Json<Ecriture>,
) -> Result<StatusCode, Refus> {
    let (room, c) = salle_et_carte(&s, &projet, &carte)?;
    ecrire_de(&room, &c, e).await
}

pub(crate) async fn ecrire_de(room: &Room, c: &Carte, e: Ecriture) -> Result<StatusCode, Refus> {
    let chemin = Chemin::lire(&e.chemin).map_err(invalide)?;
    if room.chat().is_archived() {
        return Err(Refus(
            StatusCode::FORBIDDEN,
            dire(ARCHIVED_TOOL_TEXT).into(),
        ));
    }
    if !c.manifeste.peut_ecrire_fichier(&chemin) {
        return Err(Refus(
            StatusCode::FORBIDDEN,
            tr!(
                "La carte n'a pas le droit d'écrire « {} » : ajoute un motif à manifeste.fichiersEcrits.",
                chemin.texte()
            ),
        ));
    }
    let octets = match (e.texte, e.base64) {
        (Some(t), _) => t.into_bytes(),
        (None, Some(b)) => base64::engine::general_purpose::STANDARD
            .decode(b.trim())
            .map_err(|_| invalide(tr!("« base64 » n'est pas du base64 valide.")))?,
        (None, None) => {
            return Err(invalide(tr!(
                "Donne « texte » (un texte) ou « base64 » (des octets)."
            )));
        }
    };
    if octets.len() > MAX_ECRITURE {
        return Err(Refus(
            StatusCode::PAYLOAD_TOO_LARGE,
            tr!("Un fichier écrit par une carte fait 64 Mio au plus.").into(),
        ));
    }
    let racines = room.racines_carte(c).map_err(statut)?;
    racines.verifier_ecriture(&chemin).map_err(statut)?;
    let titre = tr!(
        "La carte « {} » veut écrire le fichier {}",
        c.element.text.trim(),
        chemin.texte()
    );
    // Un fichier que l'humain a choisi pour elle, tant que son code est celui du
    // modèle qu'il a posé : c'est déjà son accord.
    let confie = c.confies.contains(&chemin.texte())
        && room.read(|doc| binome_core::modeles::intacte(doc, c).is_some());
    if !confie {
        let agent = Instance::principale(c.createur.as_deref().unwrap_or_default());
        room.chat()
            .approve(&agent, ApprovalKind::Card, &titre)
            .await
            .map_err(|t| Refus(StatusCode::FORBIDDEN, t))?;
    }
    let cible = racines.chemin_ecriture(&chemin).map_err(statut)?;
    tokio::fs::write(&cible, octets).await.map_err(|e| {
        Refus(
            StatusCode::INTERNAL_SERVER_ERROR,
            tr!("Écriture impossible : {e}."),
        )
    })?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(crate) struct DemandeDepot {
    nom: Option<String>,
    canevas: Option<String>,
    x: Option<f64>,
    y: Option<f64>,
}

/// `POST /api/projects/{id}/fichiers/deposer?nom=&canevas=&x=&y=` : le corps
/// est le fichier. Il est copié dans le dossier des fichiers déposés
/// (réglage `dropFolder`), sous un nom libre ; avec `canevas`, une carte qui
/// le montre y est posée. L'original n'est jamais déplacé : le navigateur ne
/// donne qu'une copie de son contenu.
pub(crate) async fn deposer(
    State(s): State<AppState>,
    Path(projet): Path<String>,
    Query(q): Query<DemandeDepot>,
    corps: Body,
) -> Result<Json<Value>, Refus> {
    let nom = q
        .nom
        .filter(|n| !n.trim().is_empty())
        .ok_or_else(|| invalide(tr!("« nom » manquant.")))?;
    let room = s.room(&projet)?;
    if room.chat().is_archived() {
        return Err(Refus(
            StatusCode::FORBIDDEN,
            tr!("Le projet est archivé : rien n'y est déposé.").into(),
        ));
    }
    if let Some(canevas) = &q.canevas
        && room.read(|doc| ops::canvas_name(doc, canevas)).is_err()
    {
        return Err(Refus(
            StatusCode::NOT_FOUND,
            tr!("Canevas introuvable : « {canevas} »."),
        ));
    }
    let dossier = room.chat().effective_project().map_or_else(
        || binome_store::settings::DEFAULT_DROP_FOLDER.to_string(),
        |e| e.drop_folder,
    );
    let racines = room.racines_de(None).map_err(statut)?;
    let chemin = copier_depot(
        &racines,
        &dossier,
        &nom,
        corps.into_data_stream(),
        MAX_DEPOT,
    )
    .await
    .map_err(|e| match e {
        Depot::TropGros(_) => Refus(StatusCode::PAYLOAD_TOO_LARGE, e.texte()),
        Depot::Erreur(_) => Refus(StatusCode::BAD_REQUEST, e.texte()),
    })?;
    let mut id = None;
    if let Some(canevas) = q.canevas {
        let nom = chemin
            .relatif
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_string();
        let humain = crate::acteur::humain();
        let erreur = |e: String| Refus(StatusCode::INTERNAL_SERVER_ERROR, e);
        let copie = modele_de(&chemin).map_err(erreur)?;
        let (largeur, hauteur) = copie.taille();
        let place = (q.x.unwrap_or(0.0), q.y.unwrap_or(0.0), largeur, hauteur);
        let cree = room
            .edit(&humain, tr!("fichier déposé"), |doc| {
                modeles::creer_carte(doc, &canevas, place, &nom, &copie, None)
            })
            .map_err(|e| erreur(e.to_string()))?;
        id = Some(cree);
    }
    Ok(Json(json!({ "chemin": chemin.texte(), "carte": id })))
}

/// Le modèle qui montre un fichier déposé, d'après son extension.
const MODELES_DE_FICHIERS: [(&str, &[&str]); 5] = [
    ("tableau", &[".csv", ".tsv"]),
    ("diagramme", &[".mmd", ".mermaid"]),
    ("vue-2d", &[".dxf"]),
    ("electronique", &[".kicad_sch", ".kicad_pcb"]),
    (
        "vue-3d",
        &[
            ".step", ".stp", ".stl", ".3mf", ".obj", ".glb", ".gltf", ".ply", ".iges", ".igs",
            ".brep", ".brp",
        ],
    ),
];

/// Le modèle livré qui montre un fichier mieux que la carte Fichier.
fn modele_a_lui(nom: &str) -> Option<&'static str> {
    let minuscules = nom.to_lowercase();
    let (id, _) = MODELES_DE_FICHIERS
        .iter()
        .find(|(_, ext)| ext.iter().any(|e| minuscules.ends_with(e)))?;
    Some(id)
}

/// Le modèle que la carte Fichier propose à sa place ; une table et un
/// diagramme se montrent aussi chez elle.
pub(crate) fn modele_de_vue(nom: &str) -> Option<&'static str> {
    modele_a_lui(nom).filter(|id| !["tableau", "diagramme"].contains(id))
}

/// Un modèle livré avec Binome, réglé sur ces paramètres.
pub(crate) fn copie_livree(id: &str, parametres: Value) -> Result<modeles::Copie<'static>, String> {
    static MODELES: std::sync::OnceLock<Vec<(Niveau, Modele)>> = std::sync::OnceLock::new();
    let livres = MODELES.get_or_init(|| {
        let m = modeles::livres().iter().cloned();
        m.map(|m| (Niveau::Livre, m)).collect()
    });
    let modele = livres.iter().find(|(_, m)| m.id == id);
    let modele = modele.ok_or_else(|| tr!("Modèle introuvable : « {id} »."))?;
    modeles::composer(
        modele,
        parametres.as_object().unwrap_or(&Default::default()),
    )
}

/// La carte d'un fichier déposé : celle de son modèle, sinon la carte Fichier.
fn modele_de(chemin: &Chemin) -> Result<modeles::Copie<'static>, String> {
    let texte = chemin.texte();
    match modele_a_lui(&texte) {
        Some(id) => copie_livree(id, json!({ "fichier": texte })),
        None => copie_livree("fichier", json!({ "chemin": texte })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_encodes_each_name() {
        let c = Chemin::lire("meca/pièce 1.step").unwrap();
        assert_eq!(
            adresse_fichier("j", &c),
            "/f/j/projet/meca/pi%C3%A8ce%201.step"
        );
        let d = Chemin::lire("/dossiers/Mes docs/a~b-c_d.md").unwrap();
        assert_eq!(
            adresse_fichier("j", &d),
            "/f/j/dossiers/Mes%20docs/a~b-c_d.md"
        );
        assert_eq!(encoder("AZaz09-._~/?#%"), "AZaz09-._~%2F%3F%23%25");
    }

    #[test]
    fn a_dropped_file_has_its_model_or_the_file_card() {
        let copie = |c: &str| modele_de(&Chemin::lire(c).unwrap()).unwrap();
        let table = copie("a.CSV");
        assert!(!table.manifeste.fichier);
        assert_eq!(table.valeurs["fichier"], "a.CSV");
        let texte = copie("/dossiers/Docs/a.md");
        assert!(texte.manifeste.fichier);
        assert_eq!(texte.valeurs["chemin"], "/dossiers/Docs/a.md");
        // Ce que la carte Fichier montre elle-même n'est pas renvoyé ailleurs.
        assert_eq!(modele_de_vue("a.STEP"), Some("vue-3d"));
        assert_eq!(modele_de_vue("a.dxf"), Some("vue-2d"));
        assert_eq!(modele_de_vue("a.kicad_pcb"), Some("electronique"));
        for soi in ["a.csv", "a.mmd", "a.md", "step"] {
            assert_eq!(modele_de_vue(soi), None, "{soi}");
        }
        assert!(copie_livree("inconnu", json!({})).is_err());
    }

    #[test]
    fn the_limits_are_those_of_the_docs() {
        assert_eq!(SEUIL_MESSAGE, 1_048_576, "1 Mio");
        assert_eq!(MAX_ECRITURE, 67_108_864, "64 Mio");
        assert_eq!(MAX_DEPOT, 2_147_483_648, "2 Gio");
    }

    /// Une salle sur un dossier temporaire, sans agent.
    fn salle(dir: &std::path::Path) -> std::sync::Arc<Room> {
        let store = binome_store::Store::open(dir).unwrap();
        let projet = store.create_project("Projet").unwrap();
        let agents = binome_agents::Agents::with_search(dir, binome_agents::Search::default());
        let mcp = std::sync::Arc::new(crate::mcp::McpLauncher::new("jeton"));
        let coffre = std::sync::Arc::new(crate::coffre::Coffre::new(std::sync::Arc::new(
            binome_store::coffre::TrousseauMemoire::default(),
        )));
        let modeles = binome_voix::gestionnaire::Manager::new(Vec::new(), dir.to_path_buf());
        let sens = std::sync::Arc::new(crate::connaissances::sens::MoteurSens::new(modeles));
        let maitres = crate::maitre::maitres(&store);
        Room::load(&store, &projet.id, &agents, mcp, coffre, maitres, sens).unwrap()
    }

    #[test]
    fn the_disk_is_watched_from_the_first_card_that_reads_files() {
        let dir = tempfile::tempdir().unwrap();
        let room = salle(dir.path());
        let surveillee = || room.liens.surveillance.lock().unwrap().is_some();
        // Pas de carte à fichiers : aucun fil de surveillance.
        assert!(!surveillee());
        let humain = crate::acteur::humain();
        let lit = json!({ "fichiers": ["notes/a.txt"] });
        let manifeste = cartes::Manifest::lire(&lit).unwrap();
        room.edit(&humain, "carte", |doc| {
            cartes::creer(
                doc,
                binome_core::schema::ROOT_CANVAS,
                (0.0, 0.0, 100.0, 100.0),
                "a.txt",
                &Default::default(),
                &manifeste,
                None,
            )
        })
        .unwrap();
        room.regler_fichiers();
        assert!(surveillee());
    }

    #[test]
    fn a_text_is_known_by_its_beginning_in_any_language() {
        let modele = "File not found: “\0”.";
        assert!(commence_comme("File not found: “a”.", modele));
        assert!(!commence_comme("“a” leads outside", modele));
        assert!(!commence_comme("File not found", modele));
        assert!(!commence_comme("a", "sans nom"));
    }

    #[test]
    fn an_error_tells_its_status() {
        assert_eq!(
            statut("Fichier introuvable : « a ».".into()).0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(statut("« a » mène hors…".into()).0, StatusCode::FORBIDDEN);
    }
}
