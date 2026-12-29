//! Le dossier d'un fil (voir `docs/partage-fils.md`) : qui en a un, quand il se
//! partage avec le projet, et ce que l'agent doit en savoir.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use binome_core::Actor;
use binome_core::protocol::{AgentState, MessageStatus};
use binome_langue::tr;
use binome_partage::{Depot, Echec, Partage, Reunion};
use binome_store::heritage::Workspace;
use binome_store::{ProjectAgent, ProjectInfo};
use serde_json::{Value, json};

use super::copies::HORS_COPIE;
use super::{Chat, Inner, Instance, MAIN_CHANNEL, State, new_message};
use crate::machines::miroirs::{a_regler, liste, restes};

/// Le dossier d'un fil, dans la définition d'une session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Dossier {
    fil: String,
    /// Celui du projet, où entre son travail.
    pub(super) projet: PathBuf,
}

/// Ce qu'on retient des dossiers de fils tant que Binome tourne.
#[derive(Default)]
pub(super) struct Partages {
    /// Par instance, ce qu'elle lira au début de son prochain tour.
    avis: HashMap<Instance, Vec<String>>,
    /// Par fil, les fichiers qui n'en partent pas, déjà dits.
    dits: HashMap<String, BTreeSet<String>>,
    /// Les fils qui travaillent dans le projet, faute de dossier.
    sans: BTreeSet<String>,
}

/// Une réunion du travail d'un fil et du projet, vue par celui qui la demande.
pub(super) struct Echange {
    /// Ce qu'il doit régler pour que son travail entre dans le projet.
    pub(super) conflits: Vec<String>,
    entres: Vec<String>,
    recus: Vec<String>,
}

/// Ces outils lisent le projet ou y agissent : le travail du fil y entre
/// d'abord.
pub(crate) fn part_du_projet(outil: &str) -> bool {
    HORS_COPIE.contains(&outil)
        || [
            "deployer",
            "deposer_document",
            "lancer_bureau",
            "montrer_fichier",
        ]
        .contains(&outil)
}

pub(crate) fn tool_list() -> Vec<Value> {
    vec![json!({
        "name": "partager",
        "description": tr!("Fait entrer ton travail dans le projet maintenant, et apporte dans ton dossier celui des autres. Binome le fait déjà à la fin de chacun de tes tours : à appeler quand un autre a besoin tout de suite de ce qui est fini, ou pour reprendre ce qu'il vient de faire."),
        "inputSchema": { "type": "object", "properties": {} }
    })]
}

/// Ce que la consigne dit à un agent dans le dossier d'un fil.
pub(super) fn consigne(tools: bool) -> String {
    let tout_de_suite = if tools {
        tr!(" partager le fait tout de suite.")
    } else {
        ""
    };
    tr!(
        " Tu travailles dans le dossier de ce fil, à part de celui du projet : à la fin de chacun de tes tours, Binome fait entrer ton travail dans le projet et t'apporte celui des autres.{tout_de_suite} Ce que .gitignore écarte (dépendances installées, .env, ce qui se construit) n'y est pas : réinstalle ce qu'il te faut. L'historique Git n'y est pas non plus."
    )
}

/// L'id d'un fil dans le dépôt commun, où sont aussi les autres machines.
fn cle(fil: &str) -> String {
    format!("fil-{fil}")
}

/// Fait le dossier d'un fil : neuf, ou tel qu'il était. Bloquant.
fn preparer(depot: &Depot, fil: &str, projet: &Path, dossier: &Path) -> Result<(), Echec> {
    let connu = depot.etat(&cle(fil))?.is_some();
    if connu && dossier.is_dir() {
        return Ok(());
    }
    let a_cote = |nom: &str| {
        let nom = format!("{nom}-{}", binome_core::new_id());
        dossier.with_file_name(nom)
    };
    if dossier.exists() {
        // Le dépôt a été perdu : ce qui était là reste, à part.
        std::fs::rename(dossier, a_cote(&format!("perdu-{fil}")))?;
    }
    // D'un coup : à moitié rempli, il passerait pour vidé par l'agent.
    let neuf = a_cote("en-cours");
    let fait = if connu {
        depot.refaire(&cle(fil), &neuf)
    } else {
        depot.ouvrir_fil(&cle(fil), projet, &neuf).map(drop)
    };
    let fait = fait.and_then(|()| Ok(std::fs::rename(&neuf, dossier)?));
    if fait.is_err() {
        let _ = std::fs::remove_dir_all(&neuf);
        if !connu {
            let _ = depot.retirer(&cle(fil));
        }
    }
    fait
}

