//! Où tourne le Chromium des agents (voir `docs/navigateur.md` § 6) : celui de
//! la machine de Binome, sinon un conteneur qui ne sert qu'à lui.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use binome_agents::acp::AcpCommand;
use binome_agents::{container, navigateur as image};
use binome_core::Actor;
use binome_langue::{dire, texte, tr};
use tokio::process::Command;
use tokio::task::JoinHandle;

use crate::AppState;
use crate::chat::Instance;
use crate::chat::navigateur::PolitiqueNavigateur;
use crate::depot::lancer::{Conteneur, retirer};
use crate::reseau::{Gate, Internet, Policy, Tache, Upstream, open_gate, socket_dir};
use crate::room::Room;

pub(crate) const ABSENT: &str = texte!(
    "Aucun navigateur : il faut Podman ou Docker sur la machine de Binome, qui y lance alors le sien, ou Chromium, Chrome, Brave ou Edge. C'est à l'humain de l'installer ; un navigateur installé dans ton propre conteneur n'y changerait rien."
);
/// Ce qu'on attend l'image avant de rendre la main à l'agent.
const ATTENTE: Duration = Duration::from_secs(45);
/// Relie les descripteurs 3 et 4, par où Chromium reçoit ses ordres et
/// répond, aux tubes du moteur.
const TUBES: &str = r#"exec "$0" "$@" 3<&0 4>&1 </dev/null >/dev/null"#;
/// L'image de la page, dans le conteneur.
const IMAGE: &str = "/tmp/apercu.png";

/// Ce qui disparaît avec le navigateur : son profil, son réseau, son conteneur.
#[derive(Default)]
pub(crate) struct Garde {
    _profil: Option<tempfile::TempDir>,
    _proxy: Option<Tache>,
    _porte: Option<Gate>,
    _conteneur: Option<Retrait>,
}

/// Le moteur n'arrête pas un conteneur quand on tue son client.
struct Retrait(Option<Command>);

impl Drop for Retrait {
    fn drop(&mut self) {
        if let (Some(rm), Ok(ici)) = (self.0.take(), tokio::runtime::Handle::try_current()) {
            ici.spawn(retirer(rm));
        }
    }
}

/// Un navigateur à lancer.
pub(crate) type Depart = (Command, Garde);

pub(crate) enum Lieu {
    Machine(PathBuf),
    /// Son image est prête.
    Conteneur(Box<Conteneur>),
}

fn en_commande(c: AcpCommand) -> Command {
    let mut p = Command::new(c.program);
    p.args(c.args);
    p
}

fn profil(prefixe: &str) -> io::Result<tempfile::TempDir> {
    tempfile::Builder::new().prefix(prefixe).tempdir()
}

/// Le réseau d'un conteneur : ce que le proxy laisse passer, et les ports du
/// PC relayés tels quels.
struct Reseau {
    politique: Arc<dyn Policy>,
    upstream: Upstream,
    relais: Vec<u16>,
}

/// Le proxy, tel que le voit Chromium dans le conteneur.
fn par_le_proxy(relais: &[u16]) -> String {
    let port = container::proxy_port(relais);
    format!("--proxy-server=http://127.0.0.1:{port}")
}

async fn dans_un_conteneur(
    c: &Conteneur,
    r: Reseau,
    script: &str,
    options: Vec<String>,
) -> io::Result<Depart> {
    let porte = open_gate(socket_dir()?, r.politique, &r.relais, Arc::new(r.upstream))?;
    let suffixe = binome_core::new_id();
    let nom = container::container_name(&c.projet, "navigateur", &suffixe[..6]);
    let moi = (rustix::process::getuid(), rustix::process::getgid());
    let moi = (moi.0.as_raw(), moi.1.as_raw());
    let utilisateur = container::utilisateur(&c.moteur, moi).await;
    let run = container::RunOptions {
        project: c.projet.clone(),
        cpus: c.cpus.clone(),
        memory: c.memory.clone(),
        network: image::reseau(porte.dir(), &r.relais),
        ..Default::default()
    };
    let commande = image::command(
        &c.moteur,
        &c.image,
        &nom,
        utilisateur,
        script,
        options,
        &run,
    );
    let garde = Garde {
        _porte: Some(porte),
        _conteneur: Some(Retrait(Some(en_commande(container::remove_command(
            &c.moteur, &nom,
        ))))),
        ..Default::default()
    };
    Ok((en_commande(commande), garde))
}

