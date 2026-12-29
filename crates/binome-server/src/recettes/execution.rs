//! Une exécution de recette, de la préparation à la fin : son processus et
//! tout ce qu'il lance, son journal borné et sans secrets, son état.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use binome_agents::acp::AcpCommand;
use binome_core::recettes::{Recette, Recettes, resume};
use binome_langue::tr;
use binome_store::coffre::Masque;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::watch;

use super::apercu::{self, Cible};
use super::services::EnMarche;
use crate::chat::Instance;
use crate::chat::recettes::Lancement;
use crate::room::Room;

/// Le journal garde la fin d'une sortie, au plus 4 Mio.
const JOURNAL_MAX: usize = 4_194_304;
/// Une ligne plus longue (64 Kio) est coupée en plusieurs.
const LIGNE_MAX: u64 = 65_536;
/// Entre deux essais d'un serveur qui démarre.
const PAS: Duration = Duration::from_millis(150);
/// Laissé à un programme pour finir proprement.
const GRACE: Duration = Duration::from_secs(3);
/// Compose arrête d'abord chaque service, qui finit d'écrire ses données.
const GRACE_SERVICES: Duration = Duration::from_secs(20);
/// Ouverte sur le bureau, rien ne dit que sa fenêtre est là : si elle tient ce
/// temps, elle marche.
const TIENT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Etat {
    /// L'image se construit, la version d'avant libère son port.
    Preparation,
    EnCours,
    /// Un serveur qui répond.
    Prete,
    Reussie,
    Echouee,
    Arretee,
    TropLongue,
}

impl Etat {
    pub(crate) fn finie(self) -> bool {
        !matches!(self, Etat::Preparation | Etat::EnCours | Etat::Prete)
    }
}

#[derive(Default)]
struct Journal {
    lignes: VecDeque<String>,
    octets: usize,
    /// Lignes du début, oubliées.
    perdues: usize,
}

impl Journal {
    fn ajouter(&mut self, ligne: String, max: usize) {
        self.octets += ligne.len() + 1;
        self.lignes.push_back(ligne);
        while self.octets > max && self.lignes.len() > 1 {
            let vieille = self.lignes.pop_front().expect("il en reste deux");
            self.octets -= vieille.len() + 1;
            self.perdues += 1;
        }
    }
}

struct Vie {
    journal: Journal,
    code: Option<i32>,
    duree: Option<Duration>,
    cible: Option<Cible>,
    domaines: Option<Vec<String>>,
    pc: bool,
    /// Sa fenêtre s'ouvre sur le bureau de l'humain.
    bureau: bool,
    services: Option<Arc<EnMarche>>,
}

pub(crate) struct Execution {
    pub(crate) id: String,
    pub(crate) recette: String,
    pub(crate) definition: Recette,
    /// L'agent qui l'a lancée ; absent : l'humain.
    pub(crate) agent: Option<Instance>,
    /// La copie de travail où elle tourne ; absente : le projet.
    pub(super) ailleurs: Option<PathBuf>,
    debut: Instant,
    vie: Mutex<Vie>,
    etat: watch::Sender<Etat>,
    arret: watch::Sender<bool>,
    /// Son agent n'a pas attendu la fin : il faut la lui dire.
    prevenir: AtomicBool,
}

impl Execution {
    pub(super) fn nouvelle(
        nom: &str,
        definition: Recette,
        agent: Option<&Instance>,
        ailleurs: Option<PathBuf>,
    ) -> Arc<Execution> {
        Arc::new(Execution {
            id: binome_core::new_id(),
            recette: nom.to_string(),
            definition,
            agent: agent.cloned(),
            ailleurs,
            debut: Instant::now(),
            vie: Mutex::new(Vie {
                journal: Journal::default(),
                code: None,
                duree: None,
                cible: None,
                domaines: None,
                pc: false,
                bureau: false,
                services: None,
            }),
            etat: watch::Sender::new(Etat::Preparation),
            arret: watch::Sender::new(false),
            prevenir: AtomicBool::new(false),
        })
    }

    pub(crate) fn etat(&self) -> Etat {
        *self.etat.borrow()
    }

