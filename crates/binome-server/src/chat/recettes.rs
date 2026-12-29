//! Le lancement d'une recette (voir `docs/apercu.md`) : où elle tourne (dans
//! un conteneur du projet, ou sur le PC si les conteneurs sont coupés), avec
//! quel réseau, quels dossiers et quels secrets. Les droits sont ceux de
//! l'agent qui la lance, ou ceux du projet pour l'humain.

use std::path::PathBuf;
use std::sync::Arc;

use binome_agents::acp::AcpCommand;
use binome_agents::container::{self, Runtime as Engine};
use binome_agents::places::Place as PlaceMachine;
use binome_core::recettes::{Recette, Recettes};
use binome_langue::tr;
use binome_machines::{Genre, Vie};
use binome_store::coffre::Masque;
use binome_store::folders;
use binome_store::heritage::{Effective, GraphicApps};
use binome_store::reseau::{NetworkMode, Rules};
use binome_store::{ProjectAgent, ProjectInfo};

use super::reseau::NetworkPolicy;
use super::{Chat, Instance, resources, runtime_choice};
use crate::maitre::Chez;
use crate::recettes::apercu::Cible;
use crate::recettes::services::EnMarche;
use crate::reseau::Gate;

/// Qui lance une recette quand ce n'est pas un agent.
pub(crate) const RECETTES: &str = "recettes";

/// Où le conteneur trouve le dossier de la socket de son écran.
const ECRAN_MONTE: &str = "/run/ecran";

/// Une recette prête à partir.
pub(crate) struct Lancement {
    pub(crate) programme: AcpCommand,
    /// Où se lance le programme, sur le PC.
    pub(crate) dossier: PathBuf,
    /// Ce qui retire le conteneur à la fin.
    pub(crate) retirer: Option<AcpCommand>,
    /// Où répond l'application d'un serveur.
    pub(crate) cible: Option<Cible>,
    /// Les seuls domaines que sa page peut joindre (réseau en liste blanche).
    pub(crate) domaines: Option<Vec<String>>,
    pub(crate) masque: Arc<Masque>,
    /// Le réseau filtré du conteneur, ouvert tant que la recette tourne.
    pub(crate) porte: Option<Gate>,
    /// La place du conteneur sur sa machine.
    pub(crate) place: Option<PlaceMachine>,
    /// D'où il part : le conteneur du projet reste ouvert avec lui.
    pub(crate) _chez: Option<Chez>,
    /// Sa fenêtre s'ouvre sur le bureau de l'humain, pas dans une carte.
    pub(crate) bureau: bool,
    /// Les services d'un fichier Compose.
    pub(crate) services: Option<Arc<EnMarche>>,
    /// Le dossier de ses sockets, effacé à la fin.
    pub(crate) prive: Option<tempfile::TempDir>,
    /// Compose la lance : il ne voit pas tout l'environnement de Binome.
    pub(crate) compose: bool,
    /// La copie d'où se fabriquent ses images, effacée à la fin.
    pub(crate) _copie: Option<tempfile::TempDir>,
}

/// Les ports donnés aux applications. Le système prend les siens plus haut
/// (à partir de 32768) pour toute connexion qui sort : un port tiré là-bas peut
/// être repris avant que l'application ne l'ouvre.
const PORTS: std::ops::Range<u16> = 20_000..30_000;

/// Le prochain port libre du PC ; deux lancements n'ont jamais le même.
fn port_libre() -> Result<u16, String> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static RANG: AtomicU32 = AtomicU32::new(0);
    // Deux moteurs sur le même PC ne commencent pas au même endroit.
    let depart = std::process::id().wrapping_mul(97);
    PORTS
        .map(|_| {
            let rang = depart.wrapping_add(RANG.fetch_add(1, Ordering::Relaxed));
            PORTS.start + (rang % PORTS.len() as u32) as u16
        })
        .find(|p| std::net::TcpListener::bind(("127.0.0.1", *p)).is_ok())
        .ok_or_else(|| tr!("Aucun port libre.").into())
}

/// Un programme répond-il déjà sur ce port du PC ? L'aperçu montrerait le
/// sien à la place de l'application.
async fn port_pris(port: u16) -> bool {
    use tokio::net::TcpStream;
    TcpStream::connect(("127.0.0.1", port)).await.is_ok()
        || TcpStream::connect(("::1", port)).await.is_ok()
}

