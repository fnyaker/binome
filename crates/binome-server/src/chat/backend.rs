//! Où tourne le back-end d'une carte (voir `docs/back-end.md` § 2) : toujours
//! dans un conteneur, sans aucun droit, avec ce que l'humain a permis.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use binome_agents::acp::AcpCommand;
use binome_agents::container::{self, Mount, NetworkPlan, Runtime as Engine};
use binome_agents::hublot::ensure_hublot_image;
use binome_agents::places::Place;
use binome_core::cartes::{AccesProjet, Backend, Programme};
use binome_core::recettes::Recettes;
use binome_langue::tr;
use binome_machines::Genre;
use binome_store::Store;
use binome_store::settings::ContainerPref;

use super::recettes::RECETTES;
use super::reseau::NetworkPolicy;
use super::{Chat, Instance, resources, runtime_choice};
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

/// Dans le dossier d'une carte effacée : depuis quand elle l'est.
const EFFACEE: &str = "effacee";
/// Une carte revient par Ctrl+Z, un projet sort de la corbeille : leurs données
/// les attendent aussi longtemps : trente jours.
const GARDER: Duration = Duration::from_secs(2_592_000);

/// Note que la carte est effacée, ou qu'elle est revenue.
pub(crate) fn noter_effacee(carte: &Path, oui: bool) -> std::io::Result<()> {
    let marque = carte.join(EFFACEE);
    match (oui, marque.exists()) {
        (true, false) if carte.exists() => std::fs::write(marque, ""),
        (false, true) => std::fs::remove_file(marque),
        _ => Ok(()),
    }
}

/// Efface ce qu'ont laissé les cartes effacées depuis longtemps, et les projets
/// sortis de la corbeille.
pub(crate) fn nettoyer(store: &Store, maintenant: SystemTime) {
    let jetes = store.corbeille();
    for projet in sous_dossiers(&store.root().join(".conteneurs").join("backends")) {
        let id = projet.file_name().unwrap_or_default().to_string_lossy();
        if store.project(&id).is_err() {
            if !jetes.iter().any(|j| j.dossier.starts_with(&*id)) {
                effacer(&projet);
            }
            continue;
        }
        for carte in sous_dossiers(&projet) {
            let depuis = std::fs::metadata(carte.join(EFFACEE)).and_then(|m| m.modified());
            let age = depuis.ok().and_then(|d| maintenant.duration_since(d).ok());
            if age.is_some_and(|a| a > GARDER) {
                effacer(&carte);
            }
        }
    }
}

fn sous_dossiers(d: &Path) -> Vec<PathBuf> {
    let entrees = std::fs::read_dir(d).into_iter().flatten().flatten();
    entrees
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect()
}

