//! L'accès depuis un autre appareil (`docs/acces-distant.md`) : fermé tant
//! que l'humain ne l'active pas, en HTTPS seulement, et réservé aux appareils
//! qu'il a associés.
//!
//! Une requête est locale (le PC lui-même, avec le jeton du moteur) ou
//! distante (le nom du PC, avec le jeton d'un appareil) : jamais un mélange
//! des deux.

pub(crate) mod apercus;
pub(crate) mod api;
mod certificat;
mod tailscale;

use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, Method, header};
use axum::response::Response;
use binome_langue::{dire, texte, tr};
use binome_store::Store;
use binome_store::acces::{AccesDistant, Appareil, Mode, trouver};
use futures_util::{StreamExt, stream};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::net::TcpListener;
use tokio::sync::broadcast;
use tokio::task::JoinSet;

use crate::security::is_local_authority;
use crate::{ApiError, AppState};
use apercus::Emplacements;

/// D'où vient une requête.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Provenance {
    /// Le navigateur du PC.
    Local,
    /// Un autre appareil, par le nom du PC.
    Distante,
}

/// Marque une requête reçue par le réseau : elle n'est jamais locale, quoi
/// que dise son `Host`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ParReseau;

/// Vrai si la requête ne vient pas directement du PC : reçue par le réseau, ou
/// transmise par un relais (Tailscale Serve), qui signe ce qu'il transmet.
pub(crate) fn de_l_exterieur(req: &Request) -> bool {
    req.extensions().get::<ParReseau>().is_some() || req.headers().contains_key(RELAIS)
}

/// L'en-tête qu'un relais ajoute.
const RELAIS: &str = "x-forwarded-for";

/// Se termine quand une connexion doit s'arrêter ([`Acces::coupure`]).
pub(crate) type Coupure = futures_util::future::BoxFuture<'static, ()>;

/// Arrête la réponse `r` quand `coupure` se termine : une erreur, pour qu'une
/// réponse coupée ne passe pas pour complète.
pub(crate) fn jusqu_a(coupure: Coupure, r: Response) -> Response {
    r.map(|corps| {
        let etat = Some((corps.into_data_stream(), coupure));
        Body::from_stream(stream::unfold(etat, |etat| async move {
            let (mut corps, mut coupure) = etat?;
            tokio::select! {
                biased;
                () = &mut coupure => Some((Err(axum::Error::new(tr!("accès coupé"))), None)),
                m = corps.next() => Some((m?, Some((corps, coupure)))),
            }
        }))
    })
}

/// L'appareil qui a présenté son jeton.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Associe(pub(crate) String);

/// Un code d'association vit cinq minutes, et sert une fois.
const VIE_CODE: Duration = Duration::from_secs(5 * 60);
/// Essais faux avant d'abandonner le code.
const ESSAIS: u8 = 10;
/// Sans 0, 1, I ni O, qui se confondent.
const ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";

/// Après un démarrage où l'accès n'a pas pu s'ouvrir : le premier nouvel essai,
/// puis de moins en moins souvent, jusqu'à ce délai.
const REPRISE: Duration = Duration::from_secs(1);
const REPRISE_MAX: Duration = Duration::from_secs(60);

fn delai_suivant(delai: Duration) -> Duration {
    (delai * 2).min(REPRISE_MAX)
}

/// L'erreur à écrire au journal : un nouvel essai qui rate pareil ne le remplit pas.
fn a_journaliser<'a>(dite: Option<&String>, erreur: Option<&'a String>) -> Option<&'a String> {
    erreur.filter(|e| dite != Some(e))
}

struct Code {
    code: String,
    fin: Instant,
    essais: u8,
    /// L'appareil associé par ce code sera au propriétaire.
    proprietaire: bool,
    /// Qui l'a demandé ; `None` : la machine même.
    auteur: Option<Associe>,
}

/// Cet auteur peut-il changer qui a accès ? La machine même, toujours.
fn peut_associer(appareils: &[Appareil], auteur: Option<&Associe>) -> bool {
    auteur.is_none_or(|Associe(id)| appareils.iter().any(|a| &a.id == id && a.proprietaire))
}

fn nouveau_code() -> String {
    let mut code = String::new();
    // Les octets 6 et 8 d'un UUID ne sont pas tout à fait au hasard.
    for (i, o) in uuid::Uuid::new_v4().as_bytes().iter().enumerate() {
        if i != 6 && i != 8 && code.len() < 10 {
            code.push(ALPHABET[usize::from(o & 31)] as char);
        }
    }
    code
}

/// L'accès tel qu'il est ouvert.
pub(crate) struct Actif {
    nom: String,
    port: u16,
    port_cartes: u16,
    pub(crate) emplacements: Emplacements,
}

impl Actif {
    fn hote(&self, port: u16) -> String {
        format!("{}:{port}", self.nom)
    }

    /// Son nom est-il une simple adresse IP ?
    pub(crate) fn par_adresse(&self) -> bool {
        self.nom.parse::<IpAddr>().is_ok()
    }

    /// L'origine de l'interface.
    pub(crate) fn origine(&self) -> String {
        self.origine_de(self.port)
    }

    fn origine_de(&self, port: u16) -> String {
        format!("https://{}", self.hote(port))
    }

    pub(crate) fn origine_cartes(&self) -> String {
        self.origine_de(self.port_cartes)
    }

    /// Les origines que la page de Binome peut mettre dans un cadre.
    pub(crate) fn cadres(&self) -> String {
        let ports = std::iter::once(self.port_cartes).chain(self.emplacements.ports());
        ports.map(|p| format!(" {}", self.origine_de(p))).collect()
    }
}

