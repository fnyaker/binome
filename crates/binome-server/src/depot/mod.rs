//! Git dans le dossier d'un projet (voir `docs/code.md`, § 4) : l'état, les
//! différences, les commits, les branches et l'envoi, pour la carte « Code »
//! et pour les agents.

mod adresse;
pub(crate) mod api;
mod apres;
pub(crate) mod github;
pub(crate) mod lancer;
mod lecture;
pub(crate) mod outils;
mod pousser;
mod recuperer;
mod relecture;
#[cfg(test)]
mod tests;

use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use binome_agents::container;
use binome_core::fichiers::{Chemin, est_texte};
use binome_core::protocol::ServerMsg;
use binome_langue::{dire, texte, tr};
use binome_store::Store;
use binome_store::settings::GitIdentity;
use serde::{Deserialize, Serialize};

use self::lancer::{Commande, Conteneur, Git, Sortie, dernieres};
use self::lecture::{Changement, Commit, Fichier, Genre};
pub(crate) use self::pousser::{REGLE, Regle};
use crate::chat::Instance;
use crate::room::{ENGINE_CONN, Room};

/// Les commits récents que montre la carte.
const COMMITS: &str = "30";
/// Au plus tant de fichiers changés dans une liste.
const FICHIERS_MAX: usize = 5000;
/// Un fichier plus gros (1 Mio) ne s'ouvre pas.
const TEXTE_MAX: usize = 1_048_576;
/// Un message de commit plus long est refusé.
const MESSAGE_MAX: usize = 20_000;
/// La première fois, l'image des conteneurs prend quelques minutes : Binome ne
/// fait pas attendre plus longtemps que cela.
const ATTENTE_IMAGE: Duration = Duration::from_secs(20);

const ABSENT: &str = texte!("Ce dossier n'a pas encore de dépôt Git.");
const SANS_IDENTITE: &str =
    texte!("Git ne sait pas qui est l'auteur : donne ton nom et ton adresse e-mail.");

/// Le Git d'une salle : ce qui écrit passe à son tour.
#[derive(Default)]
pub(crate) struct Depot {
    verrou: tokio::sync::Mutex<()>,
    /// Un seul envoi d'agent à la fois passe devant les flux.
    relecture: Arc<tokio::sync::Mutex<()>>,
    /// Le dernier mouvement connu du dépôt, tant qu'un flux attend les
    /// commits (voir [`apres`]).
    suivi: std::sync::Mutex<Option<apres::Suivi>>,
}

/// Le dossier des dépôts nus de Binome pour un projet, d'où il pousse. Aucun
/// conteneur ne le voit.
pub(crate) fn dossier_nu(store: &Store, projet: &str) -> PathBuf {
    store.root().join(".depots").join(projet)
}

/// Dit à l'interface que l'état de Git a changé (`code` avec `git: true`,
/// voir `docs/code.md` § 5).
pub(crate) fn annoncer_git(room: &Room) {
    room.broadcast_json(
        ENGINE_CONN,
        &ServerMsg::Code {
            fichiers: Some(Vec::new()),
            versions: false,
            git: true,
            propositions: false,
            copies: false,
            reserves: false,
        },
    );
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Identite {
    pub(crate) nom: String,
    pub(crate) email: String,
}

/// Un auteur que l'humain vient de donner, et où le garder.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct Donnee {
    #[serde(flatten)]
    pub(crate) qui: Identite,
    /// Pour ce projet seulement.
    #[serde(default)]
    pub(crate) projet: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Distant {
    nom: String,
    adresse: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Etat {
    Absent,
    Pret,
    Erreur,
}

/// L'état du dépôt, tel que l'interface le reçoit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct EtatGit {
    etat: Etat,
    raison: Option<String>,
    branche: Option<String>,
    branches: Vec<String>,
    distant: Option<Distant>,
    /// La branche du distant que suit celle-ci (`origin/main`).
    suivie: Option<String>,
    avance: usize,
    retard: usize,
    fichiers: Vec<Fichier>,
    commits: Vec<Commit>,
    identite: Option<Identite>,
}

impl EtatGit {
    fn sans_depot(etat: Etat, raison: Option<String>) -> Self {
        Self {
            etat,
            raison,
            branche: None,
            branches: Vec::new(),
            distant: None,
            suivie: None,
            avance: 0,
            retard: 0,
            fichiers: Vec::new(),
            commits: Vec::new(),
            identite: None,
        }
    }
}

/// Un contenu avant et après ; `null` : le fichier n'existe pas de ce côté, ou
/// il ne se montre pas (`garde` faux : un binaire, ou plus de 1 Mio).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Paire {
    avant: Option<String>,
    apres: Option<String>,
    garde: bool,
}

