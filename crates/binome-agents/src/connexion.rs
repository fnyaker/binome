//! La connexion d'un harness qui tourne en conteneur.
//!
//! Le jeton de renouvellement de Claude Code ne sert qu'une fois : le
//! renouveler dans un conteneur déconnecte le PC, et le renouveler sur le PC
//! périme la copie du conteneur, que Claude Code vide alors. Ici, seul le PC
//! renouvelle : le conteneur ne reçoit que le jeton d'accès, et Binome le lui
//! remplace dès qu'il change. Voir `docs/conteneurs.md`.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use tokio::process::Command;
use tokio::task::JoinHandle;

use crate::catalog::Login;
use crate::{container, detect};

/// Claude Code ne renouvelle que dans les cinq dernières minutes : on attend
/// d'y être pour de bon.
const MARGE: Duration = Duration::from_secs(270);
/// Entre deux regards sur la connexion du PC.
const PAS: Duration = Duration::from_secs(1);
/// Après un essai, réussi ou non.
const PAUSE: Duration = Duration::from_secs(60);
const DELAI: Duration = Duration::from_secs(30);

/// Garde à jour la connexion que voit un conteneur.
pub struct Connexion {
    login: Login,
    /// Le dossier personnel du PC, jamais modifié par Binome.
    pc: PathBuf,
    /// Le dossier monté sur `/root`.
    copie: PathBuf,
    /// La commande du harness sur le PC.
    commande: PathBuf,
    essai: Option<Instant>,
}

/// Le suivi s'arrête avec la session.
pub struct Suivi(JoinHandle<()>);

impl Drop for Suivi {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Connexion {
    pub fn new(login: Login, pc: PathBuf, copie: PathBuf, commande: PathBuf) -> Self {
        Self {
            login,
            pc,
            copie,
            commande,
            essai: None,
        }
    }

    /// Renouvelle la connexion du PC si elle finit, puis la donne au conteneur.
    pub async fn tenir(&mut self) {
        let finit = lire(&self.pc.join(self.login.file))
            .is_some_and(|pc| a_renouveler(&pc, self.login.key, maintenant()));
        if finit && self.essai.is_none_or(|t| t.elapsed() >= PAUSE) {
            self.essai = Some(Instant::now());
            if let Err(e) = self.renouveler().await {
                tracing::warn!("connexion de {} : {e}", self.commande.display());
            }
        }
        if let Err(e) = donner(&self.login, &self.pc, &self.copie) {
            tracing::warn!("connexion du conteneur : {e}");
        }
    }

    /// Tient la connexion à jour tant que le [`Suivi`] est gardé.
    pub fn suivre(mut self) -> Suivi {
        Suivi(tokio::spawn(async move {
            loop {
                tokio::time::sleep(PAS).await;
                self.tenir().await;
            }
        }))
    }

    /// La connexion à donner à une autre machine : le compte, sans son jeton de
    /// renouvellement, et rien d'autre du fichier.
    pub fn courte(&self) -> Option<String> {
        let mut fichier = lire(&self.pc.join(self.login.file))?;
        let mut compte = fichier.get_mut(self.login.key)?.take();
        compte.as_object_mut()?.remove("refreshToken");
        Some(serde_json::json!({ self.login.key: compte }).to_string())
    }

    /// Comme [`Connexion::suivre`], pour une autre machine : `porter` y envoie
    /// la nouvelle [`Connexion::courte`] et dit si elle est arrivée. `portee` :
    /// celle qui y est déjà.
    pub fn suivre_ailleurs<F>(
        mut self,
        mut portee: Option<String>,
        porter: impl Fn(String) -> F + Send + 'static,
    ) -> Suivi
    where
        F: Future<Output = bool> + Send,
    {
        Suivi(tokio::spawn(async move {
            loop {
                tokio::time::sleep(PAS).await;
                self.tenir().await;
                let courte = self.courte();
                if let Some(neuve) = &courte
                    && courte != portee
                    && porter(neuve.clone()).await
                {
                    portee = courte;
                }
            }
        }))
    }

