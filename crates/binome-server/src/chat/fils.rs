//! Ouvrir et ranger un fil (voir `docs/fils.md`), et ce que coûte chaque agent
//! avant de lui donner du travail.

use std::collections::{BTreeMap, HashSet};

use binome_agents::{AgentStatus, Discovery};
use binome_core::Actor;
use binome_core::protocol::{AgentState, Channel, MessageStatus, ServerMsg, ThreadSettings};
use binome_langue::{tr, trn};
use binome_prix::{Jetons, Tache, Tarifs, Trouve, estimer};
use binome_store::heritage::Workspace;
use binome_store::settings::EffortRange;
use binome_store::{ProjectAgent, ProjectInfo};

use super::couts::dollars;
use super::instance::ouvreur;
use super::{Chat, Inner, Instance, MAIN_CHANNEL, State, new_message};

/// Tant de fils ouverts par les agents sans l'humain : on le lui dit.
const BEAUCOUP: u32 = 20;
/// Comment un agent se nomme lui-même.
const MOI: &str = "moi";
/// Celui qui a ouvert le fil, quand c'est lui-même.
const TOI: &str = "toi";
/// Le nom d'un fil a la même limite que celui d'un canal.
const NOM_MAX: usize = super::CHANNEL_NAME_LIMIT;

/// Le fil qu'un agent demande.
pub(crate) struct Voulu<'a> {
    pub agents: Vec<String>,
    pub mission: &'a str,
    pub nom: Option<&'a str>,
    pub role: Option<&'a str>,
    pub effort: Option<&'a str>,
    /// Dans une copie des fichiers ; absent : comme l'agent.
    pub copie: Option<bool>,
}

/// D'où un fil est ouvert, et par qui.
pub(super) struct Origine<'a> {
    pub par: &'a str,
    /// Le fil d'où un agent l'ouvre ; `None` : l'humain, un flux.
    pub parent: Option<&'a str>,
}

/// Le fil où travaille une instance, pour sa consigne.
pub(super) enum Ici {
    Principal,
    /// Son nom, et l'agent qui l'a ouvert.
    Fil {
        nom: String,
        par: Option<String>,
    },
}

impl Ici {
    pub(super) fn consigne(&self) -> String {
        match self {
            Self::Principal => String::new(),
            Self::Fil { nom, par } => {
                let suite = match par {
                    // Lui-même, ailleurs : ce contexte-ci n'en sait rien.
                    Some(par) if par == TOI => tr!(" que tu as ouvert d'un autre fil : la demande est de toi, et ta réponse t'y revient. Dis-y tout ce qu'il faut savoir, là-bas tu ne vois pas ce travail").to_string(),
                    Some(par) => tr!(" que {par} a ouvert : ses demandes y arrivent, et ta réponse lui revient. Dis-y tout ce qu'il doit savoir, il ne voit pas ton travail"),
                    None => String::new(),
                };
                tr!(
                    " Tu travailles dans le fil « {nom} »{suite}. Tu peux travailler dans d'autres fils en même temps ; tu n'en vois pas les messages, sauf avec lire_fil."
                )
            }
        }
    }
}

impl Inner {
    pub(super) fn fil_dit(&self, qui: &Instance, project: &ProjectInfo) -> Ici {
        let fil = match qui.fil() {
            MAIN_CHANNEL => None,
            fil => self.find_channel(fil),
        };
        let Some(fil) = fil else {
            return Ici::Principal;
        };
        let par = ouvreur(&fil).and_then(|o| {
            let a = project.agents.iter().find(|a| a.id == o.agent())?;
            Some(if o.agent() == qui.agent() {
                TOI.into()
            } else {
                a.name.trim().to_string()
            })
        });
        Ici::Fil { nom: fil.name, par }
    }

    /// L'agent tel qu'il travaille dans ce fil.
    pub(super) fn agent_dans(&self, project: &ProjectInfo, qui: &Instance) -> Option<ProjectAgent> {
        let agent = project.agents.iter().find(|a| a.id == qui.agent())?;
        let fil = match qui.fil() {
            MAIN_CHANNEL => None,
            fil => self.find_channel(fil),
        };
        let mut agent = agent.clone();
        if let Some(fil) = fil {
            regler(&mut agent, &fil.settings);
        }
        Some(agent)
    }

