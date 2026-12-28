//! Où tourne le back-end d'une carte (voir `docs/back-end.md` § 2) : toujours
//! dans un conteneur, sans aucun droit, avec ce que l'humain a permis.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use binome_agents::acp::AcpCommand;
use binome_agents::container::{self, Mount, NetworkPlan, Runtime as Engine};
use binome_agents::places::Place;
use binome_core::cartes::{AccesProjet, Backend, Programme};
use binome_core::recettes::Recettes;
use binome_machines::Genre;
use binome_store::Store;
use binome_store::settings::ContainerPref;

use super::recettes::RECETTES;
use super::reseau::NetworkPolicy;
use super::{Chat, resources, runtime_choice};
use crate::cartes::prise::MONTAGE;
use crate::depot::lancer::{dernieres, executer_au_plus};
use crate::maitre::Chez;
use crate::reseau::Gate;

/// Une image d'ailleurs peut être lourde : une demi-heure.
const TELECHARGER: Duration = Duration::from_secs(1800);

/// Un back-end prêt à partir. Tout se rend quand on le lâche.
pub(crate) struct Lancement {
    pub(crate) commande: AcpCommand,
    pub(crate) retirer: AcpCommand,
    pub(crate) _porte: Option<Gate>,
    pub(crate) _place: Place,
    pub(crate) _chez: Chez,
}

/// Le dossier que voit le conteneur, et celui qui l'efface à la fin.
pub(crate) struct DossierDePrise {
    pub(crate) dossier: PathBuf,
    _tenu: tempfile::TempDir,
}

/// Ce que gardent les back-ends d'un projet ; effacé avec lui.
pub(crate) fn dossier(store: &Store, projet: &str) -> PathBuf {
    store
        .root()
        .join(".conteneurs")
        .join("backends")
        .join(projet)
}

/// Dit, sans ouvrir le projet, qu'une de ses cartes tourne toujours.
const PERMANENT: &str = "toujours";

pub(crate) fn a_un_permanent(store: &Store, projet: &str) -> bool {
    dossier(store, projet).join(PERMANENT).exists()
}

/// Un dossier où écrit le conteneur, quel que soit son utilisateur. Ses parents
/// ne sont qu'au moteur.
fn ouvert_a_tous(d: PathBuf) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(&d)?;
    std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o777))?;
    d.canonicalize()
}

impl Chat {
    /// Le projet a-t-il un back-end qui tourne toujours ? Binome l'ouvrira alors
    /// en démarrant.
    pub(crate) fn noter_permanent(&self, oui: bool) -> std::io::Result<()> {
        let dossier = dossier(&self.inner.store, &self.inner.project_id);
        let marque = dossier.join(PERMANENT);
        if oui == marque.exists() {
            return Ok(());
        }
        if oui {
            std::fs::create_dir_all(&dossier)?;
            std::fs::write(marque, "")
        } else {
            std::fs::remove_file(marque)
        }
    }

    /// Le moteur de ce back-end, et d'où il part.
    async fn chez_backend(&self, agent: Option<&str>, dire: impl Fn(&str)) -> Result<Chez, String> {
        let (_, _, effective) = self.droits(agent)?;
        // Du code d'agent, sans personne devant : jamais sur le PC, même quand
        // les agents y travaillent.
        let pref = match effective.containers {
            ContainerPref::Off => ContainerPref::Auto,
            p => p,
        };
        let moteurs = container::find_runtimes(&self.inner.agents.search_dirs());
        let moteur = container::pick(&moteurs, runtime_choice(pref))
            .ok()
            .flatten()
            .ok_or("Le back-end d'une carte demande Podman ou Docker, et aucun n'est installé.")?;
        self.inner.chez(moteur, &effective, dire).await
    }

