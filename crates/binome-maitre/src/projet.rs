//! Le conteneur d'un projet : le lancer, l'arrêter, y entrer, copier son
//! contenu vers une autre machine, l'effacer.

use binome_langue::tr;
use std::path::PathBuf;

use binome_agents::container::{
    Dedans, PROJECT_LABEL, PROXY_SOCKET, SOCKET_MOUNT, proxy_port, relay_socket, volumes,
};

use crate::{Commande, Genre, Moteur, Mount, commande, mots, nom_valable};

/// Où le conteneur garde ses images, ses sous-conteneurs et leurs volumes.
const GARDE: &str = "/var/lib/containers";
/// Où il lit la réserve d'images de la machine.
const RESERVE: &str = "/var/lib/shared";
/// Le dossier du projet, dans le conteneur et dans ses sous-conteneurs.
pub const DOSSIER: &str = "/projet";
/// Où sont montés les dossiers confiés au projet, un nom chacun.
pub const DOSSIERS: &str = "/dossiers";
/// Le programme de l'image (voir `image/binome-maitre.sh`).
const PROGRAMME: &str = "binome-maitre";
/// Les droits du conteneur, dans l'espace d'utilisateurs du compte qui le lance :
/// ce qu'il faut à Podman pour créer le sien, et rien d'autre.
const DROITS: [&str; 4] = ["SETUID", "SETGID", "SETFCAP", "SYS_CHROOT"];
/// Ceux d'une copie : lire et remettre des fichiers de tous les utilisateurs du
/// conteneur, avec leur propriétaire et leurs attributs.
const DROITS_COPIE: [&str; 6] = [
    "CHOWN",
    "DAC_OVERRIDE",
    "FOWNER",
    "FSETID",
    "MKNOD",
    "SETFCAP",
];
/// Secondes laissées au conteneur pour s'arrêter : il en laisse 5 à ses
/// sous-conteneurs, puis note ce qui tournait.
const ARRET: &str = "30";

/// Un conteneur de projet à lancer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Projet {
    /// L'id du projet.
    pub id: String,
    /// L'image (voir [`crate::image`]).
    pub image: String,
    /// Son dossier sur la machine, monté sur [`DOSSIER`].
    pub dossier: PathBuf,
    /// Les autres dossiers confiés au projet. Un sous-conteneur ne peut recevoir
    /// que ce qui est ici ; en ajouter un demande de relancer le conteneur.
    pub dossiers: Vec<Mount>,
    /// Le dossier des sockets du filtre réseau, un sous-dossier par
    /// sous-conteneur, qui peut s'ajouter en marche. Absent : aucune sortie.
    pub sockets: Option<PathBuf>,
    /// Le sous-dossier de `sockets` où écoute le filtre qui sert à télécharger
    /// les images, et les ports de la machine qu'il relaie.
    pub filtre: Option<Filtre>,
    /// Un volume d'images commun aux projets de la machine, en lecture seule :
    /// celui d'un conteneur de projet qui ne sert qu'à les télécharger
    /// ([`nom`]).
    pub reserve: Option<String>,
    /// La limite du projet entier. Absente : aucune.
    pub cpus: Option<String>,
    pub memoire: Option<String>,
    /// SELinux est actif sur la machine.
    pub selinux: bool,
}

/// La sortie filtrée du conteneur de projet lui-même.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filtre {
    pub sous_dossier: String,
    pub relais: Vec<u16>,
}

/// Le nom du conteneur et du volume d'un projet.
pub fn nom(id: &str) -> String {
    format!("binome-maitre-{id}")
}

/// `NOM=…` : le proxy du conteneur, et la table des relais que son programme
/// ouvre.
fn environnement(filtre: &Filtre) -> Vec<String> {
    let port = proxy_port(&filtre.relais);
    let socket = |nom: &str| format!("{SOCKET_MOUNT}/{}/{nom}", filtre.sous_dossier);
    let mut table = vec![format!("{port}={}", socket(PROXY_SOCKET))];
    table.extend(
        filtre
            .relais
            .iter()
            .map(|p| format!("{p}={}", socket(&relay_socket(*p)))),
    );
    vec![
        format!("HTTP_PROXY=http://127.0.0.1:{port}"),
        format!("HTTPS_PROXY=http://127.0.0.1:{port}"),
        "NO_PROXY=localhost,127.0.0.1".into(),
        format!("BINOME_RELAIS={}", table.join(",")),
    ]
}

