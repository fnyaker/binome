//! Récupérer (voir `docs/code.md`, § 4) : le chemin de `pousser` à l'envers.
//! Les accès de l'humain ne servent que dans le dépôt nu de Binome ; les
//! commits passent de là au dépôt du projet en un paquet, puis la branche
//! avance en ligne droite, ou pas du tout.

use binome_langue::{dire, tr};

use super::lancer::{Commande, DELAI, DELAI_ENVOI, Git, dernieres};
use super::pousser::{Nu, SANS_ADRESSE, acces_rate, admettre};
use super::{Regle, Room, adresse, annoncer_git, expliquer, lire, reussie};

/// D'où viennent les commits : ce que l'humain approuve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Source {
    pub(super) branche: String,
    /// Le dernier commit d'ici.
    id: String,
    distant: String,
    adresse: String,
    /// La branche du distant.
    pub(super) amont: String,
    /// Le dépôt ne savait pas encore qu'il la suit.
    pub(super) a_suivre: bool,
}

impl Source {
    /// L'adresse, telle qu'elle se montre.
    pub(super) fn depuis(&self) -> String {
        adresse::sans_secret(&self.adresse)
    }

    pub(super) fn distant(&self) -> &str {
        &self.distant
    }

    /// La branche du distant, telle que Git l'appelle ici.
    pub(super) fn suivie(&self) -> String {
        format!("{}/{}", self.distant, self.amont)
    }
}

/// Où en sont les deux histoires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Ecart {
    /// Les commits que le distant n'a pas.
    pub(super) ici: usize,
    /// Ceux qu'il a en plus.
    pub(super) la: usize,
}

impl Ecart {
    pub(super) fn diverge(self) -> bool {
        self.ici > 0 && self.la > 0
    }

    /// Pourquoi rien n'a avancé.
    pub(super) fn dire(self, source: &Source) -> String {
        tr!(
            "« {} » et le distant ont chacun avancé de leur côté : {} ici, {} là-bas. Rien n'a changé dans tes fichiers.",
            source.branche,
            super::outils::commits(self.ici),
            super::outils::commits(self.la),
        )
    }
}

/// Deux nombres : `git rev-list --left-right --count`.
fn ecart(texte: &str) -> Option<Ecart> {
    let (ici, la) = texte.trim().split_once('\t')?;
    Some(Ecart {
        ici: ici.parse().ok()?,
        la: la.parse().ok()?,
    })
}

/// Pourquoi rien n'est venu du distant, et quoi faire.
fn expliquer_retrait(dit: &str, source: &Source) -> String {
    if dit.contains("couldn't find remote ref") {
        return tr!(
            "Le distant n'a pas de branche « {} » : pousse-la d'abord.",
            source.amont
        );
    }
    acces_rate(dit, tr!("lire||une adresse"))
        .unwrap_or_else(|| tr!("Git n'a pas pu récupérer : {}", dernieres(dit)))
}

/// Les fichiers que Git a refusé d'écraser : ses lignes en retrait.
fn en_danger(dit: &str) -> Option<String> {
    if !dit.contains("would be overwritten by merge") && !dit.contains("would lose untracked") {
        return None;
    }
    let noms: Vec<&str> = dit.lines().filter_map(|l| l.strip_prefix('\t')).collect();
    let reste = noms.len().saturating_sub(5);
    let mut liste = noms[..noms.len() - reste].join(", ");
    if reste > 0 {
        liste = tr!("{liste} et {reste} de plus");
    }
    Some(tr!(
        "Récupérer écraserait ce que tu n'as pas encore commité : {liste}. Rien n'a changé : fais d'abord un commit de ces fichiers, ou range-les ailleurs."
    ))
}

impl Room {
    /// D'où viendraient les commits de la branche en cours.
    pub(super) async fn preparer_retrait(&self, regle: &Regle) -> Result<Source, String> {
        self.depot_modifiable()?;
        let lu = lire(&self.git_du_depot().await?).await?;
        let branche = lu.etat.branche.ok_or(tr!(
            "Le dépôt n'est sur aucune branche : choisis-en une avant de récupérer."
        ))?;
        let id = lu
            .tete
            .filter(|id| adresse::empreinte_valide(id))
            .ok_or(tr!(
                "Ce dépôt n'a encore aucun commit : fais-en un avant de récupérer."
            ))?;
        let distant = lu.etat.distant.ok_or(dire(SANS_ADRESSE))?;
        let adresse = lu.source.ok_or(dire(SANS_ADRESSE))?;
        admettre(regle, &adresse, tr!("ne récupère pas depuis"))?;
        Ok(Source {
            amont: lu.amont.clone().unwrap_or_else(|| branche.clone()),
            a_suivre: lu.amont.is_none(),
            branche,
            id,
            distant: distant.nom,
            adresse,
        })
    }

