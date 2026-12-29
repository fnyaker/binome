//! Créer et retoucher des images (docs/images.md) : par des calculs exacts
//! (crate `binome-images`), par un script dans un conteneur, ou par un modèle
//! d'images. Ce qui dure est un travail : il continue page fermée, et rien ne
//! s'écrit une fois qu'il est arrêté.

pub(crate) mod api;
mod fichiers;
pub(crate) mod outils;
mod script;
mod service;

use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use binome_core::protocol::ServerMsg;
use binome_core::{Actor, cartes, modeles, ops};
use binome_images::{Cadre, Format, Lue, Operation, Zone};
use binome_langue::tr;
use binome_store::modeles_image::ModeleImage;
use serde::Serialize;
use serde_json::json;
use tokio::sync::watch;

use self::fichiers::{Cible, Source, invalide, refus};
use self::script::Langage;
use self::service::{Demande, Depart, Forme, Service};
use crate::AppState;
use crate::chat::Instance;
use crate::code::Echec;
use crate::room::{ENGINE_CONN, Room};

/// Au plus autant de travaux retenus, et en cours à la fois.
const RETENUS: usize = 20;
const EN_COURS: usize = 4;
/// Une consigne, au plus.
const MAX_DESCRIPTION: usize = 10_000;
/// Une image entière part réduite à ce côté.
const COTE_ENVOI: u32 = 2048;
const QUALITE: u8 = 90;
/// Une image lue pour un aperçu reste autant en mémoire après le dernier.
const GARDE: Duration = Duration::from_secs(60);

/// Ce qu'un travail fait.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Quoi {
    Creer,
    Modifier,
    Script,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Etat {
    EnCours,
    Fini,
    Erreur,
}

/// Un travail, tel que l'interface le voit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Travail {
    pub(crate) id: String,
    carte: Option<String>,
    quoi: Quoi,
    texte: String,
    etape: String,
    depuis: String,
    pub(crate) etat: Etat,
    pub(crate) chemin: Option<String>,
    pub(crate) raison: Option<String>,
}

struct Suivi {
    travail: Travail,
    /// L'agent qui l'a demandé ; `None` : l'humain.
    agent: Option<Instance>,
    arret: Option<tokio::task::AbortHandle>,
    change: watch::Sender<()>,
}

/// La dernière image lue pour un aperçu : un curseur en demande vingt.
struct Gardee {
    cle: (String, String),
    image: Arc<Lue>,
    servie: Instant,
}

/// Les retouches d'un projet ouvert.
#[derive(Default)]
pub(crate) struct Retouches {
    travaux: Mutex<Vec<Suivi>>,
    /// Pris pour écrire le résultat d'un travail, et pour l'arrêter.
    ecriture: Mutex<()>,
    gardee: Mutex<Option<Gardee>>,
}

fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Qui demande : l'humain, ou un agent dans un de ses fils, qui a son dossier.
#[derive(Clone)]
pub(crate) struct Qui {
    acteur: Actor,
    /// `None` : l'humain.
    instance: Option<Instance>,
}

impl Qui {
    fn humain(acteur: Actor) -> Self {
        Self {
            acteur,
            instance: None,
        }
    }
}

impl std::ops::Deref for Qui {
    type Target = Actor;

    fn deref(&self) -> &Actor {
        &self.acteur
    }
}

/// Ce qu'on sait d'un travail avant de le lancer.
struct Nouveau {
    qui: Qui,
    carte: Option<String>,
    quoi: Quoi,
    texte: String,
    etape: &'static str,
}

fn annoncer(room: &Room, t: &Travail) {
    let travail = serde_json::to_value(t).unwrap_or_default();
    room.broadcast_json(ENGINE_CONN, &ServerMsg::ImageTravail { travail });
}