/// Ce qui enferme tout conteneur de cette crate : aucun droit de plus que
/// `droits`, aucun réseau, et de quoi créer un espace d'utilisateurs.
fn enfermer(genre: Genre, droits: &[&str], seccomp: &str) -> Vec<String> {
    let mut args = mots(["--network", "none", "--cap-drop", "ALL"]).to_vec();
    for droit in droits {
        args.extend(mots(["--cap-add", droit]));
    }
    // `/proc` entier : le noyau refuse sinon aux sous-conteneurs un `/proc` à
    // eux. Sans administrateur, ce qui y est sensible reste au vrai root.
    match genre {
        Genre::Podman => args.extend(mots([
            "--security-opt",
            "unmask=ALL",
            "--security-opt",
            "label=disable",
        ])),
        Genre::Docker => args.extend(mots([
            "--security-opt",
            "systempaths=unconfined",
            "--security-opt",
            &format!("seccomp={seccomp}"),
        ])),
    }
    args
}

/// Lance le conteneur du projet. Il disparaît à son arrêt ; tout ce qui compte
/// est dans son volume. `seccomp` : le fichier où [`crate::image::SECCOMP`] est
/// écrit (Docker seulement).
pub fn lancer(moteur: &Moteur, projet: &Projet, seccomp: &str) -> Commande {
    let nom = nom(&projet.id);
    let mut args = mots(["run", "-d", "--rm", "--name", &nom, "--label"]).to_vec();
    args.push(format!("{PROJECT_LABEL}={}", projet.id));
    args.extend(enfermer(moteur.kind, &DROITS, seccomp));
    args.extend(mots(["--tmpfs", "/run", "--tmpfs", "/tmp"]));
    if let Some(cpus) = &projet.cpus {
        args.extend(mots(["--cpus", cpus]));
    }
    if let Some(memoire) = &projet.memoire {
        args.extend(mots(["--memory", memoire]));
    }
    let mut montages = vec![
        format!("{nom}:{GARDE}"),
        format!("{}:{DOSSIER}", projet.dossier.display()),
    ];
    if let Some(sockets) = &projet.sockets {
        montages.push(format!("{}:{SOCKET_MOUNT}", sockets.display()));
    }
    if let Some(reserve) = &projet.reserve {
        montages.push(format!("{reserve}:{RESERVE}:ro"));
    }
    montages.extend(volumes(moteur.kind, &projet.dossiers, projet.selinux));
    for montage in montages {
        args.extend(["-v".to_string(), montage]);
    }
    for variable in projet.filtre.iter().flat_map(environnement) {
        args.extend(["-e".to_string(), variable]);
    }
    args.push(projet.image.clone());
    commande(moteur, args)
}

/// Arrête le conteneur et ses sous-conteneurs. Ceux qui tournaient, sauf les
/// éphémères, repartent au prochain lancement.
pub fn arreter(moteur: &Moteur, id: &str) -> Commande {
    commande(moteur, mots(["stop", "-t", ARRET, &nom(id)]).to_vec())
}

/// Fige les programmes de tous ses sous-conteneurs, ou les fait repartir. Une
/// pause du moteur demanderait un administrateur sous les groupes de contrôle v1.
pub fn geler(moteur: &Moteur, id: &str, figes: bool) -> Commande {
    let ordre = if figes { "geler" } else { "degeler" };
    commande(moteur, mots(["exec", &nom(id), PROGRAMME, ordre]).to_vec())
}

/// Le Podman du conteneur du projet : ses commandes attendent que le conteneur
/// soit prêt.
pub fn interieur(moteur: &Moteur, id: &str) -> Moteur {
    Moteur {
        kind: Genre::Podman,
        path: moteur.path.clone(),
        dedans: Some(Dedans {
            conteneur: nom(id),
            entree: mots([PROGRAMME, "dedans"]).to_vec(),
        }),
        barriere: None,
    }
}

/// Copie le contenu du volume, en tar, sur la sortie. Refusé tant que le
/// conteneur tourne.
pub fn exporter(moteur: &Moteur, id: &str, image: &str, seccomp: &str) -> Commande {
    copie(moteur, id, image, seccomp, "exporter")
}

