//! Relier un service, garder son accès à jour, l'oublier
//! (`docs/services-relies.md`). Les jetons sont dans le trousseau
//! ([`super::Connexion`]) ; ici, ce qui se passe entre deux.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use binome_langue::{texte, tr};
use binome_store::serveurs_mcp::{ServeurMcp, Transport};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::catalogue::{Adresses, Service, libre, service};
use super::oauth::{self, Client, Echec, Emetteur, Jetons};
use super::relais::Lien;
use super::{Connexion, lire, poser, retirer};
use crate::{ApiError, AppState, random_token};

/// Le temps laissé à l'humain sur la page du service.
const VIE_DEMANDE: Duration = Duration::from_secs(900);
/// Un accès se renouvelle un peu avant sa fin.
const AVANCE: i64 = 300;

/// Un serveur MCP d'un service : son nom pour les agents, son adresse, ce que
/// l'accès doit permettre pour qu'il serve.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Serveur {
    pub(crate) nom: String,
    pub(crate) url: String,
    #[serde(default)]
    pub(crate) portees: Vec<String>,
}

/// Ce que [`Connexion::oauth`] garde d'un service relié par sa page.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Garde {
    /// Le nom montré.
    pub(crate) nom: String,
    pub(crate) serveurs: Vec<Serveur>,
    /// Sinon, les agents ne font que lire.
    pub(crate) ecriture: bool,
    pub(crate) client: Client,
    pub(crate) emetteur: Emetteur,
    /// Où le service renvoie l'humain : enregistré avec le client.
    pub(crate) retour: String,
    #[serde(default)]
    pub(crate) ressource: Option<String>,
    /// Le service a retiré l'accès : l'humain doit relier de nouveau.
    #[serde(default)]
    pub(crate) perdu: bool,
}

impl Garde {
    pub(crate) fn de(c: &Connexion) -> Option<Self> {
        serde_json::from_value(c.oauth.clone()?).ok()
    }
}

/// Une demande en cours, pendant que l'humain est sur la page du service.
struct Attente {
    /// Ce que le service doit rendre ; vide : la demande a échoué.
    etat: String,
    verificateur: String,
    garde: Garde,
    tous: bool,
    debut: Instant,
    erreur: Option<String>,
}

/// Une demande faite il y a `depuis` vaut-elle encore ?
fn vaut_encore(depuis: Duration) -> bool {
    depuis < VIE_DEMANDE
}

/// Un accès qui finit dans `reste` secondes suffit-il sans le renouveler ?
fn suffit(refuse: bool, reste: i64) -> bool {
    !refuse && reste > AVANCE
}

/// Faute de mieux, peut-il encore servir ?
fn sert_encore(refuse: bool, reste: i64) -> bool {
    !refuse && reste > 0
}

/// Qui parle à un service relié : projet, agent, serveur.
pub(crate) type Cle = (String, String, String);

#[derive(Default)]
pub(crate) struct Liaisons {
    adresses: RwLock<Adresses>,
    attentes: Mutex<HashMap<String, Attente>>,
    /// Un renouvellement à la fois par service : son jeton ne sert qu'une fois.
    verrous: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    pub(super) liens: Mutex<HashMap<Cle, Lien>>,
}

impl Liaisons {
    pub(crate) fn remplacer(&self, adresses: Adresses) {
        *self.adresses.write().unwrap() = adresses;
    }

    fn verrou(&self, service: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut v = self.verrous.lock().unwrap();
        Arc::clone(v.entry(service.to_string()).or_default())
    }

    /// L'erreur d'une demande en cours ; `None` : aucune demande.
    pub(crate) fn attente(&self, service: &str) -> Option<Option<String>> {
        let mut l = self.attentes.lock().unwrap();
        l.retain(|_, a| vaut_encore(a.debut.elapsed()));
        l.get(service).map(|a| a.erreur.clone())
    }

    pub(crate) fn abandonner(&self, service: &str) {
        self.attentes.lock().unwrap().remove(service);
    }

    fn echouer(&self, service: &str, erreur: &str) {
        if let Some(a) = self.attentes.lock().unwrap().get_mut(service) {
            a.etat = String::new();
            a.erreur = Some(erreur.into());
        }
    }

