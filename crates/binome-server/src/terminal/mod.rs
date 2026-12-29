//! La carte Terminal (voir `docs/terminal.md`) : un shell que l'humain, et lui
//! seul, ouvre dans le conteneur du projet, dans celui d'un agent, ou sur le PC
//! s'il l'a permis.

pub(crate) mod api;
mod session;
mod tampon;

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use binome_agents::acp::AcpCommand;
use binome_langue::tr;
use binome_store::AuditKind;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::room::Room;
pub(crate) use session::Taille;
pub(crate) use session::a_binome;
use session::{Session, Shell};

/// Terminaux ouverts à la fois dans un projet.
const MAX: usize = 8;

/// Où tourne un terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "sorte", rename_all = "kebab-case")]
pub(crate) enum Lieu {
    /// Un conteneur neuf, comme ceux des recettes.
    Projet,
    /// Le conteneur d'un agent, tant qu'il tourne.
    Agent { id: String },
    /// Le PC, avec les droits de l'humain.
    Pc,
}

/// Pourquoi un terminal ne se range pas.
#[derive(Debug, PartialEq)]
pub(crate) enum Plein {
    /// Il y en a déjà un d'ouvert à cette place.
    Pris,
    /// Il y en a [`MAX`] ailleurs.
    Trop,
}

/// Des terminaux, un par clé : les cartes d'un projet, ou les harness qui se
/// connectent (`crate::harness`). Un fini y reste, à relire.
#[derive(Default)]
pub(crate) struct Terminaux {
    ouverts: Mutex<HashMap<String, Arc<Session>>>,
    /// Une carte a un autre terminal, ou n'en a plus.
    change: watch::Sender<()>,
}

impl Terminaux {
    fn de(&self, carte: &str) -> Option<Arc<Session>> {
        self.ouverts.lock().unwrap().get(carte).cloned()
    }

    /// Y en a-t-il un d'ouvert à cette place ?
    pub(crate) fn ouvert(&self, cle: &str) -> bool {
        self.de(cle).is_some_and(|s| !s.finie())
    }

    /// Oublie celui-ci s'il est fini, et ce qu'il montrait.
    pub(crate) fn oublier_fini(&self, cle: &str) {
        if self.de(cle).is_some_and(|s| s.finie()) {
            self.oublier(cle);
        }
    }

    /// Lance un programme du PC dans un terminal neuf, rangé sous `cle`. Il
    /// vit tant qu'on attend ce qui est rendu.
    pub(crate) fn lancer(
        &self,
        cle: &str,
        nom: &str,
        programme: AcpCommand,
        dossier: PathBuf,
        taille: Taille,
    ) -> Result<impl Future<Output = ()> + use<>, Plein> {
        let (s, gestes) = Session::nouvelle(Lieu::Pc, nom);
        self.ranger(cle, &s)?;
        let shell = Shell {
            programme,
            dossier,
            fermer: None,
            _lancement: None,
        };
        Ok(async move { s.vivre(async { Ok(shell) }, taille, gestes).await })
    }

    /// La carte n'est plus là.
    pub(crate) fn oublier(&self, carte: &str) {
        if let Some(s) = self.ouverts.lock().unwrap().remove(carte) {
            s.arreter();
            self.change.send_replace(());
        }
    }

    /// Arrête ceux que `lequel` désigne.
    fn arreter_si(&self, lequel: impl Fn(&Session) -> bool) {
        let tous = self.ouverts.lock().unwrap();
        tous.values()
            .filter(|s| lequel(s))
            .for_each(|s| s.arreter());
    }

    /// Les arrête tous (arrêt d'urgence, archivage, fermeture).
    pub(crate) fn arreter(&self) {
        self.arreter_si(|_| true);
    }

    /// Les arrête tous et attend leur fin : aucun ne survit à Binome.
    pub(crate) async fn eteindre(&self) {
        self.arreter();
        let tous: Vec<_> = self.ouverts.lock().unwrap().values().cloned().collect();
        let fins = tous.iter().map(|s| s.attendre_la_fin());
        let fins = futures_util::future::join_all(fins);
        let _ = tokio::time::timeout(Duration::from_secs(10), fins).await;
    }

