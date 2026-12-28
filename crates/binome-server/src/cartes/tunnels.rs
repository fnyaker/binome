//! Les tunnels des cartes : des octets entre la page d'une carte, son back-end
//! et les cartes qui déclarent le même nom (voir `docs/back-end.md` § 4). Un
//! **bout** est une page ouverte (un WebSocket) ou un back-end (une connexion à
//! sa socket) ; le relais donne ce qu'un bout envoie à tous ceux d'en face.

mod bouts;
mod interne;
mod page;
mod rapport;
mod socket;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use binome_core::cartes::{self, Carte, Groupe, Mode, Tunnel};

use crate::room::Room;
use bouts::{Boite, Bout};

pub(crate) use interne::{Envoi, Interne, Reception, Recu};
pub(crate) use page::ouvrir;
pub(crate) use rapport::rapport;
pub(crate) use socket::{Garde, servir};

/// De quel côté d'une carte est un bout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Cote {
    Page,
    BackEnd,
}

/// Ce qui est passé dans un tunnel d'une carte depuis que le projet est ouvert.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Passage {
    /// Combien de fois ce bout s'est ouvert, et a eu quelqu'un en face.
    pub(crate) ouvert: u64,
    pub(crate) relie: u64,
    /// Ce qu'il a envoyé.
    pub(crate) messages: u64,
    pub(crate) octets: u64,
}

/// Les passages, par carte, nom de tunnel et côté.
pub(crate) type Passages = BTreeMap<(String, String, Cote), Passage>;

/// Qui est un bout : de quoi savoir qui il entend.
#[derive(Debug, Clone)]
struct Qui {
    carte: String,
    cote: Cote,
    nom: String,
    mode: Mode,
    groupe: Groupe,
}

impl Qui {
    fn new(carte: &Carte, tunnel: &Tunnel, cote: Cote) -> Qui {
        Qui {
            carte: carte.element.id.clone(),
            cote,
            nom: tunnel.nom.clone(),
            mode: tunnel.mode,
            groupe: tunnel.groupe(carte),
        }
    }

    /// Deux pages de la même carte, dans deux onglets, ne se parlent pas.
    fn en_face_de(&self, autre: &Qui) -> bool {
        self.groupe == autre.groupe && (&self.carte, self.cote) != (&autre.carte, autre.cote)
    }

    fn cle(&self) -> (String, String, Cote) {
        (self.carte.clone(), self.nom.clone(), self.cote)
    }
}

/// Les bouts ouverts d'un projet.
#[derive(Default)]
pub(crate) struct Tunnels(Mutex<Registre>);

#[derive(Default)]
struct Registre {
    suivant: u64,
    bouts: Vec<Arc<Bout>>,
    passages: Passages,
}

impl Registre {
    fn en_face<'a>(&'a self, qui: &'a Qui) -> impl Iterator<Item = &'a Arc<Bout>> {
        self.bouts.iter().filter(|b| b.qui.en_face_de(qui))
    }

    /// Retire les bouts que `garder` refuse. Ceux qui n'ont plus personne en
    /// face l'apprennent, après ce qui leur était déjà destiné.
    fn garder(&mut self, garder: impl Fn(&Bout) -> bool) {
        let (gardes, partis) = std::mem::take(&mut self.bouts)
            .into_iter()
            .partition(|b| garder(b));
        self.bouts = gardes;
        for parti in &partis {
            parti.fermer();
        }
        for b in &self.bouts {
            let quitte = partis.iter().any(|p: &Arc<Bout>| p.qui.en_face_de(&b.qui));
            if quitte && self.en_face(&b.qui).next().is_none() {
                b.dire_ouvert(false);
            }
        }
    }
}

/// Un bout ouvert ; lâché, il se retire.
struct Inscription {
    room: Arc<Room>,
    id: u64,
}

impl Drop for Inscription {
    fn drop(&mut self) {
        let mut r = self.room.tunnels.0.lock().unwrap();
        r.garder(|b| b.id != self.id);
    }
}

impl Inscription {
    /// Donne un message à tous ceux d'en face. En `complet`, attend que chacun
    /// ait de la place. `false` : ce bout est fermé.
    async fn diffuser(&self, message: Bytes) -> bool {
        let (directs, complets): (Vec<_>, Vec<_>) = {
            let mut r = self.room.tunnels.0.lock().unwrap();
            let Some(moi) = r.bouts.iter().find(|b| b.id == self.id).cloned() else {
                return false;
            };
            let p = r.passages.entry(moi.qui.cle()).or_default();
            p.messages += 1;
            p.octets += message.len() as u64;
            let mode = moi.qui.mode;
            r.en_face(&moi.qui)
                .cloned()
                .partition(|b| b.qui.mode.avec(mode) == Mode::Direct)
        };
        // D'abord ceux qui ne font pas attendre.
        for b in directs {
            b.remplacer(message.clone());
        }
        for b in complets {
            b.ajouter(message.clone()).await;
        }
        true
    }
}

impl Tunnels {
    pub(crate) fn passages(&self) -> Passages {
        self.0.lock().unwrap().passages.clone()
    }
}

impl Room {
    /// Ouvre un bout ; `None` si le projet est fermé.
    fn ouvrir_bout(self: &Arc<Self>, qui: Qui) -> Option<(Inscription, Boite)> {
        let mut r = self.tunnels.0.lock().unwrap();
        // Sous le verrou : `fermer_tunnels` passe après.
        if self.is_closed() {
            return None;
        }
        r.suivant += 1;
        let id = r.suivant;
        let (bout, boite) = Bout::new(id, qui);
        let seul = r.en_face(&bout.qui).next().is_none();
        // Ceux qui attendaient quelqu'un.
        let rejoints: Vec<_> = r
            .en_face(&bout.qui)
            .filter(|b| r.en_face(&b.qui).next().is_none())
            .cloned()
            .collect();
        for b in rejoints {
            b.dire_ouvert(true);
            r.passages.entry(b.qui.cle()).or_default().relie += 1;
        }
        let p = r.passages.entry(bout.qui.cle()).or_default();
        p.ouvert += 1;
        if !seul {
            p.relie += 1;
            bout.dire_ouvert(true);
        }
        r.bouts.push(Arc::new(bout));
        let room = self.clone();
        Some((Inscription { room, id }, boite))
    }

    /// Des cartes ont changé : un tunnel que le manifeste ne déclare plus, ou
    /// qui ne relie plus les mêmes cartes, se ferme.
    pub(crate) fn revoir_tunnels(&self) {
        let quis: Vec<(u64, Qui)> = {
            let r = self.tunnels.0.lock().unwrap();
            r.bouts.iter().map(|b| (b.id, b.qui.clone())).collect()
        };
        if quis.is_empty() {
            return;
        }
        let perdus: Vec<u64> = self.read(|doc| {
            quis.into_iter()
                .filter(|(_, qui)| {
                    let carte = cartes::lire(doc, &qui.carte).ok();
                    let tunnel = carte
                        .as_ref()
                        .and_then(|c| Some((c, c.manifeste.tunnel(&qui.nom)?)));
                    tunnel.is_none_or(|(c, t)| t.mode != qui.mode || t.groupe(c) != qui.groupe)
                })
                .map(|(id, _)| id)
                .collect()
        });
        let mut r = self.tunnels.0.lock().unwrap();
        r.garder(|b| !perdus.contains(&b.id));
    }

    /// Le projet se ferme.
    pub(crate) fn fermer_tunnels(&self) {
        self.tunnels.0.lock().unwrap().garder(|_| false);
    }
}
