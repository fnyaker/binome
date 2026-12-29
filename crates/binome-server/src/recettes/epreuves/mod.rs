//! Montrer d'abord, tester ensuite (voir `docs/apercu.md` § 6) : une version
//! montrée à l'humain est testée en arrière-plan, sur une copie figée du
//! dossier de travail. S'il la rejette, les tests s'arrêtent ; s'ils échouent,
//! l'agent corrige ; bonne et testée, elle est prête à commiter.

pub(crate) mod api;
pub(crate) mod copie;
mod detection;
mod qualite;
mod releve;

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use binome_core::Actor;
use binome_core::essais::Releves;
use binome_core::protocol::{ApprovalKind, ChoixAvis, ServerMsg};
use binome_core::recettes::{MONTRER, Recette, Recettes, TESTER, TESTER_VITE};
use binome_langue::{dire, texte, tr};
use binome_store::Store;
use binome_store::apercus::{
    AvisRendu, EtatDetection, EtatTests, MAX_VERSIONS, Tests, Variante, VersionMontree,
};
use binome_store::settings::PreviewTests;

use super::avis::Reponse;
use super::execution::{self, Etat, Execution};
use crate::chat::Instance;
use crate::chat::now_rfc3339;
use crate::room::{ENGINE_CONN, Room};

/// Où vit la copie figée d'un projet ; elle se refait.
pub(crate) fn dossier_copie(store: &Store, projet: &str) -> PathBuf {
    store.root().join(".epreuves").join(projet)
}

/// Les versions montrées d'une salle, et les tests qui tournent.
#[derive(Default)]
pub(super) struct Epreuves {
    table: Mutex<Table>,
    annonce: Mutex<()>,
    qualite: Mutex<()>,
    /// Une copie, donc une épreuve à la fois : la suivante attend que la
    /// précédente ait tout arrêté.
    copie: Arc<tokio::sync::Mutex<()>>,
}

#[derive(Default)]
struct Table {
    /// Lues au premier besoin, la plus récente d'abord.
    versions: Option<Vec<VersionMontree>>,
    course: Option<Course>,
    /// Les derniers tests lancés, pour leur journal.
    derniers: Option<(String, Arc<Execution>)>,
    /// Les tests du projet, lus pour la version de cet id.
    releve: Option<(String, Releves)>,
    /// Ce qu'ont donné les tests sur un code donné, par son empreinte.
    passages: HashMap<u64, bool>,
    /// Le code changé de la version dont la copie a réussi les tests.
    avant: Option<(String, detection::Avant)>,
    /// Des défauts en train d'être essayés sur la copie.
    eprouvee: Option<detection::Eprouvee>,
}

/// Les tests d'une version, de la copie à la fin.
struct Course {
    version: String,
    arret: Arc<AtomicBool>,
    execution: Option<Arc<Execution>>,
    /// Celle du code et de la commande, une fois la copie faite.
    empreinte: Option<u64>,
    /// L'agent qui les a demandés lui-même : il veut savoir s'ils réussissent.
    prevenir: bool,
}

/// Pourquoi des tests s'arrêtent.
const REJETEE: &str = texte!("Tu as rejeté cette version.");
const REMPLACEE: &str = texte!("Une version plus récente est montrée.");
const FERMEE: &str = texte!("Binome s'est fermé avant la fin.");
pub(super) const ARRETES: &str = texte!("Arrêtés à la demande.");

impl Table {
    fn versions(&mut self) -> &mut Vec<VersionMontree> {
        self.versions.get_or_insert_default()
    }

    fn trouver(&mut self, id: &str) -> Option<&mut VersionMontree> {
        self.versions().iter_mut().find(|v| v.id == id)
    }

    /// Arrête les tests en cours, et l'essai de défauts ; `false` : aucun test
    /// ne tournait.
    fn couper(&mut self, raison: &str) -> bool {
        self.couper_detection();
        let Some(c) = self.course.take() else {
            return false;
        };
        c.arret.store(true, Ordering::Relaxed);
        if let Some(e) = &c.execution {
            e.arreter();
        }
        if let Some(v) = self.trouver(&c.version) {
            v.tests.etat = EtatTests::Coupes;
            v.tests.raison = raison.into();
        }
        true
    }

    /// Range une version neuve. Au-delà de `limite` versions sans avis, elle
    /// remplace la plus récente d'entre elles.
    fn montrer(&mut self, v: VersionMontree, limite: usize) {
        let en_attente = self.en_attente();
        let trop = (en_attente.len() + 1).saturating_sub(limite);
        for id in en_attente.into_iter().take(trop) {
            if self.course.as_ref().is_some_and(|c| c.version == id) {
                self.couper(dire(REMPLACEE));
            }
            self.versions().retain(|v| v.id != id);
        }
        self.versions().insert(0, v);
        self.versions().truncate(MAX_VERSIONS);
    }

    /// Les derniers tests de `version` ; `Some(None)` : leur copie se prépare,
    /// ils n'ont encore rien écrit.
    fn derniers_de(&self, version: &str) -> Option<Option<Arc<Execution>>> {
        let course = self.course.as_ref().filter(|c| c.version == version);
        if course.is_some_and(|c| c.execution.is_none()) {
            return Some(None);
        }
        let siens = self.derniers.as_ref().filter(|(v, _)| v == version);
        siens.map(|(_, e)| Some(Arc::clone(e)))
    }

