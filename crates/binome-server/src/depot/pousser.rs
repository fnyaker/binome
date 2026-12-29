//! Pousser (voir `docs/code.md`, § 4). Les accès de l'humain sont sur le PC, et
//! le dépôt du projet est écrit par les agents : les deux ne se rencontrent
//! jamais. Les commits sortent en un paquet (`git bundle`), entrent dans un
//! dépôt nu à Binome, sans rien de la configuration du projet, et partent
//! de là.

use std::path::{Path, PathBuf};
use std::time::Duration;

use binome_langue::{dire, texte, tr};

use super::lancer::{
    Commande, DELAI, DELAI_ENVOI, Git, Pc, SORTIE_MAX, Sortie, dernieres, executer,
};
use super::{Room, adresse, annoncer_git, dossier_nu, lire, reussie};

/// Où Binome accepte de pousser.
pub(crate) struct Regle {
    pub(super) admise: fn(&str) -> bool,
    /// Les seuls transports que Git peut prendre (`GIT_ALLOW_PROTOCOL`), même
    /// si une adresse en cache une autre.
    pub(super) protocoles: &'static str,
}

/// La règle de Binome ; les tests poussent dans un dépôt local avec la leur.
pub(crate) const REGLE: Regle = Regle {
    admise: adresse::admise,
    protocoles: "https:ssh",
};

pub(super) const SANS_ADRESSE: &str = texte!(
    "Ce dépôt ne sait pas encore où pousser : donne l'adresse (https://… ou git@hôte:chemin) d'un dépôt vide, créé chez GitHub, GitLab…"
);

/// Des commits à pousser : ce que l'humain approuve, et rien d'autre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Envoi {
    pub(super) branche: String,
    /// Le commit qui part.
    pub(super) id: String,
    pub(super) distant: String,
    adresse: String,
    /// Donnée par l'humain : à écrire dans le dépôt du projet.
    nouvelle: bool,
    /// Le distant a déjà tout.
    pub(super) a_jour: bool,
    pub(super) avance: usize,
    /// Les plus récents : empreinte et titre.
    pub(super) commits: Vec<(String, String)>,
}

impl Envoi {
    /// L'adresse, telle qu'elle se montre.
    pub(super) fn vers(&self) -> String {
        adresse::sans_secret(&self.adresse)
    }
}

/// `git config --global` : les clés qui suivent `motif`. Lu hors de tout dépôt.
pub(super) async fn config_globale(pc: &Pc, motif: &str) -> Vec<(String, String)> {
    let mut c = pc.commande(Path::new("/"));
    c.args([
        "config",
        "--global",
        "--includes",
        "-z",
        "--get-regexp",
        motif,
    ]);
    match executer(c, &[], None, SORTIE_MAX, DELAI).await {
        // Un Git qui échoue, ou qui ne trouve rien, n'écrit rien ici.
        Ok(s) => super::lecture::config(&s.sortie),
        Err(_) => Vec::new(),
    }
}

/// La commande SSH de l'humain, qui n'attend jamais une réponse au clavier.
/// `None` : il a son propre programme (`GIT_SSH`), laissé tel quel.
fn commande_ssh(env: Option<String>, config: Option<String>, programme: bool) -> Option<String> {
    let base = env.or(config);
    if base.is_none() && programme {
        return None;
    }
    Some(format!(
        "{} -oBatchMode=yes",
        base.as_deref().unwrap_or("ssh")
    ))
}

/// Ce qu'il faut à Git pour joindre un distant avec les accès de l'humain.
pub(super) async fn acces(pc: &Pc, regle: &Regle) -> Vec<(&'static str, String)> {
    let ssh = commande_ssh(
        std::env::var("GIT_SSH_COMMAND").ok(),
        config_globale(pc, r"^core\.sshcommand$")
            .await
            .pop()
            .map(|(_, v)| v),
        std::env::var_os("GIT_SSH").is_some(),
    );
    let mut env = vec![("GIT_ALLOW_PROTOCOL", regle.protocoles.to_string())];
    env.extend(ssh.map(|s| ("GIT_SSH_COMMAND", s)));
    env
}

/// Un dépôt nu de Binome.
pub(super) struct Nu<'a> {
    pc: &'a Pc,
    pub(super) chemin: PathBuf,
}

