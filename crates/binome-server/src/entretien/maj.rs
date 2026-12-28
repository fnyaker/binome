//! Existe-t-il plus récent que ce qui tourne ici (voir `docs/entretien.md`
//! § 2) ? Binome regarde et prévient ; il n'installe rien seul, sauf la suite
//! d'un plugin qu'il a lui-même proposé (`plugins/maj.rs`).
//!
//! La vérification lit les mêmes adresses chez tout le monde : le dépôt de
//! Binome et tous les paquets npm du catalogue, utilisés ici ou non. Elle ne dit
//! donc ni quelle version tourne, ni quels harness servent.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Path as Chemin, State};
use binome_agents::catalog::{self, AgentSpec};
use binome_agents::versions::{Choisies, Version, origine, paquets, version_de};
use binome_langue::{dire, texte, tr, trn};
use binome_store::settings::UpdateCheck;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::plugins::depot::Depot;
use crate::resume::regles::{Lieu, Ligne};
use crate::{ApiError, AppState};

const DEPOT: &str = "fnyaker/binome";
/// Une vérification par jour, au plus.
const INTERVALLE: time::Duration = time::Duration::hours(24);
const DELAI: Duration = Duration::from_secs(15);
/// Une fiche de paquet tient largement dedans.
const MAX_REPONSE: usize = 4 * 1024 * 1024;
/// Le réglage où mène la notification.
const REGLAGE: &str = texte!("Mises à jour");

/// D'où vient le programme qui tourne ; vides : pas construit depuis un dépôt.
#[derive(Debug, Clone, Default)]
pub struct Construction {
    pub commit: String,
    /// La date du commit, en RFC 3339.
    pub date: String,
    /// Le dossier des sources, d'où il a été construit.
    pub sources: PathBuf,
}

/// Où regarder. Sans elles (les tests), rien ne sort.
#[derive(Debug, Clone)]
pub struct Sources {
    pub npm: String,
    pub github: String,
    /// Où sont publiés le catalogue des plugins et leurs paquets ; vide : nulle
    /// part.
    pub plugins: String,
}

impl Default for Sources {
    fn default() -> Self {
        Self {
            npm: "https://registry.npmjs.org".into(),
            github: "https://api.github.com".into(),
            plugins: format!("https://github.com/{DEPOT}/releases/download/plugins"),
        }
    }
}

#[derive(Default)]
pub(crate) struct Suivi {
    construction: Mutex<Construction>,
    sources: Mutex<Option<Sources>>,
    /// Une vérification à la fois.
    travail: tokio::sync::Mutex<()>,
    /// Une mise à jour des plugins à la fois (`plugins/maj.rs`).
    pub(crate) plugins: tokio::sync::Mutex<()>,
    /// Ce qui n'a pas répondu à la dernière.
    erreurs: Mutex<Vec<String>>,
    /// Depuis quand plus personne ne répond, ni GitHub ni npm.
    muet: Mutex<Option<Instant>>,
}