    /// Les versions que l'humain n'a pas encore jugées, la plus récente d'abord.
    fn en_attente(&mut self) -> Vec<String> {
        let sans_avis = self.versions().iter().filter(|v| v.avis.is_none());
        sans_avis.map(|v| v.id.clone()).collect()
    }
}

fn mot(choix: ChoixAvis) -> &'static str {
    match choix {
        ChoixAvis::Bon => "bon",
        ChoixAvis::Changer => "changer",
        ChoixAvis::Annuler => "annuler",
    }
}

fn est_bonne(v: &VersionMontree) -> bool {
    v.avis.as_ref().is_some_and(|a| a.choix == "bon")
}

/// Ce que l'agent apprend à la fin des tests de sa version ; `prevenir` : il
/// les a demandés lui-même.
fn a_la_fin(v: &VersionMontree, prevenir: bool, raison: &str) -> Option<String> {
    Some(match v.tests.etat {
        EtatTests::Echoues => echec(v),
        EtatTests::Reussis if v.reculs_a_voir() => qualite::reculs(v),
        EtatTests::Reussis if est_bonne(v) => {
            tr!("Les tests complets ont réussi et l'humain a trouvé cette version bonne : elle est prête à commiter.").into()
        }
        EtatTests::Reussis if prevenir => {
            tr!("Les tests complets de la version montrée ont réussi. L'avis de l'humain manque encore.").into()
        }
        EtatTests::Reussis if v.tests.instables => dire(qualite::INSTABLES).into(),
        EtatTests::Absents if prevenir => {
            tr!("Les tests complets n'ont pas pu partir : {raison}")
        }
        _ => return None,
    })
}

/// Ce que l'agent lit quand les tests de sa version ont échoué.
fn echec(v: &VersionMontree) -> String {
    let suite = if est_bonne(v) {
        tr!("L'humain a déjà trouvé cette version bonne")
    } else {
        tr!("L'humain regarde peut-être encore cette version")
    };
    let echec = tr!(
        "Les tests complets de la version montrée ont échoué (recette « {TESTER} », sur une copie figée du code). {suite} : corrige sans changer ce qu'il voit, sans retirer ni affaiblir un test, puis relance-les avec tester_version. Si l'aspect doit changer, montre une nouvelle version avec demander_avis.\n\n{}",
        v.tests.resume
    );
    if v.tests.instables {
        return format!("{}\n\n{echec}", dire(qualite::INSTABLES));
    }
    echec
}

impl Room {
    fn epreuves<T>(&self, f: impl FnOnce(&mut Table) -> T) -> T {
        let mut t = self.atelier.epreuves.table.lock().unwrap();
        if t.versions.is_none() {
            let mut lues = self.chat().store().versions_montrees(&self.id);
            for v in &mut lues {
                if v.tests.etat == EtatTests::EnCours {
                    v.tests.etat = EtatTests::Coupes;
                    v.tests.raison = dire(FERMEE).into();
                }
                if let Some(d) = &mut v.detection
                    && d.etat == EtatDetection::EnCours
                {
                    d.etat = EtatDetection::Coupee;
                }
            }
            t.versions = Some(lues);
        }
        f(&mut t)
    }

    /// Change les versions, les garde sur le disque et les annonce.
    fn changer_epreuves<T>(&self, f: impl FnOnce(&mut Table) -> T) -> T {
        // Une annonce à la fois, dans l'ordre des changements.
        let _tour = self.atelier.epreuves.annonce.lock().unwrap();
        let (rendu, versions) = self.epreuves(|t| (f(t), t.versions().clone()));
        if !self.lecture_seule()
            && let Err(e) = self
                .chat()
                .store()
                .garder_versions_montrees(&self.id, &versions)
        {
            tracing::warn!("versions montrées non gardées : {e}");
        }
        self.broadcast_json(ENGINE_CONN, &message(&versions));
        rendu
    }

    /// Les versions montrées, la plus récente d'abord.
    pub(crate) fn montrees(&self) -> Vec<VersionMontree> {
        self.epreuves(|t| t.versions().clone())
    }

    /// Les versions montrées pour qui se connecte ; rien s'il n'y en a pas.
    pub(crate) fn montrees_msg(&self) -> Option<ServerMsg> {
        let versions = self.epreuves(|t| t.versions().clone());
        (!versions.is_empty()).then(|| message(&versions))
    }

    /// La dernière version de `recette` encore sans avis.
    pub(super) fn version_a_voir(&self, recette: &str) -> Option<VersionMontree> {
        self.epreuves(|t| {
            let mut v = t.versions().iter();
            v.find(|v| v.avis.is_none() && v.recette == recette)
                .cloned()
        })
    }

    /// Arrête les tests en arrière-plan ; tournaient-ils ?
    pub(super) fn couper_epreuve(&self, raison: &str) -> bool {
        if self.epreuves(|t| t.course.is_none() && t.eprouvee.is_none()) {
            return false;
        }
        self.changer_epreuves(|t| t.couper(raison))
    }