    /// Ouvre un fil où travaillent les agents `members` (ids ; les inconnus et
    /// les doublons sont écartés) et le diffuse. L'appelant tient le verrou
    /// d'état : deux ouvertures simultanées ne se croisent pas.
    pub(super) fn open_channel(
        &self,
        origine: &Origine,
        name: Option<&str>,
        members: &[String],
        settings: ThreadSettings,
    ) -> Result<Channel, String> {
        let project = self
            .store
            .project(&self.project_id)
            .map_err(|e| tr!("Projet illisible : {e}"))?;
        let mut ids: Vec<String> = Vec::new();
        for id in members {
            if project.agents.iter().any(|a| &a.id == id) && !ids.contains(id) {
                ids.push(id.clone());
            }
        }
        if ids.is_empty() {
            return Err(tr!("Un fil a besoin d'au moins un agent du projet.").into());
        }
        let journal = self.journal.lock().unwrap();
        let wanted = match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(name) => name.chars().take(NOM_MAX).collect(),
            // L'agent qui l'ouvre, puis ceux qui y travaillent.
            None => origine
                .parent
                .map(|_| origine.par)
                .into_iter()
                .filter(|c| !ids.iter().any(|id| id == c))
                .chain(ids.iter().map(String::as_str))
                .filter_map(|id| project.agents.iter().find(|a| a.id == id))
                .map(|a| a.name.trim())
                .collect::<Vec<_>>()
                .join(" · "),
        };
        let channel = Channel {
            id: binome_core::new_id(),
            name: journal
                .unique_channel_name(&wanted)
                .map_err(|e| e.to_string())?,
            members: ids,
            created_by: origine.par.to_string(),
            at: super::now_rfc3339(),
            parent: origine.parent.map(String::from),
            settings,
            closed: false,
        };
        journal.add_channel(&channel).map_err(|e| e.to_string())?;
        drop(journal);
        self.emit(&ServerMsg::Channel {
            channel: channel.clone(),
        });
        Ok(channel)
    }

    /// Range un fil ou le rouvre ; `false` : il l'était déjà.
    pub(super) fn ranger_fil(&self, id: &str, ferme: bool) -> bool {
        let fait = self.journal.lock().unwrap().close_channel(id, ferme);
        let Ok(Some(channel)) = fait else {
            return false;
        };
        self.emit(&ServerMsg::Channel { channel });
        true
    }

    /// Range un fil et ceux qu'on a ouverts de là : ce qui y tourne s'arrête,
    /// et leurs sessions se ferment.
    fn fermer_avec_ses_fils(self: &std::sync::Arc<Self>, st: &mut State, id: &str) {
        let partent = descendance(&self.channels(), id);
        let instances: Vec<Instance> = st
            .agents
            .keys()
            .filter(|i| partent.contains(i.fil()))
            .cloned()
            .collect();
        for qui in &instances {
            self.set_state(st, qui, AgentState::Idle, None);
            self.stop_runtime(st, qui);
        }
        for fil in &partent {
            self.ranger_fil(fil, true);
        }
        self.arreter_leurs_recettes(&partent);
        for fil in &partent {
            self.ranger_son_dossier(fil);
        }
        let agents: HashSet<&str> = instances.iter().map(Instance::agent).collect();
        for agent in agents {
            self.relever(st, agent);
        }
    }

    /// Le modèle de cet agent, tel que son harness le nomme : le sien, sinon
    /// celui que le harness prend sans choix.
    fn modele_de(&self, agent: &ProjectAgent, vus: &Discovery) -> Option<String> {
        agent
            .model
            .clone()
            .or_else(|| Some(option(vus, &agent.harness, "model")?.current_value.clone()))
    }

    /// Le PC sert-il le modèle de cet agent ?
    pub(super) fn est_local(&self, agent: &ProjectAgent) -> bool {
        let prix = agent
            .model
            .as_deref()
            .and_then(|m| Tarifs::livres().trouver(&agent.harness, m));
        prix == Some(Trouve::Local)
    }

    /// Ce que coûte une tâche moyenne confiée à `agent`, comparée à la même
    /// faite par `moi`.
    fn prix_de(&self, agent: &ProjectAgent, moi: Option<&ProjectAgent>, vus: &Discovery) -> String {
        let trouver = |a: &ProjectAgent| {
            let modele = self.modele_de(a, vus)?;
            Some((Tarifs::livres().trouver(&a.harness, &modele)?, modele))
        };
        let Some((prix, modele)) = trouver(agent) else {
            return "prix inconnu".into();
        };
        let moyennes = self.store.conso().and_then(|c| c.moyennes());
        let tache = moyennes
            .unwrap_or_default()
            .into_iter()
            .find(|m| m.harness == agent.harness && m.modele == modele)
            .map_or_else(Tache::default, |m| {
                let jetons = Jetons {
                    entree: m.entree,
                    sortie: m.sortie,
                    cache_lu: m.cache,
                    cache_ecrit: m.cache_ecrit,
                };
                Tache::moyenne(m.tours, jetons)
            });
        let mien = moi.filter(|m| m.id != agent.id).and_then(trouver);
        dire_le_prix(&prix, mien.as_ref().map(|(p, _)| p), &tache)
    }
}