    /// Range un terminal neuf, sauf si sa carte en a un ouvert, ou s'il y en a
    /// trop.
    fn ranger(&self, carte: &str, s: &Arc<Session>) -> Result<(), Plein> {
        let mut tous = self.ouverts.lock().unwrap();
        if tous.get(carte).is_some_and(|s| !s.finie()) {
            return Err(Plein::Pris);
        }
        if tous.values().filter(|s| !s.finie()).count() >= MAX {
            return Err(Plein::Trop);
        }
        tous.insert(carte.to_string(), Arc::clone(s));
        self.change.send_replace(());
        Ok(())
    }
}

/// Le shell de l'humain sur le PC, d'après sa variable `SHELL`.
fn shell_du_pc(voulu: Option<OsString>) -> PathBuf {
    let voulu = voulu.map(PathBuf::from);
    let connus = ["/bin/bash", "/bin/sh"].map(PathBuf::from);
    voulu
        .into_iter()
        .chain(connus)
        .find(|s| s.is_absolute() && s.is_file())
        .unwrap_or_else(|| "/bin/sh".into())
}

fn sur_le_pc(dossier: &Path) -> Shell {
    Shell {
        programme: AcpCommand {
            program: shell_du_pc(std::env::var_os("SHELL")),
            args: vec!["-l".into()],
            env: vec![],
        },
        dossier: dossier.to_path_buf(),
        fermer: None,
        _lancement: None,
    }
}

impl Room {
    /// Le projet ne change plus : rien de neuf ne s'y lance.
    pub(crate) fn fige(&self) -> bool {
        [
            self.lecture_seule(),
            self.is_closed(),
            self.chat().is_archived(),
        ]
        .contains(&true)
    }

    /// Un terminal ne s'ouvre que dans une carte Terminal d'un projet qu'on
    /// peut changer.
    fn terminal_permis(&self, carte: &str) -> Result<(), String> {
        if self.fige() {
            return Err(
                tr!("Le projet est en lecture seule : aucun terminal ne s'y ouvre.").into(),
            );
        }
        let lue = self.read(|doc| binome_core::cartes::lire(doc, carte));
        if !lue.is_ok_and(|c| c.manifeste.terminal) {
            return Err(tr!("Ce n'est pas une carte Terminal.").into());
        }
        Ok(())
    }

    fn terminal_pc_permis(&self) -> bool {
        let e = self.chat().effective_project();
        e.is_some_and(|e| e.terminal_pc)
    }

    /// Un réglage a changé : ceux du PC se ferment s'il n'y est plus permis.
    pub(crate) fn revoir_les_terminaux(&self) {
        if !self.terminal_pc_permis() {
            self.terminaux.arreter_si(|s| s.lieu == Lieu::Pc);
        }
    }

    /// Où un terminal peut s'ouvrir, et pourquoi pas ailleurs.
    async fn lieux_des_terminaux(&self) -> Value {
        let (conteneur, raison) = match self.chat().moteur_des_recettes(None).await {
            Ok(moteur) => (moteur.is_some(), None),
            Err(raison) => (false, Some(raison)),
        };
        let agents: Vec<Value> = self
            .chat()
            .conteneurs_des_agents()
            .into_iter()
            .map(|c| json!({ "id": c.agent, "nom": c.nom }))
            .collect();
        json!({
            "conteneur": conteneur, "raison": raison,
            "agents": agents, "pc": self.terminal_pc_permis(),
        })
    }