/// Un contenu, d'un commit ou du disque.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Contenu {
    Absent,
    Texte(String),
    Illisible,
}

impl Contenu {
    fn de(octets: Vec<u8>) -> Self {
        if octets.len() > TEXTE_MAX || !est_texte(&octets) {
            return Contenu::Illisible;
        }
        String::from_utf8(octets).map_or(Contenu::Illisible, Contenu::Texte)
    }

    fn texte(self) -> Option<String> {
        match self {
            Contenu::Texte(t) => Some(t),
            _ => None,
        }
    }
}

fn paire(avant: Contenu, apres: Contenu) -> Paire {
    let garde = avant != Contenu::Illisible && apres != Contenu::Illisible;
    let montre = |c: Contenu| c.texte().filter(|_| garde);
    Paire {
        avant: montre(avant),
        apres: montre(apres),
        garde,
    }
}

/// Un contenu venu d'ailleurs, avant et après ; `None` : pas de fichier.
pub(crate) fn paire_d_octets(avant: Option<Vec<u8>>, apres: Option<Vec<u8>>) -> Paire {
    let lire = |o: Option<Vec<u8>>| o.map_or(Contenu::Absent, Contenu::de);
    paire(lire(avant), lire(apres))
}

/// Le fichier du disque, dans `travail` seulement : un dossier qui est un lien
/// ne mène pas dehors, et un lien se montre comme Git le garde, par sa cible.
fn sur_le_disque(travail: &Path, relatif: &[u8]) -> Contenu {
    let chemin = travail.join(std::ffi::OsStr::from_bytes(relatif));
    let dedans = chemin
        .parent()
        .and_then(|p| p.canonicalize().ok())
        .is_some_and(|p| p.starts_with(travail));
    let Ok(meta) = chemin.symlink_metadata() else {
        return Contenu::Absent;
    };
    if !dedans {
        return Contenu::Absent;
    }
    if meta.is_symlink() {
        return std::fs::read_link(&chemin).map_or(Contenu::Absent, |cible| {
            Contenu::de(cible.as_os_str().as_bytes().to_vec())
        });
    }
    if !meta.is_file() {
        return Contenu::Illisible;
    }
    // Un octet de plus que ce qui se montre : assez pour voir qu'il est trop gros.
    let mut octets = Vec::new();
    std::fs::File::open(&chemin)
        .and_then(|f| f.take(TEXTE_MAX as u64 + 1).read_to_end(&mut octets))
        .map_or(Contenu::Illisible, |_| Contenu::de(octets))
}