/// Ce que `prix` fait payer pour `tache`, en mots.
fn dire_le_prix(prix: &Trouve, mien: Option<&Trouve>, tache: &Tache) -> String {
    if *prix == Trouve::Local {
        return tr!("gratuit (modèle de ce PC)").into();
    }
    let e = estimer(prix, mien, tache);
    let mut dit = tr!("environ {} la tâche moyenne", dollars(e.cout));
    if let Some(r) = e.rapport {
        let r = if r < 10.0 {
            format!("{r:.1}").replace('.', ",")
        } else {
            format!("{r:.0}")
        };
        dit.push_str(&tr!(", {r} fois le tien"));
    }
    if let Some(p) = e.palier {
        dit.push_str(&tr!(
            ", plus cher au-delà de {} jetons de contexte",
            super::couts::nombre(p)
        ));
    }
    dit
}

/// L'option de cette catégorie, telle que le harness l'annonce.
fn option<'a>(
    vus: &'a Discovery,
    harness: &str,
    categorie: &str,
) -> Option<&'a binome_agents::acp::ConfigOption> {
    let AgentStatus::Ready { handshake } = &vus.agents.iter().find(|h| h.id == harness)?.status
    else {
        return None;
    };
    handshake
        .options
        .iter()
        .find(|o| o.category.as_deref() == Some(categorie))
}

/// Donne à un agent ce que son fil change.
fn regler(agent: &mut ProjectAgent, fil: &ThreadSettings) {
    if fil.role.is_some() {
        agent.role.clone_from(&fil.role);
    }
    if fil.effort.is_some() {
        agent.effort.clone_from(&fil.effort);
    }
    match fil.copy {
        Some(true) => agent.overrides.workspace = Some(Workspace::Copy),
        Some(false) if agent.overrides.workspace != Some(Workspace::Project) => {
            agent.overrides.workspace = Some(Workspace::Shared);
        }
        _ => {}
    }
}

/// Un fil et tous ceux qu'on a ouverts de là, et de ceux-là.
fn descendance(fils: &[Channel], id: &str) -> HashSet<String> {
    let mut dedans = HashSet::from([id.to_string()]);
    // Un fil s'ouvre toujours après celui d'où il vient.
    for f in fils {
        if f.parent.as_ref().is_some_and(|p| dedans.contains(p)) {
            dedans.insert(f.id.clone());
        }
    }
    dedans
}

/// « de low à medium », « à partir de low », « jusqu'à high ».
fn plage(p: &EffortRange) -> Option<String> {
    match (&p.min, &p.max) {
        (Some(min), Some(max)) => Some(tr!("de {min} à {max}")),
        (Some(min), None) => Some(tr!("à partir de {min}")),
        (None, Some(max)) => Some(tr!("jusqu'à {max}")),
        (None, None) => None,
    }
}

/// Cet effort convient-il à l'agent ? L'erreur s'il est interdit, une remarque
/// s'il est déconseillé.
fn juger_effort(
    agent: &ProjectAgent,
    effort: &str,
    vus: &Discovery,
) -> Result<Option<String>, String> {
    let nom = agent.name.trim();
    let connus: Vec<&str> = option(vus, &agent.harness, "thought_level")
        .map(|o| o.values.iter().map(|v| v.value.as_str()).collect())
        .unwrap_or_default();
    if !connus.is_empty() && !connus.contains(&effort) {
        return Err(tr!(
            "« {nom} » ne connaît pas l'effort « {effort} ». Choisis : {}.",
            connus.join(", ")
        ));
    }
    let Some((regle, dite)) = agent.efforts.as_ref().and_then(|p| Some((p, plage(p)?))) else {
        return Ok(None);
    };
    if regle.contains(effort, &connus) == Some(true) {
        Ok(None)
    } else if regle.strict {
        Err(tr!(
            "« {nom} » travaille avec un effort {dite}, pas {effort}."
        ))
    } else {
        Ok(Some(tr!("« {nom} » : effort conseillé {dite}.")))
    }
}

