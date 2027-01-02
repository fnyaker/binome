//! Où part un conteneur de Binome : du moteur de l'ordinateur, ou du conteneur
//! de son projet quand le réglage le demande (voir
//! `docs/conteneur-de-projet.md`). Les lanceurs décrivent ce qu'ils veulent de
//! la même façon dans les deux cas.

use std::path::Path;
use std::sync::Arc;

use binome_agents::container::{self, Mount, NetworkPlan, Run, RunOptions, Runtime as Engine};
use binome_langue::{dire, texte, tr};
use binome_maitre::gestion::{self, Bail, Depart, Maitres};
use binome_maitre::sous::{Montage, SANS_DROITS, Source, SousConteneur};
use binome_store::Store;
use binome_store::heritage::Effective;

/// Podman dans un conteneur demande `/dev/fuse`, que le conteneur de projet n'a
/// pas.
const PAS_IMBRIQUE: &str = texte!(
    "« Podman dans les conteneurs » ne marche pas avec « Un conteneur par projet » : coupe l'un des deux dans les réglages."
);

/// Les conteneurs de projet de cette machine. Deux dossiers de Binome ne
/// partagent pas leur réserve d'images : chacun ouvre et ferme la sienne.
pub(crate) fn maitres(store: &Store) -> Arc<Maitres> {
    let racine = store.root().as_os_str().as_encoded_bytes();
    let reserve = format!("reserve-{:x}", container::fnv1a(racine));
    let porte = Box::new(crate::reseau::sortie_des_images);
    Maitres::new(porte, &reserve, gestion::DELAI)
}

/// Podman ne tourne pas dans gVisor.
const PAS_DERRIERE: &str = texte!(
    "« Barrière renforcée » ne marche ni avec « Podman dans les conteneurs » ni avec « Un conteneur par projet » : coupe l'un des deux dans les réglages."
);

/// gVisor n'a pas `/dev/kvm`, et le conteneur de projet n'a aucun appareil.
const PAS_DE_MACHINES: &str = texte!(
    "« Machines virtuelles rapides » ne marche ni avec « Barrière renforcée » ni avec « Un conteneur par projet » : coupe l'un des deux dans les réglages."
);

/// Ces réglages vont-ils ensemble ?
pub(crate) fn verifier(e: &Effective) -> Result<(), String> {
    match (e.strong_barrier, e.project_container, e.nested_podman) {
        (true, true, _) | (true, _, true) => Err(dire(PAS_DERRIERE).into()),
        (_, true, true) => Err(dire(PAS_IMBRIQUE).into()),
        (true, _, _) | (_, true, _) if e.kvm => Err(dire(PAS_DE_MACHINES).into()),
        _ => Ok(()),
    }
}

/// D'où partent les conteneurs de quelqu'un. À garder tant que l'un d'eux
/// tourne.
pub(crate) enum Chez {
    Machine(Engine),
    Projet(Bail),
}

impl Chez {
    /// Le moteur où se retrouvent ces conteneurs.
    pub(crate) fn moteur(&self) -> Engine {
        match self {
            Chez::Machine(moteur) => moteur.clone(),
            Chez::Projet(bail) => bail.moteur(),
        }
    }

    /// Celui de l'ordinateur, qui fabrique les images de Binome.
    pub(crate) fn machine(&self) -> &Engine {
        match self {
            Chez::Machine(moteur) => moteur,
            Chez::Projet(bail) => bail.machine(),
        }
    }

    /// Un dossier privé où mettre les sockets d'un conteneur.
    pub(crate) fn dossier_de_sockets(&self) -> std::io::Result<tempfile::TempDir> {
        match self {
            Chez::Machine(_) => crate::reseau::socket_dir(),
            Chez::Projet(bail) => bail.dossier_de_sockets(),
        }
    }

    /// Ses conteneurs passent-ils par le filtre ? Le conteneur de projet n'a pas
    /// d'autre sortie : un réseau illimité y est un filtre qui laisse tout
    /// passer. `regle` : les réglages en veulent un.
    pub(crate) fn filtre(&self, regle: bool) -> bool {
        regle || matches!(self, Chez::Projet(_))
    }

    /// Un conteneur peut-il y avoir ses propres limites ?
    pub(crate) fn limites(&self) -> bool {
        match self {
            Chez::Machine(_) => true,
            Chez::Projet(bail) => bail.limites(),
        }
    }

    /// Amène là une image du moteur de l'ordinateur.
    pub(crate) async fn apporter(&self, image: &str, dire: impl Fn(&str)) -> Result<(), String> {
        match self {
            Chez::Machine(_) => Ok(()),
            Chez::Projet(bail) => bail.apporter(image, dire).await,
        }
    }

    /// Ce dossier de l'ordinateur, tel que ce moteur le voit.
    pub(crate) fn chemin(&self, hote: &Path) -> Result<String, String> {
        let vu = match self {
            Chez::Machine(_) => hote.to_str().map(String::from),
            Chez::Projet(bail) => bail.source(hote).and_then(|s| s.chemin()),
        };
        vu.ok_or_else(|| pas_confie(hote))
    }