/// Remplit le volume avec ce tar, lu sur l'entrée. Refusé si le volume a déjà un
/// contenu.
pub fn importer(moteur: &Moteur, id: &str, image: &str, seccomp: &str) -> Commande {
    copie(moteur, id, image, seccomp, "importer")
}

fn copie(moteur: &Moteur, id: &str, image: &str, seccomp: &str, ordre: &str) -> Commande {
    let mut args = mots(["run", "--rm", "-i"]).to_vec();
    args.extend(enfermer(moteur.kind, &DROITS_COPIE, seccomp));
    args.push("-v".into());
    args.push(format!("{}:{GARDE}", nom(id)));
    args.extend(mots([image, ordre]));
    commande(moteur, args)
}

/// Efface le conteneur du projet et tout ce qu'il gardait, dans cet ordre.
pub fn effacer(moteur: &Moteur, id: &str) -> [Commande; 2] {
    let nom = nom(id);
    [mots(["rm", "-f", &nom]), mots(["volume", "rm", &nom])]
        .map(|args| commande(moteur, args.to_vec()))
}

/// Ce qui empêche de lancer ce conteneur, ou `Ok`.
pub fn verifier(projet: &Projet) -> Result<(), Erreur> {
    let mut noms = vec![&projet.id];
    noms.extend(projet.filtre.iter().map(|f| &f.sous_dossier));
    noms.extend(&projet.reserve);
    if let Some(nom) = noms.into_iter().find(|n| !nom_valable(n)) {
        return Err(Erreur::Nom(nom.clone()));
    }
    let chemins = [&projet.dossier]
        .into_iter()
        .chain(&projet.sockets)
        .chain(projet.dossiers.iter().map(|d| &d.host));
    for chemin in chemins {
        // `:` sépare les parties d'un montage.
        if !chemin.is_absolute() || chemin.to_string_lossy().contains(':') {
            return Err(Erreur::Chemin(chemin.clone()));
        }
    }
    if projet.filtre.is_some() && projet.sockets.is_none() {
        return Err(Erreur::FiltreSansSockets);
    }
    Ok(())
}