/// L'état de l'accès distant, dans le moteur.
pub(crate) struct Acces {
    actif: RwLock<Option<Arc<Actif>>>,
    erreur: Mutex<Option<String>>,
    code: Mutex<Option<Code>>,
    /// Ce que dit `appareils.json`, ou pourquoi il est illisible.
    appareils: Mutex<Result<Vec<Appareil>, String>>,
    /// L'appareil à déconnecter ; `None` : tous.
    coupures: broadcast::Sender<Option<String>>,
    /// Ce qui écoute sur les ports de l'accès.
    ecoutes: Mutex<JoinSet<()>>,
    /// Tenu tant qu'un réglage s'applique : Tailscale peut être lent, et deux
    /// réglages mêlés laisseraient ouvert un accès que l'humain a fermé.
    reglage: tokio::sync::Mutex<()>,
}

fn maintenant() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_default()
}

impl Acces {
    pub(crate) fn new(store: &Store) -> Self {
        Self {
            actif: RwLock::default(),
            erreur: Mutex::default(),
            code: Mutex::default(),
            appareils: Mutex::new(store.appareils().map_err(|e| e.to_string())),
            coupures: broadcast::channel(16).0,
            ecoutes: Mutex::default(),
            reglage: tokio::sync::Mutex::default(),
        }
    }

    pub(crate) fn actif(&self) -> Option<Arc<Actif>> {
        self.actif.read().unwrap().clone()
    }

    /// Ferme l'accès aussitôt et coupe toutes les connexions des appareils.
    fn fermer(&self) {
        let ancien = self.actif.write().unwrap().take();
        self.ecoutes.lock().unwrap().abort_all();
        if ancien.is_some() {
            let _ = self.coupures.send(None);
        }
    }

    /// Attend que la connexion de cet appareil doive s'arrêter : il est
    /// révoqué, ou l'accès se ferme. Celle du PC (`None`) ne s'arrête jamais.
    ///
    /// `None` : c'est déjà le cas. L'abonnement précède la vérification, sinon
    /// une révocation faite entre les deux passerait inaperçue.
    pub(crate) fn coupure(&self, appareil: Option<Associe>) -> Option<Coupure> {
        let Some(Associe(id)) = appareil else {
            return Some(Box::pin(std::future::pending()));
        };
        let mut coupures = self.coupures.subscribe();
        if !self.admet(&id) {
            return None;
        }
        Some(Box::pin(async move {
            while matches!(coupures.recv().await, Ok(Some(autre)) if autre != id) {}
        }))
    }

    /// Attend que l'accès se ferme ; `None` : il l'est déjà.
    pub(crate) fn fermeture(&self) -> Option<Coupure> {
        let mut coupures = self.coupures.subscribe();
        self.actif()?;
        Some(Box::pin(async move {
            while matches!(coupures.recv().await, Ok(Some(_))) {}
        }))
    }

    /// Cet appareil est-il encore associé, et l'accès ouvert ?
    pub(crate) fn admet(&self, id: &str) -> bool {
        let appareils = self.appareils.lock().unwrap();
        self.actif().is_some()
            && appareils
                .as_ref()
                .is_ok_and(|l| l.iter().any(|a| a.id == id))
    }

    /// Ce que cet appareil peut faire maintenant ; `None` : il n'est plus
    /// associé. La machine même (`appareil` absent) peut tout.
    pub(crate) fn droits(&self, appareil: Option<&Associe>) -> Option<Droits> {
        let Some(Associe(id)) = appareil else {
            return Some(Droits::TOUS);
        };
        let appareils = self.appareils.lock().unwrap();
        let a = appareils.as_ref().ok()?.iter().find(|a| &a.id == id)?;
        Some(a.into())
    }

    /// Cette connexion peut-elle porter un terminal ? Depuis le PC, oui.
    pub(crate) fn permet_terminal(&self, appareil: Option<&Associe>) -> bool {
        self.droits(appareil).is_some_and(|d| d.terminal)
    }

    /// D'où vient une requête reçue sur le port de l'interface ; `None` : elle
    /// est refusée. Une autre page ouverte dans le navigateur se trahit par
    /// son `Origin`.
    pub(crate) fn provenance(&self, h: &HeaderMap, de_l_exterieur: bool) -> Option<Provenance> {
        let (p, attendue) = self.juger(h, de_l_exterieur, |a| a.port)?;
        let origine = h.get(header::ORIGIN).map(|v| v.to_str().unwrap_or("?"));
        let permise = origine.is_none_or(|o| match attendue {
            Some(attendue) => o == attendue,
            None => o.strip_prefix("http://").is_some_and(is_local_authority),
        });
        permise.then_some(p)
    }

    /// De même pour l'origine des cartes ; une carte isolée s'annonce sous
    /// l'origine « null » : `Origin` n'y dit rien d'utile.
    pub(crate) fn provenance_carte(
        &self,
        h: &HeaderMap,
        de_l_exterieur: bool,
    ) -> Option<Provenance> {
        let (p, _) = self.juger(h, de_l_exterieur, |a| a.port_cartes)?;
        Some(p)
    }

    /// Juge d'après `Host` ; au loin, rend aussi l'origine de ce port.
    fn juger(
        &self,
        h: &HeaderMap,
        de_l_exterieur: bool,
        port: impl Fn(&Actif) -> u16,
    ) -> Option<(Provenance, Option<String>)> {
        let hote = h.get(header::HOST).map(|v| v.to_str().unwrap_or("?"));
        if hote.is_none_or(is_local_authority) {
            return (!de_l_exterieur).then_some((Provenance::Local, None));
        }
        let actif = self.actif()?;
        let port = port(&actif);
        hote?
            .eq_ignore_ascii_case(&actif.hote(port))
            .then(|| (Provenance::Distante, Some(actif.origine_de(port))))
    }

