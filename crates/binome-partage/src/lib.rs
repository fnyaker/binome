//! Le partage des fichiers entre fils (docs/partage-fils.md). Chaque fil
//! travaille dans son dossier. Un dépôt Git propre à Binome, séparé de celui
//! de l'utilisateur et que les agents ne voient pas, réunit leur travail dans
//! le projet à chaque étape finie, garde un secours, et passe d'une machine à
//! l'autre.
//!
//! Git ne touche jamais un dossier où un agent écrit : Binome lit et pose
//! lui-même les fichiers, sans suivre de lien. Rien n'y lance donc de
//! programme.
//!
//! Tout est bloquant : à appeler hors du fil d'exécution asynchrone.

mod disque;
mod git;
mod parcours;
mod photo;
mod pose;
mod transport;

use binome_langue::tr;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use git::Git;
use photo::{Memoire, Photo};
use serde::{Deserialize, Serialize};

pub use transport::Arrivee;

#[derive(Debug, thiserror::Error)]
pub enum Echec {
    #[error("{}", tr!("Git n'est pas installé sur cette machine."))]
    GitAbsent,
    #[error("{}", tr!("Git a refusé : {}", .0))]
    Git(String),
    #[error("{}", tr!("Disque : {}", .0))]
    Disque(#[from] std::io::Error),
    #[error("{}", tr!("Ce dossier a trop de fichiers à partager : mets ce qui se fabrique dans .gitignore."))]
    TropDeFichiers,
    #[error("{}", tr!("Ce dossier est trop gros à partager : {} octets au moins.", .0))]
    TropGros(u64),
    /// Ces chemins ont changé pendant l'opération, ou portent un fichier qui
    /// ne se partage pas. Aucun n'a été touché.
    #[error("{}", tr!("Ces fichiers ont changé entre-temps, ou ne se partagent pas : {}", .0.join(", ")))]
    Occupe(Vec<String>),
    #[error("{}", tr!("Ce fil n'existe pas dans le partage."))]
    Inconnu,
    #[error("{}", tr!("Ce fil ou son dossier existe déjà."))]
    DejaLa,
    #[error("{}", tr!("Contenu refusé : {}", .0))]
    Refuse(String),
}

/// Pourquoi un fichier ne part pas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Motif {
    /// `.gitignore`, ou un dossier qui se fabrique.
    Ignore,
    TropGros,
    /// Son nom, ou son contenu, a l'air d'un secret.
    Secret,
    /// Un lien qui sort du dossier.
    Lien,
    /// Un nom que Binome ne sait pas écrire partout.
    Nom,
    Illisible,
    /// Un tube, une socket…
    Special,
}

/// Un fichier, ou tout un dossier, resté sur place.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Ecart {
    pub chemin: String,
    pub motif: Motif,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limites {
    /// Au plus autant d'octets par fichier.
    pub fichier: u64,
    /// Et pour tout un dossier.
    pub total: u64,
}

impl Default for Limites {
    fn default() -> Self {
        Self {
            fichier: 50 << 20,
            total: 2 << 30,
        }
    }
}

/// Où en est un fil, voir [`Depot::etat`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Etat {
    /// Le dernier état connu de son dossier.
    pub dernier: String,
    /// Le résultat d'une réunion attend d'y être posé.
    pub a_poser: bool,
}

/// L'état d'un dossier, gardé dans le dépôt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sauvegarde {
    /// L'autre machine annonce le même quand tout est arrivé.
    pub commit: String,
    pub ecarts: Vec<Ecart>,
}

/// Des fichiers changés des deux côtés au même endroit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Conflits {
    /// Les deux versions y sont, entre des marques.
    pub marques: Vec<String>,
    /// Impossibles à mélanger : la version du fil est gardée.
    pub gardes: Vec<String>,
}

impl Conflits {
    pub fn est_vide(&self) -> bool {
        self.marques.is_empty() && self.gardes.is_empty()
    }
}