    /// Les noms des services dont une demande attend.
    pub(crate) fn en_attente(&self) -> Vec<(String, String)> {
        let l = self.attentes.lock().unwrap();
        l.iter()
            .map(|(id, a)| (id.clone(), a.garde.nom.clone()))
            .collect()
    }
}

/// Ce que l'humain demande.
#[derive(Deserialize)]
pub(crate) struct Voulu {
    /// Les parties choisies d'un service livré.
    #[serde(default)]
    parties: Vec<String>,
    /// L'adresse d'un service qui n'est pas livré.
    adresse: Option<String>,
    #[serde(default)]
    ecriture: bool,
    /// Donné à tous les agents.
    #[serde(default)]
    tous: bool,
    /// L'identifiant créé à la main, pour un service qui l'exige.
    client: Option<ClientSaisi>,
}

#[derive(Deserialize)]
struct ClientSaisi {
    id: String,
    #[serde(default)]
    secret: String,
}

/// Où un service peut renvoyer l'humain, vu l'écran d'où il demande.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Retour {
    pub(crate) adresse: String,
    /// La page ne s'ouvrira pas sur cet appareil : son adresse se recopie.
    pub(crate) a_coller: bool,
}

fn refus(e: impl Into<String>) -> ApiError {
    ApiError::Conflict(e.into())
}

fn maintenant() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

/// Les serveurs et les droits demandés à un service livré.
fn choisir(
    s: &Service,
    a: &Adresses,
    voulu: &Voulu,
) -> Result<(Vec<Serveur>, Vec<String>), ApiError> {
    let choisies = s
        .parties
        .iter()
        .filter(|p| s.parties.len() == 1 || voulu.parties.iter().any(|v| v == p.id));
    let mut serveurs = Vec::new();
    let mut portees = Vec::new();
    for p in choisies {
        let ecrire = if voulu.ecriture { p.ecrire } else { &[] };
        let siennes: Vec<String> = p.lire.iter().chain(ecrire).map(|t| t.to_string()).collect();
        portees.extend(siennes.clone());
        serveurs.push(Serveur {
            nom: p.id.into(),
            url: (p.url)(a).into(),
            portees: siennes,
        });
    }
    if serveurs.is_empty() {
        return Err(ApiError::BadRequest(
            tr!("Choisis au moins une partie.").into(),
        ));
    }
    Ok((serveurs, portees))
}