impl Retouches {
    fn travaux(&self) -> MutexGuard<'_, Vec<Suivi>> {
        verrou(&self.travaux)
    }

    /// Le plus récent d'abord.
    fn liste(&self) -> Vec<Travail> {
        let l = self.travaux();
        l.iter().rev().map(|s| s.travail.clone()).collect()
    }

    /// Le travail d'un agent, et de quoi savoir quand il change.
    fn suivre(&self, id: &str, agent: &Instance) -> Option<(Travail, watch::Receiver<()>)> {
        let l = self.travaux();
        let s = l
            .iter()
            .find(|s| s.travail.id == id && s.agent.as_ref() == Some(agent))?;
        Some((s.travail.clone(), s.change.subscribe()))
    }

    /// Change un travail encore là, et le dit.
    fn changer(&self, room: &Room, id: &str, f: impl FnOnce(&mut Travail)) {
        let t = {
            let mut l = self.travaux();
            let Some(s) = l.iter_mut().find(|s| s.travail.id == id) else {
                return;
            };
            f(&mut s.travail);
            s.change.send_replace(());
            s.travail.clone()
        };
        annoncer(room, &t);
    }

    /// Arrête un travail en cours, ou oublie un travail fini. Au retour, plus
    /// rien ne s'écrira.
    fn arreter(&self, room: &Room, id: &str, raison: &str) {
        let _seul = verrou(&self.ecriture);
        let retire = {
            let mut l = self.travaux();
            let i = l.iter().position(|s| s.travail.id == id);
            i.map(|i| l.remove(i))
        };
        let Some(mut s) = retire else {
            return;
        };
        if let Some(a) = s.arret.take() {
            a.abort();
        }
        if s.travail.etat == Etat::EnCours {
            s.travail.etat = Etat::Erreur;
            s.travail.raison = Some(raison.into());
            annoncer(room, &s.travail);
        }
    }

    /// Arrête tout ce qui est en cours.
    pub(crate) fn arreter_tout(&self, room: &Room, raison: &str) {
        let en_cours: Vec<String> = self
            .travaux()
            .iter()
            .filter(|s| s.travail.etat == Etat::EnCours)
            .map(|s| s.travail.id.clone())
            .collect();
        for id in en_cours {
            self.arreter(room, &id, raison);
        }
    }

    /// Lance un travail : `faire` rend l'image et où l'écrire.
    fn lancer<F>(
        &self,
        room: &Arc<Room>,
        n: Nouveau,
        faire: impl FnOnce(String) -> F,
    ) -> Result<Travail, Echec>
    where
        F: Future<Output = Result<(Vec<u8>, Cible), String>> + Send + 'static,
    {
        let travail = Travail {
            id: binome_core::new_id(),
            carte: n.carte,
            quoi: n.quoi,
            texte: n.texte,
            etape: n.etape.into(),
            depuis: time::OffsetDateTime::now_utc()
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_default(),
            etat: Etat::EnCours,
            chemin: None,
            raison: None,
        };
        {
            let mut l = self.travaux();
            let actifs = l.iter().filter(|s| s.travail.etat == Etat::EnCours).count();
            if actifs >= EN_COURS {
                return Err(refus(
                    StatusCode::CONFLICT,
                    tr!(
                        "{EN_COURS} images sont déjà en cours : attends qu'une finisse, ou arrêtes-en une."
                    ),
                ));
            }
            if l.len() >= RETENUS
                && let Some(i) = l.iter().position(|s| s.travail.etat != Etat::EnCours)
            {
                l.remove(i);
            }
            l.push(Suivi {
                travail: travail.clone(),
                agent: n.qui.instance.clone(),
                arret: None,
                change: watch::Sender::new(()),
            });
        }
        annoncer(room, &travail);
        let (id, tache) = (travail.id.clone(), faire(travail.id.clone()));
        let (salle, qui) = (Arc::clone(room), n.qui);
        let lancee = tokio::spawn(async move {
            let fait = tache.await;
            let fin = tokio::task::spawn_blocking(move || {
                salle.retouches.finir(&salle, &id, &qui, fait);
            });
            let _ = fin.await;
        });
        let mut l = self.travaux();
        if let Some(s) = l.iter_mut().find(|s| s.travail.id == travail.id) {
            s.arret = Some(lancee.abort_handle());
        }
        Ok(travail)
    }

    /// Écrit le résultat, s'il est encore attendu, et passe la carte dessus.
    fn finir(&self, room: &Room, id: &str, qui: &Qui, fait: Result<(Vec<u8>, Cible), String>) {
        let _seul = verrou(&self.ecriture);
        let carte = {
            let l = self.travaux();
            match l.iter().find(|s| s.travail.id == id) {
                Some(s) if !room.is_closed() => s.travail.carte.clone(),
                _ => return,
            }
        };
        let ecrit = fait.and_then(|(octets, cible)| {
            fichiers::ecrire(room, qui, &cible, &octets).map_err(|e| e.texte())
        });
        if let (Ok((chemin, _)), Some(carte)) = (&ecrit, &carte) {
            passer(room, qui, carte, chemin);
        }
        self.changer(room, id, |t| match ecrit {
            Ok((chemin, _)) => {
                (t.etat, t.chemin) = (Etat::Fini, Some(chemin));
            }
            Err(raison) => {
                (t.etat, t.raison) = (Etat::Erreur, Some(room.chat().masquer(&raison)));
            }
        });
    }

    /// L'image d'un fichier, relue seulement s'il a changé.
    fn image(&self, s: Source) -> Result<Arc<Lue>, Echec> {
        let cle = (s.chemin, s.empreinte);
        if let Some(g) = verrou(&self.gardee).as_mut()
            && g.cle == cle
        {
            g.servie = Instant::now();
            return Ok(Arc::clone(&g.image));
        }
        let image = Arc::new(binome_images::lire(&s.octets).map_err(invalide)?);
        *verrou(&self.gardee) = Some(Gardee {
            cle,
            image: Arc::clone(&image),
            servie: Instant::now(),
        });
        Ok(image)
    }

    /// Rend la mémoire de l'image des aperçus, si aucun n'a été demandé
    /// depuis `duree`.
    fn oublier_vieille(&self, duree: Duration) {
        let mut g = verrou(&self.gardee);
        if g.as_ref().is_some_and(|g| g.servie.elapsed() >= duree) {
            *g = None;
        }
    }
}

