//! Les flux de travail d'un projet en marche (voir `docs/flux.md`) : lancer,
//! suivre, arrêter. Le modèle d'un flux et son ordonnancement sont dans
//! `binome-flux` ; ici, on les exécute.

pub(crate) mod api;
pub(crate) mod appels;
pub(crate) mod bibliotheque;
mod crochets;
mod etapes;
pub(crate) mod execution;
pub(crate) mod outils;
mod recettes;
pub(crate) mod rejouer;
pub(crate) mod versions;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use binome_core::Actor;
use binome_core::modeles::identifiant;
use binome_core::protocol::ServerMsg;
use binome_flux::doc::{self, Fiche};
use binome_flux::gabarit::{ENTREE, PRECEDENT};
use binome_flux::modele::{Lien, SORTIE, lire_champs};
use binome_flux::verifier::{self, Projet};
use binome_flux::{Flux, Noeud, Sorte, declencheurs, livres};
use binome_langue::tr;
use binome_store::ProjectAgent;
use binome_store::flux::ESSAI;
use serde_json::{Map, Value, json};
use tokio::sync::Notify;

pub(crate) use etapes::ArretAvec;
use execution::{Budget, Depart, Fin, Recit};
pub(crate) use execution::{Etat, Execution, Origine};

use crate::room::{ENGINE_CONN, Room};

/// Les exécutions finies montrées dès la connexion.
const RECENTES: u32 = 50;
/// Les essais d'une étape gardés par flux.
const ESSAIS: u32 = 5;
/// Au plus tant d'exécutions qui attendent une place.
const FILE_MAX: usize = 50;
/// Entre deux regards sur le temps qui reste.
const TIC: Duration = Duration::from_millis(500);

/// Les flux d'une salle.
#[derive(Default)]
pub(crate) struct Marches {
    /// Les exécutions qui ne sont pas finies, dans l'ordre de leur demande.
    vivantes: Mutex<Vec<Arc<Execution>>>,
    place: Notify,
    annonce: Mutex<()>,
    pub(super) guet: Mutex<crochets::Guet>,
    versions: Mutex<versions::Suivi>,
}

impl Marches {
    /// Une place vient peut-être de se libérer.
    pub(super) fn appeler_les_suivants(&self) {
        self.place.notify_waiters();
    }

    pub(crate) fn en_marche(&self) -> bool {
        !self.vivantes.lock().unwrap().is_empty()
    }

    fn vivantes(&self) -> Vec<Arc<Execution>> {
        self.vivantes.lock().unwrap().clone()
    }

    /// `e` peut-elle commencer ? Dans l'ordre d'arrivée, `max` à la fois.
    fn prendre_place(&self, e: &Execution, max: u32) -> bool {
        let vivantes = self.vivantes.lock().unwrap();
        let en_file = |x: &&Arc<Execution>| !x.hors_file;
        let occupees = vivantes
            .iter()
            .filter(en_file)
            .filter(|x| x.etat() == Etat::EnCours && !x.suspendue())
            .count();
        let premiere = vivantes
            .iter()
            .filter(en_file)
            .find(|x| x.etat() == Etat::Attente)
            .is_some_and(|x| x.id == e.id);
        let libre = e.hors_file || (premiere && occupees < max as usize);
        if libre {
            e.commencer();
        }
        libre
    }
}

/// Quel flux lancer.
pub(crate) enum Quoi<'a> {
    /// Son id ou son nom.
    Reference(&'a str),
    Fiche(Box<Fiche>),
}

/// Qui lance, et ce que cela implique.
pub(crate) struct Lancement {
    pub(crate) origine: Origine,
    pub(crate) parent: Option<Arc<Execution>>,
    /// L'agent qui ne fera rien tant que le flux n'a pas fini.
    pub(crate) bloque: Option<String>,
    /// Quelqu'un attend : pas de file.
    pub(crate) attendu: bool,
    /// Elle en reprend une autre.
    pub(crate) rejeu: Option<rejouer::Rejeu>,
    /// S'arrêter avant chaque étape qui travaille.
    pub(crate) pas: bool,
    /// L'humain laisse les chercheurs lire le web sans demander chaque site
    /// (`docs/recherche.md` § 3). Un agent ne peut pas le dire à sa place.
    pub(crate) web: bool,
}

