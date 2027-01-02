//! Le navigateur des agents (voir `docs/navigateur.md`) : un vrai Chromium
//! par agent, dans un profil jetable, dont tout le réseau passe par le proxy
//! de Binome. L'agent le pilote par ses outils MCP, l'humain le voit en
//! direct dans une carte et peut prendre la main.

mod cdp;
pub(crate) mod essai;
pub(crate) mod lieu;
pub(crate) mod outils;
mod page;
mod session;
pub(crate) mod vue;

use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use binome_langue::{dire, tr};
use tokio::process::Command;
use tokio::sync::watch;

use crate::AppState;
use crate::chat::Instance;
use crate::chat::navigateur::COUPE;
use crate::room::Room;
use session::Session;

/// Un navigateur prend quelques centaines de Mo.
const OUVERTS_MAX: usize = 4;

/// Les navigateurs ouverts d'un projet, un par agent.
#[derive(Default)]
pub(crate) struct Navigateurs {
    sessions: Mutex<Vec<Arc<Session>>>,
    /// Une ouverture à la fois : deux appels du même agent n'en font qu'un.
    ouverture: tokio::sync::Mutex<()>,
    /// Signale un navigateur ouvert ou fermé aux cartes.
    change: watch::Sender<()>,
    /// Qui attend que le navigateur de Binome soit prêt.
    attente: lieu::Attente,
}

/// Les options communes de Chromium. Son propre bac à sable reste en place et
/// son profil est jetable.
fn options_communes(profil: &Path) -> Vec<String> {
    let mut o: Vec<String> = [
        "--headless",
        "--remote-debugging-pipe",
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-extensions",
        "--disable-background-networking",
        "--disable-component-update",
        "--disable-sync",
        "--disable-default-apps",
        "--disable-domain-reliability",
        "--disable-client-side-phishing-detection",
        "--disable-breakpad",
        "--metrics-recording-only",
        "--no-pings",
        "--deny-permission-prompts",
        "--mute-audio",
        // Ni le trousseau de l'humain, ni ses mots de passe.
        "--password-store=basic",
        "--use-mock-keychain",
        "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
    ]
    .map(String::from)
    .into();
    o.push(format!("--user-data-dir={}", profil.display()));
    o.push("about:blank".into());
    o
}

/// Les options du navigateur d'un agent : il ne résout aucun nom, le proxy
/// s'en charge.
fn options(profil: &Path, proxy: u16) -> Vec<String> {
    let mut o = options_communes(profil);
    // Sans cela, les adresses du PC éviteraient le proxy.
    o.insert(0, "--proxy-bypass-list=<-loopback>".into());
    o.insert(
        0,
        "--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1".into(),
    );
    o.insert(0, format!("--proxy-server=http://127.0.0.1:{proxy}"));
    o
}

/// La commande qui lance Chromium : il lit ses ordres sur le descripteur 3 et
/// répond sur le 4, que le shell relie aux tubes du moteur.
fn commande(programme: &Path, options: Vec<String>) -> Command {
    let mut c = Command::new("sh");
    c.args(["-c", r#"exec "$0" "$@" 3<&0 4>&1 </dev/null >/dev/null"#])
        .arg(programme)
        .args(options);
    par_tubes(&mut c);
    c
}

/// Le moteur parle au navigateur par son entrée et sa sortie.
fn par_tubes(c: &mut Command) {
    c.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
}

impl Navigateurs {
    fn de(&self, agent: &Instance) -> Option<Arc<Session>> {
        self.toutes().into_iter().find(|s| s.agent == agent.cle())
    }

    fn toutes(&self) -> Vec<Arc<Session>> {
        let mut s = self.sessions.lock().unwrap().clone();
        s.retain(|s| !s.est_fermee());
        s
    }

    fn retirer(&self, session: &Arc<Session>) {
        let mut s = self.sessions.lock().unwrap();
        s.retain(|x| !Arc::ptr_eq(x, session));
        drop(s);
        self.change.send_replace(());
    }
}

impl Room {
    /// Ferme tous les navigateurs (arrêt d'urgence, archivage, fermeture).
    pub(crate) fn fermer_navigateurs(&self) {
        for s in self.navigateurs.toutes() {
            s.fermer();
        }
    }

    fn arrete(&self) -> bool {
        self.is_closed() || self.chat().is_halted()
    }

    /// Le navigateur de l'agent, ouvert s'il ne l'est pas.
    async fn navigateur(&self, s: &AppState, agent: &Instance) -> Result<Arc<Session>, String> {
        let _tour = self.navigateurs.ouverture.lock().await;
        if !self.chat().navigateur_ouvert(agent) {
            return Err(dire(COUPE).into());
        }
        if self.arrete() {
            return Err(tr!("Le projet est arrêté.").into());
        }
        if let Some(session) = self.navigateurs.de(agent) {
            return Ok(session);
        }
        if self.navigateurs.toutes().len() >= OUVERTS_MAX {
            return Err(tr!(
                "Déjà {OUVERTS_MAX} navigateurs ouverts dans le projet : un agent qui a fini ferme le sien (fermer_navigateur)."
            ));
        }
        let lieu = self.lieu_du_navigateur(s, Some(agent)).await?;
        let politique = self
            .chat()
            .politique_navigateur(agent, s.port(), s.origine().port());
        let session = Session::ouvrir(&lieu, &agent.cle(), politique, self.me.clone()).await?;
        self.navigateurs
            .sessions
            .lock()
            .unwrap()
            .push(Arc::clone(&session));
        self.navigateurs.change.send_replace(());
        // Un arrêt pendant l'ouverture n'a rien trouvé à fermer.
        if self.arrete() {
            session.fermer();
            return Err(tr!("Le projet est arrêté.").into());
        }
        Ok(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browser_only_goes_out_by_the_proxy_and_keeps_its_sandbox() {
        let o = options(Path::new("/p"), 4242);
        for attendu in [
            "--remote-debugging-pipe",
            "--proxy-server=http://127.0.0.1:4242",
            "--proxy-bypass-list=<-loopback>",
            "--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1",
            "--user-data-dir=/p",
            "--password-store=basic",
        ] {
            assert!(o.iter().any(|a| a == attendu), "{attendu}");
        }
        assert!(
            !o.iter()
                .any(|a| a.contains("no-sandbox") || a.contains("debugging-port"))
        );
    }
}
