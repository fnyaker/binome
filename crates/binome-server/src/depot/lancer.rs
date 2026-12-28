//! Lancer Git (voir `docs/code.md`, § 4). Un agent écrit dans `.git` : la
//! configuration et les crochets d'un dépôt lancent des programmes. Quand les
//! agents sont en conteneur, Git ne tourne donc dans le dossier du projet que
//! dans un conteneur sans réseau ; sur le PC, Binome ne lance Git que dans un
//! dossier à lui. Partout : des arguments en liste, aucune invite, un délai.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use base64::Engine as _;
use binome_agents::container::{self, Runtime};
use binome_agents::detect;
use binome_langue::tr;
use serde::Deserialize;
use serde_json::json;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

/// La suite de commandes, lancée par Node dans le conteneur.
const LOT: &str = include_str!("lot.js");

/// Une commande qui lit ou qui écrit dans le dossier (crochets compris).
pub(super) const DELAI: Duration = Duration::from_secs(120);
/// Un envoi vers le distant.
pub(super) const DELAI_ENVOI: Duration = Duration::from_secs(600);
/// La sortie d'une commande se lit jusqu'à 16 Mio.
pub(super) const SORTIE_MAX: usize = 16_777_216;
/// Et ce qu'elle dit de ses erreurs, jusqu'à 64 Kio.
const ERREUR_MAX: usize = 65_536;

/// Ce qui vaut pour chaque commande : ni page, ni couleurs, ni ramasse-miettes
/// en arrière-plan ; un chemin est un chemin, jamais un motif ; le guetteur
/// de fichiers d'un dépôt (un programme) ne sert à rien ici.
const COMMUNS: [&str; 13] = [
    "--no-pager",
    "--no-optional-locks",
    "--literal-pathspecs",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.quotePath=false",
    "-c",
    "color.ui=false",
    "-c",
    "gc.auto=0",
    "-c",
    "maintenance.auto=false",
];

/// Aucune invite, et des messages en anglais, que Binome sait traduire.
const ENV: [(&str, &str); 4] = [
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GIT_ASKPASS", ""),
    ("LC_ALL", "C.UTF-8"),
    ("LANGUAGE", ""),
];

/// Ce qui, hérité du moteur, enverrait Git dans un autre dépôt.
const ENV_RETIRE: [&str; 11] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
    "GIT_CONFIG",
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_PARAMETERS",
];

/// Une commande Git : ses arguments, et ce qu'elle lit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Commande {
    args: Vec<String>,
    entree: Vec<u8>,
    /// Son échec n'arrête pas la suite.
    facultative: bool,
}

impl Commande {
    pub(super) fn nouvelle<A: AsRef<str>>(args: impl IntoIterator<Item = A>) -> Self {
        Self {
            args: args.into_iter().map(|a| a.as_ref().to_string()).collect(),
            ..Self::default()
        }
    }

    pub(super) fn facultative(mut self) -> Self {
        self.facultative = true;
        self
    }

    pub(super) fn entree(mut self, octets: Vec<u8>) -> Self {
        self.entree = octets;
        self
    }
}

/// Ce qu'une commande a rendu.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Sortie {
    pub(crate) code: i32,
    pub(crate) sortie: Vec<u8>,
    /// La sortie dépassait sa borne ([`SORTIE_MAX`] pour Git).
    pub(crate) coupee: bool,
    pub(crate) erreur: String,
}

impl Sortie {
    pub(crate) fn bonne(&self) -> bool {
        self.code == 0 && !self.coupee
    }

    pub(super) fn texte(&self) -> String {
        String::from_utf8_lossy(&self.sortie).into_owned()
    }
}

/// Le conteneur où Git tourne.
#[derive(Debug, Clone)]
pub(crate) struct Conteneur {
    pub(crate) moteur: Runtime,
    pub(crate) image: String,
    pub(crate) projet: String,
    /// Le `/root` des recettes, pour les crochets du projet.
    pub(crate) home: PathBuf,
    pub(crate) cpus: Option<String>,
    pub(crate) memory: Option<String>,
}

/// Git dans le dossier de travail d'un projet.
#[derive(Debug, Clone)]
pub(crate) struct Git {
    pub(crate) travail: PathBuf,
    pub(crate) pc: Pc,
    /// `None` : sur le PC.
    pub(crate) conteneur: Option<Conteneur>,
    /// Variables de plus (l'auteur d'un commit).
    pub(super) env: Vec<(String, String)>,
}

/// Git sur le PC, avec la configuration de l'humain.
#[derive(Debug, Clone)]
pub(crate) struct Pc {
    /// Son dossier personnel.
    pub(crate) home: Option<PathBuf>,
}