    /// Prépare le lancement de `run`, avec les dossiers `montages` en plus. Les
    /// `volumes` et les `devices` d'`options` ne valent que pour l'ordinateur.
    pub(crate) fn lancer(
        &self,
        run: Run,
        options: &RunOptions,
        montages: &[Mount],
    ) -> Result<Depart, String> {
        match self {
            Chez::Machine(moteur) => {
                let selinux = container::selinux_enabled();
                let mut options = options.clone();
                let siens = container::volumes(moteur.kind, montages, selinux);
                options.volumes.splice(0..0, siens);
                Ok(Depart {
                    retirer: container::remove_command(moteur, run.name),
                    commande: container::run_program(moteur, run, &options),
                })
            }
            Chez::Projet(bail) => {
                let sous = sous_conteneur(run, options, montages, |hote| bail.source(hote))?;
                bail.lancer(&sous).map_err(|e| e.to_string())
            }
        }
    }
}

impl Chez {
    /// Comme [`Chez::lancer`], sans aucun droit : pas d'administrateur, pas
    /// d'écriture hors de `/tmp` et des montages.
    pub(crate) fn lancer_sans_droits(
        &self,
        run: Run,
        options: &RunOptions,
        montages: &[Mount],
    ) -> Result<Depart, String> {
        match self {
            Chez::Machine(_) => {
                let mut depart = self.lancer(run, options, montages)?;
                retirer_les_droits(&mut depart.commande.args);
                Ok(depart)
            }
            Chez::Projet(bail) => {
                let mut sous = sous_conteneur(run, options, montages, |hote| bail.source(hote))?;
                sous.sans_droits = true;
                bail.lancer(&sous).map_err(|e| e.to_string())
            }
        }
    }
}

/// `args` commence par `run`.
fn retirer_les_droits(args: &mut Vec<String>) {
    args.splice(1..1, SANS_DROITS.map(String::from));
}

fn pas_confie(hote: &Path) -> String {
    tr!(
        "Le conteneur du projet n'a pas reçu le dossier « {} ».",
        hote.display()
    )
}