/// Un refus de Git, en français quand Binome le connaît.
fn expliquer(s: &Sortie) -> String {
    let dit = format!("{}\n{}", s.erreur, s.texte());
    let connus = [
        (
            ".lock': File exists",
            tr!("Un autre Git travaille dans ce dossier : réessaie dans un instant."),
        ),
        (
            "during a merge",
            tr!(
                "Une fusion est en cours dans ce dépôt : demande à un agent de la finir, ou finis-la dans un terminal."
            ),
        ),
        (
            "dubious ownership",
            tr!("Ce dépôt appartient à un autre compte du PC : Git refuse d'y toucher."),
        ),
        (
            "would be overwritten by checkout",
            tr!(
                "Des fichiers changés seraient perdus en changeant de branche : fais d'abord un commit."
            ),
        ),
        (
            "You have not concluded your",
            tr!(
                "Une fusion est en cours dans ce dépôt : demande à un agent de la finir, ou finis-la dans un terminal."
            ),
        ),
        ("already exists", tr!("Cette branche existe déjà.")),
        ("invalid reference", tr!("Cette branche n'existe pas.")),
        (
            "nothing to commit",
            tr!("Rien n'a changé dans ces fichiers."),
        ),
        (
            "no changes added to commit",
            tr!("Rien n'a changé dans ces fichiers."),
        ),
    ];
    connus
        .iter()
        .find(|(motif, _)| dit.contains(motif))
        .map_or_else(
            || tr!("Git a refusé : {}", adresse::sans_secret(&dernieres(&dit))),
            |(_, texte)| texte.to_string(),
        )
}

/// Toutes les réponses d'une suite, ou pourquoi elle s'est arrêtée.
fn reussie(sorties: Vec<Sortie>) -> Result<Vec<Sortie>, String> {
    match sorties.last() {
        Some(s) if s.code != 0 => Err(expliquer(s)),
        _ => Ok(sorties),
    }
}

/// Les fichiers désignés par `chemins` parmi ceux qui ont changé : tels que
/// l'état les montre, ou comme un agent les écrit (`./src/a.rs`,
/// `/projet/src`, un dossier : tout ce qui a changé dedans).
fn choisir<'a>(changes: &'a [Fichier], chemins: &[String]) -> Result<Vec<&'a Fichier>, String> {
    let mut choisis = vec![false; changes.len()];
    for voulu in chemins {
        let relatif = Chemin::lire(voulu).ok().map(|c| c.texte());
        let mut trouve = false;
        for exact in [true, false] {
            for (f, choisi) in changes.iter().zip(&mut choisis) {
                let designe = if exact {
                    f.chemin == *voulu
                } else {
                    relatif.as_ref().is_some_and(|r| {
                        let suite = f.chemin.strip_prefix(r.as_str());
                        suite.is_some_and(|s| s.is_empty() || s.starts_with('/'))
                    })
                };
                *choisi |= designe;
                trouve |= designe;
            }
            if trouve {
                break;
            }
        }
        if !trouve {
            return Err(tr!("« {voulu} » n'a pas changé depuis le dernier commit."));
        }
    }
    let gardes = changes.iter().zip(choisis).filter(|(_, c)| *c);
    Ok(gardes.map(|(f, _)| f).collect())
}

/// Des chemins pour `--pathspec-from-file=- --pathspec-file-nul`.
fn liste_nul<'a>(chemins: impl Iterator<Item = &'a Vec<u8>>) -> Vec<u8> {
    chemins.flat_map(|c| [c, &b"\0"[..]].concat()).collect()
}

/// L'état lu, avec ce que l'interface ne voit pas.
struct Lu {
    etat: EtatGit,
    /// Le dernier commit.
    tete: Option<String>,
    /// L'adresse du distant, telle qu'elle est écrite.
    adresse: Option<String>,
    /// D'où l'on récupère : la même, sauf si le dépôt a une adresse d'envoi à part.
    source: Option<String>,
    /// La branche du distant que suit la branche en cours.
    amont: Option<String>,
    /// Le distant a déjà ce commit sous ce nom de branche.
    a_jour: bool,
}

