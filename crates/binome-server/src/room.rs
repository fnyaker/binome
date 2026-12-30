//! Une « salle » par projet ouvert : le document Loro de référence, les
//! acteurs connectés et la diffusion des changements.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use axum::extract::ws::Message;
use binome_agents::Agents;
use binome_core::loro::{ExportMode, IdSpan, LoroDoc, VersionVector};
use binome_core::protocol::{Frame, Peer, ServerMsg, Version};
use binome_core::{Actor, CoreError};
use binome_langue::{LANGUES, texte, tr, traduit_en};
use binome_maitre::gestion::Maitres;
use binome_store::{Journal, Store};
use tokio::sync::broadcast;

use crate::calme::Calme;
use crate::chat::Chat;
use crate::coffre::Coffre;
use crate::mcp::McpLauncher;

/// Identifiant d'une connexion WebSocket. `0` désigne le moteur lui-même.
pub type ConnId = u64;
pub const ENGINE_CONN: ConnId = 0;

/// Message diffusé dans une salle, avec la connexion qui l'a émis.
#[derive(Clone, Debug)]
pub struct Outgoing {
    pub from: ConnId,
    pub msg: Message,
}

pub struct Room {
    pub id: String,
    doc: Mutex<LoroDoc>,
    journal: Mutex<Journal>,
    peers: Mutex<HashMap<ConnId, Peer>>,
    tx: broadcast::Sender<Outgoing>,
    dirty: AtomicBool,
    /// Sérialise les sauvegardes : un `flush` qui trouve une sauvegarde en
    /// cours l'attend, au lieu de rendre la main avant qu'elle soit écrite.
    saving: Mutex<()>,
    /// Projet supprimé : plus de sauvegarde, les connexions se ferment.
    closed: AtomicBool,
    /// Projet plus récent que Binome : rien ne s'y écrit.
    lecture_seule: bool,
    chat: Chat,
    /// La salle elle-même, pour les minuteurs qui la rappellent.
    pub(crate) me: Weak<Room>,
    /// Les pairs Loro qu'a eus le moteur pour ce projet : leurs changements
    /// sont ceux des agents et du système, jamais de l'humain.
    pub(crate) engine_peers: Mutex<HashSet<u64>>,
    /// Les minuteurs du compteur et des observations (voir `docs/notifier.md`).
    pub(crate) calme: Calme,
    /// Pour chaque observation qui ouvre un fil, le dernier ouvert.
    pub(crate) ouverts: Mutex<HashMap<String, String>>,
    /// Les erreurs et les demandes des cartes (voir `docs/cartes.md`).
    pub(crate) cartes: crate::cartes::Suivi,
    /// Le bus d'événements des cartes : dernières valeurs, historique, débit.
    pub(crate) bus: Mutex<binome_core::bus::Bus>,
    /// Les questions entre cartes qui attendent leur réponse.
    pub(crate) questions: crate::bus::Questions,
    /// Les tunnels ouverts entre les cartes et leurs back-ends.
    pub(crate) tunnels: crate::cartes::tunnels::Tunnels,
    /// La surveillance des fichiers que lisent les cartes.
    pub(crate) liens: crate::cartes::fichiers::Liens,
    /// Les documents que les cartes sont en train de déposer.
    pub(crate) depots: crate::cartes::pieces::EnCours,
    /// Les captures d'écran qui attendent dans le compositeur.
    pub(crate) captures: crate::images::Captures,
    /// Les recettes lancées et l'aperçu (voir `docs/apercu.md`).
    pub(crate) atelier: crate::recettes::Atelier,
    /// Les modules Rust des cartes (voir `docs/rust.md`).
    pub(crate) rust: crate::rust::Compilations,
    /// Les back-ends des cartes (voir `docs/back-end.md`).
    pub(crate) backends: crate::cartes::backend::Backends,
    /// Les bureaux des cartes Hublot (voir `docs/hublot.md`).
    pub(crate) postes: crate::hublot::Postes,
    /// Les navigateurs des agents (voir `docs/navigateur.md`).
    pub(crate) navigateurs: crate::navigateur::Navigateurs,
    /// Les flux de travail en marche (voir `docs/flux.md`).
    pub(crate) flux: crate::flux::Marches,
    /// Les tournois entre modèles (voir `docs/tournoi.md`).
    pub(crate) tournois: crate::tournois::Tournois,
    /// Les cartes que des agents essaient (outil `essayer_carte`).
    pub(crate) essais: crate::navigateur::essai::Essais,
    /// Git dans le dossier du projet (voir `docs/code.md` § 4).
    pub(crate) depot: crate::depot::Depot,
    /// Les terminaux de l'humain (voir `docs/terminal.md`).
    pub(crate) terminaux: crate::terminal::Terminaux,
    /// Les serveurs de langage (voir `docs/code.md` § 6).
    pub(crate) langages: crate::langages::Langages,
    /// Les documents de bureau convertis en PDF (voir `docs/fichier.md` § 5).
    pub(crate) documents: crate::documents::Documents,
    /// Les images créées et retouchées (voir `docs/images.md`).
    pub(crate) retouches: crate::retouche::Retouches,
    /// L'index du projet (voir `docs/connaissances.md`).
    pub(crate) connaissances: crate::connaissances::Connaissances,
    /// Les manières de faire du projet (voir `docs/methodes.md`).
    pub(crate) methodes: crate::methodes::Methodes,
    /// Les versions du document à chaque moment du journal (voir `docs/reperes.md` § 5).
    pub(crate) frise: crate::moments::Frise,
}