/// Cette carte, si c'en est une où retoucher.
fn carte_image(room: &Room, id: &str) -> Result<(), Echec> {
    match room.read(|doc| cartes::lire(doc, id)) {
        Ok(c) if c.manifeste.image => Ok(()),
        Ok(_) => Err(invalide(tr!("La carte {id} n'est pas une carte Image."))),
        Err(_) => Err(refus(
            StatusCode::NOT_FOUND,
            tr!("Carte introuvable : « {id} »."),
        )),
    }
}

/// Le titre d'une carte suit son image, sauf si on lui en a donné un.
fn titre_suivant(titre: &str, avant: &str, apres: &str) -> Option<String> {
    let nom = |c: &str| c.rsplit('/').next().unwrap_or_default().to_string();
    let titre = titre.trim();
    let libre = titre.is_empty() || titre == "Image" || (!avant.is_empty() && titre == nom(avant));
    (libre && titre != nom(apres)).then(|| nom(apres))
}

/// La carte passe sur cette image ; la précédente reste à comparer, et la pile
/// en cours, qui était faite pour elle, s'en va.
fn passer(room: &Room, qui: &Qui, carte: &str, chemin: &str) {
    let fait = room.edit(qui, tr!("image changée"), |doc| {
        let mut valeurs = modeles::valeurs(doc, carte);
        let avant = valeurs.insert("chemin".into(), json!(chemin));
        let avant = avant.as_ref().and_then(|v| v.as_str()).unwrap_or_default();
        let titre = cartes::lire(doc, carte)?.element.text;
        if let Some(t) = titre_suivant(&titre, avant, chemin) {
            ops::set_element_text(doc, carte, &t)?;
        }
        if avant != chemin {
            let avant = json!(avant);
            let garde = Some(&avant).filter(|a| *a != "");
            cartes::ecrire_etat(doc, carte, "avant", garde)?;
        }
        cartes::ecrire_etat(doc, carte, "operations", None)?;
        cartes::ecrire_valeur(doc, carte, "parametres", Some(&json!(valeurs)))
    });
    if let Err(e) = fait {
        // La carte a été supprimée pendant le travail : l'image est écrite.
        tracing::debug!("carte Image non mise à jour : {e:#}");
    }
}