impl Lancement {
    pub(crate) fn de(origine: Origine) -> Lancement {
        Lancement {
            origine,
            parent: None,
            bloque: None,
            attendu: false,
            rejeu: None,
            pas: false,
            web: false,
        }
    }
}

/// Les agents que l'humain a mis dans le projet.
fn vrais(agents: &[ProjectAgent]) -> impl Iterator<Item = &ProjectAgent> {
    agents.iter().filter(|a| !a.de_passage())
}

impl Room {
    pub(crate) fn fiches_flux(&self) -> Vec<Fiche> {
        self.read(doc::lister)
    }

    pub(crate) fn fiche_flux(&self, reference: &str) -> Result<Fiche, String> {
        self.read(|d| doc::trouver(d, reference))
            .ok_or_else(|| tr!("Le projet n'a pas de flux « {reference} »."))
    }

    /// Un flux livré avec Binome, par son id ou son nom, confié au premier agent
    /// du projet.
    pub(crate) fn flux_livre(&self, reference: &str) -> Option<Fiche> {
        let voulu = identifiant(reference);
        let (id, mut flux) = livres::livres().into_iter().find(|(id, _)| *id == voulu)?;
        let agents = self.chat().project().map(|p| p.agents).unwrap_or_default();
        let premier = agents.iter().find(|a| !a.de_passage());
        let noms: Vec<String> = premier.map(|a| a.name.clone()).into_iter().collect();
        livres::confier(&mut flux, &noms);
        Some(Fiche {
            id: id.to_string(),
            flux,
            actif: true,
            auteur: None,
            auteur_nom: String::new(),
            a_valider: false,
        })
    }

    /// Ce que la vérification d'un flux doit savoir du projet.
    pub(crate) fn projet_flux(&self) -> Projet {
        let agents = self.chat().project().map(|p| p.agents).unwrap_or_default();
        Projet {
            agents: agents.into_iter().map(|a| a.name).collect(),
            flux: self.fiches_flux().into_iter().map(|f| f.flux.nom).collect(),
        }
    }

    /// Les agents du projet ont changé : les flux suivent un agent renommé, et
    /// une étape qui n'en avait pas reçoit le premier. Ceux dont l'agent est
    /// parti se disent, une fois : à l'humain de choisir qui le remplace.
    pub(crate) fn agents_ont_change(&self, avant: &[ProjectAgent], apres: &[ProjectAgent]) {
        let noms: Vec<String> = vrais(apres).map(|a| a.name.clone()).collect();
        let renommes: Vec<(String, String)> = avant
            .iter()
            .filter_map(|a| {
                let b = apres.iter().find(|b| b.id == a.id && b.name != a.name)?;
                Some((a.name.clone(), b.name.clone()))
            })
            .collect();
        let partis: Vec<&ProjectAgent> = vrais(avant)
            .filter(|a| !apres.iter().any(|b| b.id == a.id))
            .collect();
        let mut orphelins = Vec::new();
        for f in self.fiches_flux() {
            let mut flux = f.flux.clone();
            livres::renommer_agents(&mut flux, &renommes);
            livres::confier_les_vides(&mut flux, &noms);
            if flux != f.flux {
                let fait = self.edit(&Actor::system(), tr!("flux confié"), |d| {
                    doc::remplacer(d, &f.id, &flux)
                });
                if let Err(e) = fait {
                    tracing::warn!("flux non confié : {e}");
                }
            }
            let sans = livres::sans_agent(&flux, &noms);
            if !partis.is_empty() && !sans.is_empty() {
                orphelins.push(format!("« {} » ({})", flux.nom, sans.join(", ")));
            }
        }
        if !orphelins.is_empty() {
            self.chat().say_system(&tr!(
                "Ces flux ont des étapes sans agent, et ne partiront plus : {}. Ouvre-les dans la carte « Flux » pour choisir qui s'en charge.",
                orphelins.join(", ")
            ));
        }
    }