    /// Le geste de l'humain dans la carte Code ; `regarder` : sans rien faire
    /// avancer. Rend le nombre de commits que le distant a en plus.
    pub(super) async fn retirer_a_la_main(
        &self,
        regle: &Regle,
        regarder: bool,
    ) -> Result<usize, String> {
        let source = self.preparer_retrait(regle).await?;
        let ecart = self.recuperer(regle, &source, !regarder).await?;
        if ecart.diverge() && !regarder {
            return Err(ecart.dire(&source));
        }
        Ok(ecart.la)
    }

    /// Va voir le distant ; `avancer` : fait suivre la branche, en ligne droite
    /// seulement. Rend l'écart trouvé.
    pub(super) async fn recuperer(
        &self,
        regle: &Regle,
        source: &Source,
        avancer: bool,
    ) -> Result<Ecart, String> {
        self.depot_modifiable()?;
        let _tour = self.depot.verrou.lock().await;
        let git = self.git_du_depot().await?;
        let pc = self.chat().git_du_pc();
        // Le dépôt de Binome a d'abord ce qui est ici : le réseau n'apporte que
        // le reste.
        let nu = self
            .recevoir(&git, &pc, &source.branche, &source.id)
            .await?;
        let env = self.acces_vers(&pc, regle, &source.adresse).await;
        let env: Vec<_> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let ici = format!("refs/distants/{}", source.amont);
        let quoi = format!("+refs/heads/{}:{ici}", source.amont);
        let args = [
            "fetch",
            "-q",
            "--no-tags",
            "--no-recurse-submodules",
            "--no-write-fetch-head",
            "--",
            &source.adresse,
            &quoi,
        ];
        let s = nu.git(&args, &env, DELAI_ENVOI).await?;
        if !s.bonne() {
            let dit = adresse::sans_secret(&s.erreur);
            return Err(expliquer_retrait(&dit, source));
        }
        let vu = nu.git(&["rev-parse", "--verify", &ici], &[], DELAI).await?;
        let neuf = vu.texte().trim().to_string();
        rendre(&git, &nu, source, &neuf).await?;
        let ecart = suivre(&git, source, &neuf).await;
        annoncer_git(self);
        let ecart = ecart?;
        if !avancer || ecart.la == 0 || ecart.ici > 0 {
            return Ok(ecart);
        }
        // Un fichier que `.gitignore` écarte compte aussi : Git l'écraserait
        // sans le dire.
        let fusion = Commande::nouvelle([
            "merge",
            "-q",
            "--ff-only",
            "--no-autostash",
            "--no-overwrite-ignore",
            &neuf,
        ]);
        let s = git.une(fusion).await?;
        annoncer_git(self);
        if !s.bonne() {
            let dit = format!("{}\n{}", s.erreur, s.texte());
            return Err(en_danger(&dit).unwrap_or_else(|| expliquer(&s)));
        }
        Ok(ecart)
    }
}

/// Fait passer `neuf` du dépôt de Binome à celui du projet, s'il lui manque.
async fn rendre(git: &Git, nu: &Nu<'_>, source: &Source, neuf: &str) -> Result<(), String> {
    let objet = format!("{neuf}^{{commit}}");
    let la = git.une(Commande::nouvelle(["cat-file", "-e", &objet]));
    if la.await?.bonne() {
        return Ok(());
    }
    let rate = |e: std::io::Error| tr!("Dépôt de Binome : {e}.");
    let dossier = nu.chemin.parent().unwrap_or(&nu.chemin);
    let paquet = tempfile::NamedTempFile::new_in(dossier).map_err(rate)?;
    let voulu = format!("{neuf}\n^{}\n", source.id);
    let args = ["pack-objects", "-q", "--stdout", "--revs", "--thin"];
    let vers = paquet.reopen().map_err(rate)?;
    reussie(vec![nu.vers_fichier(&args, voulu.as_bytes(), vers).await?])?;
    let entrer = Commande::nouvelle(["index-pack", "--stdin", "--fix-thin"]);
    let lu = paquet.reopen().map_err(rate)?;
    reussie(vec![git.depuis_fichier(&entrer, lu).await?]).map(|_| ())
}