/// L'image où tourne Git : celle des recettes du projet, construite si elle
/// manque. Au-delà d'`attente`, la construction continue sans qu'on l'attende.
async fn image(room: &Room, conteneur: &Conteneur, attente: Duration) -> Result<String, String> {
    // Des recettes illisibles n'empêchent pas Git.
    let recettes = room.recettes().ok().flatten().unwrap_or_default();
    let (moteur, me) = (conteneur.moteur.clone(), room.me.clone());
    let imbrique = room
        .chat()
        .effective_project()
        .is_some_and(|p| p.nested_podman);
    let construction = tokio::spawn(async move {
        let construite = Arc::new(AtomicBool::new(false));
        let image = container::ensure_recettes_image(&moteur, &recettes, imbrique, |_| {
            construite.store(true, Ordering::Relaxed);
        })
        .await;
        if let Some(room) = me.upgrade()
            && construite.load(Ordering::Relaxed)
        {
            annoncer_git(&room);
        }
        image
    });
    match tokio::time::timeout(attente, construction).await {
        Ok(fin) => fin.map_err(|e| tr!("Image des conteneurs : {e}."))?,
        Err(_) => Err(
            tr!("Le conteneur de Git se prépare (quelques minutes, la première fois) : réessaie ensuite.")
                .into(),
        ),
    }
}

impl Room {
    /// Refuse d'écrire dans le dépôt d'un projet archivé, fermé ou plus récent
    /// que Binome.
    pub(crate) fn depot_modifiable(&self) -> Result<(), String> {
        if self.lecture_seule() {
            return Err(tr!("Le projet est ouvert en lecture seule.").into());
        }
        if self.is_closed() || self.chat().is_archived() {
            return Err(tr!("Le projet est archivé : son dépôt Git ne change plus.").into());
        }
        Ok(())
    }

    /// Le dossier de travail a-t-il un dépôt ? Un simple regard, sans Git.
    fn a_un_depot(&self) -> Result<bool, String> {
        let racines = self.racines_recettes()?;
        Ok(racines.travail().join(".git").symlink_metadata().is_ok())
    }

    /// Le conteneur où tourne ce qui lit le dossier du projet pour Binome, son
    /// image prête ; `None` : le PC.
    pub(crate) async fn conteneur_pret(&self) -> Result<Option<Conteneur>, String> {
        let mut conteneur = self.chat().conteneur_git()?;
        if let Some(c) = &mut conteneur {
            c.image = image(self, c, ATTENTE_IMAGE).await?;
            let rate = |e: std::io::Error| tr!("Conteneur de Git : {e}.");
            std::fs::create_dir_all(&c.home).map_err(rate)?;
            c.home = c.home.canonicalize().map_err(rate)?;
        }
        Ok(conteneur)
    }

    /// Git dans le dossier du projet : en conteneur dès qu'un agent y est.
    async fn git(&self) -> Result<Git, String> {
        let travail = self.racines_recettes()?.travail().to_path_buf();
        let conteneur = self.conteneur_pret().await?;
        Ok(Git {
            travail,
            pc: self.chat().git_du_pc(),
            conteneur,
            env: Vec::new(),
        })
    }

    /// Git, s'il y a un dépôt.
    async fn git_du_depot(&self) -> Result<Git, String> {
        if !self.a_un_depot()? {
            return Err(dire(ABSENT).into());
        }
        self.git().await
    }

    /// L'auteur des commits : celui donné à Binome, pour le projet puis pour
    /// l'application, sinon la configuration globale de Git sur le PC.
    async fn identite(&self) -> Option<Identite> {
        let gardee = self.chat().identite_gardee();
        let i = match gardee {
            Some(i) => i,
            None => self.identite_du_pc().await?,
        };
        Some(Identite {
            nom: i.name,
            email: i.email,
        })
    }

    async fn identite_du_pc(&self) -> Option<GitIdentity> {
        let lue = pousser::config_globale(&self.chat().git_du_pc(), r"^user\.(name|email)$").await;
        let valeur = |cle: &str| lue.iter().rfind(|(k, _)| k == cle).map(|(_, v)| v.clone());
        let (nom, email) = valeur("user.name").zip(valeur("user.email"))?;
        GitIdentity::new(&nom, &email).ok()
    }