    /// Lance un flux ; rend l'exécution, déjà en route ou qui attend sa place.
    pub(crate) fn lancer_flux(
        &self,
        quoi: Quoi,
        donnees: Value,
        l: Lancement,
    ) -> Result<Arc<Execution>, String> {
        let fiche = match quoi {
            Quoi::Reference(r) => self.fiche_flux(r)?,
            Quoi::Fiche(f) => *f,
        };
        if fiche.a_valider {
            return Err(tr!(
                "Le flux « {} » a été écrit par un agent : l'humain doit le valider avant qu'il s'exécute (carte « Flux », bouton « Valider »).",
                fiche.flux.nom
            ));
        }
        let entree = lire_champs(&fiche.flux.entree(), &donnees)
            .map_err(|e| tr!("Entrée du flux « {} » : {e}", fiche.flux.nom))?;
        let bloquants = verifier::bloquants(&fiche.flux, &self.projet_flux());
        if !bloquants.is_empty() {
            return Err(tr!(
                "Le flux « {} » a des erreurs à corriger :\n- {}",
                fiche.flux.nom,
                bloquants.join("\n- ")
            ));
        }
        let mut entree = entree;
        // Rejouée, elle garde ce qui l'avait lancée : une condition en dépend
        // peut-être.
        if l.rejeu.is_none() {
            entree.insert("declencheur".into(), l.origine.genre.clone().into());
        }
        let contexte = Map::from_iter([(ENTREE.to_string(), Value::Object(entree))]);
        self.demarrer_flux(fiche.id, fiche.flux, contexte, l, false)
    }