impl Pc {
    /// `git` sur le PC, lancé dans `dossier`.
    pub(super) fn commande(&self, dossier: &Path) -> Command {
        let mut c = Command::new("git");
        for nom in ENV_RETIRE {
            c.env_remove(nom);
        }
        if let Some(home) = &self.home {
            c.env("HOME", home);
        }
        c.envs(ENV).current_dir(dossier).args(COMMUNS);
        c
    }
}

/// Comme [`executer_au_plus`], pour Git : trop long est une erreur.
pub(super) async fn executer(
    c: Command,
    entree: &[u8],
    vers: Option<std::fs::File>,
    max: usize,
    delai: Duration,
) -> Result<Sortie, String> {
    let fini = executer_au_plus(c, entree, vers, max, delai).await?;
    fini.ok_or_else(|| trop_long(delai))
}

fn trop_long(delai: Duration) -> String {
    tr!("Git n'a pas fini après {} s : arrêté.", delai.as_secs())
}

/// Lance `c`, lui donne `entree`, et lit ses sorties. Passé `delai`, elle est
/// arrêtée avec tout ce qu'elle a lancé (`None`). `vers` : le fichier où va
/// sa sortie.
pub(crate) async fn executer_au_plus(
    mut c: Command,
    entree: &[u8],
    vers: Option<std::fs::File>,
    max: usize,
    delai: Duration,
) -> Result<Option<Sortie>, String> {
    c.stdin(Stdio::piped())
        .stdout(vers.map_or_else(Stdio::piped, Stdio::from));
    mener(c, entree, max, delai).await
}

/// La suite d'[`executer_au_plus`] ; `entree` ne sert que si l'entrée de `c`
/// est un tube.
async fn mener(
    mut c: Command,
    entree: &[u8],
    max: usize,
    delai: Duration,
) -> Result<Option<Sortie>, String> {
    c.stderr(Stdio::piped()).process_group(0).kill_on_drop(true);
    let mut enfant = detect::spawn(&mut c)
        .await
        .map_err(|e| lancement_impossible(c.as_std().get_program(), &e))?;
    let groupe = enfant
        .id()
        .and_then(|p| i32::try_from(p).ok())
        .and_then(rustix::process::Pid::from_raw);
    let (stdin, stdout, stderr) = (
        enfant.stdin.take(),
        enfant.stdout.take(),
        enfant.stderr.take(),
    );
    let ecrire = async {
        if let Some(mut stdin) = stdin {
            // Une commande qui finit sans tout lire n'est pas une erreur ici.
            let _ = stdin.write_all(entree).await;
        }
    };
    let lire = async {
        match stdout {
            Some(s) => lire_borne(s, max).await,
            None => (Vec::new(), false),
        }
    };
    let erreurs = async {
        match stderr {
            Some(s) => lire_borne(s, ERREUR_MAX).await.0,
            None => Vec::new(),
        }
    };
    let tout = async {
        let ((), (sortie, coupee), erreur) = tokio::join!(ecrire, lire, erreurs);
        (sortie, coupee, erreur, enfant.wait().await)
    };
    match tokio::time::timeout(delai, tout).await {
        Ok((sortie, coupee, erreur, fin)) => Ok(Some(Sortie {
            code: fin.ok().and_then(|s| s.code()).unwrap_or(-1),
            sortie,
            coupee,
            erreur: String::from_utf8_lossy(&erreur).into_owned(),
        })),
        Err(_) => {
            if let Some(g) = groupe {
                // Déjà fini : rien à arrêter.
                let _ = rustix::process::kill_process_group(g, rustix::process::Signal::KILL);
            }
            Ok(None)
        }
    }
}

fn lancement_impossible(programme: &std::ffi::OsStr, e: &std::io::Error) -> String {
    if programme == "git" && e.kind() == std::io::ErrorKind::NotFound {
        return tr!("Git n'est pas installé sur ce PC.").into();
    }
    tr!("Impossible de lancer {} : {e}.", programme.display())
}

/// Les `max` premiers octets, et s'il y en avait plus ; le reste est lu et
/// oublié, pour que le programme finisse.
async fn lire_borne(mut flux: impl AsyncRead + Unpin, max: usize) -> (Vec<u8>, bool) {
    let mut octets = Vec::new();
    let _ = (&mut flux).take(max as u64).read_to_end(&mut octets).await;
    let reste = tokio::io::copy(&mut flux, &mut tokio::io::sink()).await;
    (octets, reste.is_ok_and(|n| n > 0))
}