    pub(crate) fn arreter(&self) {
        self.arret.send_replace(true);
    }

    pub(super) fn arretee(&self) -> bool {
        *self.arret.borrow()
    }

    /// Un échec que l'humain écarte : la recette n'attend plus de changement.
    pub(super) fn oublier_echec(&self) {
        self.etat.send_if_modified(|e| {
            let echec = matches!(e, Etat::Echouee | Etat::TropLongue);
            if echec {
                *e = Etat::Arretee;
            }
            echec
        });
    }

    pub(super) fn sur_le_pc(&self) -> bool {
        self.vie.lock().unwrap().pc
    }

    pub(crate) fn cible(&self) -> Option<Cible> {
        self.vie.lock().unwrap().cible.clone()
    }

    /// Les services qu'elle fait tourner, et leurs ports ouverts sur ce PC.
    pub(crate) fn services(&self) -> Option<Arc<EnMarche>> {
        self.vie.lock().unwrap().services.clone()
    }

    pub(super) fn bureau(&self) -> bool {
        self.vie.lock().unwrap().bureau
    }

    pub(crate) fn domaines(&self) -> Option<Vec<String>> {
        self.vie.lock().unwrap().domaines.clone()
    }

    /// Une ligne de Binome dans le journal.
    pub(super) fn noter(&self, texte: &str) {
        self.ligne(format!("[Binome] {texte}"));
    }

    fn ligne(&self, ligne: String) {
        self.vie.lock().unwrap().journal.ajouter(ligne, JOURNAL_MAX);
    }

    /// Le journal nettoyé ; les lignes du début oubliées sont comptées.
    pub(crate) fn journal(&self) -> String {
        let v = self.vie.lock().unwrap();
        let mut out = String::with_capacity(v.journal.octets);
        if v.journal.perdues > 0 {
            out.push_str(&tr!(
                "[Binome] {} lignes du début ne sont plus gardées.\n",
                v.journal.perdues
            ));
        }
        for l in &v.journal.lignes {
            out.push_str(l);
            out.push('\n');
        }
        drop(v);
        resume::nettoyer(&out)
    }

    /// Ce qu'il faut en retenir.
    pub(crate) fn resume(&self) -> String {
        let bon = matches!(self.etat(), Etat::Reussie | Etat::Prete);
        resume::resumer(&self.journal(), bon)
    }

    pub(crate) fn code(&self) -> Option<i32> {
        self.vie.lock().unwrap().code
    }

    pub(crate) fn duree(&self) -> Duration {
        let finie = self.vie.lock().unwrap().duree;
        finie.unwrap_or_else(|| self.debut.elapsed())
    }

    /// Tel que l'interface le reçoit ; `montree` : l'id de la version servie.
    pub(super) fn json(&self, montree: Option<&str>) -> Value {
        let etat = self.etat();
        json!({
            "id": self.id,
            "recette": self.recette,
            "commande": self.definition.quoi(),
            "serveur": self.definition.serveur,
            "ecran": self.definition.ecran,
            "bureau": self.bureau(),
            "services": self.definition.est_compose(),
            "agent": self.agent.as_ref().map(Instance::cle),
            "etat": etat,
            "code": self.code(),
            "duree": self.duree().as_secs_f64(),
            "resume": etat.finie().then(|| self.resume()),
            "montree": montree,
        })
    }

    /// Attend que l'exécution finisse, ou que le serveur réponde ; `false`
    /// si `delai` passe avant.
    pub(crate) async fn attendre(&self, delai: Duration) -> bool {
        let mut etat = self.etat.subscribe();
        let vue = etat.wait_for(|e| e.finie() || *e == Etat::Prete);
        tokio::time::timeout(delai, vue).await.is_ok()
    }

    pub(super) async fn finie(&self) {
        let _ = self.etat.subscribe().wait_for(|e| e.finie()).await;
    }

    /// Son agent n'attend plus : il sera prévenu à la fin. `false` si elle
    /// vient de finir, sans que personne ne le lui dise.
    pub(super) fn prevenir_a_la_fin(&self) -> bool {
        self.prevenir.store(true, Ordering::SeqCst);
        !(self.etat().finie() && self.prevenir.swap(false, Ordering::SeqCst))
    }

