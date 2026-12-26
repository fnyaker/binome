//! Ce que veut dire ce qu'on a trouvé sur le PC : l'état de chaque point, la
//! cause d'un problème et quoi faire. Rien ici ne regarde le PC lui-même.

use binome_agents::AgentStatus;
use binome_agents::container::RuntimeKind;
use binome_agents::local::LocalServer;
use binome_store::settings::ContainerPref;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Etat {
    /// Marche.
    Bon,
    /// Manque, mais Binome s'en passe.
    Absent,
    /// Ne marche pas, ou pas comme voulu.
    Probleme,
}

/// Une ligne du diagnostic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Point {
    pub groupe: &'static str,
    pub nom: String,
    pub etat: Etat,
    pub detail: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cause: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub faire: String,
}

impl Point {
    pub fn bon(groupe: &'static str, nom: &str, detail: impl Into<String>) -> Point {
        Point {
            groupe,
            nom: nom.into(),
            etat: Etat::Bon,
            detail: detail.into(),
            cause: String::new(),
            faire: String::new(),
        }
    }

    /// Un point qui ne va pas : ce qu'on voit, pourquoi, et quoi faire.
    pub fn mal(
        groupe: &'static str,
        nom: &str,
        etat: Etat,
        [detail, cause, faire]: [&str; 3],
    ) -> Point {
        Point {
            etat,
            cause: cause.into(),
            faire: faire.into(),
            ..Point::bon(groupe, nom, detail)
        }
    }
}

pub(crate) const CONTENEURS: &str = "Conteneurs";
pub(crate) const PROCESSEUR: &str = "Processeur graphique";
pub(crate) const HARNESS: &str = "Harness";
pub(crate) const MODELES: &str = "Modèles";
pub(crate) const VOIX: &str = "Voix";
pub(crate) const OUTILS: &str = "Outils";
pub(crate) const SYSTEME: &str = "Système";

pub(crate) fn nom_moteur(kind: RuntimeKind) -> &'static str {
    match kind {
        RuntimeKind::Podman => "Podman",
        RuntimeKind::Docker => "Docker",
    }
}

/// La première ligne utile de ce qu'un programme a dit, coupée à 200 caractères.
pub(crate) fn premiere_ligne(sortie: &str) -> String {
    let ligne = sortie.lines().map(str::trim).find(|l| !l.is_empty());
    ligne.unwrap_or_default().chars().take(200).collect()
}

/// Pourquoi un moteur de conteneurs installé ne répond pas, et quoi faire.
fn panne_moteur(kind: RuntimeKind, erreur: &str) -> (String, &'static str) {
    let e = erreur.to_lowercase();
    let dit = |mots: &[&str]| mots.iter().any(|m| e.contains(m));
    if kind == RuntimeKind::Docker && dit(&["permission denied"]) {
        return (
            "Ton compte n'a pas le droit de parler à Docker.".into(),
            "Ajoute-toi au groupe docker (sudo usermod -aG docker \"$USER\"), puis rouvre ta session. Podman n'a pas besoin de ce droit.",
        );
    }
    if dit(&[
        "cannot connect",
        "failed to connect",
        "is the docker daemon running",
        "connection refused",
        "unable to connect",
    ]) {
        return match kind {
            RuntimeKind::Docker => (
                "Docker est installé, mais son service ne tourne pas.".into(),
                "Démarre-le : sudo systemctl enable --now docker (ou ouvre Docker Desktop).",
            ),
            RuntimeKind::Podman => (
                "Podman est installé, mais sa machine ne tourne pas.".into(),
                "Démarre-la : podman machine start.",
            ),
        };
    }
    if dit(&["subuid", "subgid", "newuidmap", "newgidmap"]) {
        return (
            "Podman n'a pas de plage d'identifiants pour ton compte.".into(),
            "Donne-lui en une : sudo usermod --add-subuids 100000-165535 --add-subgids 100000-165535 \"$USER\", puis podman system migrate.",
        );
    }
    let cause = if e.is_empty() {
        "Il n'a pas répondu à temps.".into()
    } else {
        premiere_ligne(erreur)
    };
    let faire = match kind {
        RuntimeKind::Docker => "Lance « docker info » dans un terminal : le message complet y est.",
        RuntimeKind::Podman => "Lance « podman info » dans un terminal : le message complet y est.",
    };
    (cause, faire)
}