/// Pourquoi un conteneur ne peut pas être lancé.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Erreur {
    #[error("{}", tr!("« {} » n'est pas un nom possible : lettres sans accent, chiffres, « - », « _ » et « . », 63 au plus.", .0))]
    Nom(String),
    #[error("{}", tr!("Le dossier « {} » ne peut pas être monté : il faut un chemin entier, sans « : ».", .0.display()))]
    Chemin(PathBuf),
    #[error("{}", tr!("Le filtre réseau demande le dossier de ses sockets."))]
    FiltreSansSockets,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::essais::{docker, ligne, podman};

    fn projet() -> Projet {
        Projet {
            id: "p1".into(),
            image: "img:1".into(),
            dossier: "/d/p1".into(),
            dossiers: vec![],
            sockets: None,
            filtre: None,
            reserve: None,
            cpus: None,
            memoire: None,
            selinux: false,
        }
    }

    #[test]
    fn the_container_has_no_network_and_few_rights() {
        assert_eq!(
            ligne(&lancer(&podman(), &projet(), "/s.json")),
            "run -d --rm --name binome-maitre-p1 --label fr.binome.projet=p1 \
             --network none --cap-drop ALL --cap-add SETUID --cap-add SETGID \
             --cap-add SETFCAP --cap-add SYS_CHROOT \
             --security-opt unmask=ALL --security-opt label=disable \
             --tmpfs /run --tmpfs /tmp \
             -v binome-maitre-p1:/var/lib/containers -v /d/p1:/projet img:1"
        );
        let avec_docker = lancer(&docker(), &projet(), "/s.json");
        assert_eq!(avec_docker.program, docker().path);
        assert!(ligne(&avec_docker).contains(
            "--security-opt systempaths=unconfined --security-opt seccomp=/s.json --tmpfs"
        ));
    }

    #[test]
    fn what_the_project_asks_is_given() {
        let p = Projet {
            dossiers: vec![Mount {
                host: "/d/docs".into(),
                target: "/dossiers/docs".into(),
                write: false,
            }],
            sockets: Some("/s/p1".into()),
            filtre: Some(Filtre {
                sous_dossier: "projet".into(),
                relais: vec![3128, 4173],
            }),
            reserve: Some("images".into()),
            cpus: Some("2".into()),
            memoire: Some("4096m".into()),
            selinux: true,
            ..projet()
        };
        assert_eq!(verifier(&p), Ok(()));
        let l = ligne(&lancer(&podman(), &p, ""));
        assert!(
            l.ends_with(
                "--cpus 2 --memory 4096m -v binome-maitre-p1:/var/lib/containers \
                 -v /d/p1:/projet -v /s/p1:/run/binome -v images:/var/lib/shared:ro \
                 -v /d/docs:/dossiers/docs:ro,z \
                 -e HTTP_PROXY=http://127.0.0.1:3129 -e HTTPS_PROXY=http://127.0.0.1:3129 \
                 -e NO_PROXY=localhost,127.0.0.1 \
                 -e BINOME_RELAIS=3129=/run/binome/projet/proxy.sock,\
                 3128=/run/binome/projet/p3128.sock,4173=/run/binome/projet/p4173.sock img:1"
            ),
            "{l}"
        );
    }

    #[test]
    fn a_wrong_project_is_refused_with_its_reason() {
        assert_eq!(verifier(&projet()), Ok(()));
        let nom = |n: &str| Err(Erreur::Nom(n.to_string()));
        let mut p = projet();
        p.id = "-v".into();
        assert_eq!(verifier(&p), nom("-v"));
        let mut p = projet();
        p.reserve = Some("/etc".into());
        assert_eq!(verifier(&p), nom("/etc"));
        let mut p = projet();
        p.filtre = Some(Filtre {
            sous_dossier: "projet".into(),
            relais: vec![],
        });
        assert_eq!(verifier(&p), Err(Erreur::FiltreSansSockets));
        p.filtre.as_mut().unwrap().sous_dossier = "..".into();
        assert_eq!(verifier(&p), nom(".."));

        let chemin = |c: &str| Err(Erreur::Chemin(c.into()));
        let mut p = projet();
        p.dossier = "relatif".into();
        assert_eq!(verifier(&p), chemin("relatif"));
        let mut p = projet();
        p.sockets = Some("/a:b".into());
        assert_eq!(verifier(&p), chemin("/a:b"));
        let mut p = projet();
        p.dossiers.push(Mount {
            host: "/c:/".into(),
            target: "/dossiers/c".into(),
            write: true,
        });
        assert_eq!(verifier(&p), chemin("/c:/"));
        assert!(verifier(&p).unwrap_err().to_string().contains("« /c:/ »"));
    }

    #[test]
    fn a_program_runs_beside_the_sub_containers() {
        let c = interieur(&podman(), "p1").voisin("tar", mots(["-t"]).to_vec(), &["CLE"]);
        assert_eq!(
            ligne(&c),
            "exec -i -e CLE binome-maitre-p1 binome-maitre dedans tar -t"
        );
        assert_eq!(
            ligne(&geler(&podman(), "p1", true)),
            "exec binome-maitre-p1 binome-maitre geler"
        );
        assert_eq!(
            ligne(&geler(&podman(), "p1", false)),
            "exec binome-maitre-p1 binome-maitre degeler"
        );
        assert_eq!(
            ligne(&arreter(&podman(), "p1")),
            "stop -t 30 binome-maitre-p1"
        );
    }

    #[test]
    fn the_content_goes_from_one_machine_to_another() {
        assert_eq!(
            ligne(&exporter(&podman(), "p1", "img:1", "")),
            "run --rm -i --network none --cap-drop ALL --cap-add CHOWN \
             --cap-add DAC_OVERRIDE --cap-add FOWNER --cap-add FSETID --cap-add MKNOD \
             --cap-add SETFCAP --security-opt unmask=ALL --security-opt label=disable \
             -v binome-maitre-p1:/var/lib/containers img:1 exporter"
        );
        let arrivee = ligne(&importer(&docker(), "p1", "img:1", "/s.json"));
        assert!(arrivee.contains("seccomp=/s.json"));
        assert!(arrivee.ends_with("img:1 importer"));
    }

    #[test]
    fn erasing_removes_the_container_then_its_volume() {
        assert_eq!(
            effacer(&podman(), "p1").map(|c| ligne(&c)),
            ["rm -f binome-maitre-p1", "volume rm binome-maitre-p1"]
        );
    }
}
