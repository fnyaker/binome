//! La conversation vocale continue (`docs/conversation-vocale.md`) : le micro
//! d'un client arrive par un WebSocket ; le moteur repère les phrases, les
//! transcrit, reconnaît la fin d'une demande, la fait condenser si un modèle
//! est choisi, puis l'envoie à l'agent ou la note dans la carte Idées.
//!
//! Son horloge est celle du son reçu : sans micro, rien ne part.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use axum::Extension;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::response::Response;
use binome_agents::LocalServer;
use binome_core::{Actor, ActorKind};
use binome_langue::tr;
use binome_store::heritage::Effective;
use binome_store::settings::{VoiceBusy, VoiceEngine, VoiceSensitivity};
use binome_voix::Prefs;
use binome_voix::audio::encoder_wav;
use binome_voix::conversation::{
    Action, CONSIGNE, Conversation, Etape, Mots, Reglages, echo, fidele, nettoyer,
};
use binome_voix::ecoute::{Ecoute, Entendu, Sensibilite};
use futures_util::SinkExt;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::acces::Associe;
use crate::room::Room;
use crate::security::refus_jeton;
use crate::{ApiError, AppState};

/// Au-delà, le texte exact part : la conversation n'attend pas un modèle lent.
const DELAI_CONDENSEUR: Duration = Duration::from_secs(5);

/// Ce que devient une demande.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Mode {
    /// Elle part à l'agent.
    Demander,
    /// Elle est notée dans la carte Idées, sans réveiller personne.
    Noter,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum DuClient {
    Bonjour {
        nom: String,
        id: String,
        canal: String,
        /// Fréquence du son envoyé (mono, 16 bits, petit-boutiste).
        frequence: u32,
        mode: Mode,
    },
    Mode {
        mode: Mode,
    },
    /// Envoie la demande sans attendre.
    Envoyer,
    /// Oublie la demande.
    Annuler,
    /// La page commence à lire cette phrase à voix haute ; sans phrase, elle
    /// se tait. Le micro peut l'entendre (docs/lecture.md).
    Lecture {
        texte: Option<String>,
    },
    /// Le micro se ferme : ce qui est dit part, puis la connexion s'arrête.
    Fin,
}

/// Le son de la page met ce temps, en ms, à s'éteindre dans le micro.
const TRAINE: u64 = 1000;

/// Ce que la page lit à voix haute pendant que le micro est ouvert.
#[derive(Default)]
struct Lecture {
    /// Les deux dernières phrases, et quand la lecture s'est tue.
    phrases: VecDeque<String>,
    tue: Option<u64>,
    /// Ce qui était lu quand l'humain, ou l'écho, a commencé à parler.
    au_debut: String,
    /// Le même, pour chaque phrase qui attend sa transcription.
    attendues: VecDeque<String>,
}

impl Lecture {
    fn dire(&mut self, texte: Option<String>, maintenant: u64) {
        match texte {
            None => self.tue = Some(maintenant),
            Some(t) => {
                self.tue = None;
                self.phrases.truncate(1);
                self.phrases.push_front(t);
            }
        }
    }

    fn debut(&mut self, maintenant: u64) {
        let finie = self.tue.is_some_and(|t| maintenant > t + TRAINE);
        self.au_debut = if finie {
            String::new()
        } else {
            let phrases: Vec<&str> = self.phrases.iter().rev().map(String::as_str).collect();
            phrases.join(" ")
        };
    }

    fn phrase(&mut self) {
        self.attendues.push_back(self.au_debut.clone());
    }

    /// La phrase transcrite n'est que la lecture, reprise par le micro.
    fn est_echo(&mut self, entendu: &str) -> bool {
        let lu = self.attendues.pop_front();
        lu.is_some_and(|lu| echo(&lu, entendu))
    }
}

pub(crate) async fn ouvrir(
    State(state): State<AppState>,
    Path(id): Path<String>,
    appareil: Option<Extension<Associe>>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let room = state.room(&id)?;
    let Some(coupee) = state.acces().coupure(appareil.map(|Extension(a)| a)) else {
        return Ok(refus_jeton());
    };
    Ok(ws
        .max_message_size(1024 * 1024)
        .on_upgrade(move |mut socket| async move {
            tokio::select! {
                () = coupee => {}
                r = session(&mut socket, &room, &state) => if let Err(texte) = r {
                    let _ = dire(&mut socket, json!({ "type": "erreur", "texte": texte })).await;
                }
            }
            let _ = socket.close().await;
        }))
}

async fn dire(socket: &mut WebSocket, v: Value) -> Result<(), String> {
    socket
        .send(Message::Text(v.to_string().into()))
        .await
        .map_err(|e| e.to_string())
}

/// Ce que les tâches de fond rendent.
enum Retour {
    Transcrite(Result<String, String>),
    Condensee(u64, Option<String>),
}