    /// Essaie une seule étape, avec des valeurs d'exemple pour ce qui la
    /// précède (`entree`, `precedent`, et la sortie des étapes par leur nom).
    pub(crate) fn essayer_etape(
        &self,
        fiche: Fiche,
        noeud: &str,
        valeurs: &Value,
    ) -> Result<Arc<Execution>, String> {
        if fiche.a_valider {
            return Err(tr!("Valide d'abord ce flux : un agent l'a écrit.").into());
        }
        let n = fiche
            .flux
            .noeud(noeud)
            .ok_or(tr!("Cette étape n'existe plus."))?
            .clone();
        if matches!(n.sorte, Sorte::Depart | Sorte::Boucle) {
            return Err(tr!("Cette étape ne s'essaie pas seule : lance le flux.").into());
        }
        let problemes = verifier::verifier(&fiche.flux, &self.projet_flux());
        let siens: Vec<String> = problemes
            .into_iter()
            .filter(|p| p.grave && p.noeud.as_deref() == Some(noeud))
            .map(|p| p.texte)
            .collect();
        if !siens.is_empty() {
            return Err(siens.join(" "));
        }
        let mut contexte = Map::new();
        contexte.insert(
            ENTREE.into(),
            valeurs.get(ENTREE).cloned().unwrap_or(json!({})),
        );
        for (nom, v) in valeurs
            .get("etapes")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            let slug = binome_core::modeles::identifiant(nom);
            contexte.insert(slug, json!({ SORTIE: v }));
        }
        let depart = Noeud {
            id: "essai".into(),
            sorte: Sorte::Depart,
            nom: PRECEDENT.into(),
            x: 0.0,
            y: 0.0,
            params: Map::new(),
        };
        let lien = Lien {
            id: "essai".into(),
            de: depart.id.clone(),
            sortie: SORTIE.into(),
            vers: n.id.clone(),
        };
        let flux = Flux {
            nom: fiche.flux.nom.clone(),
            description: String::new(),
            noeuds: vec![depart, n],
            liens: vec![lien],
        };
        if let Some(p) = valeurs.get(PRECEDENT) {
            contexte.insert(execution::EXEMPLE.into(), p.clone());
        }
        let l = Lancement {
            attendu: true,
            ..Lancement::de(Origine::de("essai", ""))
        };
        self.demarrer_flux(fiche.id, flux, contexte, l, true)
    }

    fn demarrer_flux(
        &self,
        flux: String,
        definition: Flux,
        contexte: Map<String, Value>,
        l: Lancement,
        essai: bool,
    ) -> Result<Arc<Execution>, String> {
        let chat = self.chat();
        let nom = &definition.nom;
        if self.is_closed() || self.lecture_seule() {
            return Err(tr!("Le projet est fermé.").into());
        }
        if chat.is_archived() {
            return Err(tr!("Le projet est archivé : aucun flux ne s'exécute.").into());
        }
        // Lancé par l'humain, un flux repart après un arrêt d'urgence.
        match l.origine.genre.as_str() {
            "main" | "essai" | "commande" | "carte" => chat.reprendre(),
            _ if chat.is_halted() => {
                return Err(tr!("L'humain a tout arrêté : rien ne repart avant qu'il écrive ou lance lui-même un flux.").into());
            }
            _ => {}
        }
        let reglages = chat.effective_project().ok_or(tr!("Projet illisible."))?;
        let profondeur = l.parent.as_ref().map_or(0, |p| p.profondeur + 1);
        if profondeur > reglages.flow_depth {
            return Err(tr!(
                "« {nom} » n'a pas été lancé : des flux s'appellent déjà sur {} niveaux (réglage « Flux dans un flux »).",
                reglages.flow_depth
            ));
        }
        let room = self.me.upgrade().ok_or(tr!("Le projet est fermé."))?;
        let depart = Depart {
            flux,
            definition,
            contexte,
            origine: l.origine,
            parent: l.parent.as_ref().map(|p| p.id.clone()),
            profondeur,
            bloque: l.bloque,
            hors_file: l.attendu,
            essai,
            rejeu: l.rejeu,
            pas: l.pas,
            web: l.web,
        };
        let e = Execution::nouvelle(depart, &chat.masque());
        {
            let mut vivantes = self.flux.vivantes.lock().unwrap();
            let en_file = vivantes
                .iter()
                .filter(|e| e.etat() == Etat::Attente)
                .count();
            if en_file >= FILE_MAX && !e.hors_file {
                return Err(tr!("{FILE_MAX} flux attendent déjà leur tour."));
            }
            vivantes.push(Arc::clone(&e));
        }
        self.ranger_flux(&e);
        self.annoncer_flux(&e);
        tokio::spawn(vivre(room, Arc::clone(&e)));
        Ok(e)
    }

    pub(crate) fn execution_flux(&self, id: &str) -> Option<Arc<Execution>> {
        self.flux.vivantes().into_iter().find(|e| e.id == id)
    }

    /// Une exécution, en cours ou de l'historique, avec toutes ses valeurs.
    pub(crate) fn recit_flux(&self, id: &str) -> Result<Recit, String> {
        if let Some(e) = self.execution_flux(id) {
            return Ok(e.recit());
        }
        let rangee = self
            .journal()
            .flux_execution(id)
            .map_err(|e| e.to_string())?;
        rangee
            .and_then(|r| serde_json::from_str(&r.json).ok())
            .ok_or_else(|| tr!("Cette exécution n'est plus dans l'historique.").to_string())
    }

    /// Les dernières exécutions d'un flux, ou de tous.
    pub(crate) fn recits_flux(&self, flux: Option<&str>, limite: u32) -> Vec<Recit> {
        let rangees = self.journal().flux_executions(flux, limite);
        rangees
            .unwrap_or_default()
            .into_iter()
            .filter_map(|r| match self.execution_flux(&r.id) {
                Some(e) => Some(e.recit()),
                None => serde_json::from_str(&r.json).ok(),
            })
            .collect()
    }

    /// Écrit l'état d'une exécution dans l'historique.
    pub(super) fn ranger_flux(&self, e: &Execution) {
        let garder = match e.essai {
            true => ESSAIS,
            false => self
                .chat()
                .effective_project()
                .map_or(RECENTES, |p| p.flow_history),
        };
        self.ranger_recit(&e.recit(), e.essai, garder);
    }

    fn ranger_recit(&self, r: &Recit, essai: bool, garder: u32) {
        let rangee = binome_store::flux::Execution {
            id: r.id.clone(),
            // Les essais ne chassent pas les vraies exécutions.
            flux: if essai {
                format!("{ESSAI}{}", r.flux)
            } else {
                r.flux.clone()
            },
            debut: r.debut.clone(),
            finie: r.etat.finie(),
            json: json!(r).to_string(),
        };
        if let Err(erreur) = self.journal().flux_ranger(&rangee, garder) {
            tracing::warn!("exécution de flux non enregistrée : {erreur}");
        }
    }

    pub(super) fn annoncer_flux(&self, e: &Execution) {
        // Une annonce à la fois : l'interface garde le dernier état reçu.
        let _tour = self.flux.annonce.lock().unwrap();
        let executions = vec![e.recit().resume()];
        self.broadcast_json(
            ENGINE_CONN,
            &ServerMsg::Flux {
                executions,
                complet: false,
            },
        );
    }

    /// Ce que reçoit une interface qui se connecte.
    pub(crate) fn flux_msg(&self) -> Option<ServerMsg> {
        let recits = self.recits_flux(None, RECENTES);
        let executions: Vec<Value> = recits
            .iter()
            .filter(|r| r.origine.genre != "essai")
            .map(Recit::resume)
            .collect();
        (!executions.is_empty()).then_some(ServerMsg::Flux {
            executions,
            complet: true,
        })
    }

    /// La réponse de l'humain à une étape, vérifiée avant de la transmettre.
    pub(crate) fn repondre_flux(&self, id: &str, etape: &str, valeur: Value) -> Result<(), String> {
        let close = || tr!("Cette question n'attend plus de réponse.").to_string();
        let e = self.execution_flux(id).ok_or_else(close)?;
        let d = e.demande(etape).ok_or_else(close)?;
        let valeur = if d.genre == "saisie" {
            let champs: Vec<_> = serde_json::from_value(d.champs).unwrap_or_default();
            Value::Object(lire_champs(&champs, &valeur)?)
        } else {
            json!({
                "accepte": valeur.get("accepte").and_then(Value::as_bool).ok_or(tr!("Accepter ou refuser ?"))?,
                "commentaire": valeur.get("commentaire").and_then(Value::as_str).unwrap_or(""),
            })
        };
        if e.repondre(etape, valeur) {
            Ok(())
        } else {
            Err(close())
        }
    }

    /// Arrête toutes les exécutions : arrêt d'urgence, archivage, fermeture.
    pub(crate) fn arreter_les_flux(&self) {
        for e in self.flux.vivantes() {
            e.arreter();
        }
    }

    /// À l'ouverture : ce que l'arrêt de Binome a coupé est dit interrompu.
    pub(crate) fn reprendre_les_flux(&self) {
        self.chat().relier(self.me.clone());
        if self.lecture_seule() {
            return;
        }
        let coupees = self.journal().flux_en_cours().unwrap_or_default();
        for rangee in coupees {
            if let Ok(mut r) = serde_json::from_str::<Recit>(&rangee.json) {
                r.fermer(Etat::Interrompue, None);
                self.ranger_recit(&r, rangee.flux.starts_with(ESSAI), u32::MAX);
            }
        }
        // Un flux supprimé gardait ses exécutions : la suppression s'annule.
        let fiches = self.fiches_flux();
        let ids: Vec<&str> = fiches.iter().map(|f| f.id.as_str()).collect();
        if let Err(e) = self.journal().flux_ne_garder_que(&ids) {
            tracing::warn!("exécutions de flux supprimés : {e}");
        }
        self.ranger_les_adresses(&ids);
        self.suivre_les_versions();
        self.chat().retirer_les_jetables();
        self.flux_changes();
    }

    /// L'humain valide le flux qu'un agent a écrit.
    pub(crate) fn valider_flux(&self, actor: &Actor, reference: &str) -> Result<(), String> {
        let f = self.fiche_flux(reference)?;
        if !f.a_valider {
            return Ok(());
        }
        self.edit(actor, tr!("flux validé"), |d| {
            doc::signer(d, &f.id, None, false)
        })
        .map_err(|e| e.to_string())?;
        if let Some(agent) = &f.auteur {
            self.chat().flux_valide(agent, &f.flux.nom);
        }
        Ok(())
    }
}