/// Une réponse du conteneur : la longueur de ses deux sorties suit.
#[derive(Deserialize)]
struct Tete {
    code: i32,
    coupee: bool,
    sortie: usize,
    erreur: usize,
}

/// Ce que `n` commandes d'un lot rendent au plus : la sortie, l'erreur et, en
/// comptant large, l'en-tête de chacune.
fn borne_du_lot(n: usize) -> usize {
    (SORTIE_MAX + 2 * ERREUR_MAX) * n
}

/// Lit ce que rend `lot.js`. Il vient d'un conteneur où l'agent est root :
/// rien n'est supposé juste.
fn lire_lot(mut octets: &[u8]) -> Option<Vec<Sortie>> {
    let mut sorties = Vec::new();
    while !octets.is_empty() {
        let fin = octets.iter().position(|b| *b == b'\n')?;
        let tete: Tete = serde_json::from_slice(&octets[..fin]).ok()?;
        let reste = &octets[fin + 1..];
        let (sortie, reste) = reste.split_at_checked(tete.sortie)?;
        let (erreur, reste) = reste.split_at_checked(tete.erreur)?;
        sorties.push(Sortie {
            code: tete.code,
            sortie: sortie.to_vec(),
            coupee: tete.coupee,
            erreur: String::from_utf8_lossy(erreur).into_owned(),
        });
        octets = reste;
    }
    Some(sorties)
}

/// Les dernières lignes d'un texte, sur une seule.
pub(crate) fn dernieres(texte: &str) -> String {
    let lignes: Vec<&str> = texte
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    lignes[lignes.len().saturating_sub(8)..].join(" / ")
}

impl Conteneur {
    /// `<moteur> run …`, sans réseau, et ce qui retire le conteneur.
    fn programme(&self, git: &Git, programme: Vec<String>) -> (Command, Command) {
        let suffixe = binome_core::new_id();
        let nom = container::container_name(&self.projet, "git", &suffixe[..6]);
        let fixes = ENV.map(|(k, v)| (k.to_string(), v.to_string()));
        // La configuration de l'image et de `/root` ne compte pas : seule
        // celle du dépôt, qui reste enfermée ici.
        let conteneur = [
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
            ("GIT_CONFIG_NOSYSTEM", "1"),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string()));
        let env = fixes.iter().chain(&conteneur).chain(&git.env);
        let run = container::Run {
            image: &self.image,
            name: &nom,
            project_dir: &git.travail,
            home: &self.home,
            workdir: "/projet",
            env: env.map(|(k, v)| format!("{k}={v}")).collect(),
            program: programme,
        };
        let options = container::RunOptions {
            project: self.projet.clone(),
            cpus: self.cpus.clone(),
            memory: self.memory.clone(),
            network: container::NetworkPlan::Off,
            ..Default::default()
        };
        let en_commande = |c: binome_agents::acp::AcpCommand| {
            let mut p = Command::new(c.program);
            p.args(c.args);
            p
        };
        (
            en_commande(container::run_program(&self.moteur, run, &options)),
            en_commande(container::remove_command(&self.moteur, &nom)),
        )
    }

    /// Les arguments de Git dans le conteneur. Les fichiers peuvent y
    /// appartenir à un autre que root (Docker) : le dossier est sûr, puisque
    /// rien n'en sort.
    fn args(c: &Commande) -> Vec<String> {
        COMMUNS
            .iter()
            .chain(&["-c", "safe.directory=*"])
            .map(|a| a.to_string())
            .chain(c.args.iter().cloned())
            .collect()
    }
}

/// Le moteur de conteneurs ne garde rien d'une commande arrêtée au délai.
pub(crate) async fn retirer(c: Command) {
    let _ = executer(c, &[], None, 0, Duration::from_secs(20)).await;
}

impl Git {
    /// Le même, avec des variables de plus.
    pub(super) fn avec(&self, env: Vec<(String, String)>) -> Git {
        Git {
            env,
            ..self.clone()
        }
    }

    /// Git sur le PC, dans le dossier du projet : seulement sans conteneur. Un
    /// dépôt plus haut que ce dossier n'est pas le sien.
    fn sur_le_pc(&self, c: &Commande) -> Command {
        let mut p = self.pc.commande(&self.travail);
        let plafond = self.travail.parent().unwrap_or(&self.travail);
        p.env("GIT_CEILING_DIRECTORIES", plafond)
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .args(&c.args);
        p
    }

    /// Lance des commandes à la suite. La première qui échoue arrête la suite,
    /// sauf si elle est facultative : il y a alors moins de réponses que de
    /// commandes, mais toujours une au moins.
    pub(super) async fn suite(&self, commandes: &[Commande]) -> Result<Vec<Sortie>, String> {
        self.suite_en(commandes, DELAI).await
    }

