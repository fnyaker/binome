//! Après chaque changement du document : les cartes dont le code a changé
//! reçoivent une version de leur historique, l'analyse de leurs couleurs et,
//! s'il le faut, la demande du réseau à l'humain.

use binome_core::cartes::{self, CardNetwork, Carte, Reseau};
use binome_core::loro::VersionVector;
use binome_core::modeles::Arrivee;
use binome_core::protocol::ApprovalKind;
use binome_core::{Actor, ActorKind, ops};
use binome_core::{changes, modeles};
use binome_langue::tr;
use binome_store::cartes::NewVersion;
use serde_json::json;
use std::time::Instant;

use super::{MAX_DEMANDES, acteur};

use crate::room::Room;

/// Les champs d'une carte qui sont son code (une version de l'historique).
pub(crate) const CODE: [&str; 6] = ["html", "css", "js", "rust", "backend", "manifeste"];

impl Room {
    /// Le document vient de changer de `before` à `after`, par `actor`.
    pub(crate) fn cards_changed(
        &self,
        actor: &Actor,
        before: &VersionVector,
        after: &VersionVector,
    ) {
        self.connaissances.document();
        let (touchees, flux) = self.read(|doc| {
            (
                changes::touched(doc, before, after, &|_| false),
                changes::racine_touchee(doc, before, after, binome_flux::doc::FLUX),
            )
        });
        if flux {
            self.flux_touche(actor);
        }
        self.document_change(actor, &touchees);
        for (id, t) in &touchees {
            if t.fields.contains("etat") {
                self.etat_pour_backend(id);
                self.regler_bureau(id);
            }
            if t.created || t.fields.contains("etat") {
                self.taches_deplacees(actor, id, t.created);
            }
            if t.deleted {
                self.terminaux.oublier(id);
                self.backend_efface(id);
            }
            if t.created || t.deleted {
                self.accorder_tournoi(id, t.deleted);
            }
        }
        // Une carte partie, déplacée ou au manifeste changé n'a plus les mêmes.
        let tunnels = |t: &changes::Touch| {
            t.deleted || t.fields.contains("manifeste") || t.fields.contains("canvas")
        };
        if touchees.values().any(tunnels) {
            self.revoir_tunnels();
        }
        let partie = touchees
            .values()
            .any(|t| t.deleted || t.fields.contains("manifeste"));
        let changees: Vec<(String, Carte, bool)> = self.read(|doc| {
            touchees
                .into_iter()
                .filter(|(_, t)| t.created || CODE.iter().any(|f| t.fields.contains(*f)))
                .filter_map(|(id, t)| cartes::lire(doc, &id).ok().map(|c| (id, c, t.created)))
                .collect()
        });
        let surveiller = changees
            .iter()
            .any(|(_, c, _)| c.manifeste.a_des_fichiers());
        // La surveillance du code suit les cartes Code et Fichier.
        if changees.iter().any(|(_, c, _)| c.manifeste.suit_le_code()) {
            self.chat().code().carte(true);
        } else if partie {
            self.regler_code();
        }
        for (id, carte, creee) in changees {
            self.code_changed(actor, &id, &carte, creee);
        }
        if surveiller {
            self.regler_fichiers();
        }
    }

    /// Une carte Code ou Fichier est-elle là ? Le disque se surveille pour elle.
    pub(crate) fn regler_code(&self) {
        let cartes = self.read(binome_core::bus::cartes_du_projet);
        let existe = cartes.iter().any(|c| c.manifeste.suit_le_code());
        self.chat().code().carte(existe);
    }