/// Toute la vie d'une exécution : sa place, ses étapes, sa fin.
async fn vivre(room: Arc<Room>, e: Arc<Execution>) {
    let reglages = room.chat().effective_project();
    let (places, minutes) = reglages.map_or((1, 60), |r| (r.flow_limit, r.flow_minutes));
    let fin = tokio::select! {
        () = e.arretee() => Fin::sans(Etat::Arretee, None),
        () = attendre_place(&room, &e, places) => {
            room.annoncer_flux(&e);
            let budget = Budget::de(Duration::from_secs(u64::from(minutes) * 60));
            tokio::select! {
                () = e.arretee() => Fin::sans(Etat::Arretee, None),
                fin = execution::derouler(&room, &e) => fin,
                () = trop_long(&e, budget) => {
                    let texte = tr!("Le flux a dépassé {minutes} minutes (réglage « Durée d'un flux »).");
                    Fin::sans(Etat::Echouee, Some(texte))
                }
            }
        }
    };
    e.finir(fin, &room.chat().masque());
    room.noter_la_fin(&e.flux);
    room.flux.vivantes.lock().unwrap().retain(|x| x.id != e.id);
    room.ranger_flux(&e);
    room.annoncer_flux(&e);
    room.flux.appeler_les_suivants();
    room.flux_fini(&e);
}

