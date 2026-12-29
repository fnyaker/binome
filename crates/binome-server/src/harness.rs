//! Installer et connecter les harness depuis les réglages (voir
//! `docs/harness-serveur.md` § 4) : ce que l'écran en montre, les
//! installations, et le terminal où l'humain se connecte.
//!
//! `acces::interdit` réserve au PC et aux appareils du propriétaire les routes
//! qui lancent quelque chose.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::Duration;

use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{Extension, Path, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use binome_agents::catalog::{self, CATALOG};
use binome_agents::installer::{
    self, Abonnement, Erreur, EtatConnexion, Installateur, Recette, Retour, Source, textes,
};
use binome_agents::versions::Choisies;
use binome_agents::{AgentStatus, Agents, DetectedAgent};
use binome_langue::tr;
use binome_store::coffre::Masque;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};

use crate::acces::{Associe, Droits, interdit};
use crate::cartes::api::Refus;
use crate::diagnostic::sans_chemin;
use crate::security::refus_jeton;
use crate::terminal::api::{FRAPPE_MAX, relayer};
use crate::terminal::{Taille, Terminaux};
use crate::{ApiError, AppState};

/// Les dernières lignes d'une installation, celles qu'on montre.
const LIGNES: usize = 200;
/// Un trousseau qui attend un mot de passe ne bloque pas une installation.
const DELAI_TROUSSEAU: Duration = Duration::from_secs(8);
/// Un terminal de connexion fini reste lisible, puis s'oublie.
const RELIRE: Duration = Duration::from_secs(600);
/// Pendant une connexion, les fichiers de comptes se regardent à ce rythme.
const GUET: Duration = Duration::from_secs(2);
/// Laissé aux installations pour s'arrêter avec Binome.
const FIN: Duration = Duration::from_secs(10);

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/harnesses/catalogue", get(lister))
        .route(
            "/api/harnesses/{id}/installation",
            post(installer).delete(annuler),
        )
        .route(
            "/api/harnesses/{id}/connexion",
            post(connecter).delete(fermer),
        )
        .route("/ws/harnesses/{id}/connexion", get(joindre))
}

/// Ce que le moteur sait des harness, en plus de leur détection.
pub(crate) struct Harness {
    /// `None` : le compte n'a pas de dossier personnel.
    installateur: Option<Installateur>,
    suivis: Mutex<HashMap<&'static str, Suivi>>,
    /// Une installation à la fois : elles écrivent au même endroit, et un petit
    /// serveur n'en supporte pas trois. Les autres attendent leur tour.
    tour: tokio::sync::Mutex<()>,
    /// Une commande d'état à la fois : certaines chargent 200 Mo.
    question: tokio::sync::Mutex<()>,
    /// Un terminal par harness qui se connecte.
    connexions: Terminaux,
    /// Binome s'arrête : rien de neuf ne se lance.
    ferme: watch::Sender<bool>,
}

#[derive(Default)]
struct Suivi {
    installation: Option<EnCours>,
    /// Le dernier échec, jusqu'à l'essai suivant.
    echec: Option<(Erreur, VecDeque<String>)>,
    /// La copie qui passe avant celle qu'on vient d'installer.
    masquee_par: Option<String>,
    /// Le dernier état lu ; `None` : jamais.
    connexion: Option<EtatConnexion>,
    /// Lectures demandées, pas encore finies.
    lectures: usize,
}

struct EnCours {
    arret: watch::Sender<bool>,
    /// Faux tant qu'une autre passe avant.
    commencee: bool,
    lignes: VecDeque<String>,
}

fn conflit(raison: impl Into<String>) -> Refus {
    Refus(StatusCode::CONFLICT, raison.into())
}

fn recette(id: &str) -> Result<&'static Recette, Refus> {
    installer::recette(id).ok_or_else(|| {
        Refus(
            StatusCode::NOT_FOUND,
            tr!("Ce harness n'existe pas.").into(),
        )
    })
}