/// Les moteurs de conteneurs trouvés (Podman d'abord), et ce que chacun a
/// répondu. Seul celui dont Binome se sert peut être un problème.
pub(crate) fn conteneurs(
    trouves: &[(RuntimeKind, Result<String, String>)],
    choix: ContainerPref,
) -> Vec<Point> {
    let voulu = match choix {
        ContainerPref::Podman => Some(RuntimeKind::Podman),
        ContainerPref::Docker => Some(RuntimeKind::Docker),
        ContainerPref::Auto => trouves.first().map(|(kind, _)| *kind),
        ContainerPref::Off => None,
    };
    let mut points: Vec<Point> = trouves
        .iter()
        .map(|(kind, r)| match r {
            Ok(version) => Point::bon(CONTENEURS, nom_moteur(*kind), version.as_str()),
            Err(e) => {
                let (cause, faire) = panne_moteur(*kind, e);
                let (etat, detail) = if voulu == Some(*kind) {
                    (Etat::Probleme, "Installé, mais ne répond pas")
                } else {
                    (Etat::Absent, "Ne répond pas, mais Binome ne s'en sert pas")
                };
                Point::mal(CONTENEURS, nom_moteur(*kind), etat, [detail, &cause, faire])
            }
        })
        .collect();
    if choix == ContainerPref::Off {
        points.push(Point::mal(
            CONTENEURS,
            "Isolement des agents",
            Etat::Probleme,
            [
                "Les agents tournent sur le PC, sans conteneur",
                "Le réglage « Conteneurs » le demande : un agent peut alors lire tout ce que ton compte peut lire.",
                "Choisis « Automatique » dans Réglages, Sécurité et conteneurs, si tu ne l'as pas voulu.",
            ],
        ));
    } else if let Some(kind) = voulu.filter(|k| trouves.iter().all(|(t, _)| t != k)) {
        points.push(Point::mal(
            CONTENEURS,
            nom_moteur(kind),
            Etat::Probleme,
            [
                "Choisi dans les réglages, mais pas installé",
                "Binome lance chaque agent dans un conteneur : sans ce moteur, aucun agent ne part.",
                "Installe-le, ou choisis « Automatique » dans Réglages, Sécurité et conteneurs.",
            ],
        ));
    } else if trouves.is_empty() {
        points.push(Point::mal(
            CONTENEURS,
            "Podman ou Docker",
            Etat::Probleme,
            [
                "Aucun des deux n'est installé",
                "Binome lance chaque agent dans un conteneur : sans moteur, aucun agent ne part.",
                "Installe Podman avec le gestionnaire de paquets de ton système (paquet « podman »).",
            ],
        ));
    }
    points
}

/// Une carte graphique : son fabricant, et ce qu'il faut pour s'en servir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Carte {
    /// Le code PCI du fabricant (`0x10de`).
    pub fabricant: String,
}

/// Ce qu'on a vu des cartes graphiques.
#[derive(Debug, Default)]
pub(crate) struct Graphique {
    pub cartes: Vec<Carte>,
    /// Ce que dit `nvidia-smi` ; `None` : absent du PC.
    pub nvidia: Option<Result<String, String>>,
    /// `/dev/kfd` (le calcul des cartes AMD) existe.
    pub kfd: bool,
    /// Le compte peut ouvrir les cartes (`/dev/dri/renderD*`).
    pub acces: bool,
}