    /// L'appareil de ce jeton, noté comme vu.
    pub(crate) fn appareil(&self, store: &Store, jeton: &str) -> Option<Appareil> {
        let mut garde = self.appareils.lock().unwrap();
        let liste = garde.as_mut().ok()?;
        let id = trouver(liste, jeton)?.id.clone();
        let a = liste.iter_mut().find(|a| a.id == id)?;
        let (vu, maintenant) = (a.vu_le.take(), maintenant());
        // À la minute près : le fichier ne s'écrit pas à chaque requête.
        let meme_minute = vu.as_deref().and_then(|v| v.get(..16)) == maintenant.get(..16);
        a.vu_le = Some(if meme_minute {
            vu.unwrap_or_default()
        } else {
            maintenant
        });
        let a = a.clone();
        if !meme_minute && let Err(e) = store.garder_appareils(liste) {
            tracing::warn!("appareils non enregistrés : {e}");
        }
        Some(a)
    }

    pub(crate) fn appareils(&self) -> Result<Vec<Appareil>, String> {
        self.appareils.lock().unwrap().clone()
    }

    /// Change la liste des appareils et l'enregistre ; rien ne change si
    /// l'écriture échoue.
    fn changer<T>(
        &self,
        store: &Store,
        f: impl FnOnce(&mut Vec<Appareil>) -> T,
    ) -> Result<T, String> {
        let mut garde = self.appareils.lock().unwrap();
        let mut liste = garde.clone()?;
        let r = f(&mut liste);
        store.garder_appareils(&liste).map_err(|e| e.to_string())?;
        *garde = Ok(liste);
        Ok(r)
    }

    /// De même, au nom d'un appareil. Son droit se revérifie ici : il a pu le
    /// perdre depuis que sa demande est entrée.
    fn changer_par<T>(
        &self,
        store: &Store,
        auteur: Option<&Associe>,
        f: impl FnOnce(&mut Vec<Appareil>) -> T,
    ) -> Result<T, ApiError> {
        self.changer(store, |l| peut_associer(l, auteur).then(|| f(l)))
            .map_err(ApiError::Unavailable)?
            .ok_or_else(|| ApiError::Forbidden(dire(AU_PROPRIETAIRE).into()))
    }

    /// Un nouveau code ; le précédent ne vaut plus rien.
    fn demander_code(&self, proprietaire: bool, auteur: Option<Associe>) -> String {
        let code = nouveau_code();
        *self.code.lock().unwrap() = Some(Code {
            code: code.clone(),
            fin: Instant::now() + VIE_CODE,
            essais: 0,
            proprietaire,
            auteur,
        });
        code
    }

    /// Consomme le code s'il est bon, et le rend.
    fn accepter(&self, saisi: &str) -> Option<Code> {
        let saisi: String = saisi
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_uppercase())
            .collect();
        let mut garde = self.code.lock().unwrap();
        let c = garde.as_mut()?;
        let reste = c.fin.saturating_duration_since(Instant::now());
        let bon = !reste.is_zero() && c.code == saisi;
        c.essais += 1;
        let fini = if bon || c.essais >= ESSAIS {
            garde.take()
        } else {
            None
        };
        fini.filter(|_| bon)
    }
}

/// Ce que l'humain a permis de plus à un appareil.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Droits {
    pub(crate) reglages: bool,
    pub(crate) terminal: bool,
    /// L'appareil du propriétaire a aussi les deux autres droits.
    pub(crate) proprietaire: bool,
}

impl Droits {
    const TOUS: Self = Self {
        reglages: true,
        terminal: true,
        proprietaire: true,
    };
}

/// Le refus de ce qui ouvre la porte à d'autres.
const AU_PROPRIETAIRE: &str = texte!(
    "Cela se fait seulement sur la machine où tourne Binome, ou depuis un appareil de son propriétaire."
);

impl From<&Appareil> for Droits {
    fn from(a: &Appareil) -> Self {
        Droits {
            reglages: a.reglages || a.proprietaire,
            terminal: a.terminal || a.proprietaire,
            proprietaire: a.proprietaire,
        }
    }
}