fn nom(id: &str) -> &'static str {
    catalog::agent(id).map_or("harness", |a| a.name)
}

impl Harness {
    pub(crate) fn new(agents: &Agents) -> Self {
        Self {
            installateur: Installateur::du_compte(agents),
            suivis: Mutex::default(),
            tour: Default::default(),
            question: Default::default(),
            connexions: Terminaux::default(),
            ferme: watch::Sender::new(false),
        }
    }

    fn installateur(&self) -> Result<&Installateur, Refus> {
        self.installateur
            .as_ref()
            .ok_or_else(|| conflit(tr!("Le compte de Binome n'a pas de dossier personnel.")))
    }

    fn suivi<T>(&self, id: &'static str, f: impl FnOnce(&mut Suivi) -> T) -> T {
        f(self.suivis.lock().unwrap().entry(id).or_default())
    }

    /// Arrête les installations et les connexions (arrêt d'urgence).
    pub(crate) fn arreter(&self) {
        for s in self.suivis.lock().unwrap().values() {
            if let Some(i) = &s.installation {
                i.arret.send_replace(true);
            }
        }
        self.connexions.arreter();
    }

    /// Les arrête et attend leur fin : rien ne survit à Binome.
    pub(crate) async fn eteindre(&self) {
        self.ferme.send_replace(true);
        self.arreter();
        let finies = async {
            while self.suivis.lock().unwrap().values().any(Suivi::installe) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let finies = tokio::time::timeout(FIN, finies);
        let _ = tokio::join!(finies, self.connexions.eteindre());
    }

    /// Prend la place d'une installation ; rend de quoi l'arrêter.
    fn reserver(&self, id: &'static str) -> Result<watch::Receiver<bool>, Refus> {
        self.suivi(id, |s| {
            if s.installe() {
                return Err(conflit(Erreur::DejaEnCours.to_string()));
            }
            if self.connexions.ouvert(id) {
                return Err(conflit(tr!(
                    "Sa connexion est ouverte : la fermer d'abord."
                )));
            }
            if *self.ferme.borrow() {
                return Err(conflit(tr!("Binome s'arrête.")));
            }
            let (arret, recu) = watch::channel(false);
            s.echec = None;
            s.masquee_par = None;
            s.installation = Some(EnCours {
                arret,
                commencee: false,
                lignes: VecDeque::new(),
            });
            Ok(recu)
        })
    }

    fn ecrire(&self, id: &'static str, ligne: String) {
        self.suivi(id, |s| {
            if let Some(i) = &mut s.installation {
                i.lignes.push_back(ligne);
                if i.lignes.len() > LIGNES {
                    i.lignes.pop_front();
                }
            }
        });
    }

    /// Installe à son tour ; `montrer` rend une ligne telle qu'on la montre.
    async fn derouler(
        &self,
        id: &'static str,
        choisies: &Choisies,
        mut arret: watch::Receiver<bool>,
        montrer: impl Fn(&str) -> String,
    ) -> Result<installer::Installe, Erreur> {
        let i = self.installateur.as_ref().ok_or(Erreur::Inconnu)?;
        let _tour = tokio::select! {
            biased;
            _ = arret.wait_for(|a| *a) => return Err(Erreur::Annulee),
            t = self.tour.lock() => t,
        };
        self.suivi(id, |s| {
            if let Some(i) = &mut s.installation {
                i.commencee = true;
            }
        });
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        let suivre = async {
            while let Some(ligne) = rx.recv().await {
                self.ecrire(id, montrer(&ligne));
            }
        };
        let (fini, ()) = tokio::join!(i.installer(id, choisies, tx, arret), suivre);
        fini
    }

    /// Demande l'état du compte, à son tour. Les demandes se comptent : une
    /// lecture partie avant un changement ne cache pas la suivante.
    async fn relire(&self, id: &'static str) {
        let _une = self.question.lock().await;
        let etat = match &self.installateur {
            Some(i) => i.etat(id).await,
            None => EtatConnexion::Inconnu,
        };
        self.suivi(id, |s| {
            s.connexion = Some(etat);
            s.lectures -= 1;
        });
    }

    fn installes(&self) -> Vec<&'static str> {
        let i = self.installateur.iter();
        let siens = |i: &Installateur| {
            let tous = CATALOG.iter().map(|a| a.id);
            tous.filter(|id| i.commande(id).is_some())
                .collect::<Vec<_>>()
        };
        i.flat_map(siens).collect()
    }