fn effacer(d: &Path) {
    if let Err(e) = std::fs::remove_dir_all(d) {
        tracing::warn!("données de back-end restées dans {} : {e}", d.display());
    }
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
    async fn chez_backend(
        &self,
        agent: Option<&Instance>,
        dire: impl Fn(&str),
    ) -> Result<Chez, String> {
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
            .ok_or(tr!(
                "Le back-end d'une carte demande Podman ou Docker, et aucun n'est installé."
            ))?;
        self.inner.chez(moteur, &effective, dire).await
    }

    /// Prépare le lancement. `cle` nomme le dossier de la carte ; `ouvrir`
    /// remplit la prise (code et sockets) avant que le conteneur ne parte.
    pub(crate) async fn preparer_backend<G>(
        &self,
        b: &Backend,
        createur: Option<&Instance>,
        cle: &str,
        ouvrir: impl FnOnce(&Path) -> std::io::Result<G>,
        dire: impl Fn(&str),
    ) -> Result<(Lancement, DossierDePrise, G), String> {
        let inner = &self.inner;
        // Un agent retiré du projet laisse ses cartes : elles suivent le projet.
        let agent = createur.filter(|a| self.droits(Some(a)).is_ok());
        let (_, _, effective) = self.droits(agent)?;
        let chez = self.chez_backend(agent, &dire).await?;
        let rate = |e: std::io::Error| tr!("Conteneur du back-end : {e}.");
        let image = match &b.programme {
            Programme::Image { image, .. } => {
                telecharger(chez.machine(), image, &dire).await?;
                image.clone()
            }
            Programme::Hublot { paquets, .. } => {
                ensure_hublot_image(chez.machine(), paquets, b.reseau, &dire).await?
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
                let (travail, _) = self.lieux_carte(agent.map(Instance::agent))?;
                std::fs::create_dir_all(&travail).map_err(rate)?;
                travail.canonicalize().map_err(rate)?
            }
        };
        let prise = prise(&chez).map_err(rate)?;
        let garde = ouvrir(&prise.dossier).map_err(rate)?;

        let (network, porte) = if b.reseau {
            let policy = NetworkPolicy {
                inner: Arc::downgrade(inner),
                qui: agent
                    .cloned()
                    .unwrap_or_else(|| Instance::principale(RECETTES)),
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
        let mut demande = options.demande(Genre::Carte, agent.map(Instance::agent), &image, b.vie);
        demande.machine = b.machine.clone();
        let attendre = |raison: &str| dire(&tr!("En attente d'une place : {raison}"));
        let place = inner.agents.places().prendre(demande, attendre).await?;
        let suffixe = binome_core::new_id();
        let nom = container::container_name(&inner.project_id, "carte", &suffixe[..6]);
        let run = container::Run {
            image: &image,
            name: &nom,
            project_dir: &projet,
            home: &home,
            workdir: if b.est_hublot() { "/root" } else { "/donnees" },
            env: variables(b),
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
        let mut depart = chez.lancer_sans_droits(run, &options, &montages)?;
        // Une image d'ailleurs garde son utilisateur.
        let sien = matches!(b.programme, Programme::Image { .. });
        if let (Chez::Machine(moteur), false) = (&chez, sien) {
            let moi = (rustix::process::getuid(), rustix::process::getgid());
            let moi = (moi.0.as_raw(), moi.1.as_raw());
            if let Some(u) = container::utilisateur(moteur, moi).await {
                depart.commande.args.splice(1..1, ["--user".to_string(), u]);
            }
        }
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

fn variables(b: &Backend) -> Vec<String> {
    let mut v = vec![format!("BINOME_CARTE={MONTAGE}")];
    if b.a_son_code() {
        // Dans l'image de Binome : ce qui s'affiche se lit aussitôt, et Node ne
        // parle pas du proxy à chaque lancement.
        v.extend(
            [
                "PYTHONUNBUFFERED=1",
                "PYTHONDONTWRITEBYTECODE=1",
                "NODE_OPTIONS=--disable-warning=UNDICI-EHPA",
            ]
            .map(String::from),
        );
    }
    if b.est_hublot() {
        // Son dossier à lui, gardé d'un lancement à l'autre.
        v.push("HOME=/root".into());
    }
    v
}

fn programme(b: &Backend) -> Vec<String> {
    match &b.programme {
        Programme::Python => vec!["python3".into(), format!("{MONTAGE}/code/lancer.py")],
        Programme::JavaScript => vec!["node".into(), format!("{MONTAGE}/code/lancer.mjs")],
        Programme::Image { commande, .. } => commande.clone(),
        Programme::Hublot { depart, .. } => {
            let mut p = vec!["hublot-demarrer".to_string()];
            if !depart.trim().is_empty() {
                p.extend(["sh", "-c", depart].map(String::from));
            }
            p
        }
    }
}

/// Une image d'ailleurs, prise une seule fois.
async fn telecharger(moteur: &Engine, image: &str, dire: impl Fn(&str)) -> Result<(), String> {
    if container::has_image(moteur, image).await? {
        return Ok(());
    }
    dire(&tr!("Téléchargement de l'image {image}…"));
    let c = moteur.commande(vec!["pull".into(), image.into()]);
    let mut p = tokio::process::Command::new(&c.program);
    p.args(&c.args);
    match executer_au_plus(p, &[], None, 1_048_576, TELECHARGER).await? {
        Some(s) if s.bonne() => Ok(()),
        Some(s) => Err(tr!(
            "Image {image} impossible à télécharger : {}",
            dernieres(&s.erreur)
        )),
        None => Err(tr!(
            "Image {image} : téléchargement arrêté après 30 minutes."
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_project_that_never_sleeps_is_known_without_opening_it() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(d.path()).unwrap();
        assert!(!a_un_permanent(&store, "p"));
        std::fs::create_dir_all(dossier(&store, "p")).unwrap();
        std::fs::write(dossier(&store, "p").join(PERMANENT), "").unwrap();
        assert!(a_un_permanent(&store, "p"));
    }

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
        assert_eq!(dit(json!({ "hublot": {} })), "hublot-demarrer sh -c foot");
        assert_eq!(
            dit(json!({ "hublot": { "depart": " " } })),
            "hublot-demarrer"
        );
        let vars = |v| variables(&Backend::lire(&v).unwrap());
        assert_eq!(vars(json!({ "image": "a" })), ["BINOME_CARTE=/run/carte"]);
        assert_eq!(
            vars(json!({ "hublot": {} })),
            ["BINOME_CARTE=/run/carte", "HOME=/root"]
        );
        let nos = vars(json!({ "langage": "python" }));
        assert_eq!((nos.len(), &*nos[0]), (4, "BINOME_CARTE=/run/carte"));
    }

    #[test]
    fn data_waits_for_a_card_or_a_project_to_come_back() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(d.path()).unwrap();
        let projet = store.create_project("Mesures").unwrap().id;
        let jete = store.create_project("Ancien").unwrap().id;
        store.trash_project(&jete).unwrap();
        let carte = |projet: &str, nom: &str| {
            let c = dossier(&store, projet).join(nom);
            std::fs::create_dir_all(c.join("donnees")).unwrap();
            c
        };
        let vivante = carte(&projet, "vivante");
        let effacee = carte(&projet, "effacee");
        let revenue = carte(&projet, "revenue");
        let corbeille = carte(&jete, "a");
        let parti = carte("parti", "b");
        noter_effacee(&dossier(&store, &projet).join("jamais"), true).unwrap();
        for (c, oui) in [(&effacee, true), (&revenue, true), (&revenue, false)] {
            noter_effacee(c, oui).unwrap();
            noter_effacee(c, oui).unwrap();
        }
        let la = || [&vivante, &effacee, &revenue, &corbeille, &parti].map(|c| c.exists());

        // Le délai compte depuis la marque : au terme exact, rien ne part encore.
        let marque = std::fs::metadata(effacee.join(EFFACEE)).unwrap();
        let maintenant = marque.modified().unwrap();
        nettoyer(&store, maintenant + GARDER);
        assert_eq!(la(), [true, true, true, true, false]);
        nettoyer(&store, maintenant + GARDER + Duration::from_millis(1));
        assert_eq!(la(), [true, false, true, true, false]);
        assert!(!dossier(&store, &projet).join("jamais").exists());
        store.purge_trash(time::Duration::ZERO, |_| Ok(())).unwrap();
        nettoyer(&store, maintenant);
        assert_eq!(la(), [true, false, true, false, false]);
    }
}