/// Garde l'état du dossier d'un fil qu'on range, puis l'efface. Bloquant.
fn ranger(depot: &Depot, fil: &str, dossier: &Path) -> Result<(), Echec> {
    if !dossier.is_dir() {
        return Ok(());
    }
    depot.sauver(&cle(fil), dossier)?;
    std::fs::remove_dir_all(dossier)?;
    depot.menage()
}

impl Echange {
    /// La réponse à l'outil `partager`.
    fn dire(&self) -> Result<String, String> {
        if !self.conflits.is_empty() {
            return Err(self.conflits.join(" "));
        }
        let mut dit = Vec::new();
        if !self.entres.is_empty() {
            let entres = liste(&self.entres);
            dit.push(tr!("Ton travail est dans le projet : {entres}."));
        }
        if !self.recus.is_empty() {
            dit.push(arrives(&self.recus));
        }
        if dit.is_empty() {
            dit.push(tr!("Rien à partager : le projet a déjà tout ton travail.").into());
        }
        Ok(dit.join(" "))
    }
}

fn arrives(recus: &[String]) -> String {
    tr!(
        "Le travail des autres est arrivé dans ton dossier : {}.",
        liste(recus)
    )
}

impl Inner {
    /// Le dossier du fil où travaille cette instance, s'il est à part.
    pub(super) fn dossier_a_part(
        &self,
        project: &ProjectInfo,
        qui: &Instance,
        agent: &ProjectAgent,
    ) -> bool {
        // Un rôle en lecture seule n'a rien à isoler.
        qui.fil() != MAIN_CHANNEL
            && self.machines.get().is_some()
            && self.effective(project, Some(&agent.overrides)).workspace == Workspace::Shared
            && !self.en_lecture(project, qui)
            && !self.partages.lock().unwrap().sans.contains(qui.fil())
            && self.channel_exists(qui.fil())
    }

    /// Où sont les dossiers des fils de ce projet.
    pub(super) fn dossier_des_fils(&self) -> PathBuf {
        self.store.root().join(&self.project_id).join("fils")
    }

    fn dossier_de_fil(&self, fil: &str) -> PathBuf {
        self.dossier_des_fils().join(fil)
    }

    /// Le dépôt commun du projet, hors de portée des agents. Bloquant.
    fn avec_le_depot<T>(&self, f: impl FnOnce(&Depot) -> Result<T, Echec>) -> Result<T, Echec> {
        let Some(machines) = self.machines.get() else {
            return Err(Echec::Inconnu);
        };
        let depot = machines.depot(&self.store, &self.project_id)?;
        depot.taire(self.secrets_du_projet());
        f(&depot)
    }

    /// Prépare le dossier du fil de `qui`. Sans lui (Git absent, projet trop
    /// gros), il travaille dans le projet, et on le dit.
    pub(super) async fn preparer_son_dossier(
        self: &Arc<Self>,
        qui: &Instance,
        projet: PathBuf,
    ) -> Option<(PathBuf, Dossier)> {
        let dossier = self.dossier_de_fil(qui.fil());
        if !dossier.is_dir() {
            let detail = Some(tr!("Préparation du dossier de ce fil…").to_string());
            let mut st = self.state.lock().unwrap();
            self.set_state(&mut st, qui, AgentState::Starting, detail);
        }
        let (moi, fil, vers, de) = (
            self.clone(),
            qui.fil().to_string(),
            dossier.clone(),
            projet.clone(),
        );
        let fait = tokio::task::spawn_blocking(move || {
            // Deux membres du même fil arrivent souvent ensemble.
            let _seul = moi.preparation.lock().unwrap();
            moi.avec_le_depot(|d| preparer(d, &fil, &de, &vers))
        });
        let fait = fait.await.map_err(|e| e.to_string());
        match fait.and_then(|f| f.map_err(|e| e.to_string())) {
            Ok(()) => {
                let fil = qui.fil().to_string();
                Some((dossier, Dossier { fil, projet }))
            }
            Err(e) => {
                let fil = qui.fil().to_string();
                if !self.partages.lock().unwrap().sans.insert(fil) {
                    return None;
                }
                self.dire_dans(
                    qui.fil(),
                    &tr!("Ce fil n'a pas pu avoir son dossier ({e}) : il travaille directement dans celui du projet."),
                );
                None
            }
        }
    }