    /// Un harness du catalogue, tel que l'écran le montre. `details` : à qui
    /// peut agir.
    fn montrer(
        &self,
        r: &'static Recette,
        detecte: Option<&DetectedAgent>,
        choisies: &Choisies,
        details: bool,
        chemin: impl Fn(&str) -> String,
    ) -> Value {
        let present = self.installateur.as_ref().and_then(|i| i.commande(r.id));
        self.suivi(r.id, |s| {
            let installation = s
                .installation
                .as_ref()
                .filter(|_| details)
                .map(|i| json!({ "commencee": i.commencee, "lignes": i.lignes }));
            let echec = s.echec.as_ref().filter(|_| details).map(|(e, lignes)| {
                let t = textes::erreur(e);
                json!({
                    "annulee": *e == Erreur::Annulee,
                    "quoi": chemin(&t.quoi), "remede": chemin(&t.remede), "lignes": lignes,
                })
            });
            let voies = r.voies.iter().map(|v| {
                json!({
                    "id": v.id, "nom": textes::voie(r.id, v.id), "parcours": v.parcours,
                    "explication": textes::parcours(v.parcours),
                    // Seulement s'il y a de quoi se tromper.
                    "retour": (v.retour == Retour::Possible).then(|| textes::retour(v.retour)),
                })
            });
            json!({
                "id": r.id,
                "nom": nom(r.id),
                "editeur": catalog::agent(r.id).map(|a| a.vendor),
                "installe": present.is_some(),
                "version": detecte.and_then(|d| d.version.as_deref()),
                "aInstaller": r.version(choisies),
                "source": match r.source {
                    Source::Npm { paquet, .. } => paquet,
                    Source::Installeur { url, .. } => url,
                },
                "installation": installation,
                "echec": echec,
                "masqueePar": s.masquee_par,
                "compte": present.map(|_| compte(s.connexion, detecte)),
                "lecture": s.lectures > 0,
                "connexion": self.connexions.ouvert(r.id),
                "voies": voies.collect::<Vec<_>>(),
                "note": textes::note(r.id),
                "avis": textes::avis(r.id),
                "abonnement": (r.abonnement != Abonnement::Permis)
                    .then(|| textes::abonnement(r.abonnement)),
                "prudence": r.abonnement == Abonnement::Refuse || r.id == "claude-code",
            })
        })
    }
}

impl Suivi {
    fn installe(&self) -> bool {
        self.installation.is_some()
    }
}

/// L'état du compte : ce que dit le harness, sinon sa dernière session d'essai.
fn compte(lu: Option<EtatConnexion>, detecte: Option<&DetectedAgent>) -> EtatConnexion {
    let essai = || match &detecte?.status {
        AgentStatus::Ready { handshake } => handshake.connected.map(EtatConnexion::de),
        _ => None,
    };
    lu.filter(|e| *e != EtatConnexion::Inconnu)
        .or_else(essai)
        .unwrap_or(EtatConnexion::Inconnu)
}