impl AppState {
    /// Prépare la liaison de `id` et rend la page où l'humain donne son accord.
    pub(crate) async fn relier(
        &self,
        id: &str,
        voulu: Voulu,
        retour: Retour,
    ) -> Result<String, ApiError> {
        if super::cle(id).is_err() {
            return Err(ApiError::BadRequest(
                tr!("Le nom s'écrit en minuscules, chiffres et tirets.").into(),
            ));
        }
        let avant = lire(self.coffre(), id)
            .await
            .map_err(ApiError::Unavailable)?;
        let avant = avant.as_ref().and_then(Garde::de);
        let adresses = self.liaisons().adresses.read().unwrap().clone();
        let (nom, serveurs, emetteur, ressource, portees) = match service(id) {
            Some(s) => {
                let (serveurs, mut portees) = choisir(s, &adresses, &voulu)?;
                if s.id == "google" {
                    let local = oauth::est_locale(&adresses.google);
                    let e = oauth::interroger(&adresses.google, local)
                        .await
                        .map_err(refus)?;
                    // De quoi montrer quel compte est relié.
                    portees.extend(["openid".to_string(), "email".into()]);
                    (s.nom.to_string(), serveurs, e, None, portees)
                } else {
                    let d = oauth::decouvrir(&serveurs[0].url).await.map_err(refus)?;
                    let nom = s.nom.to_string();
                    (nom, serveurs, d.emetteur, Some(d.ressource), d.portees)
                }
            }
            None => {
                if !libre(id) {
                    return Err(ApiError::BadRequest(tr!("Le nom « {id} » est pris.")));
                }
                // Sans adresse : celle d'avant, pour relier de nouveau.
                let connue = avant.as_ref().map(|g| g.serveurs[0].url.clone());
                let url = voulu.adresse.as_deref().map(str::trim).map(String::from);
                let url = url.filter(|u| !u.is_empty()).or(connue).ok_or_else(|| {
                    ApiError::BadRequest(tr!("Donne l'adresse du service.").into())
                })?;
                let d = oauth::decouvrir(&url).await.map_err(refus)?;
                let serveur = Serveur {
                    nom: id.into(),
                    url,
                    portees: Vec::new(),
                };
                let nom = id.to_string();
                (nom, vec![serveur], d.emetteur, Some(d.ressource), d.portees)
            }
        };
        self.noms_libres(id, &serveurs)?;
        let saisi = voulu.client.filter(|c| !c.id.trim().is_empty());
        let a_la_main = saisi.map(|c| Client {
            id: c.id.trim().into(),
            secret: Some(c.secret.trim().to_string()).filter(|s| !s.is_empty()),
            en_tete: false,
        });
        // L'identifiant d'avant resservira, s'il est du même site et pour le
        // même retour. Celui de Google est créé à la main : on le garde.
        let connu = avant.filter(|g| {
            g.emetteur.nom == emetteur.nom && (id == "google" || g.retour == retour.adresse)
        });
        let client = match (a_la_main, connu) {
            (Some(c), _) => c,
            (None, Some(g)) => g.client,
            (None, None) => oauth::enregistrer(&emetteur, &retour.adresse)
                .await
                .map_err(refus)?
                .ok_or_else(|| refus(binome_langue::dire(SANS_CLIENT)))?,
        };
        let (etat, verificateur) = (random_token(), random_token());
        let page = oauth::page(
            &emetteur,
            &oauth::Demande {
                client: &client.id,
                retour: &retour.adresse,
                portees: &portees,
                ressource: ressource.as_deref(),
                etat: &etat,
                verificateur: &verificateur,
            },
        )
        .map_err(refus)?;
        let attente = Attente {
            etat,
            verificateur,
            garde: Garde {
                nom,
                serveurs,
                ecriture: voulu.ecriture,
                client,
                emetteur,
                retour: retour.adresse,
                ressource,
                perdu: false,
            },
            tous: voulu.tous,
            debut: Instant::now(),
            erreur: None,
        };
        let mut attentes = self.liaisons().attentes.lock().unwrap();
        attentes.insert(id.to_string(), attente);
        Ok(page)
    }

    /// Un autre serveur MCP porte-t-il déjà un de ces noms ?
    fn noms_libres(&self, id: &str, serveurs: &[Serveur]) -> Result<(), ApiError> {
        let pris = self.store().settings()?.mcp_servers;
        let autre = pris.iter().filter(|s| s.connexion() != Some(id));
        for s in autre {
            if serveurs.iter().any(|v| v.nom.eq_ignore_ascii_case(&s.name)) {
                return Err(refus(tr!(
                    "Un serveur MCP s'appelle déjà « {} » : renomme-le ou retire-le d'abord.",
                    s.name
                )));
            }
        }
        Ok(())
    }

    /// Le service renvoie l'humain : `Ok` rend le nom du service relié.
    pub(crate) async fn conclure(&self, r: Reponse) -> Result<String, String> {
        let perimee =
            || tr!("Cette demande n'est plus valable : recommence depuis Binome.").to_string();
        let (id, garde, verificateur, tous) = {
            let mut l = self.liaisons().attentes.lock().unwrap();
            l.retain(|_, a| vaut_encore(a.debut.elapsed()));
            // Une demande ne sert qu'une fois : son état s'efface ici.
            let vue = l
                .iter_mut()
                .find(|(_, a)| !a.etat.is_empty() && a.etat == r.state);
            let (id, a) = vue.ok_or_else(perimee)?;
            a.etat.clear();
            let v = std::mem::take(&mut a.verificateur);
            (id.clone(), a.garde.clone(), v, a.tous)
        };
        let nom = garde.nom.clone();
        // À part : fermer l'onglet ne perd pas un accès déjà donné.
        let (s, service) = (self.clone(), id.clone());
        let fin =
            tokio::spawn(async move { s.finir(&service, garde, &verificateur, tous, r).await });
        match fin.await.unwrap_or_else(|e| Err(e.to_string())) {
            Ok(()) => Ok(nom),
            Err(e) => {
                self.liaisons().echouer(&id, &e);
                Err(e)
            }
        }
    }