    fn code_changed(&self, actor: &Actor, id: &str, carte: &Carte, creee: bool) {
        self.cartes.oublier(id);
        self.rust_change(id, carte);
        self.backend_change(id, carte);
        let effectif = self.chat().effective_project();
        let defaut = if creee {
            tr!("création")
        } else if actor.kind == ActorKind::Human {
            tr!("modifiée par l'humain")
        } else {
            tr!("modifiée")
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
                rust: &carte.code.rust,
                backend: &carte.code.backend,
                manifest: &manifeste,
            };
            if let Err(e) = self.journal().add_card_version(&version) {
                tracing::warn!("version de la carte non enregistrée : {e}");
            }
        }
        let couleurs = cartes::couleurs_en_dur(&carte.code.html, &carte.code.css, &carte.code.js);
        if couleurs != carte.couleurs {
            let valeur = (!couleurs.is_empty()).then(|| json!(couleurs));
            let _ = self.edit(&Actor::system(), tr!("couleurs de la carte"), |doc| {
                cartes::ecrire_valeur(doc, id, "couleursPropres", valeur.as_ref())
            });
        }
        // « modifiée » : le code n'est plus celui du modèle.
        if self.read(|doc| modeles::est_a_marquer(doc, id, &carte.code)) {
            let _ = self.edit(&Actor::system(), tr!("carte et son modèle"), |doc| {
                modeles::marquer(doc, id, &carte.code)
            });
        }
        let defaut = effectif.map_or(CardNetwork::Ask, |e| e.card_network);
        if let Reseau::Demande(origines) = self.reseau(carte, defaut)
            && let Some(agent) = carte.createur.clone()
        {
            self.demander_reseau(id, &carte.element.text, agent, origines);
        }
    }

    /// Retient où sont les tâches de tous les kanbans, à l'ouverture.
    pub(crate) fn retenir_les_taches(&self) {
        let toutes = self.read(|doc| {
            ops::canvases(doc)
                .iter()
                .flat_map(|(canevas, _, _)| ops::elements_of(doc, canevas))
                .filter_map(|id| Some((id.clone(), cartes::lire(doc, &id).ok()?.etat)))
                .collect::<Vec<_>>()
        });
        for (id, etat) in toutes {
            self.cartes.retenir_taches(&id, modeles::taches(&etat));
        }
        self.revoir_les_files();
    }

    /// L'état d'une carte a changé : les tâches arrivées dans une colonne qui
    /// réveille un agent le réveillent (docs/modeles.md § 4).
    /// Une carte qui apparaît avec ses tâches (dupliquée, collée, remise après
    /// une suppression) n'en déplace aucune.
    fn taches_deplacees(&self, actor: &Actor, id: &str, creee: bool) {
        let Ok((carte, valeurs)) =
            self.read(|doc| cartes::lire(doc, id).map(|c| (c, modeles::valeurs(doc, id))))
        else {
            self.cartes.retenir_taches(id, Default::default());
            return;
        };
        let avant = self.cartes.retenir_taches(id, modeles::taches(&carte.etat));
        if actor.kind == ActorKind::Human {
            self.cartes.touchee(id);
        }
        if modeles::a_une_file(&valeurs, &carte.etat) {
            self.revoir_les_files();
        }
        if creee {
            return;
        }
        let agents = self.chat().project().map(|p| p.agents).unwrap_or_default();
        let mut par_agent: Vec<(&binome_store::ProjectAgent, Vec<Arrivee>)> = Vec::new();
        for a in modeles::arrivees(&valeurs, &avant, &carte.etat) {
            let nom = a.agent.to_lowercase();
            let agent = agents
                .iter()
                .find(|x| !nom.is_empty() && x.name.to_lowercase() == nom)
                .or_else(|| {
                    agents
                        .iter()
                        .find(|x| Some(&x.id) == carte.createur.as_ref())
                })
                .or(agents.first());
            // L'agent qui déplace lui-même la tâche le sait déjà.
            let Some(agent) = agent.filter(|x| x.id != actor.id) else {
                continue;
            };
            match par_agent.iter_mut().find(|(x, _)| x.id == agent.id) {
                Some((_, liste)) => liste.push(a),
                None => par_agent.push((agent, vec![a])),
            }
        }
        for (agent, arrivees) in par_agent {
            self.reveiller(actor, id, &carte, agent, &arrivees);
        }
    }

    fn reveiller(
        &self,
        actor: &Actor,
        id: &str,
        carte: &Carte,
        agent: &binome_store::ProjectAgent,
        arrivees: &[Arrivee],
    ) {
        let titre = carte.element.text.trim();
        if !self.cartes.demande_permise(id, Instant::now()) {
            self.chat().say_system(&tr!(
                "La carte « {titre} » a déjà réveillé des agents {MAX_DEMANDES} fois en une minute : {} n'est pas prévenu de la tâche « {} ». Déplace-la à nouveau plus tard.",
                agent.name, arrivees[0].titre
            ));
            return;
        }
        let mut texte = tr!("[carte « {titre} »]");
        for a in arrivees {
            texte.push_str(&tr!(
                " {} a mis la tâche « {} » ({}) dans « {} ».",
                actor.name,
                a.titre,
                a.tache,
                a.colonne
            ));
            if !a.detail.is_empty() {
                texte.push_str(&format!("\n{}\n", a.detail));
            }
        }
        texte.push_str(&tr!(
            "\nPour la faire avancer : modifier_carte sur {id} (voir lire_carte)."
        ));
        let de = acteur(id, titre);
        let a = &[crate::chat::Instance::principale(&agent.id)];
        if actor.kind == ActorKind::Agent {
            self.chat().deliver_relais(&de, &texte, a);
        } else {
            self.chat().deliver(&de, &texte, a);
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
        let titre = tr!(
            "La carte « {} » demande le réseau : {}",
            titre.trim(),
            origines.join(", ")
        );
        runtime.spawn(async move {
            let reponse = room
                .chat()
                .approve(
                    &crate::chat::Instance::principale(&agent),
                    ApprovalKind::Network,
                    &titre,
                )
                .await;
            let cle = match &reponse {
                Ok(()) => Some("reseauAccorde"),
                // Le texte même que rend `approve`, dans la langue de Binome.
                Err(texte) if *texte == tr!("L'humain a refusé : {title}.", title = titre) => {
                    Some("reseauRefuse")
                }
                Err(_) => None,
            };
            if let Some(cle) = cle {
                let _ = room.edit(&Actor::system(), tr!("réseau de la carte"), |doc| {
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