    /// Le harness du PC renouvelle lui-même sa connexion, avec ses verrous.
    async fn renouveler(&self) -> std::io::Result<()> {
        let mut commande = Command::new(&self.commande);
        commande
            .args(self.login.renew)
            .env("HOME", &self.pc)
            .current_dir(&self.pc)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let mut enfant = detect::spawn(&mut commande).await?;
        tokio::time::timeout(DELAI, enfant.wait()).await??;
        Ok(())
    }
}

fn maintenant() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

/// Le JSON d'un vrai fichier : l'agent est root dans la copie, il pourrait y
/// avoir mis un tube qui bloquerait la lecture.
fn lire(chemin: &Path) -> Option<Value> {
    if !std::fs::symlink_metadata(chemin).ok()?.is_file() {
        return None;
    }
    serde_json::from_slice(&std::fs::read(chemin).ok()?).ok()
}

/// La connexion est-elle renouvelable, et près de sa fin ?
fn a_renouveler(pc: &Value, cle: &str, maintenant: Duration) -> bool {
    let compte = &pc[cle];
    let fin = Duration::from_millis(compte["expiresAt"].as_u64().unwrap_or(u64::MAX));
    compte["refreshToken"]
        .as_str()
        .is_some_and(|jeton| !jeton.is_empty())
        && fin < maintenant + MARGE
}

/// Écrit la connexion du PC dans la copie, sans son jeton de renouvellement,
/// si elle a changé d'un côté ou de l'autre.
fn donner(login: &Login, pc: &Path, copie: &Path) -> std::io::Result<()> {
    let (source, cible) = (pc.join(login.file), copie.join(login.file));
    // Absente, ou en cours d'écriture : on y revient au prochain passage.
    let Some(mut voulu) = lire(&source) else {
        return Ok(());
    };
    if let Some(Value::Object(compte)) = voulu.get_mut(login.key) {
        compte.remove("refreshToken");
    }
    let egal = lire(&cible).is_some_and(|vu| vu[login.key] == voulu[login.key]);
    if egal && !container::is_newer(&std::fs::metadata(&source)?, &cible) {
        return Ok(());
    }
    let rel = Path::new(login.file);
    let dossier = container::real_dir(copie, rel.parent().unwrap_or(Path::new("")))?;
    // Remplacé d'un coup : l'agent ne lit jamais un fichier à moitié écrit.
    // `tempfile` crée le fichier en 0600.
    let neuf = tempfile::NamedTempFile::new_in(dossier)?;
    serde_json::to_writer(&neuf, &voulu)?;
    neuf.persist(&cible)?;
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use serde_json::json;
    use std::os::unix::fs::PermissionsExt;

    const FICHIER: &str = ".claude/.credentials.json";

    struct Essai {
        pc: tempfile::TempDir,
        copie: tempfile::TempDir,
        bin: tempfile::TempDir,
    }

    fn compte(acces: &str, renouvellement: &str, dans_s: i64) -> Value {
        let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let fin = t.as_millis() as i64 + dans_s * 1000;
        json!({ "claudeAiOauth": {
            "accessToken": acces, "refreshToken": renouvellement,
            "expiresAt": fin.max(0), "subscriptionType": "max"
        }})
    }

    fn ecrire(dir: &Path, v: &Value) {
        let f = dir.join(FICHIER);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, v.to_string()).unwrap();
    }

    impl Essai {
        /// Un PC dont le faux `claude` note ses appels et renouvelle la
        /// connexion par `neuf` (ou ne fait rien).
        fn new(pc: &Value, neuf: Option<&Value>) -> Self {
            let e = Self {
                pc: tempfile::tempdir().unwrap(),
                copie: tempfile::tempdir().unwrap(),
                bin: tempfile::tempdir().unwrap(),
            };
            ecrire(e.pc.path(), pc);
            let d = e.bin.path().display();
            let mut script = format!("#!/bin/sh\necho \"$HOME $(pwd) $*\" >> \"{d}/appels\"\n");
            if let Some(neuf) = neuf {
                std::fs::write(e.bin.path().join("neuf"), neuf.to_string()).unwrap();
                script.push_str(&format!("cat \"{d}/neuf\" > \"$HOME/{FICHIER}\"\n"));
            }
            let claude = e.bin.path().join("claude");
            std::fs::write(&claude, script).unwrap();
            std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
            e
        }

        fn connexion(&self) -> Connexion {
            Connexion::new(
                crate::catalog::agent("claude-code")
                    .unwrap()
                    .container
                    .unwrap()
                    .login
                    .unwrap(),
                self.pc.path().into(),
                self.copie.path().into(),
                self.bin.path().join("claude"),
            )
        }

        fn appels(&self) -> Vec<String> {
            std::fs::read_to_string(self.bin.path().join("appels"))
                .unwrap_or_default()
                .lines()
                .map(String::from)
                .collect()
        }

        fn vu(&self) -> Value {
            lu(self.copie.path())
        }
    }

