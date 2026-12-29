//! Le fil et la carte Code (voir `docs/code.md`) : d'où viennent les
//! fichiers d'un projet, et ce que les outils d'un agent disent en toucher.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::extract::ws::Message;
use binome_agents::{Agents, session::Event};
use binome_core::ActorKind;
use binome_core::fichiers::{Chemin, Racine};
use binome_core::protocol::{Activity, ToolStatus};
use binome_langue::tr;
use binome_store::folders::{self, Checked, Forbidden, mount_point};
use binome_store::{AuditKind, ProjectAgent, ProjectInfo, Store};
use tokio::sync::broadcast;

use super::{Chat, Inner, Instance, MAIN_CHANNEL, SessionKey};
use crate::code::{Code, EnTour, Reglages};
use crate::fichiers::Racines;
use crate::room::{ENGINE_CONN, Outgoing};

/// Parmi tant de messages du fil, les derniers de l'humain, au plus tant.
const MESSAGES_RELUS: usize = 200;
const DEMANDES: usize = 10;

/// Où le conteneur voit le dossier de travail.
const PROJET: &str = "/projet";
/// Un mégaoctet, comme les réglages le comptent.
const MO: u64 = 1_000_000;
/// Ces outils lisent : citer un fichier ne dit pas l'avoir changé.
const LECTURES: [&str; 4] = ["read", "search", "think", "fetch"];

/// Le dossier de travail du projet : `espace-agents`, créé au besoin, ou celui
/// que l'humain a choisi, revérifié et jamais recréé.
pub(super) fn dossier_de_travail(
    store: &Store,
    project: &ProjectInfo,
    forbidden: &Forbidden,
) -> Result<PathBuf, String> {
    match &project.workdir {
        None => {
            let dossier = store.root().join(&project.id).join("espace-agents");
            std::fs::create_dir_all(&dossier)
                .map_err(|e| tr!("Dossier de travail inutilisable : {e}."))?;
            Ok(dossier)
        }
        Some(dir) => folders::check_path(dir, forbidden).map_err(|e| {
            tr!(
                "Le dossier de travail du projet est inutilisable : {e}. Choisis-en un autre dans les réglages du projet."
            )
        }),
    }
}

/// Le dossier de travail et les dossiers supplémentaires, revérifiés : ceux
/// de l'agent `createur`, tous pour l'humain (voir [`Chat::lieux_carte`]).
pub(super) fn lieux(
    store: &Store,
    agents: &Agents,
    project_id: &str,
    createur: Option<&str>,
) -> Result<(PathBuf, Vec<Checked>), String> {
    let project = store
        .project(project_id)
        .map_err(|e| tr!("Projet illisible : {e}"))?;
    let settings = store
        .settings()
        .map_err(|e| tr!("Réglages illisibles : {e}"))?;
    let home = agents.home();
    let backups = crate::sauvegardes::dossier(&settings, store, agents);
    let forbidden = Forbidden {
        home: home.as_deref(),
        projects: store.root(),
        backups: &backups,
    };
    let workdir = dossier_de_travail(store, &project, &forbidden)?;
    let tous = folders::effective(&settings.extra_folders, &project.extra_folders);
    let visibles = match createur {
        None => tous,
        Some(id) => match project.agents.iter().find(|a| a.id == id) {
            Some(a) => folders::for_agent(tous, a.folders.as_deref()),
            None => Vec::new(),
        },
    };
    Ok((workdir, folders::recheck(visibles, &forbidden)))
}

fn reglages(store: &Store, agents: &Agents, project_id: &str) -> Result<Reglages, String> {
    let project = store
        .project(project_id)
        .map_err(|e| tr!("Projet illisible : {e}"))?;
    let (travail, dossiers) = lieux(store, agents, project_id, None)?;
    let dossiers: Vec<(String, PathBuf, bool)> = dossiers
        .into_iter()
        .filter(|d| d.problem.is_none())
        .map(|d| (d.folder.name, PathBuf::from(d.folder.path), d.folder.write))
        .collect();
    let effectif = store
        .settings()
        .unwrap_or_default()
        .effective(&project.overrides, None);
    let refus = if project.archived {
        Some(tr!(
            "Ce projet est archivé : ses fichiers ne changent plus. Désarchive-le dans les réglages du projet."
        ))
    } else if project.read_only {
        Some(tr!(
            "Ce projet vient d'une version plus récente de Binome : il est en lecture seule."
        ))
    } else {
        None
    };
    Ok(Reglages {
        racines: Racines::nouvelles(&travail, &dossiers)?,
        limite: u64::from(effectif.code_history) * MO,
        refus: refus.map(String::from),
        reserve: effectif.reserve_minutes,
    })
}

