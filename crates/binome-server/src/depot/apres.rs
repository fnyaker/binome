//! Les flux « après un commit » (voir `docs/flux.md`, § 4). Un commit fait
//! dans Binome les lance de lui-même. Un commit fait ailleurs (un terminal, un
//! agent) se lit dans le journal que Git tient de `HEAD` : un fichier de texte,
//! lu sans lancer Git, et dont Binome ne garde que des empreintes.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use binome_flux::declencheurs::Declencheur;
use binome_langue::tr;
use serde_json::{Value, json};

use super::lancer::{Commande, Git};
use super::relecture::{DIFF_MAX, couper};
use super::{Room, adresse, commit, lecture, reussie};
use crate::chat::Instance;
use crate::surveillance::Cible;

/// La fin du journal de `HEAD` qui est lue : quelques centaines de lignes.
const FIN: u64 = 65_536;

/// Un déplacement de `HEAD`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Mouvement {
    /// Le commit où il mène.
    id: String,
    /// Un nouveau commit ; sinon, un autre geste (changer de branche, tirer…).
    commit: bool,
}

/// Ce que Binome sait du dépôt tant qu'un flux attend les commits.
#[derive(Debug, Default)]
pub(super) struct Suivi {
    /// Où menait le dernier mouvement vu ; absent : il n'y en avait aucun.
    dernier: Option<String>,
}

/// Une ligne du journal de `HEAD` : « avant après auteur date⇥geste ».
fn mouvement(ligne: &str) -> Option<Mouvement> {
    let (tete, geste) = ligne.split_once('\t')?;
    let id = tete.split(' ').nth(1)?;
    let mot = geste.split([':', ' ']).next().unwrap_or_default();
    adresse::empreinte_lisible(id).then(|| Mouvement {
        id: id.to_string(),
        commit: ["commit", "cherry-pick", "revert"].contains(&mot),
    })
}

/// Un vrai dossier, jamais un lien : un agent écrit dans `.git`.
fn vrai_dossier(p: &Path) -> bool {
    p.symlink_metadata().is_ok_and(|m| m.is_dir())
}

/// Ni lien suivi, ni tube qui ferait attendre.
#[mutants::skip] // les deux drapeaux n'ont aucun bit commun : `^` donne le même nombre que `|`
fn sans_piege() -> libc::c_int {
    libc::O_NOFOLLOW | libc::O_NONBLOCK
}

/// Les derniers déplacements de `HEAD`, du plus ancien au plus récent. Rien si
/// le dépôt n'a pas de journal, ou si `.git` n'est pas un dossier.
fn mouvements(travail: &Path) -> Vec<Mouvement> {
    let dossier = travail.join(".git/logs");
    if !vrai_dossier(&travail.join(".git")) || !vrai_dossier(&dossier) {
        return Vec::new();
    }
    let lire = || -> std::io::Result<Vec<u8>> {
        let mut f = File::options()
            .read(true)
            .custom_flags(sans_piege())
            .open(dossier.join("HEAD"))?;
        let meta = f.metadata()?;
        let mut octets = Vec::new();
        if meta.is_file() {
            f.seek(SeekFrom::Start(meta.len().saturating_sub(FIN)))?;
            f.take(FIN).read_to_end(&mut octets)?;
        }
        Ok(octets)
    };
    let octets = lire().unwrap_or_default();
    // La première ligne peut être coupée : elle ne se lit alors pas.
    String::from_utf8_lossy(&octets)
        .lines()
        .filter_map(mouvement)
        .collect()
}

/// Le dernier commit fait depuis le mouvement `vu`.
fn nouveau<'a>(tous: &'a [Mouvement], vu: Option<&str>) -> Option<&'a str> {
    let depuis = match vu {
        None => 0,
        Some(vu) => match tous.iter().rposition(|m| m.id == vu) {
            Some(i) => i + 1,
            // Le journal a été réécrit : seule sa fin est sûrement neuve.
            None => tous.len().saturating_sub(1),
        },
    };
    let neufs = tous[depuis..].iter().rev();
    neufs.into_iter().find(|m| m.commit).map(|m| m.id.as_str())
}

