//! Suivre le disque pendant qu'une carte Code existe, ou que l'index des
//! connaissances en a besoin : ce qui change y est annoncé aussitôt. Seuls les
//! dossiers que l'on montre sont surveillés, plus ce qui, dans `.git`, dit une
//! autre branche ou un autre commit.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use binome_core::protocol::ServerMsg;

use super::arbre;
use super::{Code, verrou};
use crate::fichiers::Racines;
use crate::surveillance::Commune;

const CALME: Duration = Duration::from_millis(150);
const ATTENTE_MAX: Duration = Duration::from_secs(1);
/// Au plus autant de dossiers surveillés (le système en limite le nombre).
const MAX_DOSSIERS: usize = 4000;
/// Au-delà, l'interface relit tout.
const MAX_ANNONCES: usize = 200;

/// Les dossiers d'un projet, et s'ils sont en écriture.
pub(super) type Dossiers = Vec<(PathBuf, bool)>;

fn dossiers(racines: &Racines) -> Dossiers {
    let toutes = racines.toutes().into_iter();
    toutes.map(|(_, d, e)| (d.to_path_buf(), e)).collect()
}

/// Les dossiers à surveiller, sans descendre : chacun est nommé.
fn cibles(racines: &Racines, max: usize) -> BTreeSet<PathBuf> {
    let mut out = BTreeSet::new();
    for (_, racine, _) in racines.toutes() {
        let Ok(arbre) = arbre::parcourir(racine, "") else {
            continue;
        };
        let git = [".git", ".git/refs/heads"].map(|d| racine.join(d));
        let dossiers = arbre.dossiers.iter().map(|d| racine.join(d));
        let vrais = git
            .into_iter()
            .filter(|d| d.symlink_metadata().is_ok_and(|m| m.is_dir()));
        out.extend(
            vrais
                .chain(dossiers)
                .map(|d| d.components().collect::<PathBuf>()),
        );
        if out.len() >= max {
            break;
        }
    }
    out.into_iter().take(max).collect()
}

/// Ce fichier de `.git` dit-il un autre état du dépôt ?
fn dit_git(dans: &Path) -> bool {
    let mut noms = dans.components().map(|c| c.as_os_str().to_string_lossy());
    let premier = noms.next().unwrap_or_default();
    let verrou = dans.extension().is_some_and(|e| e == "lock");
    !verrou
        && (premier == "refs"
            || ["HEAD", "index", "packed-refs", "MERGE_HEAD", "config"].contains(&&*premier))
}

/// Ce qu'un lot de changements apprend à l'interface ; le booléen : un
/// dossier est peut-être né, la surveillance est à régler.
fn lire_lot(racines: &Racines, lot: &[PathBuf]) -> (Option<ServerMsg>, bool) {
    let (mut fichiers, mut git, mut regler) = (BTreeSet::new(), false, false);
    for absolu in lot {
        for (racine, dossier, _) in racines.toutes() {
            let Ok(relatif) = absolu.strip_prefix(dossier) else {
                continue;
            };
            if let Ok(dans) = relatif.strip_prefix(".git") {
                // `git init` : le dépôt vient de naître.
                let ne = dans.as_os_str().is_empty();
                git |= ne || dit_git(dans);
                regler |= ne;
                continue;
            }
            let Some(relatif) = relatif.to_str().filter(|r| !r.is_empty()) else {
                continue;
            };
            let est_dossier = absolu.symlink_metadata().is_ok_and(|m| m.is_dir());
            if !arbre::ecarte(dossier, relatif, est_dossier) {
                regler |= est_dossier || relatif.ends_with(".gitignore");
                fichiers.insert(format!("{}{relatif}", racine.prefixe()));
            }
        }
    }
    let trop = fichiers.len() > MAX_ANNONCES;
    let message = (!fichiers.is_empty() || git).then(|| ServerMsg::Code {
        fichiers: (!trop).then(|| fichiers.into_iter().collect()),
        versions: false,
        git,
        propositions: false,
        copies: false,
        reserves: false,
    });
    (message, regler)
}