/// Une image retouchée, écrite.
pub(crate) struct Ecrite {
    pub(crate) chemin: String,
    pub(crate) empreinte: String,
    pub(crate) taille: (u32, u32),
}

/// Applique la pile à une image et l'écrit.
fn enregistrer(
    room: &Room,
    qui: &Qui,
    chemin: &str,
    pile: &[Operation],
    qualite: u8,
    cible: impl FnOnce(&Source) -> Cible,
) -> Result<Ecrite, Echec> {
    let source = fichiers::lire(room, qui, chemin)?;
    let cible = cible(&source);
    fichiers::verifier(room, qui, &cible)?;
    let format = Format::de(cible.nom(), qualite).map_err(invalide)?;
    let lue = binome_images::lire(&source.octets).map_err(invalide)?;
    let faite = binome_images::appliquer(lue.image, pile).map_err(invalide)?;
    let octets = binome_images::ecrire(&faite, lue.profil.as_deref(), format).map_err(invalide)?;
    let (chemin, empreinte) = fichiers::ecrire(room, qui, &cible, &octets)?;
    Ok(Ecrite {
        chemin,
        empreinte,
        taille: faite.dimensions(),
    })
}

/// Ce qu'un serveur ou un script a rendu, vérifié et remis au format voulu.
fn remettre(octets: &[u8], nom: &str) -> Result<Vec<u8>, String> {
    let format = Format::de(nom, QUALITE)?;
    let lue = binome_images::lire(octets)?;
    binome_images::ecrire(&lue.image, lue.profil.as_deref(), format)
}

/// Lance `f` hors de l'exécuteur, pour un travail.
async fn calcul<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let fait = tokio::task::spawn_blocking(f).await;
    fait.unwrap_or_else(|e| Err(tr!("Le moteur a rencontré une erreur : {e}.")))
}

/// Une consigne, remise au propre.
fn consigne(texte: &str) -> Result<String, Echec> {
    let net = texte.trim();
    match net.chars().count() {
        0 => Err(invalide(tr!("Décris l'image, ou ce qu'il faut changer."))),
        n if n > MAX_DESCRIPTION => Err(invalide(tr!(
            "Description trop longue : {MAX_DESCRIPTION} caractères au plus."
        ))),
        _ => Ok(net.into()),
    }
}

/// Le nom d'une image neuve : `images/<premiers mots>.png`.
fn nom_neuf(description: &str) -> String {
    let mots = modeles::identifiant(description);
    let mots: Vec<&str> = mots.split('-').take(6).collect();
    let nom = mots.join("-");
    let nom = if nom.is_empty() { "image" } else { &nom };
    format!("images/{nom}.png")
}

/// Le modèle demandé (son id ou son nom), le premier réglé sinon, et sa clé.
async fn choisir(s: &AppState, voulu: Option<&str>) -> Result<(ModeleImage, Service), Echec> {
    let modeles = s
        .store()
        .settings()
        .map_err(|e| invalide(tr!("Réglages illisibles : {e}.")))?
        .image_models;
    let voulu = voulu.map(str::trim).filter(|v| !v.is_empty());
    let m = match voulu {
        None => modeles.first(),
        Some(v) => modeles.iter().find(|m| m.id == v || m.nom == v),
    };
    let Some(m) = m else {
        return Err(refus(
            StatusCode::NOT_FOUND,
            match voulu {
                Some(v) if !modeles.is_empty() => {
                    let noms: Vec<&str> = modeles.iter().map(|m| m.nom.as_str()).collect();
                    tr!(
                        "Pas de modèle d'images « {v} ». Il y a : {}.",
                        noms.join(", ")
                    )
                }
                _ => tr!("Aucun modèle d'images n'est réglé : Réglages, « Images et captures ».")
                    .into(),
            },
        ));
    };
    let cle = match s.coffre().valeur(m.cle()).await {
        Ok(cle) => cle,
        // Un modèle de ce PC n'a presque jamais de clé : pas besoin du trousseau.
        Err(_) if m.est_local() => None,
        Err(e) => return Err(refus(StatusCode::SERVICE_UNAVAILABLE, e)),
    };
    Ok((m.clone(), Service::nouveau(m.clone(), cle)))
}