/// Ce qu'un appareil n'a pas le droit de faire ; `None` : permis. `route` est
/// le motif de la route, pas l'adresse demandée.
pub(crate) fn interdit(methode: &Method, route: &str, droits: Droits) -> Option<&'static str> {
    // Fermer l'accès de loin couperait celui qui le demande, sans retour.
    let regler_l_acces = route == "/api/acces" && methode != Method::GET;
    if regler_l_acces || route == "/api/captures" || route.ends_with("/mcp") {
        return Some(tr!(
            "Cela se fait seulement sur la machine où tourne Binome."
        ));
    }
    if droits.proprietaire {
        return None;
    }
    // Ce qui ouvre la porte à d'autres (un PC relié reçoit les fichiers des
    // projets), ou lance un programme hors conteneur.
    let a_lui_seul = route.starts_with("/api/acces")
        || route.starts_with("/api/machines")
        // Le courrier et les fichiers de l'humain.
        || route.starts_with("/api/services")
        || route == "/api/serveurs-mcp/essai"
        || route == "/api/plugins/dossier"
        || route.contains("/harnesses/{id}/installation")
        || route.contains("/harnesses/{id}/connexion");
    if a_lui_seul {
        return Some(dire(AU_PROPRIETAIRE));
    }
    if route.contains("/terminal") {
        return (!droits.terminal).then_some(
            tr!("Cet appareil ne peut pas ouvrir de terminal. Permets-le dans Réglages, « Accès depuis un téléphone », sur la machine où tourne Binome ou sur un appareil à toi."),
        );
    }
    let lecture = methode == Method::GET;
    let reglage = match route {
        // Les dossiers du PC, pour en partager un.
        "/api/folders" => true,
        // Il dit ce que fait le PC, au-delà des projets.
        "/api/diagnostic" => true,
        r if r.starts_with("/api/journal-technique") || r.starts_with("/api/place") => true,
        "/api/projects/{id}" => methode == Method::DELETE,
        r => {
            !lecture
                && [
                    "/api/settings",
                    "/api/projects/{id}/settings",
                    // Qui a cette adresse lance le flux sans être associé.
                    "/api/projects/{id}/flux/{flux}/adresse",
                    "/api/secrets",
                    "/api/github",
                    // Les clés des modèles d'images, et leur essai.
                    "/api/images",
                    "/api/sauvegardes",
                    "/api/mises-a-jour",
                    "/api/voix/modeles",
                    "/api/voix/outils",
                    // Un projet, des rôles venus d'ailleurs.
                    "/api/importer",
                    "/api/partage/importer",
                    "/api/plugins",
                    "/api/projects/{id}/plugins",
                ]
                .iter()
                .any(|p| r.starts_with(p))
        }
    };
    (reglage && !droits.reglages).then_some(
        tr!("Cet appareil ne peut pas changer les réglages. Permets-le dans Réglages, « Accès depuis un téléphone », sur la machine où tourne Binome ou sur un appareil à toi."),
    )
}

/// Parmi les adresses de la machine (carte réseau, adresse), celles d'un
/// réseau privé où un téléphone peut être : pas les ponts des conteneurs ni des
/// machines virtuelles.
fn privees(toutes: impl IntoIterator<Item = (String, IpAddr)>) -> Vec<String> {
    const PONTS: [&str; 5] = ["docker", "podman", "br-", "cni", "virbr"];
    toutes
        .into_iter()
        .filter(|(carte, _)| !PONTS.iter().any(|p| carte.starts_with(p)))
        .filter(|(_, ip)| binome_store::acces::est_privee(*ip))
        .map(|(_, ip)| ip.to_string())
        .collect()
}

impl AppState {
    /// Les ports de l'accès : l'interface, les cartes, puis un par aperçu.
    fn ports_acces(&self, r: &AccesDistant) -> Result<Vec<u16>, String> {
        let port = Some(self.port()).filter(|p| *p != 0);
        let (Some(port), Some(cartes)) = (port, self.origine().port()) else {
            return Err(tr!("le moteur n'a pas fini de démarrer").into());
        };
        let mut ports = vec![port, cartes];
        for i in 1..=u16::from(r.apercus) {
            ports.push(cartes.checked_add(i).ok_or(tr!("il manque des ports"))?);
        }
        Ok(ports)
    }

    /// Ouvre l'accès distant au démarrage, s'il est permis. S'il ne peut pas
    /// encore s'ouvrir (la machine n'a pas son adresse, un port se libère), il
    /// s'ouvrira de lui-même plus tard.
    pub async fn appliquer_acces(&self) {
        let _seul = self.acces().reglage.lock().await;
        self.appliquer_reglages().await;
        if self.acces().erreur.lock().unwrap().is_some() {
            tokio::spawn(self.clone().reessayer());
        }
    }

    /// Réessaie jusqu'à ce que l'accès soit ouvert, ou que l'humain le ferme.
    async fn reessayer(self) {
        let mut delai = REPRISE;
        loop {
            tokio::time::sleep(delai).await;
            delai = delai_suivant(delai);
            let _seul = self.acces().reglage.lock().await;
            let voulu = self.store().settings().is_ok_and(|s| s.remote.actif);
            if !voulu || self.acces().actif().is_some() {
                return;
            }
            self.appliquer_reglages().await;
        }
    }

    /// Ouvre ou ferme l'accès selon les réglages, pour qui tient `reglage`. Un
    /// échec se lit dans l'état ; l'accès reste alors fermé.
    async fn appliquer_reglages(&self) {
        let reglages = match self.store().settings() {
            Ok(s) => s.remote,
            Err(_) => return,
        };
        self.acces().fermer();
        let erreur = if reglages.actif {
            self.ouvrir(&reglages).await.err()
        } else {
            None
        };
        let mut dite = self.acces().erreur.lock().unwrap();
        if let Some(e) = a_journaliser(dite.as_ref(), erreur.as_ref()) {
            tracing::warn!("accès distant fermé : {e}");
        }
        *dite = erreur;
    }

    async fn ouvrir(&self, reglages: &AccesDistant) -> Result<(), String> {
        let (actif, ecoutes) = self.ouvrir_acces(reglages).await?;
        tracing::info!(adresse = %actif.origine(), "accès distant ouvert");
        *self.acces().ecoutes.lock().unwrap() = ecoutes;
        *self.acces().actif.write().unwrap() = Some(Arc::new(actif));
        Ok(())
    }