/// Les fichiers et les versions du projet.
pub(super) fn ouvrir(
    project_id: &str,
    store: &Store,
    agents: &Agents,
    tx: &broadcast::Sender<Outgoing>,
) -> anyhow::Result<Arc<Code>> {
    let dossier = store.dossier_versions(project_id)?;
    let (store, agents, id) = (store.clone(), agents.clone(), project_id.to_string());
    let tx = tx.clone();
    Ok(Arc::new(Code::new(
        dossier,
        Box::new(move || reglages(&store, &agents, &id)),
        Box::new(move |msg| {
            if let Ok(s) = serde_json::to_string(msg) {
                let _ = tx.send(Outgoing {
                    from: ENGINE_CONN,
                    msg: Message::Text(s.into()),
                });
            }
        }),
    )))
}

/// Le chemin de projet d'un fichier, tel que l'agent l'écrit : relatif, vu du
/// conteneur (`/projet/…`, `/dossiers/<nom>/…`) ou du PC. `None` : dehors.
fn chemin_de_projet(cle: &SessionKey, brut: &str) -> Option<String> {
    let chemin = if cle.container.is_some() || !brut.starts_with('/') {
        Chemin::lire(brut).ok()?
    } else {
        // Le plus précis d'abord : un dossier partagé peut être dans un autre.
        let mut racines = vec![(Racine::Travail, cle.place.workdir.clone())];
        for d in cle.place.folders.iter().filter(|d| d.problem.is_none()) {
            let racine = Racine::Dossier(d.folder.name.clone());
            racines.push((racine, PathBuf::from(&d.folder.path)));
        }
        let (racine, relatif) = racines
            .into_iter()
            .filter_map(|(racine, dossier)| Some((racine, sous(&dossier, brut)?)))
            .min_by_key(|(_, relatif)| relatif.len())?;
        let base = match &racine {
            Racine::Travail => PROJET.to_string(),
            Racine::Dossier(nom) => mount_point(nom),
        };
        Chemin::lire(&format!("{base}/{relatif}")).ok()?
    };
    Some(chemin.texte())
}

/// Le reste de `brut` sous ce dossier, écrit comme les réglages le disent ou
/// par son vrai chemin.
fn sous(dossier: &Path, brut: &str) -> Option<String> {
    let brut = Path::new(brut);
    let relatif = brut.strip_prefix(dossier).ok().or_else(|| {
        let reel = dossier.canonicalize().ok()?;
        brut.strip_prefix(reel).ok()
    })?;
    relatif.to_str().map(String::from)
}

/// Écrit les fichiers qu'un outil cite comme le projet les nomme, et les
/// retient pour savoir à qui revient ce qui change pendant ce tour.
pub(super) fn suivre(mut event: Event, cle: &SessionKey, tour: &EnTour) -> Event {
    if let Event::Activity(Activity::Tool { files, .. }) = &mut event
        && cle.place.copie.is_some()
    {
        // Ce sont les fichiers de sa copie, pas ceux du projet.
        files.clear();
        return event;
    }
    if let Event::Activity(Activity::Tool {
        files, category, ..
    }) = &mut event
        && !files.is_empty()
    {
        *files = traduire(cle, files);
        if peut_ecrire(category.as_deref()) {
            tour.citer(files.iter().cloned());
        }
    }
    event
}

