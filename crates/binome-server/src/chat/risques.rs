//! L'avertissement d'un agent qui cumule contenu extérieur, données privées et
//! réseau libre : une page piégée pourrait alors lui faire envoyer dehors ce
//! qu'il voit (`docs/securite.md` § 5). Binome ne coupe rien : il le dit, avec
//! ce qui le corrige.

use axum::Json;
use axum::extract::{Path, State};
use binome_agents::container;
use binome_core::protocol::ApprovalKind;
use binome_langue::tr;
use binome_store::coffre;
use binome_store::folders;
use binome_store::heritage::{ApprovalMode, BrowserAccess, Effective};
use binome_store::reseau::NetworkMode;
use binome_store::serveurs_mcp::{ServeurMcp, Transport, effectifs, pour_agent};
use serde::Serialize;

use super::runtime_choice;
use crate::{ApiError, AppState};

/// Un agent qui cumule les trois.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Risque {
    agent_id: String,
    /// Ce qui est vrai de lui.
    constat: String,
    /// À faire tous, pour que son réseau ne soit plus libre.
    gestes: Vec<&'static str>,
}

/// Ce qu'un agent reçoit, par leur nom.
struct Recu {
    mcp: Vec<String>,
    dossiers: Vec<String>,
    secrets: Vec<String>,
    /// Les services reliés : le courrier, l'agenda, les fichiers de l'humain.
    services: Vec<String>,
    /// Il peut changer quelque chose dans l'un d'eux.
    y_ecrit: bool,
    /// Sans conteneur.
    sur_le_pc: bool,
}

fn juger(agent_id: &str, e: &Effective, r: &Recu) -> Option<Risque> {
    let mut libre: Vec<&str> = Vec::new();
    let mut gestes: Vec<&str> = Vec::new();
    if r.sur_le_pc {
        libre.push(tr!("il tourne sur le PC, sans conteneur"));
        gestes.push(tr!("le faire tourner dans un conteneur (« Conteneurs »)"));
    }
    match e.network {
        NetworkMode::Allowlist => {}
        NetworkMode::Blocklist if !r.sur_le_pc => {
            libre.push(tr!("seuls les domaines bloqués lui sont fermés"));
        }
        NetworkMode::Unlimited if !r.sur_le_pc => libre.push(tr!("son conteneur n'est pas filtré")),
        _ => {}
    }
    if e.network != NetworkMode::Allowlist {
        gestes.push(tr!("mettre « Réseau des conteneurs » en liste blanche"));
    }
    if e.approval(ApprovalKind::Network) == ApprovalMode::Auto {
        if !r.sur_le_pc {
            libre.push(tr!("un domaine nouveau s'ouvre sans te demander"));
        }
        gestes.push(tr!(
            "demander avant un accès réseau nouveau (« Approbations »)"
        ));
    }
    if e.browser == BrowserAccess::Open {
        libre.push(tr!("son navigateur va partout"));
        gestes.push(tr!(
            "limiter « Navigateur des agents » aux règles du réseau"
        ));
    }
    // Une invitation d'agenda ou une page partagée sort sans passer par le réseau.
    if r.y_ecrit {
        libre.push(tr!("il écrit dans ses services reliés"));
        gestes.push(tr!("les relier en lecture seule (« Services reliés »)"));
    }
    let prives = [
        ("dossiers", &r.dossiers),
        ("secrets", &r.secrets),
        (tr!("services reliés"), &r.services),
    ];
    if libre.is_empty() || prives.iter().all(|(_, noms)| noms.is_empty()) {
        return None;
    }
    // Un réseau libre rapporte déjà du contenu écrit par d'autres.
    let mut dehors = vec![tr!("ce qu'il lit sur le réseau").to_string()];
    if e.browser != BrowserAccess::Off {
        dehors.push(tr!("les pages de son navigateur").into());
    }
    if !r.mcp.is_empty() {
        dehors.push(tr!("les serveurs MCP ({})", r.mcp.join(", ")));
    }
    if !r.services.is_empty() {
        dehors.push(tr!("les services reliés ({})", r.services.join(", ")));
    }
    let mut prive = Vec::new();
    for (quoi, noms) in prives {
        if !noms.is_empty() {
            prive.push(format!("{quoi} {}", noms.join(", ")));
        }
    }
    Some(Risque {
        agent_id: agent_id.to_string(),
        constat: tr!(
            "Contenu écrit par d'autres : {}. Données privées : {}. Réseau libre : {}.",
            dehors.join(", "),
            prive.join(" ; "),
            libre.join(", ")
        ),
        gestes,
    })
}