impl Suivi {
    pub(crate) fn muet_depuis(&self) -> Option<Instant> {
        *self.muet.lock().unwrap()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Commit {
    sha: String,
    date: String,
}

/// Ce que la dernière vérification a trouvé, gardé d'un lancement à l'autre.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Releve {
    /// Quand elle a abouti ; vide : jamais.
    quand: String,
    /// La dernière version publiée de Binome ; absente : aucune.
    publiee: Option<String>,
    /// Les derniers changements de la branche `main`, le plus récent d'abord.
    main: Vec<Commit>,
    /// La dernière version de chaque paquet npm.
    paquets: BTreeMap<String, String>,
}

/// Où en est ce Binome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "etat", rename_all = "kebab-case")]
enum Etat {
    AJour,
    /// Plus récent : une version publiée, ou des changements sur `main`.
    Nouvelle {
        texte: String,
    },
    Inconnu {
        pourquoi: String,
    },
}

/// Compare ce programme à ce que le dépôt a montré.
fn juger(version: &str, ici: &Construction, r: &Releve) -> Etat {
    let inconnu = |t: &str| Etat::Inconnu { pourquoi: t.into() };
    if r.quand.is_empty() {
        return inconnu(tr!("Pas encore vérifié."));
    }
    let lue = |t: &str| Version::lire(t.strip_prefix('v').unwrap_or(t));
    if let Some(publiee) = &r.publiee {
        return match (lue(publiee), lue(version)) {
            (Some(p), Some(v)) if p.plus_recente_que(&v) => Etat::Nouvelle {
                texte: tr!("La version {p} est publiée."),
            },
            (Some(_), Some(_)) => Etat::AJour,
            _ => inconnu(tr!("La version publiée ne se compare pas à celle-ci.")),
        };
    }
    let Some(tete) = r.main.first() else {
        return inconnu(tr!(
            "Le dépôt n'a rien montré : il demande peut-être un compte."
        ));
    };
    if ici.commit.is_empty() {
        return inconnu(tr!(
            "Ce programme ne sait pas de quel état du dépôt il vient."
        ));
    }
    match r.main.iter().position(|c| c.sha == ici.commit) {
        Some(0) => Etat::AJour,
        Some(n) => Etat::Nouvelle {
            texte: trn!(
                n,
                "{n} changement plus récent sur la branche main.",
                "{n} changements plus récents sur la branche main."
            ),
        },
        // Une branche à soi, ou un état plus vieux que la liste : la date tranche.
        None if instant(&tete.date) > instant(&ici.date) => Etat::Nouvelle {
            texte: tr!("La branche main a changé depuis.").into(),
        },
        None => Etat::AJour,
    }
}

fn instant(date: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(date, &Rfc3339).ok()
}

/// Faut-il vérifier maintenant ? Une date illisible ou future : oui.
fn due(quand: &str, maintenant: OffsetDateTime) -> bool {
    instant(quand).is_none_or(|q| maintenant - q >= INTERVALLE || q > maintenant)
}

/// Les commandes qui mettent Binome à jour, dans l'ordre.
fn marche(sources: &Path) -> Vec<String> {
    let mut l = Vec::new();
    // Le programme a pu être copié sur un autre PC que celui qui l'a construit.
    let dossier = std::fs::canonicalize(sources).unwrap_or_default();
    if sources.is_absolute() && dossier.join("Cargo.toml").is_file() {
        let dossier = dossier.display().to_string();
        l.push(format!("cd '{}'", dossier.replace('\'', r"'\''")));
    }
    let suite = [
        "git pull",
        "cd web && npm install && npm run build && cd ..",
        "cargo run --release -p binome",
    ];
    l.extend(suite.map(String::from));
    l
}

#[derive(Debug, Serialize, PartialEq, Eq)]
struct Paquet {
    nom: &'static str,
    /// Celle que Binome installe et lance.
    version: String,
    origine: &'static str,
    /// La dernière publiée ; absente : pas encore vue.
    derniere: Option<String>,
    nouvelle: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Harness {
    id: &'static str,
    nom: &'static str,
    /// Vide : ce harness ne vient pas de npm, Binome ne sait pas le vérifier.
    paquets: Vec<Paquet>,
    /// Ce qu'annonce la commande installée sur le PC.
    sur_ce_pc: Option<String>,
    /// La commande du PC est plus vieille que la dernière publiée.
    pc_ancien: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Ici {
    version: &'static str,
    /// Le début de son commit ; vide : inconnu.
    commit: String,
    date: String,
    #[serde(flatten)]
    etat: Etat,
    marche: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MisesAJour {
    /// Quand la dernière vérification a abouti.
    quand: Option<String>,
    en_cours: bool,
    erreurs: Vec<String>,
    binome: Ici,
    harness: Vec<Harness>,
}

#[derive(Deserialize)]
pub(crate) struct Choix {
    versions: BTreeMap<String, String>,
}

/// La dernière publiée passe-t-elle celle d'ici ? Illisible : non.
fn depassee(ici: Option<&Version>, derniere: Option<&str>) -> bool {
    let derniere = derniere.and_then(Version::lire);
    ici.zip(derniere)
        .is_some_and(|(v, d)| d.plus_recente_que(v))
}

/// Les paquets d'un harness, avec la version choisie et la dernière vue.
fn etat_paquets(
    spec: &AgentSpec,
    choisies: &Choisies,
    vus: &BTreeMap<String, String>,
) -> Vec<Paquet> {
    let noms = spec.container.map_or(&[][..], |r| r.packages);
    let paquet = |nom: &&'static str| {
        let version = version_de(nom, choisies);
        let derniere = vus.get(*nom).cloned();
        let nouvelle = depassee(Version::lire(&version).as_ref(), derniere.as_deref());
        Paquet {
            nom,
            version,
            origine: origine(nom).unwrap_or_default(),
            derniere,
            nouvelle,
        }
    };
    noms.iter().map(paquet).collect()
}

/// Vérifie un choix pour ce harness : la version d'origine, celle déjà choisie
/// ou la dernière vue, rien d'autre. Rend les versions à garder.
fn retenir(
    spec: &AgentSpec,
    avant: &Choisies,
    vus: &BTreeMap<String, String>,
    voulu: &BTreeMap<String, String>,
) -> Result<Choisies, String> {
    let mut apres = avant.clone();
    let connus = etat_paquets(spec, avant, vus);
    for (nom, version) in voulu {
        let p = connus
            .iter()
            .find(|p| p.nom == nom)
            .ok_or_else(|| tr!("{} n'utilise pas le paquet {nom}.", spec.name))?;
        if *version == p.origine {
            apres.remove(nom);
        } else if *version == p.version || Some(version) == p.derniere.as_ref() {
            apres.insert(nom.clone(), version.clone());
        } else {
            return Err(tr!(
                "La version {version} de {nom} n'a pas été vue : vérifie de nouveau."
            ));
        }
    }
    Ok(apres)
}

/// Ce que dit une adresse sans réponse : celle-ci, ou Internet, manque.
const INJOIGNABLE: [&str; 2] = [texte!("ne répond pas à temps"), texte!("ne répond pas")];

fn injoignable(erreur: &str) -> bool {
    INJOIGNABLE.iter().any(|dit| dire(dit) == erreur)
}

/// Lit une adresse ; `None` : elle n'existe pas (404).
async fn chercher<T: serde::de::DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
) -> Result<Option<T>, String> {
    let r = client.get(url).send().await;
    let mut r = r.map_err(|e| match e.is_timeout() {
        true => dire(INJOIGNABLE[0]).to_string(),
        false => dire(INJOIGNABLE[1]).into(),
    })?;
    if r.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !r.status().is_success() {
        return Err(tr!("a répondu {}", r.status().as_u16()));
    }
    let mut corps = Vec::new();
    while let Some(m) = r
        .chunk()
        .await
        .map_err(|_| tr!("coupé en route").to_string())?
    {
        corps.extend_from_slice(&m);
        if corps.len() > MAX_REPONSE {
            return Err(tr!("a envoyé une réponse trop longue").into());
        }
    }
    serde_json::from_slice(&corps)
        .map(Some)
        .map_err(|_| tr!("a envoyé une réponse illisible").into())
}

#[derive(Deserialize)]
struct Publication {
    tag_name: String,
}
#[derive(Deserialize)]
struct CommitGithub {
    sha: String,
    commit: DetailCommit,
}
#[derive(Deserialize)]
struct DetailCommit {
    committer: Signature,
}
#[derive(Deserialize)]
struct Signature {
    date: String,
}
#[derive(Deserialize)]
struct FichePaquet {
    version: String,
}

/// Ce que rend une vérification.
struct Passage {
    releve: Releve,
    erreurs: Vec<String>,
    /// Aucune adresse n'a répondu, pas même une erreur.
    muet: bool,
}

/// Refait le relevé ; ce qui ne répond pas garde ce qu'on en savait.
async fn relever(sources: &Sources, avant: &Releve, maintenant: OffsetDateTime) -> Passage {
    let mut r = avant.clone();
    let mut erreurs = Vec::new();
    // GitHub veut un nom ; celui-ci est le même pour tout le monde.
    let client = reqwest::Client::builder()
        .user_agent("binome")
        .timeout(DELAI);
    // Un registre sur ce PC ne passe pas par le proxy du réseau.
    let client = match sources.npm.starts_with("http://127.0.0.1") {
        true => client.no_proxy(),
        false => client,
    };
    let Ok(client) = client.build() else {
        return Passage {
            releve: r,
            erreurs: vec![tr!("Le PC refuse les connexions chiffrées.").into()],
            muet: false,
        };
    };
    let depot = format!("{}/repos/{DEPOT}", sources.github);
    let (publiee, main) = (
        format!("{depot}/releases/latest"),
        format!("{depot}/commits?sha=main&per_page=50"),
    );
    let publiee = chercher::<Publication>(&client, &publiee);
    let main = chercher::<Vec<CommitGithub>>(&client, &main);
    let binome = async { tokio::try_join!(publiee, main) };
    let npm = paquets().into_iter().map(|p| {
        let (client, url) = (&client, format!("{}/{p}/latest", sources.npm));
        async move { (p, chercher::<FichePaquet>(client, &url).await) }
    });
    let (binome, npm) = tokio::join!(binome, futures_util::future::join_all(npm));
    let mut abouti = false;
    let mut muet = true;
    match binome {
        Ok((publiee, main)) => {
            (abouti, muet) = (true, false);
            r.publiee = publiee.map(|p| p.tag_name);
            let vers = |c: CommitGithub| Commit {
                sha: c.sha,
                date: c.commit.committer.date,
            };
            r.main = main.unwrap_or_default().into_iter().map(vers).collect();
        }
        Err(e) => {
            muet &= injoignable(&e);
            erreurs.push(tr!("Le dépôt de Binome (GitHub) {e}."));
        }
    }
    let mut muets = BTreeMap::<String, Vec<&str>>::new();
    for (p, lu) in npm {
        muet &= matches!(&lu, Err(e) if injoignable(e));
        match lu.map(|f| f.and_then(|f| Version::lire(&f.version))) {
            Ok(Some(v)) => {
                abouti = true;
                r.paquets.insert(p.into(), v.to_string());
            }
            Ok(None) => muets
                .entry(tr!("ne donne pas de version").into())
                .or_default()
                .push(p),
            Err(e) => muets.entry(e).or_default().push(p),
        }
    }
    erreurs.extend(
        muets
            .into_iter()
            .map(|(e, l)| tr!("Le registre npm {e} ({}).", l.join(", "))),
    );
    if abouti {
        r.quand = maintenant.format(&Rfc3339).unwrap_or_default();
    }
    Passage {
        releve: r,
        erreurs,
        muet,
    }
}

impl AppState {
    /// Dit d'où vient ce programme et où chercher plus récent.
    pub fn suivre_mises_a_jour(&self, construction: Construction, sources: Sources) {
        *self.maj().construction.lock().unwrap() = construction;
        *self.maj().sources.lock().unwrap() = Some(sources);
    }