    /// L'état du dépôt ; une erreur y est dite, jamais rendue.
    pub(crate) async fn etat_git(&self) -> EtatGit {
        let mut etat = match self.a_un_depot() {
            Ok(false) => EtatGit::sans_depot(Etat::Absent, None),
            Ok(true) => match self.lire_etat().await {
                Ok(lu) => lu.etat,
                Err(raison) => EtatGit::sans_depot(Etat::Erreur, Some(raison)),
            },
            Err(raison) => EtatGit::sans_depot(Etat::Erreur, Some(raison)),
        };
        etat.identite = self.identite().await;
        etat
    }

    async fn lire_etat(&self) -> Result<Lu, String> {
        lire(&self.git_du_depot().await?).await
    }

    /// `git init`, sur la branche `main`, sans rien d'un modèle du PC.
    pub(crate) async fn creer_depot(&self) -> Result<(), String> {
        self.depot_modifiable()?;
        let _tour = self.depot.verrou.lock().await;
        if self.a_un_depot()? {
            return Err(tr!("Ce dossier a déjà un dépôt Git.").into());
        }
        let init = Commande::nouvelle(["init", "-q", "--template=", "-b", "main"]);
        reussie(vec![self.git().await?.une(init).await?])?;
        annoncer_git(self);
        Ok(())
    }

    /// Passe sur la branche `nom`, créée d'ici si `creer`.
    pub(crate) async fn changer_branche(&self, nom: &str, creer: bool) -> Result<(), String> {
        self.depot_modifiable()?;
        if !adresse::branche_valide(nom) {
            return Err(tr!("« {nom} » n'est pas un nom de branche."));
        }
        let _tour = self.depot.verrou.lock().await;
        let sorte = if creer { "--create" } else { "--no-guess" };
        let c = Commande::nouvelle(["switch", "-q", "--no-recurse-submodules", sorte, nom]);
        reussie(vec![self.git_du_depot().await?.une(c).await?])?;
        annoncer_git(self);
        Ok(())
    }

    /// Le fichier au dernier commit et sur le disque.
    pub(crate) async fn fichier_git(&self, chemin: &str) -> Result<Paire, String> {
        let git = self.git_du_depot().await?;
        let mut sorties = git
            .suite(&[
                statut_seul(),
                contenu_de(&format!("HEAD:{chemin}")).facultative(),
            ])
            .await?;
        let statut = reussie(vec![sorties.remove(0)])?.remove(0);
        let statut = lecture::statut(&statut.sortie);
        let Some(f) = statut.fichiers.iter().find(|f| f.chemin == chemin) else {
            // Rien n'a changé : les deux côtés sont le dernier commit.
            return match blob(sorties.first()) {
                Contenu::Absent => Err(tr!("Fichier introuvable : « {chemin} ».")),
                c => Ok(paire(c.clone(), c)),
            };
        };
        let avant = match &f.avant {
            None => Contenu::Absent,
            Some(id) => blob(Some(&git.une(contenu_de(id)).await?)),
        };
        Ok(paire(avant, sur_le_disque(&git.travail, &f.brut)))
    }

    /// Les fichiers changés depuis le dernier commit, `max` au plus, tels qu'ils
    /// y étaient : vides s'ils sont nouveaux.
    pub(crate) async fn avant_les_changements(
        &self,
        garder: impl Fn(&str) -> bool,
        max: usize,
    ) -> Result<Vec<(String, String)>, String> {
        let git = self.git_du_depot().await?;
        let statut = reussie(git.suite(&[statut_seul()]).await?)?.remove(0);
        let statut = lecture::statut(&statut.sortie);
        let mut out = Vec::new();
        for f in statut
            .fichiers
            .iter()
            .filter(|f| garder(&f.chemin))
            .take(max)
        {
            let avant = match &f.avant {
                None => String::new(),
                Some(id) => match blob(Some(&git.une(contenu_de(id)).await?)) {
                    Contenu::Texte(t) => t,
                    _ => continue,
                },
            };
            out.push((f.chemin.clone(), avant));
        }
        Ok(out)
    }

