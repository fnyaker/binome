//! Après chaque changement du document : les cartes dont le code a changé
//! reçoivent une version de leur historique, l'analyse de leurs couleurs et,
//! s'il le faut, la demande du réseau à l'humain.

use binome_core::cartes::{self, CardNetwork, Carte, Reseau};
use binome_core::changes;
use binome_core::loro::VersionVector;
use binome_core::protocol::ApprovalKind;
use binome_core::{Actor, ActorKind};
use binome_store::cartes::NewVersion;
use serde_json::json;

use crate::room::Room;

/// Les champs d'une carte qui sont son code (une version de l'historique).
pub(crate) const CODE: [&str; 4] = ["html", "css", "js", "manifeste"];

impl Room {
    /// Le document vient de changer de `before` à `after`, par `actor`.
    pub(crate) fn cards_changed(
        &self,
        actor: &Actor,
        before: &VersionVector,
        after: &VersionVector,
    ) {
        let changees: Vec<(String, Carte, bool)> = self.read(|doc| {
            changes::touched(doc, before, after, &|_| false)
                .into_iter()
                .filter(|(_, t)| t.created || CODE.iter().any(|f| t.fields.contains(*f)))
                .filter_map(|(id, t)| cartes::lire(doc, &id).ok().map(|c| (id, c, t.created)))
                .collect()
        });
        let surveiller = changees
            .iter()
            .any(|(_, c, _)| c.manifeste.a_des_fichiers());
        for (id, carte, creee) in changees {
            self.code_changed(actor, &id, &carte, creee);
        }
        if surveiller {
            self.regler_fichiers();
        }
    }

    fn code_changed(&self, actor: &Actor, id: &str, carte: &Carte, creee: bool) {
        self.cartes.oublier(id);
        let effectif = self.chat().effective_project();
        let defaut = if creee {
            "création"
        } else if actor.kind == ActorKind::Human {
            "modifiée par l'humain"
        } else {
            "modifiée"
        };
        let resume = self.cartes.resume(id).unwrap_or_else(|| defaut.to_string());
        if effectif.as_ref().is_none_or(|e| e.card_history) {
            let manifeste = carte.manifeste.json().to_string();
            let version = NewVersion {
                card: id,
                actor_id: &actor.id,
                actor_name: &actor.name,
                summary: &resume,
                html: &carte.code.html,
                css: &carte.code.css,
                js: &carte.code.js,
                manifest: &manifeste,
            };
            if let Err(e) = self.journal().add_card_version(&version) {
                tracing::warn!("version de la carte non enregistrée : {e}");
            }
        }
        let couleurs = cartes::couleurs_en_dur(&carte.code.html, &carte.code.css, &carte.code.js);
        if couleurs != carte.couleurs {
            let valeur = (!couleurs.is_empty()).then(|| json!(couleurs));
            let _ = self.edit(&Actor::system(), "couleurs de la carte", |doc| {
                cartes::ecrire_valeur(doc, id, "couleursPropres", valeur.as_ref())
            });
        }
        let defaut = effectif.map_or(CardNetwork::Ask, |e| e.card_network);
        if let Reseau::Demande(origines) = self.reseau(carte, defaut)
            && let Some(agent) = carte.createur.clone()
        {
            self.demander_reseau(id, &carte.element.text, agent, origines);
        }
    }

    /// Le réseau d'une carte, avec le mode de son canevas (sinon `defaut`).
    pub(crate) fn reseau(&self, carte: &Carte, defaut: CardNetwork) -> Reseau {
        let mode = self
            .read(|doc| cartes::mode_canevas(doc, &carte.element.canvas))
            .unwrap_or(defaut);
        cartes::etat_reseau(
            &carte.manifeste.reseau,
            mode,
            carte.accorde.as_deref(),
            carte.refuse.as_deref(),
        )
    }

    /// Demande l'accord de l'humain pour le réseau d'une carte, au nom de son
    /// créateur ; une seule demande à la fois par carte.
    fn demander_reseau(&self, id: &str, titre: &str, agent: String, origines: Vec<String>) {
        let (Some(room), Ok(runtime)) = (self.me.upgrade(), tokio::runtime::Handle::try_current())
        else {
            return;
        };
        if !self.cartes.demander_reseau(id) {
            return;
        }
        let id = id.to_string();
        let titre = format!(
            "La carte « {} » demande le réseau : {}",
            titre.trim(),
            origines.join(", ")
        );
        runtime.spawn(async move {
            let reponse = room
                .chat()
                .approve(&agent, ApprovalKind::Network, &titre)
                .await;
            let cle = match &reponse {
                Ok(()) => Some("reseauAccorde"),
                Err(texte) if texte.starts_with("L'humain a refusé") => Some("reseauRefuse"),
                Err(_) => None,
            };
            if let Some(cle) = cle {
                let _ = room.edit(&Actor::system(), "réseau de la carte", |doc| {
                    cartes::ecrire_valeur(doc, &id, cle, Some(&json!(origines)))?;
                    let autre = if cle == "reseauAccorde" {
                        "reseauRefuse"
                    } else {
                        "reseauAccorde"
                    };
                    cartes::ecrire_valeur(doc, &id, autre, None)
                });
            }
            room.cartes.reseau_fini(&id);
        });
    }
}