    /// L'agent à qui dire la fin, une seule fois ; pas après un arrêt voulu.
    pub(super) fn a_prevenir(&self) -> Option<Instance> {
        let voulu = self.prevenir.swap(false, Ordering::SeqCst);
        self.agent
            .clone()
            .filter(|_| voulu && self.etat() != Etat::Arretee)
    }

    pub(super) fn finir(&self, etat: Etat, code: Option<i32>) {
        {
            let mut v = self.vie.lock().unwrap();
            v.code = code;
            v.duree = Some(self.debut.elapsed());
            v.cible = None;
            // Ferme leurs ports sur ce PC.
            v.services = None;
        }
        self.etat.send_replace(etat);
    }
}

/// Lance l'exécution dans sa propre tâche ; `avant` : la version à attendre
/// parce qu'elle tient encore le port.
pub(super) fn demarrer(
    room: Weak<Room>,
    e: Arc<Execution>,
    recettes: Recettes,
    avant: Option<Arc<Execution>>,
) {
    tokio::spawn(async move {
        let (etat, code) = vivre(&room, &e, &recettes, avant).await;
        e.finir(etat, code);
        if let Some(room) = room.upgrade() {
            room.recette_finie(&e);
        }
    });
}

async fn vivre(
    room: &Weak<Room>,
    e: &Arc<Execution>,
    recettes: &Recettes,
    avant: Option<Arc<Execution>>,
) -> (Etat, Option<i32>) {
    let mut arret = e.arret.subscribe();
    let preparation = async {
        if let Some(a) = avant {
            a.finie().await;
        }
        let room = room.upgrade().ok_or(tr!("Le projet est fermé."))?;
        let agent = e.agent.as_ref();
        if e.definition.est_compose() {
            let plan = room.plan_services(&e.definition, agent)?;
            return room
                .chat()
                .preparer_services(&e.recette, recettes, &plan, agent, false, |etape| {
                    e.noter(etape)
                })
                .await;
        }
        room.chat()
            .preparer_recette(
                recettes,
                &e.definition,
                agent,
                e.ailleurs.as_deref(),
                &room.ports_des_services(),
                |etape| e.noter(etape),
            )
            .await
    };
    let lancement = tokio::select! {
        _ = arret.wait_for(|a| *a) => return (Etat::Arretee, None),
        l = preparation => match l {
            Ok(l) => l,
            Err(texte) => {
                e.noter(&texte);
                return (Etat::Echouee, None);
            }
        },
    };
    let mut enfant = match ouvrir(&lancement) {
        Ok(enfant) => enfant,
        Err(erreur) => {
            e.noter(&tr!("Lancement impossible : {erreur}."));
            return (Etat::Echouee, None);
        }
    };
    {
        let mut v = e.vie.lock().unwrap();
        v.cible = lancement.cible.clone();
        v.domaines = lancement.domaines.clone();
        v.pc = lancement.retirer.is_none();
        v.bureau = lancement.bureau;
        v.services = lancement.services.clone();
    }
    let lecteurs = [
        suivre(e, &lancement.masque, enfant.stdout.take().expect("tube")),
        suivre(e, &lancement.masque, enfant.stderr.take().expect("tube")),
    ];
    e.etat.send_replace(Etat::EnCours);
    if let Some(room) = room.upgrade() {
        room.annoncer_recettes();
    }
    let pid = enfant.id();
    let fin = tokio::select! {
        _ = arret.wait_for(|a| *a) => (Etat::Arretee, None),
        s = enfant.wait() => {
            let code = s.ok().and_then(|s| s.code());
            let fermee = e.definition.ecran && e.etat() == Etat::Prete;
            let etat = match code {
                // L'humain a fermé sa fenêtre.
                Some(0) if fermee => Etat::Arretee,
                // Un serveur qui rend la main ne sert plus rien.
                Some(0) if !e.definition.serveur => Etat::Reussie,
                _ => Etat::Echouee,
            };
            (etat, code)
        }
        () = trop_long(room, e) => {
            e.noter(&trop(&e.definition));
            (Etat::TropLongue, None)
        }
    };
    let grace = if lancement.services.is_some() {
        GRACE_SERVICES
    } else {
        GRACE
    };
    fermer(&mut enfant, pid, grace, &lancement).await;
    for lecteur in lecteurs {
        let arreter = lecteur.abort_handle();
        if tokio::time::timeout(Duration::from_secs(2), lecteur)
            .await
            .is_err()
        {
            arreter.abort();
        }
    }
    fin
}

