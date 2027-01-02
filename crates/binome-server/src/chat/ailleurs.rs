//! Un agent qui travaille sur un PC relié (`docs/conteneurs-distants.md`) : son
//! conteneur y tourne, dans un miroir du dossier du projet. Le filtre du
//! réseau, le coffre et la vraie connexion du harness restent ici.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use binome_agents::SessionError;
use binome_agents::catalog::Login;
use binome_agents::connexion::Connexion;
use binome_agents::container::{self, NetworkPlan, Run, RunOptions};
use binome_agents::places::Place as PlaceMachine;
use binome_connecteur::Moyens;
use binome_core::protocol::AgentState;
use binome_distant::{Foyer, Image};
use binome_langue::tr;
use binome_machines::{Choix, SERVEUR};
use binome_maitre::sous::Source;
use binome_store::ProjectAgent;
use binome_store::heritage::{Effective, Limit};

use super::{ContainerPlan, Inner, Lancement, Place, Resources, serveurs::Externes};
use crate::machines::Machines;
use crate::machines::miroirs::Distance;
use crate::maitre::sous_conteneur;

/// Le dossier où un PC garde les configurations de harness.
const FOYERS: &str = "foyers";
/// Un envoi de configuration tient dans une trame, même une fois échappé.
const LOT_FOYER: u64 = 131_072;

/// La mémoire d'un agent sur un petit PC, en Mo, si elle y tient.
const MEMOIRE_MIN_MO: u64 = 1024;

/// Pourquoi cet agent ne peut travailler qu'au serveur.
fn empechement(plan: &ContainerPlan, place: &Place, externes: &Externes) -> Option<String> {
    if plan.recipe.login.is_none() {
        return Some(tr!(
            "{} garde une connexion entière, que Binome n'envoie pas à un autre ordinateur",
            plan.harness_name
        ));
    }
    let raison = if plan.effective.nested_podman {
        tr!("« Podman dans les conteneurs » n'y marche pas")
    } else if plan.effective.kvm {
        tr!("« Machines virtuelles rapides » n'y marche pas")
    } else if plan.effective.strong_barrier {
        tr!("« Barrière renforcée » n'y marche pas encore")
    } else if place.copie.is_some() {
        tr!("sa copie de travail est sur le serveur")
    } else if place.folders.iter().any(|c| c.problem.is_none()) {
        tr!("ses dossiers supplémentaires sont sur le serveur")
    } else if !externes.plugins.is_empty() {
        tr!("les outils de ses plugins sont sur le serveur")
    } else {
        return None;
    };
    Some(raison.into())
}

/// Où cet agent peut aller. Un choix libre se rabat sur le serveur ; un PC
/// demandé et impossible se dit.
pub(super) fn choix(
    plan: &ContainerPlan,
    place: &Place,
    externes: &Externes,
) -> Result<Choix, String> {
    match empechement(plan, place, externes) {
        None => Ok(plan.machine.clone()),
        Some(raison) => au_serveur(&plan.machine, &raison),
    }
}

/// Le choix de qui ne peut travailler qu'au serveur, pour cette raison.
pub(super) fn au_serveur(machine: &Choix, raison: &str) -> Result<Choix, String> {
    match machine {
        Choix::Seulement(nom) if nom != SERVEUR => {
            Err(tr!("il ne peut pas travailler sur « {nom} » : {raison}"))
        }
        _ => Ok(Choix::Seulement(SERVEUR.into())),
    }
}

/// Les limites d'un agent sur un PC qui offre ces moyens : celles qu'a fixées
/// l'humain, sinon un quart. Le PC refuse un conteneur sans limite.
fn part(effective: &Effective, m: Moyens) -> Resources {
    let coeurs = f64::from(m.coeurs);
    let coeurs = match effective.cpus {
        Limit::Fixed(n) => f64::from(n).min(coeurs),
        Limit::Auto | Limit::Unlimited => (coeurs / 4.0).max(0.5),
    };
    let memoire = match effective.memory {
        Limit::Fixed(n) => n.into(),
        Limit::Auto | Limit::Unlimited => (m.memoire_mo / 4).max(MEMOIRE_MIN_MO),
    };
    Resources {
        cpus: Some(coeurs.to_string()),
        memory: Some(format!("{}m", memoire.min(m.memoire_mo))),
    }
}