/// Ce qu'est devenu le travail d'un fil.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reunion {
    /// Ni le fil ni le projet n'ont rien de neuf.
    Rien,
    /// Ces fichiers sont entrés dans le projet.
    Faite(Vec<String>),
    /// Rien n'est entré : le fil doit régler ces conflits.
    Conflits(Conflits),
    /// Rien n'est entré : des marques restent dans ces fichiers.
    Marques(Vec<String>),
}

/// Un partage entier, sur une seule machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Partage {
    pub reunion: Reunion,
    /// Ce qui a changé dans le dossier du fil : le travail des autres.
    pub recus: Vec<String>,
    pub ecarts: Vec<Ecart>,
}

/// Un fichier resté sur une machine arrêtée de force.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reste {
    pub chemin: String,
    /// Le fil l'a aussi changé depuis qu'il a repris ailleurs.
    pub aussi_change: bool,
}

/// Ce qu'on a repris d'une machine arrêtée de force.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recuperation {
    pub repris: Vec<String>,
    pub conflits: Conflits,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sorte {
    Fichier,
    Executable,
    Lien,
}

impl Sorte {
    fn mode(self) -> &'static str {
        match self {
            Sorte::Fichier => "100644",
            Sorte::Executable => "100755",
            Sorte::Lien => "120000",
        }
    }

    fn lire(mode: &str) -> Option<Self> {
        [Sorte::Fichier, Sorte::Executable, Sorte::Lien]
            .into_iter()
            .find(|s| s.mode() == mode)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entree {
    sorte: Sorte,
    id: String,
}

type Arbre = BTreeMap<String, Entree>;

/// Les chemins qui ne sont pas les mêmes dans deux arbres.
fn ecarts_entre(a: &Arbre, b: &Arbre) -> Vec<String> {
    let tous: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
    tous.into_iter()
        .filter(|c| a.get(*c) != b.get(*c))
        .cloned()
        .collect()
}

/// Ce que le dépôt retient d'un fil : un commit par rôle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    /// Ce que son dossier contenait à son dernier partage.
    Fil,
    /// Son travail depuis.
    Secours,
    /// Le résultat d'une réunion, pas encore posé dans son dossier.
    Recu,
    /// Ce qui en est déjà entré dans le projet.
    Entre,
    /// L'état d'où il a repris sur cette machine.
    Reprise,
    /// Ce qui est resté sur une machine arrêtée de force.
    Reste,
}

impl Role {
    const TOUS: [Role; 6] = [
        Role::Fil,
        Role::Secours,
        Role::Recu,
        Role::Entre,
        Role::Reprise,
        Role::Reste,
    ];

    fn nom(self) -> &'static str {
        match self {
            Role::Fil => "fil",
            Role::Secours => "secours",
            Role::Recu => "recu",
            Role::Entre => "entre",
            Role::Reprise => "reprise",
            Role::Reste => "reste",
        }
    }
}

const COMMUN: &str = "refs/heads/commun";
/// Le début du message d'un commit qui laisse des conflits à régler ; un
/// chemin par ligne ensuite.
// pas-un-texte : le message d'un commit que Binome relit
const A_REGLER: &str = "Conflits à régler";
/// Au plus autant d'essais quand quelqu'un d'autre écrit en même temps.
const ESSAIS: usize = 3;

/// Le dépôt commun d'un projet.
pub struct Depot {
    git: Git,
    limites: Limites,
    /// Une opération à la fois ; et ce qu'on sait des fichiers déjà lus.
    memoire: Mutex<Memoire>,
}

/// Le dépôt pendant une opération.
struct Tenu<'a> {
    git: &'a Git,
    limites: Limites,
    memoire: MutexGuard<'a, Memoire>,
}