    /// Ce qui tourne, pour attendre sa fin avant de quitter.
    pub(super) fn epreuves_en_cours(&self) -> Vec<Arc<Execution>> {
        self.epreuves(|t| {
            let tests = t.course.as_ref().and_then(|c| c.execution.clone());
            let essai = t.eprouvee.as_ref().and_then(|e| e.execution.clone());
            tests.into_iter().chain(essai).collect()
        })
    }

    /// Une nouvelle version est montrée : la ranger, lancer ses tests. Rend son
    /// id et ce que l'agent doit en savoir.
    pub(super) async fn montrer_version(
        &self,
        agent: (&Instance, &str),
        recette: &str,
        question: &str,
        variantes: Vec<Variante>,
    ) -> (VersionMontree, String) {
        let reglages = self.chat().effective_project();
        let (quand_tester, limite) = reglages.map_or((PreviewTests::Off, 1), |r| {
            (r.preview_tests, r.preview_pending as usize)
        });
        let version = VersionMontree {
            id: binome_core::new_id(),
            quand: now_rfc3339(),
            recette: recette.into(),
            agent: agent.0.cle(),
            nom: agent.1.into(),
            question: question.into(),
            avis: None,
            tests: Tests::default(),
            image: false,
            variantes,
            reculs: Vec::new(),
            reculs_vus: false,
            creux: Vec::new(),
            nombre: 0,
            detection: None,
        };
        let id = version.id.clone();
        let a_choisir = !version.variantes.is_empty();
        let montree = version.clone();
        self.arreter_flux_de_version();
        let en_attente = self.changer_epreuves(|t| {
            t.montrer(version, limite);
            t.en_attente().len()
        });
        if !a_choisir {
            self.relever_tests(&id).await;
        }
        let tests = match quand_tester {
            // Le code va changer : seule la variante gardée se testera.
            _ if a_choisir => {
                self.sans_tests(&id, "");
                tr!("L'humain choisit une variante ; les tests complets partiront quand tu montreras le résultat.").into()
            }
            PreviewTests::Off => {
                self.sans_tests(&id, "");
                String::new()
            }
            PreviewTests::After => {
                tr!("Les tests complets partiront quand l'humain l'aura trouvée bonne.").into()
            }
            PreviewTests::Now => match self.tester_seul(&id, agent.0).await {
                EtatTests::EnCours => tr!("Les tests complets tournent en arrière-plan, sur une copie figée du code : tu seras prévenu s'ils échouent.").into(),
                EtatTests::Accord => tr!("Les tests complets partiront quand l'humain aura accepté leur commande dans la carte.").into(),
                _ => tr!("Rien ne la teste : {}", self.raison(&id)),
            },
        };
        if !a_choisir {
            self.flux_de_version(agent.1, &id, recette, question);
        }
        let suite = if en_attente < limite {
            tr!(
                "Tu peux commencer la suite sans attendre : l'humain verra cette version à son retour."
            )
        } else {
            tr!(
                "Finis ton tour sans commencer autre chose : la réponse de l'humain t'arrivera dans le fil."
            )
        };
        let morceaux: Vec<&str> = [tests.as_str(), suite]
            .into_iter()
            .filter(|m| !m.is_empty())
            .collect();
        (montree, morceaux.join(" "))
    }

    fn raison(&self, id: &str) -> String {
        self.epreuves(|t| {
            t.trouver(id)
                .map(|v| v.tests.raison.clone())
                .unwrap_or_default()
        })
    }

    fn sans_tests(&self, id: &str, raison: &str) {
        self.changer_epreuves(|t| {
            if let Some(v) = t.trouver(id) {
                v.tests = Tests {
                    etat: EtatTests::Absents,
                    raison: raison.into(),
                    ..Tests::default()
                };
            }
        });
    }

    /// Lance les tests sans que personne ne l'ait demandé. Sur le PC, une
    /// commande que l'humain n'a pas acceptée l'attend dans la carte.
    async fn tester_seul(&self, id: &str, agent: &Instance) -> EtatTests {
        let permis = match self.chat().moteur_des_recettes(Some(agent)).await {
            Ok(moteur) => moteur.is_some() || self.chat().accorde(agent, ApprovalKind::Permission),
            Err(raison) => {
                self.sans_tests(id, &raison);
                return EtatTests::Absents;
            }
        };
        if permis {
            return match self.lancer_epreuve(id, Some(agent), false) {
                Ok(()) => EtatTests::EnCours,
                Err(raison) => {
                    self.sans_tests(id, &raison);
                    EtatTests::Absents
                }
            };
        }
        match self.recette_tester() {
            Ok((_, recette)) => {
                self.changer_epreuves(|t| {
                    if let Some(v) = t.trouver(id) {
                        v.tests.etat = EtatTests::Accord;
                        v.tests.commande = recette.commande;
                    }
                });
                EtatTests::Accord
            }
            Err(raison) => {
                self.sans_tests(id, &raison);
                EtatTests::Absents
            }
        }
    }

    /// Les tests complets, précédés des plus rapides s'il y en a.
    fn recette_tester(&self) -> Result<(Recettes, Recette), String> {
        let sans = || tr!("le projet n'a pas de recette « {TESTER} ».");
        let recettes = self.recettes()?.ok_or_else(sans)?;
        let r = recettes.recettes.get(TESTER).cloned().ok_or_else(sans)?;
        if r.serveur {
            return Err(tr!(
                "la recette « {TESTER} » est un serveur, elle ne finit pas."
            ));
        }
        let r = match recettes.recettes.get(TESTER_VITE) {
            Some(vite) => vite.puis(&r)?,
            None => r,
        };
        Ok((recettes, r))
    }