/// Le même lancement, en sous-conteneur. `source` : où est un dossier de
/// l'ordinateur dans le conteneur de projet.
pub(crate) fn sous_conteneur(
    run: Run,
    options: &RunOptions,
    montages: &[Mount],
    source: impl Fn(&Path) -> Option<Source>,
) -> Result<SousConteneur, String> {
    let monter = |hote: &Path, cible: &str, ecriture| -> Result<Montage, String> {
        Ok(Montage {
            source: source(hote).ok_or_else(|| pas_confie(hote))?,
            cible: cible.into(),
            ecriture,
        })
    };
    let mut tous = vec![
        monter(run.project_dir, "/projet", !options.read_only)?,
        monter(run.home, "/root", true)?,
    ];
    for m in montages {
        tous.push(monter(&m.host, &m.target, m.write)?);
    }
    let mut env = run.env;
    env.extend(options.pass_env.iter().cloned());
    let mut programme = run.program;
    let sockets = match &options.network {
        NetworkPlan::Host => {
            return Err(tr!("Le conteneur du projet n'a pas le réseau de l'ordinateur.").into());
        }
        NetworkPlan::Off => None,
        NetworkPlan::Filtered { dir, relays } => {
            env.extend(container::proxy_env(relays));
            programme.insert(0, "binome-relais".into());
            match source(dir) {
                Some(Source::Sockets(nom)) => Some(nom),
                _ => return Err(pas_confie(dir)),
            }
        }
    };
    Ok(SousConteneur {
        sockets,
        montages: tous,
        env,
        dossier_de_travail: Some(run.workdir.into()),
        programme,
        cpus: options.cpus.clone(),
        memoire: options.memory.clone(),
        ..SousConteneur::nouveau(run.name, run.image)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_maitre::sous::Vie;

    #[test]
    fn the_two_ways_to_nest_containers_exclude_each_other() {
        let juger = |strong_barrier, project_container, nested_podman| {
            let app = binome_store::Settings {
                strong_barrier,
                project_container,
                nested_podman,
                ..Default::default()
            };
            verifier(&app.effective(&Default::default(), None)).err()
        };
        for seul in [
            juger(false, false, false),
            juger(true, false, false),
            juger(false, true, false),
            juger(false, false, true),
        ] {
            assert_eq!(seul, None);
        }
        assert_eq!(juger(false, true, true).as_deref(), Some(PAS_IMBRIQUE));
        for avec in [(true, false), (false, true), (true, true)] {
            assert_eq!(juger(true, avec.0, avec.1).as_deref(), Some(PAS_DERRIERE));
        }
    }

    #[test]
    fn fast_virtual_machines_need_the_plain_engine_of_the_machine() {
        let juger = |strong_barrier, project_container, nested_podman| {
            let app = binome_store::Settings {
                kvm: true,
                strong_barrier,
                project_container,
                nested_podman,
                ..Default::default()
            };
            verifier(&app.effective(&Default::default(), None)).err()
        };
        assert_eq!(juger(false, false, false), None);
        assert_eq!(juger(false, false, true), None);
        for avec in [(true, false), (false, true)] {
            assert_eq!(
                juger(avec.0, avec.1, false).as_deref(),
                Some(PAS_DE_MACHINES)
            );
        }
    }

    #[test]
    fn a_container_without_rights_keeps_none() {
        let (run, options, montages) = lancement();
        let moteur = Engine::new(container::RuntimeKind::Docker, "/usr/bin/docker".into());
        let chez = Chez::Machine(moteur);
        let args = chez
            .lancer_sans_droits(run, &options, &montages)
            .unwrap()
            .commande
            .args;
        assert_eq!(args[0], "run");
        assert_eq!(args[1..=SANS_DROITS.len()], SANS_DROITS);
        assert_eq!(args[SANS_DROITS.len() + 1], "--rm");
    }

    fn lancement() -> (Run<'static>, RunOptions, Vec<Mount>) {
        let run = Run {
            image: "img:1",
            name: "c1",
            project_dir: Path::new("/pc/projet"),
            home: Path::new("/pc/home"),
            workdir: "/projet/web",
            env: vec!["A=1".into()],
            program: vec!["agent".into(), "-x".into()],
        };
        let options = RunOptions {
            project: "p1".into(),
            cpus: Some("2".into()),
            memory: Some("512m".into()),
            network: NetworkPlan::Filtered {
                dir: "/pc/sockets/s1".into(),
                relays: vec![11434],
            },
            pass_env: vec!["CLE".into()],
            ..Default::default()
        };
        let docs = Mount {
            host: "/pc/docs".into(),
            target: "/dossiers/docs".into(),
            write: false,
        };
        (run, options, vec![docs])
    }

    fn source(hote: &Path) -> Option<Source> {
        let hote = hote.to_str()?;
        Some(match hote {
            "/pc/projet" => Source::Projet,
            "/pc/sockets/s1" => Source::Sockets("s1".into()),
            _ => Source::Dossier(hote.strip_prefix("/pc/")?.into()),
        })
    }

    #[test]
    fn a_launch_becomes_a_sub_container() {
        let (run, options, montages) = lancement();
        let s = sous_conteneur(run, &options, &montages, source).unwrap();
        let montage = |source, cible: &str, ecriture| Montage {
            source,
            cible: cible.into(),
            ecriture,
        };
        assert_eq!(
            s.montages,
            [
                montage(Source::Projet, "/projet", true),
                montage(Source::Dossier("home".into()), "/root", true),
                montage(Source::Dossier("docs".into()), "/dossiers/docs", false),
            ]
        );
        assert_eq!(s.programme, ["binome-relais", "agent", "-x"]);
        assert_eq!(s.env[..2], ["A=1", "CLE"]);
        let relais = "BINOME_RELAIS=3128=/run/binome/proxy.sock,11434=/run/binome/p11434.sock";
        assert_eq!(s.env.last().unwrap(), relais);
        assert_eq!(
            (s.nom.as_str(), s.image.as_str(), s.vie, s.detache),
            ("c1", "img:1", Vie::Ephemere, false)
        );
        assert_eq!(s.sockets.as_deref(), Some("s1"));
        assert_eq!(s.dossier_de_travail.as_deref(), Some("/projet/web"));
        assert_eq!(
            (s.cpus.as_deref(), s.memoire.as_deref()),
            (Some("2"), Some("512m"))
        );

        let (run, mut options, _) = lancement();
        options.network = NetworkPlan::Off;
        options.read_only = true;
        let s = sous_conteneur(run, &options, &[], source).unwrap();
        assert_eq!((s.sockets, s.montages[0].ecriture), (None, false));
        assert_eq!(s.programme, ["agent", "-x"]);
        assert_eq!(s.env, ["A=1", "CLE"]);
    }

    #[test]
    fn what_the_project_was_not_given_is_refused() {
        let refus = |change: &dyn Fn(&mut RunOptions, &mut Vec<Mount>)| {
            let (run, mut options, mut montages) = lancement();
            change(&mut options, &mut montages);
            sous_conteneur(run, &options, &montages, source).unwrap_err()
        };
        let dit = refus(&|_, m| m[0].host = "/etc".into());
        assert!(dit.contains("« /etc »"), "{dit}");
        let dit = refus(&|o, _| o.network = NetworkPlan::Host);
        assert!(dit.contains("réseau de l'ordinateur"), "{dit}");
        let ailleurs = |dir: &str| NetworkPlan::Filtered {
            dir: dir.into(),
            relays: vec![],
        };
        for dir in ["/etc", "/pc/docs"] {
            let dit = refus(&|o, _| o.network = ailleurs(dir));
            assert!(dit.contains(dir), "{dit}");
        }
    }
}