/// La version du document, telle que Loro la lit dans le navigateur.
fn versions(doc: &LoroDoc) -> Vec<Version> {
    doc.oplog_frontiers()
        .iter()
        .map(|id| Version {
            peer: id.peer.to_string(),
            counter: id.counter,
        })
        .collect()
}

/// Les gestes qu'un navigateur envoie par petits pas (glisser, régler une carte).
const CONTINUS: [&str; 4] = [
    texte!("déplacement"),
    texte!("redimensionnement"),
    texte!("état de la carte"),
    texte!("taille de la carte"),
];

/// La page dit ses gestes dans sa langue, qui n'est plus forcément celle du moteur.
fn continu(geste: &str) -> bool {
    let traduit = |cle| {
        LANGUES
            .iter()
            .any(|l| traduit_en(l.code, cle) == Some(geste))
    };
    CONTINUS.iter().any(|cle| *cle == geste || traduit(cle))
}

/// Longueur maximale du résumé qu'un navigateur donne à son geste.
const RESUME_MAX: usize = 120;

/// Ce que l'interface dit du changement reçu (le message de sa validation) ;
/// rien pour une frappe, ni quand plusieurs gestes arrivent ensemble (retour
/// de connexion).
fn geste(doc: &LoroDoc, before: &VersionVector, after: &VersionVector) -> Option<String> {
    let mut dits = after.iter().flat_map(|(&pair, &fin)| {
        let debut = before.get(&pair).copied().unwrap_or(0);
        doc.export_json_in_id_span(IdSpan::new(pair, debut, fin.max(debut)))
    });
    let dit = dits.next()?.msg?;
    dits.next()
        .is_none()
        .then(|| dit.chars().take(RESUME_MAX).collect())
}