/// Une image à créer.
pub(crate) struct Creation {
    pub(crate) description: String,
    pub(crate) forme: Forme,
    pub(crate) transparent: bool,
    /// Vide : d'après la description.
    pub(crate) vers: String,
    pub(crate) carte: Option<String>,
}

fn creer(room: &Arc<Room>, qui: Qui, service: Service, c: Creation) -> Result<Travail, Echec> {
    let description = consigne(&c.description)?;
    if let Some(id) = &c.carte {
        carte_image(room, id)?;
    }
    let cible = match c.vers.trim() {
        "" => Cible::Libre(nom_neuf(&description)),
        v => Cible::Neuf(v.into()),
    };
    fichiers::verifier(room, &qui, &cible)?;
    let nouveau = Nouveau {
        qui,
        carte: c.carte,
        quoi: Quoi::Creer,
        texte: description.clone(),
        etape: tr!("Le modèle dessine…"),
    };
    room.retouches.lancer(room, nouveau, |_| async move {
        let demande = Demande {
            description,
            forme: c.forme,
            transparent: c.transparent,
            depart: None,
        };
        let rendu = service.dessiner(demande).await?;
        calcul(move || Ok((remettre(&rendu, cible.nom())?, cible))).await
    })
}

/// Une image à redessiner.
pub(crate) struct Modification {
    pub(crate) chemin: String,
    pub(crate) description: String,
    pub(crate) zone: Option<Zone>,
    /// Vide : un nom libre à côté.
    pub(crate) vers: String,
    pub(crate) carte: Option<String>,
}

/// Où écrire le résultat d'un modèle ou d'un script. Seul un agent peut nommer
/// l'image elle-même : il la remplace.
fn cible_de(source: &Source, vers: &str, qui: &Qui) -> Cible {
    let memes = |a: &str, b: &str| {
        let net = |c: &str| binome_core::fichiers::Chemin::lire(c).ok();
        net(a).is_some() && net(a) == net(b)
    };
    match vers.trim() {
        "" => Cible::Libre(fichiers::voisin_png(&source.chemin)),
        v if qui.instance.is_some() && memes(v, &source.chemin) => {
            Cible::Remplacer(source.chemin.clone(), source.empreinte.clone())
        }
        v => Cible::Neuf(v.into()),
    }
}

fn png(image: &binome_images::RgbaImage) -> Result<Vec<u8>, String> {
    binome_images::ecrire(image, None, Format::Png)
}

/// Lit, vérifie et décode : ce qui rate se dit tout de suite.
async fn preparer(
    room: &Arc<Room>,
    qui: &Qui,
    chemin: &str,
    vers: &str,
    carte: Option<&str>,
) -> Result<(Lue, Cible), Echec> {
    if let Some(id) = carte {
        carte_image(room, id)?;
    }
    let (room, qui) = (Arc::clone(room), qui.clone());
    let (chemin, vers) = (chemin.to_string(), vers.to_string());
    let lu = tokio::task::spawn_blocking(move || {
        let source = fichiers::lire(&room, &qui, &chemin)?;
        let cible = cible_de(&source, &vers, &qui);
        fichiers::verifier(&room, &qui, &cible)?;
        let lue = binome_images::lire(&source.octets).map_err(invalide)?;
        Ok((lue, cible))
    });
    lu.await.unwrap_or_else(|e| {
        Err(refus(
            StatusCode::INTERNAL_SERVER_ERROR,
            tr!("Le moteur a rencontré une erreur : {e}."),
        ))
    })
}