struct Session<'a> {
    room: &'a Arc<Room>,
    acteur: Actor,
    canal: String,
    mode: Mode,
    interrompre: bool,
    condenseur: Option<(LocalServer, String)>,
    ecoute: Ecoute,
    conversation: Conversation,
    lecture: Lecture,
    /// Quand la dernière transcription et le condensé sont arrivés.
    transcrite: u64,
    condensee: Option<u64>,
    /// Le micro se ferme.
    fin: bool,
    phrases: mpsc::UnboundedSender<Vec<i16>>,
    retours: mpsc::UnboundedSender<Retour>,
}

fn reglages(s: &AppState, e: &Effective, condenser: bool) -> Result<Reglages, String> {
    let mots = s.store().settings().map_err(|e| e.to_string())?.voice_words;
    Ok(Reglages {
        pause: e.voice_pause.into(),
        delai: e.voice_delay.into(),
        condenser,
        mots: Mots {
            arret: mots.stop,
            attente: mots.wait,
            annulation: mots.cancel,
        }
        .pour_la_langue(&e.voice_language),
    })
}

/// Le serveur local et le modèle de `<serveur>/<modèle>`.
async fn trouver_condenseur(s: &AppState, choix: &str) -> Option<(LocalServer, String)> {
    let (serveur, modele) = choix.split_once('/')?;
    let connus = s.agents().snapshot().await.local_servers;
    let serveur = connus.into_iter().find(|l| l.id == serveur)?;
    Some((serveur, modele.to_string()))
}

async fn session(socket: &mut WebSocket, room: &Arc<Room>, state: &AppState) -> Result<(), String> {
    let bonjour = tokio::time::timeout(Duration::from_secs(10), socket.recv()).await;
    let Ok(Some(Ok(Message::Text(t)))) = bonjour else {
        return Ok(());
    };
    let Ok(DuClient::Bonjour {
        nom,
        id,
        canal,
        frequence,
        mode,
    }) = serde_json::from_str(&t)
    else {
        return Err(tr!("Premier message inattendu.").into());
    };
    if !(8_000..=192_000).contains(&frequence) {
        return Err(tr!("Fréquence du micro inattendue : {frequence} Hz."));
    }
    let e = room
        .chat()
        .effective_project()
        .ok_or(tr!("Le projet n'est pas lisible."))?;
    if e.voice_engine != VoiceEngine::Binome {
        return Err(
            tr!("La conversation demande la transcription par Binome (Réglages, Voix).").into(),
        );
    }
    let prefs = Prefs {
        engine: e.voice_engine,
        model: e.voice_model.clone(),
        language: e.voice_language.clone(),
        auto_send: false,
        shortcut: String::new(),
        speech: e.speech,
        reply: e.voice_reply,
    };
    if binome_voix::choose(&state.voice().models(), &prefs.model).is_none() {
        return Err(binome_voix::VoiceError::NoModel.to_string());
    }
    let condenseur = trouver_condenseur(state, &e.voice_condenser).await;
    let (phrases, a_transcrire) = mpsc::unbounded_channel();
    let (retours, mut recus) = mpsc::unbounded_channel();
    transcrire_en_ordre(
        state.clone(),
        prefs,
        frequence,
        a_transcrire,
        retours.clone(),
    );
    let sensibilite = match e.voice_sensitivity {
        VoiceSensitivity::Low => Sensibilite::Faible,
        VoiceSensitivity::Normal => Sensibilite::Normale,
        VoiceSensitivity::High => Sensibilite::Forte,
    };
    let absent = !e.voice_condenser.is_empty() && condenseur.is_none();
    let mut s = Session {
        room,
        acteur: crate::ws::sanitize(Actor {
            id,
            name: nom,
            kind: ActorKind::Human,
        }),
        canal,
        mode,
        interrompre: e.voice_busy == VoiceBusy::Interrupt,
        conversation: Conversation::new(reglages(state, &e, condenseur.is_some())?),
        condenseur,
        ecoute: Ecoute::new(frequence, sensibilite),
        lecture: Lecture::default(),
        transcrite: 0,
        condensee: None,
        fin: false,
        phrases,
        retours,
    };
    dire(
        socket,
        json!({
            "type": "pret",
            "pause": e.voice_pause,
            "delai": e.voice_delay,
            "avis": absent.then(|| tr!(
                "Le condenseur « {} » ne répond pas : tes phrases partent telles quelles.",
                e.voice_condenser
            )),
        }),
    )
    .await?;
    let mut montre = s.etat();
    loop {
        let messages = tokio::select! {
            recu = socket.recv() => match recu {
                Some(Ok(m)) => match s.recevoir(m).await {
                    Some(messages) => messages,
                    None => return Ok(()),
                },
                _ => return Ok(()),
            },
            Some(r) = recus.recv() => s.retour(r).await,
        };
        for m in messages {
            dire(socket, m).await?;
        }
        let etat = s.etat();
        if etat != montre {
            dire(socket, etat.clone()).await?;
            montre = etat;
        }
        if s.fin && s.conversation.vide() {
            return dire(socket, json!({ "type": "fini" })).await;
        }
    }
}