    /// Ouvre un terminal dans cette carte, pour l'humain. `accord` : il a
    /// confirmé qu'il le veut sur le PC.
    async fn ouvrir_terminal(
        &self,
        carte: &str,
        lieu: Lieu,
        accord: bool,
        taille: Taille,
    ) -> Result<(), String> {
        self.terminal_permis(carte)?;
        let room = self.me.upgrade().ok_or(tr!("Le projet est fermé."))?;
        let agent = match &lieu {
            Lieu::Agent { id } => {
                let tous = self.chat().conteneurs_des_agents();
                let sien = tous.into_iter().find(|c| &c.agent == id);
                Some(sien.ok_or(tr!("Cet agent n'a pas de conteneur en marche."))?)
            }
            _ => None,
        };
        if lieu == Lieu::Projet && self.chat().moteur_des_recettes(None).await?.is_none() {
            return Err(tr!("Les conteneurs sont coupés : le projet n'a pas de conteneur.").into());
        }
        let nom = match (&lieu, &agent) {
            (Lieu::Pc, _) => tr!("Sur ce PC").to_string(),
            (_, Some(a)) => tr!("Conteneur de {}", a.nom),
            _ => tr!("Conteneur du projet").to_string(),
        };
        if lieu == Lieu::Pc {
            if !self.terminal_pc_permis() {
                return Err(tr!("Les terminaux sur ce PC sont coupés dans les réglages.").into());
            }
            if !accord {
                return Err(tr!("Un terminal sur ce PC a tous tes droits : confirme-le.").into());
            }
        }
        let (travail, _) = self.chat().lieux_carte(None)?;
        std::fs::create_dir_all(&travail)
            .map_err(|e| tr!("Dossier de travail inutilisable : {e}."))?;
        let (s, gestes) = Session::nouvelle(lieu.clone(), &nom);
        self.terminaux.ranger(carte, &s).map_err(|p| match p {
            Plein::Pris => tr!("Cette carte a déjà un terminal ouvert.").to_string(),
            Plein::Trop => {
                tr!("{MAX} terminaux sont déjà ouverts dans ce projet : ferme-en un.")
            }
        })?;
        let qui = crate::acteur::humain();
        let noter = move |room: &Room, action: &str, issue: &str| {
            let chat = room.chat();
            chat.auditer(&qui, AuditKind::Command, action, &nom, issue);
        };
        noter(self, "Terminal ouvert", "ouvert");
        let carte = carte.to_string();
        tokio::spawn(async move {
            // Jusqu'à la fermeture du terminal.
            let _tenu = agent.clone();
            let preparation = async {
                match (lieu, agent) {
                    (Lieu::Pc, _) => Ok(sur_le_pc(&travail)),
                    (_, Some(a)) => {
                        let (programme, fermer) = a.commandes(&carte);
                        Ok(Shell {
                            programme,
                            dossier: travail.clone(),
                            fermer: Some(fermer),
                            _lancement: None,
                        })
                    }
                    _ => room.shell_du_projet(&s).await,
                }
            };
            s.vivre(preparation, taille, gestes).await;
            noter(&room, tr!("Terminal fermé"), tr!("terminé"));
        });
        Ok(())
    }