/// La commande de la recette. Une construction passe après le reste du PC ;
/// un serveur répond à l'humain, il garde sa priorité.
fn programme(r: &Recette) -> Vec<String> {
    let shell = ["sh", "-c", &r.commande];
    let mots: &[&str] = if r.serveur {
        &[]
    } else {
        &["nice", "-n", "10"]
    };
    mots.iter().chain(&shell).map(|m| m.to_string()).collect()
}

impl Chat {
    /// Le projet, l'agent `agent` et les réglages qui valent pour lui.
    pub(super) fn droits(
        &self,
        agent: Option<&Instance>,
    ) -> Result<(ProjectInfo, Option<ProjectAgent>, Effective), String> {
        let project = self
            .inner
            .store
            .project(&self.inner.project_id)
            .map_err(|e| tr!("Projet illisible : {e}"))?;
        let trouve = agent
            .map(|id| {
                project
                    .agents
                    .iter()
                    .find(|a| a.id == id.agent())
                    .cloned()
                    .ok_or(tr!(
                        "L'agent qui a lancé la recette n'est plus dans le projet."
                    ))
            })
            .transpose()?;
        let effective = self
            .inner
            .effective(&project, trouve.as_ref().map(|a| &a.overrides));
        Ok((project, trouve, effective))
    }

    /// Le moteur de conteneurs des recettes de cet appelant (`None` : le PC).
    pub(crate) async fn moteur_des_recettes(
        &self,
        agent: Option<&Instance>,
    ) -> Result<Option<Engine>, String> {
        let (_, _, effective) = self.droits(agent)?;
        let discovery = self.inner.agents.snapshot().await;
        container::pick(
            &discovery.container_runtimes,
            runtime_choice(effective.containers),
        )
    }