impl Depot {
    /// Ouvre le dépôt, ou le crée. `chemin` : un dossier à Binome, hors de
    /// portée des agents.
    pub fn ouvrir(chemin: &Path, limites: Limites) -> Result<Self, Echec> {
        Ok(Self {
            git: git::preparer(chemin)?,
            limites,
            memoire: Mutex::default(),
        })
    }

    fn tenir(&self) -> Tenu<'_> {
        Tenu {
            git: &self.git,
            limites: self.limites,
            memoire: self.memoire.lock().unwrap_or_else(PoisonError::into_inner),
        }
    }

    /// Les valeurs du coffre : un fichier qui en contient une ne part pas.
    pub fn taire(&self, secrets: Vec<String>) {
        self.tenir().memoire.taire(secrets);
    }

    /// Ouvre un fil : son dossier reçoit le projet tel qu'il est. Rend ce qui
    /// n'y est pas.
    pub fn ouvrir_fil(&self, id: &str, projet: &Path, dossier: &Path) -> Result<Vec<Ecart>, Echec> {
        verifier_id(id)?;
        let mut t = self.tenir();
        if t.role(id, Role::Fil)?.is_some() {
            return Err(Echec::DejaLa);
        }
        dossier_neuf(dossier)?;
        let (commun, ecarts) = t.relever(projet)?;
        let arbre = t.arbre(&commun)?;
        t.poser(dossier, &Arbre::new(), &arbre)?;
        t.noter(id, &[(Role::Fil, Some(&commun))])?;
        Ok(ecarts)
    }

    /// Ouvre un fil dont le dossier sera sur une autre machine, qui le fait
    /// avec [`Depot::refaire`]. Rend ce qui ne part pas.
    pub fn ouvrir_ailleurs(&self, id: &str, projet: &Path) -> Result<Vec<Ecart>, Echec> {
        verifier_id(id)?;
        let mut t = self.tenir();
        if t.role(id, Role::Fil)?.is_some() {
            return Err(Echec::DejaLa);
        }
        let (commun, ecarts) = t.relever(projet)?;
        t.noter(id, &[(Role::Fil, Some(&commun))])?;
        Ok(ecarts)
    }

    /// Où en est un fil ; rien s'il est inconnu.
    pub fn etat(&self, id: &str) -> Result<Option<Etat>, Echec> {
        verifier_id(id)?;
        let t = self.tenir();
        let dernier = match t.dernier(id) {
            Err(Echec::Inconnu) => return Ok(None),
            autre => autre?,
        };
        Ok(Some(Etat {
            dernier,
            a_poser: t.role(id, Role::Recu)?.is_some(),
        }))
    }

    /// Garde l'état du dossier d'un fil, même au milieu d'un tour.
    pub fn sauver(&self, id: &str, dossier: &Path) -> Result<Sauvegarde, Echec> {
        self.tenir().sauver(id, dossier)
    }

    /// Fait entrer dans le projet le travail sauvé d'un fil. Son dossier, qui
    /// peut être sur une autre machine, ne change qu'avec [`Depot::avancer`].
    pub fn reunir(&self, id: &str, projet: &Path, message: &str) -> Result<Reunion, Echec> {
        let mut t = self.tenir();
        insister(|| t.reunir(id, projet, message))
    }

    /// Pose dans le dossier d'un fil ce que la réunion a donné, et rend les
    /// fichiers changés. Il doit être tel qu'on l'a sauvé.
    pub fn avancer(&self, id: &str, dossier: &Path) -> Result<Vec<String>, Echec> {
        self.tenir().avancer(id, dossier)
    }

    /// Sauve, réunit et avance, quand le dossier du fil est sur la machine du
    /// projet.
    pub fn partager(
        &self,
        id: &str,
        dossier: &Path,
        projet: &Path,
        message: &str,
    ) -> Result<Partage, Echec> {
        let mut t = self.tenir();
        let mut entres = BTreeSet::new();
        insister(|| {
            let ecarts = t.sauver(id, dossier)?.ecarts;
            let mut reunion = t.reunir(id, projet, message)?;
            if let Reunion::Faite(chemins) = &mut reunion {
                // Un essai d'avant a pu déjà faire entrer des fichiers.
                entres.extend(std::mem::take(chemins));
                *chemins = entres.iter().cloned().collect();
            }
            let recus = t.avancer(id, dossier)?;
            Ok(Partage {
                reunion,
                recus,
                ecarts,
            })
        })
    }

    /// Refait le dossier d'un fil depuis son dernier état, sur la machine qui
    /// reprend son travail.
    pub fn refaire(&self, id: &str, dossier: &Path) -> Result<(), Echec> {
        verifier_id(id)?;
        let t = self.tenir();
        let etat = t.dernier(id)?;
        dossier_neuf(dossier)?;
        t.poser(dossier, &Arbre::new(), &t.arbre(&etat)?)?;
        t.noter(id, &[(Role::Reprise, Some(&etat))])
    }

    /// Ce qui est resté sur une machine arrêtée de force, et que le fil n'a
    /// pas.
    pub fn restes(&self, id: &str) -> Result<Vec<Reste>, Echec> {
        verifier_id(id)?;
        let t = self.tenir();
        let (Some(reste), Some(reprise)) = (t.role(id, Role::Reste)?, t.role(id, Role::Reprise)?)
        else {
            return Ok(Vec::new());
        };
        let (reste, reprise) = (t.arbre(&reste)?, t.arbre(&reprise)?);
        let ici = t.arbre(&t.dernier(id)?)?;
        Ok(ecarts_entre(&reprise, &reste)
            .into_iter()
            .filter(|c| ici.get(c) != reste.get(c))
            .map(|chemin| Reste {
                aussi_change: ici.get(&chemin) != reprise.get(&chemin),
                chemin,
            })
            .collect())
    }

    /// Mêle ces restes au dossier du fil. Changé des deux côtés, un fichier
    /// garde les deux versions entre des marques, ou celle du fil.
    pub fn recuperer(&self, id: &str, dossier: &Path) -> Result<Recuperation, Echec> {
        verifier_id(id)?;
        let mut t = self.tenir();
        let (Some(reste), Some(reprise)) = (t.role(id, Role::Reste)?, t.role(id, Role::Reprise)?)
        else {
            return Err(Echec::Inconnu);
        };
        let ici = t.sauver(id, dossier)?.commit;
        // pas-un-texte : le message d'un commit, dans un dépôt interne
        let la = t.commettre(&reste, &[&reprise], "Restes d'une machine arrêtée")?;
        let (arbre, conflits) = t.fusionner(&ici, &la)?;
        let repris = t.poser(dossier, &t.arbre(&ici)?, &t.arbre(&arbre)?)?;
        let fil = t.role(id, Role::Fil)?.ok_or(Echec::Inconnu)?;
        let mut a_regler = t.a_regler(&fil)?;
        a_regler.extend(conflits.marques.iter().cloned());
        let fil = t.commettre(&fil, &[&fil], &message_a_regler(&a_regler))?;
        t.noter(
            id,
            &[
                (Role::Fil, Some(&fil)),
                (Role::Reste, None),
                (Role::Reprise, None),
            ],
        )?;
        Ok(Recuperation { repris, conflits })
    }

    /// Oublie ces restes.
    pub fn oublier_restes(&self, id: &str) -> Result<(), Echec> {
        verifier_id(id)?;
        self.tenir().noter(id, &[(Role::Reste, None)])
    }

    /// Oublie un fil ; ce qui est entré dans le projet y reste.
    pub fn retirer(&self, id: &str) -> Result<(), Echec> {
        verifier_id(id)?;
        self.tenir().noter(id, &Role::TOUS.map(|r| (r, None)))
    }

    /// Rend la place des états que plus rien ne retient, après deux jours.
    pub fn menage(&self) -> Result<(), Echec> {
        let t = self.tenir();
        t.git
            .faire(&["gc", "--quiet", "--prune=2.days.ago"], b"")
            .map(drop)
    }
}

