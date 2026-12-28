//! D'où viennent les méthodes (docs/methodes.md § 2) : un dossier par source,
//! et à côté ce que Binome en retient : ce qu'il a écrit ou que l'humain a
//! accepté, les versions d'avant, ce qui est coupé, ce qui a servi.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use binome_langue::donnees::document;
use binome_langue::tr;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use super::fiche::{FICHIER, Fiche, verifier_nom};
use crate::chat::now_rfc3339;

const MAX_METHODES: usize = 200;
const MAX_FICHIERS: usize = 200;
/// Un dossier de méthode, en octets.
const MAX_DOSSIER: u64 = 5 << 20;
/// Tous ceux d'une source : ils se relisent à chaque demande.
const MAX_SOURCE: u64 = 20 << 20;
const MAX_VERSIONS: usize = 20;
const SUIVI: &str = "suivi.json";
const VERSIONS: &str = "versions";

/// Une seule écriture à la fois : la source commune sert à tous les projets.
static ECRITURE: Mutex<()> = Mutex::new(());

/// Les méthodes livrées avec Binome.
const LIVREES: [(&str, &str, &str); 5] = [
    (
        "aider-a-choisir",
        include_str!("../../methodes/aider-a-choisir/SKILL.md"),
        include_str!("../../methodes/aider-a-choisir/SKILL.en.md"),
    ),
    (
        "concevoir-une-interface",
        include_str!("../../methodes/concevoir-une-interface/SKILL.md"),
        include_str!("../../methodes/concevoir-une-interface/SKILL.en.md"),
    ),
    (
        "corriger-un-bug",
        include_str!("../../methodes/corriger-un-bug/SKILL.md"),
        include_str!("../../methodes/corriger-un-bug/SKILL.en.md"),
    ),
    (
        "expliquer",
        include_str!("../../methodes/expliquer/SKILL.md"),
        include_str!("../../methodes/expliquer/SKILL.en.md"),
    ),
    (
        "relire-un-travail",
        include_str!("../../methodes/relire-un-travail/SKILL.md"),
        include_str!("../../methodes/relire-un-travail/SKILL.en.md"),
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Genre {
    Projet,
    Commun,
    Livree,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Erreur {
    Absente(String),
    /// Elle n'est pas, ou plus, comme celui qui l'écrit l'a vue.
    Conflit(String),
    Refus(String),
}

impl Erreur {
    pub(crate) fn texte(self) -> String {
        match self {
            Erreur::Absente(t) | Erreur::Conflit(t) | Erreur::Refus(t) => t,
        }
    }
}

type Fait<T> = Result<T, Erreur>;

fn absente(nom: &str) -> Erreur {
    Erreur::Absente(tr!("Méthode introuvable : « {nom} »."))
}

fn disque(e: impl std::fmt::Display) -> Erreur {
    Erreur::Refus(tr!("Le dossier des méthodes ne s'écrit pas : {e}."))
}

/// Une version d'avant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Version {
    pub(crate) id: String,
    pub(crate) quand: String,
    pub(crate) auteur: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Servie {
    pub(crate) fois: u32,
    pub(crate) quand: String,
    pub(crate) agent: String,
}

/// Ce que Binome retient d'une source.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Suivi {
    /// L'empreinte que l'humain ou Binome a vue, par méthode.
    connues: BTreeMap<String, String>,
    /// Qui a écrit celle d'aujourd'hui, et quand.
    ecrites: BTreeMap<String, (String, String)>,
    /// La plus récente d'abord ; avec elle, si elle était acceptée.
    versions: BTreeMap<String, Vec<(Version, bool)>>,
    /// Projet seulement : les noms coupés, et ce qui a servi.
    pub(crate) coupees: BTreeSet<String>,
    pub(crate) servies: BTreeMap<String, Servie>,
}

/// Une méthode telle qu'elle est sur le disque.
#[derive(Debug, Clone)]
pub(crate) struct Lue {
    pub(crate) nom: String,
    pub(crate) brut: String,
    pub(crate) fiche: Result<Fiche, String>,
    /// À côté de `SKILL.md`.
    pub(crate) fichiers: Vec<String>,
    pub(crate) empreinte: String,
    /// Binome l'a écrite, ou l'humain l'a acceptée, telle quelle.
    pub(crate) connue: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Source {
    pub(crate) genre: Genre,
    /// La racine sûre, puis les dossiers qui y mènent aux méthodes.
    racine: PathBuf,
    chemin: &'static [&'static str],
    suivi: PathBuf,
}

/// Les fichiers d'un dossier de méthode, triés, avec leur contenu.
pub(super) type Contenu = Vec<(String, Vec<u8>)>;

fn empreinte(contenu: &Contenu) -> String {
    let mut h = Sha256::new();
    for (nom, octets) in contenu {
        for morceau in [nom.as_bytes(), octets] {
            h.update((morceau.len() as u64).to_le_bytes());
            h.update(morceau);
        }
    }
    h.finalize().iter().map(|o| format!("{o:02x}")).collect()
}

/// Lit un dossier de méthode, sans suivre aucun lien.
fn contenu(dossier: &Path, reste: &mut u64) -> Result<Contenu, String> {
    let mut out = Contenu::new();
    let mut place = MAX_DOSSIER;
    for entree in WalkDir::new(dossier) {
        let entree = entree.map_err(|e| tr!("Son dossier ne se lit pas : {e}."))?;
        let nom = entree.path().strip_prefix(dossier).unwrap_or(entree.path());
        let nom = nom
            .to_str()
            .ok_or(tr!("Un de ses fichiers a un nom illisible."))?;
        if entree.file_type().is_dir() {
            continue;
        }
        if !entree.file_type().is_file() {
            return Err(tr!("« {nom} » est un lien ou un fichier spécial : refusé."));
        }
        let taille = entree.metadata().map_or(u64::MAX, |m| m.len());
        if out.len() == MAX_FICHIERS || taille > place {
            return Err(tr!(
                "Son dossier est trop gros : {MAX_FICHIERS} fichiers et {} Mo au plus.",
                MAX_DOSSIER >> 20
            ));
        }
        if taille > *reste {
            return Err(tr!(
                "Les méthodes de cette source font plus de {} Mo ensemble.",
                MAX_SOURCE >> 20
            ));
        }
        place -= taille;
        *reste -= taille;
        let octets = fs::read(entree.path()).map_err(|e| format!("« {nom} » : {e}."))?;
        out.push((nom.replace('\\', "/"), octets));
    }
    trier(&mut out);
    Ok(out)
}

fn lue(nom: &str, contenu: Result<Contenu, String>, connue: impl Fn(&str) -> bool) -> Lue {
    let vide = |raison: String| Lue {
        nom: nom.into(),
        brut: String::new(),
        fiche: Err(raison),
        fichiers: Vec::new(),
        empreinte: String::new(),
        connue: false,
    };
    let contenu = match contenu {
        Ok(c) => c,
        Err(e) => return vide(e),
    };
    let Some((_, octets)) = contenu.iter().find(|(n, _)| n == FICHIER) else {
        return vide(tr!("Il manque {FICHIER} dans son dossier."));
    };
    let empreinte = empreinte(&contenu);
    let brut = String::from_utf8_lossy(octets).into_owned();
    Lue {
        nom: nom.into(),
        fiche: Fiche::lire(nom, &brut),
        brut,
        fichiers: contenu
            .iter()
            .filter(|(n, _)| n != FICHIER)
            .map(|(n, _)| n.clone())
            .collect(),
        connue: connue(&empreinte),
        empreinte,
    }
}

/// Écrit un fichier d'un coup, sans jamais suivre un lien posé là.
fn poser(dossier: &Path, texte: &str) -> std::io::Result<()> {
    let mut b = tempfile::Builder::new();
    #[cfg(unix)]
    b.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o644));
    let mut f = b.prefix(".methode").tempfile_in(dossier)?;
    std::io::Write::write_all(&mut f, texte.as_bytes())?;
    f.persist(dossier.join(FICHIER))
        .map(drop)
        .map_err(|e| e.error)
}