impl AppState {
    /// Pourquoi cet appareil ne peut ni installer ni connecter ; `None` : il
    /// le peut, comme le PC.
    fn refus_harness(&self, appareil: Option<&Associe>) -> Option<&'static str> {
        let Associe(id) = appareil?;
        let tous = self.acces().appareils().unwrap_or_default();
        let droits = tous.iter().find(|a| &a.id == id).map(Droits::from);
        let route = "/api/harnesses/{id}/installation";
        interdit(&Method::POST, route, droits.unwrap_or_default())
    }

    /// Relit l'état du compte de ces harness, à côté.
    fn relire_les_comptes(&self, ids: impl IntoIterator<Item = &'static str>) {
        for id in ids {
            self.harness().suivi(id, |s| s.lectures += 1);
            let s = self.clone();
            tokio::spawn(async move { s.harness().relire(id).await });
        }
    }

    /// « Relancer la détection » relit aussi les comptes.
    pub(crate) fn relire_tous_les_comptes(&self) {
        self.relire_les_comptes(self.harness().installes());
    }
}

/// `GET /api/harnesses/catalogue` : tous les harness connus. Ne lance de
/// commande que pour un compte jamais regardé.
async fn lister(State(s): State<AppState>, appareil: Option<Extension<Associe>>) -> Json<Value> {
    let h = s.harness();
    let jamais = |id: &&'static str| {
        h.suivi(id, |s| {
            let calme = s.lectures == 0 && !s.installe();
            s.connexion.is_none() && calme
        })
    };
    s.relire_les_comptes(h.installes().into_iter().filter(jamais));
    let refus = s.refus_harness(appareil.as_deref());
    let vus = s.agents().snapshot().await.agents;
    let choisies = s.agents().versions().await;
    let maison = s.agents().home();
    let chemin = |t: &str| sans_chemin(t, maison.as_deref());
    let harness = installer::RECETTES.iter().map(|r| {
        let detecte = vus.iter().find(|a| a.id == r.id);
        h.montrer(r, detecte, &choisies, refus.is_none(), chemin)
    });
    Json(json!({ "refus": refus, "harness": harness.collect::<Vec<_>>() }))
}

/// `POST …/installation` : installe, ou remet à la version voulue. Continue
/// page fermée ; à la fin, la détection et la connexion ACP repartent.
async fn installer(State(s): State<AppState>, Path(id): Path<String>) -> Result<StatusCode, Refus> {
    let id = recette(&id)?.id;
    s.harness().installateur()?;
    let arret = s.harness().reserver(id)?;
    tokio::spawn(async move {
        let masque = tokio::time::timeout(DELAI_TROUSSEAU, s.masque_de(None)).await;
        let masque = masque.ok().and_then(Result::ok);
        let maison = s.agents().home();
        let montrer = |ligne: &str| lisible(ligne, maison.as_deref(), masque.as_ref());
        let choisies = s.agents().versions().await;
        let h = s.harness();
        let fini = h.derouler(id, &choisies, arret, montrer).await;
        let reussi = fini.is_ok();
        tracing::info!(harness = id, reussi, "installation finie");
        h.suivi(id, |s| {
            let lignes = s.installation.take().map(|i| i.lignes);
            match fini {
                Ok(i) => s.masquee_par = i.masquee_par.map(|p| montrer(&p.display().to_string())),
                Err(e) => s.echec = Some((e, lignes.unwrap_or_default())),
            }
        });
        if reussi {
            s.relire_les_comptes([id]);
            s.agents().refresh(id).await;
        }
    });
    Ok(StatusCode::ACCEPTED)
}

/// Une ligne sans secret ni dossier personnel. Sans trousseau, on ne sait pas
/// ce qui est secret : elle ne sort pas.
fn lisible(ligne: &str, maison: Option<&std::path::Path>, masque: Option<&Masque>) -> String {
    match masque {
        Some(m) => m.mask(&sans_chemin(ligne, maison)),
        None => tr!("… (caché : le trousseau ne dit pas quels secrets masquer)").into(),
    }
}