impl Nu<'_> {
    pub(super) async fn git(
        &self,
        args: &[&str],
        env: &[(&str, &str)],
        delai: Duration,
    ) -> Result<Sortie, String> {
        let mut c = self.commande(args);
        c.envs(env.iter().copied());
        executer(c, &[], None, SORTIE_MAX, delai).await
    }

    fn commande(&self, args: &[&str]) -> tokio::process::Command {
        let mut c = self.pc.commande(&self.chemin);
        c.env("GIT_DIR", &self.chemin).args(args);
        c
    }

    /// La sortie de `args` écrite dans `vers`.
    pub(super) async fn vers_fichier(
        &self,
        args: &[&str],
        entree: &[u8],
        vers: std::fs::File,
    ) -> Result<Sortie, String> {
        executer(self.commande(args), entree, Some(vers), 0, DELAI_ENVOI).await
    }

    async fn a_le_commit(&self, id: &str) -> Result<bool, String> {
        let objet = format!("{id}^{{commit}}");
        let s = self.git(&["cat-file", "-e", &objet], &[], DELAI).await?;
        Ok(s.bonne())
    }
}

/// Un distant injoignable, ou qui refuse ce PC : quoi faire. `geste` : ce que
/// Binome y faisait.
pub(super) fn acces_rate(dit: &str, geste: &str) -> Option<String> {
    let contient = |motifs: &[&str]| motifs.iter().any(|m| dit.contains(m));
    if contient(&["Host key verification failed"]) {
        return Some(tr!("Ce PC ne connaît pas encore ce serveur SSH : connecte-toi une fois avec ssh dans un terminal pour l'accepter.").into());
    }
    if contient(&[
        "Could not resolve host",
        "Failed to connect",
        "Connection refused",
        "Connection timed out",
        "Network is unreachable",
        "No route to host",
        "Temporary failure in name resolution",
    ]) {
        return Some(
            tr!("Le serveur ne répond pas : vérifie la connexion à Internet et l'adresse.").into(),
        );
    }
    if contient(&[
        "terminal prompts disabled",
        "could not read Username",
        "could not read Password",
        "Authentication failed",
        "Permission denied",
        "Permission to ",
        "returned error: 403",
        "epository not found",
        "Could not read from remote repository",
    ]) {
        return Some(tr!(
            "Accès refusé : ce PC n'a pas le droit de {geste} cette adresse, ou le dépôt n'existe pas. Vérifie l'adresse, puis connecte Git (gh auth login, ou une clé SSH) dans un terminal."
        ));
    }
    None
}

/// Pourquoi l'envoi a échoué, et quoi faire.
fn expliquer_envoi(dit: &str, branche: &str) -> String {
    let contient = |motifs: &[&str]| motifs.iter().any(|m| dit.contains(m));
    if contient(&["[rejected]", "non-fast-forward", "fetch first"]) {
        return tr!(
            "Le distant a des commits que « {branche} » n'a pas ici : récupère-les d'abord (« Récupérer », juste au-dessus, ou l'outil recuperer), puis pousse de nouveau. Binome ne force jamais."
        );
    }
    if contient(&["[remote rejected]", "pre-receive hook declined"]) {
        return tr!("Le distant a refusé ces commits : {}", dernieres(dit));
    }
    acces_rate(dit, tr!("pousser à"))
        .unwrap_or_else(|| tr!("Git n'a pas pu pousser : {}", dernieres(dit)))
}

/// Une adresse vient du dépôt, où un agent écrit : elle est vérifiée avant de
/// servir.
pub(super) fn admettre(regle: &Regle, adresse: &str, geste: &str) -> Result<(), String> {
    if (regle.admise)(adresse) {
        return Ok(());
    }
    Err(tr!(
        "Binome {geste} « {} » : seules les adresses https://, ssh:// et utilisateur@hôte:chemin sont admises.",
        adresse::sans_secret(adresse)
    ))
}

impl Room {
    /// Ce qui partirait, et où. `voulue` : l'adresse que l'humain vient de
    /// donner.
    pub(super) async fn preparer_envoi(
        &self,
        regle: &Regle,
        voulue: Option<&str>,
    ) -> Result<Envoi, String> {
        self.depot_modifiable()?;
        let lu = lire(&self.git_du_depot().await?).await?;
        let branche = lu.etat.branche.ok_or(tr!(
            "Le dépôt n'est sur aucune branche : choisis-en une avant de pousser."
        ))?;
        let id = lu
            .tete
            .filter(|id| adresse::empreinte_valide(id))
            .ok_or(tr!("Aucun commit à pousser : fais d'abord un commit."))?;
        let distant = lu.etat.distant;
        // L'interface montre une adresse sans son mot de passe : la rendre
        // telle quelle n'en change pas.
        let voulue = voulue
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .filter(|v| distant.as_ref().is_none_or(|d| d.adresse != *v));
        let nouvelle = voulue.is_some();
        let adresse = voulue
            .map(String::from)
            .or(lu.adresse)
            .ok_or(dire(SANS_ADRESSE))?;
        admettre(regle, &adresse, tr!("ne pousse pas vers"))?;
        let commits = lu.etat.commits.into_iter().filter(|c| !c.pousse);
        Ok(Envoi {
            branche,
            id,
            distant: distant.map_or_else(|| "origin".into(), |d| d.nom),
            adresse,
            nouvelle,
            a_jour: lu.a_jour && !nouvelle,
            avance: lu.etat.avance,
            commits: commits.map(|c| (c.id, c.titre)).collect(),
        })
    }