    fn lu(dir: &Path) -> Value {
        serde_json::from_slice(&std::fs::read(dir.join(FICHIER)).unwrap()).unwrap()
    }

    fn sans_renouvellement(v: &Value) -> Value {
        let mut v = v.clone();
        v["claudeAiOauth"]
            .as_object_mut()
            .unwrap()
            .remove("refreshToken");
        v
    }

    #[tokio::test]
    async fn the_container_never_gets_the_refresh_token() {
        let mut pc = compte("a0", "r0", 3600);
        pc["mcpOAuth"] = json!({ "serveur": 1 });
        let e = Essai::new(&pc, None);
        e.connexion().tenir().await;
        assert_eq!(e.vu(), sans_renouvellement(&pc));
        let droits = std::fs::metadata(e.copie.path().join(FICHIER)).unwrap();
        assert_eq!(droits.permissions().mode() & 0o777, 0o600);
        assert_eq!(lu(e.pc.path()), pc, "le PC reste tel quel");
        assert!(e.appels().is_empty(), "loin de la fin : rien à renouveler");
    }

    #[tokio::test]
    async fn a_login_near_its_end_is_renewed_by_the_pc() {
        let neuf = compte("a1", "r1", 28800);
        let e = Essai::new(&compte("a0", "r0", 200), Some(&neuf));
        e.connexion().tenir().await;
        let home = e.pc.path().display();
        assert_eq!(e.appels(), [format!("{home} {home} auth status")]);
        assert_eq!(e.vu(), sans_renouvellement(&neuf));
    }

    #[tokio::test]
    async fn a_renewal_that_fails_is_not_repeated_at_once() {
        let vieux = compte("a0", "r0", -10);
        let e = Essai::new(&vieux, None);
        let mut c = e.connexion();
        c.tenir().await;
        c.tenir().await;
        assert_eq!(e.appels().len(), 1);
        assert_eq!(e.vu(), sans_renouvellement(&vieux));
        c.essai = Instant::now().checked_sub(PAUSE);
        c.tenir().await;
        assert_eq!(e.appels().len(), 2, "une minute plus tard");
    }

    #[test]
    fn only_a_renewable_login_near_its_end_is_renewed() {
        let t = Duration::from_secs(1000);
        let v = |jeton: Value, fin: Value| json!({ "claudeAiOauth": { "refreshToken": jeton, "expiresAt": fin } });
        let doit = |v: &Value| a_renouveler(v, "claudeAiOauth", t);
        assert!(doit(&v(json!("r"), json!(1_269_999))));
        assert!(!doit(&v(json!("r"), json!(1_270_000))));
        assert!(!doit(&v(json!(""), json!(0))), "connexion perdue");
        assert!(!doit(&v(Value::Null, json!(0))));
        assert!(!doit(&v(json!("r"), Value::Null)));
        assert!(!doit(&json!({ "mcpOAuth": {} })));
    }

    /// Claude Code vide une connexion refusée : la copie devient plus récente
    /// que celle du PC, qui doit pourtant gagner.
    #[tokio::test]
    async fn an_emptied_copy_gets_the_login_of_the_pc_back() {
        let pc = compte("a1", "r1", 3600);
        let e = Essai::new(&pc, None);
        std::thread::sleep(Duration::from_millis(30));
        ecrire(e.copie.path(), &compte("", "", -999_999_999));
        e.connexion().tenir().await;
        assert_eq!(e.vu(), sans_renouvellement(&pc));
    }

    #[tokio::test]
    async fn a_login_that_did_not_change_is_not_written_again() {
        let e = Essai::new(&compte("a0", "r0", 3600), None);
        let mut c = e.connexion();
        c.tenir().await;
        // Ce que le conteneur a ajouté reste.
        let mut vu = e.vu();
        vu["mcpOAuth"] = json!("du conteneur");
        std::thread::sleep(Duration::from_millis(30));
        ecrire(e.copie.path(), &vu);
        c.tenir().await;
        assert_eq!(e.vu(), vu);
        // Le PC change autre chose que le compte : il est plus récent.
        std::thread::sleep(Duration::from_millis(30));
        let mut pc = lu(e.pc.path());
        pc["mcpOAuth"] = json!("du PC");
        ecrire(e.pc.path(), &pc);
        c.tenir().await;
        assert_eq!(e.vu(), sans_renouvellement(&pc));
    }