    /// Un échec arrête aussi les écoutes déjà ouvertes : elles vont ensemble.
    async fn ouvrir_acces(&self, r: &AccesDistant) -> Result<(Actif, JoinSet<()>), String> {
        let ports = self.ports_acces(r)?;
        let emplacements = Emplacements::new(ports[2..].to_vec());
        let mut ecoutes = JoinSet::new();
        let apercu = |i: usize| apercus::router(self.clone(), i);
        match r.mode {
            // Tailscale Serve relaie vers le PC : seuls les aperçus ont
            // besoin de ports en plus.
            Mode::Tailscale => {
                for (i, port) in ports[2..].iter().enumerate() {
                    let l = attacher((Ipv4Addr::LOCALHOST, *port).into()).await?;
                    let app = apercu(i);
                    ecoutes.spawn(async move {
                        let _ = axum::serve(l, app).await;
                    });
                }
            }
            Mode::Certificat => {
                let ip: IpAddr = r.nom.parse().map_err(|_| tr!("adresse IP attendue"))?;
                let tls = certificat::serveur(self.store().root(), ip)?;
                let apps = [
                    crate::router(self.clone()),
                    crate::cartes::origine::router(self.clone()),
                ];
                let apps = apps.into_iter().chain((0..).map(apercu));
                for (port, app) in ports.iter().zip(apps) {
                    let l = attacher((ip, *port).into()).await?;
                    ecoutes.spawn(servir_tls(l, tls.clone(), app));
                }
            }
        }
        let actif = Actif {
            nom: r.nom.clone(),
            port: ports[0],
            port_cartes: ports[1],
            emplacements,
        };
        Ok((actif, ecoutes))
    }
}