/// Les domaines que la page d'une recette peut joindre ; `None` : tous.
struct Domaines(Option<Vec<String>>);

impl Policy for Domaines {
    fn decide(&self, host: &str, _: u16) -> Result<(), String> {
        let permis = self.0.as_ref().is_none_or(|d| {
            d.iter()
                .any(|d| host == d || host.strip_suffix(d).is_some_and(|h| h.ends_with('.')))
        });
        permis
            .then_some(())
            .ok_or_else(|| tr!("ce domaine n'est pas permis à l'application").into())
    }
}

/// Une page à photographier par Chromium.
pub(crate) struct Photo<'a> {
    pub(crate) adresse: &'a str,
    /// Le port de l'origine des cartes, où est l'aperçu.
    pub(crate) origine: u16,
    pub(crate) domaines: Option<&'a [String]>,
}

impl Lieu {
    /// Le navigateur d'un agent : tout son réseau passe par `politique`.
    pub(super) async fn pour_agent(
        &self,
        politique: Arc<PolitiqueNavigateur>,
    ) -> io::Result<Depart> {
        match self {
            Lieu::Machine(programme) => {
                let profil = profil("binome-navigateur-")?;
                let (port, proxy) = crate::reseau::ouvrir_proxy_local(politique).await?;
                let options = super::options(profil.path(), port);
                let garde = Garde {
                    _profil: Some(profil),
                    _proxy: Some(proxy),
                    ..Default::default()
                };
                Ok((super::commande(programme, options), garde))
            }
            Lieu::Conteneur(c) => {
                let options = super::options(image::PROFIL.as_ref(), container::proxy_port(&[]));
                let reseau = Reseau {
                    politique,
                    upstream: Upstream::du_navigateur(),
                    relais: Vec::new(),
                };
                let mut d = dans_un_conteneur(c, reseau, TUBES, options).await?;
                super::par_tubes(&mut d.0);
                Ok(d)
            }
        }
    }

    /// Le navigateur d'un essai de cartes : il joint Binome et l'origine des
    /// cartes (`ports`), et Internet comme le navigateur de l'humain ; ce que
    /// chaque carte a le droit de joindre est réglé par Binome.
    pub(super) async fn pour_essai(&self, ports: [u16; 2]) -> io::Result<Depart> {
        match self {
            Lieu::Machine(programme) => {
                let profil = profil("binome-essai-")?;
                let options = super::options_communes(profil.path());
                let garde = Garde {
                    _profil: Some(profil),
                    ..Default::default()
                };
                Ok((super::commande(programme, options), garde))
            }
            Lieu::Conteneur(c) => {
                let mut options = super::options_communes(image::PROFIL.as_ref());
                options.insert(0, par_le_proxy(&ports));
                let reseau = Reseau {
                    politique: Arc::new(Internet),
                    upstream: Upstream::default(),
                    relais: ports.to_vec(),
                };
                let mut d = dans_un_conteneur(c, reseau, TUBES, options).await?;
                super::par_tubes(&mut d.0);
                Ok(d)
            }
        }
    }
}