    async fn finir(
        &self,
        id: &str,
        mut garde: Garde,
        verificateur: &str,
        tous: bool,
        r: Reponse,
    ) -> Result<(), String> {
        // Avant tout le reste : la réponse vient-elle du bon site (RFC 9207) ?
        let bon = match &r.iss {
            Some(iss) => *iss == garde.emetteur.nom,
            None => !garde.emetteur.signe,
        };
        if !bon {
            return Err(
                tr!("La réponse ne vient pas du service demandé : rien n'est relié.").into(),
            );
        }
        if let Some(e) = &r.error {
            return Err(match (e.as_str(), &r.error_description) {
                ("access_denied", _) => tr!("Tu as refusé l'accès sur la page du service.").into(),
                (_, Some(d)) => tr!("{} répond : {d}", garde.nom),
                (e, None) => tr!("{} répond : {e}", garde.nom),
            });
        }
        let code = r.code.as_deref().unwrap_or_default();
        let j = oauth::echanger(
            &garde.emetteur.jetons,
            &garde.client,
            garde.ressource.as_deref(),
            code,
            &garde.retour,
            verificateur,
        )
        .await
        .map_err(Echec::dire)?;
        // L'humain a pu ne pas tout permettre.
        if let Some(permises) = &j.portees {
            let permises: HashSet<&String> = permises.iter().collect();
            garde
                .serveurs
                .retain(|s| s.portees.iter().all(|p| permises.contains(p)));
            if garde.serveurs.is_empty() {
                return Err(tr!("Rien n'a été permis sur la page du service : coche les accès demandés, puis recommence.").into());
            }
        }
        let verrou = self.liaisons().verrou(id);
        let _seul = verrou.lock().await;
        let c = connexion(j, &garde, None)?;
        // Les réglages d'abord vérifiés : un accès sans serveur ne se verrait pas.
        self.noms_libres(id, &garde.serveurs).map_err(dire)?;
        poser(self.coffre(), id, &c).await?;
        self.ranger_services(id, Some((&garde, tous)))
            .map_err(dire)?;
        self.liaisons().abandonner(id);
        tracing::info!(service = id, "service relié");
        Ok(())
    }

    /// Remplace dans les réglages les serveurs de la connexion `id`.
    fn ranger_services(&self, id: &str, neuf: Option<(&Garde, bool)>) -> Result<(), ApiError> {
        self.liaisons().liens.lock().unwrap().clear();
        let mut settings = self.store().settings()?;
        settings.mcp_servers.retain(|s| s.connexion() != Some(id));
        if let Some((garde, tous)) = neuf {
            let siens = garde.serveurs.iter().map(|s| ServeurMcp {
                name: s.nom.clone(),
                transport: Transport::Service {
                    connexion: id.into(),
                    ecriture: garde.ecriture,
                },
                everyone: tous,
                ports: Vec::new(),
            });
            settings.mcp_servers.extend(siens);
        }
        self.store().save_settings(&settings)?;
        Ok(())
    }

    /// Oublie un service : ici d'abord, puis chez lui s'il répond.
    pub(crate) async fn delier(&self, id: &str) -> Result<(), ApiError> {
        let verrou = self.liaisons().verrou(id);
        let _seul = verrou.lock().await;
        self.liaisons().abandonner(id);
        // Illisible, elle s'oublie quand même.
        let c = lire(self.coffre(), id).await.ok().flatten();
        self.ranger_services(id, None)?;
        retirer(self.coffre(), id)
            .await
            .map_err(ApiError::Unavailable)?;
        if let Some(c) = c
            && let Some(g) = Garde::de(&c)
            && let Some(ou) = g.emetteur.revocation
        {
            tokio::spawn(async move {
                oauth::revoquer(&ou, &g.client, c.rafraichi.as_ref().unwrap_or(&c.acces)).await
            });
        }
        Ok(())
    }

    /// Un accès à jour au service `id`, renouvelé s'il finit bientôt, ou si le
    /// service vient de refuser `refuse`.
    pub(crate) async fn acces_service(
        &self,
        id: &str,
        refuse: Option<&str>,
    ) -> Result<Connexion, String> {
        // À part : un agent arrêté en plein renouvellement ne perd pas le
        // nouveau jeton, alors que l'ancien ne vaut plus rien.
        let (s, id) = (self.clone(), id.to_string());
        let refuse = refuse.map(String::from);
        tokio::spawn(async move { s.renouveler_service(&id, refuse.as_deref()).await })
            .await
            .unwrap_or_else(|e| Err(e.to_string()))
    }