fn combien(n: u32) -> String {
    trn!(n, "{n} fil à la fois", "{n} fils à la fois")
}

impl Chat {
    /// L'agent ouvre un fil et y donne une mission.
    pub(crate) async fn tool_open(
        &self,
        qui: &Instance,
        voulu: Voulu<'_>,
    ) -> Result<String, String> {
        let vus = self.inner.agents.snapshot().await;
        let (fil, remarques) = self.ouvrir(qui, voulu, &vus)?;
        Ok(tr!(
            "Fil « {} » ouvert (id {}). La réponse te reviendra dans ce fil-ci ; continue ou finis ta réponse sans l'attendre.\n{}",
            fil.name,
            fil.id,
            remarques.join("\n")
        ))
    }

    /// Ouvre un fil au nom de cet agent ; rend aussi ce qu'il doit en savoir.
    /// `vus` : les harness de ce PC, pour les prix et les efforts.
    pub(crate) fn ouvrir(
        &self,
        qui: &Instance,
        voulu: Voulu<'_>,
        vus: &Discovery,
    ) -> Result<(Channel, Vec<String>), String> {
        if voulu.mission.trim().is_empty() {
            return Err(tr!("La mission est vide.").into());
        }
        let (project, actor) = self.caller(qui)?;
        let mut choisis: Vec<&ProjectAgent> = Vec::new();
        for nom in &voulu.agents {
            let agent = if nom.trim().to_lowercase() == MOI {
                project.agents.iter().find(|a| a.id == qui.agent())
            } else {
                super::tools::agent_nomme(&project, nom)
            };
            let agent = agent.ok_or_else(|| super::tools::inconnu(nom))?;
            if !choisis.iter().any(|a| a.id == agent.id) {
                choisis.push(agent);
            }
        }
        if choisis.is_empty() {
            return Err(tr!("Nomme au moins un agent, toi compris.").into());
        }
        let mut remarques = Vec::new();
        let mut role = None;
        for agent in &choisis {
            if let Some(r) = voulu.role {
                role = Some(self.role_demande(agent, r)?.id);
            }
            if let Some(e) = voulu.effort {
                remarques.extend(juger_effort(agent, e, vus)?);
            }
        }
        let reglages = ThreadSettings {
            role,
            effort: voulu.effort.map(|e| e.trim().to_string()),
            copy: voulu.copie,
        };
        let moi = project.agents.iter().find(|a| a.id == qui.agent());
        for agent in &choisis {
            let prix = self.inner.prix_de(agent, moi, vus);
            remarques.push(format!("« {} » : {prix}.", agent.name.trim()));
        }
        let membres: Vec<String> = choisis.iter().map(|a| a.id.clone()).collect();
        let origine = Origine {
            par: qui.agent(),
            parent: Some(qui.fil()),
        };
        let mut st = self.inner.state.lock().unwrap();
        if st.closed {
            return Err(tr!("Le projet est fermé.").into());
        }
        let fil = self
            .inner
            .open_channel(&origine, voulu.nom, &membres, reglages)?;
        let mut message = new_message(&actor, &fil.id, voulu.mission, MessageStatus::Done);
        message.thread = qui.ailleurs_que(&fil.id);
        self.inner.post(&mut st, message);
        st.fils_ouverts += 1;
        if st.fils_ouverts.is_multiple_of(BEAUCOUP) {
            let texte = tr!(
                "Les agents ont ouvert {} fils depuis ton dernier message. Rien n'est arrêté : pour arrêter un fil, ouvre-le et arrête ceux qui y travaillent.",
                st.fils_ouverts
            );
            self.inner.post_system(&mut st, &texte);
        }
        Ok((fil, remarques))
    }