    /// Vérifie une fois par jour si le réglage le veut : un passage après
    /// `premier`, puis un par `periode`.
    pub fn planifier_mises_a_jour(&self, premier: Duration, periode: Duration) {
        let s = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(premier).await;
            loop {
                s.mises_a_jour_dues(OffsetDateTime::now_utc()).await;
                tokio::time::sleep(periode).await;
            }
        });
    }

    /// Un passage : vérifie si c'est dû et voulu.
    pub async fn mises_a_jour_dues(&self, maintenant: OffsetDateTime) {
        let voulu = self
            .store()
            .settings()
            .is_ok_and(|r| r.update_check == UpdateCheck::Daily);
        if voulu && due(&self.releve().quand, maintenant) {
            self.verifier_versions(maintenant).await;
            self.suivre_les_plugins().await;
        }
    }

    async fn suivre_les_plugins(&self) {
        let manquees = self.mettre_les_plugins_a_jour().await;
        self.maj().erreurs.lock().unwrap().extend(manquees);
    }

    fn fichier_releve(&self) -> PathBuf {
        self.store().root().join(".mises-a-jour.json")
    }

    /// Illisible ou absent : comme jamais vérifié.
    fn releve(&self) -> Releve {
        let lu = std::fs::read(self.fichier_releve()).ok();
        lu.and_then(|t| serde_json::from_slice(&t).ok())
            .unwrap_or_default()
    }