    /// Un message de Binome dans un fil ; personne n'y répond.
    pub(super) fn dire_dans(&self, fil: &str, texte: &str) {
        let fil = self.canal_ou_fil(fil);
        let mut message = new_message(&Actor::system(), &fil, texte, MessageStatus::Done);
        self.publish(&mut message);
    }

    /// Un autre travaille-t-il en ce moment dans ce fil ?
    fn un_autre_y_travaille(st: &State, qui: &Instance) -> bool {
        let mut autres = st.agents.iter().filter(|(i, _)| *i != qui);
        autres.any(|(i, rt)| i.fil() == qui.fil() && rt.running)
    }

    /// Avant un tour : le travail des autres arrive dans le dossier du fil.
    pub(super) async fn recevoir(
        self: &Arc<Self>,
        qui: &Instance,
        agent: &ProjectAgent,
        d: &Dossier,
    ) {
        // Ce qu'un autre membre du fil n'a pas fini n'entre pas dans le projet.
        if Self::un_autre_y_travaille(&self.state.lock().unwrap(), qui) {
            return;
        }
        // Un échec se verra bien assez à la fin du tour.
        let fait = self
            .partager(qui, agent, d, None, tr!("Au début d'un tour"))
            .await;
        if let Ok(p) = fait {
            self.retenir_les_arrives(qui, &p);
            self.prevenir(qui, p.conflits);
        }
    }

    /// Il le lira au début de son prochain tour.
    pub(super) fn retenir_les_arrives(&self, qui: &Instance, p: &Echange) {
        if !p.recus.is_empty() {
            let dit = arrives(&p.recus);
            let mut lettres = dit.chars();
            let debut: String = lettres
                .next()
                .iter()
                .flat_map(|c| c.to_lowercase())
                .collect();
            self.prevenir(
                qui,
                vec![tr!("Message de Binome : {debut}{}", lettres.as_str())],
            );
        }
    }

    fn prevenir(&self, qui: &Instance, avis: Vec<String>) {
        let mut p = self.partages.lock().unwrap();
        p.avis.entry(qui.clone()).or_default().extend(avis);
    }

    /// Ce que l'agent doit lire au début de son tour, une fois.
    pub(super) fn avis_du_fil(&self, qui: &Instance) -> Vec<String> {
        let mut p = self.partages.lock().unwrap();
        p.avis.remove(qui).unwrap_or_default()
    }

    /// Fait entrer le travail du fil dans le projet, en une version de cet
    /// agent, et pose celui des autres dans son dossier. `message` : la réponse
    /// qui l'accompagne.
    pub(super) async fn partager(
        self: &Arc<Self>,
        qui: &Instance,
        agent: &ProjectAgent,
        d: &Dossier,
        message: Option<&str>,
        demande: &str,
    ) -> Result<Echange, String> {
        let mut tour = self.code.faire_entrer(&agent.id, &agent.name, demande);
        tour.mesurer_avant().await;
        tour.partir_pour(message);
        let (moi, d) = (self.clone(), d.clone());
        let dossier = self.dossier_de_fil(&d.fil);
        let titre = tr!("{}, dans un fil", agent.name.trim());
        let (fil, projet) = (d.fil.clone(), d.projet);
        let fait = tokio::task::spawn_blocking(move || {
            moi.avec_le_depot(|depot| depot.partager(&cle(&fil), &dossier, &projet, &titre))
        });
        let fait = fait.await.map_err(|e| e.to_string());
        let fait = fait.and_then(|f| f.map_err(|e| e.to_string()));
        if let Ok(Partage {
            reunion: Reunion::Faite(entres),
            ..
        }) = &fait
        {
            tour.citer(entres.iter().cloned());
        }
        tour.finir().await;
        let fait = fait?;
        let neufs = {
            let mut p = self.partages.lock().unwrap();
            restes(&fait.ecarts, p.dits.entry(d.fil).or_default())
        };
        if !neufs.is_empty() {
            let dit = tr!(
                "Message de Binome : ces fichiers restent dans le dossier de ce fil et n'entrent pas dans le projet (trop gros, secrets, ou d'un genre qui ne se partage pas) : {}.",
                liste(&neufs)
            );
            self.prevenir(qui, vec![dit]);
        }
        Ok(Echange {
            conflits: a_regler(&fait.reunion),
            entres: match fait.reunion {
                Reunion::Faite(c) => c,
                _ => Vec::new(),
            },
            recus: fait.recus,
        })
    }