async fn attendre_place(room: &Room, e: &Execution, max: u32) {
    loop {
        let suivant = room.flux.place.notified();
        tokio::pin!(suivant);
        // Inscrit avant de regarder : une place libérée entre les deux compte.
        suivant.as_mut().enable();
        if room.flux.prendre_place(e, max) {
            return;
        }
        suivant.await;
    }
}

async fn trop_long(e: &Execution, mut budget: Budget) {
    let mut avant = Instant::now();
    loop {
        tokio::time::sleep(TIC).await;
        let maintenant = Instant::now();
        if budget.passe(maintenant - avant, e.suspendue()) {
            return;
        }
        avant = maintenant;
    }
}

/// Le flux a-t-il ce déclencheur, est-il en service ?
impl Room {
    /// Un flux en service attend-il ce déclencheur ?
    pub(crate) fn flux_attend(&self, genre: impl Fn(&declencheurs::Declencheur) -> bool) -> bool {
        self.fiches_flux().iter().any(|f| a_declencheur(f, &genre))
    }

    /// Les flux en service qui attendent ce déclencheur.
    pub(crate) fn flux_en_attente(
        &self,
        genre: impl Fn(&declencheurs::Declencheur) -> bool,
    ) -> Vec<String> {
        let fiches = self.fiches_flux().into_iter();
        fiches
            .filter(|f| a_declencheur(f, &genre))
            .map(|f| f.id)
            .collect()
    }
}

fn a_declencheur(f: &Fiche, genre: impl Fn(&declencheurs::Declencheur) -> bool) -> bool {
    f.actif && declencheurs::du_flux(&f.flux).iter().any(genre)
}

/// Une salle sans agent, pour les tests ; le dossier doit lui survivre.
#[cfg(test)]
pub(crate) fn salle_d_essai() -> (tempfile::TempDir, Arc<Room>) {
    let dossier = tempfile::tempdir().unwrap();
    let store = binome_store::Store::open(dossier.path()).unwrap();
    let projet = store.create_project("P").unwrap().id;
    let room = crate::AppState::new(store, "jeton").room(&projet).unwrap();
    (dossier, room)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_works_while_one_of_its_flows_runs() {
        let (_d, room) = salle_d_essai();
        assert!(!room.flux.en_marche() && !room.en_travail());
        let depart = Depart {
            flux: "f".into(),
            definition: livres::livres().remove(0).1,
            contexte: Map::new(),
            origine: Origine::de("main", ""),
            parent: None,
            profondeur: 0,
            bloque: None,
            hors_file: false,
            essai: false,
            rejeu: None,
            pas: false,
            web: false,
        };
        let e = Execution::nouvelle(depart, &room.chat().masque());
        room.flux.vivantes.lock().unwrap().push(e);
        assert!(room.flux.en_marche() && room.en_travail());
    }

    #[test]
    fn a_shipped_flow_goes_to_the_first_agent_of_the_human() {
        let (_d, room) = salle_d_essai();
        let agent = |nom: &str, parent: Option<&str>| -> binome_store::ProjectAgent {
            let v = json!({ "id": nom, "name": nom, "harness": "x", "spawnedBy": parent });
            serde_json::from_value(v).unwrap()
        };
        let agents = vec![agent("Aide", Some("Ada")), agent("Ada", None)];
        assert!(agents[0].de_passage() && !agents[1].de_passage());
        let store = room.chat().store();
        store
            .update_project(&room.id, |p| p.agents = agents)
            .unwrap();
        let f = room.flux_livre("Débat").unwrap();
        assert_eq!(f.id, "debat");
        let mut siens = f.flux.noeuds.iter().filter(|n| n.sorte == Sorte::Agent);
        assert_eq!(siens.next().unwrap().texte("agent"), "Ada");
        assert!(room.flux_livre("inconnu").is_none());
    }
}