    async fn suite_en(
        &self,
        commandes: &[Commande],
        delai: Duration,
    ) -> Result<Vec<Sortie>, String> {
        let Some(conteneur) = &self.conteneur else {
            let mut sorties = Vec::new();
            for c in commandes {
                let p = self.sur_le_pc(c);
                let s = executer(p, &c.entree, None, SORTIE_MAX, delai).await?;
                let arret = s.code != 0 && !c.facultative;
                sorties.push(s);
                if arret {
                    break;
                }
            }
            return Ok(sorties);
        };
        let b64 = base64::engine::general_purpose::STANDARD;
        let lot: Vec<_> = commandes
            .iter()
            .map(|c| {
                json!({
                    "args": Conteneur::args(c),
                    "entree": b64.encode(&c.entree),
                    "facultative": c.facultative,
                })
            })
            .collect();
        let entree = json!(lot).to_string();
        let programme = ["node", "--input-type=commonjs", "-e", LOT, "--"]
            .map(String::from)
            .into_iter()
            .chain([SORTIE_MAX.to_string()])
            .collect();
        let (run, rm) = conteneur.programme(self, programme);
        let max = borne_du_lot(commandes.len());
        let rendu = match executer(run, entree.as_bytes(), None, max, delai).await {
            Ok(s) => s,
            Err(e) => {
                retirer(rm).await;
                return Err(e);
            }
        };
        lire_lot(&rendu.sortie)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                tr!(
                    "Le conteneur de Git n'a pas répondu : {}",
                    dernieres(&rendu.erreur)
                )
            })
    }

    /// Une seule commande.
    pub(super) async fn une(&self, c: Commande) -> Result<Sortie, String> {
        let mut sorties = self.suite(&[c]).await?;
        Ok(sorties.remove(0))
    }

    /// `c` lancée seule, et ce qui retire son conteneur.
    fn seule(&self, c: &Commande) -> (Command, Option<Command>) {
        let Some(conteneur) = &self.conteneur else {
            return (self.sur_le_pc(c), None);
        };
        let mut programme = vec!["git".to_string()];
        programme.extend(Conteneur::args(c));
        let (run, rm) = conteneur.programme(self, programme);
        (run, Some(rm))
    }

    /// La sortie de `c` écrite dans `vers`, un fichier hors du projet.
    pub(super) async fn vers_fichier(
        &self,
        c: &Commande,
        vers: std::fs::File,
    ) -> Result<Sortie, String> {
        let (run, rm) = self.seule(c);
        let rendu = executer(run, &c.entree, Some(vers), 0, DELAI_ENVOI).await;
        if let (Err(_), Some(rm)) = (&rendu, rm) {
            retirer(rm).await;
        }
        rendu
    }

    /// `c` lit le fichier `entree`, hors du projet, sans le charger en mémoire.
    pub(super) async fn depuis_fichier(
        &self,
        c: &Commande,
        entree: std::fs::File,
    ) -> Result<Sortie, String> {
        let (mut run, rm) = self.seule(c);
        run.stdin(entree).stdout(Stdio::piped());
        let rendu = mener(run, &[], SORTIE_MAX, DELAI_ENVOI).await;
        let rendu = rendu.and_then(|s| s.ok_or_else(|| trop_long(DELAI_ENVOI)));
        if let (Err(_), Some(rm)) = (&rendu, rm) {
            retirer(rm).await;
        }
        rendu
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(script: &str) -> Command {
        let mut c = Command::new("sh");
        c.args(["-c", script]);
        c
    }

    #[test]
    fn a_batch_may_fill_every_answer() {
        assert_eq!(borne_du_lot(0), 0);
        assert_eq!(borne_du_lot(1), SORTIE_MAX + ERREUR_MAX + ERREUR_MAX);
        assert_eq!(borne_du_lot(3), 3 * borne_du_lot(1));
    }

    #[test]
    fn a_batch_answer_is_read_or_refused_whole() {
        let bon = b"{\"code\":0,\"coupee\":false,\"sortie\":3,\"erreur\":2}\na\nb!!\
            {\"code\":1,\"coupee\":true,\"sortie\":0,\"erreur\":0}\n";
        let lu = lire_lot(bon).unwrap();
        assert_eq!(lu.len(), 2);
        assert_eq!((lu[0].texte(), &*lu[0].erreur), ("a\nb".into(), "!!"));
        assert!(lu[0].bonne() && !lu[1].bonne());
        assert_eq!((lu[1].code, lu[1].coupee), (1, true));
        assert_eq!(lire_lot(b""), Some(vec![]));
        for faux in [
            &b"rien"[..],
            b"{}\n",
            b"{\"code\":0,\"coupee\":false,\"sortie\":9,\"erreur\":0}\nabc",
            b"{\"code\":0,\"coupee\":false,\"sortie\":1,\"erreur\":9}\nabc",
        ] {
            assert_eq!(lire_lot(faux), None);
        }
        let coupee = Sortie {
            coupee: true,
            ..Sortie::default()
        };
        assert!(!coupee.bonne());
    }

    #[test]
    fn the_end_of_an_error_fits_on_a_line() {
        assert_eq!(dernieres(" a \n\n b\n"), "a / b");
        let neuf: Vec<String> = (1..=9).map(|n| n.to_string()).collect();
        assert_eq!(dernieres(&neuf.join("\n")), "2 / 3 / 4 / 5 / 6 / 7 / 8 / 9");
    }

    #[test]
    fn a_missing_git_is_said_plainly() {
        let absent = std::io::Error::from(std::io::ErrorKind::NotFound);
        let refuse = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        let dit = |p: &str, e| lancement_impossible(p.as_ref(), e);
        assert_eq!(dit("git", &absent), "Git n'est pas installé sur ce PC.");
        assert!(dit("git", &refuse).starts_with("Impossible de lancer git : "));
        assert!(dit("/x/podman", &absent).starts_with("Impossible de lancer /x/podman : "));
    }

    #[tokio::test]
    async fn a_program_is_fed_and_read_up_to_a_limit() {
        let s = executer(sh("cat; echo non >&2; exit 3"), b"abcd", None, 3, DELAI)
            .await
            .unwrap();
        assert_eq!((s.code, &*s.sortie, s.coupee), (3, &b"abc"[..], true));
        assert_eq!(s.erreur, "non\n");
        let s = executer(sh("cat"), b"abc", None, 3, DELAI).await.unwrap();
        assert_eq!((s.code, s.coupee), (0, false));
        // Un programme bavard finit quand même : le reste est lu et oublié.
        let bavard = sh("head -c 3000000 /dev/zero; head -c 3000000 /dev/zero >&2");
        let s = executer(bavard, &[], None, 10, DELAI).await.unwrap();
        assert_eq!(
            (s.code, s.sortie.len(), s.erreur.len()),
            (0, 10, ERREUR_MAX)
        );
    }

    #[tokio::test]
    async fn a_program_that_lasts_is_stopped_with_what_it_started() {
        let d = tempfile::tempdir().unwrap();
        let temoin = d.path().join("vivant");
        let script = format!("(sleep 1; touch '{}') & wait", temoin.display());
        let debut = std::time::Instant::now();
        let e = executer(sh(&script), &[], None, 10, Duration::from_millis(100))
            .await
            .unwrap_err();
        assert_eq!(e, "Git n'a pas fini après 0 s : arrêté.");
        assert!(debut.elapsed() < Duration::from_millis(900));
        tokio::time::sleep(Duration::from_millis(1300)).await;
        assert!(!temoin.exists());
    }

    #[test]
    fn nothing_inherited_sends_git_elsewhere() {
        let d = tempfile::tempdir().unwrap();
        let pc = Pc {
            home: Some("/maison".into()),
        };
        let c = pc.commande(d.path());
        let env: std::collections::HashMap<_, _> = c.as_std().get_envs().collect();
        for nom in ENV_RETIRE {
            assert_eq!(env[std::ffi::OsStr::new(nom)], None, "{nom}");
        }
        let vaut = |nom: &str| env[std::ffi::OsStr::new(nom)].unwrap().to_str().unwrap();
        assert_eq!(vaut("HOME"), "/maison");
        assert_eq!(vaut("GIT_TERMINAL_PROMPT"), "0");
        assert_eq!(vaut("GIT_ASKPASS"), "");
        assert_eq!(c.as_std().get_current_dir(), Some(d.path()));
    }

    #[tokio::test]
    async fn a_program_killed_from_outside_has_no_code_of_its_own() {
        let s = executer(sh("kill -9 $$"), &[], None, 10, DELAI)
            .await
            .unwrap();
        assert_eq!(s.code, -1);
    }

    #[tokio::test]
    async fn a_stopped_container_is_removed() {
        let d = tempfile::tempdir().unwrap();
        let temoin = d.path().join("retire");
        retirer(sh(&format!("touch '{}'", temoin.display()))).await;
        assert!(temoin.exists());
    }
}
