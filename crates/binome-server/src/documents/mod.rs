//! Les documents de bureau de la carte Fichier (docs/fichier.md § 5) : un
//! docx, un pptx… se montre en PDF, converti une fois par contenu. L'image où
//! LibreOffice tourne ne se construit qu'à la demande de l'humain.

mod apercus;
pub(crate) mod api;
mod convertir;

use std::collections::HashMap;
use std::fs::File;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::http::StatusCode;
use binome_agents::container;
use binome_core::protocol::ServerMsg;
use binome_langue::tr;
use serde::Serialize;

use self::convertir::Lieu;
use crate::code::contenu::{Contenu, Corps, Voulu, Vue};
use crate::code::{Code, Echec};
use crate::room::{ENGINE_CONN, Room};

/// Un document plus gros ne se convertit pas.
const MAX_DOCUMENT: u64 = 50 * 1024 * 1024;
/// Au plus autant d'échecs et d'empreintes retenus.
const RETENUS: usize = 100;

/// Où en est un document, pour l'interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Etat {
    etat: &'static str,
    raison: Option<String>,
}

const PRET: &str = "pret";
const A_PREPARER: &str = "a-preparer";
const PREPARATION: &str = "preparation";
const CONVERSION: &str = "conversion";
const ERREUR: &str = "erreur";

impl Etat {
    fn de(etat: &'static str) -> Etat {
        Etat { etat, raison: None }
    }

    fn erreur(raison: impl Into<String>) -> Etat {
        Etat {
            etat: ERREUR,
            raison: Some(raison.into()),
        }
    }
}

/// Un travail en cours et qui l'attend, ou la raison de son échec.
#[derive(Debug)]
enum Travail<A> {
    EnCours(Vec<A>),
    Echec(String),
}