/// Copie les fichiers d'un dossier de méthode, droits compris.
fn copier_dossier(de: &Path, vers: &Path) -> Fait<()> {
    let fichiers = contenu(de, &mut u64::MAX.clone()).map_err(Erreur::Refus)?;
    for (nom, _) in fichiers {
        let cible = vers.join(&nom);
        fs::create_dir_all(cible.parent().unwrap_or(vers)).map_err(disque)?;
        fs::copy(de.join(&nom), &cible).map_err(disque)?;
    }
    Ok(())
}

impl Source {
    pub(crate) fn projet(travail: &Path, suivi: PathBuf) -> Source {
        Source {
            genre: Genre::Projet,
            racine: travail.into(),
            chemin: &[".agents", "skills"],
            suivi,
        }
    }

    pub(crate) fn commune((dossier, suivi): (PathBuf, PathBuf)) -> Source {
        Source {
            genre: Genre::Commun,
            racine: dossier,
            chemin: &[],
            suivi,
        }
    }

    pub(crate) fn livree() -> Source {
        Source {
            genre: Genre::Livree,
            racine: PathBuf::new(),
            chemin: &[],
            suivi: PathBuf::new(),
        }
    }

    /// Le dossier des méthodes ; `Err` : un lien sur le chemin mènerait
    /// ailleurs.
    fn dossier(&self) -> Result<PathBuf, String> {
        let mut d = self.racine.clone();
        for m in self.chemin {
            d.push(m);
            if d.is_symlink() {
                return Err(tr!("« {} » est un lien : refusé.", self.chemin.join("/")));
            }
        }
        Ok(d)
    }