    /// Teste la version `id` sur une copie figée, pour `agent` ou pour
    /// l'humain. Les tests qui tournaient s'arrêtent.
    fn lancer_epreuve(
        &self,
        id: &str,
        agent: Option<&Instance>,
        prevenir: bool,
    ) -> Result<(), String> {
        if self.lecture_seule() {
            return Err(tr!("Le projet est ouvert en lecture seule.").into());
        }
        if self.is_closed() || self.chat().is_archived() {
            return Err(dire(super::ARCHIVE).into());
        }
        let (recettes, recette) = self.recette_tester()?;
        let arret = Arc::new(AtomicBool::new(false));
        self.changer_epreuves(|t| {
            const PERDUE: &str = texte!("Cette version n'est plus gardée.");
            if !t.trouver(id).ok_or(dire(PERDUE))?.variantes.is_empty() {
                return Err(
                    tr!("Garde une seule variante, puis montre-la avec demander_avis.").into(),
                );
            }
            t.couper(dire(REMPLACEE));
            t.avant = None;
            let v = t.trouver(id).ok_or(dire(PERDUE))?;
            v.detection = None;
            v.tests = Tests {
                etat: EtatTests::EnCours,
                commande: recette.commande.clone(),
                ..Tests::default()
            };
            t.course = Some(Course {
                version: id.into(),
                arret: Arc::clone(&arret),
                execution: None,
                empreinte: None,
                prevenir,
            });
            Ok::<(), String>(())
        })?;
        let depart = Depart {
            version: id.into(),
            agent: agent.cloned(),
            recettes,
            recette,
            arret,
        };
        let copie = Arc::clone(&self.atelier.epreuves.copie);
        let me = self.me.clone();
        tokio::spawn(async move {
            let _tour = copie.lock().await;
            if let Err(raison) = depart.courir(&me).await
                && let Some(room) = me.upgrade()
            {
                room.epreuve_finie(&depart.arret, None, &raison);
            }
        });
        Ok(())
    }

    /// Les tests d'une version sont finis, ou n'ont pas pu partir (`raison`).
    fn epreuve_finie(&self, arret: &Arc<AtomicBool>, e: Option<&Execution>, raison: &str) {
        let fini = self.changer_epreuves(|t| {
            // Coupés : c'est déjà dit.
            let c = t.course.take_if(|c| Arc::ptr_eq(&c.arret, arret))?;
            let v = t.trouver(&c.version)?;
            v.tests.raison = raison.into();
            v.tests.etat = match e.map(|e| e.etat()) {
                None => EtatTests::Absents,
                Some(Etat::Reussie) => EtatTests::Reussis,
                Some(Etat::Arretee) => EtatTests::Coupes,
                Some(_) => EtatTests::Echoues,
            };
            if let Some(e) = e {
                v.tests.duree = Some(e.duree().as_secs_f64());
                v.tests.resume = e.resume();
            }
            let mut v = v.clone();
            if let Some(empreinte) = c.empreinte {
                v.tests.instables = t.passer(empreinte, v.tests.etat);
                t.trouver(&c.version)?.tests.instables = v.tests.instables;
            }
            Some((v, c.prevenir))
        });
        let Some((v, prevenir)) = fini else {
            return;
        };
        self.mesurer(&v);
        if v.tests.etat == EtatTests::Reussis {
            self.eprouver_seul(&v.id);
        }
        let Some(texte) = a_la_fin(&v, prevenir, raison) else {
            return;
        };
        // Compté comme un échange entre agents : un agent qui échoue et relance
        // sans fin finit par s'arrêter.
        self.chat()
            .deliver_relais(&Actor::system(), &texte, &[Instance::de_cle(&v.agent)]);
    }

    /// L'humain a donné son avis sur `recette` : il vaut pour toutes ses
    /// versions en attente. Rend ce que le message à l'agent en dit.
    pub(super) async fn juger_versions(
        &self,
        recette: &str,
        reponse: Reponse<'_>,
        texte: &str,
    ) -> String {
        let Reponse {
            choix,
            variante,
            bug,
        } = reponse;
        let avis = AvisRendu {
            choix: mot(choix).into(),
            texte: texte.trim().into(),
            quand: now_rfc3339(),
        };
        let rejet = choix != ChoixAvis::Bon;
        let flux = rejet && self.arreter_flux_de_version();
        let jugee = self.changer_epreuves(|t| {
            let siennes = |v: &VersionMontree| v.recette == recette;
            // Sans version en attente, il change d'avis sur la dernière.
            let premiere = t
                .versions()
                .iter()
                .position(|v| siennes(v) && v.avis.is_none())
                .or_else(|| t.versions().iter().position(siennes))?;
            let id = t.versions()[premiere].id.clone();
            for v in t.versions() {
                if v.id == id || siennes(v) && v.avis.is_none() {
                    v.avis = Some(avis.clone());
                }
            }
            let coupes = rejet && t.couper(dire(REJETEE));
            let v = t.trouver(&id)?;
            for x in &mut v.variantes {
                x.choisie = !rejet && variante == Some(x.id.as_str());
            }
            Some((v.clone(), coupes))
        });
        let Some((v, coupes)) = jugee else {
            return String::new();
        };
        if rejet {
            let mut suite = String::new();
            if coupes || flux {
                suite.push_str(tr!(
                    " Les tests qui tournaient sur cette version sont arrêtés."
                ));
            }
            if bug {
                suite.push_str(self.noter_echappe(texte));
            }
            return suite;
        }
        self.connaitre_tests();
        if let Some(x) = v.variantes.iter().find(|x| x.choisie) {
            self.reprendre_image(&v.id, &x.id);
            return tr!(
                " Je garde la variante « {} » : retire les autres du code, puis montre-moi le résultat.",
                x.nom
            );
        }
        let etat = match v.tests.etat {
            EtatTests::ApresAvis => self.tester_seul(&v.id, &Instance::de_cle(&v.agent)).await,
            EtatTests::Reussis => {
                self.eprouver_seul(&v.id);
                EtatTests::Reussis
            }
            etat => etat,
        };
        suite_du_bon(etat, v.reculs_a_voir()).into()
    }