/// Les consignes de l'humain qui suivent son harness, par envois. `pc` : son
/// dossier personnel ici. Un lien ou un fichier qui n'est pas du texte reste.
fn consignes(pc: &Path, login: &Login) -> Vec<BTreeMap<String, String>> {
    let mut lots = vec![BTreeMap::new()];
    let mut taille = 0;
    let fichiers = login.suivent.iter().flat_map(|r| {
        let ici = walkdir::WalkDir::new(pc.join(r)).sort_by_file_name();
        ici.into_iter().flatten()
    });
    for f in fichiers {
        let octets = f.metadata().map_or(u64::MAX, |m| m.len());
        if !f.file_type().is_file() || octets > LOT_FOYER {
            continue;
        }
        let relatif = f.path().strip_prefix(pc).ok().and_then(Path::to_str);
        let (Some(relatif), Ok(texte)) = (relatif, std::fs::read_to_string(f.path())) else {
            continue;
        };
        if taille + octets > LOT_FOYER {
            lots.push(BTreeMap::new());
            taille = 0;
        }
        taille += octets;
        let dernier = lots.last_mut().expect("jamais vide");
        dernier.insert(relatif.into(), texte);
    }
    lots
}

impl Inner {
    pub(super) fn donner_machines(&self, machines: Arc<Machines>) {
        let _ = self.machines.set(machines);
    }

    pub(super) fn secrets_du_projet(&self) -> Vec<String> {
        self.masque().valeurs()
    }

    /// Prépare le conteneur d'un agent sur la machine de `sur_la_machine` : son
    /// dossier d'abord, puis l'image, que ce PC fabrique, et sa connexion.
    pub(super) async fn lancer_ailleurs(
        self: &Arc<Self>,
        (qui, agent): (&super::Instance, &ProjectAgent),
        plan: &ContainerPlan,
        project_dir: &Path,
        externes: &Externes,
        mut options: RunOptions,
        sur_la_machine: PlaceMachine,
    ) -> Result<Lancement, SessionError> {
        let rate = SessionError::Container;
        let nom = sur_la_machine.machine().to_owned();
        let dire = |etape: &str| {
            let detail = tr!("Sur « {nom} » : {etape}");
            let mut st = self.state.lock().unwrap();
            self.set_state(&mut st, qui, AgentState::Starting, Some(detail));
        };
        let machines = self.machines.get();
        let rejointe =
            machines.and_then(|m| m.rejoindre(&self.store, &nom, &self.project_id, project_dir));
        // Partie, ou en train de s'éteindre.
        let (distance, moyens) = rejointe.ok_or_else(|| SessionError::Machine(nom.clone()))?;
        let partie = |e| distance.expliquer(rate(e));
        dire(tr!("copie du dossier du projet…"));
        let echange = distance.echanger(&agent.name, self.secrets_du_projet());
        echange
            .await
            .map_err(|e| partie(tr!("Le dossier du projet n'est pas arrivé : {e}")))?;

        let versions = self.agents.versions().await;
        let image = Image {
            nom: plan.harness_id.into(),
            containerfile: container::containerfile(&plan.recipe, false, &versions),
            etiquette: container::image_tag(plan.harness_id, &plan.recipe, false, &versions),
        };
        let etiquette = image.etiquette.clone();
        dire(tr!("préparation de l'image…"));
        let apportee = distance.chez.apporter(image, dire);
        apportee.await.map_err(partie)?;
        let suivi = self.installer(plan, &distance).await.map_err(partie)?;

        // Le conteneur de projet n'a pas d'autre sortie que le filtre.
        let dossier = crate::reseau::socket_dir();
        let (gate, network) = self.porte(qui, plan, externes, dossier).await?;
        let NetworkPlan::Filtered { dir, relays } = &network else {
            return Err(rate(
                tr!("Un conteneur d'ailleurs demande un filtre.").into(),
            ));
        };
        let dir = dir.clone();
        let mut sockets = vec![container::PROXY_SOCKET.to_string()];
        sockets.extend(relays.iter().map(|p| container::relay_socket(*p)));
        options.network = network.clone();
        let limites = part(&plan.effective, moyens);
        (options.cpus, options.memory) = (limites.cpus, limites.memory);

        let foyer = Path::new(FOYERS).join(plan.harness_id);
        let nom_du_conteneur = self.nom_de_conteneur(agent);
        let run = Run::de(
            &plan.recipe,
            &etiquette,
            &nom_du_conteneur,
            project_dir,
            &foyer,
        );
        let sous = sous_conteneur(run, &options, &[], |hote| {
            Some(if hote == project_dir {
                Source::Projet
            } else if hote == dir {
                Source::Sockets(String::new())
            } else {
                Source::Dossier(hote.to_str()?.into())
            })
        });
        let depart = distance
            .chez
            .lancer(sous.map_err(rate)?, Some((&dir, &sockets)))
            .map_err(|e| rate(e.to_string()))?;
        Ok(Lancement {
            commande: depart.commande,
            retirer: depart.retirer,
            gate: Some(gate),
            suivi,
            place: sur_la_machine,
            chez: None,
            distance: Some(distance),
        })
    }