/// Transcrit les phrases une à une, dans l'ordre où elles ont été dites.
fn transcrire_en_ordre(
    state: AppState,
    prefs: Prefs,
    frequence: u32,
    mut phrases: mpsc::UnboundedReceiver<Vec<i16>>,
    retours: mpsc::UnboundedSender<Retour>,
) {
    tokio::spawn(async move {
        while let Some(son) = phrases.recv().await {
            let r = state
                .voice()
                .transcribe(encoder_wav(frequence, &son), &prefs)
                .await;
            let r = r.map(|t| t.text).map_err(|e| e.to_string());
            if retours.send(Retour::Transcrite(r)).is_err() {
                return;
            }
        }
    });
}

impl Session<'_> {
    fn etat(&self) -> Value {
        let (etape, depart) = match self.conversation.etape() {
            Etape::Ecoute => ("ecoute", None),
            Etape::Retenue => ("retenue", None),
            Etape::Depart { depart } => ("depart", Some(depart)),
        };
        json!({
            "type": "etat",
            "parle": self.ecoute.parle(),
            "transcrit": self.conversation.transcrit(),
            "etape": etape,
            // Combien de temps il restait quand cette étape a commencé.
            "delai": depart.map(|_| self.conversation.delai()),
            "brut": self.conversation.brut(),
            "texte": self.conversation.texte(),
        })
    }

    /// `None` : la connexion est finie.
    async fn recevoir(&mut self, m: Message) -> Option<Vec<Value>> {
        match m {
            Message::Binary(b) if !self.fin => {
                let son: Vec<i16> = b
                    .as_chunks()
                    .0
                    .iter()
                    .map(|o| i16::from_le_bytes(*o))
                    .collect();
                for entendu in self.ecoute.recevoir(&son) {
                    self.entendre(entendu);
                }
                Some(self.avancer().await)
            }
            Message::Text(t) => match serde_json::from_str(&t).ok()? {
                DuClient::Bonjour { .. } => Some(vec![]),
                DuClient::Mode { mode } => {
                    self.mode = mode;
                    Some(vec![])
                }
                DuClient::Lecture { texte } => {
                    self.lecture.dire(texte, self.ecoute.maintenant());
                    Some(vec![])
                }
                DuClient::Annuler => {
                    self.conversation.oublier();
                    Some(vec![])
                }
                DuClient::Envoyer => {
                    let maintenant = self.ecoute.maintenant();
                    match self.conversation.envoyer(maintenant) {
                        Some(a) => Some(self.agir(a).await),
                        None => Some(vec![]),
                    }
                }
                DuClient::Fin => {
                    self.fin = true;
                    if let Some(entendu) = self.ecoute.finir() {
                        self.entendre(entendu);
                    }
                    Some(self.conclure().await)
                }
            },
            // Après un `Close`, il n'y a plus rien à lire : la boucle finit.
            _ => Some(vec![]),
        }
    }

    fn entendre(&mut self, entendu: Entendu) {
        match entendu {
            Entendu::Debut => {
                self.lecture.debut(self.ecoute.maintenant());
                self.conversation.debut();
            }
            Entendu::Phrase { son, fin } => {
                self.lecture.phrase();
                self.conversation.phrase(fin);
                // La tâche vit autant que cette session.
                let _ = self.phrases.send(son);
            }
        }
    }

    async fn retour(&mut self, r: Retour) -> Vec<Value> {
        let maintenant = self.ecoute.maintenant();
        let mut messages = Vec::new();
        match r {
            Retour::Transcrite(r) => {
                self.transcrite = maintenant;
                let entendu = r.as_deref().unwrap_or_default();
                let r = if self.lecture.est_echo(entendu) {
                    messages.push(json!({ "type": "avis", "texte":
                        tr!("Le micro a entendu la lecture, pas toi : rien n'est parti. Un casque l'évite.")
                    }));
                    // Comme un bruit : la conversation l'oublie.
                    Ok(String::new())
                } else {
                    r
                };
                match r {
                    Ok(texte) => {
                        if let Some(a) = self.conversation.transcrite(&texte) {
                            messages.extend(self.agir(a).await);
                        }
                    }
                    Err(e) if self.conversation.echouee() => {
                        messages.push(json!({ "type": "avis", "texte": tr!(
                            "Une phrase n'a pas pu être transcrite ({e}) : redis-la, ou envoie la demande sans elle."
                        ) }));
                    }
                    Err(_) => {}
                }
            }
            Retour::Condensee(demande, texte) => {
                self.condensee = Some(maintenant);
                self.conversation.condensee(demande, texte);
            }
        }
        messages.extend(self.conclure().await);
        messages
    }

    /// Le micro fermé, l'heure n'avance plus : ce qui est transcrit part,
    /// sauf s'il y manque une phrase.
    async fn conclure(&mut self) -> Vec<Value> {
        let c = &self.conversation;
        if !self.fin || c.incomplete() {
            return vec![];
        }
        match self.conversation.envoyer(self.ecoute.maintenant()) {
            Some(a) => self.agir(a).await,
            None => vec![],
        }
    }

    async fn avancer(&mut self) -> Vec<Value> {
        match self.conversation.tic(self.ecoute.maintenant()) {
            Some(a) => self.agir(a).await,
            None => vec![],
        }
    }

    async fn agir(&mut self, a: Action) -> Vec<Value> {
        match a {
            Action::Arreter => {
                self.room.chat().stop(None, None).await;
                vec![json!({ "type": "arret" })]
            }
            Action::Condenser { demande, brut } => {
                self.condensee = None;
                if let Some((serveur, modele)) = self.condenseur.clone() {
                    let retours = self.retours.clone();
                    tokio::spawn(async move {
                        let texte = condenser(&serveur, &modele, &brut).await;
                        let _ = retours.send(Retour::Condensee(demande, texte));
                    });
                }
                vec![]
            }
            Action::Envoyer {
                texte,
                brut,
                fin,
                finie,
            } => {
                let maintenant = self.ecoute.maintenant();
                let depuis = |t: u64| t.saturating_sub(fin);
                let etapes = json!({
                    "transcrite": depuis(self.transcrite),
                    "finie": depuis(finie),
                    "condensee": self.condensee.take().map(depuis),
                    "envoyee": depuis(maintenant),
                });
                match self.livrer(&texte, &brut).await {
                    Ok(message) => vec![json!({
                        "type": if self.mode == Mode::Noter { "notee" } else { "envoyee" },
                        "message": message,
                        "texte": texte,
                        "etapes": etapes,
                    })],
                    Err(e) => vec![json!({ "type": "avis", "texte": e })],
                }
            }
        }
    }

    async fn livrer(&self, texte: &str, brut: &str) -> Result<String, String> {
        if self.mode == Mode::Noter {
            return crate::modeles::noter_idee(self.room, &self.acteur, texte, brut);
        }
        self.room
            .chat()
            .dire(&self.acteur, &self.canal, texte, brut, self.interrompre)
            .await
            .ok_or_else(|| tr!("Message non envoyé, le canal n'existe plus : « {texte} »"))
    }
}