    async fn verifier_versions(&self, maintenant: OffsetDateTime) {
        let suivi = self.maj();
        let _un = suivi.travail.lock().await;
        let sources = suivi.sources.lock().unwrap().clone();
        let Some(sources) = sources else {
            let pourquoi = tr!("Ce programme ne sait pas où chercher.");
            *suivi.erreurs.lock().unwrap() = vec![pourquoi.into()];
            return;
        };
        let avant = self.releve();
        let Passage {
            releve,
            mut erreurs,
            muet,
        } = relever(&sources, &avant, maintenant).await;
        if !sources.plugins.is_empty()
            && let Err(e) = self.lire_catalogue(&sources.plugins).await
        {
            erreurs.push(format!("Catalogue des plugins : {e}"));
        }
        *suivi.muet.lock().unwrap() = muet.then(Instant::now);
        for e in &erreurs {
            tracing::info!("mises à jour : {e}");
        }
        *suivi.erreurs.lock().unwrap() = erreurs;
        if releve != avant {
            let texte = serde_json::to_vec(&releve).unwrap_or_default();
            if let Err(e) = std::fs::write(self.fichier_releve(), texte) {
                tracing::warn!("relevé des versions non gardé : {e}");
            }
        }
    }

    async fn mises_a_jour(&self) -> Result<MisesAJour, ApiError> {
        let releve = self.releve();
        let ici = self.maj().construction.lock().unwrap().clone();
        let choisies = self.store().settings()?.harness_versions;
        let trouves = self.agents().snapshot().await.agents;
        let harness = trouves.iter().filter(|a| a.enabled).filter_map(|a| {
            let paquets = etat_paquets(catalog::agent(a.id)?, &choisies, &releve.paquets);
            // Le premier paquet est le harness lui-même, l'autre son adaptateur.
            let derniere = paquets.first().and_then(|p| p.derniere.as_deref());
            let pc = a.version.as_deref().and_then(Version::trouver);
            let pc_ancien = depassee(pc.as_ref(), derniere);
            Some(Harness {
                id: a.id,
                nom: a.name,
                sur_ce_pc: pc.map(|v| v.to_string()),
                pc_ancien,
                paquets,
            })
        });
        Ok(MisesAJour {
            quand: Some(releve.quand.clone()).filter(|q| !q.is_empty()),
            en_cours: self.maj().travail.try_lock().is_err(),
            erreurs: self.maj().erreurs.lock().unwrap().clone(),
            harness: harness.collect(),
            binome: Ici {
                version: env!("CARGO_PKG_VERSION"),
                commit: ici.commit.chars().take(10).collect(),
                date: ici.date.clone(),
                etat: juger(env!("CARGO_PKG_VERSION"), &ici, &releve),
                marche: marche(&ici.sources),
            },
        })
    }