/// Recommence tant que quelqu'un d'autre écrit en même temps.
fn insister<T>(mut faire: impl FnMut() -> Result<T, Echec>) -> Result<T, Echec> {
    for _ in 1..ESSAIS {
        match faire() {
            Err(Echec::Occupe(_)) => {}
            autre => return autre,
        }
    }
    faire()
}

/// L'id d'un fil devient un nom dans le dépôt.
fn verifier_id(id: &str) -> Result<(), Echec> {
    let sur = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if id.is_empty() || !id.chars().all(sur) {
        return Err(Echec::Inconnu);
    }
    Ok(())
}

/// Pose un fichier privé dans un dossier où un agent écrit, d'un coup et sans
/// suivre de lien. Hors de tout partage : c'est la configuration d'un harness.
pub fn deposer(dossier: &Path, chemin: &str, octets: &[u8]) -> std::io::Result<()> {
    if !parcours::chemin_sur(chemin) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    disque::ecrire_prive(dossier, chemin, octets)
}

/// Crée le dossier ; s'il existe, il doit être vide.
fn dossier_neuf(dossier: &Path) -> Result<(), Echec> {
    std::fs::create_dir_all(dossier)?;
    if std::fs::read_dir(dossier)?.next().is_some() {
        return Err(Echec::DejaLa);
    }
    Ok(())
}