    /// Prépare le lancement de `recette` : l'image (construite si elle
    /// manque), le réseau, les dossiers et les secrets. `ailleurs` : le dossier
    /// qui remplace celui de travail. `ports` : ceux des services du projet en
    /// marche, que la recette joint.
    pub(crate) async fn preparer_recette(
        &self,
        recettes: &Recettes,
        recette: &Recette,
        agent: Option<&Instance>,
        ailleurs: Option<&std::path::Path>,
        ports: &[u16],
        etape: impl Fn(&str),
    ) -> Result<Lancement, String> {
        let inner = &self.inner;
        let (project, _, effective) = self.droits(agent)?;
        let appelant = agent
            .cloned()
            .unwrap_or_else(|| Instance::principale(RECETTES));
        let settings = inner
            .store
            .settings()
            .map_err(|e| tr!("Réglages illisibles : {e}"))?;
        let values = inner.project_secrets(&settings, &project).await?;
        let secrets = inner.received_secrets(&settings, &project, &appelant, values);
        let (mut travail, mut dossiers) = self.lieux_carte(agent.map(|a| a.agent()))?;
        if let Some(copie) = ailleurs {
            // Comme pour son agent : les dossiers partagés s'y lisent.
            travail = copie.to_path_buf();
            dossiers.iter_mut().for_each(|c| c.folder.write = false);
        }
        std::fs::create_dir_all(&travail)
            .map_err(|e| tr!("Dossier de travail inutilisable : {e}."))?;
        let moteur = self.moteur_des_recettes(agent).await?;
        let bureau = recette.ecran && effective.graphic_apps != GraphicApps::Card;
        let chez = match moteur {
            None => {
                super::exiger_un_conteneur(&effective)?;
                None
            }
            Some(_) if bureau && effective.strong_barrier => {
                return Err(tr!("Derrière « Barrière renforcée », une application ne s'ouvre pas sur le bureau du PC : ouvre-la dans une carte, ou coupe ce réglage.").into());
            }
            // Le bureau de l'ordinateur ne se joint que depuis lui.
            Some(moteur) if bureau => Some(Chez::Machine(moteur)),
            Some(moteur) => Some(inner.chez(moteur, &effective, &etape).await?),
        };
        let regle = effective.network != NetworkMode::Unlimited;
        let filtered = chez.as_ref().is_some_and(|c| c.filtre(regle));
        let port = match (recette.serveur && !recette.ecran, recette.port) {
            (false, _) => None,
            (true, Some(p)) => Some(p),
            (true, None) => Some(port_libre()?),
        };
        if let Some(p) = recette.port.filter(|_| recette.serveur && !filtered)
            && port_pris(p).await
        {
            return Err(tr!(
                "Le port {p} est déjà pris par un autre programme de ce PC : arrête-le, ou change le port de la recette."
            ));
        }
        let mut lancement = Lancement {
            programme: AcpCommand {
                program: PathBuf::new(),
                args: Vec::new(),
                env: secrets.clone(),
            },
            dossier: travail.join(&recette.dossier),
            retirer: None,
            cible: port.map(Cible::Tcp),
            domaines: None,
            masque: inner.masque(),
            porte: None,
            place: None,
            _chez: None,
            bureau,
            services: None,
            prive: None,
            compose: false,
            _copie: None,
        };
        let rate = |e: std::io::Error| tr!("Conteneur de la recette : {e}.");
        let mut mots = programme(recette);
        // Où l'écran d'une application se laisse joindre.
        let ecran = if recette.ecran && !bureau {
            let prive = match &chez {
                Some(chez) => chez.dossier_de_sockets(),
                None => crate::reseau::socket_dir(),
            };
            let prive = prive.map_err(rate)?;
            let socket = prive.path().join(container::SCREEN_SOCKET);
            lancement.prive = Some(prive);
            lancement.cible = Some(Cible::Ecran(socket.clone()));
            Some(socket)
        } else {
            None
        };
        let Some(chez) = chez else {
            if !lancement.dossier.is_dir() {
                return Err(tr!(
                    "Le dossier « {} » de la recette n'existe pas.",
                    recette.dossier
                ));
            }
            if let (Some(socket), Some(prive)) = (&ecran, &lancement.prive) {
                let script = prive.path().join("binome-ecran");
                std::fs::write(&script, container::ECRAN).map_err(rate)?;
                let mut avant = vec!["sh".to_string()];
                avant.extend([&script, socket].map(|c| c.display().to_string()));
                mots.splice(0..0, avant);
            }
            lancement.programme.program = mots[0].clone().into();
            lancement.programme.args = mots[1..].to_vec();
            let env = &mut lancement.programme.env;
            env.extend(port.map(|p| ("PORT".to_string(), p.to_string())));
            // Un outil qui ouvre un navigateur en ouvrirait un à chaque relance.
            env.push(("BROWSER".into(), "none".into()));
            return Ok(lancement);
        };

        let imbrique = effective.nested_podman;
        let moteur = chez.machine();
        container::check_nested(moteur, imbrique)?;
        let image = container::ensure_recettes_image(moteur, recettes, imbrique, &etape).await?;
        chez.apporter(&image, &etape).await?;
        let caches = crate::recettes::dossier_caches(&inner.store, &inner.project_id);
        std::fs::create_dir_all(&caches).map_err(rate)?;
        let caches = caches.canonicalize().map_err(rate)?;
        let travail = travail.canonicalize().map_err(rate)?;
        let mut env = vec!["BROWSER=none".to_string()];
        env.extend(port.map(|p| format!("PORT={p}")));
        let network = if filtered {
            // Les modèles locaux, que l'application peut appeler ; pas le
            // moteur : une recette n'a rien à lui demander.
            let moteur_http = inner.mcp.port();
            let mut relays = inner.relayed_ports().await;
            // Une base du projet se joint comme sur le PC.
            relays.extend(ports);
            relays.retain(|p| *p != moteur_http && Some(*p) != port);
            relays.sort_unstable();
            relays.dedup();
            let policy = NetworkPolicy {
                inner: Arc::downgrade(inner),
                qui: appelant.clone(),
                harness: String::new(),
                session: Arc::default(),
                mcp_hosts: Vec::new(),
            };
            let dir = chez.dossier_de_sockets().map_err(rate)?;
            let gate = crate::reseau::open_gate(dir, Arc::new(policy), &relays, Arc::default())
                .map_err(rate)?;
            let dir = gate.dir().to_path_buf();
            if let Some(p) = port {
                env.push(container::app_entry(p));
                lancement.cible = Some(Cible::Unix(dir.join(container::APP_SOCKET)));
            }
            if effective.network == NetworkMode::Allowlist {
                lancement.domaines = Some(Rules::of(&effective, "").domains);
            }
            lancement.porte = Some(gate);
            container::NetworkPlan::Filtered { dir, relays }
        } else {
            container::NetworkPlan::Host
        };
        let mut mounts: Vec<container::Mount> = dossiers
            .into_iter()
            .filter(|c| c.problem.is_none())
            .map(|c| container::Mount {
                target: folders::mount_point(&c.folder.name),
                host: c.folder.path.into(),
                write: c.folder.write,
            })
            .collect();
        let limites = resources(&effective);
        let mut volumes = Vec::new();
        let mut devices = container::nested_devices(imbrique);
        if bureau {
            let prive = crate::reseau::socket_dir().map_err(rate)?;
            let copie = prive.path().join("cle-x11");
            let var = |n: &str| std::env::var(n).ok();
            let session =
                super::bureau::ouvrir(effective.graphic_apps, &copie, var, |f| f.exists())?;
            if let Some(cle) = &session.cle {
                let cle = std::fs::read(cle).map_err(rate)?;
                std::fs::write(&copie, super::bureau::cle_universelle(&cle)).map_err(rate)?;
            }
            lancement.prive = Some(prive);
            volumes.extend(session.volumes);
            env.extend(session.env);
            devices.extend(session.appareils);
        }
        if let Some(socket) = &ecran {
            // Un dossier à lui : /run/binome est celui du réseau filtré.
            mounts.push(container::Mount {
                host: socket.parent().unwrap_or(socket).to_path_buf(),
                target: ECRAN_MONTE.into(),
                write: true,
            });
            let dedans = format!("{ECRAN_MONTE}/{}", container::SCREEN_SOCKET);
            mots.splice(0..0, ["binome-ecran".to_string(), dedans]);
        }
        let options = container::RunOptions {
            project: inner.project_id.clone(),
            volumes,
            read_only: false,
            cpus: limites.cpus,
            memory: limites.memory,
            network,
            pass_env: secrets.iter().map(|(name, _)| name.clone()).collect(),
            devices,
        };
        let genre = match (recette.ecran, recette.serveur) {
            (true, _) => Genre::Bureau,
            (false, true) => Genre::Service,
            (false, false) => Genre::Recette,
        };
        let demande = options.demande(genre, agent.map(|a| a.agent()), &image, Vie::Ouverte);
        let attendre = |raison: &str| etape(&tr!("En attente d'une place : {raison}"));
        let place = inner.agents.places().prendre(demande, attendre).await?;
        lancement.place = Some(place);
        let suffixe = binome_core::new_id();
        let nom = container::container_name(&inner.project_id, RECETTES, &suffixe[..6]);
        let workdir = match recette.dossier.trim_matches('/') {
            "" => super::CONTAINER_WORKDIR.to_string(),
            d => format!("{}/{d}", super::CONTAINER_WORKDIR),
        };
        let run = container::Run {
            image: &image,
            name: &nom,
            project_dir: &travail,
            home: &caches,
            workdir: &workdir,
            env,
            program: mots,
        };
        let depart = chez.lancer(run, &options, &mounts)?;
        lancement.programme = depart.commande;
        lancement.programme.env.extend(secrets);
        lancement.dossier = travail;
        lancement.retirer = Some(depart.retirer);
        lancement._chez = Some(chez);
        Ok(lancement)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_launch_gets_a_free_port_that_the_system_never_takes() {
        let donnes: Vec<u16> = (0..=PORTS.len()).map(|_| port_libre().unwrap()).collect();
        assert!(donnes.iter().all(|p| (20_000..30_000).contains(p)));
        let premiers: std::collections::HashSet<_> = donnes[..1000].iter().collect();
        assert_eq!(premiers.len(), 1000, "jamais deux fois le même");
        // Un port déjà ouvert est sauté.
        // Un autre essai peut prendre le port donné : on en redemande un.
        let prendre = |_| std::net::TcpListener::bind(("127.0.0.1", port_libre().ok()?)).ok();
        let occupe = (0..100).find_map(prendre).unwrap();
        let occupe = occupe.local_addr().unwrap().port();
        let pris = std::net::TcpListener::bind(("127.0.0.1", occupe + 1));
        assert_ne!(port_libre().unwrap(), occupe + 1);
        drop(pris);
    }

    #[test]
    fn a_build_runs_after_the_rest_a_server_does_not() {
        let lire = |serveur: bool| -> Recette {
            serde_json::from_value(serde_json::json!({ "commande": "a && b", "serveur": serveur }))
                .unwrap()
        };
        assert_eq!(
            programme(&lire(false)),
            ["nice", "-n", "10", "sh", "-c", "a && b"]
        );
        assert_eq!(programme(&lire(true)), ["sh", "-c", "a && b"]);
    }
}