    /// Ce que dit la cloche : une ligne pour Binome, une par harness, et une
    /// seule fois pour ce qui tourne, même si d'autres versions suivent.
    pub(crate) async fn nouvelles_versions(&self) -> Vec<Ligne> {
        let Ok(m) = self.mises_a_jour().await else {
            return Vec::new();
        };
        let ligne = |cle: String, texte: String| Ligne {
            cle: format!("maj:{cle}"),
            texte,
            quand: m.quand.clone(),
            ou: Some(Lieu::Reglage(dire(REGLAGE).into())),
        };
        let mut lignes = Vec::new();
        if let Etat::Nouvelle { .. } = m.binome.etat {
            let ici = format!("binome:{}:{}", m.binome.version, m.binome.commit);
            lignes.push(ligne(
                ici,
                tr!("Une version plus récente de Binome existe.").into(),
            ));
        }
        for h in &m.harness {
            let vieux: Vec<_> = h.paquets.iter().filter(|p| p.nouvelle).collect();
            if let Some(p) = vieux.first() {
                lignes.push(ligne(
                    format!("{}:{}", p.nom, p.version),
                    tr!("Une version plus récente de {} existe.", h.nom),
                ));
            }
        }
        for p in self.plugins_proposes().iter() {
            if !crate::plugins::maj::en_plus(&Depot::de(self.store()), p).is_empty() {
                lignes.push(Ligne {
                    ou: Some(Lieu::Reglage("Plugins".into())),
                    ..ligne(
                        format!("{}:{}", p.nom, p.empreinte),
                        format!("La nouvelle version de {} demande plus de droits.", p.titre),
                    )
                });
            }
        }
        lignes
    }
}

/// `GET /api/mises-a-jour`
pub(crate) async fn lire(State(s): State<AppState>) -> Result<Json<MisesAJour>, ApiError> {
    Ok(Json(s.mises_a_jour().await?))
}

/// `POST /api/mises-a-jour/verifier` : regarde maintenant.
pub(crate) async fn verifier(State(s): State<AppState>) -> Result<Json<MisesAJour>, ApiError> {
    s.verifier_versions(OffsetDateTime::now_utc()).await;
    // Un paquet peut peser lourd : la réponse ne l'attend pas.
    let suite = s.clone();
    tokio::spawn(async move { suite.suivre_les_plugins().await });
    Ok(Json(s.mises_a_jour().await?))
}