async fn modifier(
    room: &Arc<Room>,
    qui: Qui,
    service: Service,
    m: Modification,
) -> Result<Travail, Echec> {
    let description = consigne(&m.description)?;
    let carte = m.carte.as_deref();
    let (lue, cible) = preparer(room, &qui, &m.chemin, &m.vers, carte).await?;
    let nouveau = Nouveau {
        qui,
        carte: m.carte,
        quoi: Quoi::Modifier,
        texte: description.clone(),
        etape: tr!("Le modèle dessine…"),
    };
    room.retouches.lancer(room, nouveau, |_| async move {
        let cadre = m.zone.map(|z| Cadre::autour(&lue.image, z));
        let (lue, depart, forme) = calcul(move || {
            Ok(match cadre {
                None => {
                    let petite = binome_images::reduire(&lue.image, COTE_ENVOI);
                    let forme = Forme::de(lue.image.dimensions());
                    let depart = Depart {
                        png: png(&petite)?,
                        zone: None,
                    };
                    (lue, depart, forme)
                }
                Some(c) => {
                    let depart = Depart {
                        png: png(&c.extraire(&lue.image))?,
                        zone: Some((c.zone(), png(&c.masque())?)),
                    };
                    (lue, depart, Forme::Carre)
                }
            })
        })
        .await?;
        let demande = Demande {
            description,
            forme,
            transparent: false,
            depart: Some(depart),
        };
        let rendu = service.dessiner(demande).await?;
        calcul(move || {
            let Some(cadre) = cadre else {
                return Ok((remettre(&rendu, cible.nom())?, cible));
            };
            let format = Format::de(cible.nom(), QUALITE)?;
            let rendu = binome_images::lire(&rendu)?;
            let faite = cadre.recoller(&lue.image, &rendu.image);
            let octets = binome_images::ecrire(&faite, lue.profil.as_deref(), format)?;
            Ok((octets, cible))
        })
        .await
    })
}

/// Un script à lancer sur une image.
pub(crate) struct Scripte {
    pub(crate) chemin: String,
    pub(crate) langage: Langage,
    pub(crate) script: String,
    pub(crate) vers: String,
    pub(crate) carte: Option<String>,
}