    pub(crate) fn suivi(&self) -> Suivi {
        let lu = fs::read(self.suivi.join(SUIVI)).ok();
        lu.and_then(|o| serde_json::from_slice(&o).ok())
            .unwrap_or_default()
    }

    fn garder(&self, suivi: &Suivi) -> Fait<()> {
        fs::create_dir_all(&self.suivi).map_err(disque)?;
        let octets = serde_json::to_vec_pretty(suivi).map_err(disque)?;
        binome_store::write_atomic(&self.suivi.join(SUIVI), &octets).map_err(disque)
    }

    /// Change ce que Binome retient, sans toucher aux méthodes.
    pub(crate) fn suivre(&self, f: impl FnOnce(&mut Suivi)) -> Fait<()> {
        let _seul = ECRITURE.lock().unwrap_or_else(|e| e.into_inner());
        let mut suivi = self.suivi();
        f(&mut suivi);
        self.garder(&suivi)
    }

    fn lire_avec(&self, nom: &str, suivi: &Suivi, reste: &mut u64) -> Option<Lue> {
        if self.genre == Genre::Livree {
            let (_, francais, anglais) = LIVREES.iter().find(|(n, _, _)| *n == nom)?;
            let brut = document(francais, &[("en", anglais)]);
            let c = vec![(FICHIER.to_string(), brut.as_bytes().to_vec())];
            return Some(lue(nom, Ok(c), |_| true));
        }
        let dossier = self.dossier().ok()?.join(nom);
        let meta = dossier.symlink_metadata().ok()?;
        let c = if meta.is_dir() {
            contenu(&dossier, reste)
        } else if meta.is_symlink() {
            Err(tr!("Son dossier est un lien : refusé.").into())
        } else {
            return None;
        };
        Some(lue(nom, c, |e| {
            suivi.connues.get(nom).is_some_and(|c| c == e)
        }))
    }

    pub(crate) fn lire(&self, nom: &str) -> Option<Lue> {
        verifier_nom(nom).ok()?;
        self.lire_avec(nom, &self.suivi(), &mut MAX_SOURCE.clone())
    }