/// Ce que dit une recette arrêtée parce qu'elle a trop duré.
fn trop(r: &Recette) -> String {
    let delai = r.delai;
    if r.ecran {
        tr!("Aucune fenêtre en {delai} s : l'application en ouvre-t-elle une ?")
    } else if r.est_compose() {
        tr!("Les services ne sont pas prêts après {delai} s (« delai » de la recette).")
    } else if r.serveur {
        tr!("Aucune réponse de l'application en {delai} s : écoute-t-elle bien le port $PORT ?")
    } else {
        tr!("Arrêtée après {delai} s (« delai » de la recette).")
    }
}

/// Ce que Compose reçoit de l'environnement de Binome : de quoi se lancer et
/// joindre le moteur de conteneurs. Il remplace des variables dans ce qu'il
/// lit : le reste n'a pas à être à sa portée.
fn sert_a_compose(nom: &str) -> bool {
    const NOMS: [&str; 17] = [
        "PATH",
        "HOME",
        "USER",
        "LOGNAME",
        "LANG",
        "TMPDIR",
        "XDG_RUNTIME_DIR",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        "DBUS_SESSION_BUS_ADDRESS",
        "SSH_AUTH_SOCK",
        "REGISTRY_AUTH_FILE",
        "PODMAN_COMPOSE_PROVIDER",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        // Le faux moteur des tests.
        "BINOME_NODE",
    ];
    NOMS.contains(&nom)
        || ["DOCKER_", "CONTAINER_", "CONTAINERS_"]
            .iter()
            .any(|d| nom.starts_with(d))
        || ["HTTP_PROXY", "HTTPS_PROXY", "NO_PROXY", "ALL_PROXY"]
            .contains(&nom.to_ascii_uppercase().as_str())
}

/// Le programme, prêt à se lancer. `compose` : avec un environnement réduit.
fn commande(c: &AcpCommand, compose: bool) -> Command {
    let mut p = Command::new(&c.program);
    if compose {
        let gardees = std::env::vars_os();
        p.env_clear()
            .envs(gardees.filter(|(n, _)| n.to_str().is_some_and(sert_a_compose)));
    }
    p.args(&c.args).envs(c.env.iter().map(|(k, v)| (k, v)));
    p
}

fn ouvrir(l: &Lancement) -> std::io::Result<Child> {
    commande(&l.programme, l.compose)
        .current_dir(&l.dossier)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true)
        .spawn()
}

/// Rend la main quand la recette a trop duré : le délai pour une recette
/// qui finit, le temps de répondre pour un serveur (ensuite, jamais).
async fn trop_long(room: &Weak<Room>, e: &Arc<Execution>) {
    let delai = Duration::from_secs(e.definition.delai.into());
    let (cible, services) = (e.cible(), e.services());
    let projet = room.upgrade().map(|r| r.id.clone()).unwrap_or_default();
    let reponse = async {
        match (&cible, &services) {
            (Some(cible), _) => {
                while !apercu::repond(cible).await {
                    tokio::time::sleep(PAS).await;
                }
            }
            // Des services sans page : ils tournent tous.
            (None, Some(s)) => {
                while !s.debout(&projet).await {
                    tokio::time::sleep(PAS).await;
                }
            }
            (None, None) if e.bureau() => tokio::time::sleep(TIENT).await,
            (None, None) => std::future::pending().await,
        }
    };
    if tokio::time::timeout(delai, reponse).await.is_err() {
        return;
    }
    e.etat.send_replace(Etat::Prete);
    if let Some(room) = room.upgrade() {
        room.recette_prete(e);
    }
    std::future::pending().await
}