impl Code {
    /// Une carte Code existe, ou plus aucune : la surveillance suit.
    pub(crate) fn carte(self: &Arc<Self>, existe: bool) {
        if self.carte.swap(existe, Ordering::AcqRel) != existe {
            self.regler_en_fond();
        }
    }

    fn a_une_carte(&self) -> bool {
        self.carte.load(Ordering::Acquire)
    }

    /// L'index des connaissances suit le disque, ou ne le suit plus. Une seule
    /// surveillance sert à tous.
    pub(crate) fn suivre(self: &Arc<Self>, suivi: Option<super::Suivi>) {
        let change = {
            let mut ici = verrou(&self.suivi);
            let change = ici.is_some() != suivi.is_some();
            *ici = suivi;
            change
        };
        if change {
            self.regler_en_fond();
        }
    }

    /// Les réglages ont changé. Chaque projet ouvert l'apprend : seul celui
    /// dont les dossiers ne sont plus les mêmes relit les siens.
    pub(crate) fn reglages_changes(self: &Arc<Self>) {
        if self.dossiers_changes() {
            self.regler_en_fond();
        }
    }

    fn dossiers_changes(&self) -> bool {
        let ici = self.reglages().ok().map(|r| dossiers(&r.racines));
        *verrou(&self.surveilles) != ici
    }

    fn regler_en_fond(self: &Arc<Self>) {
        let code = Arc::clone(self);
        if let Ok(h) = tokio::runtime::Handle::try_current() {
            h.spawn_blocking(move || {
                code.regler();
                code.premiere_mesure();
            });
        }
    }

    /// Avec une carte Code, les dossiers se mesurent dès maintenant : le
    /// premier enregistrement n'aura pas à l'attendre.
    fn premiere_mesure(&self) {
        if self.a_une_carte()
            && let Ok(r) = self.reglages_pour_ecrire()
        {
            super::tours::dire(self.en_lot(|h| self.assurer(h, &r)));
        }
    }

    fn regler(self: &Arc<Self>) {
        let mut veille = verrou(&self.veille);
        let suivi = verrou(&self.suivi).clone();
        if (!self.a_une_carte() && suivi.is_none()) || self.est_ferme() {
            *veille = None;
            *verrou(&self.surveilles) = None;
            return;
        }
        let Ok(r) = self.reglages() else { return };
        *verrou(&self.surveilles) = Some(dossiers(&r.racines));
        let neuve = veille.is_none();
        if neuve {
            let code = Arc::downgrade(self);
            match Commune::demarrer(CALME, ATTENTE_MAX, move |lot| {
                if let Some(code) = code.upgrade() {
                    code.disque_change(&lot);
                }
            }) {
                Ok(s) => *veille = Some(s),
                Err(e) => tracing::warn!("surveillance du code impossible : {e}"),
            }
        }
        if let Some(s) = veille.as_ref() {
            s.regler(&cibles(&r.racines, MAX_DOSSIERS));
        }
        // Ce qui a changé avant que la surveillance commence.
        if let Some(suivi) = suivi.filter(|_| neuve) {
            suivi(None);
        }
    }

    fn disque_change(self: &Arc<Self>, lot: &[PathBuf]) {
        let Ok(r) = self.reglages() else { return };
        let (message, regler) = lire_lot(&r.racines, lot);
        if let Some(m) = message.as_ref().filter(|_| self.a_une_carte()) {
            (self.annonce)(m);
        }
        if regler {
            self.regler();
        }
        let suivi = verrou(&self.suivi).clone();
        if let (Some(suivi), Some(ServerMsg::Code { fichiers, .. })) = (suivi, message)
            && (regler || fichiers.as_ref().is_none_or(|f| !f.is_empty()))
        {
            suivi(fichiers.filter(|_| !regler));
        }
    }
}

#[cfg(test)]
mod tests;