/// `PUT /api/mises-a-jour/harness/{id}` `{ versions }` : le geste de l'humain
/// qui passe un harness à d'autres versions, ou revient à celles d'origine.
pub(crate) async fn choisir(
    State(s): State<AppState>,
    Chemin(id): Chemin<String>,
    Json(choix): Json<Choix>,
) -> Result<Json<MisesAJour>, ApiError> {
    let spec = catalog::agent(&id).ok_or_else(|| ApiError::NotFound(id.clone()))?;
    let mut reglages = s.store().settings()?;
    let vus = s.releve().paquets;
    reglages.harness_versions = retenir(spec, &reglages.harness_versions, &vus, &choix.versions)
        .map_err(ApiError::BadRequest)?;
    s.store().save_settings(&reglages)?;
    s.agents().set_versions(reglages.harness_versions).await;
    Ok(Json(s.mises_a_jour().await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ici(commit: &str, date: &str) -> Construction {
        Construction {
            commit: commit.into(),
            date: date.into(),
            sources: PathBuf::new(),
        }
    }

    fn commit(sha: &str, date: &str) -> Commit {
        Commit {
            sha: sha.into(),
            date: date.into(),
        }
    }

    fn nouvelle(texte: &str) -> Etat {
        Etat::Nouvelle {
            texte: texte.into(),
        }
    }

    #[test]
    fn a_published_version_is_compared_first() {
        let r = |t: &str| Releve {
            quand: "2026-12-27T10:00:00Z".into(),
            publiee: Some(t.into()),
            main: vec![commit("c", "2030-01-01T00:00:00Z")],
            ..Releve::default()
        };
        let juger = |t: &str| juger("0.1.0", &ici("a", ""), &r(t));
        assert_eq!(juger("v0.2.0"), nouvelle("La version 0.2.0 est publiée."));
        assert_eq!(juger("0.1.0"), Etat::AJour);
        assert_eq!(juger("v0.0.9"), Etat::AJour);
        assert!(matches!(juger("nuit"), Etat::Inconnu { .. }));
    }

    #[test]
    fn without_a_release_the_main_branch_tells() {
        let r = Releve {
            quand: "2026-12-27T10:00:00Z".into(),
            main: vec![
                commit("c", "2026-12-20T00:00:00Z"),
                commit("b", "2026-12-19T00:00:00Z"),
                commit("a", "2026-12-18T00:00:00Z"),
            ],
            ..Releve::default()
        };
        let etat = |c: &str, d: &str| juger("0.1.0", &ici(c, d), &r);
        assert_eq!(etat("c", ""), Etat::AJour);
        assert_eq!(
            etat("b", ""),
            nouvelle("1 changement plus récent sur la branche main.")
        );
        assert_eq!(
            etat("a", ""),
            nouvelle("2 changements plus récents sur la branche main.")
        );
        let ailleurs = nouvelle("La branche main a changé depuis.");
        assert_eq!(etat("x", "2026-12-01T01:00:00+01:00"), ailleurs);
        assert_eq!(
            etat("x", "2026-12-20T00:00:00Z"),
            Etat::AJour,
            "au même moment"
        );
        assert_eq!(etat("x", "2026-12-21T00:00:00Z"), Etat::AJour);
        let pourquoi = |c: &Construction, r: &Releve| match juger("0.1.0", c, r) {
            Etat::Inconnu { pourquoi } => pourquoi,
            autre => panic!("{autre:?}"),
        };
        assert!(pourquoi(&ici("", ""), &r).contains("de quel état"));
        assert!(pourquoi(&ici("a", ""), &Releve::default()).contains("Pas encore"));
        let vide = Releve {
            main: vec![],
            ..r.clone()
        };
        assert!(pourquoi(&ici("a", ""), &vide).contains("rien montré"));
    }

    /// Une adresse qui répond toujours cela.
    async fn repond(statut: u16, corps: String) -> String {
        let porte = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ici = format!("http://{}", porte.local_addr().unwrap());
        let statut = axum::http::StatusCode::from_u16(statut).unwrap();
        let app = axum::Router::new().fallback(move || async move { (statut, corps) });
        tokio::spawn(async move { axum::serve(porte, app).await });
        ici
    }

    #[tokio::test]
    async fn an_endless_answer_is_not_read() {
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        // Une chaîne JSON de `n` octets, guillemets compris.
        let lire = async |n: usize| {
            let url = repond(200, format!("\"{}\"", "a".repeat(n - 2))).await;
            chercher::<String>(&client, &url).await
        };
        assert!(lire(4_194_304).await.unwrap().is_some());
        assert_eq!(
            lire(4_194_305).await,
            Err("a envoyé une réponse trop longue".into())
        );
    }

    #[tokio::test]
    async fn one_answer_even_an_error_means_there_is_internet() {
        // Personne n'écoute là.
        let sourd = "http://127.0.0.1:1";
        let casse = repond(500, String::new()).await;
        let muet = async |github: &str, npm: &str| {
            let sources = Sources {
                npm: npm.into(),
                github: github.into(),
                plugins: String::new(),
            };
            let p = relever(&sources, &Releve::default(), OffsetDateTime::UNIX_EPOCH).await;
            assert_eq!(p.releve, Releve::default(), "rien appris");
            p.muet
        };
        assert!(muet(sourd, sourd).await);
        assert!(!muet(&casse, sourd).await);
        assert!(!muet(sourd, &casse).await);
        assert!(!muet(&casse, &casse).await);
    }

    #[test]
    fn a_check_is_due_once_a_day() {
        let quand = "2026-12-27T10:00:00Z";
        let apres = |h: i64| instant(quand).unwrap() + time::Duration::hours(h);
        assert!(!due(quand, apres(0)) && !due(quand, apres(23)));
        assert!(due(quand, apres(24)));
        assert!(due(quand, apres(-1)), "une date future ne bloque pas");
        assert!(due("", apres(0)));
    }

    #[test]
    fn the_steps_start_where_the_sources_are() {
        let d = tempfile::tempdir().unwrap();
        let d = std::fs::canonicalize(d.path()).unwrap().join("l'atelier");
        std::fs::create_dir(&d).unwrap();
        assert_eq!(marche(&d)[0], "git pull");
        std::fs::write(d.join("Cargo.toml"), "").unwrap();
        let l = marche(&d.join("../l'atelier"));
        let dossier = d
            .display()
            .to_string()
            .replace("l'atelier", r"l'\''atelier");
        assert_eq!(l[0], format!("cd '{dossier}'"));
        assert_eq!(marche(Path::new(""))[0], "git pull");
        assert_eq!(l.len(), 4);
        assert!(l[3].starts_with("cargo run --release"));
    }

    #[test]
    fn only_a_version_already_seen_can_be_chosen() {
        let spec = catalog::agent("codex").unwrap();
        let (paquet, adaptateur) = ("@openai/codex", "@agentclientprotocol/codex-acp");
        let carte = |l: &[(&str, &str)]| -> BTreeMap<String, String> {
            l.iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect()
        };
        let vus = carte(&[(paquet, "0.190.0"), (adaptateur, "2.18.0")]);
        let etat = etat_paquets(spec, &Choisies::new(), &vus);
        assert_eq!(etat[0].nom, paquet);
        assert_eq!(
            (etat[0].version.as_str(), etat[0].origine),
            ("0.180.0", "0.180.0")
        );
        assert!(etat[0].nouvelle && !etat[1].nouvelle);
        assert!(!etat_paquets(spec, &Choisies::new(), &BTreeMap::new())[0].nouvelle);

        let choix = |avant: &Choisies, v: &str| retenir(spec, avant, &vus, &carte(&[(paquet, v)]));
        let apres = choix(&Choisies::new(), "0.190.0").unwrap();
        assert_eq!(apres, carte(&[(paquet, "0.190.0")]));
        assert_eq!(choix(&apres, "0.180.0").unwrap(), Choisies::new(), "retour");
        assert!(
            choix(&apres, "0.185.0")
                .unwrap_err()
                .contains("pas été vue")
        );
        // Une version déjà choisie se garde, même si une autre l'a dépassée.
        let ancienne = carte(&[(paquet, "0.185.0")]);
        assert_eq!(choix(&ancienne, "0.185.0").unwrap(), ancienne);
        let ailleurs = retenir(spec, &apres, &vus, &carte(&[("pi-acp", "0.0.36")]));
        assert!(ailleurs.unwrap_err().contains("n'utilise pas"));
        let sans = catalog::agent("cursor").unwrap();
        assert!(etat_paquets(sans, &Choisies::new(), &vus).is_empty());
    }
}
