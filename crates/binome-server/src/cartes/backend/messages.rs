//! `carte.sock` (voir `docs/back-end.md` § 3) : un objet JSON par ligne, dans
//! les deux sens. Le back-end a les opérations du pont, et les mêmes droits que
//! la page de sa carte : ceux du manifeste.

use std::collections::VecDeque;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use binome_core::cartes::{self, Carte};
use binome_core::{fichiers::Chemin, ops};
use binome_langue::tr;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::sync::{Semaphore, mpsc};

use super::{Etat, Phase, Vivant, vie};
use crate::cartes::api::{self, Refus};
use crate::cartes::{Erreur, acteur, fichiers};
use crate::fichiers::{Contenu, lire_contenu};
use crate::room::Room;

/// Un message, retour à la ligne compris.
const MESSAGE_MAX: u64 = 1_048_576;
/// Ce qui attend d'être lu par le back-end.
const ENVOIS_MAX: usize = 256;
/// Les opérations longues d'un back-end, en même temps.
const LONGUES_MAX: usize = 32;
/// Comme la page d'une carte ; le bus a sa propre limite.
const PAR_SECONDE: usize = 50;
/// L'état partagé, comme pour la page.
const CLE_MAX: usize = 200;
const VALEUR_MAX: usize = 65_536;
/// Un fichier plus gros se lit par le dossier du projet.
const FICHIER_MAX: usize = 524_288;

/// Les opérations d'une seconde.
#[derive(Default)]
struct Debit(VecDeque<Instant>);

impl Debit {
    fn permis(&mut self, t: Instant) -> bool {
        let vieux = |d: &Instant| t.saturating_duration_since(*d) >= Duration::from_secs(1);
        while self.0.front().is_some_and(vieux) {
            self.0.pop_front();
        }
        let permis = self.0.len() < PAR_SECONDE;
        if permis {
            self.0.push_back(t);
        }
        permis
    }
}

/// Parle avec le back-end jusqu'à ce qu'il se déconnecte.
pub(super) async fn parler(room: &Weak<Room>, v: &Arc<Vivant>, flux: UnixStream) {
    let Some(depart) = room.upgrade().and_then(|r| vie::depart(&r, &v.carte)) else {
        return;
    };
    let (lire, mut ecrire) = flux.into_split();
    let (envoi, mut a_ecrire) = mpsc::channel::<String>(ENVOIS_MAX);
    let _ = envoi.try_send(depart.to_string());
    v.lien.send_replace(Some(envoi.clone()));
    if let Some(room) = room.upgrade() {
        room.poser_etat(v, Etat::nouveau(Phase::Marche, ""));
    }
    let ecrivain = async {
        while let Some(ligne) = a_ecrire.recv().await {
            if ecrire.write_all((ligne + "\n").as_bytes()).await.is_err() {
                return;
            }
        }
    };
    tokio::select! {
        () = ecrivain => {}
        () = lecteur(room, v, BufReader::new(lire), &envoi) => {}
    }
}