    /// Quelqu'un travaille-t-il dans ce fil, ou attend-il son tour ?
    pub(crate) fn fil_occupe(&self, fil: &str) -> bool {
        let st = self.inner.state.lock().unwrap();
        let mut toutes = st.agents.iter();
        toutes.any(|(i, rt)| i.fil() == fil && (rt.running || rt.en_file.is_some()))
    }

    /// L'agent range un fil fini, avec ceux qu'on a ouverts de là.
    pub(crate) fn tool_close(&self, qui: &Instance, fil: &str) -> Result<String, String> {
        let (id, nom) = self.reachable(qui, fil)?;
        if id == MAIN_CHANNEL {
            return Err(tr!("Le fil principal ne se range pas.").into());
        }
        if descendance(&self.inner.channels(), &id).contains(qui.fil()) {
            return Err(tr!(
                "Tu travailles dans ce fil : finis ta réponse, et celui qui l'a ouvert le rangera."
            )
            .into());
        }
        let mut st = self.inner.state.lock().unwrap();
        self.inner.fermer_avec_ses_fils(&mut st, &id);
        drop(st);
        self.inner.trier_copies();
        Ok(tr!("Fil « {nom} » rangé."))
    }

    /// L'humain range un fil, ou le rouvre.
    pub fn close_channel(&self, id: &str, ferme: bool) {
        let mut st = self.inner.state.lock().unwrap();
        if ferme {
            self.inner.fermer_avec_ses_fils(&mut st, id);
            drop(st);
            self.inner.trier_copies();
        } else {
            self.inner.ranger_fil(id, false);
        }
    }

    /// L'humain ouvre un fil avec des agents (ids).
    pub fn open_channel(
        &self,
        actor: &Actor,
        name: Option<&str>,
        members: &[String],
        settings: ThreadSettings,
    ) {
        let st = self.inner.state.lock().unwrap();
        if st.closed {
            return;
        }
        let origine = Origine {
            par: &actor.id,
            parent: None,
        };
        let _ = self.inner.open_channel(&origine, name, members, settings);
    }