/// `None` : pas de réponse, ou une réponse qui change la demande.
async fn condenser(serveur: &LocalServer, modele: &str, brut: &str) -> Option<String> {
    let demande = format!("<dictee>{brut}</dictee>");
    let reponse = tokio::time::timeout(
        DELAI_CONDENSEUR,
        binome_agents::local::demander(serveur, modele, binome_langue::dire(CONSIGNE), &demande),
    )
    .await;
    match reponse {
        Ok(Ok(r)) => Some(nettoyer(&r)).filter(|c| fidele(brut, c)),
        Ok(Err(e)) => {
            tracing::warn!("condenseur : {e}");
            None
        }
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_echo_se_reconnait_a_ce_qui_etait_lu_quand_il_a_commence() {
        let mut l = Lecture::default();
        let entendre = |l: &mut Lecture, quand: u64, texte: &str| {
            l.debut(quand);
            l.phrase();
            l.est_echo(texte)
        };
        assert!(!entendre(&mut l, 0, "un deux trois"));
        l.dire(Some("un deux trois".into()), 0);
        l.dire(Some("quatre cinq six".into()), 10);
        // La phrase d'avant sonne encore, pas celle d'avant elle.
        assert!(entendre(&mut l, 20, "trois quatre cinq"));
        l.dire(Some("sept huit neuf".into()), 30);
        assert!(!entendre(&mut l, 40, "un deux trois"));
        assert!(entendre(&mut l, 40, "sept huit neuf"));
        // Elle se tait : l'écho traîne une seconde, puis c'est l'humain.
        l.dire(None, 100);
        assert!(entendre(&mut l, 100 + TRAINE, "sept huit neuf"));
        assert!(!entendre(&mut l, 101 + TRAINE, "sept huit neuf"));
        // Chaque phrase garde ce qui était lu à son début.
        l.dire(Some("dix onze douze".into()), 5000);
        l.debut(5000);
        l.phrase();
        l.dire(None, 5001);
        l.debut(9000);
        l.phrase();
        assert!(l.est_echo("dix onze douze"));
        assert!(!l.est_echo("dix onze douze"));
    }
}