/// Une écoute arrêtée ne lâche pas son port tout de suite, et un programme lancé
/// à ce moment le retient jusqu'à ce qu'il démarre pour de bon : on insiste une
/// seconde avant de le dire pris.
async fn attacher(adresse: SocketAddr) -> Result<TcpListener, String> {
    let insister = async {
        loop {
            match TcpListener::bind(adresse).await {
                Err(e) if e.kind() == ErrorKind::AddrInUse => {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                fini => return fini,
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(1), insister)
        .await
        .unwrap_or_else(|_| Err(ErrorKind::AddrInUse.into()))
        .map_err(|e| tr!("impossible d'écouter sur {adresse} : {e}"))
}

/// Sert `app` en HTTPS ; ses requêtes sont marquées [`ParReseau`].
async fn servir_tls(l: TcpListener, tls: Arc<rustls::ServerConfig>, app: Router) {
    let app = app.layer(axum::Extension(ParReseau));
    let _ = axum::serve(certificat::Ecoute::new(l, tls), app).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn acces() -> (tempfile::TempDir, Store, Acces) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let a = Acces::new(&store);
        (dir, store, a)
    }

    fn ouvrir(a: &Acces) {
        *a.actif.write().unwrap() = Some(Arc::new(Actif {
            nom: "pc.exemple.ts.net".into(),
            port: 7070,
            port_cartes: 7071,
            emplacements: Emplacements::new(vec![7072, 7073]),
        }));
    }

    #[test]
    fn un_nom_n_est_pas_une_adresse() {
        for (nom, adresse) in [("pc.exemple.ts.net", false), ("192.168.1.4", true)] {
            let a = Actif {
                nom: nom.into(),
                port: 1,
                port_cartes: 2,
                emplacements: Emplacements::new(vec![]),
            };
            assert_eq!(a.par_adresse(), adresse, "{nom}");
        }
    }

    fn entetes(liste: &[(&'static str, &'static str)]) -> HeaderMap {
        liste
            .iter()
            .map(|(n, v)| (n.parse().unwrap(), HeaderValue::from_static(v)))
            .collect()
    }

    #[test]
    fn un_terminal_se_permet_appareil_par_appareil() {
        let (_d, s, a) = acces();
        let appareil = |id: &str, terminal| {
            let mut a = Appareil::nouveau(id, "x", "j", "2026-01-01T00:00:00Z");
            a.terminal = terminal;
            a.proprietaire = id == "4";
            a
        };
        let ids = [("1", true), ("2", false), ("4", false)];
        a.changer(&s, |l| *l = ids.map(|(id, t)| appareil(id, t)).into())
            .unwrap();
        let permis = |id: &str| a.permet_terminal(Some(&Associe(id.into())));
        assert!(a.permet_terminal(None), "depuis le PC");
        assert!(permis("1") && !permis("2") && !permis("3") && permis("4"));
        let sien = Droits::from(&appareil("4", false));
        assert!(sien.reglages && sien.terminal && sien.proprietaire);
        assert_eq!(Droits::from(&appareil("2", false)), Droits::default());
    }

    #[test]
    fn une_requete_est_locale_ou_distante_jamais_les_deux() {
        let (_d, _s, a) = acces();
        let pc = entetes(&[("host", "127.0.0.1:7070")]);
        let loin = entetes(&[("host", "PC.exemple.ts.net:7070")]);
        assert_eq!(a.provenance(&pc, false), Some(Provenance::Local));
        assert_eq!(
            a.provenance(&HeaderMap::new(), false),
            Some(Provenance::Local)
        );
        assert_eq!(a.provenance(&loin, false), None, "fermé par défaut");
        ouvrir(&a);
        assert_eq!(a.provenance(&loin, false), Some(Provenance::Distante));
        assert_eq!(a.provenance(&loin, true), Some(Provenance::Distante));
        assert_eq!(
            a.provenance(&pc, true),
            None,
            "venue du réseau, elle n'est pas locale"
        );
        for (hote, origine, attendu) in [
            (
                "pc.exemple.ts.net:7070",
                "https://pc.exemple.ts.net:7070",
                Some(Provenance::Distante),
            ),
            (
                "pc.exemple.ts.net:7070",
                "http://pc.exemple.ts.net:7070",
                None,
            ),
            (
                "pc.exemple.ts.net:7070",
                "https://pc.exemple.ts.net:7071",
                None,
            ),
            ("pc.exemple.ts.net:7070", "http://localhost:7070", None),
            (
                "pc.exemple.ts.net:7071",
                "https://pc.exemple.ts.net:7071",
                None,
            ),
            ("pc.exemple.ts.net", "https://pc.exemple.ts.net", None),
            ("mal.exemple:7070", "https://mal.exemple:7070", None),
        ] {
            let h = entetes(&[("host", hote), ("origin", origine)]);
            assert_eq!(a.provenance(&h, false), attendu, "{hote} {origine}");
        }
        let carte = entetes(&[("host", "pc.exemple.ts.net:7071")]);
        assert_eq!(
            a.provenance_carte(&carte, false),
            Some(Provenance::Distante)
        );
        assert_eq!(a.provenance_carte(&loin, false), None);
        let isolee = entetes(&[("host", "pc.exemple.ts.net:7071"), ("origin", "null")]);
        assert_eq!(
            a.provenance_carte(&isolee, false),
            Some(Provenance::Distante)
        );
        for (origine, attendu) in [
            ("http://localhost:5173", Some(Provenance::Local)),
            ("https://localhost:7070", None),
            ("http://mal.exemple", None),
            ("https://pc.exemple.ts.net:7070", None),
            ("null", None),
        ] {
            let h = entetes(&[("host", "127.0.0.1:7070"), ("origin", origine)]);
            assert_eq!(a.provenance(&h, false), attendu, "{origine}");
        }
    }

    #[test]
    fn seules_les_adresses_privees_sont_proposees() {
        let toutes = [
            ("lo", "127.0.0.1"),
            ("wlan0", "192.168.1.20"),
            ("eth0", "8.8.8.8"),
            ("br0", "10.0.0.3"),
            ("docker0", "172.17.0.1"),
            ("podman1", "10.88.0.1"),
            ("br-1a2b", "172.18.0.1"),
            ("virbr0", "192.168.122.1"),
        ];
        assert_eq!(
            privees(toutes.map(|(c, ip)| (c.into(), ip.parse().unwrap()))),
            ["192.168.1.20", "10.0.0.3"]
        );
    }

    /// Une révocation faite après la lecture du jeton, avant l'abonnement,
    /// n'est annoncée à personne : c'est à l'abonnement de la voir.
    #[tokio::test]
    async fn une_connexion_ne_commence_pas_apres_la_revocation() {
        use futures_util::FutureExt;
        let (_d, store, a) = acces();
        let tel = || Some(Associe("1".into()));
        a.changer(&store, |l| {
            l.push(Appareil::nouveau("1", "Tel", "j", ""));
            l.push(Appareil::nouveau("2", "Tablette", "k", ""));
        })
        .unwrap();
        assert!(a.coupure(tel()).is_none(), "l'accès est fermé");
        assert_eq!(a.coupure(None).unwrap().now_or_never(), None, "le PC");
        ouvrir(&a);
        let mut ouverte = a.coupure(tel()).unwrap();
        a.coupures.send(Some("2".into())).unwrap();
        assert_eq!((&mut ouverte).now_or_never(), None, "un autre appareil");
        a.coupures.send(Some("1".into())).unwrap();
        assert_eq!(ouverte.now_or_never(), Some(()));
        let ouverte = a.coupure(tel()).unwrap();
        a.coupures.send(None).unwrap();
        assert_eq!(ouverte.now_or_never(), Some(()), "l'accès se ferme");
        a.changer(&store, |l| l.retain(|a| a.id != "1")).unwrap();
        assert!(a.coupure(tel()).is_none(), "révoqué");
        assert!(a.coupure(Some(Associe("2".into()))).is_some());
    }

    #[tokio::test]
    async fn un_port_lache_un_peu_tard_est_attendu_pas_un_port_pris() {
        let pris = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let adresse = pris.local_addr().unwrap();
        let e = attacher(adresse).await.unwrap_err();
        assert!(e.contains("impossible d'écouter"), "{e}");
        // Une adresse qui n'est pas au PC : rien à attendre.
        let e = attacher(([192, 0, 2, 1], 0).into()).await.unwrap_err();
        assert!(!e.contains("in use"), "{e}");
        let lacher = async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            drop(pris);
        };
        let (l, ()) = tokio::join!(attacher(adresse), lacher);
        assert_eq!(l.unwrap().local_addr().unwrap(), adresse);
    }

    #[test]
    fn les_essais_s_espacent_et_ne_se_repetent_pas_au_journal() {
        let mut delais = vec![REPRISE.as_secs()];
        for _ in 0..7 {
            delais.push(delai_suivant(Duration::from_secs(*delais.last().unwrap())).as_secs());
        }
        assert_eq!(delais, [1, 2, 4, 8, 16, 32, 60, 60]);
        let (a, b) = ("a".to_string(), "b".to_string());
        assert_eq!(a_journaliser(None, Some(&a)), Some(&a));
        assert_eq!(a_journaliser(Some(&b), Some(&a)), Some(&a));
        assert_eq!(a_journaliser(Some(&a), Some(&a)), None);
        assert_eq!(a_journaliser(Some(&a), None), None);
    }

    /// Ouvert entre-temps par l'humain, l'accès n'est ni rouvert ni coupé.
    #[tokio::test]
    async fn un_nouvel_essai_ne_touche_pas_a_un_acces_deja_ouvert() {
        let (_d, store, _) = acces();
        let mut reglages = store.settings().unwrap();
        reglages.remote.actif = true;
        store.save_settings(&reglages).unwrap();
        let state = AppState::new(store, "jeton");
        ouvrir(state.acces());
        let mut coupures = state.acces().coupures.subscribe();
        let fini = tokio::time::timeout(Duration::from_secs(10), state.clone().reessayer());
        fini.await.expect("il n'y a plus rien à faire");
        assert!(coupures.try_recv().is_err());
        assert!(state.acces().actif().is_some());
    }

    #[tokio::test]
    async fn fermer_l_acces_arrete_ses_ecoutes() {
        let (_d, _s, a) = acces();
        ouvrir(&a);
        let (vivante, fin) = tokio::sync::oneshot::channel::<()>();
        a.ecoutes.lock().unwrap().spawn(async move {
            let _vivante = vivante;
            std::future::pending().await
        });
        a.fermer();
        let fin = tokio::time::timeout(Duration::from_secs(5), fin).await;
        assert!(fin.expect("l'écoute s'arrête").is_err());
    }

    #[test]
    fn ce_qu_un_relais_transmet_vient_de_l_exterieur() {
        let requete = || Request::new(axum::body::Body::empty());
        assert!(!de_l_exterieur(&requete()));
        let mut r = requete();
        r.extensions_mut().insert(ParReseau);
        assert!(de_l_exterieur(&r));
        let mut r = requete();
        r.headers_mut()
            .insert("x-forwarded-for", HeaderValue::from_static("100.64.0.9"));
        assert!(de_l_exterieur(&r));
    }

    #[test]
    fn les_cadres_permis_sont_les_cartes_et_les_apercus() {
        let (_d, _s, a) = acces();
        ouvrir(&a);
        let actif = a.actif().unwrap();
        assert_eq!(
            actif.cadres(),
            " https://pc.exemple.ts.net:7071 https://pc.exemple.ts.net:7072 https://pc.exemple.ts.net:7073"
        );
        assert_eq!(actif.origine(), "https://pc.exemple.ts.net:7070");
        assert_eq!(actif.origine_cartes(), "https://pc.exemple.ts.net:7071");
    }

    #[test]
    fn un_code_sert_une_fois_et_s_epuise() {
        let (_d, _s, a) = acces();
        let demander = || a.demander_code(false, None);
        assert!(!a.accepter("").is_some(), "aucun code demandé");
        let code = demander();
        assert_eq!(code.len(), 10);
        assert!(code.bytes().all(|c| ALPHABET.contains(&c)), "{code}");
        assert_ne!(code, demander(), "le second remplace le premier");
        assert!(!a.accepter(&code).is_some());
        let code = demander();
        let (debut, fin) = code.split_at(5);
        assert!(
            a.accepter(&format!(" {}-{fin}", debut.to_lowercase()))
                .is_some()
        );
        assert!(!a.accepter(&code).is_some(), "déjà servi");
        let code = demander();
        for _ in 1..ESSAIS {
            assert!(!a.accepter("ZZZZZ").is_some());
        }
        assert!(
            a.accepter(&code).is_some(),
            "le dernier essai compte encore"
        );
        let code = demander();
        for _ in 0..ESSAIS {
            assert!(!a.accepter("ZZZZZ").is_some());
        }
        assert!(!a.accepter(&code).is_some(), "trop d'essais");
        let code = demander();
        let fin = a.code.lock().unwrap().as_ref().unwrap().fin;
        let reste = fin - Instant::now();
        assert!(reste > VIE_CODE - Duration::from_secs(20) && reste <= VIE_CODE);
        a.code.lock().unwrap().as_mut().unwrap().fin = Instant::now();
        assert!(!a.accepter(&code).is_some(), "trop tard");
    }

    /// Une demande déjà entrée quand le droit se perd ne passe plus.
    #[test]
    fn le_droit_d_associer_se_verifie_au_dernier_moment() {
        let (_d, store, a) = acces();
        let mut sien = Appareil::nouveau("1", "Tel", "j", "");
        sien.proprietaire = true;
        let autre = Appareil::nouveau("2", "Invité", "k", "");
        a.changer(&store, |l| l.extend([sien, autre])).unwrap();
        let par = |id: &str| Associe(id.into());
        let essai = |auteur: Option<&Associe>| a.changer_par(&store, auteur, |l| l.len());
        assert_eq!(essai(None).unwrap(), 2);
        assert_eq!(essai(Some(&par("1"))).unwrap(), 2);
        for refuse in ["2", "3"] {
            let e = a.changer_par(&store, Some(&par(refuse)), Vec::clear);
            assert!(matches!(e, Err(ApiError::Forbidden(_))), "{refuse}");
        }
        assert_eq!(store.appareils().unwrap().len(), 2, "rien n'a changé");
        let code = a.demander_code(true, Some(par("1")));
        let pris = a.accepter(&code).unwrap();
        assert_eq!((pris.proprietaire, pris.auteur), (true, Some(par("1"))));
        assert_eq!(a.droits(None), Some(Droits::TOUS));
        assert_eq!(a.droits(Some(&par("2"))), Some(Droits::default()));
        assert_eq!(a.droits(Some(&par("3"))), None);
    }

    #[test]
    fn un_appareil_vu_est_note_a_la_minute() {
        let (_d, store, a) = acces();
        a.changer(&store, |l| l.push(Appareil::nouveau("1", "Tel", "j", "")))
            .unwrap();
        assert!(a.appareil(&store, "autre").is_none());
        assert!(a.appareil(&store, "j").unwrap().vu_le.is_some());
        assert!(store.appareils().unwrap()[0].vu_le.is_some(), "enregistré");
        // Vu il y a longtemps : réécrit.
        a.changer(&store, |l| l[0].vu_le = Some("2020-01-01T00:00:00Z".into()))
            .unwrap();
        a.appareil(&store, "j");
        let vu = store.appareils().unwrap()[0].vu_le.clone().unwrap();
        assert!(!vu.starts_with("2020"), "{vu}");
        // Un fichier abîmé ferme la porte et n'est pas écrasé.
        std::fs::write(store.root().join("appareils.json"), "{").unwrap();
        let abime = Acces::new(&store);
        assert!(abime.appareil(&store, "j").is_none());
        assert!(abime.changer(&store, |l| l.clear()).is_err());
        assert_eq!(
            std::fs::read(store.root().join("appareils.json")).unwrap(),
            b"{"
        );
    }

    #[test]
    fn ce_qu_un_appareil_ne_peut_pas_faire() {
        const TOUT: Droits = Droits {
            reglages: true,
            terminal: true,
            proprietaire: false,
        };
        const A_LUI: Droits = Droits {
            proprietaire: true,
            ..TOUT
        };
        let (get, put, post, del) = (Method::GET, Method::PUT, Method::POST, Method::DELETE);
        for (m, r) in [
            (&put, "/api/acces"),
            (&post, "/api/projects/{id}/mcp"),
            (&post, "/api/projects/{id}/services/{service}/mcp"),
            (&post, "/api/captures"),
        ] {
            let refus = interdit(m, r, A_LUI).unwrap();
            assert!(refus.contains("où tourne Binome"), "{r}");
        }
        for (m, r) in [
            (&get, "/api/acces"),
            (&post, "/api/acces/code"),
            (&put, "/api/acces/appareils/{id}"),
            (&del, "/api/acces/appareils/{id}"),
            (&post, "/api/serveurs-mcp/essai"),
            (&post, "/api/plugins/dossier"),
            (&get, "/api/machines"),
            (&get, "/api/services"),
            (&post, "/api/services/{id}/relier"),
            (&del, "/api/services/{id}"),
            (&post, "/api/machines/code"),
            (&del, "/api/machines/{id}"),
            (&post, "/api/harnesses/{id}/installation"),
            (&del, "/api/harnesses/{id}/installation"),
            (&post, "/api/harnesses/{id}/connexion"),
            (&get, "/ws/harnesses/{id}/connexion"),
        ] {
            assert!(
                interdit(m, r, TOUT).unwrap().contains("propriétaire"),
                "{r}"
            );
            assert_eq!(interdit(m, r, A_LUI), None, "{r}");
        }
        // Un terminal vaut plus que les réglages : il a son propre accord.
        for (m, r) in [
            (&get, "/ws/projects/{id}/terminal/{carte}"),
            (&get, "/api/projects/{id}/terminal/{carte}"),
            (&post, "/api/projects/{id}/terminal/{carte}"),
        ] {
            let sans = Droits {
                terminal: false,
                ..TOUT
            };
            assert!(interdit(m, r, sans).unwrap().contains("terminal"), "{r}");
            let avec = Droits {
                reglages: false,
                ..TOUT
            };
            assert_eq!(interdit(m, r, avec), None, "{r}");
        }
        for (m, r) in [
            (&put, "/api/settings"),
            (&put, "/api/projects/{id}/settings"),
            (&put, "/api/secrets"),
            (&post, "/api/github/connexion"),
            (&del, "/api/secrets"),
            (&put, "/api/images/modeles/{modele}/cle"),
            (&del, "/api/images/modeles/{modele}/cle"),
            (&post, "/api/images/essai"),
            (&post, "/api/sauvegardes/{id}/{nom}/restaurer"),
            (&post, "/api/place/nettoyer"),
            (&get, "/api/place"),
            (&get, "/api/diagnostic"),
            (&get, "/api/journal-technique"),
            (&get, "/api/journal-technique/export"),
            (&del, "/api/journal-technique"),
            (&post, "/api/mises-a-jour/verifier"),
            (&put, "/api/mises-a-jour/harness/codex"),
            (&post, "/api/voix/modeles/{id}"),
            (&post, "/api/voix/outils/{id}/basculer"),
            (&post, "/api/importer"),
            (&post, "/api/partage/importer"),
            (&post, "/api/plugins/examiner"),
            (&post, "/api/plugins/installer"),
            (&post, "/api/plugins/proposes/{nom}"),
            (&del, "/api/plugins/{nom}/{empreinte}"),
            (&put, "/api/projects/{id}/plugins/{nom}"),
            (&del, "/api/projects/{id}"),
            (&get, "/api/folders"),
            (&post, "/api/projects/{id}/flux/{flux}/adresse"),
            (&del, "/api/projects/{id}/flux/{flux}/adresse"),
        ] {
            assert!(
                interdit(m, r, Droits::default())
                    .unwrap()
                    .contains("réglages"),
                "{r}"
            );
            assert_eq!(interdit(m, r, TOUT), None, "{r}");
        }
        for (m, r) in [
            (&get, "/api/settings"),
            (&get, "/api/secrets"),
            (
                &post,
                "/api/projects/{id}/code/github/{proprietaire}/{nom}/demandes/{n}/fusionner",
            ),
            (&get, "/api/images/modeles"),
            (&post, "/api/projects/{id}/images/modifier"),
            (&get, "/api/projects/{id}/flux/{flux}/adresse"),
            (&post, "/api/projects/{id}/flux/{flux}/lancer"),
            (&get, "/api/moi"),
            (&get, "/api/projects"),
            (&get, "/api/projects/{id}/export"),
            (&get, "/api/plugins"),
            (&get, "/api/projects/{id}/plugins"),
            (&get, "/api/projects/{id}/plugins/ouvrir"),
            (&post, "/api/partage"),
            (&post, "/api/projects"),
            (&post, "/api/emergency-stop"),
            (&post, "/api/voix/transcrire"),
            (&post, "/api/projects/{id}/sauvegardes"),
            (&get, "/ws/projects/{id}"),
        ] {
            assert_eq!(interdit(m, r, Droits::default()), None, "{r}");
        }
    }
}