    /// L'image de la variante gardée devient celle de la version.
    fn reprendre_image(&self, version: &str, variante: &str) {
        let lue = self.chat().store().image_montree(&self.id, variante);
        if let Some(png) = lue.ok().and_then(|p| std::fs::read(p).ok()) {
            self.garder_image(version, &png);
        }
    }

    /// Garde l'image d'une version montrée, ou d'une variante.
    pub(super) fn garder_image(&self, id: &str, png: &[u8]) {
        self.changer_epreuves(|t| {
            let mut toutes = t.versions().iter_mut();
            let drapeau = toutes.find_map(|v| {
                if v.id == id {
                    return Some(&mut v.image);
                }
                let x = v.variantes.iter_mut().find(|x| x.id == id)?;
                Some(&mut x.image)
            });
            let Some(drapeau) = drapeau else { return };
            let ecrite = self
                .chat()
                .store()
                .image_montree(&self.id, id)
                .and_then(|p| Ok(std::fs::write(p, png)?));
            *drapeau = ecrite.is_ok();
        });
    }

    /// Outil `tester_version` : l'agent a corrigé, les tests repartent sur le
    /// code d'aujourd'hui.
    pub(super) async fn tester_version(&self, agent: &Instance) -> Result<String, String> {
        let derniere = self.epreuves(|t| t.versions().first().cloned());
        let v = derniere.ok_or(tr!("Aucune version montrée : commence par demander_avis."))?;
        if v.avis.is_some() && !est_bonne(&v) {
            return Err(tr!("L'humain a rejeté la dernière version : montre la nouvelle avec demander_avis, ses tests partiront avec elle.").into());
        }
        let (_, recette) = self.recette_tester()?;
        let chat = self.chat();
        if chat.moteur_des_recettes(Some(agent)).await?.is_none() {
            let titre = tr!("Lancer « {TESTER} » : {}", recette.commande);
            chat.approve(agent, ApprovalKind::Permission, &titre)
                .await?;
            if self.recette_tester()?.1 != recette {
                return Err(tr!("La recette a changé entre-temps : relance.").into());
            }
        }
        self.relever_tests(&v.id).await;
        self.lancer_epreuve(&v.id, Some(agent), true)?;
        Ok(tr!("Les tests complets repartent sur une copie figée du code actuel. Finis ton tour : tu seras prévenu du résultat.").into())
    }

    /// Un agent veut pousser : la dernière version montrée doit avoir passé ses
    /// tests. `Ok` : ce que l'humain doit savoir d'elle, s'il y a à dire.
    pub(crate) fn version_avant_envoi(&self) -> Result<Option<&'static str>, String> {
        let Some(v) = self.epreuves(|t| t.versions().first().cloned()) else {
            return Ok(None);
        };
        if let Some(flux) = self.flux_de_version_en_cours() {
            return Err(tr!(
                "Le flux « {flux} » travaille encore sur la dernière version montrée : attends qu'il ait fini."
            ));
        }
        avant_envoi(&v)
    }
}

/// Ce que l'agent lit après « c'est bon », selon ses tests ; `reculs` : il en
/// manque, ou ils ont changé.
fn suite_du_bon(etat: EtatTests, reculs: bool) -> &'static str {
    match etat {
        EtatTests::Reussis if reculs => {
            tr!(
                " Les tests complets ont réussi, mais il en manque ou ils ont changé : attends que je l'aie accepté dans la carte."
            )
        }
        EtatTests::Reussis => tr!(" Les tests complets ont réussi : elle est prête à commiter."),
        EtatTests::EnCours => {
            tr!(
                " Les tests complets tournent encore : attends leur résultat avant de commiter, il t'arrivera ici."
            )
        }
        EtatTests::Echoues => {
            tr!(
                " Mais les tests complets ont échoué : corrige sans changer ce que je vois, puis relance-les avec tester_version."
            )
        }
        _ => "",
    }
}