    /// Prépare le lancement. `cle` nomme le dossier de la carte ; `ouvrir`
    /// remplit la prise (code et sockets) avant que le conteneur ne parte.
    pub(crate) async fn preparer_backend<G>(
        &self,
        b: &Backend,
        createur: Option<&str>,
        cle: &str,
        ouvrir: impl FnOnce(&Path) -> std::io::Result<G>,
        dire: impl Fn(&str),
    ) -> Result<(Lancement, DossierDePrise, G), String> {
        let inner = &self.inner;
        // Un agent retiré du projet laisse ses cartes : elles suivent le projet.
        let agent = createur.filter(|a| self.droits(Some(a)).is_ok());
        let (_, _, effective) = self.droits(agent)?;
        let chez = self.chez_backend(agent, &dire).await?;
        let rate = |e: std::io::Error| format!("Conteneur du back-end : {e}.");
        let image = match &b.programme {
            Programme::Image { image, .. } => {
                telecharger(chez.machine(), image, &dire).await?;
                image.clone()
            }
            _ => {
                container::ensure_recettes_image(chez.machine(), &Recettes::vides(), false, &dire)
                    .await?
            }
        };
        chez.apporter(&image, &dire).await?;

        let base = dossier(&inner.store, &inner.project_id).join(cle);
        std::fs::create_dir_all(&base).map_err(rate)?;
        let prive = std::fs::Permissions::from_mode(0o700);
        std::fs::set_permissions(&base, prive).map_err(rate)?;
        let garde = |nom: &str| ouvert_a_tous(base.join(nom)).map_err(rate);
        let (home, donnees) = (garde("home")?, garde("donnees")?);
        let projet = match b.projet {
            AccesProjet::Aucun => garde("vide")?,
            AccesProjet::Lire | AccesProjet::Ecrire => {
                let (travail, _) = self.lieux_carte(agent)?;
                std::fs::create_dir_all(&travail).map_err(rate)?;
                travail.canonicalize().map_err(rate)?
            }
        };
        let prise = prise(&chez).map_err(rate)?;
        let garde = ouvrir(&prise.dossier).map_err(rate)?;

        let (network, porte) = if b.reseau {
            let policy = NetworkPolicy {
                inner: Arc::downgrade(inner),
                agent_id: agent.unwrap_or(RECETTES).to_string(),
                harness: String::new(),
                session: Arc::default(),
                mcp_hosts: Vec::new(),
            };
            let prive = chez.dossier_de_sockets().map_err(rate)?;
            let gate = crate::reseau::open_gate(prive, Arc::new(policy), &[], Arc::default())
                .map_err(rate)?;
            let dir = gate.dir().to_path_buf();
            let relays = Vec::new();
            (NetworkPlan::Filtered { dir, relays }, Some(gate))
        } else {
            (NetworkPlan::Off, None)
        };
        let limites = resources(&effective);
        let options = container::RunOptions {
            project: inner.project_id.clone(),
            read_only: b.projet != AccesProjet::Ecrire,
            cpus: limites.cpus,
            memory: limites.memory,
            network,
            ..Default::default()
        };
        let mut demande = options.demande(Genre::Carte, agent, &image, b.vie);
        demande.machine = b.machine.clone();
        let attendre = |raison: &str| dire(&format!("En attente d'une place : {raison}"));
        let place = inner.agents.places().prendre(demande, attendre).await?;
        let suffixe = binome_core::new_id();
        let nom = container::container_name(&inner.project_id, "carte", &suffixe[..6]);
        let run = container::Run {
            image: &image,
            name: &nom,
            project_dir: &projet,
            home: &home,
            workdir: "/donnees",
            env: [
                format!("BINOME_CARTE={MONTAGE}"),
                "PYTHONUNBUFFERED=1".into(),
                "PYTHONDONTWRITEBYTECODE=1".into(),
            ]
            .into(),
            program: programme(b),
        };
        let montages = [
            Mount {
                host: donnees,
                target: "/donnees".into(),
                write: true,
            },
            Mount {
                host: prise.dossier.clone(),
                target: MONTAGE.into(),
                write: false,
            },
        ];
        let depart = chez.lancer_sans_droits(run, &options, &montages)?;
        let lancement = Lancement {
            commande: depart.commande,
            retirer: depart.retirer,
            _porte: porte,
            _place: place,
            _chez: chez,
        };
        Ok((lancement, prise, garde))
    }
}

/// Le dossier de la prise. Sur l'ordinateur, il est dans un dossier privé, pour
/// que lui-même puisse s'ouvrir à l'utilisateur du conteneur.
fn prise(chez: &Chez) -> std::io::Result<DossierDePrise> {
    let tenu = chez.dossier_de_sockets()?;
    let dossier = match chez {
        Chez::Machine(_) => tenu.path().join("carte"),
        Chez::Projet(_) => tenu.path().to_path_buf(),
    };
    std::fs::create_dir_all(&dossier)?;
    std::fs::set_permissions(&dossier, std::fs::Permissions::from_mode(0o755))?;
    Ok(DossierDePrise {
        dossier,
        _tenu: tenu,
    })
}

fn programme(b: &Backend) -> Vec<String> {
    match &b.programme {
        Programme::Python => vec!["python3".into(), format!("{MONTAGE}/code/lancer.py")],
        Programme::JavaScript => vec!["node".into(), format!("{MONTAGE}/code/lancer.mjs")],
        Programme::Image { commande, .. } => commande.clone(),
    }
}

/// Une image d'ailleurs, prise une seule fois.
async fn telecharger(moteur: &Engine, image: &str, dire: impl Fn(&str)) -> Result<(), String> {
    if container::has_image(moteur, image).await? {
        return Ok(());
    }
    dire(&format!("Téléchargement de l'image {image}…"));
    let c = moteur.commande(vec!["pull".into(), image.into()]);
    let mut p = tokio::process::Command::new(&c.program);
    p.args(&c.args);
    match executer_au_plus(p, &[], None, 1 << 20, TELECHARGER).await? {
        Some(s) if s.bonne() => Ok(()),
        Some(s) => Err(format!(
            "Image {image} impossible à télécharger : {}",
            dernieres(&s.erreur)
        )),
        None => Err(format!(
            "Image {image} : téléchargement arrêté après 30 minutes."
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_language_has_its_launcher() {
        let dit = |v| programme(&Backend::lire(&v).unwrap()).join(" ");
        assert_eq!(
            dit(json!({ "langage": "python" })),
            "python3 /run/carte/code/lancer.py"
        );
        assert_eq!(
            dit(json!({ "langage": "javascript" })),
            "node /run/carte/code/lancer.mjs"
        );
        assert_eq!(dit(json!({ "image": "a", "commande": ["b", "c"] })), "b c");
        assert_eq!(dit(json!({ "image": "a" })), "");
    }
}