/// `GET /api/projects/{id}/risques` : les agents qui cumulent les trois, avec
/// les réglages du moment.
pub(crate) async fn lister(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<Risque>>, ApiError> {
    let project = s.store().project(&id)?;
    let settings = s.store().settings()?;
    let moteurs = s.agents().snapshot().await.container_runtimes;
    let risques = project.agents.iter().filter_map(|a| {
        let e = settings.effective(&project.overrides, Some(&a.overrides));
        let serveurs = effectifs(&settings.mcp_servers, &project.mcp_servers);
        let dossiers = folders::effective(&settings.extra_folders, &project.extra_folders);
        let (services, mcp): (Vec<_>, Vec<_>) = pour_agent(serveurs, a.mcp.as_deref())
            .into_iter()
            .partition(|m| m.connexion().is_some());
        let y_ecrit = services
            .iter()
            .any(|m| matches!(m.transport, Transport::Service { ecriture: true, .. }));
        let noms = |l: Vec<ServeurMcp>| l.into_iter().map(|m| m.name).collect();
        let recu = Recu {
            mcp: noms(mcp),
            services: noms(services),
            y_ecrit,
            dossiers: folders::for_agent(dossiers, a.folders.as_deref())
                .into_iter()
                .map(|d| d.name)
                .collect(),
            secrets: coffre::sources(&settings.secrets, &project.secrets, &id, Some(&a.id))
                .into_iter()
                .map(|s| s.name)
                .collect(),
            // Un moteur demandé mais absent : l'agent ne part pas.
            sur_le_pc: container::pick(&moteurs, runtime_choice(e.containers))
                .is_ok_and(|m| m.is_none()),
        };
        juger(&a.id, &e, &recu)
    });
    Ok(Json(risques.collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_store::Settings;
    use binome_store::heritage::Overrides;

    fn recu(sur_le_pc: bool) -> Recu {
        Recu {
            mcp: vec![],
            dossiers: vec!["Docs".into()],
            secrets: vec![],
            services: vec![],
            y_ecrit: false,
            sur_le_pc,
        }
    }

    fn effectif(change: fn(&mut Overrides)) -> Effective {
        let mut o = Overrides::default();
        change(&mut o);
        Settings::default().effective(&o, None)
    }

    fn sans_demander(o: &mut Overrides) {
        o.approvals
            .insert(ApprovalKind::Network, ApprovalMode::Auto);
    }

    #[test]
    fn a_filtered_container_or_nothing_private_is_no_worry() {
        assert_eq!(juger("a", &effectif(|_| {}), &recu(false)), None);
        let e = effectif(|o| o.network = Some(NetworkMode::Unlimited));
        let rien = Recu {
            dossiers: vec![],
            ..recu(true)
        };
        assert_eq!(juger("a", &e, &rien), None);
    }

    #[test]
    fn on_the_pc_the_warning_says_what_to_change() {
        let mut r = recu(true);
        r.mcp = vec!["tickets".into()];
        r.secrets = vec!["JETON".into(), "CLE".into()];
        let dit = juger("a", &effectif(|_| {}), &r).unwrap();
        assert_eq!(
            dit.constat,
            "Contenu écrit par d'autres : ce qu'il lit sur le réseau, les pages de son navigateur, les serveurs MCP (tickets). Données privées : dossiers Docs ; secrets JETON, CLE. Réseau libre : il tourne sur le PC, sans conteneur."
        );
        assert_eq!(
            dit.gestes,
            ["le faire tourner dans un conteneur (« Conteneurs »)"]
        );
        // Une fois en conteneur, ces réglages compteraient : ils sont dits aussi.
        for change in [
            |o: &mut Overrides| o.network = Some(NetworkMode::Unlimited),
            |o: &mut Overrides| o.network = Some(NetworkMode::Blocklist),
        ] {
            let mut o = Overrides::default();
            change(&mut o);
            sans_demander(&mut o);
            let e = Settings::default().effective(&o, None);
            let dit = juger("a", &e, &r).unwrap();
            assert_eq!(dit.gestes.len(), 3);
            let libre = "Réseau libre : il tourne sur le PC, sans conteneur.";
            assert!(dit.constat.ends_with(libre), "{}", dit.constat);
        }
    }

    #[test]
    fn un_service_relie_est_prive_et_y_ecrire_est_une_sortie() {
        let mut r = Recu {
            dossiers: vec![],
            services: vec!["gmail".into(), "agenda".into()],
            ..recu(false)
        };
        assert_eq!(juger("a", &effectif(|_| {}), &r), None);
        r.y_ecrit = true;
        let dit = juger("a", &effectif(|_| {}), &r).unwrap();
        assert_eq!(
            dit.constat,
            "Contenu écrit par d'autres : ce qu'il lit sur le réseau, les pages de son navigateur, les services reliés (gmail, agenda). Données privées : services reliés gmail, agenda. Réseau libre : il écrit dans ses services reliés."
        );
        assert_eq!(
            dit.gestes,
            ["les relier en lecture seule (« Services reliés »)"]
        );
    }

    #[test]
    fn each_open_door_of_a_container_is_named() {
        let cas = |change: fn(&mut Overrides)| {
            let e = effectif(change);
            let dit = juger("a", &e, &recu(false)).unwrap();
            let (avant, libre) = dit.constat.split_once("Réseau libre : ").unwrap();
            assert_eq!(dit.gestes.len(), 1, "{:?}", dit.gestes);
            (avant.contains("navigateur"), libre.to_string())
        };
        assert_eq!(
            cas(|o| {
                o.network = Some(NetworkMode::Unlimited);
                o.browser = Some(BrowserAccess::Off);
            }),
            (false, "son conteneur n'est pas filtré.".into())
        );
        assert_eq!(
            cas(|o| o.network = Some(NetworkMode::Blocklist)).1,
            "seuls les domaines bloqués lui sont fermés."
        );
        assert_eq!(
            cas(sans_demander).1,
            "un domaine nouveau s'ouvre sans te demander."
        );
        assert_eq!(
            cas(|o| o.browser = Some(BrowserAccess::Open)),
            (true, "son navigateur va partout.".into())
        );
    }
}