/// La dernière version montrée laisse-t-elle partir le code ?
fn avant_envoi(v: &VersionMontree) -> Result<Option<&'static str>, String> {
    match v.tests.etat {
            EtatTests::EnCours => Err(tr!("Les tests complets de la dernière version montrée tournent encore : attends leur résultat, il t'arrivera dans le fil.").into()),
            EtatTests::Echoues => Err(tr!("Les tests complets de la dernière version montrée ont échoué : corrige, puis relance-les avec tester_version.").into()),
            _ if v.reculs_a_voir() => Err(tr!("Des tests ont été retirés ou changés depuis la dernière bonne version : l'humain doit l'accepter dans la carte Aperçu, ou remets-les.").into()),
            EtatTests::Reussis if est_bonne(v) => Ok(None),
            _ if v.avis.is_none() => Ok(Some(tr!("Tu n'as pas encore donné ton avis sur la dernière version montrée."))),
            _ if !est_bonne(v) => Ok(Some(tr!("Tu as rejeté la dernière version montrée."))),
            _ => Ok(Some(tr!("La dernière version montrée n'a pas été testée jusqu'au bout."))),
        }
}

fn message(versions: &[VersionMontree]) -> ServerMsg {
    let json = |v| serde_json::to_value(v).expect("une version s'écrit");
    ServerMsg::Montrees {
        versions: versions.iter().map(json).collect(),
    }
}

/// Le nom d'un aperçu dans une phrase.
pub(super) fn nom_apercu(recette: &str) -> String {
    if recette == MONTRER {
        tr!("l'aperçu").to_string()
    } else {
        tr!("l'aperçu « {recette} »")
    }
}

/// Des tests prêts à partir.
struct Depart {
    version: String,
    agent: Option<Instance>,
    recettes: Recettes,
    recette: Recette,
    arret: Arc<AtomicBool>,
}