impl Room {
    pub fn load(
        store: &Store,
        id: &str,
        agents: &Agents,
        mcp: Arc<McpLauncher>,
        coffre: Arc<Coffre>,
        maitres: Arc<Maitres>,
        sens: Arc<crate::connaissances::sens::MoteurSens>,
    ) -> anyhow::Result<Arc<Self>> {
        let lecture_seule = store.project(id)?.read_only;
        let doc = store.load_doc(id)?;
        let journal = store.journal(id)?;
        journal.add_engine_peer(doc.peer_id())?;
        let engine_peers = journal.engine_peers()?;
        let bus = crate::bus::charger(&journal);
        let (tx, _) = broadcast::channel(1024);
        let chat = Chat::new(
            id,
            store.clone(),
            agents.clone(),
            tx.clone(),
            mcp,
            coffre,
            maitres,
        )?;
        let room = Arc::new_cyclic(|me| Self {
            id: id.to_string(),
            doc: Mutex::new(doc),
            journal: Mutex::new(journal),
            peers: Mutex::new(HashMap::new()),
            tx,
            dirty: AtomicBool::new(false),
            saving: Mutex::new(()),
            closed: AtomicBool::new(false),
            lecture_seule,
            chat,
            me: me.clone(),
            engine_peers: Mutex::new(engine_peers),
            calme: Calme::default(),
            ouverts: Mutex::new(HashMap::new()),
            cartes: Default::default(),
            bus: Mutex::new(bus),
            questions: Default::default(),
            tunnels: Default::default(),
            liens: Default::default(),
            depots: Default::default(),
            captures: Default::default(),
            atelier: Default::default(),
            rust: Default::default(),
            backends: Default::default(),
            postes: Default::default(),
            navigateurs: Default::default(),
            flux: Default::default(),
            tournois: Default::default(),
            essais: Default::default(),
            depot: Default::default(),
            terminaux: Default::default(),
            langages: Default::default(),
            documents: Default::default(),
            retouches: Default::default(),
            methodes: crate::methodes::Methodes::new(Arc::clone(&sens)),
            connaissances: crate::connaissances::Connaissances::new(sens),
            frise: Default::default(),
        });
        room.regler_fichiers();
        room.nettoyer_pieces(crate::cartes::pieces::DELAI);
        room.regler_code();
        room.lancer_les_backends();
        room.retenir_les_taches();
        room.reprendre_les_flux();
        room.connaissances.demarrer(&room);
        room.reprendre_les_tournois();
        Ok(room)
    }

    /// La conversation du projet.
    pub fn chat(&self) -> &Chat {
        &self.chat
    }

    pub fn lecture_seule(&self) -> bool {
        self.lecture_seule
    }