pub(crate) fn graphique(g: &Graphique) -> Vec<Point> {
    let mut points = Vec::new();
    for c in &g.cartes {
        points.push(match c.fabricant.as_str() {
            "0x10de" => match &g.nvidia {
                Some(Ok(nom)) => Point::bon(PROCESSEUR, "NVIDIA", nom.as_str()),
                Some(Err(e)) => Point::mal(
                    PROCESSEUR,
                    "NVIDIA",
                    Etat::Probleme,
                    [
                        "Le pilote ne répond pas",
                        &premiere_ligne(e),
                        "Redémarre le PC : c'est souvent un pilote mis à jour sans redémarrage. Sinon, réinstalle le pilote NVIDIA.",
                    ],
                ),
                None => Point::mal(
                    PROCESSEUR,
                    "NVIDIA",
                    Etat::Absent,
                    [
                        "Carte trouvée, sans le pilote de NVIDIA",
                        "nvidia-smi est introuvable : les modèles locaux se passent alors de la carte.",
                        "Installe le pilote NVIDIA de ton système pour les accélérer.",
                    ],
                ),
            },
            "0x1002" if !g.kfd => Point::mal(
                PROCESSEUR,
                "AMD",
                Etat::Absent,
                [
                    "Carte trouvée, sans calcul ROCm",
                    "/dev/kfd manque : le module amdgpu n'offre pas le calcul de cette carte.",
                    "Les modèles locaux peuvent encore passer par Vulkan (LM Studio, llama.cpp).",
                ],
            ),
            f => {
                let nom = match f {
                    "0x1002" => "AMD",
                    "0x8086" => "Intel",
                    _ => "Carte graphique",
                };
                if g.acces {
                    Point::bon(PROCESSEUR, nom, "Trouvée et utilisable")
                } else {
                    Point::mal(
                        PROCESSEUR,
                        nom,
                        Etat::Probleme,
                        [
                            "Carte trouvée, mais ton compte ne peut pas s'en servir",
                            "Les fichiers /dev/dri/renderD* te sont fermés.",
                            "Ajoute-toi au groupe render (sudo usermod -aG render \"$USER\"), puis rouvre ta session.",
                        ],
                    )
                }
            }
        });
    }
    points.dedup();
    if points.is_empty() {
        points.push(Point::mal(
            PROCESSEUR,
            "Carte graphique",
            Etat::Absent,
            [
                "Aucune trouvée",
                "Les modèles locaux tournent alors sur le processeur, plus lentement.",
                "Rien à faire si tu te sers de modèles en ligne.",
            ],
        ));
    }
    points
}

/// Un harness trouvé : `(nom, version, actif, état)`.
pub(crate) type HarnessVu<'a> = (&'a str, Option<&'a str>, bool, &'a AgentStatus);

pub(crate) fn harness(vus: &[HarnessVu], cherche: bool) -> Vec<Point> {
    if vus.is_empty() {
        return vec![if cherche {
            Point::bon(HARNESS, "Harness", "Recherche en cours…")
        } else {
            Point::mal(
                HARNESS,
                "Harness",
                Etat::Probleme,
                [
                    "Aucun trouvé",
                    "Un agent a besoin d'un programme comme Claude Code, Codex, opencode ou Qwen Code.",
                    "Installe l'un d'eux, connecte-toi avec lui dans un terminal, puis relance le diagnostic.",
                ],
            )
        }];
    }
    vus.iter()
        .map(|(nom, version, actif, etat)| {
            let version = version.unwrap_or("version inconnue");
            match etat {
                _ if !actif => Point::mal(
                    HARNESS,
                    nom,
                    Etat::Absent,
                    [
                        "Installé, désactivé",
                        "Tu l'as décoché dans les réglages.",
                        "Coche-le dans Réglages, Agents et modèles, pour t'en servir.",
                    ],
                ),
                AgentStatus::Ready { .. } => Point::bon(HARNESS, nom, version),
                AgentStatus::Detected | AgentStatus::Connecting => {
                    Point::bon(HARNESS, nom, format!("{version}, connexion en cours…"))
                }
                AgentStatus::Failed { message } => Point::mal(
                    HARNESS,
                    nom,
                    Etat::Probleme,
                    [
                        "Installé, mais ne répond pas",
                        message,
                        "Lance-le une fois dans un terminal (il demande peut-être de te connecter), puis relance le diagnostic.",
                    ],
                ),
            }
        })
        .collect()
}

pub(crate) fn serveurs_locaux(serveurs: &[LocalServer]) -> Vec<Point> {
    if serveurs.is_empty() {
        return vec![Point::mal(
            MODELES,
            "Modèles locaux",
            Etat::Absent,
            [
                "Aucun serveur ne répond",
                "Binome cherche Ollama, LM Studio, llama.cpp et l'IA locale d'Omarchy à leur adresse habituelle.",
                "Lance l'un d'eux si tu veux des agents sans service en ligne.",
            ],
        )];
    }
    serveurs
        .iter()
        .map(|s| match s.models.len() {
            0 => Point::mal(
                MODELES,
                s.name,
                Etat::Probleme,
                [
                    "Répond, mais sans modèle",
                    "Le serveur n'a rien à proposer à un agent.",
                    "Télécharge un modèle avec lui, puis relance le diagnostic.",
                ],
            ),
            1 => Point::bon(MODELES, s.name, "1 modèle"),
            n => Point::bon(MODELES, s.name, format!("{n} modèles")),
        })
        .collect()
}

const GIO: u64 = 1 << 30;
/// En dessous, une image de conteneur ou un modèle peut remplir le disque.
const PLACE_JUSTE: u64 = 5 * GIO;