    /// Après un tour. Rend ce qui empêche son travail d'entrer dans le projet.
    pub(super) async fn rendre_au_projet(
        self: &Arc<Self>,
        qui: &Instance,
        agent: &ProjectAgent,
        d: &Dossier,
        message: &str,
        demande: &str,
    ) -> Vec<String> {
        match self.partager(qui, agent, d, Some(message), demande).await {
            Ok(p) => {
                self.retenir_les_arrives(qui, &p);
                p.conflits
            }
            Err(e) => {
                let nom = agent.name.trim();
                self.dire_dans(
                    qui.fil(),
                    &tr!("Le travail de « {nom} » n'est pas encore dans le projet ({e}). Rien n'est perdu : il y entrera à la fin de son prochain tour."),
                );
                Vec::new()
            }
        }
    }

    /// Les recettes lancées dans le dossier de ces fils s'arrêtent.
    pub(super) fn arreter_leurs_recettes(&self, fils: &std::collections::HashSet<String>) {
        if let Some(salle) = self.salle.get().and_then(std::sync::Weak::upgrade) {
            salle.arreter_recettes_en_copie(|cle| fils.contains(Instance::de_cle(cle).fil()));
        }
    }

    /// Le fil se range : son dossier s'efface, son état reste dans le dépôt et
    /// revient si on le rouvre.
    pub(super) fn ranger_son_dossier(self: &Arc<Self>, fil: &str) {
        let Ok(moteur) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let (moi, fil) = (self.clone(), fil.to_string());
        {
            let mut p = self.partages.lock().unwrap();
            p.dits.remove(&fil);
            p.sans.remove(&fil);
        }
        moteur.spawn_blocking(move || {
            let _seul = moi.preparation.lock().unwrap();
            let dossier = moi.dossier_de_fil(&fil);
            // Rouvert entre-temps : il sert.
            let range = moi.find_channel(&fil).is_some_and(|f| f.closed);
            if !range {
                return;
            }
            if let Err(e) = moi.avec_le_depot(|d| ranger(d, &fil, &dossier)) {
                tracing::warn!("dossier d'un fil gardé : {e}");
            }
        });
    }
}

impl Chat {
    /// Le dossier du fil où travaille cette instance, si elle n'est pas dans
    /// celui du projet. Sa session en décide ; sans session, ce qui est là.
    fn son_dossier(&self, qui: &Instance) -> Option<Dossier> {
        let session = {
            let st = self.inner.state.lock().unwrap();
            st.agents.get(qui).and_then(|rt| rt.session.clone())
        };
        if let Some(active) = session {
            let ici = active.distance.is_none();
            return active.key.place.partage.clone().filter(|_| ici);
        }
        let project = self.project()?;
        let agent = self.inner.agent_dans(&project, qui)?;
        let la = self.inner.dossier_de_fil(qui.fil()).is_dir();
        if !la || !self.inner.dossier_a_part(&project, qui, &agent) {
            return None;
        }
        Some(Dossier {
            fil: qui.fil().to_string(),
            projet: self.inner.travail_du_projet(&project).ok()?,
        })
    }

    pub(crate) fn a_son_dossier(&self, qui: &Instance) -> bool {
        self.son_dossier(qui).is_some()
    }