impl<A: PartialEq> Travail<A> {
    /// Son état, `a` l'attendant désormais.
    fn attendre(&mut self, a: &A, etat: &'static str) -> Etat
    where
        A: Clone,
    {
        match self {
            Travail::EnCours(qui) => {
                if !qui.contains(a) {
                    qui.push(a.clone());
                }
                Etat::de(etat)
            }
            Travail::Echec(r) => Etat::erreur(r.clone()),
        }
    }
}

/// Par chemin et par ce qu'en dit le disque.
type Empreintes = HashMap<(String, String), String>;

#[derive(Default)]
struct Suivi {
    /// La construction de l'image.
    preparation: Option<Travail<Voulu>>,
    /// Les conversions, par contenu ; qui les attend : des chemins.
    conversions: HashMap<String, Travail<String>>,
    /// L'empreinte du contenu des gros fichiers, d'après ce qu'en dit le
    /// disque : un PDF se lit en beaucoup de requêtes.
    empreintes: Empreintes,
}

/// Les conversions d'un projet ouvert.
#[derive(Default)]
pub(crate) struct Documents {
    suivi: Mutex<Suivi>,
    /// Une conversion à la fois.
    tour: tokio::sync::Mutex<()>,
}

impl Documents {
    fn suivi(&self) -> MutexGuard<'_, Suivi> {
        self.suivi.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Un document trouvé, prêt à convertir.
struct Document {
    contenu: Contenu,
    extension: String,
    /// Le nom de son PDF : la même extension et le même contenu.
    cle: String,
}

fn refus(statut: StatusCode, texte: impl Into<String>) -> Echec {
    Echec::Refus(statut, texte.into())
}

fn cle(empreinte: &str, extension: &str) -> String {
    format!("{empreinte}-{extension}")
}

fn trouver(room: &Room, code: &Code, v: &Voulu) -> Result<Document, Echec> {
    let contenu = code.contenu(v)?;
    if contenu.vue() != Vue::Document {
        return Err(refus(
            StatusCode::BAD_REQUEST,
            tr!("« {} » n'est pas un document de bureau.", contenu.chemin),
        ));
    }
    if contenu.taille > MAX_DOCUMENT {
        return Err(refus(
            StatusCode::PAYLOAD_TOO_LARGE,
            tr!("Ce document est trop gros pour se convertir : 50 Mio au plus."),
        ));
    }
    let extension = contenu.nom().rsplit('.').next().unwrap_or_default();
    let extension = extension.to_lowercase();
    let empreinte = match contenu.corps {
        Corps::Octets(_) => contenu.empreinte.clone(),
        Corps::Fichier(_) => {
            let ici = (contenu.chemin.clone(), contenu.empreinte.clone());
            let connue = room.documents.suivi().empreintes.get(&ici).cloned();
            match connue {
                Some(e) => e,
                None => {
                    let e = convertir::empreinte(&contenu.corps, None)?;
                    retenir(&mut room.documents.suivi().empreintes, ici, &e);
                    e
                }
            }
        }
    };
    Ok(Document {
        cle: cle(&empreinte, &extension),
        extension,
        contenu,
    })
}

/// Retient l'empreinte d'un gros fichier ; plein, on repart de rien.
fn retenir(empreintes: &mut Empreintes, de: (String, String), empreinte: &str) {
    if empreintes.len() >= RETENUS {
        empreintes.clear();
    }
    empreintes.insert(de, empreinte.to_string());
}

/// Le document demandé, et son PDF s'il est gardé.
async fn chercher(room: &Arc<Room>, v: &Voulu) -> Result<(Document, Option<File>), Echec> {
    let (room, v) = (Arc::clone(room), v.clone());
    let lu = tokio::task::spawn_blocking(move || {
        let d = trouver(&room, room.chat().code(), &v)?;
        let dossier = room.chat().dossier_apercus().map_err(panne)?;
        let pdf = apercus::ouvrir(&dossier, &d.cle);
        Ok((d, pdf))
    });
    lu.await.unwrap_or_else(|e| Err(panne(e)))
}

fn panne(e: impl std::fmt::Display) -> Echec {
    refus(StatusCode::INTERNAL_SERVER_ERROR, format!("{e}"))
}

fn annoncer(room: &Room, chemin: &str, etat: &Etat) {
    room.broadcast_json(
        ENGINE_CONN,
        &ServerMsg::Document {
            chemin: chemin.into(),
            etat: etat.etat.into(),
            raison: etat.raison.clone(),
        },
    );
}

/// Où convertir, ou ce qui l'empêche pour l'instant.
async fn lieu(room: &Room) -> Result<Lieu, Etat> {
    // La même règle que Git : un seul agent en conteneur suffit, le document
    // peut venir de lui. Sans moteur de conteneurs, jamais de repli sur le PC.
    match room.chat().conteneur_git().map_err(Etat::erreur)? {
        None => room.chat().soffice().map(Lieu::Pc).ok_or_else(|| {
            Etat::erreur(tr!("LibreOffice n'est pas installé sur ce PC : installe-le, ou choisis un moteur de conteneurs dans les Réglages, puis réessaie."))
        }),
        Some(mut c) => {
            let image = container::documents_image(&c.moteur).await;
            c.image = image
                .map_err(Etat::erreur)?
                .ok_or_else(|| Etat::de(A_PREPARER))?;
            Ok(Lieu::Conteneur(Box::new(c)))
        }
    }
}

type Reponse = Pin<Box<dyn Future<Output = Result<Etat, Echec>> + Send>>;

/// Où en est le PDF d'un document ; lance sa conversion si rien ne l'empêche.
/// `insister` : l'humain le demande, on construit l'image et on retente ce
/// qui a échoué.
pub(crate) fn demander(room: Arc<Room>, v: Voulu, insister: bool) -> Reponse {
    Box::pin(async move {
        let (d, pdf) = chercher(&room, &v).await?;
        if pdf.is_some() {
            return Ok(Etat::de(PRET));
        }
        if let Some(e) = en_cours(&room, &d, &v, insister) {
            return Ok(e);
        }
        match lieu(&room).await {
            Ok(l) => Ok(lancer(&room, d, l)),
            Err(e) if e.etat == A_PREPARER && insister => Ok(preparer(&room, v, &d.contenu.chemin)),
            Err(e) => Ok(e),
        }
    })
}

/// Ce qui se fait déjà pour ce document, ou a échoué.
fn en_cours(room: &Room, d: &Document, v: &Voulu, insister: bool) -> Option<Etat> {
    let mut suivi = room.documents.suivi();
    if insister {
        suivi
            .conversions
            .retain(|c, t| *c != d.cle || matches!(t, Travail::EnCours(_)));
        if matches!(suivi.preparation, Some(Travail::Echec(_))) {
            suivi.preparation = None;
        }
    }
    if let Some(t) = suivi.conversions.get_mut(&d.cle) {
        return Some(t.attendre(&d.contenu.chemin, CONVERSION));
    }
    let preparation = suivi.preparation.as_mut()?;
    Some(preparation.attendre(v, PREPARATION))
}

/// Construit l'image, puis reprend chaque document qui l'attendait.
fn preparer(room: &Arc<Room>, v: Voulu, chemin: &str) -> Etat {
    let moteur = match room.chat().conteneur_git() {
        Ok(Some(c)) => c.moteur,
        Ok(None) => return Etat::de(A_PREPARER),
        Err(e) => return Etat::erreur(e),
    };
    {
        let mut suivi = room.documents.suivi();
        if let Some(t) = &mut suivi.preparation {
            return t.attendre(&v, PREPARATION);
        }
        suivi.preparation = Some(Travail::EnCours(vec![v]));
    }
    let faible = room.me.clone();
    tokio::spawn(async move {
        let faite = container::ensure_documents_image(&moteur).await;
        let Some(room) = faible.upgrade() else {
            return;
        };
        let echec = faite.err();
        let fini = std::mem::replace(
            &mut room.documents.suivi().preparation,
            echec.map(Travail::Echec),
        );
        let Some(Travail::EnCours(attendent)) = fini else {
            return;
        };
        for v in attendent {
            let chemin = v.chemin.clone();
            // Un document disparu entre-temps n'attend plus rien.
            if let Ok(e) = demander(Arc::clone(&room), v, false).await {
                annoncer(&room, &propre(&chemin), &e);
            }
        }
    });
    let e = Etat::de(PREPARATION);
    annoncer(room, chemin, &e);
    e
}

/// Un chemin tel que les autres réponses l'écrivent.
fn propre(chemin: &str) -> String {
    binome_core::fichiers::Chemin::lire(chemin).map_or_else(|_| chemin.into(), |c| c.texte())
}

fn lancer(room: &Arc<Room>, d: Document, lieu: Lieu) -> Etat {
    let chemin = d.contenu.chemin.clone();
    let e = Etat::de(CONVERSION);
    {
        let mut suivi = room.documents.suivi();
        if let Some(t) = suivi.conversions.get_mut(&d.cle) {
            return t.attendre(&chemin, CONVERSION);
        }
        if suivi.conversions.len() >= RETENUS {
            suivi
                .conversions
                .retain(|_, t| matches!(t, Travail::EnCours(_)));
        }
        let attend = Travail::EnCours(vec![chemin.clone()]);
        suivi.conversions.insert(d.cle.clone(), attend);
    }
    annoncer(room, &chemin, &e);
    let room = Arc::clone(room);
    tokio::spawn(async move {
        let fait = faire(&room, &d, &lieu).await;
        let etat = match &fait {
            Ok(()) => Etat::de(PRET),
            Err(raison) => Etat::erreur(raison.clone()),
        };
        let fini = {
            let mut suivi = room.documents.suivi();
            match fait {
                Ok(()) => suivi.conversions.remove(&d.cle),
                Err(raison) => suivi.conversions.insert(d.cle, Travail::Echec(raison)),
            }
        };
        if let Some(Travail::EnCours(attendent)) = fini {
            for chemin in &attendent {
                annoncer(&room, chemin, &etat);
            }
            // Son texte se lit maintenant.
            room.connaissances.fichiers(Some(attendent));
        }
    });
    e
}

/// Convertit un document, à son tour, et garde son PDF.
async fn faire(room: &Arc<Room>, d: &Document, lieu: &Lieu) -> Result<(), String> {
    let _seul = room.documents.tour.lock().await;
    if room.is_closed() {
        return Err(tr!("Le projet est fermé.").into());
    }
    let rate = |e: std::io::Error| tr!("Conversion impossible : {e}.");
    let (copie, lue) = convertir::copier(&d.contenu.corps, &d.extension).map_err(rate)?;
    let pdf = convertir::convertir(&copie, lieu, convertir::DELAI).await?;
    if room.is_closed() {
        return Err(tr!("Le projet est fermé.").into());
    }
    let dossier = room.chat().dossier_apercus()?;
    // Sous ce qui a vraiment été lu : le fichier a pu changer entre-temps.
    apercus::garder(&dossier, &cle(&lue, &d.extension), &pdf, apercus::PLACE).map_err(rate)
}

/// Le PDF d'un document déjà converti, pour l'index ; ne convertit rien.
pub(crate) fn converti(room: &Room, chemin: &str) -> Option<File> {
    let v = Voulu {
        chemin: chemin.into(),
        version: None,
        cote: Default::default(),
    };
    let d = trouver(room, room.chat().code(), &v).ok()?;
    apercus::ouvrir(&room.chat().dossier_apercus().ok()?, &d.cle)
}

/// Le PDF d'un document converti, à servir comme un fichier.
pub(crate) async fn pdf(room: &Arc<Room>, v: &Voulu) -> Result<Contenu, Echec> {
    let (d, pdf) = chercher(room, v).await?;
    let pdf = pdf.ok_or_else(|| {
        refus(
            StatusCode::NOT_FOUND,
            tr!("« {} » n'est pas encore converti.", d.contenu.chemin),
        )
    })?;
    let taille = pdf.metadata()?.len();
    let nom = d.contenu.nom();
    let nom = nom.rsplit_once('.').map_or(nom, |(debut, _)| debut);
    Ok(Contenu {
        chemin: format!("{nom}.pdf"),
        empreinte: d.cle,
        taille,
        modifie: d.contenu.modifie.clone(),
        ecriture: false,
        corps: Corps::Fichier(pdf),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hundred_prints_are_kept() {
        let mut m = Empreintes::new();
        for i in 0..100 {
            retenir(&mut m, (i.to_string(), "e".into()), "x");
            assert_eq!(m.len(), i + 1);
        }
        retenir(&mut m, ("de trop".into(), "e".into()), "y");
        assert_eq!(m.len(), 1);
        assert_eq!(m[&("de trop".to_string(), "e".to_string())], "y");
    }
}