    /// Range sur le PC les consignes de l'humain et le jeton court du harness,
    /// remplacé là-bas dès qu'il change ici.
    async fn installer(
        &self,
        plan: &ContainerPlan,
        distance: &Arc<Distance>,
    ) -> Result<Option<super::Suivi>, String> {
        let foyer = |fichiers| Foyer {
            harness: plan.harness_id.into(),
            fichiers,
        };
        // Un envoi vide crée au moins le dossier.
        let (Some(login), Some(pc)) = (plan.recipe.login, plan.pc_home.clone()) else {
            distance.chez.ranger(foyer(BTreeMap::new())).await?;
            return Ok(None);
        };
        let ici = pc.clone();
        let lots = tokio::task::spawn_blocking(move || consignes(&ici, &login));
        for fichiers in lots.await.map_err(|e| e.to_string())? {
            distance.chez.ranger(foyer(fichiers)).await?;
        }
        let copie = container::home_copy(self.store.root(), plan.harness_id);
        let mut connexion = Connexion::new(login, pc, copie, plan.command.clone());
        connexion.tenir().await;
        let courte = connexion.courte();
        let jeton = move |courte| BTreeMap::from([(login.file.to_string(), courte)]);
        if let Some(c) = &courte {
            distance.chez.ranger(foyer(jeton(c.clone()))).await?;
        }
        let (harness, distance) = (plan.harness_id, Arc::downgrade(distance));
        let suivi = connexion.suivre_ailleurs(courte, move |courte| {
            let distance = distance.clone();
            async move {
                let Some(d) = distance.upgrade() else {
                    return true;
                };
                let foyer = Foyer {
                    harness: harness.into(),
                    fichiers: jeton(courte),
                };
                d.chez.ranger(foyer).await.is_ok()
            }
        });
        Ok(Some(suivi))
    }

    /// Un échange pendant qu'un agent travaille là-bas ; `None` : tout va bien.
    pub(super) async fn echanger(&self, agent: &ProjectAgent, d: &Distance) -> Option<String> {
        let fait = d.echanger(&agent.name, self.secrets_du_projet()).await;
        let e = fait.err()?;
        tracing::warn!(machine = d.machine, "échange du dossier : {e}");
        Some(e)
    }