/// Le conteneur qui photographie une page et écrit son image sur sa sortie.
/// `options` : celles de Chromium, avec son profil et le fichier de l'image.
pub(crate) async fn photographe(
    c: &Conteneur,
    p: &Photo<'_>,
    options: impl FnOnce(&Path, &Path) -> Vec<String>,
) -> io::Result<Depart> {
    let relais = vec![p.origine];
    let mut options = options(image::PROFIL.as_ref(), IMAGE.as_ref());
    options.extend([par_le_proxy(&relais), p.adresse.to_string()]);
    let reseau = Reseau {
        politique: Arc::new(Domaines(p.domaines.map(<[String]>::to_vec))),
        upstream: Upstream::default(),
        relais,
    };
    let script = format!(r#""$0" "$@" >&2 && cat {IMAGE}"#);
    dans_un_conteneur(c, reseau, &script, options).await
}

/// Les agents qui attendent l'image du navigateur, et ce qu'ils l'attendent
/// avant de reprendre la main.
pub(super) struct Attente {
    agents: Mutex<BTreeSet<String>>,
    delai: Mutex<Duration>,
}

impl Default for Attente {
    fn default() -> Attente {
        Attente {
            agents: Mutex::default(),
            delai: Mutex::new(ATTENTE),
        }
    }
}

/// Ce que dit `construction` si elle finit avant `delai`.
async fn patienter<T>(
    construction: &mut JoinHandle<T>,
    delai: Duration,
) -> Option<Result<T, String>> {
    let fin = tokio::time::timeout(delai, construction).await.ok()?;
    Some(fin.map_err(|e| e.to_string()))
}

impl Room {
    /// Où lancer un navigateur. Sans celui de la machine, l'image du conteneur
    /// se prépare la première fois : au-delà d'[`ATTENTE`], `agent` est prévenu
    /// quand elle est là.
    pub(crate) async fn lieu_du_navigateur(
        &self,
        s: &AppState,
        agent: Option<&Instance>,
    ) -> Result<Lieu, String> {
        if let Some(p) = crate::recettes::capture::navigateur(&s.agents().search_dirs()) {
            return Ok(Lieu::Machine(p));
        }
        let mut c = self.chat().conteneur_navigateur()?.ok_or(dire(ABSENT))?;
        c.image = image::tag();
        if container::has_image(&c.moteur, &c.image).await? {
            let moteur = c.moteur.clone();
            tokio::spawn(async move { image::rafraichir(&moteur).await });
            return Ok(Lieu::Conteneur(Box::new(c)));
        }
        let moteur = c.moteur.clone();
        let mut construction =
            tokio::spawn(async move { image::ensure_image(&moteur, |_| {}).await });
        let delai = *self.navigateurs.attente.delai.lock().unwrap();
        let Some(fin) = patienter(&mut construction, delai).await else {
            if let Some(a) = agent {
                self.prevenir(a.cle(), construction);
            }
            return Err(tr!("Binome prépare son navigateur, la première fois seulement (quelques minutes). Tu recevras un message quand il sera prêt : refais alors cet appel. N'en installe pas un autre, il ne servirait à rien.").into());
        };
        fin?.map_err(|e| tr!("Le navigateur de Binome n'a pas pu se préparer : {e}"))?;
        Ok(Lieu::Conteneur(Box::new(c)))
    }

    /// Dira à `agent`, une seule fois, comment la construction a fini.
    fn prevenir(&self, agent: String, construction: JoinHandle<Result<String, String>>) {
        let attente = &self.navigateurs.attente.agents;
        if !attente.lock().unwrap().insert(agent.clone()) {
            return;
        }
        let me = self.me.clone();
        tokio::spawn(async move {
            let fin = construction.await.map_err(|e| e.to_string());
            let Some(room) = me.upgrade() else { return };
            room.navigateurs
                .attente
                .agents
                .lock()
                .unwrap()
                .remove(&agent);
            let texte = match fin.and_then(|faite| faite) {
                Ok(_) => {
                    tr!("Le navigateur est prêt : refais l'appel qui l'attendait.").to_string()
                }
                Err(e) => tr!("Le navigateur de Binome n'a pas pu se préparer : {e}"),
            };
            let a = Instance::de_cle(&agent);
            room.chat().deliver(&Actor::system(), &texte, &[a]);
        });
    }

    /// Ce qu'un agent attend l'image avant de reprendre la main. Pour les essais.
    #[doc(hidden)]
    pub fn regler_l_attente_du_navigateur(&self, delai: Duration) {
        *self.navigateurs.attente.delai.lock().unwrap() = delai;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_application_only_reaches_its_domains() {
        let d = Domaines(Some(vec!["exemple.fr".into()]));
        for (hote, oui) in [
            ("exemple.fr", true),
            ("a.exemple.fr", true),
            ("unexemple.fr", false),
            ("exemple.fr.autre", false),
        ] {
            assert_eq!(d.decide(hote, 443).is_ok(), oui, "{hote}");
            assert!(Domaines(None).decide(hote, 443).is_ok());
        }
        assert!(Domaines(Some(Vec::new())).decide("exemple.fr", 80).is_err());
    }

    #[tokio::test]
    async fn a_long_preparation_gives_the_turn_back() {
        let mut vite = tokio::spawn(async { 3 });
        assert_eq!(
            patienter(&mut vite, Duration::from_secs(5)).await,
            Some(Ok(3))
        );
        let mut long = tokio::spawn(std::future::pending::<()>());
        assert_eq!(patienter(&mut long, Duration::from_millis(10)).await, None);
        assert!(!long.is_finished(), "elle continue");
        long.abort();
    }
}