async fn annuler(State(s): State<AppState>, Path(id): Path<String>) -> Result<StatusCode, Refus> {
    s.harness().suivi(recette(&id)?.id, |s| {
        if let Some(i) = &s.installation {
            i.arret.send_replace(true);
        }
    });
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Ouverture {
    voie: String,
    #[serde(flatten)]
    taille: Taille,
}

/// `POST …/connexion` : ouvre le parcours normal du harness dans un terminal.
/// Ce qui s'y tape et s'y affiche reste en mémoire, le temps de le montrer.
async fn connecter(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(o): Json<Ouverture>,
) -> Result<StatusCode, Refus> {
    let id = recette(&id)?.id;
    let i = s.harness().installateur()?;
    let maison = s.agents().home().unwrap_or_default();
    let erreur = |e: Erreur| conflit(sans_chemin(&e.to_string(), Some(&maison)));
    let mut programme = i.connexion(id, &o.voie).map_err(erreur)?;
    // Là où l'état du compte se lira.
    let home = maison.display().to_string();
    programme.env.push(("HOME".into(), home));
    let avant = s.harness().suivi(id, |s| s.connexion);
    let vie = s.harness().suivi(id, |suivi| {
        if suivi.installe() {
            return Err(erreur(Erreur::DejaEnCours));
        }
        if *s.harness().ferme.borrow() {
            return Err(conflit(tr!("Binome s'arrête.")));
        }
        let titre = tr!("Connexion de {}", nom(id));
        let h = s.harness();
        h.connexions
            .lancer(id, &titre, programme, maison.clone(), o.taille)
            .map_err(|_| {
                conflit(tr!(
                    "Une connexion est déjà ouverte : la finir ou la fermer."
                ))
            })
    })?;
    tokio::spawn(async move {
        let h = s.harness();
        tokio::select! {
            () = vie => {}
            () = guetter(h, id) => {}
        }
        h.suivi(id, |s| s.lectures += 1);
        h.relire(id).await;
        // Le compte vient de se connecter : il n'y a plus rien à y lire.
        let connecte = Some(EtatConnexion::Connecte);
        if avant != connecte && h.suivi(id, |s| s.connexion) == connecte {
            h.connexions.oublier_fini(id);
        }
        s.agents().refresh(id).await;
        tokio::time::sleep(RELIRE).await;
        s.harness().connexions.oublier_fini(id);
    });
    Ok(StatusCode::NO_CONTENT)
}

/// Voit un compte se connecter sans attendre la fin du programme : certains
/// restent ouverts ensuite. Ne finit jamais.
async fn guetter(h: &Harness, id: &'static str) {
    loop {
        tokio::time::sleep(GUET).await;
        let vu = h.installateur.as_ref().and_then(|i| i.etat_sans_lancer(id));
        if vu.is_some() {
            h.suivi(id, |s| s.connexion = vu);
        }
    }
}

/// `DELETE …/connexion` : arrête le programme et oublie ce qu'il montrait.
async fn fermer(State(s): State<AppState>, Path(id): Path<String>) -> Result<StatusCode, Refus> {
    s.harness().connexions.oublier(recette(&id)?.id);
    Ok(StatusCode::NO_CONTENT)
}

async fn joindre(
    State(s): State<AppState>,
    Path(id): Path<String>,
    appareil: Option<Extension<Associe>>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let Ok(Recette { id, .. }) = recette(&id) else {
        return Err(ApiError::NotFound(id));
    };
    let appareil = appareil.map(|Extension(a)| a);
    // Abonnée avant de vérifier : un droit retiré entre-temps coupe aussi.
    let Some(coupure) = s.acces().coupure(appareil.clone()) else {
        return Ok(refus_jeton());
    };
    if let Some(raison) = s.refus_harness(appareil.as_ref()) {
        return Ok((StatusCode::FORBIDDEN, raison).into_response());
    }
    Ok(ws
        .max_message_size(FRAPPE_MAX)
        .on_upgrade(async move |socket| {
            relayer(socket, &s.harness().connexions, id, coupure).await;
        }))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn an_account_is_told_by_its_harness_then_by_the_trial_session() {
        use EtatConnexion::*;
        let detecte = |connected| DetectedAgent {
            id: "grok",
            name: "Grok",
            vendor: "xAI",
            path: "/x".into(),
            version: None,
            acp: None,
            enabled: true,
            status: AgentStatus::Ready {
                handshake: binome_agents::Handshake {
                    protocol_version: 1,
                    agent_name: None,
                    agent_version: None,
                    auth_methods: vec![],
                    capabilities: Value::Null,
                    options: vec![],
                    connected,
                },
            },
        };
        let dit = |lu, essai| compte(lu, Some(&detecte(essai)));
        assert_eq!(dit(Some(Connecte), Some(false)), Connecte);
        assert_eq!(dit(Some(NonConnecte), Some(true)), NonConnecte);
        assert_eq!(dit(Some(Inconnu), Some(true)), Connecte);
        assert_eq!(dit(None, Some(false)), NonConnecte);
        assert_eq!(dit(Some(Inconnu), None), Inconnu);
        assert_eq!(compte(None, None), Inconnu);
    }

    #[test]
    fn a_line_is_shown_without_secret_or_not_at_all() {
        let maison = Some(std::path::Path::new("/home/moi"));
        let masque = Masque::new(vec![("CLE".into(), "sk-secret-123".into())]);
        let vue = lisible("/home/moi/.npm sk-secret-123", maison, Some(&masque));
        assert_eq!(vue, "~/.npm [secret CLE]");
        assert!(lisible("sk-secret-123", maison, None).contains("caché"));
    }

    /// Un moteur, avec un faux npm qui ne finit pas.
    fn moteur(d: &std::path::Path) -> AppState {
        for (nom, script) in [
            ("node", "echo v22.19.0"),
            ("npm", "echo pret; exec tail -f /dev/null"),
            ("grok", "echo 1.0.0; exec tail -f /dev/null"),
        ] {
            let f = d.join(nom);
            std::fs::write(&f, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let search = binome_agents::Search {
            dirs: vec![d.into(), "/usr/bin".into()],
            home: Some(d.into()),
            servers: vec![],
        };
        let store = binome_store::Store::open(d.join("projets")).unwrap();
        AppState::with_agents(store, "jeton", Agents::with_search(d, search))
    }

    #[tokio::test]
    async fn nothing_outlives_binome_nor_starts_once_it_stops() {
        let d = tempfile::tempdir().unwrap();
        let s = moteur(d.path());
        let installer = |id: &str| installer(State(s.clone()), Path(id.into()));
        let ouvrir = |id: &str| {
            let o = json!({ "voie": "xai", "cols": 80, "rows": 24 });
            let o = serde_json::from_value(o).unwrap();
            connecter(State(s.clone()), Path(id.into()), Json(o))
        };
        assert!(installer("codex").await.is_ok());
        assert!(ouvrir("grok").await.is_ok());
        let h = s.harness();
        let lue = || h.suivi("codex", |s| s.installation.as_ref().map(|i| i.lignes.len()));
        let prete = async {
            while lue() != Some(1) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let prete = tokio::time::timeout(Duration::from_secs(20), prete).await;
        prete.expect("l'installation n'a pas commencé");
        assert!(h.connexions.ouvert("grok"));
        h.eteindre().await;
        assert_eq!(lue(), None);
        assert!(!h.connexions.ouvert("grok"));
        for r in [installer("kilo").await, ouvrir("grok").await] {
            let non = r.unwrap_err();
            assert_eq!(
                (non.0, non.1.as_str()),
                (StatusCode::CONFLICT, "Binome s'arrête.")
            );
        }
    }

    #[test]
    fn only_the_end_of_a_long_output_is_kept() {
        let h = Harness::new(&Agents::with_search(".", Default::default()));
        assert!(h.installateur().is_err(), "pas de dossier personnel");
        h.ecrire("grok", "personne n'installe".into());
        let _arret = h.reserver("grok").ok().unwrap();
        for i in 0..=LIGNES {
            h.ecrire("grok", i.to_string());
        }
        h.suivi("grok", |s| {
            let lignes = &s.installation.as_ref().unwrap().lignes;
            assert_eq!((lignes.len(), lignes[0].as_str()), (LIGNES, "1"));
        });
    }
}