    /// La machine `nom` est revenue : ce qu'un tour coupé y a laissé entre dans
    /// le projet.
    pub(super) async fn rattraper(self: &Arc<Self>, nom: &str) {
        let Ok((dossier, _)) =
            super::code::lieux(&self.store, &self.agents, &self.project_id, None)
        else {
            return;
        };
        // Comme au lancement : la réunion compare des chemins absolus.
        let Ok(dossier) = dossier.canonicalize() else {
            return;
        };
        let machines = self.machines.get();
        let rejointe =
            machines.and_then(|m| m.rejoindre(&self.store, nom, &self.project_id, &dossier));
        let Some((d, _)) = rejointe else { return };
        if let Err(e) = d.echanger("Binome", self.secrets_du_projet()).await {
            tracing::warn!(machine = nom, "travail resté sur la machine : {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use binome_store::folders::{Checked, ExtraFolder};

    #[test]
    fn qui_ne_peut_travailler_qu_au_serveur_y_va_ou_le_dit() {
        let ici = Choix::Seulement(SERVEUR.into());
        for libre in [Choix::Auto, Choix::Prefere("pc".into()), ici.clone()] {
            assert_eq!(au_serveur(&libre, "x"), Ok(ici.clone()));
        }
        let dit = au_serveur(&Choix::Seulement("pc".into()), "x").unwrap_err();
        assert!(dit.ends_with("« pc » : x"), "{dit}");
    }

    #[test]
    fn ce_qui_retient_un_agent_au_serveur_se_dit() {
        let mut plan = ContainerPlan {
            runtime: container::Runtime::new(container::RuntimeKind::Podman, "podman".into()),
            harness_id: "claude-code",
            harness_name: "Claude Code",
            command: "claude".into(),
            recipe: binome_agents::catalog::agent("claude-code")
                .and_then(|a| a.container)
                .unwrap(),
            pc_home: None,
            resources: Resources::default(),
            filtered: false,
            effective: binome_store::Settings::default().effective(&Default::default(), None),
            machine: Choix::Auto,
        };
        let mut place = Place {
            partage: None,
            workdir: "/p".into(),
            folders: Vec::new(),
            lecture: false,
            copie: None,
            retires: Vec::new(),
        };
        let mut externes = Externes::default();
        assert_eq!(choix(&plan, &place, &externes), Ok(Choix::Auto));

        externes
            .plugins
            .push(("/s/meteo".into(), "/plugins/meteo".into()));
        let ici = Ok(Choix::Seulement(SERVEUR.into()));
        assert_eq!(choix(&plan, &place, &externes), ici);
        // Du plus tardif au premier vérifié : chacun parle avant le précédent.
        let dit =
            |plan: &ContainerPlan, place: &Place| empechement(plan, place, &externes).unwrap();
        assert!(dit(&plan, &place).contains("les outils de ses plugins"));
        let dossier = |problem: Option<String>| Checked {
            folder: ExtraFolder {
                path: "/d".into(),
                name: "d".into(),
                write: false,
            },
            problem,
        };
        place.folders.push(dossier(Some("absent".into())));
        assert!(dit(&plan, &place).contains("les outils de ses plugins"));
        place.folders.push(dossier(None));
        assert!(dit(&plan, &place).contains("dossiers supplémentaires"));
        place.copie = Some("c".into());
        assert!(dit(&plan, &place).contains("copie de travail"));
        plan.effective.kvm = true;
        assert!(dit(&plan, &place).contains("Machines virtuelles"));
        plan.effective.nested_podman = true;
        assert!(dit(&plan, &place).contains("Podman"));
        plan.recipe.login = None;
        assert!(dit(&plan, &place).starts_with("Claude Code garde une connexion"));
    }

    #[test]
    fn un_pc_relie_ne_connait_pas_la_barriere() {
        let harness = binome_agents::catalog::agent("claude-code").unwrap();
        let juger = |strong_barrier| {
            let app = binome_store::Settings {
                strong_barrier,
                ..Default::default()
            };
            let plan = ContainerPlan {
                runtime: container::Runtime::new(container::RuntimeKind::Podman, "/x".into()),
                harness_id: harness.id,
                harness_name: "Claude Code",
                command: "/x".into(),
                recipe: harness.container.unwrap(),
                pc_home: None,
                resources: Resources::default(),
                filtered: true,
                effective: app.effective(&Default::default(), None),
                machine: Choix::Seulement("pc".into()),
            };
            let place = Place {
                workdir: "/p".into(),
                folders: vec![],
                lecture: false,
                copie: None,
                partage: None,
                retires: vec![],
            };
            choix(&plan, &place, &Externes::default())
        };
        assert_eq!(juger(false), Ok(Choix::Seulement("pc".into())));
        assert!(juger(true).unwrap_err().contains("Barrière renforcée"));
    }

    #[test]
    fn un_agent_prend_un_quart_du_pc_ou_ce_qu_a_fixe_l_humain() {
        let pc = |coeurs, memoire_mo| Moyens { coeurs, memoire_mo };
        let mut e = binome_store::Settings::default().effective(&Default::default(), None);
        let dit = |e: &Effective, m| {
            let r = part(e, m);
            (r.cpus.unwrap(), r.memory.unwrap())
        };
        let dits = |c: &str, m: &str| (c.to_string(), m.to_string());
        for libre in [Limit::Auto, Limit::Unlimited] {
            (e.cpus, e.memory) = (libre, libre);
            assert_eq!(dit(&e, pc(8, 16_000)), dits("2", "4000m"));
            assert_eq!(dit(&e, pc(6, 3000)), dits("1.5", "1024m"));
            assert_eq!(dit(&e, pc(1, 700)), dits("0.5", "700m"));
        }
        (e.cpus, e.memory) = (Limit::Fixed(3), Limit::Fixed(2000));
        assert_eq!(dit(&e, pc(8, 16_000)), dits("3", "2000m"));
        assert_eq!(dit(&e, pc(2, 1000)), dits("2", "1000m"));
    }

    #[test]
    fn seules_les_consignes_suivent_et_jamais_un_reglage() {
        let d = tempfile::tempdir().unwrap();
        let ecrire = |nom: &str, octets: &[u8]| {
            let f = d.path().join(".claude").join(nom);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, octets).unwrap();
        };
        let login = binome_agents::catalog::agent("claude-code")
            .and_then(|a| a.container?.login)
            .unwrap();
        assert_eq!(consignes(d.path(), &login), [BTreeMap::new()]);
        ecrire("CLAUDE.md", b"sois bref");
        for reste in ["settings.json", ".credentials.json", "projects/x.jsonl"] {
            ecrire(reste, b"cle");
        }
        ecrire("skills/a/image.png", &[0xff, 0xfe]);
        ecrire("skills/a/trop.md", &vec![b'x'; LOT_FOYER as usize + 1]);
        // Avec CLAUDE.md, juste un envoi plein ; puis un autre à lui seul.
        ecrire("skills/a/gros.md", &vec![b'x'; LOT_FOYER as usize - 9]);
        ecrire("skills/b/plein.md", &vec![b'y'; LOT_FOYER as usize]);
        ecrire("skills/c/petit.md", b"y");
        std::os::unix::fs::symlink("/etc/passwd", d.path().join(".claude/skills/lien")).unwrap();
        let lots = consignes(d.path(), &login);
        let noms: Vec<Vec<&str>> = lots
            .iter()
            .map(|l| l.keys().map(String::as_str).collect())
            .collect();
        assert_eq!(
            noms,
            [
                vec![".claude/CLAUDE.md", ".claude/skills/a/gros.md"],
                vec![".claude/skills/b/plein.md"],
                vec![".claude/skills/c/petit.md"],
            ]
        );
        assert_eq!(lots[0][".claude/CLAUDE.md"], "sois bref");
    }
}