    /// Refuse d'écrire dans un projet ouvert en lecture seule.
    fn modifiable(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.lecture_seule,
            "{}",
            tr!("projet ouvert en lecture seule")
        );
        Ok(())
    }

    pub fn snapshot(&self) -> anyhow::Result<Vec<u8>> {
        let doc = self.doc.lock().unwrap();
        Ok(doc.export(ExportMode::Snapshot)?)
    }

    /// Applique une mise à jour reçue d'un client, la journalise et la
    /// relaie aux autres connexions.
    pub fn apply_remote(&self, from: ConnId, actor: &Actor, update: &[u8]) -> anyhow::Result<()> {
        self.modifiable()?;
        let (before, after, geste) = {
            let doc = self.doc.lock().unwrap();
            let before = doc.oplog_vv();
            doc.import(update)?;
            let after = doc.oplog_vv();
            let geste = geste(&doc, &before, &after);
            (before, after, geste)
        };
        {
            let journal = self.journal.lock().unwrap();
            match geste {
                // Ce qui s'écrit par petits pas se suit dans une même entrée.
                Some(g) if !continu(&g) => journal.append(actor, &g, update)?,
                g => journal.append_suite(actor, g.as_deref().unwrap_or(tr!("édition")), update)?,
            }
        }
        self.dirty.store(true, Ordering::Release);
        self.broadcast(
            from,
            Message::Binary(Frame::Update(update.to_vec()).encode().into()),
        );
        if actor.kind == binome_core::ActorKind::Human {
            self.human_edited(&before, &after);
        }
        self.schedule_pending();
        self.cards_changed(actor, &before, &after);
        Ok(())
    }

    /// Modifie le document depuis le moteur (agent, système). Le changement
    /// est validé, journalisé au nom de `actor` et diffusé à tous les clients.
    pub fn edit<T>(
        &self,
        actor: &Actor,
        summary: &str,
        f: impl FnOnce(&LoroDoc) -> Result<T, CoreError>,
    ) -> anyhow::Result<T> {
        self.edit_entre(actor, summary, f).map(|(out, ..)| out)
    }

    /// Comme [`Room::edit`], avec les versions du document avant et après : de
    /// quoi annuler ce changement seul.
    pub(crate) fn edit_entre<T>(
        &self,
        actor: &Actor,
        summary: &str,
        f: impl FnOnce(&LoroDoc) -> Result<T, CoreError>,
    ) -> anyhow::Result<(T, Vec<Version>, Vec<Version>)> {
        self.modifiable()?;
        let (out, update, before, after, avant, apres) = {
            let doc = self.doc.lock().unwrap();
            let before = doc.oplog_vv();
            let avant = versions(&doc);
            let out = f(&doc)?;
            doc.set_next_commit_message(summary);
            doc.commit();
            let update = doc.export(ExportMode::updates(&before))?;
            (out, update, before, doc.oplog_vv(), avant, versions(&doc))
        };
        self.journal
            .lock()
            .unwrap()
            .append(actor, summary, &update)?;
        self.dirty.store(true, Ordering::Release);
        self.broadcast(
            ENGINE_CONN,
            Message::Binary(Frame::Update(update).encode().into()),
        );
        // L'humain voit ce qu'un agent vient d'écrire, et peut l'annuler.
        if actor.kind == binome_core::ActorKind::Agent {
            self.broadcast_json(
                ENGINE_CONN,
                &ServerMsg::Ecriture {
                    actor: actor.clone(),
                    summary: summary.to_string(),
                    avant: avant.clone(),
                    apres: apres.clone(),
                },
            );
        }
        self.schedule_pending();
        self.cards_changed(actor, &before, &after);
        Ok((out, avant, apres))
    }

    /// Le journal du projet (points de notification).
    pub(crate) fn journal(&self) -> std::sync::MutexGuard<'_, Journal> {
        self.journal.lock().unwrap()
    }

    /// Lecture seule du document (pour l'API et, plus tard, l'agent).
    pub fn read<T>(&self, f: impl FnOnce(&LoroDoc) -> T) -> T {
        f(&self.doc.lock().unwrap())
    }

    pub fn peers(&self) -> Vec<Peer> {
        self.peers.lock().unwrap().values().cloned().collect()
    }

    pub fn set_peer(&self, conn: ConnId, peer: Peer) {
        self.peers.lock().unwrap().insert(conn, peer.clone());
        self.captures.signe();
        self.broadcast_json(conn, &ServerMsg::Presence { peer });
    }

    /// La personne de cette connexion a changé de nom.
    pub(crate) fn renommer(&self, conn: ConnId, nom: &str) {
        let la = self.peers.lock().unwrap().get(&conn).cloned();
        if let Some(mut peer) = la {
            peer.actor.name = nom.into();
            self.set_peer(conn, peer);
        }
    }

    pub fn remove_peer(&self, conn: ConnId) {
        let removed = self.peers.lock().unwrap().remove(&conn);
        if let Some(peer) = removed {
            // Un même acteur peut avoir plusieurs onglets : on ne signale son
            // départ que s'il n'en reste aucun.
            let still_here = self
                .peers
                .lock()
                .unwrap()
                .values()
                .any(|p| p.actor.id == peer.actor.id);
            if !still_here {
                self.broadcast_json(
                    conn,
                    &ServerMsg::Leave {
                        actor_id: peer.actor.id,
                    },
                );
            }
        }
    }

    /// Écrit l'instantané sur disque s'il y a eu des changements.
    pub fn flush(&self, store: &Store) -> anyhow::Result<bool> {
        let _saving = self.saving.lock().unwrap();
        if self.is_closed() {
            return Ok(false);
        }
        if !self.dirty.swap(false, Ordering::AcqRel) {
            return Ok(false);
        }
        let res = {
            let doc = self.doc.lock().unwrap();
            store.save_snapshot(&self.id, &doc)
        };
        if res.is_err() {
            self.dirty.store(true, Ordering::Release);
        }
        res?;
        Ok(true)
    }

    /// Ferme la salle : plus aucune sauvegarde, et chaque client reçoit
    /// `closed` avant que sa connexion se termine.
    pub fn close(&self, reason: &str) {
        {
            let _saving = self.saving.lock().unwrap();
            self.closed.store(true, Ordering::Release);
        }
        self.arreter_les_flux();
        self.connaissances.fermer();
        self.chat.shutdown();
        self.arreter_recettes();
        self.arreter_backends();
        self.fermer_navigateurs();
        self.terminaux.arreter();
        self.langages.arreter();
        self.fermer_tunnels();
        self.retouches
            .arreter_tout(self, tr!("Le projet est fermé."));
        self.broadcast_json(
            ENGINE_CONN,
            &ServerMsg::Closed {
                reason: reason.to_string(),
            },
        );
        // Chaque connexion s'arrête ici, pas avant : ce qui précède est arrivé.
        self.broadcast(ENGINE_CONN, Message::Close(None));
    }

    /// Un agent, une recette ou un flux travaille, ou va s'y mettre.
    pub(crate) fn en_travail(&self) -> bool {
        self.chat.quelqu_un_travaille() || self.recettes_en_marche() || self.flux.en_marche()
    }

    /// Les réglages ou le modèle de sens ont changé : l'index compare, et les
    /// cartes Méthodes ouvertes relisent.
    pub(crate) fn savoir_change(&self) {
        self.connaissances.reglages();
        crate::methodes::annoncer(self);
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    pub(crate) fn broadcast_json(&self, from: ConnId, msg: &ServerMsg) {
        if let Ok(s) = serde_json::to_string(msg) {
            self.broadcast(from, Message::Text(s.into()));
        }
    }

    pub(crate) fn broadcast(&self, from: ConnId, msg: Message) {
        // Aucune connexion abonnée n'est pas une erreur.
        let _ = self.tx.send(Outgoing { from, msg });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ce que le moteur lit dans une mise à jour qui valide ces messages.
    fn lu(messages: &[Option<&str>]) -> Option<String> {
        let (moteur, navigateur) = (LoroDoc::new(), LoroDoc::new());
        let ecrire = |m: Option<&str>| {
            navigateur.get_list("elements").push(1).unwrap();
            m.inspect(|m| navigateur.set_next_commit_message(m));
            navigateur.commit();
        };
        // Un geste d'avant, déjà reçu, ne compte pas.
        ecrire(Some("avant"));
        let envoyer = |depuis: &VersionVector| {
            moteur
                .import(&navigateur.export(ExportMode::updates(depuis)).unwrap())
                .unwrap();
        };
        envoyer(&VersionVector::default());
        let before = moteur.oplog_vv();
        for m in messages {
            ecrire(*m);
        }
        envoyer(&before);
        geste(&moteur, &before, &moteur.oplog_vv())
    }

    #[test]
    fn a_received_change_says_its_gesture() {
        assert_eq!(
            lu(&[Some("nouvelle note")]).as_deref(),
            Some("nouvelle note")
        );
        // Une frappe ne dit rien ; plusieurs gestes d'un coup non plus.
        assert_eq!(lu(&[None]), None);
        assert_eq!(lu(&[Some("nouvelle note"), Some("suppression")]), None);
        assert_eq!(lu(&[]), None);
        // Un résumé démesuré est coupé.
        assert_eq!(lu(&[Some(&"é".repeat(500))]), Some("é".repeat(RESUME_MAX)));
    }
}