    /// Pousse `envoi`, sans jamais forcer.
    pub(super) async fn envoyer(&self, regle: &Regle, envoi: &Envoi) -> Result<(), String> {
        self.depot_modifiable()?;
        let _tour = self.depot.verrou.lock().await;
        let git = self.git_du_depot().await?;
        let pc = self.chat().git_du_pc();
        let nu = self.recevoir(&git, &pc, &envoi.branche, &envoi.id).await?;
        let env = self.acces_vers(&pc, regle, &envoi.adresse).await;
        let quoi = format!("{}:refs/heads/{}", envoi.id, envoi.branche);
        let args = [
            "push",
            "--porcelain",
            "--no-follow-tags",
            "--no-recurse-submodules",
            "--",
            &envoi.adresse,
            &quoi,
        ];
        let env: Vec<_> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let s = nu.git(&args, &env, DELAI_ENVOI).await?;
        if !s.bonne() {
            let dit = adresse::sans_secret(&format!("{}\n{}", s.erreur, s.texte()));
            return Err(expliquer_envoi(&dit, &envoi.branche));
        }
        let note = noter(&git, envoi).await;
        annoncer_git(self);
        note.map_err(|e| {
            tr!("Les commits sont poussés, mais le dépôt du projet n'a pas pu le noter. {e}")
        })
    }

    /// Fait entrer le commit `id`, et son histoire, dans le dépôt nu de Binome.
    pub(super) async fn recevoir<'a>(
        &self,
        git: &Git,
        pc: &'a Pc,
        branche: &str,
        id: &str,
    ) -> Result<Nu<'a>, String> {
        let rate = |e: std::io::Error| tr!("Dépôt de Binome : {e}.");
        let format = if id.len() == 64 { "sha256" } else { "sha1" };
        let dossier = dossier_nu(self.chat().store(), &self.id);
        std::fs::create_dir_all(dossier.join(format)).map_err(rate)?;
        let dossier = dossier.canonicalize().map_err(rate)?;
        let nu = Nu {
            pc,
            chemin: dossier.join(format),
        };
        if !nu.chemin.join("HEAD").exists() {
            let format = format!("--object-format={format}");
            let init = ["init", "-q", "--bare", "--template=", "-b", "main", &format];
            reussie(vec![nu.git(&init, &[], DELAI).await?])?;
        }
        if nu.a_le_commit(id).await? {
            return Ok(nu);
        }
        // Le paquet n'a que ce qui manque ici.
        let connus = nu
            .git(
                &["for-each-ref", "--count=200", "--format=^%(objectname)"],
                &[],
                DELAI,
            )
            .await?
            .texte();
        let source = format!("refs/heads/{branche}");
        let mut args = vec!["bundle", "create", "-q", "-", "--ignore-missing", &source];
        args.extend(connus.lines());
        let paquet = tempfile::NamedTempFile::new_in(&dossier).map_err(rate)?;
        let vers = paquet.reopen().map_err(rate)?;
        let creation = git.vers_fichier(&Commande::nouvelle(args), vers).await?;
        reussie(vec![creation])?;
        let paquet = paquet.path().to_str().ok_or(tr!(
            "Le dossier des projets a un nom que Binome ne sait pas lire."
        ))?;
        // Il vient d'un conteneur où l'agent est root : il est vérifié, puis
        // chacun de ses objets l'est en entrant.
        let verifie = nu
            .git(&["bundle", "verify", "-q", paquet], &[], DELAI_ENVOI)
            .await?;
        if !verifie.bonne() {
            return Err(tr!(
                "Le paquet des commits est incomplet ou abîmé : {}",
                dernieres(&verifie.erreur)
            ));
        }
        let quoi = format!("+{source}:{source}");
        let fetch = [
            "fetch",
            "-q",
            "--no-tags",
            "--no-recurse-submodules",
            "--no-write-fetch-head",
            "--",
            paquet,
            &quoi,
        ];
        let local = [("GIT_ALLOW_PROTOCOL", "file")];
        reussie(vec![nu.git(&fetch, &local, DELAI_ENVOI).await?])?;
        let ici = nu
            .git(&["rev-parse", "--verify", &source], &[], DELAI)
            .await?;
        if ici.texte().trim() != id {
            return Err(tr!("« {branche} » a changé entre-temps : recommence."));
        }
        Ok(nu)
    }
}