    /// Toutes, par nom ; un dossier au nom invalide n'en est pas une.
    pub(crate) fn toutes(&self) -> Vec<Lue> {
        let mut noms: Vec<String> = if self.genre == Genre::Livree {
            LIVREES.iter().map(|(n, _, _)| n.to_string()).collect()
        } else {
            let lus = self.dossier().ok().and_then(|d| fs::read_dir(d).ok());
            lus.into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| verifier_nom(n).is_ok())
                .collect()
        };
        noms.sort();
        noms.truncate(MAX_METHODES);
        let (suivi, mut reste) = (self.suivi(), MAX_SOURCE);
        noms.iter()
            .filter_map(|n| self.lire_avec(n, &suivi, &mut reste))
            .collect()
    }

    /// Le texte d'un fichier d'une méthode.
    pub(crate) fn fichier(&self, nom: &str, chemin: &str) -> Fait<String> {
        let l = self.lire(nom).ok_or_else(|| absente(nom))?;
        if chemin == FICHIER {
            return Ok(l.brut);
        }
        if !l.fichiers.iter().any(|f| f == chemin) {
            return Err(Erreur::Absente(tr!("Fichier introuvable : « {chemin} ».")));
        }
        let dossier = self.dossier().map_err(Erreur::Refus)?;
        let octets = fs::read(dossier.join(nom).join(chemin)).map_err(disque)?;
        String::from_utf8(octets)
            .map_err(|_| Erreur::Refus(tr!("« {chemin} » n'est pas du texte.")))
    }

    pub(crate) fn versions(&self, nom: &str) -> Vec<Version> {
        let toutes = self.suivi().versions.remove(nom).unwrap_or_default();
        toutes.into_iter().map(|(v, _)| v).collect()
    }

    /// Les méthodes retirées qu'on peut encore remettre, et leur version.
    pub(crate) fn retirees(&self) -> Vec<(String, Version)> {
        let versions = self.suivi().versions.into_iter();
        versions
            .filter(|(nom, _)| self.lire(nom).is_none())
            .filter_map(|(nom, v)| Some((nom, v.into_iter().next()?.0)))
            .collect()
    }

    fn modifiable(&self) -> Fait<()> {
        if self.genre == Genre::Livree {
            return Err(Erreur::Refus(
                tr!("Une méthode livrée avec Binome ne change pas : copie-la dans le projet.")
                    .into(),
            ));
        }
        Ok(())
    }

    fn place_version(&self, nom: &str, id: &str) -> PathBuf {
        self.suivi.join(VERSIONS).join(nom).join(id)
    }

    /// Garde ce qu'il y a maintenant : tout le dossier (`entier`), ou le seul
    /// `SKILL.md`.
    fn verser(&self, suivi: &mut Suivi, l: &Lue, entier: bool) -> Fait<Version> {
        let versions = suivi.versions.entry(l.nom.clone()).or_default();
        let derniere = versions.first().and_then(|(v, _)| v.id.parse().ok());
        let id = (derniere.unwrap_or(0u64) + 1).to_string();
        let place = self.place_version(&l.nom, &id);
        // Rien n'y reste d'un suivi perdu.
        let _ = fs::remove_dir_all(&place);
        fs::create_dir_all(&place).map_err(disque)?;
        if entier {
            let dossier = self.dossier().map_err(Erreur::Refus)?;
            copier_dossier(&dossier.join(&l.nom), &place)?;
        } else {
            fs::write(place.join(FICHIER), &l.brut).map_err(disque)?;
        }
        let ecrite = suivi.ecrites.remove(&l.nom).filter(|_| l.connue);
        let (auteur, quand) =
            ecrite.unwrap_or_else(|| (tr!("Écrite ailleurs").into(), now_rfc3339()));
        let v = Version { id, quand, auteur };
        versions.insert(0, (v.clone(), l.connue));
        for (vieille, _) in versions.drain(versions.len().min(MAX_VERSIONS)..) {
            let _ = fs::remove_dir_all(self.place_version(&l.nom, &vieille.id));
        }
        Ok(v)
    }

    fn noter(&self, suivi: &mut Suivi, nom: &str, empreinte: String, auteur: &str) -> Fait<()> {
        suivi.connues.insert(nom.into(), empreinte);
        suivi
            .ecrites
            .insert(nom.into(), (auteur.into(), now_rfc3339()));
        self.garder(suivi)
    }

    /// Le dossier d'une méthode, créé s'il manque.
    fn preparer(&self, nom: &str) -> Fait<PathBuf> {
        let d = self.dossier().map_err(Erreur::Refus)?;
        let place = d.join(nom);
        if !place.exists() && fs::read_dir(&d).is_ok_and(|l| l.count() >= MAX_METHODES) {
            return Err(Erreur::Refus(tr!("{MAX_METHODES} méthodes au plus.")));
        }
        fs::create_dir_all(&place).map_err(disque)?;
        Ok(place)
    }

    /// Écrit `SKILL.md`. `attendue` : l'empreinte de celle qu'on remplace ;
    /// `None` : elle n'existe pas.
    pub(crate) fn ecrire(&self, fiche: &Fiche, attendue: Option<&str>, auteur: &str) -> Fait<()> {
        self.modifiable()?;
        verifier_nom(&fiche.nom).map_err(Erreur::Refus)?;
        let _seul = ECRITURE.lock().unwrap_or_else(|e| e.into_inner());
        self.remplacer(&fiche.nom, &fiche.brut(), attendue, auteur)
    }

    /// Sous le verrou.
    fn remplacer(&self, nom: &str, brut: &str, attendue: Option<&str>, auteur: &str) -> Fait<()> {
        let avant = self.lire(nom);
        if avant.as_ref().map(|l| l.empreinte.as_str()) != attendue {
            return Err(Erreur::Conflit(if avant.is_some() {
                tr!("« {nom} » existe déjà, ou a changé depuis que tu l'as lue.")
            } else {
                tr!("« {nom} » a été retirée depuis que tu l'as lue.")
            }));
        }
        if avant.as_ref().is_some_and(|l| !l.connue) {
            return Err(Erreur::Conflit(tr!(
                "« {nom} » a été écrite ailleurs : il faut d'abord la relire et l'accepter."
            )));
        }
        let place = self.preparer(nom)?;
        let mut suite = contenu(&place, &mut MAX_SOURCE.clone()).map_err(Erreur::Refus)?;
        let mut suivi = self.suivi();
        if let Some(avant) = &avant {
            // Un script changé à l'instant ne devient pas connu en passant.
            if empreinte(&suite) != avant.empreinte {
                return Err(Erreur::Conflit(tr!("« {nom} » vient de changer.")));
            }
            if avant.brut != brut {
                self.verser(&mut suivi, avant, false)?;
            }
        }
        poser(&place, brut).map_err(disque)?;
        suite.retain(|(n, _)| n != FICHIER);
        suite.push((FICHIER.into(), brut.into()));
        trier(&mut suite);
        self.noter(&mut suivi, nom, empreinte(&suite), auteur)
    }

    /// Retire une méthode, dossier entier ; rend de quoi la remettre.
    pub(crate) fn retirer(&self, nom: &str) -> Fait<Version> {
        self.modifiable()?;
        let _seul = ECRITURE.lock().unwrap_or_else(|e| e.into_inner());
        let l = self.lire(nom).ok_or_else(|| absente(nom))?;
        if l.empreinte.is_empty() {
            let raison = l.fiche.err().unwrap_or_default();
            return Err(Erreur::Refus(tr!("{raison} Retire son dossier toi-même.")));
        }
        let mut suivi = self.suivi();
        let v = self.verser(&mut suivi, &l, true)?;
        suivi.connues.remove(nom);
        let dossier = self.dossier().map_err(Erreur::Refus)?.join(nom);
        self.garder(&suivi)?;
        fs::remove_dir_all(dossier).map_err(disque)?;
        Ok(v)
    }

    pub(crate) fn accepter(&self, nom: &str, vue: &str, auteur: &str) -> Fait<()> {
        self.modifiable()?;
        let _seul = ECRITURE.lock().unwrap_or_else(|e| e.into_inner());
        let l = self.lire(nom).ok_or_else(|| absente(nom))?;
        if l.empreinte != vue {
            return Err(Erreur::Conflit(tr!(
                "« {nom} » a changé pendant que tu la lisais."
            )));
        }
        l.fiche.map_err(Erreur::Refus)?;
        self.noter(&mut self.suivi(), nom, l.empreinte, auteur)
    }

    /// Copie le dossier entier d'une méthode d'une autre source.
    pub(crate) fn copier(&self, de: &Source, nom: &str, auteur: &str) -> Fait<()> {
        self.modifiable()?;
        let l = de.lire(nom).ok_or_else(|| absente(nom))?;
        let _seul = ECRITURE.lock().unwrap_or_else(|e| e.into_inner());
        if !l.connue {
            return Err(Erreur::Conflit(tr!("Relis « {nom} » avant de la copier.")));
        }
        l.fiche.map_err(Erreur::Refus)?;
        if self.lire(nom).is_some() {
            return Err(Erreur::Conflit(tr!("« {nom} » y existe déjà.")));
        }
        let place = self.preparer(nom)?;
        if de.genre == Genre::Livree {
            poser(&place, &l.brut).map_err(disque)?;
        } else {
            copier_dossier(&de.dossier().map_err(Erreur::Refus)?.join(nom), &place)?;
        }
        self.noter(&mut self.suivi(), nom, l.empreinte, auteur)
    }

    fn version(&self, suivi: &Suivi, nom: &str, id: &str) -> Fait<(PathBuf, bool)> {
        let connue = suivi.versions.get(nom).and_then(|l| {
            let mut l = l.iter();
            l.find(|(v, _)| v.id == id).map(|(_, connue)| *connue)
        });
        let connue = connue.ok_or_else(|| Erreur::Absente(tr!("Version introuvable.").into()))?;
        Ok((self.place_version(nom, id), connue))
    }

    pub(crate) fn lire_version(&self, nom: &str, id: &str) -> Fait<String> {
        let (place, _) = self.version(&self.suivi(), nom, id)?;
        fs::read_to_string(place.join(FICHIER)).map_err(disque)
    }

    /// Remet une version : son texte, et tout son dossier si la méthode n'est
    /// plus là.
    pub(crate) fn remettre(&self, nom: &str, id: &str, auteur: &str) -> Fait<()> {
        self.modifiable()?;
        let _seul = ECRITURE.lock().unwrap_or_else(|e| e.into_inner());
        let mut suivi = self.suivi();
        let (place, connue) = self.version(&suivi, nom, id)?;
        if let Some(l) = self.lire(nom) {
            if !connue {
                return Err(Erreur::Conflit(
                    tr!("Cette version venait d'ailleurs et n'a pas été acceptée.").into(),
                ));
            }
            let brut = fs::read_to_string(place.join(FICHIER)).map_err(disque)?;
            return self.remplacer(nom, &brut, Some(&l.empreinte), auteur);
        }
        let c = contenu(&place, &mut MAX_SOURCE.clone()).map_err(Erreur::Refus)?;
        copier_dossier(&place, &self.preparer(nom)?)?;
        if connue {
            return self.noter(&mut suivi, nom, empreinte(&c), auteur);
        }
        self.garder(&suivi)
    }
}

/// Le même ordre partout : l'empreinte en dépend.
pub(super) fn trier(contenu: &mut Contenu) {
    contenu.sort_by(|a, b| a.0.split('/').cmp(b.0.split('/')));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_methodes_livrees_disent_la_meme_chose_en_anglais() {
        for (nom, francais, anglais) in LIVREES {
            let [a, b] = [francais, anglais].map(|t| Fiche::lire(nom, t).unwrap());
            assert_eq!(a.mots, b.mots, "{nom}");
            assert_eq!((a.outils, a.rigueur), (b.outils, b.rigueur), "{nom}");
            assert_ne!(a.description, b.description, "{nom}");
            let etapes = |t: &str| {
                t.lines()
                    .filter(|l| l.starts_with(char::is_numeric))
                    .count()
            };
            assert_eq!(etapes(francais), etapes(anglais), "{nom}");
            assert!(etapes(francais) > 3, "{nom}");
        }
    }
}