pub(crate) fn place(libre: u64) -> Point {
    let detail = if libre < GIO {
        "Moins de 1 Gio libre".to_string()
    } else {
        format!("{} Gio libres", libre / GIO)
    };
    if libre >= PLACE_JUSTE {
        return Point::bon(SYSTEME, "Place sur le disque", detail);
    }
    Point::mal(
        SYSTEME,
        "Place sur le disque",
        Etat::Probleme,
        [
            &detail,
            "Un disque plein empêche d'enregistrer les projets, et les images des agents prennent plusieurs Gio.",
            "Fais de la place : supprime des modèles de voix, d'anciennes sauvegardes, ou les images inutiles (podman system prune).",
        ],
    )
}

/// Un outil dont une partie de Binome se sert.
pub(crate) fn outil(nom: &str, trouve: Option<&str>, [cause, faire]: [&str; 2]) -> Point {
    match trouve {
        Some(detail) => Point::bon(OUTILS, nom, detail),
        None => Point::mal(OUTILS, nom, Etat::Absent, ["Introuvable", cause, faire]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ContainerPref::Auto;

    fn seul(points: Vec<Point>) -> Point {
        assert_eq!(points.len(), 1, "{points:?}");
        points.into_iter().next().unwrap()
    }

    #[test]
    fn a_container_engine_that_fails_says_why() {
        use RuntimeKind::{Docker, Podman};
        let dit = |kind, e: &str| seul(conteneurs(&[(kind, Err(e.into()))], Auto));
        let p = dit(Docker, "\nGot permission denied while trying to connect");
        assert_eq!((p.etat, p.nom.as_str()), (Etat::Probleme, "Docker"));
        assert!(p.faire.contains("groupe docker"));
        assert!(
            !dit(Podman, "permission denied")
                .faire
                .contains("groupe docker")
        );
        let p = dit(Docker, "Cannot connect to the Docker daemon at unix:///x.");
        assert!(p.cause.contains("service ne tourne pas"));
        let p = dit(Docker, "failed to connect to the docker API at unix:///x");
        assert!(p.faire.contains("systemctl"));
        assert!(dit(Docker, "x").faire.contains("docker info"));
        assert!(dit(Podman, "x").faire.contains("podman info"));
        let p = dit(Podman, "unable to connect to Podman socket");
        assert!(p.faire.contains("podman machine start"));
        let p = dit(Podman, "exec: \"newuidmap\": not found");
        assert!(p.faire.contains("--add-subuids"));
        assert!(dit(Podman, "").cause.contains("pas répondu à temps"));
        let p = dit(Podman, "\n  autre chose \nsuite");
        assert_eq!(p.cause, "autre chose");
        assert_eq!(premiere_ligne(&"é".repeat(300)).chars().count(), 200);
    }

    #[test]
    fn containers_are_expected_unless_the_human_says_no() {
        use ContainerPref::{Docker, Off, Podman};
        let bon = (RuntimeKind::Podman, Ok("5.2".to_string()));
        let p = seul(conteneurs(std::slice::from_ref(&bon), Auto));
        assert_eq!(p, Point::bon(CONTENEURS, "Podman", "5.2"));
        let p = seul(conteneurs(&[], Auto));
        assert_eq!(
            (p.etat, p.nom.as_str()),
            (Etat::Probleme, "Podman ou Docker")
        );
        let p = seul(conteneurs(&[], Off));
        assert_eq!(p.nom, "Isolement des agents");
        assert_eq!(conteneurs(std::slice::from_ref(&bon), Off).len(), 2);
        assert_eq!(conteneurs(std::slice::from_ref(&bon), Podman).len(), 1);
        // Choisi, mais pas là.
        let p = conteneurs(std::slice::from_ref(&bon), Docker).remove(1);
        assert_eq!((p.etat, p.nom.as_str()), (Etat::Probleme, "Docker"));
        // Une panne ne compte que pour le moteur dont Binome se sert.
        let deux = [bon, (RuntimeKind::Docker, Err("x".to_string()))];
        assert_eq!(conteneurs(&deux, Auto)[1].etat, Etat::Absent);
        assert_eq!(conteneurs(&deux, Off)[1].etat, Etat::Absent);
        let docker = conteneurs(&deux, Docker);
        assert_eq!((docker.len(), docker[1].etat), (2, Etat::Probleme));
    }

    #[test]
    fn a_graphics_card_is_judged_by_its_maker() {
        let carte = |f: &str| Carte {
            fabricant: f.into(),
        };
        let avec = |f: &str, nvidia, kfd, acces| {
            seul(graphique(&Graphique {
                cartes: vec![carte(f)],
                nvidia,
                kfd,
                acces,
            }))
        };
        let p = avec(
            "0x10de",
            Some(Ok("RTX 4070, 12282 MiB".into())),
            false,
            false,
        );
        assert_eq!(p, Point::bon(PROCESSEUR, "NVIDIA", "RTX 4070, 12282 MiB"));
        let p = avec(
            "0x10de",
            Some(Err("Driver/library version mismatch\n".into())),
            false,
            true,
        );
        assert_eq!(
            (p.etat, p.cause.as_str()),
            (Etat::Probleme, "Driver/library version mismatch")
        );
        assert_eq!(avec("0x10de", None, false, true).etat, Etat::Absent);
        assert_eq!(avec("0x1002", None, false, true).etat, Etat::Absent);
        assert_eq!(
            avec("0x1002", None, true, true),
            Point::bon(PROCESSEUR, "AMD", "Trouvée et utilisable")
        );
        assert!(
            avec("0x1002", None, true, false)
                .faire
                .contains("groupe render")
        );
        assert_eq!(avec("0x8086", None, false, true).nom, "Intel");
        assert_eq!(avec("0x1234", None, false, false).nom, "Carte graphique");
        assert_eq!(
            seul(graphique(&Graphique::default())).detail,
            "Aucune trouvée"
        );
        // Deux cartes pareilles ne font qu'une ligne.
        let deux = Graphique {
            cartes: vec![carte("0x8086"); 2],
            acces: true,
            ..Default::default()
        };
        assert_eq!(graphique(&deux).len(), 1);
    }

    #[test]
    fn a_harness_says_what_stops_it() {
        assert!(seul(harness(&[], true)).detail.contains("Recherche"));
        assert_eq!(seul(harness(&[], false)).etat, Etat::Probleme);
        let panne = AgentStatus::Failed {
            message: "pas connecté".into(),
        };
        let p = seul(harness(&[("Codex", None, true, &panne)], false));
        assert_eq!((p.etat, p.cause.as_str()), (Etat::Probleme, "pas connecté"));
        assert_eq!(
            seul(harness(&[("Codex", None, false, &panne)], false)).etat,
            Etat::Absent
        );
        for etat in [AgentStatus::Detected, AgentStatus::Connecting] {
            let p = seul(harness(&[("Codex", Some("1.2"), true, &etat)], false));
            assert_eq!(
                (p.etat, p.detail.as_str()),
                (Etat::Bon, "1.2, connexion en cours…")
            );
        }
        let p = seul(harness(
            &[("Codex", None, true, &AgentStatus::Detected)],
            false,
        ));
        assert!(p.detail.starts_with("version inconnue"));
    }

    #[test]
    fn local_servers_count_their_models() {
        let serveur = |n: usize| LocalServer {
            id: "ollama",
            name: "Ollama",
            base_url: String::new(),
            models: vec!["m".into(); n],
            has_key: false,
            api_key: None,
        };
        assert_eq!(seul(serveurs_locaux(&[])).etat, Etat::Absent);
        assert_eq!(seul(serveurs_locaux(&[serveur(0)])).etat, Etat::Probleme);
        assert_eq!(seul(serveurs_locaux(&[serveur(1)])).detail, "1 modèle");
        assert_eq!(seul(serveurs_locaux(&[serveur(2)])).detail, "2 modèles");
    }

    #[test]
    fn little_room_on_the_disk_is_a_problem() {
        assert_eq!(place(PLACE_JUSTE).etat, Etat::Bon);
        assert_eq!(place(PLACE_JUSTE).detail, "5 Gio libres");
        assert_eq!(place(PLACE_JUSTE - 1).etat, Etat::Probleme);
        assert_eq!(place(PLACE_JUSTE - 1).detail, "4 Gio libres");
        assert_eq!(place(GIO).detail, "1 Gio libres");
        assert_eq!(place(GIO - 1).detail, "Moins de 1 Gio libre");
    }

    #[test]
    fn a_missing_tool_says_what_it_is_for() {
        assert_eq!(
            outil("Git", Some("2.5"), ["", ""]),
            Point::bon(OUTILS, "Git", "2.5")
        );
        let p = outil("Git", None, ["pour x", "installe"]);
        assert_eq!(
            (p.etat, p.cause.as_str(), p.faire.as_str()),
            (Etat::Absent, "pour x", "installe")
        );
    }
}