/// Note l'envoi dans le dépôt du projet, comme le ferait `git push` : ce que
/// le distant a maintenant, et la branche qu'on suit.
async fn noter(git: &Git, envoi: &Envoi) -> Result<(), String> {
    let (d, b) = (&envoi.distant, &envoi.branche);
    let regler = |cle: String, valeur: &str| {
        Commande::nouvelle(["config", "--local", "--replace-all", &cle, valeur])
    };
    let mut suite = Vec::new();
    if envoi.nouvelle {
        suite.push(regler(format!("remote.{d}.url"), &envoi.adresse));
        let tout = format!("+refs/heads/*:refs/remotes/{d}/*");
        suite.push(regler(format!("remote.{d}.fetch"), &tout));
    }
    suite.push(regler(format!("branch.{b}.remote"), d));
    suite.push(regler(
        format!("branch.{b}.merge"),
        &format!("refs/heads/{b}"),
    ));
    let suivie = format!("refs/remotes/{d}/{b}");
    suite.push(Commande::nouvelle(["update-ref", &suivie, &envoi.id]));
    reussie(git.suite(&suite).await?).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_push_says_what_to_do() {
        let cas = [
            (
                "!\tabc:refs/heads/main\t[rejected] (fetch first)",
                "Le distant a des commits que « main » n'a pas ici",
            ),
            (
                "! [rejected] (non-fast-forward)",
                "Le distant a des commits",
            ),
            (
                "Host key verification failed.\nfatal: Could not read from remote repository.",
                "Ce PC ne connaît pas encore ce serveur SSH",
            ),
            (
                "ssh: Could not resolve hostname x\nfatal: Could not read from remote repository.",
                "Le serveur ne répond pas",
            ),
            (
                "fatal: unable to access 'https://x/': Failed to connect to x",
                "Le serveur ne répond pas",
            ),
            ("Connection refused", "Le serveur ne répond pas"),
            ("Connection timed out", "Le serveur ne répond pas"),
            ("Network is unreachable", "Le serveur ne répond pas"),
            ("No route to host", "Le serveur ne répond pas"),
            (
                "Temporary failure in name resolution",
                "Le serveur ne répond pas",
            ),
            (
                "! [remote rejected] (protected branch)",
                "Le distant a refusé ces commits : ! [remote rejected] (protected branch)",
            ),
            (
                "pre-receive hook declined",
                "Le distant a refusé ces commits",
            ),
            (
                "fatal: could not read Username for 'https://x': terminal prompts disabled",
                "Accès refusé",
            ),
            ("could not read Password", "Accès refusé"),
            ("could not read Username", "Accès refusé"),
            ("terminal prompts disabled", "Accès refusé"),
            (
                "fatal: Authentication failed for 'https://x'",
                "Accès refusé",
            ),
            ("git@x: Permission denied (publickey).", "Accès refusé"),
            ("remote: Permission to a/b.git denied to c.", "Accès refusé"),
            ("The requested URL returned error: 403", "Accès refusé"),
            ("remote: Repository not found.", "Accès refusé"),
            (
                "fatal: Could not read from remote repository.",
                "Accès refusé",
            ),
            (
                "fatal: autre\nchose",
                "Git n'a pas pu pousser : fatal: autre / chose",
            ),
        ];
        for (dit, attendu) in cas {
            let e = expliquer_envoi(dit, "main");
            assert!(e.starts_with(attendu), "{dit} : {e}");
        }
    }

    #[test]
    fn ssh_never_waits_for_an_answer() {
        let s = |t: &str| Some(t.to_string());
        assert_eq!(commande_ssh(None, None, false), s("ssh -oBatchMode=yes"));
        assert_eq!(
            commande_ssh(None, s("ssh -i cle"), true),
            s("ssh -i cle -oBatchMode=yes")
        );
        assert_eq!(
            commande_ssh(s("ssh -v"), s("ssh -i cle"), false),
            s("ssh -v -oBatchMode=yes")
        );
        assert_eq!(commande_ssh(None, None, true), None);
    }

    #[test]
    fn binome_pushes_by_https_or_ssh_only() {
        assert_eq!(REGLE.protocoles, "https:ssh");
        assert!((REGLE.admise)("https://hote/a"));
        assert!(!(REGLE.admise)("/tmp/a"));
    }
}