    #[tokio::test]
    async fn nothing_is_given_without_a_readable_login() {
        let e = Essai::new(&json!({}), None);
        std::fs::write(e.pc.path().join(FICHIER), "{ \"claudeAi").unwrap();
        e.connexion().tenir().await;
        std::fs::remove_file(e.pc.path().join(FICHIER)).unwrap();
        e.connexion().tenir().await;
        assert!(!e.copie.path().join(FICHIER).exists());
    }

    #[tokio::test]
    async fn what_the_agent_plants_in_the_copy_redirects_nothing() {
        let pc = compte("a0", "r0", 3600);
        let e = Essai::new(&pc, None);
        let dehors = tempfile::tempdir().unwrap();
        // Le dossier est un lien vers l'extérieur.
        std::os::unix::fs::symlink(dehors.path(), e.copie.path().join(".claude")).unwrap();
        e.connexion().tenir().await;
        assert_eq!(std::fs::read_dir(dehors.path()).unwrap().count(), 0);
        assert_eq!(e.vu(), sans_renouvellement(&pc));
        // Le fichier aussi.
        let cible = dehors.path().join("cible");
        std::fs::write(&cible, sans_renouvellement(&pc).to_string()).unwrap();
        let copie = e.copie.path().join(FICHIER);
        std::fs::remove_file(&copie).unwrap();
        std::os::unix::fs::symlink(&cible, &copie).unwrap();
        e.connexion().tenir().await;
        assert!(!copie.is_symlink());
        assert_eq!(e.vu(), sans_renouvellement(&pc));
        // Un tube ne bloque pas Binome.
        std::fs::remove_file(&copie).unwrap();
        let mkfifo = std::process::Command::new("mkfifo").arg(&copie).status();
        assert!(mkfifo.unwrap().success());
        tokio::time::timeout(Duration::from_secs(5), e.connexion().tenir())
            .await
            .unwrap();
        assert_eq!(lire(&copie), Some(sans_renouvellement(&pc)));
    }

    #[tokio::test]
    async fn the_login_is_followed_until_the_session_ends() {
        let e = Essai::new(&compte("a0", "r0", 3600), None);
        let suivi = e.connexion().suivre();
        let attendre = |acces: &'static str| {
            let f = e.copie.path().join(FICHIER);
            async move {
                for _ in 0..100 {
                    if lire(&f).is_some_and(|v| v["claudeAiOauth"]["accessToken"] == acces) {
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                panic!("{acces} n'arrive pas");
            }
        };
        attendre("a0").await;
        ecrire(e.pc.path(), &compte("a1", "r1", 3600));
        attendre("a1").await;
        drop(suivi);
        ecrire(e.pc.path(), &compte("a2", "r2", 3600));
        tokio::time::sleep(PAS * 2).await;
        assert_eq!(e.vu()["claudeAiOauth"]["accessToken"], "a1");
    }

    #[tokio::test]
    async fn another_machine_gets_the_short_login_and_nothing_else() {
        let mut pc = compte("a0", "r0", 3600);
        pc["mcpOAuth"] = json!({ "x": { "refreshToken": "long" } });
        let e = Essai::new(&pc, None);
        let courte = e.connexion().courte().unwrap();
        let lue: Value = serde_json::from_str(&courte).unwrap();
        pc.as_object_mut().unwrap().remove("mcpOAuth");
        assert_eq!(lue, sans_renouvellement(&pc));

        let (dire, mut entendre) = tokio::sync::mpsc::unbounded_channel();
        let connexion = e.connexion();
        let suivi = connexion.suivre_ailleurs(Some(courte), move |neuve| {
            let _ = dire.send(neuve);
            // Le premier envoi n'arrive pas.
            let arrivee = !std::mem::replace(&mut *RATE.lock().unwrap(), false);
            async move { arrivee }
        });
        static RATE: std::sync::Mutex<bool> = std::sync::Mutex::new(true);
        ecrire(e.pc.path(), &compte("a1", "r1", 3600));
        for _ in 0..2 {
            let neuve = tokio::time::timeout(Duration::from_secs(20), entendre.recv());
            let neuve = neuve.await.expect("rien n'est porté").unwrap();
            assert!(neuve.contains("a1") && !neuve.contains("r1"), "{neuve}");
        }
        // Arrivée : elle n'est pas renvoyée tant qu'elle ne change pas.
        tokio::time::sleep(PAS * 2).await;
        assert!(entendre.try_recv().is_err());
        drop(suivi);
        std::fs::write(e.pc.path().join(FICHIER), "[]").unwrap();
        assert_eq!(e.connexion().courte(), None);
    }
}