impl Depart {
    /// Fige le code, lance les tests et attend leur fin.
    async fn courir(&self, me: &Weak<Room>) -> Result<(), String> {
        const FERME: &str = texte!("Le projet est fermé.");
        let (source, cible) = {
            let room = me.upgrade().ok_or(dire(FERME))?;
            let racines = room.racines_recettes()?;
            let cible = dossier_copie(room.chat().store(), &room.id);
            (racines.travail().to_path_buf(), cible)
        };
        let (arret, vers) = (Arc::clone(&self.arret), cible.clone());
        let copie = tokio::task::spawn_blocking(move || {
            copie::figer(&source, &vers, copie::BORNES, &arret)
        });
        let code = copie.await.map_err(|e| e.to_string())??;
        let mut empreinte = DefaultHasher::new();
        (code, &self.recette.commande).hash(&mut empreinte);
        let empreinte = empreinte.finish();
        // Avant les tests : l'agent peut commiter pendant qu'ils tournent.
        let garder = detection::a_eprouver;
        let avant = {
            let room = me.upgrade().ok_or(dire(FERME))?;
            room.avant_les_changements(garder, detection::FICHIERS_MAX)
                .await
        };
        let changes = avant.iter().flatten().map(|(f, _)| f.clone());
        let e = Execution::nouvelle(
            TESTER,
            self.recette.sur(&changes.collect::<Vec<_>>()),
            self.agent.as_ref(),
            Some(cible),
        );
        {
            let room = me.upgrade().ok_or(dire(FERME))?;
            let tient = room.epreuves(|t| {
                let c = t
                    .course
                    .as_mut()
                    .filter(|c| Arc::ptr_eq(&c.arret, &self.arret));
                let tient = c
                    .map(|c| {
                        c.execution = Some(Arc::clone(&e));
                        c.empreinte = Some(empreinte);
                    })
                    .is_some();
                if tient {
                    t.derniers = Some((self.version.clone(), Arc::clone(&e)));
                }
                tient
            });
            if !tient {
                return Ok(());
            }
            execution::demarrer(me.clone(), Arc::clone(&e), self.recettes.clone(), None);
        }
        e.finie().await;
        if let Some(room) = me.upgrade() {
            room.epreuves(|t| t.avant = Some((self.version.clone(), avant)));
            room.epreuve_finie(&self.arret, Some(&e), "");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_store::apercus::Detection;
    use serde_json::json;

    fn version(id: &str, choix: Option<&str>) -> VersionMontree {
        let avis = choix.map(|c| json!({ "choix": c, "texte": "", "quand": "" }));
        serde_json::from_value(json!({
            "id": id, "quand": "", "recette": "montrer", "agent": "a1", "nom": "A",
            "question": "", "avis": avis,
        }))
        .unwrap()
    }

    #[test]
    fn the_agent_only_hears_what_it_must_act_on() {
        let dit = |etat, choix, instables, prevenir| {
            let mut v = version("v", choix);
            v.tests.etat = etat;
            v.tests.instables = instables;
            a_la_fin(&v, prevenir, "plus de place").unwrap_or_default()
        };
        use EtatTests::{Absents, Coupes, Reussis};
        assert!(dit(Reussis, Some("bon"), true, true).contains("prête à commiter"));
        assert!(dit(Reussis, None, true, true).contains("L'avis de l'humain manque encore"));
        assert_eq!(dit(Reussis, None, true, false), qualite::INSTABLES);
        assert_eq!(dit(Reussis, None, false, false), "");
        assert!(dit(Absents, None, false, true).ends_with("pas pu partir : plus de place"));
        assert_eq!(dit(Absents, None, false, false), "");
        assert_eq!(dit(Coupes, None, true, true), "");
    }

    #[test]
    fn a_good_opinion_says_where_the_tests_are() {
        use EtatTests::{Absents, Echoues, EnCours, Reussis};
        assert!(suite_du_bon(Reussis, false).ends_with("elle est prête à commiter."));
        assert!(suite_du_bon(Reussis, true).contains("il en manque"));
        assert!(suite_du_bon(EnCours, true).contains("tournent encore"));
        assert!(suite_du_bon(Echoues, true).contains("ont échoué"));
        assert_eq!(suite_du_bon(Absents, true), "");
    }

    #[test]
    fn code_leaves_only_with_a_version_that_does_not_forbid_it() {
        let v = |etat, choix| {
            let mut v = version("v", choix);
            v.tests.etat = etat;
            avant_envoi(&v)
        };
        use EtatTests::{Absents, Echoues, EnCours, Reussis};
        assert!(v(EnCours, Some("bon")).is_err() && v(Echoues, Some("bon")).is_err());
        assert_eq!(v(Reussis, Some("bon")), Ok(None));
        let note = |etat, choix| v(etat, choix).unwrap().unwrap();
        assert!(note(Reussis, None).contains("pas encore donné ton avis"));
        assert!(note(Reussis, Some("changer")).contains("Tu as rejeté"));
        assert!(note(Absents, Some("bon")).contains("pas été testée"));
    }

    fn salle(d: &std::path::Path) -> Arc<Room> {
        let store = binome_store::Store::open(d).unwrap();
        let id = store.create_project("Appli").unwrap().id;
        let recherche = binome_agents::Search::default();
        let agents = binome_agents::Agents::with_search(d, recherche);
        let etat = crate::AppState::with_agents(store, "jeton", agents);
        etat.room(&id).unwrap()
    }

    #[tokio::test]
    async fn a_picture_belongs_to_its_own_variant() {
        let d = tempfile::tempdir().unwrap();
        let salle = salle(d.path());
        let mut v = version("v", None);
        v.variantes = ["claire", "sombre"]
            .map(|id| serde_json::from_value(json!({ "id": id, "nom": id, "chemin": "" })).unwrap())
            .into();
        // Rangée une première fois : son dossier existe.
        salle.changer_epreuves(|t| t.versions = Some(vec![v]));
        salle.garder_image("sombre", b"png");
        let v = salle.epreuves(|t| t.versions()[0].clone());
        let images = [v.image, v.variantes[0].image, v.variantes[1].image];
        assert_eq!(images, [false, false, true]);
    }

    #[tokio::test]
    async fn an_opinion_is_about_its_own_application() {
        let d = tempfile::tempdir().unwrap();
        let salle = salle(d.path());
        let mut autre = version("autre", None);
        autre.recette = "montrer-site".into();
        salle.epreuves(|t| t.versions = Some(vec![autre, version("v", None)]));
        let a_voir = || salle.version_a_voir("montrer").map(|v| v.id);
        assert_eq!(a_voir().as_deref(), Some("v"));
        let non = Reponse {
            choix: ChoixAvis::Changer,
            variante: None,
            bug: false,
        };
        salle.juger_versions("montrer", non, "").await;
        let v = salle.epreuves(|t| t.versions().clone());
        assert!(v[0].avis.is_none() && v[1].avis.is_some());
        assert_eq!(a_voir(), None);
    }

    #[tokio::test]
    async fn what_ran_when_binome_closed_was_stopped() {
        let d = tempfile::tempdir().unwrap();
        let salle = salle(d.path());
        let versions = [
            (EtatTests::EnCours, EtatDetection::EnCours),
            (EtatTests::Reussis, EtatDetection::Finie),
        ]
        .map(|(etat, essai)| {
            let mut v = version("v", None);
            v.tests.etat = etat;
            v.detection = Some(Detection {
                etat: essai,
                prevus: 0,
                essayes: 0,
                survivants: Vec::new(),
                raison: String::new(),
            });
            v
        });
        let store = salle.chat().store();
        store
            .garder_versions_montrees(&salle.id, &versions)
            .unwrap();
        let lues = salle.epreuves(|t| t.versions().clone());
        let essais: Vec<_> = lues.iter().filter_map(|v| v.detection.as_ref()).collect();
        assert_eq!(
            (lues[0].tests.etat, lues[0].tests.raison.as_str()),
            (EtatTests::Coupes, FERMEE)
        );
        assert_eq!(lues[1].tests.etat, EtatTests::Reussis);
        assert_eq!(essais[0].etat, EtatDetection::Coupee);
        assert_eq!(essais[1].etat, EtatDetection::Finie);
    }

    #[tokio::test]
    async fn a_closed_project_tests_nothing() {
        let d = tempfile::tempdir().unwrap();
        let salle = salle(d.path());
        let refus = || {
            let tests = salle.lancer_epreuve("v", None, false);
            [tests, salle.eprouver("v")].map(Result::unwrap_err)
        };
        assert!(refus().iter().all(|r| r.contains("tester")), "ouvert");
        salle.close("fermé");
        assert_eq!(refus(), [super::super::ARCHIVE; 2]);
    }

    #[tokio::test]
    async fn tests_that_never_end_are_stopped() {
        let d = tempfile::tempdir().unwrap();
        let salle = salle(d.path());
        let mut reglages = salle.chat().store().settings().unwrap();
        reglages.containers = binome_store::settings::ContainerPref::Off;
        salle.chat().store().save_settings(&reglages).unwrap();
        let dossier = d.path().join(&salle.id).join("espace-agents");
        let fichier = dossier.join(crate::recettes::FICHIER);
        std::fs::create_dir_all(fichier.parent().unwrap()).unwrap();
        let texte =
            r#"{"version":1,"recettes":{"a":{"commande":"sleep 60"},"b":{"commande":"true"}}}"#;
        std::fs::write(fichier, texte).unwrap();
        for (nom, delai, voulu) in [("a", 50, Etat::Arretee), ("b", 20_000, Etat::Reussie)] {
            let e = salle.lancer_recette(nom, None).unwrap();
            let borne = detection::borner(&e, std::time::Duration::from_millis(delai));
            let dit = tokio::time::timeout(std::time::Duration::from_secs(15), borne).await;
            assert_eq!((dit.is_ok(), e.etat()), (true, voulu), "{nom}");
        }
    }

    /// Qui affiche la qualité la relit : elle est écrite avant l'annonce.
    #[tokio::test]
    async fn a_new_measure_is_announced() {
        let d = tempfile::tempdir().unwrap();
        let salle = salle(d.path());
        let mut annonces = salle.chat().subscribe().0;
        let mut v = version("v", None);
        v.tests.etat = EtatTests::Reussis;
        v.tests.duree = Some(1.0);
        salle.mesurer(&v);
        assert!(annonces.try_recv().is_ok());
        assert_eq!(salle.chat().store().qualite(&salle.id).mesures.len(), 1);
    }

    /// Une exécution qui ne finit pas toute seule.
    fn sans_fin() -> Arc<Execution> {
        let d = serde_json::from_value(json!({ "commande": "x" })).unwrap();
        Execution::nouvelle("tester", d, None, None)
    }

    #[tokio::test]
    async fn closing_binome_waits_for_the_tests_and_the_defects() {
        let d = tempfile::tempdir().unwrap();
        let salle = salle(d.path());
        assert!(salle.epreuves_en_cours().is_empty());
        let (tests, essai) = (sans_fin(), sans_fin());
        salle.epreuves(|t| {
            t.course = Some(Course {
                version: "v".into(),
                arret: Arc::default(),
                execution: Some(Arc::clone(&tests)),
                empreinte: None,
                prevenir: false,
            });
            t.eprouvee = Some(detection::Eprouvee {
                version: "v".into(),
                arret: Arc::default(),
                execution: Some(Arc::clone(&essai)),
            });
        });
        let vues = salle.epreuves_en_cours();
        assert_eq!(vues.len(), 2);
        assert!(Arc::ptr_eq(&vues[0], &tests) && Arc::ptr_eq(&vues[1], &essai));
        let fin = salle.eteindre_recettes();
        let delai = std::time::Duration::from_millis(50);
        assert!(tokio::time::timeout(delai, fin).await.is_err(), "il attend");
        assert!(tests.arretee() && essai.arretee());
    }

    #[test]
    fn a_replaced_version_only_stops_its_own_tests() {
        for (testee, coupee) in [("bonne", false), ("vue", true)] {
            let arret = Arc::new(AtomicBool::new(false));
            let mut t = Table {
                versions: Some(vec![version("vue", None), version("bonne", Some("bon"))]),
                course: Some(Course {
                    version: testee.into(),
                    arret: Arc::clone(&arret),
                    execution: None,
                    empreinte: None,
                    prevenir: false,
                }),
                ..Table::default()
            };
            t.montrer(version("neuve", None), 1);
            let ids: Vec<&str> = t.versions().iter().map(|v| v.id.as_str()).collect();
            assert_eq!(ids, ["neuve", "bonne"]);
            assert_eq!(arret.load(Ordering::Relaxed), coupee, "{testee}");
        }
    }

    #[test]
    fn a_test_log_is_empty_until_the_tests_start() {
        let mut t = Table {
            derniers: Some(("v1".into(), sans_fin())),
            course: Some(Course {
                version: "v1".into(),
                arret: Arc::default(),
                execution: None,
                empreinte: None,
                prevenir: false,
            }),
            ..Table::default()
        };
        // La copie se prépare : ni le journal d'avant, ni « plus gardé ».
        assert!(matches!(t.derniers_de("v1"), Some(None)));
        assert!(t.derniers_de("v2").is_none());
        let e = sans_fin();
        t.derniers = Some(("v1".into(), Arc::clone(&e)));
        t.course.as_mut().unwrap().execution = Some(Arc::clone(&e));
        assert!(
            t.derniers_de("v1")
                .flatten()
                .is_some_and(|x| Arc::ptr_eq(&x, &e))
        );
        // Finis : leur journal reste.
        t.course = None;
        assert!(
            t.derniers_de("v1")
                .flatten()
                .is_some_and(|x| Arc::ptr_eq(&x, &e))
        );
        // Une autre version se prépare : le sien n'a pas bougé.
        t.course = Some(Course {
            version: "v2".into(),
            arret: Arc::default(),
            execution: None,
            empreinte: None,
            prevenir: false,
        });
        assert!(t.derniers_de("v1").flatten().is_some());
    }
}