    /// Le message d'un commit et ses fichiers.
    pub(crate) async fn commit_git(&self, id: &str) -> Result<(String, Vec<Changement>), String> {
        let git = self.git_du_depot().await?;
        let message = Commande::nouvelle([
            "log",
            "-1",
            "--no-show-signature",
            "--encoding=UTF-8",
            "--format=%B",
            commit(id)?,
            "--",
        ]);
        let sorties = git.suite(&[message, fichiers_de(id)?]).await?;
        let sorties = reussie(sorties).map_err(|_| commit_inconnu(id))?;
        let message = sorties[0].texte().trim_end().to_string();
        Ok((message, lecture::changements(&sorties[1].sortie)))
    }

    /// Un fichier avant et après un commit.
    pub(crate) async fn fichier_du_commit(&self, id: &str, chemin: &str) -> Result<Paire, String> {
        let git = self.git_du_depot().await?;
        let sortie = reussie(vec![git.une(fichiers_de(id)?).await?]);
        let sortie = sortie.map_err(|_| commit_inconnu(id))?;
        let fichiers = lecture::changements(&sortie[0].sortie);
        let f = fichiers
            .into_iter()
            .find(|f| f.chemin == chemin)
            .ok_or_else(|| tr!("Ce commit ne change pas « {chemin} »."))?;
        let ids: Vec<&String> = [&f.ids.0, &f.ids.1].into_iter().flatten().collect();
        let commandes: Vec<_> = ids.iter().map(|id| contenu_de(id).facultative()).collect();
        let mut contenus = git.suite(&commandes).await?.into_iter();
        let mut lu = |id: &Option<String>| match id {
            None => Contenu::Absent,
            Some(_) => blob(contenus.next().as_ref()),
        };
        let avant = lu(&f.ids.0);
        Ok(paire(avant, lu(&f.ids.1)))
    }

    /// Commite les fichiers `chemins`, et eux seuls. `agent` : celui qui l'a
    /// demandé, noté co-auteur. Rend l'empreinte du commit.
    pub(crate) async fn commiter(
        &self,
        message: &str,
        chemins: &[String],
        identite: Option<&Donnee>,
        agent: Option<&Instance>,
    ) -> Result<String, String> {
        self.depot_modifiable()?;
        let message = message.trim();
        if message.is_empty() {
            return Err(tr!("Écris le message du commit.").into());
        }
        if message.chars().count() > MESSAGE_MAX || message.contains('\0') {
            return Err(tr!(
                "Le message du commit est trop long : {MESSAGE_MAX} caractères au plus."
            ));
        }
        if chemins.is_empty() {
            return Err(tr!("Choisis au moins un fichier.").into());
        }
        let auteur = match identite {
            Some(d) => {
                let i = GitIdentity::new(&d.qui.nom, &d.qui.email)?;
                self.chat().garder_identite(&i, d.projet)?;
                i
            }
            None => {
                let i = self.identite().await.ok_or(dire(SANS_IDENTITE))?;
                GitIdentity::new(&i.nom, &i.email)?
            }
        };
        let _tour = self.depot.verrou.lock().await;
        let git = self.git_du_depot().await?;
        let statut = reussie(vec![git.une(statut_seul()).await?])?.remove(0);
        let statut = lecture::statut(&statut.sortie);
        let choisis = choisir(&statut.fichiers, chemins)?;
        if let Some(f) = choisis.iter().find(|f| f.genre == Genre::Conflit) {
            return Err(tr!(
                "« {} » est en conflit : une fusion est en cours, à finir d'abord.",
                f.chemin
            ));
        }
        let ajoutes = choisis.iter().filter(|f| f.a_ajouter).map(|f| &f.brut);
        let ajoutes = liste_nul(ajoutes);
        // Un renommage tient en deux chemins.
        let tous = liste_nul(
            choisis
                .iter()
                .flat_map(|f| std::iter::once(&f.brut).chain(&f.de_brut)),
        );
        const CHEMINS: [&str; 2] = ["--pathspec-from-file=-", "--pathspec-file-nul"];
        let mut suite = Vec::new();
        if !ajoutes.is_empty() {
            let add = Commande::nouvelle(["add", "--all"].iter().chain(&CHEMINS));
            suite.push(add.entree(ajoutes));
        }
        let message = format!("--message={message}");
        let mut args = vec!["commit", "-q", "--only", "--cleanup=whitespace", &message];
        let signature = agent.map(|id| {
            let nom = self.chat().agent_name(id);
            let nom: String = nom
                .chars()
                .filter(|c| !c.is_control() && !"<>".contains(*c))
                .collect();
            format!(
                "--trailer=Co-authored-by: {} <agent@binome.local>",
                nom.trim()
            )
        });
        args.extend(signature.as_deref());
        args.extend(CHEMINS);
        suite.push(Commande::nouvelle(args).entree(tous));
        suite.push(Commande::nouvelle(["rev-parse", "--verify", "HEAD"]));
        let env = ["AUTHOR", "COMMITTER"].iter().flat_map(|role| {
            [
                (format!("GIT_{role}_NAME"), auteur.name.clone()),
                (format!("GIT_{role}_EMAIL"), auteur.email.clone()),
            ]
        });
        let fin = git.avec(env.collect()).suite(&suite).await;
        // Même refusé (un crochet, par exemple), l'index a pu changer.
        annoncer_git(self);
        let sorties = reussie(fin?)?;
        let tete = sorties.last().map(Sortie::texte).unwrap_or_default();
        let id = tete.trim().to_string();
        self.apres_commit(&id, agent);
        Ok(id)
    }
}