/// Note dans le dépôt du projet où en est le distant, comme `git fetch`, et
/// compare les deux histoires.
async fn suivre(git: &Git, source: &Source, neuf: &str) -> Result<Ecart, String> {
    let (b, suivie) = (&source.branche, format!("refs/remotes/{}", source.suivie()));
    let mut suite = Vec::new();
    if source.a_suivre {
        for (cle, valeur) in [
            (format!("branch.{b}.remote"), source.distant.clone()),
            (
                format!("branch.{b}.merge"),
                format!("refs/heads/{}", source.amont),
            ),
        ] {
            let args = ["config", "--local", "--replace-all", &cle, &valeur];
            suite.push(Commande::nouvelle(args));
        }
    }
    suite.extend([
        Commande::nouvelle(["update-ref", &suivie, neuf]),
        Commande::nouvelle(["symbolic-ref", "-q", "HEAD"]),
        Commande::nouvelle([
            "rev-list",
            "--left-right",
            "--count",
            &format!("HEAD...{neuf}"),
            "--",
        ]),
    ]);
    let sorties = reussie(git.suite(&suite).await?)?;
    let [.., tete, compte] = &sorties[..] else {
        return Err(tr!("Réponse de Git incomplète.").into());
    };
    if tete.texte().trim() != format!("refs/heads/{b}") {
        return Err(tr!(
            "Le dépôt n'est plus sur « {b} » : récupère de nouveau."
        ));
    }
    ecart(&compte.texte()).ok_or_else(|| tr!("Réponse de Git incomplète.").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source() -> Source {
        Source {
            branche: "main".into(),
            id: "a".repeat(40),
            distant: "origin".into(),
            adresse: "https://nom:jeton@hote/a".into(),
            amont: "tronc".into(),
            a_suivre: false,
        }
    }

    #[test]
    fn a_gap_is_read_and_said() {
        let e = |ici, la| Ecart { ici, la };
        assert_eq!(ecart("2\t1\n"), Some(e(2, 1)));
        for faux in ["", "2", "2 1", "a\t1", "1\tb"] {
            assert_eq!(ecart(faux), None, "{faux}");
        }
        assert!(e(1, 1).diverge());
        assert!(!e(1, 0).diverge() && !e(0, 1).diverge());
        let s = source();
        assert_eq!(
            e(2, 1).dire(&s),
            "« main » et le distant ont chacun avancé de leur côté : 2 commits ici, 1 commit là-bas. Rien n'a changé dans tes fichiers."
        );
        assert_eq!(
            (&*s.depuis(), &*s.suivie()),
            ("https://***@hote/a", "origin/tronc")
        );
    }

    #[test]
    fn a_failed_pull_says_what_to_do() {
        for (dit, attendu) in [
            (
                "fatal: couldn't find remote ref refs/heads/tronc",
                "Le distant n'a pas de branche « tronc » : pousse-la d'abord.",
            ),
            ("Connection refused", "Le serveur ne répond pas"),
            (
                "fatal: Authentication failed for 'https://x'",
                "Accès refusé : ce PC n'a pas le droit de lire cette adresse",
            ),
            (
                "fatal: autre\nchose",
                "Git n'a pas pu récupérer : fatal: autre / chose",
            ),
        ] {
            let e = expliquer_retrait(dit, &source());
            assert!(e.starts_with(attendu), "{dit} : {e}");
        }
    }

    #[test]
    fn files_in_danger_are_named_up_to_five() {
        let dit = |n: usize| {
            let noms: String = (1..=n).map(|i| format!("\tf{i}\n")).collect();
            format!(
                "error: Your local changes to the following files would be overwritten by merge:\n{noms}Please commit\n"
            )
        };
        assert_eq!(en_danger("error: autre\n\tf"), None);
        let un = en_danger(&dit(1)).unwrap();
        assert!(un.contains("commité : f1. Rien n'a changé"), "{un}");
        assert!(
            en_danger(&dit(5))
                .unwrap()
                .contains(": f1, f2, f3, f4, f5.")
        );
        let sept = en_danger(&dit(7)).unwrap();
        assert!(
            sept.contains(": f1, f2, f3, f4, f5 et 2 de plus."),
            "{sept}"
        );
        let dossier =
            "error: Updating the following directories would lose untracked files in them:\n\td\n";
        assert!(en_danger(dossier).unwrap().contains(" d."));
    }
}