async fn scripter(room: &Arc<Room>, qui: Qui, d: Scripte) -> Result<Travail, Echec> {
    script::verifier(&d.script).map_err(invalide)?;
    let lieu = script::lieu(room).map_err(|e| refus(StatusCode::CONFLICT, e))?;
    let carte = d.carte.as_deref();
    let (lue, cible) = preparer(room, &qui, &d.chemin, &d.vers, carte).await?;
    let nouveau = Nouveau {
        qui,
        carte: d.carte,
        quoi: Quoi::Script,
        texte: d.script.clone(),
        etape: tr!("Le script se prépare…"),
    };
    let salle = Arc::clone(room);
    let places = room.chat().places();
    room.retouches.lancer(room, nouveau, |id| async move {
        let entree = move || binome_images::ecrire(&lue.image, lue.profil.as_deref(), Format::Png);
        let entree = calcul(entree).await?;
        let extension = cible
            .nom()
            .rsplit('.')
            .next()
            .unwrap_or("png")
            .to_lowercase();
        let etape = |texte: &str| {
            let etape = texte.to_string();
            salle.retouches.changer(&salle, &id, |t| t.etape = etape);
        };
        let quoi = (d.langage, d.script);
        let rendu = script::lancer(lieu, places, entree, quoi, extension, etape).await?;
        calcul(move || Ok((remettre(&rendu, cible.nom())?, cible))).await
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_image_is_named_after_its_first_words() {
        assert_eq!(nom_neuf("Un phare rouge"), "images/un-phare-rouge.png");
        assert_eq!(
            nom_neuf("Un très grand phare, rouge et blanc, la nuit"),
            "images/un-tres-grand-phare-rouge-et.png"
        );
        assert_eq!(nom_neuf("灯台"), "images/image.png");
    }

    #[test]
    fn the_title_follows_the_image_unless_it_was_chosen() {
        let t = |a, b, c| titre_suivant(a, b, c);
        assert_eq!(t("Image", "", "a/b.png").as_deref(), Some("b.png"));
        assert_eq!(t("", "", "b.png").as_deref(), Some("b.png"));
        assert_eq!(t("a.png", "x/a.png", "b.png").as_deref(), Some("b.png"));
        assert_eq!(t("Affiche", "x/a.png", "b.png"), None);
        assert_eq!(t("b.png", "x/b.png", "y/b.png"), None);
    }

    #[test]
    fn a_description_is_bounded() {
        assert_eq!(consigne(" a ").unwrap(), "a");
        assert!(consigne(" ").is_err());
        assert!(consigne(&"é".repeat(10_000)).is_ok());
        assert!(consigne(&"é".repeat(10_001)).is_err());
    }

    fn salle(d: &std::path::Path) -> Arc<Room> {
        let store = binome_store::Store::open(d).unwrap();
        let id = store.create_project("Images").unwrap().id;
        let recherche = binome_agents::Search::default();
        let agents = binome_agents::Agents::with_search(d, recherche);
        let etat = crate::AppState::with_agents(store, "jeton", agents);
        etat.room(&id).unwrap()
    }

    /// Lui écrit sans passer par les fichiers de l'humain, fermés à part.
    fn agent() -> Qui {
        let acteur = json!({ "id": "a", "name": "Ada", "kind": "agent" });
        Qui {
            acteur: serde_json::from_value(acteur).unwrap(),
            instance: Some(Instance::principale("a")),
        }
    }

    #[tokio::test]
    async fn nothing_is_written_once_the_project_is_closed() {
        let d = tempfile::tempdir().unwrap();
        let salle = salle(d.path());
        let travail = d.path().join(&salle.id).join("espace-agents");
        let lancer = || {
            let n = Nouveau {
                qui: agent(),
                carte: None,
                quoi: Quoi::Creer,
                texte: "x".into(),
                etape: "",
            };
            let jamais = |_| std::future::pending::<Result<(Vec<u8>, Cible), String>>();
            salle.retouches.lancer(&salle, n, jamais).ok().unwrap().id
        };
        let finir = |id: &str, nom: &str| {
            let fait = Ok((b"png".to_vec(), Cible::Neuf(nom.into())));
            salle.retouches.finir(&salle, id, &agent(), fait);
            travail.join(nom).exists()
        };
        assert!(finir(&lancer(), "avant.png"));
        salle.close("fini");
        // Demandé juste avant la fermeture, arrivé juste après.
        assert!(!finir(&lancer(), "apres.png"));
    }

    #[tokio::test]
    async fn the_image_of_a_file_is_read_once_until_it_changes() {
        let r = Retouches::default();
        let image = |chemin: &str, empreinte: &str| {
            let blanche = binome_images::RgbaImage::new(1, 1);
            let octets = binome_images::ecrire(&blanche, None, Format::Png).unwrap();
            let s = Source {
                chemin: chemin.into(),
                empreinte: empreinte.into(),
                octets,
            };
            r.image(s).ok().unwrap()
        };
        let lue = image("a.png", "1");
        assert!(Arc::ptr_eq(&lue, &image("a.png", "1")));
        r.oublier_vieille(Duration::from_secs(60));
        assert!(Arc::ptr_eq(&lue, &image("a.png", "1")));
        assert!(!Arc::ptr_eq(&lue, &image("b.png", "1")));
        let lue = image("a.png", "1");
        let changee = image("a.png", "2");
        assert!(!Arc::ptr_eq(&lue, &changee));
        r.oublier_vieille(Duration::ZERO);
        assert!(!Arc::ptr_eq(&changee, &image("a.png", "2")));
    }
}