/// L'état, en plusieurs questions posées d'un coup.
async fn lire(git: &Git) -> Result<Lu, String> {
    let sorties = git
        .suite(&[
            statut_seul(),
            Commande::nouvelle([
                "for-each-ref",
                "--sort=-committerdate",
                "--format=%(objectname) %(refname)",
                "refs/heads",
                "refs/remotes",
            ]),
            Commande::nouvelle([
                "config",
                "--local",
                "-z",
                "--get-regexp",
                r"^(remote\..*\.(url|pushurl)|branch\..*\.(remote|merge))$",
            ])
            .facultative(),
            Commande::nouvelle([
                "log",
                "-z",
                "-n",
                COMMITS,
                "--no-show-signature",
                "--encoding=UTF-8",
                lecture::FORMAT,
                "HEAD",
                "--",
            ])
            .facultative(),
            Commande::nouvelle([
                "rev-list",
                "-n",
                COMMITS,
                "HEAD",
                "--not",
                "--remotes",
                "--",
            ])
            .facultative(),
            Commande::nouvelle(["rev-list", "--count", "HEAD", "--not", "--remotes", "--"])
                .facultative(),
        ])
        .await?;
    let sorties = reussie_sauf_facultatives(sorties)?;
    let [statut, refs, config, log, restent, compte] = &sorties[..] else {
        return Err(tr!("Réponse de Git incomplète.").into());
    };
    if statut.coupee {
        return Err(
            tr!("Trop de fichiers changés pour les montrer : écarte les dossiers fabriqués avec un .gitignore.")
                .into(),
        );
    }
    let mut statut = lecture::statut(&statut.sortie);
    let refs = refs.texte();
    let refs: Vec<(&str, &str)> = refs.lines().filter_map(|l| l.split_once(' ')).collect();
    let config = lecture::config(&config.sortie);
    // Un nom que Git n'aurait pas accepté n'est pas une branche.
    let branche = statut.branche.filter(|b| adresse::branche_valide(b));
    let ici = branche.as_deref().unwrap_or_default();
    let distant = lecture::distant(&config, ici, lecture::ENVOI);
    let source = lecture::distant(&config, ici, lecture::LECTURE).map(|(_, a)| a);
    let amont = lecture::amont(&config, ici).filter(|b| adresse::branche_valide(b));
    let suivie = distant
        .as_ref()
        .zip(branche.as_ref())
        .map(|((nom, _), b)| format!("refs/remotes/{nom}/{b}"));
    let a_jour = refs
        .iter()
        .any(|(id, nom)| Some(*nom) == suivie.as_deref() && Some(*id) == statut.tete.as_deref());
    let trop = statut.fichiers.len() > FICHIERS_MAX;
    statut.fichiers.truncate(FICHIERS_MAX);
    let seuls = || compte.texte().trim().parse().unwrap_or(0);
    let (avance, retard) = statut.ecart.unwrap_or_else(|| (seuls(), 0));
    Ok(Lu {
        etat: EtatGit {
            etat: Etat::Pret,
            raison: trop.then(|| {
                tr!(
                    "Plus de {FICHIERS_MAX} fichiers changés : seuls les premiers sont listés. Écarte les dossiers fabriqués avec un .gitignore."
                )
            }),
            branche: branche.clone(),
            branches: refs
                .iter()
                .filter_map(|(_, nom)| nom.strip_prefix("refs/heads/"))
                .map(String::from)
                .collect(),
            distant: distant.as_ref().map(|(nom, a)| Distant {
                nom: nom.clone(),
                adresse: adresse::sans_secret(a),
            }),
            suivie: distant
                .as_ref()
                .zip(amont.as_ref().or(branche.as_ref()))
                .map(|((nom, _), b)| format!("{nom}/{b}")),
            avance,
            retard,
            fichiers: statut.fichiers,
            commits: lecture::commits(&log.sortie, &restent.texte()),
            identite: None,
        },
        tete: statut.tete,
        adresse: distant.map(|(_, a)| a),
        source,
        amont,
        a_jour,
    })
}