    async fn renouveler_service(
        &self,
        id: &str,
        refuse: Option<&str>,
    ) -> Result<Connexion, String> {
        let verrou = self.liaisons().verrou(id);
        let _seul = verrou.lock().await;
        let c = lire(self.coffre(), id).await?;
        let c = c.ok_or_else(|| a_relier(id))?;
        let Some(mut garde) = Garde::de(&c) else {
            // Relié autrement que par une page : rien à renouveler.
            return Ok(c);
        };
        if garde.perdu {
            return Err(a_relier(&garde.nom));
        }
        let reste = c.expire.map_or(i64::MAX, |e| e - maintenant());
        // Refusé, mais déjà remplacé depuis : le nouveau est à essayer.
        let refuse = refuse.is_some_and(|r| r == c.acces);
        if suffit(refuse, reste) {
            return Ok(c);
        }
        let echec = match &c.rafraichi {
            None if sert_encore(refuse, reste) => return Ok(c),
            None => Echec::Perdu,
            Some(r) => {
                let ressource = garde.ressource.as_deref();
                let ou = &garde.emetteur.jetons;
                match oauth::renouveler(ou, &garde.client, ressource, r).await {
                    Ok(j) => {
                        let c = connexion(j, &garde, Some(c.clone()))?;
                        poser(self.coffre(), id, &c).await?;
                        return Ok(c);
                    }
                    // Le service est en panne, l'accès vaut encore.
                    Err(Echec::Autre(_)) if sert_encore(refuse, reste) => return Ok(c),
                    Err(e) => e,
                }
            }
        };
        match echec {
            Echec::Perdu => {
                tracing::warn!(service = id, "accès retiré par le service");
                garde.perdu = true;
                let vide = Connexion {
                    compte: c.compte,
                    oauth: Some(serde_json::to_value(&garde).map_err(|e| e.to_string())?),
                    ..Connexion::default()
                };
                poser(self.coffre(), id, &vide).await?;
                Err(a_relier(&garde.nom))
            }
            Echec::Autre(e) => Err(e),
        }
    }
}

const SANS_CLIENT: &str = texte!(
    "Ce service ne connaît pas encore Binome : crée un identifiant d'application chez lui, puis donne-le ici."
);

/// Ce que l'agent dit alors à l'humain.
fn a_relier(nom: &str) -> String {
    tr!("« {nom} » n'est plus relié : l'humain doit le relier dans Réglages, « Services reliés ».")
}

fn dire(e: ApiError) -> String {
    match e {
        ApiError::Conflict(m) | ApiError::BadRequest(m) => m,
        e => {
            tracing::error!("service relié : {e:?}");
            tr!("Les réglages n'ont pas pu être enregistrés.").into()
        }
    }
}

/// La connexion à garder ; ce que le service ne redit pas reste comme `avant`.
fn connexion(j: Jetons, garde: &Garde, avant: Option<Connexion>) -> Result<Connexion, String> {
    let avant = avant.unwrap_or_default();
    Ok(Connexion {
        acces: j.acces,
        rafraichi: j.rafraichi.or(avant.rafraichi),
        expire: j.duree.map(|d| maintenant().saturating_add(d)),
        compte: j.compte.or(avant.compte),
        portees: j.portees.unwrap_or(avant.portees),
        oauth: Some(serde_json::to_value(garde).map_err(|e| e.to_string())?),
    })
}

/// Ce que le service met dans l'adresse de retour.
#[derive(Default, Deserialize)]
pub(crate) struct Reponse {
    #[serde(default)]
    pub(crate) state: String,
    pub(crate) code: Option<String>,
    pub(crate) iss: Option<String>,
    pub(crate) error: Option<String>,
    pub(crate) error_description: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_demande_et_un_acces_ont_leur_temps() {
        assert!(vaut_encore(Duration::from_secs(899)));
        assert!(!vaut_encore(Duration::from_secs(900)));
        assert!(suffit(false, 301) && !suffit(false, 300) && !suffit(true, 301));
        assert!(sert_encore(false, 1) && !sert_encore(false, 0) && !sert_encore(true, 1));
    }

    #[test]
    fn la_fin_d_un_acces_se_compte_sur_l_heure_du_pc() {
        let depuis_1970 = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64;
        assert!((depuis_1970..depuis_1970 + 60).contains(&maintenant()));
    }
}