    /// Ce dossier et le nom de son fil, pour les recettes qui y tournent.
    pub(crate) fn dossier_du_fil(&self, qui: &Instance) -> Option<(PathBuf, String)> {
        let d = self.son_dossier(qui)?;
        let nom = self.inner.find_channel(&d.fil)?.name;
        Some((self.inner.dossier_de_fil(&d.fil), nom))
    }

    /// Partage maintenant ; l'erreur dit ce qu'il faut régler.
    pub(crate) async fn partager(&self, qui: &Instance) -> Result<String, String> {
        let d = self.son_dossier(qui).ok_or(
            tr!("Tu travailles directement dans le projet : il n'y a rien à partager.").to_string(),
        )?;
        let project = self.project().ok_or(tr!("Projet illisible."))?;
        let agent = self
            .inner
            .agent_dans(&project, qui)
            .ok_or(tr!("Tu ne fais plus partie du projet."))?;
        let message = self.dernier_message(qui);
        let fait = self
            .inner
            .partager(qui, &agent, &d, message.as_deref(), "Partage")
            .await;
        fait.map_err(|e| tr!("Le partage n'a pas pu se faire : {e}"))?
            .dire()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::chat_in;
    use super::*;

    #[tokio::test]
    async fn another_works_here_only_in_this_thread_and_during_its_turn() {
        let dir = tempfile::tempdir().unwrap();
        let (chat, _, _) = chat_in(dir.path(), vec![]);
        let mut st = chat.inner.state.lock().unwrap();
        let moi = Instance::de_cle("a1@c1");
        let mut en_tour = |cle: &str, running| {
            let mut rt = super::super::Runtime::new();
            rt.running = running;
            st.agents.insert(Instance::de_cle(cle), rt);
            Inner::un_autre_y_travaille(&st, &moi)
        };
        assert!(!en_tour("a1@c1", true), "lui-même");
        assert!(!en_tour("a2@c2", true), "dans un autre fil");
        assert!(!en_tour("a2@c1", false), "au repos");
        assert!(en_tour("a2@c1", true));
    }

    #[tokio::test]
    async fn the_main_thread_works_in_the_project_itself() {
        let dir = tempfile::tempdir().unwrap();
        let (chat, id, _) = chat_in(dir.path(), vec![]);
        let project = chat.inner.store.project(&id).unwrap();
        assert!(chat.inner.machines.set(Default::default()).is_ok());
        let qui = Instance::de_cle("a1");
        assert!(chat.inner.channel_exists(qui.fil()));
        assert!(
            !chat
                .inner
                .dossier_a_part(&project, &qui, &project.agents[0])
        );
    }

    #[test]
    fn a_folder_that_cannot_be_made_leaves_the_store_as_it_was() {
        let ici = tempfile::tempdir().unwrap();
        let [projet, fils] = ["projet", "fils"].map(|n| ici.path().join(n));
        std::fs::create_dir_all(&projet).unwrap();
        std::fs::create_dir_all(&fils).unwrap();
        std::fs::write(projet.join("a"), "un\n").unwrap();
        let depot = Depot::ouvrir(&ici.path().join("depot"), Default::default()).unwrap();
        let connu = || depot.etat(&cle("c1")).unwrap().is_some();
        let dossier = fils.join("c1");
        // Un lien mort prend la place : le dossier ne peut pas s'y poser.
        let boucher = || std::os::unix::fs::symlink("nulle-part", &dossier).unwrap();
        boucher();
        assert!(preparer(&depot, "c1", &projet, &dossier).is_err());
        assert!(!connu(), "à refaire depuis le projet");
        std::fs::remove_file(&dossier).unwrap();
        preparer(&depot, "c1", &projet, &dossier).unwrap();
        std::fs::write(dossier.join("a"), "deux\n").unwrap();
        ranger(&depot, "c1", &dossier).unwrap();
        // Déjà connu, son travail reste dans le dépôt.
        boucher();
        assert!(preparer(&depot, "c1", &projet, &dossier).is_err());
        assert!(connu());
        std::fs::remove_file(&dossier).unwrap();
        preparer(&depot, "c1", &projet, &dossier).unwrap();
        assert_eq!(
            std::fs::read_to_string(dossier.join("a")).unwrap(),
            "deux\n"
        );
    }
}
