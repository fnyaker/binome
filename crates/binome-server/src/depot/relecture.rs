//! Les flux « avant l'envoi » jugent ce qui va partir (voir `docs/flux.md`,
//! § 4), avant que l'humain ne l'approuve.

use binome_flux::declencheurs::Declencheur;
use binome_langue::tr;
use serde_json::{Value, json};

use super::lancer::{Commande, Git};
use super::pousser::Envoi;
use super::{Room, reussie};

/// Au plus tant de caractères de différences données aux flux.
pub(super) const DIFF_MAX: usize = 60_000;

/// `git log` des commits d'ici que le distant n'a pas, sans rien lancer de ce
/// que le dépôt déclare.
fn journal(id: &str, options: &[&str]) -> Commande {
    let base = [
        "log",
        "--no-show-signature",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
        "--diff-merges=first-parent",
        "--no-color",
    ];
    let fin = [id, "--not", "--remotes", "--"];
    Commande::nouvelle(base.iter().chain(options).chain(&fin))
}

/// Les `max` premiers caractères, et la mention de la coupure.
pub(super) fn couper(texte: &str, max: usize) -> String {
    match texte.char_indices().nth(max) {
        Some((i, _)) => tr!("{}\n… (la suite est coupée)", &texte[..i]),
        None => texte.to_string(),
    }
}

/// Ce que les flux reçoivent d'un envoi.
async fn donnees(git: &Git, envoi: &Envoi) -> Result<Value, String> {
    let suite = [
        journal(&envoi.id, &["--format=", "--name-only", "-z"]),
        journal(&envoi.id, &["--reverse", "--format=%h %s", "--patch"]),
    ];
    let mut sorties = git.suite(&suite).await?;
    let diff = sorties.pop().unwrap_or_default();
    let noms = reussie(sorties)?.pop().unwrap_or_default();
    let noms = noms.texte();
    let fichiers: std::collections::BTreeSet<&str> = noms
        .split('\0')
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .collect();
    let commits: Vec<String> = envoi
        .commits
        .iter()
        .map(|(id, titre)| format!("{id} {titre}"))
        .collect();
    Ok(json!({
        "depot": ".",
        "distant": envoi.distant,
        "branche": envoi.branche,
        "commits": commits,
        "fichiers": fichiers,
        "diff": couper(&diff.texte(), DIFF_MAX),
    }))
}

impl Room {
    /// Un flux en service relit-il les envois ?
    pub(super) fn envoi_relu(&self) -> bool {
        self.flux_attend(|d| matches!(d, Declencheur::AvantPush {}))
    }

    /// Fait juger `envoi` par les flux ; `Err` : pourquoi il ne part pas.
    /// `agent` absent : c'est l'humain qui pousse.
    pub(super) async fn relire_envoi(
        &self,
        agent: Option<&str>,
        envoi: &Envoi,
    ) -> Result<(), String> {
        if !self.envoi_relu() {
            return Ok(());
        }
        let donnees = donnees(&self.git_du_depot().await?, envoi).await?;
        self.avant_push(agent, donnees).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_diff_is_cut_and_says_so() {
        assert_eq!(couper("été", 3), "été");
        assert_eq!(couper("étés", 3), "été\n… (la suite est coupée)");
    }
}