fn message_a_regler(chemins: &BTreeSet<String>) -> String {
    let mut lignes = vec![A_REGLER, ""];
    lignes.extend(chemins.iter().map(String::as_str));
    lignes.join("\n")
}

/// Y a-t-il dans ce fichier des marques de conflit ?
fn a_des_marques(octets: &[u8]) -> bool {
    octets
        .split(|b| *b == b'\n')
        .any(|l| l.starts_with(b"<<<<<<< ") || l.starts_with(b">>>>>>> "))
}

impl Tenu<'_> {
    /// Le commit d'une référence.
    fn reference(&self, nom: &str) -> Result<Option<String>, Echec> {
        let lue = self
            .git
            .essayer(&["rev-parse", "--verify", "--quiet", nom], b"")?;
        let id = String::from_utf8_lossy(&lue.sortie).trim().to_string();
        Ok((lue.code == Some(0)).then_some(id))
    }

    fn role(&self, id: &str, role: Role) -> Result<Option<String>, Echec> {
        self.reference(&nom_de(id, role))
    }

    /// Le dernier état connu du dossier d'un fil.
    fn dernier(&self, id: &str) -> Result<String, Echec> {
        match self.role(id, Role::Secours)? {
            Some(c) => Ok(c),
            None => self.role(id, Role::Fil)?.ok_or(Echec::Inconnu),
        }
    }

    /// Change plusieurs références d'un fil d'un coup ; `None` efface.
    fn noter(&self, id: &str, roles: &[(Role, Option<&str>)]) -> Result<(), Echec> {
        let mut ordres = String::new();
        for (role, commit) in roles {
            let nom = nom_de(id, *role);
            ordres += &match commit {
                Some(c) => format!("update {nom} {c}\n"),
                None => format!("delete {nom}\n"),
            };
        }
        self.git
            .faire(&["update-ref", "--stdin"], ordres.as_bytes())
            .map(drop)
    }

    /// Les fichiers d'un commit, ou d'un arbre. Il vient parfois d'une autre
    /// machine : tout ce qui sort de l'ordinaire est refusé.
    fn arbre(&self, commit: &str) -> Result<Arbre, Echec> {
        let liste = self.git.faire(&["ls-tree", "-r", "-z", commit], b"")?;
        liste
            .split(|b| *b == 0)
            .filter(|l| !l.is_empty())
            .map(|ligne| {
                let lue = std::str::from_utf8(ligne).ok().and_then(|l| {
                    let (tete, chemin) = l.split_once('\t')?;
                    let mut mots = tete.split(' ');
                    let sorte = Sorte::lire(mots.next()?)?;
                    let id = mots.nth(1)?.to_string();
                    parcours::chemin_sur(chemin).then(|| (chemin.to_string(), Entree { sorte, id }))
                });
                lue.ok_or_else(|| Echec::Refuse(String::from_utf8_lossy(ligne).into_owned()))
            })
            .collect()
    }

    /// Un commit neuf, avec les fichiers de `arbre`.
    fn commettre(&self, arbre: &str, parents: &[&str], message: &str) -> Result<String, Echec> {
        let arbre = format!("{arbre}^{{tree}}");
        let mut args = vec!["commit-tree", &arbre, "-F", "-"];
        for p in parents {
            args.extend(["-p", p]);
        }
        let id = self.git.faire(&args, message.as_bytes())?;
        Ok(String::from_utf8_lossy(&id).trim().to_string())
    }

    /// Relève le projet tel qu'il est : l'humain et ses programmes y écrivent
    /// aussi.
    fn relever(&mut self, projet: &Path) -> Result<(String, Vec<Ecart>), Echec> {
        let avant = self.reference(COMMUN)?;
        let parents: Vec<&str> = avant.as_deref().into_iter().collect();
        // pas-un-texte : le message d'un commit, dans un dépôt interne
        let Photo { commit, ecarts } = self.photographier(projet, &parents, None, "Projet")?;
        self.git.faire(&["update-ref", COMMUN, &commit], b"")?;
        Ok((commit, ecarts))
    }

    fn sauver(&mut self, id: &str, dossier: &Path) -> Result<Sauvegarde, Echec> {
        verifier_id(id)?;
        let mut parents = vec![self.role(id, Role::Fil)?.ok_or(Echec::Inconnu)?];
        for role in [Role::Entre, Role::Reprise] {
            parents.extend(self.role(id, role)?.filter(|c| !parents.contains(c)));
        }
        let parents: Vec<&str> = parents.iter().map(String::as_str).collect();
        let dernier = self.role(id, Role::Secours)?;
        let Photo { commit, ecarts } =
            self.photographier(dossier, &parents, dernier.as_deref(), "Secours")?;
        if dernier.as_ref() != Some(&commit) {
            // Le résultat d'une réunion d'avant ne vaut plus pour cet état.
            self.noter(id, &[(Role::Secours, Some(&commit)), (Role::Recu, None)])?;
        }
        Ok(Sauvegarde { commit, ecarts })
    }

    /// Fusionne deux commits sans toucher à aucun dossier. Rend l'arbre, et
    /// ses conflits.
    fn fusionner(&self, fil: &str, projet: &str) -> Result<(String, Conflits), Echec> {
        // Ces deux noms sont ceux que l'agent lit dans les marques.
        let ordres = format!("update refs/heads/ce-fil {fil}\nupdate refs/heads/projet {projet}\n");
        self.git
            .faire(&["update-ref", "--stdin"], ordres.as_bytes())?;
        let fait = self.git.essayer(
            &[
                "merge-tree",
                "--write-tree",
                "-z",
                "--name-only",
                "--no-messages",
                "ce-fil",
                "projet",
            ],
            b"",
        )?;
        if !matches!(fait.code, Some(0 | 1)) {
            return Err(fait.echec());
        }
        let texte = String::from_utf8_lossy(&fait.sortie).into_owned();
        let mut morceaux = texte.split('\0').filter(|m| !m.is_empty());
        let arbre = morceaux.next().unwrap_or_default().to_string();
        let noms: BTreeSet<String> = morceaux.map(String::from).collect();
        let marques = self.marques(&arbre, &noms)?;
        let gardes = noms.into_iter().filter(|n| !marques.contains(n)).collect();
        Ok((arbre, Conflits { marques, gardes }))
    }

    /// Ceux de ces fichiers qui portent des marques de conflit.
    fn marques(&self, commit: &str, noms: &BTreeSet<String>) -> Result<Vec<String>, Echec> {
        if noms.is_empty() {
            return Ok(Vec::new());
        }
        let arbre = self.arbre(commit)?;
        let (chemins, ids): (Vec<&String>, Vec<&str>) = noms
            .iter()
            .filter_map(|n| Some((n, arbre.get(n)?.id.as_str())))
            .unzip();
        let mut out = Vec::new();
        self.git.contenus(&ids, |i, octets| {
            if a_des_marques(&octets) {
                out.push(chemins[i].clone());
            }
            Ok(())
        })?;
        Ok(out)
    }

    /// Les conflits que ce commit a laissés à régler.
    fn a_regler(&self, commit: &str) -> Result<BTreeSet<String>, Echec> {
        let message = self.git.faire(&["log", "-1", "--format=%B", commit], b"")?;
        let message = String::from_utf8_lossy(&message);
        Ok(match message.strip_prefix(A_REGLER) {
            Some(suite) => suite
                .lines()
                .filter(|l| !l.is_empty())
                .map(String::from)
                .collect(),
            None => BTreeSet::new(),
        })
    }

    fn reunir(&mut self, id: &str, projet: &Path, message: &str) -> Result<Reunion, Echec> {
        verifier_id(id)?;
        let fil = self.role(id, Role::Fil)?.ok_or(Echec::Inconnu)?;
        let secours = self.role(id, Role::Secours)?.ok_or(Echec::Inconnu)?;
        let restent = self.marques(&secours, &self.a_regler(&fil)?)?;
        if !restent.is_empty() {
            return Ok(Reunion::Marques(restent));
        }
        let travail = self.arbre(&secours)?;
        let rien_de_neuf = travail == self.arbre(&fil)?;
        let (commun, _) = self.relever(projet)?;
        if rien_de_neuf {
            if commun == fil {
                return Ok(Reunion::Rien);
            }
            self.noter(id, &[(Role::Recu, Some(&commun)), (Role::Entre, None)])?;
            return Ok(Reunion::Faite(Vec::new()));
        }
        let (arbre, conflits) = self.fusionner(&secours, &commun)?;
        let parents = [secours.as_str(), commun.as_str()];
        if !conflits.est_vide() {
            let a_regler = conflits.marques.iter().cloned().collect();
            let recu = self.commettre(&arbre, &parents, &message_a_regler(&a_regler))?;
            self.noter(id, &[(Role::Recu, Some(&recu)), (Role::Entre, None)])?;
            return Ok(Reunion::Conflits(conflits));
        }
        let recu = self.commettre(&arbre, &parents, message)?;
        let entres = self.poser(projet, &self.arbre(&commun)?, &self.arbre(&recu)?)?;
        self.git.faire(&["update-ref", COMMUN, &recu], b"")?;
        let notes = [(Role::Recu, Some(&*recu)), (Role::Entre, Some(&*secours))];
        self.noter(id, &notes)?;
        Ok(Reunion::Faite(entres))
    }

    fn avancer(&mut self, id: &str, dossier: &Path) -> Result<Vec<String>, Echec> {
        verifier_id(id)?;
        let Some(recu) = self.role(id, Role::Recu)? else {
            return Ok(Vec::new());
        };
        let avant = self.arbre(&self.dernier(id)?)?;
        let recus = self.poser(dossier, &avant, &self.arbre(&recu)?)?;
        self.noter(
            id,
            &[
                (Role::Fil, Some(&recu)),
                (Role::Secours, None),
                (Role::Recu, None),
                (Role::Entre, None),
            ],
        )?;
        Ok(recus)
    }
}

fn nom_de(id: &str, role: Role) -> String {
    format!("refs/binome/{}/{id}", role.nom())
}

#[cfg(test)]
mod tests;