    /// Ce que l'agent peut confier, et à quel prix : une remarque par agent.
    pub(super) async fn offres(
        &self,
        qui: &Instance,
        project: &ProjectInfo,
    ) -> BTreeMap<String, String> {
        let vus = self.inner.agents.snapshot().await;
        let moi = project.agents.iter().find(|a| a.id == qui.agent());
        let une = |a: &ProjectAgent| {
            let mut dit = self.inner.prix_de(a, moi, &vus);
            dit.push_str(&format!(
                " ; {}",
                combien(a.instances(self.inner.est_local(a)))
            ));
            if let Some((p, dite)) = a.efforts.as_ref().and_then(|p| Some((p, plage(p)?))) {
                let mot = if p.strict {
                    tr!("permis")
                } else {
                    tr!("conseillé")
                };
                dit.push_str(&format!(" ; effort {mot} {dite}"));
            }
            (a.id.clone(), dit)
        };
        project.agents.iter().map(une).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fil(id: &str, parent: Option<&str>) -> Channel {
        Channel {
            id: id.into(),
            name: id.into(),
            members: vec![],
            created_by: "a1".into(),
            parent: parent.map(String::from),
            at: String::new(),
            settings: ThreadSettings::default(),
            closed: false,
        }
    }

    #[test]
    fn a_thread_goes_with_those_opened_from_it() {
        let fils = [
            fil("a", Some("fil")),
            fil("b", Some("a")),
            fil("c", None),
            fil("d", Some("b")),
            fil("e", Some("c")),
        ];
        let de = |id: &str| {
            let mut l: Vec<String> = descendance(&fils, id).into_iter().collect();
            l.sort();
            l
        };
        assert_eq!(de("a"), ["a", "b", "d"]);
        assert_eq!(de("c"), ["c", "e"]);
        assert_eq!(de("d"), ["d"]);
    }

    #[test]
    fn a_price_is_said_in_words() {
        let t = Tarifs::livres();
        let prix = |m: &str| t.trouver("claude-code", m).unwrap();
        let (opus, haiku) = (prix("claude-opus-5-5"), prix("claude-haiku-5-5"));
        let tache = Tache::default();
        let dit = |p, m| dire_le_prix(p, m, &tache);
        let seul = dit(&opus, None);
        assert!(
            seul.starts_with("environ ") && seul.ends_with("$ la tâche moyenne"),
            "{seul}"
        );
        let moins = dit(&haiku, Some(&opus));
        assert!(
            moins.contains(", 0,")
                && moins.contains(" fois le tien, plus cher au-delà de 100\u{a0}000 jetons"),
            "{moins}"
        );
        let plus = dit(&opus, Some(&haiku));
        assert!(plus.ends_with(" fois le tien"), "{plus}");
        assert_eq!(
            dit(&Trouve::Local, Some(&opus)),
            "gratuit (modèle de ce PC)"
        );
    }

    #[test]
    fn a_big_ratio_has_no_decimals() {
        let api = |entree| {
            let base = binome_prix::Tarif {
                entree,
                sortie: entree,
                cache_lu: entree,
                cache_ecrit: entree,
            };
            Trouve::Api(binome_prix::Prix {
                base,
                paliers: vec![],
            })
        };
        let dit = |fois: u64| {
            let un = 1_000_000;
            dire_le_prix(&api(fois * un), Some(&api(un)), &Tache::default())
        };
        assert!(dit(9).ends_with(", 9,0 fois le tien"), "{}", dit(9));
        assert!(dit(10).ends_with(", 10 fois le tien"), "{}", dit(10));
    }

    fn assistant() -> ProjectAgent {
        serde_json::from_value(serde_json::json!({
            "id": "a1", "name": "Assistant", "harness": "opencode"
        }))
        .unwrap()
    }

    #[test]
    fn an_effort_the_harness_does_not_know_is_refused() {
        let choix = |v: &str| binome_agents::acp::Choice {
            value: v.into(),
            name: v.into(),
        };
        let effort = binome_agents::acp::ConfigOption {
            id: "effort".into(),
            name: "Effort".into(),
            category: Some("thought_level".into()),
            current_value: "bas".into(),
            values: vec![choix("bas"), choix("haut")],
        };
        let handshake = binome_agents::acp::Handshake {
            protocol_version: 1,
            agent_name: None,
            agent_version: None,
            auth_methods: vec![],
            capabilities: serde_json::Value::Null,
            options: vec![effort],
            connected: None,
        };
        let vus = Discovery {
            agents: vec![binome_agents::DetectedAgent {
                id: "opencode",
                name: "opencode",
                vendor: "",
                path: Default::default(),
                version: None,
                acp: None,
                enabled: true,
                status: AgentStatus::Ready { handshake },
            }],
            ..Default::default()
        };
        assert_eq!(juger_effort(&assistant(), "haut", &vus), Ok(None));
        assert_eq!(
            juger_effort(&assistant(), "extrême", &vus).unwrap_err(),
            "« Assistant » ne connaît pas l'effort « extrême ». Choisis : bas, haut."
        );
        // Un harness qui ne dit rien de ses efforts les accepte tous.
        let rien = Discovery::default();
        assert_eq!(juger_effort(&assistant(), "extrême", &rien), Ok(None));
    }

    #[test]
    fn a_thread_changes_where_an_agent_works() {
        let la = |voulu: Option<bool>, avant: Option<Workspace>| {
            let mut agent = assistant();
            agent.overrides.workspace = avant;
            let fil = ThreadSettings {
                copy: voulu,
                ..Default::default()
            };
            regler(&mut agent, &fil);
            agent.overrides.workspace
        };
        use Workspace::{Copy, Project, Shared};
        assert_eq!(la(None, Some(Copy)), Some(Copy));
        assert_eq!(la(Some(true), Some(Project)), Some(Copy));
        assert_eq!(la(Some(false), Some(Copy)), Some(Shared));
        assert_eq!(la(Some(false), None), Some(Shared));
        // Réglé pour rester dans le projet, il y reste.
        assert_eq!(la(Some(false), Some(Project)), Some(Project));
    }

    #[test]
    fn a_range_is_said_in_words() {
        let p = |min: Option<&str>, max: Option<&str>| {
            plage(&EffortRange {
                min: min.map(String::from),
                max: max.map(String::from),
                strict: false,
            })
        };
        assert_eq!(p(Some("low"), Some("high")).unwrap(), "de low à high");
        assert_eq!(p(Some("low"), None).unwrap(), "à partir de low");
        assert_eq!(p(None, Some("high")).unwrap(), "jusqu'à high");
        assert_eq!(p(None, None), None);
    }
}