/// Un fichier qu'un outil cite : son nom, l'outil, et ce qu'il en a fait.
pub(super) type Touche = (String, String, &'static str);

/// Les fichiers cités par les outils d'un tour, pour le journal d'audit. Ceux
/// du dehors et ceux de la copie de travail y sont aussi : [`suivre`], qui sert
/// la carte Code, les écarte.
#[derive(Default)]
pub(super) struct Touches {
    en_cours: BTreeMap<String, Vec<Touche>>,
    finis: HashSet<String>,
}

impl Touches {
    /// À lire avant [`suivre`]. Rend les fichiers de l'outil quand il finit.
    pub(super) fn suivre(&mut self, event: &Event, cle: &SessionKey) -> Vec<Touche> {
        let Event::Activity(Activity::Tool {
            id,
            title,
            status,
            category,
            files,
            ..
        }) = event
        else {
            return Vec::new();
        };
        if files.is_empty() || self.finis.contains(id) {
            return Vec::new();
        }
        let titre = match crate::mcp::libelle(title) {
            Some(libelle) => libelle.to_string(),
            None if cle.place.copie.is_some() => tr!("{title} (dans sa copie de travail)"),
            None => title.clone(),
        };
        let fait = match (status, category.as_deref()) {
            (ToolStatus::Failed, _) => tr!("échoué"),
            (_, Some("read")) => tr!("lu"),
            (_, Some("edit")) => tr!("modifié"),
            (_, Some("delete")) => tr!("supprimé"),
            (_, Some("move")) => tr!("déplacé"),
            _ => tr!("cité"),
        };
        let mut touches: Vec<Touche> = Vec::new();
        for brut in files {
            let nom = chemin_de_projet(cle, brut).unwrap_or_else(|| brut.clone());
            if !touches.iter().any(|(n, ..)| *n == nom) {
                touches.push((nom, titre.clone(), fait));
            }
        }
        if matches!(status, ToolStatus::Completed | ToolStatus::Failed) {
            self.en_cours.remove(id);
            self.finis.insert(id.clone());
            return touches;
        }
        self.en_cours.insert(id.clone(), touches);
        Vec::new()
    }

    /// Le tour est fini : les fichiers des outils dont on n'a pas vu la fin.
    pub(super) fn finir(self) -> Vec<Touche> {
        let restes = self.en_cours.into_values().flatten();
        restes
            .map(|(n, t, _)| (n, t, tr!("sans fin connue")))
            .collect()
    }
}

/// Un outil de cette catégorie a-t-il pu changer les fichiers qu'il cite ?
fn peut_ecrire(categorie: Option<&str>) -> bool {
    categorie.is_none_or(|c| !LECTURES.contains(&c))
}

/// Les chemins de projet, une fois chacun ; ceux du dehors partent.
fn traduire(cle: &SessionKey, bruts: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for chemin in bruts.iter().filter_map(|b| chemin_de_projet(cle, b)) {
        if !out.contains(&chemin) {
            out.push(chemin);
        }
    }
    out
}

impl Inner {
    /// Note au journal d'audit des fichiers cités par des outils du harness.
    pub(super) fn noter_fichiers(&self, agent_id: &str, touches: Vec<Touche>) {
        for (fichier, outil, fait) in touches {
            self.audit(agent_id, AuditKind::File, &fichier, &outil, fait);
        }
    }

    /// Dit dans le fil qu'un agent vient d'écrire dans un fichier qu'un autre
    /// a réservé (voir `docs/reserves.md`).
    pub(super) fn signaler_ecritures(
        self: &Arc<Self>,
        qui: &Instance,
        agent: &ProjectAgent,
        event: &Event,
    ) {
        let Event::Activity(Activity::Tool {
            files, category, ..
        }) = event
        else {
            return;
        };
        if files.is_empty() || !peut_ecrire(category.as_deref()) {
            return;
        }
        let nom = self.nom_complet(&agent.name, qui);
        for dit in self.code.a_ecrit((&qui.cle(), &nom), files) {
            self.post_system(&mut self.state.lock().unwrap(), &dit);
        }
    }
}

impl Chat {
    /// Les fichiers du projet et leurs versions.
    pub(crate) fn code(&self) -> &Arc<Code> {
        &self.inner.code
    }

    /// Les derniers messages de l'humain dans le fil, du plus ancien au plus
    /// récent : ce qu'il a demandé, et les avis qu'il a donnés.
    pub(crate) fn dernieres_demandes(&self) -> String {
        let journal = self.inner.journal.lock().unwrap();
        let recents = journal
            .recent_messages_in(MAIN_CHANNEL, MESSAGES_RELUS)
            .unwrap_or_default();
        let siens = recents.iter().filter(|m| m.author_kind == ActorKind::Human);
        let textes: Vec<&str> = siens.map(|m| m.text.as_str()).collect();
        textes[textes.len().saturating_sub(DEMANDES)..].join("\n\n")
    }

    /// Le dernier message d'un agent, tous canaux confondus.
    pub(crate) fn dernier_message(&self, qui: &Instance) -> Option<String> {
        let journal = self.inner.journal.lock().unwrap();
        journal.last_message_of(qui, qui.fil()).ok().flatten()
    }
}

#[cfg(test)]
mod tests;