    async fn shell_du_projet(&self, s: &Session) -> Result<Shell, String> {
        // Un fichier de recettes abîmé se répare aussi d'un terminal.
        let recettes = self.recettes_dans(None).unwrap_or_else(|e| {
            s.noter(&e);
            None
        });
        let ports = self.ports_des_services();
        let recettes = recettes.unwrap_or_default();
        let l = self
            .chat()
            .terminal_du_projet(&recettes, &ports, |e| s.noter(e));
        let l = l.await?;
        Ok(Shell {
            programme: l.programme.clone(),
            dossier: l.dossier.clone(),
            fermer: l.retirer.clone(),
            _lancement: Some(Box::new(l)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shell_of_the_pc_is_the_one_of_the_human() {
        let s = |v: Option<&str>| shell_du_pc(v.map(OsString::from));
        assert_eq!(s(Some("/bin/sh")), PathBuf::from("/bin/sh"));
        let defaut = s(None);
        assert!(["/bin/bash", "/bin/sh"].contains(&defaut.to_str().unwrap()));
        assert_eq!(s(Some("sh")), defaut, "relatif : écarté");
        assert_eq!(s(Some("/nulle/part")), defaut);
        assert_eq!(s(Some("/bin")), defaut);
        assert_eq!(sur_le_pc(Path::new("/tmp")).programme.args, ["-l"]);
    }

    #[test]
    fn a_card_has_one_terminal_and_a_project_a_few() {
        let t = Terminaux::default();
        let neuf = |lieu| Session::nouvelle(lieu, "x").0;
        let premier = neuf(Lieu::Projet);
        t.ranger("c0", &premier).unwrap();
        assert!(Arc::ptr_eq(&t.de("c0").unwrap(), &premier));
        let deux = t.ranger("c0", &neuf(Lieu::Projet)).unwrap_err();
        assert_eq!(deux, Plein::Pris);
        for i in 1..MAX {
            t.ranger(&format!("c{i}"), &neuf(Lieu::Pc)).unwrap();
        }
        let trop = t.ranger("c9", &neuf(Lieu::Pc)).unwrap_err();
        assert_eq!(trop, Plein::Trop);
        t.oublier("c1");
        assert!(t.de("c1").is_none());
        t.ranger("c9", &neuf(Lieu::Pc)).unwrap();
    }

    #[tokio::test]
    async fn no_terminal_outlives_binome() {
        let t = Terminaux::default();
        let programme = || AcpCommand {
            program: "/bin/sleep".into(),
            args: vec!["300".into()],
            env: vec![],
        };
        let taille = Taille { cols: 80, rows: 24 };
        let lancer = || t.lancer("c", "x", programme(), std::env::temp_dir(), taille);
        tokio::spawn(lancer().unwrap());
        assert!(t.ouvert("c"));
        assert!(!t.ouvert("d"));
        assert_eq!(lancer().err(), Some(Plein::Pris));
        t.oublier_fini("c");
        assert!(t.ouvert("c"), "pas fini");
        let fin = tokio::time::timeout(std::time::Duration::from_secs(10), t.eteindre()).await;
        assert!(fin.is_ok());
        assert!(!t.ouvert("c"));
        assert!(t.de("c").unwrap().finie());
        t.oublier_fini("c");
        assert!(t.de("c").is_none());
    }

    #[test]
    fn nothing_starts_in_a_project_that_no_longer_changes() {
        let d = tempfile::tempdir().unwrap();
        let store = binome_store::Store::open(d.path()).unwrap();
        let id = |nom: &str| store.create_project(nom).unwrap().id;
        let (vivant, lu, archive) = (id("Vivant"), id("Lu"), id("Archivé"));
        // Celui d'une version plus récente de Binome ne fait que se lire.
        let index = d.path().join(&lu).join("project.json");
        let texte = std::fs::read_to_string(&index).unwrap();
        let mut v: Value = serde_json::from_str(&texte).unwrap();
        v["format"] = json!(999);
        std::fs::write(index, v.to_string()).unwrap();
        store
            .update_project(&archive, |p| p.archived = true)
            .unwrap();
        let agents = binome_agents::Agents::with_search(d.path(), Default::default());
        let etat = crate::AppState::with_agents(store, "jeton", agents);
        let _la = tokio::runtime::Runtime::new().unwrap();
        let _dedans = _la.enter();
        let fige = |id: &str| etat.room(id).unwrap().fige();
        assert_eq!(
            [&vivant, &lu, &archive].map(|i| fige(i)),
            [false, true, true]
        );
        let salle = etat.room(&vivant).unwrap();
        salle.close("fini");
        assert!(salle.fige());
    }

    #[test]
    fn a_place_is_told_by_its_kind() {
        let lire = |v: Value| serde_json::from_value::<Lieu>(v);
        assert_eq!(lire(json!({ "sorte": "pc" })).unwrap(), Lieu::Pc);
        assert_eq!(lire(json!({ "sorte": "projet" })).unwrap(), Lieu::Projet);
        let a = lire(json!({ "sorte": "agent", "id": "a1" })).unwrap();
        assert_eq!(a, Lieu::Agent { id: "a1".into() });
        assert!(lire(json!({ "sorte": "ailleurs" })).is_err());
    }
}
