//! Ce qu'une machine doit avoir pour porter des conteneurs de projet, lu dans la
//! réponse de son moteur.

use binome_langue::tr;
use serde::Serialize;
use serde_json::Value;

use crate::{Commande, Genre, Moteur, commande, mots};

/// Le plus vieux Podman et le plus vieux Docker acceptés.
const PODMAN: u32 = 5;
const DOCKER: u32 = 26;
/// Le nombre d'identifiants qu'il faut au conteneur : ceux d'une image courante.
const IDENTIFIANTS: u64 = 65536;

/// Une machine qui convient.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Machine {
    pub version: String,
    pub cgroups_v2: bool,
    /// Un conteneur peut y avoir une limite de processeur et de mémoire.
    pub limites: bool,
}

/// Pourquoi une machine ne convient pas.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refus {
    #[error("{}", tr!("Le moteur de conteneurs a donné une réponse illisible."))]
    Illisible,
    #[error("{}", tr!("{moteur} tourne en administrateur sur cette machine. Installe-le sans administrateur (« rootless ») : un conteneur n'y a alors que tes droits."))]
    Administrateur { moteur: &'static str },
    #[error("{}", tr!("{moteur} {version} est trop vieux : il faut la version {minimum} ou plus."))]
    TropVieux {
        moteur: &'static str,
        version: String,
        minimum: u32,
    },
    #[error("{}", tr!("Ton compte n'a que {} identifiants pour ses conteneurs, il en faut {IDENTIFIANTS} : ajoute-les dans /etc/subuid et /etc/subgid, puis lance « podman system migrate ».", .0))]
    Identifiants(u64),
}

/// La question à poser au moteur ; sa réponse va à [`lire`].
pub fn demander(moteur: &Moteur) -> Commande {
    let format = match moteur.kind {
        Genre::Podman => "json",
        Genre::Docker => "{{json .}}",
    };
    commande(moteur, mots(["info", "--format", format]).to_vec())
}

/// Lit la réponse à [`demander`].
pub fn lire(genre: Genre, reponse: &str) -> Result<Machine, Refus> {
    let v: Value = serde_json::from_str(reponse).map_err(|_| Refus::Illisible)?;
    let (moteur, version, minimum, sans_admin) = match genre {
        Genre::Podman => (
            "Podman",
            &v["version"]["Version"],
            PODMAN,
            v["host"]["security"]["rootless"] == true,
        ),
        Genre::Docker => (
            "Docker",
            &v["ServerVersion"],
            DOCKER,
            textes(&v["SecurityOptions"]).any(|o| o == "name=rootless"),
        ),
    };
    let version = version.as_str().ok_or(Refus::Illisible)?.to_string();
    let majeure: u32 = version
        .split('.')
        .next()
        .and_then(|m| m.parse().ok())
        .ok_or(Refus::Illisible)?;
    if !sans_admin {
        return Err(Refus::Administrateur { moteur });
    }
    if majeure < minimum {
        return Err(Refus::TropVieux {
            moteur,
            version,
            minimum,
        });
    }
    let (cgroups_v2, limites) = match genre {
        Genre::Podman => {
            identifiants(&v["host"]["idMappings"])?;
            let controles: Vec<&str> = textes(&v["host"]["cgroupControllers"]).collect();
            (
                v["host"]["cgroupVersion"] == "v2",
                // Sans administrateur, seul systemd confie des limites à un compte.
                v["host"]["cgroupManager"] == "systemd"
                    && ["cpu", "memory"].iter().all(|c| controles.contains(c)),
            )
        }
        Genre::Docker => (
            v["CgroupVersion"] == "2",
            v["CgroupDriver"] != "none" && v["MemoryLimit"] == true && v["CpuCfsQuota"] == true,
        ),
    };
    Ok(Machine {
        version,
        cgroups_v2,
        limites,
    })
}