async fn lecteur(
    room: &Weak<Room>,
    v: &Arc<Vivant>,
    mut lire: BufReader<tokio::net::unix::OwnedReadHalf>,
    envoi: &mpsc::Sender<String>,
) {
    let longues = Arc::new(Semaphore::new(LONGUES_MAX));
    let mut debit = Debit::default();
    let mut ligne = Vec::new();
    loop {
        ligne.clear();
        match (&mut lire)
            .take(MESSAGE_MAX)
            .read_until(b'\n', &mut ligne)
            .await
        {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let Some(room) = room.upgrade() else { return };
        if ligne.last() != Some(&b'\n') {
            let trop = tr!(
                "[Binome] Message de plus de 1 Mio : connexion fermée. Un gros contenu passe par un document ou un tunnel."
            );
            room.backends.noter(&v.carte, trop);
            return;
        }
        let Ok(m) = serde_json::from_slice::<Value>(&ligne) else {
            room.backends.noter(
                &v.carte,
                tr!("[Binome] Message illisible : du JSON est attendu."),
            );
            continue;
        };
        if m["signal"] == "erreur" {
            erreur(&room, v, &m["erreur"]);
            continue;
        }
        let Some(n) = m["n"].as_u64() else { continue };
        let Some(op) = m["op"].as_str() else {
            repondu(v, n, &m);
            continue;
        };
        v.servi();
        let (op, args) = (op.to_string(), m["args"].clone());
        let suivie = Demande {
            room,
            v: Arc::clone(v),
        };
        if !op.starts_with("bus.") && !debit.permis(Instant::now()) {
            let trop = tr!("Trop d'appels : {PAR_SECONDE} par seconde au plus.");
            let _ = envoi.send(reponse(n, Err(trop))).await;
        } else if est_longue(&op) {
            let (envoi, longues) = (envoi.clone(), Arc::clone(&longues));
            tokio::spawn(async move {
                let Ok(_place) = longues.acquire().await else {
                    return;
                };
                let r = suivie.longue(&op, args).await;
                let _ = envoi.send(reponse(n, r.map_err(|r| r.1))).await;
            });
        } else {
            // Dans l'ordre : deux écritures de suite ne se doublent pas.
            let r = suivie.courte(&op, args);
            // Vide, sauf s'il vient d'écouter un sujet de plus.
            let apres = suivie.questions();
            let _ = envoi.send(reponse(n, r.map_err(|r| r.1))).await;
            for e in apres {
                let _ = envoi.send(e).await;
            }
        }
    }
}

/// Ce qui attend l'humain, une autre carte ou un flux.
fn est_longue(op: &str) -> bool {
    [
        "bus.appeler",
        "canevas.modifier",
        "memoire.retenir",
        "fichiers.ecrire",
        "flux.lancer",
    ]
    .contains(&op)
}

fn reponse(n: u64, r: Result<Value, String>) -> String {
    let m = match r {
        Ok(valeur) => json!({ "n": n, "ok": true, "valeur": valeur }),
        Err(erreur) => json!({ "n": n, "ok": false, "erreur": erreur }),
    };
    m.to_string()
}

/// La réponse du back-end à un appel.
fn repondu(v: &Vivant, n: u64, m: &Value) {
    let attendu = v.appels.lock().unwrap().remove(&n);
    let Some(attendu) = attendu else { return };
    let _ = attendu.send(if m["ok"] == true {
        Ok(m["valeur"].clone())
    } else {
        Err(m["erreur"]
            .as_str()
            .unwrap_or(tr!("Erreur du back-end."))
            .into())
    });
}

/// Une erreur de son code, avec sa ligne : l'agent qui l'a écrit la reçoit.
fn erreur(room: &Room, v: &Vivant, e: &Value) {
    let Some((c, _)) = room.backend_de(&v.carte) else {
        return;
    };
    let masque = room.chat().masque();
    let texte = |cle: &str| e[cle].as_str().map(|t| masque.mask(t));
    let message = texte("message").unwrap_or_else(|| tr!("Erreur du back-end.").into());
    let ligne = e["ligne"].as_u64().and_then(|l| u32::try_from(l).ok());
    let pile = texte("pile");
    let erreur = Erreur::nouvelle(&message, Some("backend"), ligne, None, pile.as_deref());
    api::signaler(room, &v.carte, &c, erreur);
}

fn invalide(texte: impl Into<String>) -> Refus {
    Refus(StatusCode::BAD_REQUEST, texte.into())
}

fn lire_args<T: DeserializeOwned>(args: Value) -> Result<T, Refus> {
    serde_json::from_value(args).map_err(|e| invalide(tr!("Argument invalide : {e}.")))
}

struct Demande {
    room: Arc<Room>,
    v: Arc<Vivant>,
}

impl Demande {
    /// La carte telle qu'elle est maintenant : ses droits ont pu changer.
    fn carte(&self) -> Result<Carte, Refus> {
        let c = self.room.backend_de(&self.v.carte);
        c.map(|(c, _)| c)
            .ok_or_else(|| invalide(tr!("La carte n'est plus là.")))
    }

    fn courte(&self, op: &str, args: Value) -> Result<Value, Refus> {
        let (room, c) = (&self.room, self.carte()?);
        match op {
            "etat.ecrire" => self.ecrire_etat(&c, &args),
            "canevas.lire" => self.lire_element(&c, &args),
            "demander" => api::demander_de(room, &c, lire_args(args)?).map(|_| Value::Null),
            "bus.emettre" => api::emettre_de(room, &c, lire_args(args)?),
            "bus.repondre" => api::repondre_de(room, &c, lire_args(args)?),
            "bus.ecouter" => {
                let sujet = args["sujet"].as_str().unwrap_or_default().to_string();
                let lu = api::ecouter_de(room, &c, lire_args(args)?)?;
                self.v.abonnes.lock().unwrap().insert(sujet);
                Ok(lu["derniere"].clone())
            }
            "bus.historique" => {
                let q = json!({ "sujet": args["sujet"], "historique": args["nombre"] });
                Ok(api::ecouter_de(room, &c, lire_args(q)?)?["historique"].take())
            }
            "fichiers.lire" => self.lire_fichier(&c, &args),
            "fichiers.lister" => {
                Ok(fichiers::lister_de(room, &c, lire_args(args)?)?["fichiers"].take())
            }
            autre => Err(invalide(tr!(
                "Opération inconnue pour un back-end : « {autre} »."
            ))),
        }
    }

    async fn longue(&self, op: &str, args: Value) -> Result<Value, Refus> {
        let (room, c) = (&self.room, self.carte()?);
        match op {
            "bus.appeler" => api::appeler_de(room, &c, lire_args(args)?).await,
            "memoire.retenir" => api::retenir_de(room, &c, lire_args(args)?).await,
            "canevas.modifier" => {
                let m = json!({ "element": args["id"], "champs": args["champs"] });
                let fait = api::modifier_de(room, &c, lire_args(m)?).await;
                fait.map(|_| Value::Null)
            }
            "fichiers.ecrire" => {
                let fait = fichiers::ecrire_de(room, &c, lire_args(args)?).await;
                fait.map(|_| Value::Null)
            }
            _ => {
                let e = crate::flux::api::lancer_pour(room, &c, lire_args(args)?)?;
                e.attendre(None).await;
                let recit = e.recit();
                match recit.erreur {
                    None if recit.etat == crate::flux::execution::Etat::Reussie => Ok(e.sortie()),
                    erreur => Err(invalide(erreur.unwrap_or(tr!("Le flux a échoué.").into()))),
                }
            }
        }
    }

    /// Les questions posées pendant qu'il démarrait, pour ce qu'il écoute.
    fn questions(&self) -> Vec<String> {
        let abonnes = self.v.abonnes.lock().unwrap();
        let mut questions = self.v.questions.lock().unwrap();
        let siennes = questions.extract_if(.., |e| abonnes.contains(&e.sujet));
        siennes
            .map(|e| json!({ "evenement": "bus", "bus": e }).to_string())
            .collect()
    }

    fn ecrire_etat(&self, c: &Carte, args: &Value) -> Result<Value, Refus> {
        let cle = args["cle"].as_str().unwrap_or_default();
        if cle.is_empty() || cle.chars().count() > CLE_MAX {
            return Err(invalide(tr!(
                "La clé d'état doit faire de 1 à {CLE_MAX} caractères."
            )));
        }
        let valeur = &args["valeur"];
        if valeur.to_string().len() > VALEUR_MAX {
            return Err(invalide(tr!(
                "La valeur d'état dépasse 64 Kio une fois en JSON."
            )));
        }
        if self.room.fige() {
            return Err(invalide(tr!("Le projet est archivé ou en lecture seule.")));
        }
        let id = &c.element.id;
        let qui = acteur(id, &c.element.text);
        let ecrit = self.room.edit(&qui, tr!("état de la carte"), |doc| {
            cartes::ecrire_etat(doc, id, cle, Some(valeur))
        });
        ecrit
            .map(|()| Value::Null)
            .map_err(|e| invalide(e.to_string()))
    }

    fn lire_element(&self, c: &Carte, args: &Value) -> Result<Value, Refus> {
        let id = args["id"].as_str().unwrap_or_default();
        if !c.manifeste.peut_lire(id) {
            return Err(invalide(tr!(
                "La carte n'a pas le droit de lire « {id} » : ajoute-le à manifeste.lit."
            )));
        }
        let lu = self.room.read(|doc| {
            let e = ops::element_info(doc, id).ok()?;
            let mut lu = json!({
                "id": id, "sorte": e.kind, "texte": e.text,
                "x": e.x, "y": e.y, "largeur": e.w, "hauteur": e.h,
            });
            if let Ok(autre) = cartes::lire(doc, id) {
                lu["etat"] = json!(autre.etat);
            }
            Some(lu)
        });
        lu.ok_or_else(|| invalide(tr!("Élément introuvable : « {id} ».")))
    }

    fn lire_fichier(&self, c: &Carte, args: &Value) -> Result<Value, Refus> {
        let chemin = Chemin::lire(args["chemin"].as_str().unwrap_or_default()).map_err(invalide)?;
        let reel = fichiers::fichier_de(&self.room, c, &chemin)?;
        match lire_contenu(&reel, FICHIER_MAX as u64).map_err(invalide)? {
            Contenu::Texte(texte) => Ok(json!({ "sorte": "texte", "texte": texte })),
            Contenu::Binaire(octets) => {
                use base64::Engine as _;
                let base64 = base64::engine::general_purpose::STANDARD.encode(octets);
                Ok(json!({ "sorte": "binaire", "base64": base64 }))
            }
            Contenu::Gros { .. } => Err(invalide(tr!(
                "Fichier de plus de 512 Kio : demande « projet » dans manifeste.backend et lis-le dans /projet."
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifty_calls_a_second() {
        let mut d = Debit::default();
        let t = Instant::now();
        let permis = (0..60).filter(|_| d.permis(t)).count();
        assert_eq!(permis, PAR_SECONDE);
        assert!(!d.permis(t + Duration::from_millis(999)));
        assert!(d.permis(t + Duration::from_secs(1)));
    }

    #[tokio::test]
    async fn every_request_has_its_answer() {
        let (_d, room, id) = super::super::tests::banc(json!({ "langage": "python" }));
        let v = Vivant::nouveau(&id);
        let (mut lui, nous) = tokio::net::UnixStream::pair().unwrap();
        let (envoi, mut reponses) = mpsc::channel(9);
        let demandes = r#"{"signal":"erreur","erreur":{"message":"aïe"}}
{"n":7,"op":"etat.ecrire","args":{"cle":"a","valeur":1}}
{"n":8,"op":"tout.effacer"}
"#;
        lui.write_all(demandes.as_bytes()).await.unwrap();
        drop(lui);
        let (lire, _ecrire) = nous.into_split();
        let faible = Arc::downgrade(&room);
        let lu = lecteur(&faible, &v, BufReader::new(lire), &envoi);
        let finit = tokio::time::timeout(Duration::from_secs(10), lu).await;
        finit.expect("il a tout lu");
        drop(envoi);
        assert_eq!(
            reponses.recv().await.unwrap(),
            r#"{"n":7,"ok":true,"valeur":null}"#
        );
        let refus = reponses.recv().await.unwrap();
        assert!(refus.contains(r#""n":8,"ok":false"#), "{refus}");
        assert_eq!(reponses.recv().await, None);
    }

    #[test]
    fn answers_have_the_shape_of_the_bridge() {
        assert_eq!(
            reponse(3, Ok(json!([1]))),
            r#"{"n":3,"ok":true,"valeur":[1]}"#
        );
        assert_eq!(
            reponse(4, Err("non".into())),
            r#"{"erreur":"non","n":4,"ok":false}"#
        );
    }

    #[test]
    fn an_answer_goes_to_its_call_once() {
        let v = Vivant::nouveau("c");
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        v.appels.lock().unwrap().insert(1, tx);
        repondu(&v, 2, &json!({ "ok": true }));
        assert!(rx.try_recv().is_err());
        repondu(&v, 1, &json!({ "ok": true, "valeur": 5 }));
        assert_eq!(rx.try_recv().unwrap(), Ok(json!(5)));
        repondu(&v, 1, &json!({ "ok": true }));
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        v.appels.lock().unwrap().insert(2, tx);
        repondu(&v, 2, &json!({ "ok": false }));
        assert_eq!(rx.try_recv().unwrap(), Err("Erreur du back-end.".into()));
    }
}