/// Ce que les flux reçoivent d'un commit.
async fn donnees(git: &Git, id: &str, agent: &str) -> Result<Value, String> {
    let montrer = |options: &[&str]| -> Result<Commande, String> {
        let base = [
            "log",
            "-1",
            "--no-show-signature",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--diff-merges=first-parent",
            "--no-color",
            "--encoding=UTF-8",
        ];
        let fin = [commit(id)?, "--"];
        Ok(Commande::nouvelle(base.iter().chain(options).chain(&fin)))
    };
    let suite = [
        montrer(&["--format=%h%x00%an%x00%s%x00%B"])?,
        super::fichiers_de(id)?,
        Commande::nouvelle(["symbolic-ref", "--short", "-q", "HEAD"]).facultative(),
        montrer(&["--format=", "--patch"])?,
    ];
    let mut sorties = git.suite(&suite).await?;
    let diff = if sorties.len() == suite.len() {
        sorties.pop().unwrap_or_default()
    } else {
        return Err(reussie(sorties).err().unwrap_or_default());
    };
    let tete = sorties[0].texte();
    let mut champs = tete.splitn(4, '\0');
    let mut champ = || champs.next().unwrap_or_default().trim().to_string();
    let (court, auteur, titre, message) = (champ(), champ(), champ(), champ());
    let fichiers: Vec<String> = lecture::changements(&sorties[1].sortie)
        .into_iter()
        .map(|c| c.chemin)
        .collect();
    Ok(json!({
        "agent": agent,
        "auteur": auteur,
        "commit": court,
        "titre": titre,
        "message": message,
        "branche": sorties[2].texte().trim(),
        "fichiers": fichiers,
        "diff": couper(&diff.texte(), DIFF_MAX),
    }))
}

impl Room {
    /// Ce qu'il faut surveiller pour voir les commits faits ailleurs. Ceux
    /// d'avant ne comptent pas : le suivi part d'ici.
    pub(crate) fn guetter_commits(&self, voulu: bool) -> Vec<Cible> {
        let racines = self.racines_recettes().ok().filter(|_| voulu);
        let mut suivi = self.depot.suivi.lock().unwrap();
        let Some(racines) = racines else {
            *suivi = None;
            return Vec::new();
        };
        let travail = racines.travail();
        suivi.get_or_insert_with(|| Suivi {
            dernier: mouvements(travail).pop().map(|m| m.id),
        });
        // Le dépôt, ou son journal, peut naître après.
        let git = travail.join(".git");
        [travail.to_path_buf(), git.clone(), git.join("logs")]
            .into_iter()
            .take_while(|d| vrai_dossier(d))
            .map(|d| (d, false))
            .collect()
    }

    /// Des fichiers ont changé : parmi eux, le journal du dépôt ?
    pub(crate) fn commits_d_ailleurs(&self, lot: &[PathBuf]) {
        let Ok(racines) = self.racines_recettes() else {
            return;
        };
        let git = racines.travail().join(".git");
        if !lot.iter().any(|c| c.starts_with(&git)) {
            return;
        }
        let Some(room) = self.me.upgrade() else {
            return;
        };
        tokio::spawn(async move {
            // Un commit de Binome en cours dira lui-même qu'il est fait.
            let _tour = room.depot.verrou.lock().await;
            if let Some(id) = room.commit_neuf(racines.travail()) {
                room.lancer_apres(&id, None);
            }
        });
    }

    /// Le dernier commit que Binome n'a pas encore vu.
    fn commit_neuf(&self, travail: &Path) -> Option<String> {
        let mut suivi = self.depot.suivi.lock().unwrap();
        let suivi = suivi.as_mut()?;
        let tous = mouvements(travail);
        let id = nouveau(&tous, suivi.dernier.as_deref()).map(String::from);
        suivi.dernier = tous.last().map(|m| m.id.clone());
        id
    }

    /// Un commit vient d'être fait dans Binome, par l'humain ou par `agent`.
    pub(super) fn apres_commit(&self, id: &str, agent: Option<&Instance>) {
        if let Some(suivi) = self.depot.suivi.lock().unwrap().as_mut() {
            suivi.dernier = Some(id.to_string());
        }
        // Celui d'un agent au service d'un flux ne lance rien.
        if !agent.is_some_and(|a| self.d_un_flux(a)) {
            self.lancer_apres(id, Some(agent));
        }
    }