fn textes(liste: &Value) -> impl Iterator<Item = &str> {
    liste
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

/// Assez d'utilisateurs et de groupes ? Docker le vérifie lui-même en démarrant.
fn identifiants(idmappings: &Value) -> Result<(), Refus> {
    let total = |genre: &str| -> u64 {
        idmappings[genre]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|plage| plage["size"].as_u64())
            .sum()
    };
    let nombre = total("uidmap").min(total("gidmap"));
    if nombre < IDENTIFIANTS {
        return Err(Refus::Identifiants(nombre));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::essais::{docker, ligne, podman};
    use serde_json::json;

    fn info_podman() -> Value {
        let plages = json!([{"size": 1}, {"size": 65536}]);
        json!({
            "host": {
                "security": {"rootless": true},
                "cgroupVersion": "v2",
                "cgroupManager": "systemd",
                "cgroupControllers": ["cpu", "io", "memory", "pids"],
                "idMappings": {"uidmap": plages, "gidmap": plages},
            },
            "version": {"Version": "5.4.2"},
        })
    }

    fn info_docker() -> Value {
        json!({
            "ServerVersion": "29.10.2",
            "SecurityOptions": ["name=seccomp,profile=builtin", "name=rootless"],
            "CgroupVersion": "2",
            "CgroupDriver": "systemd",
            "MemoryLimit": true,
            "CpuCfsQuota": true,
        })
    }

    fn podman_dit(v: &Value) -> Result<Machine, Refus> {
        lire(Genre::Podman, &v.to_string())
    }

    fn docker_dit(v: &Value) -> Result<Machine, Refus> {
        lire(Genre::Docker, &v.to_string())
    }

    #[test]
    fn each_engine_is_asked_in_its_own_way() {
        assert_eq!(ligne(&demander(&podman())), "info --format json");
        assert_eq!(ligne(&demander(&docker())), "info --format {{json .}}");
    }

    #[test]
    fn a_good_machine_says_what_it_can_do() {
        let bonne = |version: &str| Machine {
            version: version.into(),
            cgroups_v2: true,
            limites: true,
        };
        assert_eq!(podman_dit(&info_podman()), Ok(bonne("5.4.2")));
        assert_eq!(docker_dit(&info_docker()), Ok(bonne("29.10.2")));
    }

    #[test]
    fn limits_need_control_groups() {
        for controles in [json!(["cpu"]), json!(["memory"]), Value::Null] {
            let mut v = info_podman();
            v["host"]["cgroupControllers"] = controles;
            v["host"]["cgroupVersion"] = "v1".into();
            let m = podman_dit(&v).unwrap();
            assert!(!m.limites && !m.cgroups_v2);
        }
        // Un compte sans session systemd.
        let mut v = info_podman();
        v["host"]["cgroupManager"] = "cgroupfs".into();
        assert!(!podman_dit(&v).unwrap().limites);
        for (cle, valeur) in [
            ("CgroupDriver", json!("none")),
            ("MemoryLimit", json!(false)),
            ("CpuCfsQuota", json!(false)),
        ] {
            let mut v = info_docker();
            v[cle] = valeur;
            assert!(!docker_dit(&v).unwrap().limites, "{cle}");
        }
        let mut v = info_docker();
        v["CgroupVersion"] = "1".into();
        assert!(!docker_dit(&v).unwrap().cgroups_v2);
    }

    #[test]
    fn an_engine_run_by_the_administrator_is_refused() {
        let mut v = info_podman();
        v["host"]["security"]["rootless"] = false.into();
        assert_eq!(
            podman_dit(&v),
            Err(Refus::Administrateur { moteur: "Podman" })
        );
        let mut v = info_docker();
        v["SecurityOptions"] = json!(["name=seccomp,profile=builtin"]);
        let refus = docker_dit(&v).unwrap_err();
        assert_eq!(refus, Refus::Administrateur { moteur: "Docker" });
        assert!(refus.to_string().contains("sans administrateur"));
    }

    #[test]
    fn an_old_engine_is_refused() {
        let mut v = info_podman();
        v["version"]["Version"] = "4.9.3".into();
        let refus = podman_dit(&v).unwrap_err().to_string();
        assert_eq!(
            refus,
            "Podman 4.9.3 est trop vieux : il faut la version 5 ou plus."
        );
        v["version"]["Version"] = "5.0.0".into();
        assert!(podman_dit(&v).is_ok());
        let mut v = info_docker();
        v["ServerVersion"] = "25.0.1".into();
        assert!(matches!(docker_dit(&v), Err(Refus::TropVieux { .. })));
        v["ServerVersion"] = "26.0.0".into();
        assert!(docker_dit(&v).is_ok());
    }

    #[test]
    fn an_account_needs_enough_identifiers() {
        for genre in ["uidmap", "gidmap"] {
            let mut v = info_podman();
            v["host"]["idMappings"][genre] = json!([{"size": 1}, {"size": 65535}]);
            assert!(podman_dit(&v).is_ok(), "juste assez");
            v["host"]["idMappings"][genre] = json!([{"size": 1}, {"size": 65534}]);
            assert_eq!(podman_dit(&v), Err(Refus::Identifiants(65535)));
        }
    }

    #[test]
    fn an_unreadable_answer_is_said() {
        for reponse in ["", "{}", r#"{"version":{"Version":"abc"}}"#] {
            assert_eq!(
                lire(Genre::Podman, reponse),
                Err(Refus::Illisible),
                "{reponse}"
            );
        }
    }
}