/// Arrête le programme et tout ce qu'il a lancé, puis retire son conteneur.
async fn fermer(enfant: &mut Child, pid: Option<u32>, grace: Duration, l: &Lancement) {
    signaler(pid, rustix::process::Signal::TERM);
    let _ = tokio::time::timeout(grace, enfant.wait()).await;
    signaler(pid, rustix::process::Signal::KILL);
    if let Some(c) = &l.retirer {
        jusqu_au_bout(commande(c, l.compose)).await;
    }
}

pub(crate) async fn retirer_conteneur(c: &AcpCommand) {
    jusqu_au_bout(commande(c, false)).await;
}

async fn jusqu_au_bout(mut retrait: Command) {
    let retrait = retrait
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .status();
    let _ = tokio::time::timeout(Duration::from_secs(20), retrait).await;
}

/// Envoie un signal au groupe du programme (il en est le chef).
pub(crate) fn signaler(pid: Option<u32>, signal: rustix::process::Signal) {
    let groupe = pid
        .and_then(|p| i32::try_from(p).ok())
        .and_then(rustix::process::Pid::from_raw);
    if let Some(groupe) = groupe {
        // Déjà fini : rien à arrêter.
        let _ = rustix::process::kill_process_group(groupe, signal);
    }
}

/// Recopie une sortie dans le journal, ligne par ligne, secrets masqués.
fn suivre(
    e: &Arc<Execution>,
    masque: &Arc<Masque>,
    sortie: impl AsyncRead + Send + Unpin + 'static,
) -> tokio::task::JoinHandle<()> {
    let (e, masque) = (Arc::clone(e), Arc::clone(masque));
    tokio::spawn(async move {
        let mut sortie = BufReader::new(sortie);
        let mut ligne = Vec::new();
        loop {
            ligne.clear();
            let mut bornee = (&mut sortie).take(LIGNE_MAX);
            match bornee.read_until(b'\n', &mut ligne).await {
                Ok(0) | Err(_) => return,
                Ok(_) => {
                    let texte = String::from_utf8_lossy(&ligne);
                    e.ligne(masque.mask(texte.trim_end_matches(['\n', '\r'])));
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::inst;

    #[tokio::test]
    async fn a_removal_is_over_when_it_returns() {
        let d = tempfile::tempdir().unwrap();
        let temoin = d.path().join("retire");
        let c = AcpCommand {
            program: "sh".into(),
            args: vec!["-c".into(), "sleep 0.1; : > \"$FAIT\"".into()],
            env: vec![("FAIT".into(), temoin.to_str().unwrap().into())],
        };
        retirer_conteneur(&c).await;
        assert!(temoin.exists());
    }

    #[test]
    fn compose_only_gets_what_it_needs() {
        for bon in [
            "PATH",
            "HOME",
            "DOCKER_HOST",
            "CONTAINERS_CONF",
            "CONTAINER_HOST",
            "https_proxy",
            "NO_PROXY",
        ] {
            assert!(sert_a_compose(bon), "{bon}");
        }
        for non in [
            "",
            "ANTHROPIC_API_KEY",
            "GITHUB_TOKEN",
            "COMPOSE_FILE",
            "COMPOSE_PROFILES",
            "MON_PATH",
            "path",
        ] {
            assert!(!sert_a_compose(non), "{non}");
        }
        let c = AcpCommand {
            program: "x".into(),
            args: vec!["a".into()],
            env: vec![("CLE".into(), "v".into())],
        };
        let noms = |compose| -> Vec<String> {
            let p = commande(&c, compose);
            let env = p.as_std().get_envs();
            env.map(|(n, _)| n.to_string_lossy().into_owned()).collect()
        };
        assert_eq!(noms(false), ["CLE"], "le reste s'hérite");
        assert!(noms(true).iter().all(|n| n == "CLE" || sert_a_compose(n)));
        assert!(noms(true).contains(&"PATH".to_string()));
    }

    #[test]
    fn a_recipe_that_takes_too_long_says_what_was_expected() {
        let r = |ecran, compose: &str, serveur| Recette {
            delai: 7,
            ecran,
            compose: compose.into(),
            serveur,
            ..Recette::default()
        };
        for (r, dit) in [
            (r(true, "", true), "Aucune fenêtre en 7 s"),
            (
                r(false, "c", true),
                "Les services ne sont pas prêts après 7 s",
            ),
            (r(false, "", true), "Aucune réponse de l'application en 7 s"),
            (r(false, "", false), "Arrêtée après 7 s"),
        ] {
            assert!(trop(&r).starts_with(dit), "{dit}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_recipe_that_shows_nothing_is_never_said_ready() {
        for (bureau, attendu) in [(false, Etat::Preparation), (true, Etat::Prete)] {
            let r = Recette {
                delai: 60,
                ..Recette::default()
            };
            let e = Execution::nouvelle("x", r, None, None);
            e.vie.lock().unwrap().bureau = bureau;
            let salle = Weak::new();
            let attente = tokio::time::timeout(Duration::from_secs(59), trop_long(&salle, &e));
            assert!(attente.await.is_err());
            assert_eq!(e.etat(), attendu, "sur le bureau : {bureau}");
        }
    }

    #[test]
    fn the_log_keeps_the_end_and_counts_what_it_lost() {
        let mut j = Journal::default();
        for i in 0..5 {
            j.ajouter(format!("l{i}"), 6);
        }
        assert_eq!((j.perdues, j.octets), (3, 6));
        assert_eq!(j.lignes, ["l3", "l4"]);
        j.ajouter("une ligne bien trop longue".into(), 6);
        assert_eq!(j.lignes.len(), 1, "la dernière ligne reste toujours");
        assert_eq!((j.perdues, j.octets), (5, 27));
    }

    #[test]
    fn an_execution_says_where_it_is() {
        let d: Recette = serde_json::from_value(json!({ "commande": "x" })).unwrap();
        let e = Execution::nouvelle("a", d, None, None);
        assert!(!e.sur_le_pc(), "on ne le sait qu'au lancement");
        assert!(!e.arretee());
        e.arreter();
        assert!(e.arretee());
        // Le temps passe jusqu'à la fin, puis s'arrête.
        std::thread::sleep(Duration::from_millis(5));
        assert!(e.duree() >= Duration::from_millis(5));
        e.finir(Etat::Arretee, None);
        let duree = e.duree();
        std::thread::sleep(Duration::from_millis(2));
        assert_eq!(e.duree(), duree);
        // Le journal dit ce qu'il a oublié, et seulement alors.
        e.ligne("a".repeat(100));
        assert!(!e.journal().contains("[Binome]"));
        e.ligne("b".repeat(JOURNAL_MAX));
        assert!(
            e.journal()
                .starts_with("[Binome] 1 lignes du début ne sont plus gardées."),
        );
    }

    #[test]
    fn an_agent_is_told_once() {
        let d: Recette = serde_json::from_value(json!({ "commande": "x" })).unwrap();
        let e = Execution::nouvelle("a", d.clone(), Some(&inst("a1")), None);
        assert_eq!(e.a_prevenir(), None, "il attend encore");
        assert!(e.prevenir_a_la_fin());
        e.finir(Etat::Echouee, Some(2));
        assert_eq!(e.a_prevenir().as_deref(), Some("a1"));
        assert_eq!(e.a_prevenir(), None);
        assert!(!e.prevenir_a_la_fin(), "déjà finie : il lit le résultat");
        // Un arrêt voulu ne réveille personne.
        let e = Execution::nouvelle("a", d, Some(&inst("a1")), None);
        assert!(e.prevenir_a_la_fin());
        e.finir(Etat::Arretee, None);
        assert_eq!(e.a_prevenir(), None);
    }

    #[test]
    fn only_a_dismissed_failure_becomes_stopped() {
        let d: Recette = serde_json::from_value(json!({ "commande": "x" })).unwrap();
        let e = Execution::nouvelle("a", d, None, None);
        e.oublier_echec();
        assert_eq!(e.etat(), Etat::Preparation);
        for etat in [Etat::Echouee, Etat::TropLongue] {
            e.finir(etat, None);
            e.oublier_echec();
            assert_eq!(e.etat(), Etat::Arretee);
        }
        e.finir(Etat::Reussie, Some(0));
        e.oublier_echec();
        assert_eq!(e.etat(), Etat::Reussie);
    }
}