    /// Lance les flux qui attendent les commits. `de` absent : le commit a été
    /// fait ailleurs, peut-être par un flux qui travaille encore.
    fn lancer_apres(&self, id: &str, de: Option<Option<&Instance>>) {
        let flux: Vec<String> = self
            .flux_en_attente(|d| matches!(d, Declencheur::ApresCommit {}))
            .into_iter()
            .filter(|f| de.is_some() || !self.flux_a_l_oeuvre(f))
            .collect();
        let Some(room) = self.me.upgrade().filter(|_| !flux.is_empty()) else {
            return;
        };
        let agent = de.flatten().map(|a| self.chat().agent_name(a));
        let id = id.to_string();
        tokio::spawn(async move {
            let lu = async {
                let git = room.git_du_depot().await?;
                donnees(&git, &id, &agent.unwrap_or_default()).await
            };
            match lu.await {
                Ok(d) => {
                    let titre = d["titre"].as_str().unwrap_or_default().to_string();
                    for f in flux {
                        room.declencher(&f, "apres_commit", &titre, d.clone());
                    }
                }
                Err(e) => room.chat().say_system(&tr!(
                    "Les flux « après un commit » ne sont pas partis : {e}"
                )),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const C: &str = "cccccccccccccccccccccccccccccccccccccccc";

    fn ligne(vers: &str, geste: &str) -> String {
        format!("{A} {vers} Ada L. <ada@x> 1700000000 +0100\t{geste}\n")
    }

    #[test]
    fn only_a_new_commit_is_one() {
        let lu = |geste: &str| mouvement(&ligne(B, geste)).unwrap().commit;
        for oui in [
            "commit: a",
            "commit (initial): a",
            "commit (amend): a",
            "cherry-pick: a",
            "revert: a",
        ] {
            assert!(lu(oui), "{oui}");
        }
        for non in [
            "checkout: moving from a to b",
            "pull: Fast-forward",
            "merge b: Fast-forward",
            "rebase (finish): x",
            "reset: moving to x",
            "committed",
            "",
        ] {
            assert!(!lu(non), "{non}");
        }
        assert_eq!(mouvement(&ligne(B, "commit: a")).unwrap().id, B);
        for casse in ["", "aa", "a\tcommit: x", "a ../../etc x\tcommit: x"] {
            assert_eq!(mouvement(casse), None, "{casse}");
        }
    }

    #[test]
    fn only_what_comes_after_the_last_known_move_is_new() {
        let m = |id: &str, commit| Mouvement {
            id: id.into(),
            commit,
        };
        let tous = [m(A, true), m(B, true), m(A, false), m(C, true)];
        assert_eq!(nouveau(&tous, None), Some(C));
        assert_eq!(nouveau(&tous, Some(A)), Some(C));
        assert_eq!(nouveau(&tous, Some(C)), None);
        assert_eq!(nouveau(&tous[..3], Some(B)), None, "un retour en arrière");
        assert_eq!(nouveau(&tous[..3], None), Some(B));
        // Le connu n'y est plus : seule la fin compte.
        assert_eq!(nouveau(&tous[..3], Some(C)), None);
        assert_eq!(nouveau(&tous[1..], Some("ddddd")), Some(C));
        assert_eq!(nouveau(&[], Some(C)), None);
    }

    #[test]
    fn the_log_is_read_from_its_end_and_never_through_a_link() {
        let d = tempfile::tempdir().unwrap();
        let logs = d.path().join(".git/logs");
        assert_eq!(mouvements(d.path()), []);
        std::fs::create_dir_all(&logs).unwrap();
        assert_eq!(mouvements(d.path()), []);
        let long = ligne(B, "commit: b").repeat(2000) + &ligne(C, "commit: c");
        std::fs::write(logs.join("HEAD"), &long).unwrap();
        let lus = mouvements(d.path());
        assert!(lus.len() > 100 && lus.len() < 2000, "{}", lus.len());
        assert_eq!(lus.last().unwrap().id, C);
        // Un fichier, un dossier : un lien ne mène nulle part.
        std::fs::rename(logs.join("HEAD"), d.path().join("vrai")).unwrap();
        std::os::unix::fs::symlink(d.path().join("vrai"), logs.join("HEAD")).unwrap();
        assert_eq!(mouvements(d.path()), []);
        std::fs::remove_file(logs.join("HEAD")).unwrap();
        // Un tube où personne n'écrit ne fait pas attendre.
        let fait = std::process::Command::new("mkfifo")
            .arg(logs.join("HEAD"))
            .status();
        assert!(fait.unwrap().success());
        let (tx, rx) = std::sync::mpsc::channel();
        let travail = d.path().to_path_buf();
        std::thread::spawn(move || tx.send(mouvements(&travail)));
        let lus = rx.recv_timeout(std::time::Duration::from_secs(10));
        assert_eq!(lus.expect("la lecture attend"), []);
        std::fs::remove_file(logs.join("HEAD")).unwrap();
        std::fs::rename(d.path().join("vrai"), logs.join("HEAD")).unwrap();
        assert!(!mouvements(d.path()).is_empty());
        std::fs::rename(&logs, d.path().join("ailleurs")).unwrap();
        std::os::unix::fs::symlink(d.path().join("ailleurs"), &logs).unwrap();
        assert_eq!(mouvements(d.path()), []);
    }
}