/// Une suite qui s'est arrêtée avant la fin dit pourquoi ; la dernière commande
/// de [`lire`] est facultative, elle échoue dans un dépôt sans commit.
fn reussie_sauf_facultatives(sorties: Vec<Sortie>) -> Result<Vec<Sortie>, String> {
    match sorties.len() {
        6 => Ok(sorties),
        _ => reussie(sorties),
    }
}

/// `git status`, pour une machine : chaque fichier, sans entrer dans les
/// sous-modules.
fn statut_seul() -> Commande {
    Commande::nouvelle([
        "status",
        "--porcelain=v2",
        "--branch",
        "-z",
        "--untracked-files=all",
        "--ignore-submodules=dirty",
        "--find-renames",
    ])
}

/// Le contenu brut d'un objet.
fn contenu_de(objet: &str) -> Commande {
    Commande::nouvelle(["cat-file", "blob", objet])
}

fn blob(s: Option<&Sortie>) -> Contenu {
    match s {
        Some(s) if s.coupee => Contenu::Illisible,
        Some(s) if s.code == 0 => Contenu::de(s.sortie.clone()),
        _ => Contenu::Absent,
    }
}

fn commit(id: &str) -> Result<&str, String> {
    if adresse::empreinte_lisible(id) {
        return Ok(id);
    }
    Err(commit_inconnu(id))
}

fn commit_inconnu(id: &str) -> String {
    tr!("Commit introuvable : « {id} ».")
}

/// Les fichiers d'un commit, comparé à son premier parent.
fn fichiers_de(id: &str) -> Result<Commande, String> {
    Ok(Commande::nouvelle([
        "diff-tree",
        "-r",
        "--root",
        "--no-commit-id",
        "--no-renames",
        "--diff-merges=first-parent",
        "--no-ext-diff",
        "--no-textconv",
        "--no-abbrev",
        "--raw",
        "--numstat",
        "-z",
        commit(id)?,
        "--",
    ]))
}
