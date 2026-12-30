//! Les plugins sur le disque, et ce que chaque projet en retient (voir
//! `docs/plugins.md` § 2) :
//!
//! ```text
//! .plugins/<nom>/<empreinte>/{fiche.json, contenu/}   installé
//! .plugins/.attente/<empreinte>/…                     examiné, pas installé
//! .plugins/.partout.json                              allumés partout
//! ```

use std::collections::HashSet;
use std::fs;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use binome_core::loro::LoroDoc;
use binome_core::modeles::{Modele, Niveau};
use binome_core::plugins::{Retenu, est_empreinte, est_nom};
use binome_core::{cartes, modeles, ops};
use binome_langue::tr;
use binome_store::{ProjectInfo, Store};
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use super::catalogue::{Propose, meme_source};
use super::paquet::{self, Fiche};
use super::serveurs::DuPlugin;
use crate::echange::archive::{Archive, BORNES, Bornes};

const DOSSIER: &str = ".plugins";
const ATTENTE: &str = ".attente";
/// Une seule main à la fois remplace ou retire un paquet qui attend.
static RANGEMENT: Mutex<()> = Mutex::new(());
const PARTOUT: &str = ".partout.json";
/// Le dernier catalogue publié qu'on a lu (`docs/plugins.md` § 7).
const CATALOGUE: &str = ".catalogue.json";
const FICHE: &str = "fiche.json";
const CONTENU: &str = "contenu";
/// Un paquet examiné attend sa réponse sept jours.
const PATIENCE: Duration = Duration::from_secs(7 * 24 * 3600);

fn oubliable(age: Duration) -> bool {
    age > PATIENCE
}

/// La version de ce Binome.
const BINOME: &str = env!("CARGO_PKG_VERSION");

fn panne(e: impl std::fmt::Display) -> String {
    tr!("Le dossier des plugins ne répond pas : {e}.")
}

/// Un plugin installé.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Installe {
    #[serde(flatten)]
    pub fiche: Fiche,
    pub le: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Deja {
    Identique,
    AutreVersion,
    AutreContenu,
    /// La mise à jour publiée de celui qui est installé.
    Remplace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Etat {
    Pret,
    Eteint,
    EnAttente,
    Absent,
}

/// Un plugin vu d'un projet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct DuProjet {
    #[serde(flatten)]
    pub retenu: Retenu,
    /// Il suit « dans tous les projets ».
    pub herite: bool,
    pub utilise: bool,
    pub etat: Etat,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fiche: Option<Fiche>,
}

/// Un dossier en préparation ; il s'efface s'il n'a pas été rangé.
struct Brouillon(PathBuf);

impl Drop for Brouillon {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Copie un dossier du PC, sans son `.git` ; un lien est refusé.
fn copier(de: &Path, vers: &Path, bornes: &Bornes) -> Result<(), String> {
    let (mut entrees, mut total) = (0, 0);
    let parcours = WalkDir::new(de).min_depth(1).into_iter();
    for e in parcours.filter_entry(|e| e.file_name() != ".git") {
        let e = e.map_err(|e| tr!("Dossier illisible : {e}."))?;
        let relatif = e.path().strip_prefix(de).map_err(panne)?;
        let cible = vers.join(relatif);
        if e.file_type().is_dir() {
            fs::create_dir_all(cible).map_err(panne)?;
            continue;
        }
        if !e.file_type().is_file() {
            return Err(tr!(
                "« {} » est un lien ou un périphérique : refusé.",
                relatif.display()
            ));
        }
        let taille = e.metadata().map_err(panne)?.len();
        entrees += 1;
        total += taille;
        if entrees > bornes.entrees || taille > bornes.fichier || total > bornes.total {
            return Err(tr!("Ce dossier est trop gros pour un plugin.").into());
        }
        fs::copy(e.path(), cible).map_err(panne)?;
    }
    Ok(())
}

/// L'archive d'un dépôt met tout dans un seul dossier : on y entre.
fn racine(contenu: &Path) -> PathBuf {
    let entrees: Vec<_> = fs::read_dir(contenu)
        .into_iter()
        .flatten()
        .flatten()
        .collect();
    match &entrees[..] {
        [seul] if seul.path().is_dir() => seul.path(),
        _ => contenu.to_path_buf(),
    }
}

/// Les plugins à côté des projets de `store`.
pub(crate) struct Depot<'a> {
    store: &'a Store,
    base: PathBuf,
}

impl<'a> Depot<'a> {
    pub fn de(store: &'a Store) -> Self {
        Self {
            store,
            base: store.root().join(DOSSIER),
        }
    }

    /// Le dossier où ils sont tous.
    pub fn base(&self) -> PathBuf {
        self.base.clone()
    }

    // --- Examiner -------------------------------------------------------------

    /// Remplit un dossier neuf, le vérifie, et le met de côté.
    fn mettre_de_cote(
        &self,
        adresse: Option<String>,
        remplir: impl FnOnce(&Path) -> Result<(), String>,
    ) -> Result<Fiche, String> {
        let attente = self.base.join(ATTENTE);
        fs::create_dir_all(&attente).map_err(panne)?;
        self.oublier_les_vieux();
        let b = Brouillon(attente.join(format!(".{}", binome_core::new_id())));
        let recu = b.0.join("recu");
        fs::create_dir_all(&recu).map_err(panne)?;
        remplir(&recu)?;
        let propre = racine(&recu);
        let fiche = paquet::lire(&propre, BINOME, adresse)?;
        let pret = b.0.join("pret");
        fs::create_dir(&pret).map_err(panne)?;
        fs::rename(propre, pret.join(CONTENU)).map_err(panne)?;
        let texte = serde_json::to_vec_pretty(&fiche).map_err(panne)?;
        fs::write(pret.join(FICHE), texte).map_err(panne)?;
        let place = attente.join(&fiche.empreinte);
        // La page et la mise à jour seule peuvent ranger le même au même moment.
        let _un = RANGEMENT.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = fs::remove_dir_all(&place);
        fs::rename(pret, place).map_err(panne)?;
        Ok(fiche)
    }

    fn oublier_les_vieux(&self) {
        for e in fs::read_dir(self.base.join(ATTENTE))
            .into_iter()
            .flatten()
            .flatten()
        {
            let vieux = e
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(oubliable));
            if vieux {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }

    pub fn examiner_zip(
        &self,
        source: impl Read + Seek,
        adresse: Option<String>,
    ) -> Result<Fiche, String> {
        let mut a = Archive::ouvrir(source, BORNES)?;
        self.examiner_part(&mut a, "", adresse)
    }

    /// Un plugin qui est une part (`plugins/meteo/`) d'une archive.
    pub fn examiner_part<R: Read + Seek>(
        &self,
        a: &mut Archive<R>,
        dossier: &str,
        adresse: Option<String>,
    ) -> Result<Fiche, String> {
        self.mettre_de_cote(adresse, |vers| {
            let noms = a.sous(dossier);
            a.extraire(dossier, &noms, vers)
        })
    }

    pub fn examiner_dossier(&self, de: &Path) -> Result<Fiche, String> {
        // Un dossier qui contiendrait celui-ci se copierait dans lui-même.
        let vrai = fs::canonicalize(de)
            .ok()
            .filter(|d| d.is_dir())
            .ok_or_else(|| tr!("« {} » n'est pas un dossier.", de.display()))?;
        let chez_nous = fs::canonicalize(self.store.root()).map_err(panne)?;
        if chez_nous.starts_with(&vrai) {
            return Err(tr!(
                "Ce dossier contient les projets de Binome : choisis celui du plugin."
            )
            .into());
        }
        self.mettre_de_cote(None, |vers| copier(&vrai, vers, &BORNES))
    }

    pub fn en_attente(&self, empreinte: &str) -> Option<Fiche> {
        lire_fiche(&self.place_attente(empreinte)?, |f: &mut Fiche| f)
    }

    fn place_attente(&self, empreinte: &str) -> Option<PathBuf> {
        est_empreinte(empreinte).then(|| self.base.join(ATTENTE).join(empreinte))
    }

    pub fn oublier(&self, empreinte: &str) {
        if let Some(place) = self.place_attente(empreinte) {
            let _un = RANGEMENT.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = fs::remove_dir_all(place);
        }
    }

    /// Ce qu'on a déjà de ce plugin.
    pub fn deja(&self, f: &Fiche) -> Option<Deja> {
        let mut plus = None;
        for i in self.installes() {
            if i.fiche.nom != f.nom {
                continue;
            }
            if i.fiche.empreinte == f.empreinte {
                return Some(Deja::Identique);
            }
            if i.fiche.version == f.version {
                plus = Some(Deja::AutreContenu);
            }
            plus = plus.or(Some(Deja::AutreVersion));
        }
        plus
    }

    // --- Installer ------------------------------------------------------------

    fn place(&self, nom: &str, empreinte: &str) -> Option<PathBuf> {
        (est_nom(nom) && est_empreinte(empreinte)).then(|| self.base.join(nom).join(empreinte))
    }

    pub fn installe(&self, nom: &str, empreinte: &str) -> Option<Installe> {
        lire_fiche(&self.place(nom, empreinte)?, |i: &mut Installe| {
            &mut i.fiche
        })
    }

    /// Le dossier du plugin installé.
    pub fn contenu(&self, nom: &str, empreinte: &str) -> Option<PathBuf> {
        let d = self.place(nom, empreinte)?.join(CONTENU);
        d.is_dir().then_some(d)
    }

    /// Tous, par nom puis du plus récent au plus ancien.
    pub fn installes(&self) -> Vec<Installe> {
        let sous = |d: &Path| {
            fs::read_dir(d)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
        };
        let mut out: Vec<Installe> = sous(&self.base)
            .filter(|d| d.file_name().and_then(|n| n.to_str()).is_some_and(est_nom))
            .flat_map(|d| sous(&d).collect::<Vec<_>>())
            .filter_map(|d| lire_fiche(&d, |i: &mut Installe| &mut i.fiche))
            .collect();
        out.sort_by(|a, b| a.fiche.nom.cmp(&b.fiche.nom).then(b.le.cmp(&a.le)));
        out
    }

    /// Installe un paquet mis de côté : l'humain vient de dire oui.
    pub fn installer(&self, empreinte: &str, le: String) -> Result<Installe, String> {
        let attente = self
            .place_attente(empreinte)
            .zip(self.en_attente(empreinte));
        let Some((attente, fiche)) = attente else {
            // Deux fois « Installer » : c'est déjà fait.
            return self
                .installes()
                .into_iter()
                .find(|i| i.fiche.empreinte == empreinte)
                .ok_or_else(|| {
                    tr!("Ce plugin n'attend plus : redonne son fichier ou son adresse.").into()
                });
        };
        let place = self
            .place(&fiche.nom, empreinte)
            .ok_or(tr!("Plugin illisible."))?;
        if let Some(i) = self.installe(&fiche.nom, empreinte) {
            self.oublier(empreinte);
            return Ok(i);
        }
        let i = Installe { fiche, le };
        let texte = serde_json::to_vec_pretty(&i).map_err(panne)?;
        fs::write(attente.join(FICHE), texte).map_err(panne)?;
        fs::create_dir_all(self.base.join(&i.fiche.nom)).map_err(panne)?;
        fs::rename(attente, place).map_err(panne)?;
        Ok(i)
    }

    /// Retire cette version ; les projets la retiennent encore.
    pub fn retirer(&self, nom: &str, empreinte: &str) -> Result<(), String> {
        let place = self
            .place(nom, empreinte)
            .filter(|p| p.is_dir())
            .ok_or(tr!("Ce plugin n'est pas installé."))?;
        fs::remove_dir_all(place).map_err(panne)?;
        // Vide, il s'en va ; sinon une autre version y reste.
        let _ = fs::remove_dir(self.base.join(nom));
        let mut partout = self.partout();
        partout.retain(|r| r.empreinte != empreinte);
        self.ecrire_partout(&partout)
    }

    // --- Mettre à jour --------------------------------------------------------

    pub fn catalogue(&self) -> Option<Vec<Propose>> {
        lire_json(&self.base.join(CATALOGUE))
    }

    pub fn garder_catalogue(&self, l: &[Propose]) -> Result<(), String> {
        fs::create_dir_all(&self.base).map_err(panne)?;
        self.ecrire(CATALOGUE, l)
    }

    /// La version installée que celle-ci remplace : la dernière, si elle vient du
    /// même catalogue. `None` : rien à faire.
    pub fn remplacee_par(&self, p: &Propose) -> Option<Fiche> {
        let miennes = || {
            let tous = self.installes().into_iter().map(|i| i.fiche);
            tous.filter(|f| f.nom == p.nom)
        };
        if miennes().any(|f| f.empreinte == p.empreinte) {
            return None;
        }
        miennes().next().filter(|f| p.suit(f))
    }

    /// Fait passer à `neuf` ce qui suivait `avant`, dans l'application et dans les
    /// projets. `avant` reste, pour y revenir ; les plus anciennes dont plus rien
    /// ne se sert s'en vont.
    pub fn remplacer(&self, avant: &Fiche, neuf: &Fiche) -> Result<(), String> {
        let passer = |l: &mut Vec<Retenu>| {
            for r in l.iter_mut().filter(|r| r.empreinte == avant.empreinte) {
                r.version = neuf.version.clone();
                r.empreinte = neuf.empreinte.clone();
                r.adresse = neuf.adresse.clone();
            }
        };
        let mut partout = self.partout();
        passer(&mut partout);
        self.ecrire_partout(&partout)?;
        let mut gardees: HashSet<String> = [avant, neuf].map(|f| f.empreinte.clone()).into();
        gardees.extend(partout.into_iter().map(|r| r.empreinte));
        for p in self.store.list_projects().map_err(|e| e.to_string())? {
            if p.plugins.iter().any(|r| r.empreinte == avant.empreinte)
                && let Err(e) = self.store.update_project(&p.id, |p| passer(&mut p.plugins))
            {
                tracing::warn!(projet = %p.id, "plugin pas mis à jour ici : {e}");
            }
            gardees.extend(p.plugins.into_iter().map(|r| r.empreinte));
        }
        for f in self.installes().into_iter().map(|i| i.fiche) {
            if f.nom == neuf.nom
                && !gardees.contains(&f.empreinte)
                && meme_source(f.adresse.as_deref(), neuf.adresse.as_deref())
            {
                self.retirer(&f.nom, &f.empreinte)?;
            }
        }
        Ok(())
    }

    // --- Allumer --------------------------------------------------------------

    /// Les plugins allumés dans tous les projets.
    pub fn partout(&self) -> Vec<Retenu> {
        lire_json(&self.base.join(PARTOUT)).unwrap_or_default()
    }

    fn ecrire_partout(&self, liste: &[Retenu]) -> Result<(), String> {
        self.ecrire(PARTOUT, liste)
    }

    fn ecrire<T: Serialize>(&self, nom: &str, liste: &[T]) -> Result<(), String> {
        let f = self.base.join(nom);
        let neuf = f.with_extension("neuf");
        fs::write(&neuf, serde_json::to_vec_pretty(liste).map_err(panne)?).map_err(panne)?;
        fs::rename(neuf, f).map_err(panne)
    }

    /// Ce qu'on retient d'un plugin installé.
    fn retenir(&self, nom: &str, empreinte: &str, allume: bool) -> Result<Retenu, String> {
        let i = self
            .installe(nom, empreinte)
            .ok_or(tr!("Ce plugin n'est pas installé."))?;
        Ok(Retenu {
            nom: i.fiche.nom,
            version: i.fiche.version,
            empreinte: i.fiche.empreinte,
            adresse: i.fiche.adresse,
            allume,
        })
    }

    /// Allume cette version dans tous les projets ; `None` : plus aucune.
    pub fn allumer_partout(&self, nom: &str, empreinte: Option<&str>) -> Result<(), String> {
        let neuf = empreinte.map(|e| self.retenir(nom, e, true)).transpose()?;
        let mut liste = self.partout();
        liste.retain(|r| r.nom != nom);
        liste.extend(neuf);
        self.ecrire_partout(&liste)
    }

    /// Ce que le projet retient, et ce qu'il suit : `(plugin, il suit)`.
    fn retenus(&self, p: &ProjectInfo) -> Vec<(Retenu, bool)> {
        let siens = p.plugins.iter().cloned().map(|r| (r, false));
        let suivis = self
            .partout()
            .into_iter()
            .filter(|r| !p.plugins.iter().any(|x| x.nom == r.nom))
            .map(|r| (r, true));
        let mut out: Vec<_> = siens.chain(suivis).collect();
        out.sort_by(|a, b| a.0.nom.cmp(&b.0.nom));
        out
    }

    /// Règle un plugin dans un projet. Sans `empreinte`, garde la version qu'il
    /// retient, ou prend la dernière installée.
    pub fn regler(
        &self,
        projet: &str,
        nom: &str,
        empreinte: Option<&str>,
        allume: bool,
    ) -> Result<(), String> {
        let info = self.store.project(projet).map_err(|e| e.to_string())?;
        let connu = self.retenus(&info).into_iter().find(|(r, _)| r.nom == nom);
        let neuf = match (empreinte, connu) {
            (Some(e), _) => self.retenir(nom, e, allume)?,
            // Une version absente s'éteint et se rallume aussi.
            (None, Some((r, _))) => Retenu { allume, ..r },
            (None, None) => {
                let derniere = self.installes().into_iter().find(|i| i.fiche.nom == nom);
                let e = derniere
                    .ok_or(tr!("Ce plugin n'est pas installé."))?
                    .fiche
                    .empreinte;
                self.retenir(nom, &e, allume)?
            }
        };
        self.store
            .update_project(projet, |p| {
                p.plugins.retain(|r| r.nom != nom);
                p.plugins.push(neuf);
            })
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Le projet n'en dit plus rien : il suit l'application.
    pub fn suivre(&self, projet: &str, nom: &str) -> Result<(), String> {
        self.store
            .update_project(projet, |p| p.plugins.retain(|r| r.nom != nom))
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn etat(&self, r: &Retenu) -> Etat {
        if self.contenu(&r.nom, &r.empreinte).is_some() {
            Etat::Pret
        } else if self.en_attente(&r.empreinte).is_some() {
            Etat::EnAttente
        } else {
            Etat::Absent
        }
    }

    /// La version de chaque plugin installé qui sert à ce projet : celle qu'il a
    /// allumée (`true`), sinon la dernière.
    pub fn versions(&self, p: &ProjectInfo) -> Vec<(Fiche, bool)> {
        let lus = self.retenus(p);
        let allume = |f: &Fiche| {
            lus.iter()
                .any(|(r, _)| r.allume && r.empreinte == f.empreinte)
        };
        let mut out: Vec<(Fiche, bool)> = Vec::new();
        for i in self.installes() {
            let vu = (allume(&i.fiche), i.fiche);
            match out.iter_mut().find(|(f, _)| f.nom == vu.1.nom) {
                Some(deja) if vu.0 => *deja = (vu.1, true),
                Some(_) => {}
                None => out.push((vu.1, vu.0)),
            }
        }
        out
    }

    /// L'état d'un plugin pour une carte de ce projet, et son empreinte.
    pub fn pour_la_carte(&self, p: &ProjectInfo, nom: &str) -> (Etat, Option<String>) {
        match self.retenus(p).into_iter().find(|(r, _)| r.nom == nom) {
            Some((r, _)) if r.allume => (self.etat(&r), Some(r.empreinte)),
            Some(_) => (Etat::Eteint, None),
            // Rien n'en est dit : installé, il suffit de l'allumer.
            None if self.installes().iter().any(|i| i.fiche.nom == nom) => (Etat::Eteint, None),
            None => (Etat::Absent, None),
        }
    }

    /// Les plugins du projet, et ceux, installés, d'où viennent ses cartes sans
    /// que rien n'en soit dit.
    pub fn du_projet(&self, p: &ProjectInfo, doc: &LoroDoc) -> Vec<DuProjet> {
        let utilises = utilises(doc);
        let mut retenus = self.retenus(p);
        for i in self.installes() {
            let nom = i.fiche.nom;
            if utilises.contains(&nom) && !retenus.iter().any(|(r, _)| r.nom == nom) {
                retenus.extend(
                    self.retenir(&nom, &i.fiche.empreinte, false)
                        .map(|r| (r, true)),
                );
            }
        }
        retenus
            .into_iter()
            .map(|(r, herite)| {
                let etat = self.etat(&r);
                DuProjet {
                    herite,
                    // Allumé dans ce projet-ci, l'humain l'a voulu.
                    utilise: utilises.contains(&r.nom) || (r.allume && !herite),
                    fiche: match etat {
                        Etat::Pret => self.installe(&r.nom, &r.empreinte).map(|i| i.fiche),
                        Etat::EnAttente => self.en_attente(&r.empreinte),
                        _ => None,
                    },
                    etat,
                    retenu: r,
                }
            })
            .collect()
    }

    /// Les outils que donnent aux agents les plugins allumés dans ce projet.
    pub fn serveurs(&self, p: &ProjectInfo) -> Vec<DuPlugin> {
        let mut out = Vec::new();
        for (r, _) in self.retenus(p).into_iter().filter(|(r, _)| r.allume) {
            // Le moteur de conteneurs veut un chemin absolu.
            let contenu = self.contenu(&r.nom, &r.empreinte);
            let Some(contenu) = contenu.and_then(|d| d.canonicalize().ok()) else {
                continue;
            };
            let (siens, _) = paquet::serveurs(&contenu, &r.nom).unwrap_or_default();
            out.extend(siens.into_iter().map(|serveur| DuPlugin {
                plugin: r.nom.clone(),
                contenu: contenu.clone(),
                serveur,
            }));
        }
        out
    }

    /// Les modèles des plugins allumés dans ce projet. Un plugin abîmé n'en
    /// donne pas.
    pub fn modeles(&self, p: &ProjectInfo) -> Vec<(Niveau, Modele)> {
        self.retenus(p)
            .into_iter()
            .filter(|(r, _)| r.allume)
            .filter_map(|(r, _)| Some((self.contenu(&r.nom, &r.empreinte)?, r.nom)))
            .filter_map(|(d, nom)| paquet::modeles(&d, &nom).ok())
            .flatten()
            .map(|m| (Niveau::Plugin, m))
            .collect()
    }
}

fn lire_json<T: serde::de::DeserializeOwned>(f: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(f).ok()?).ok()
}

/// La fiche rangée ici, dans la langue du moment ; redite, elle se garde.
fn lire_fiche<T: Serialize + serde::de::DeserializeOwned>(
    place: &Path,
    fiche: impl FnOnce(&mut T) -> &mut Fiche,
) -> Option<T> {
    let chemin = place.join(FICHE);
    let mut lu: T = lire_json(&chemin)?;
    if fiche(&mut lu).redire(&place.join(CONTENU), BINOME)
        && let Ok(texte) = serde_json::to_vec_pretty(&lu)
        && let Err(e) = binome_store::write_atomic(&chemin, &texte)
    {
        tracing::warn!("fiche de plugin pas réécrite : {e}");
    }
    Some(lu)
}

/// Les plugins d'où viennent les cartes de ce document.
fn utilises(doc: &LoroDoc) -> HashSet<String> {
    let mut out = HashSet::new();
    let tous = ops::canvases(doc);
    for e in tous.iter().flat_map(|(id, ..)| ops::elements_of(doc, id)) {
        if let Some(l) = modeles::lien(doc, &e).filter(|l| l.niveau == Niveau::Plugin)
            && let Some((nom, _)) = l.id.split_once(':')
        {
            out.insert(nom.to_string());
        }
        if let Ok(c) = cartes::lire(doc, &e) {
            out.extend(c.manifeste.plugin);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::paquet::tests::{plugin, poser};
    use super::*;
    use binome_core::cartes::{Code, Manifest};
    use std::io::Cursor;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    struct Banc {
        d: tempfile::TempDir,
        store: Store,
    }

    impl Banc {
        fn new() -> Self {
            let d = tempfile::tempdir().unwrap();
            let store = Store::open(d.path().join("projets")).unwrap();
            Self { d, store }
        }

        fn depot(&self) -> Depot<'_> {
            Depot::de(&self.store)
        }

        /// Un plugin écrit dans un dossier du PC.
        fn dossier(&self, nom: &str, version: &str) -> PathBuf {
            let d = self.d.path().join(format!("{nom}-{version}"));
            poser(&d, &plugin(nom, version));
            d
        }

        fn installer(&self, nom: &str, version: &str) -> String {
            let e = self
                .depot()
                .examiner_dossier(&self.dossier(nom, version))
                .unwrap()
                .empreinte;
            // Le plus récent se lit à sa date.
            self.depot()
                .installer(&e, format!("2026-{version}"))
                .unwrap();
            e
        }

        fn projet(&self) -> ProjectInfo {
            self.store.create_project("P").unwrap()
        }

        fn relu(&self, p: &ProjectInfo) -> ProjectInfo {
            self.store.project(&p.id).unwrap()
        }

        fn etat(&self, p: &ProjectInfo, nom: &str) -> Etat {
            self.depot().pour_la_carte(&self.relu(p), nom).0
        }

        fn attentes(&self) -> usize {
            fs::read_dir(self.depot().base.join(ATTENTE))
                .unwrap()
                .count()
        }
    }

    fn zipper(fichiers: &[(String, String)], sous: &str) -> Cursor<Vec<u8>> {
        use std::io::Write;
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        for (chemin, t) in fichiers {
            z.start_file(format!("{sous}{chemin}"), SimpleFileOptions::default())
                .unwrap();
            z.write_all(t.as_bytes()).unwrap();
        }
        Cursor::new(z.finish().unwrap().into_inner())
    }

    #[test]
    fn a_folder_a_file_and_an_archive_give_the_same_plugin() {
        let b = Banc::new();
        let d = b.dossier("meteo", "1.0");
        poser(&d, &[(".git/config".into(), "[core]".into())]);
        let e = b.depot().examiner_dossier(&d).unwrap().empreinte;
        let p = plugin("meteo", "1.0");
        let adresse = Some("https://a.fr/x.zip".to_string());
        for sous in ["", "depot-main/"] {
            let f = b
                .depot()
                .examiner_zip(zipper(&p, sous), adresse.clone())
                .unwrap();
            assert_eq!((&f.empreinte, &f.adresse), (&e, &adresse), "{sous}");
        }
        assert_eq!(b.attentes(), 1, "rien ne traîne");
        assert_eq!(b.depot().installes(), []);
    }

    #[test]
    fn a_plugin_kept_in_another_language_speaks_the_current_one() {
        let b = Banc::new();
        let en_anglais = |place: PathBuf| {
            let chemin = place.join(FICHE);
            let mut v: serde_json::Value = lire_json(&chemin).unwrap();
            v["langue"] = "en".into();
            v["droits"] = serde_json::json!(["Join a.fr, if you allow it"]);
            v["description"] = "gardée".into();
            fs::write(&chemin, v.to_string()).unwrap();
            chemin
        };
        let d = b.dossier("meteo", "1.0");
        let neuve = b.depot().examiner_dossier(&d).unwrap();
        assert!(!neuve.droits.is_empty());
        let e = &neuve.empreinte;
        en_anglais(b.depot().place_attente(e).unwrap());
        let vue = b.depot().en_attente(e).unwrap();
        assert_eq!((&vue.droits, &*vue.langue), (&neuve.droits, "fr"));
        assert_eq!(vue.description, "gardée", "le reste ne se relit pas");
        assert!(neuve.droits_en_plus(&vue).is_empty());

        b.depot().installer(e, "2026".into()).unwrap();
        let place = b.depot().place("meteo", e).unwrap();
        for lire in [
            |d: &Depot, e: &str| d.installe("meteo", e).unwrap(),
            |d: &Depot, _: &str| d.installes().remove(0),
        ] {
            let chemin = en_anglais(place.clone());
            let vu = lire(&b.depot(), e);
            assert_eq!((&vu.fiche.droits, &*vu.le), (&neuve.droits, "2026"));
            let garde: Installe = lire_json(&chemin).unwrap();
            assert_eq!(garde, vu, "elle ne se relit qu'une fois");
        }
        // Un contenu devenu illisible ne fait pas disparaître le plugin.
        en_anglais(place.clone());
        fs::remove_file(place.join(CONTENU).join("plugin.json")).unwrap();
        let vu = b.depot().installe("meteo", e).unwrap();
        assert_eq!(vu.fiche.droits, ["Join a.fr, if you allow it"]);
    }

    #[test]
    fn what_is_refused_leaves_nothing() {
        let b = Banc::new();
        let d = b.dossier("meteo", "1.0");
        std::os::unix::fs::symlink("/etc", d.join("lien")).unwrap();
        let e = b.depot().examiner_dossier(&d).unwrap_err();
        assert_eq!(e, "« lien » est un lien ou un périphérique : refusé.");
        assert!(
            b.depot()
                .examiner_zip(Cursor::new(b"bonjour".to_vec()), None)
                .is_err()
        );
        assert!(
            b.depot()
                .examiner_dossier(&d.join("absent"))
                .unwrap_err()
                .contains("pas un dossier")
        );
        assert!(
            b.depot()
                .examiner_dossier(&d.join("plugin.json"))
                .unwrap_err()
                .contains("pas un dossier")
        );
        let dessus = b.depot().examiner_dossier(b.d.path()).unwrap_err();
        assert!(dessus.contains("contient les projets"), "{dessus}");
        assert_eq!(b.attentes(), 0);
    }

    #[test]
    fn an_answer_is_awaited_seven_days() {
        let b = Banc::new();
        b.depot()
            .examiner_dossier(&b.dossier("vieux", "1"))
            .unwrap();
        let vieux = fs::read_dir(b.depot().base.join(ATTENTE))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let dater = |jours: u64| {
            let t = std::time::SystemTime::now() - Duration::from_secs(jours * 24 * 3600);
            fs::File::open(&vieux).unwrap().set_modified(t).unwrap();
            b.depot().examiner_dossier(&b.dossier("neuf", "1")).unwrap();
            vieux.exists()
        };
        assert!(dater(6));
        assert!(!dater(8));
    }

    #[test]
    fn versions_live_side_by_side() {
        let b = Banc::new();
        let un = b.installer("meteo", "1.0");
        let depot = b.depot();
        assert_eq!(b.attentes(), 0);
        let i = depot.installe("meteo", &un).unwrap();
        assert_eq!(
            (i.fiche.version.as_str(), i.le.as_str()),
            ("1.0", "2026-1.0")
        );
        // Encore : rien ne change, d'où qu'on le redonne.
        assert_eq!(depot.installer(&un, "plus tard".into()).unwrap(), i);
        let encore = depot.examiner_dossier(&b.dossier("meteo", "1.0")).unwrap();
        assert_eq!(depot.deja(&encore), Some(Deja::Identique));
        assert_eq!(depot.installer(&un, "plus tard".into()).unwrap(), i);
        assert_eq!(b.attentes(), 0);

        let d = b.dossier("meteo", "1.0");
        poser(&d, &[("LISEZ-MOI".into(), "x".into())]);
        let f = depot.examiner_dossier(&d).unwrap();
        assert_eq!(depot.deja(&f), Some(Deja::AutreContenu));
        let deux = b.installer("meteo", "2.0");
        let f = Fiche {
            version: "3.0".into(),
            empreinte: "x".into(),
            ..f
        };
        assert_eq!(depot.deja(&f), Some(Deja::AutreVersion));
        assert_eq!(
            depot.deja(&Fiche {
                nom: "autre".into(),
                ..f
            }),
            None
        );
        b.installer("avion", "1");
        let liste: Vec<_> = depot
            .installes()
            .into_iter()
            .map(|i| (i.fiche.nom, i.fiche.version))
            .collect();
        assert_eq!(
            liste,
            [("avion", "1"), ("meteo", "2.0"), ("meteo", "1.0")].map(|(a, b)| (a.into(), b.into()))
        );

        depot.retirer("meteo", &un).unwrap();
        assert!(depot.contenu("meteo", &un).is_none());
        assert!(depot.contenu("meteo", &deux).is_some());
        assert_eq!(
            depot.retirer("meteo", &un).unwrap_err(),
            "Ce plugin n'est pas installé."
        );
        depot.retirer("meteo", &deux).unwrap();
        assert!(!depot.base.join("meteo").exists());
        assert!(
            depot
                .installer(&un, String::new())
                .unwrap_err()
                .contains("n'attend plus")
        );
    }

    #[test]
    fn a_folder_too_big_is_refused() {
        let d = tempfile::tempdir().unwrap();
        for (nom, n) in [("a", 3), ("b", 2), ("c", 2)] {
            fs::write(d.path().join(nom), vec![b'x'; n]).unwrap();
        }
        let copie = |entrees, fichier, total| {
            let vers = tempfile::tempdir().unwrap();
            let bornes = Bornes {
                entrees,
                fichier,
                total,
                ..BORNES
            };
            copier(d.path(), vers.path(), &bornes).map(|()| {
                let mut lus = fs::read_dir(vers.path()).unwrap();
                lus.by_ref().count()
            })
        };
        assert_eq!(copie(3, 3, 7), Ok(3));
        for (e, f, t) in [(2, 3, 7), (3, 2, 7), (3, 3, 6)] {
            assert!(copie(e, f, t).unwrap_err().contains("trop gros"));
        }
    }

    #[test]
    fn the_wait_lasts_seven_whole_days() {
        assert!(!oubliable(PATIENCE));
        assert!(oubliable(PATIENCE + Duration::from_secs(1)));
    }

    #[test]
    fn a_failure_says_where() {
        assert_eq!(
            panne("disque plein"),
            "Le dossier des plugins ne répond pas : disque plein."
        );
    }

    /// Un plugin proposé, tel que le catalogue le dit.
    fn propose(version: &str, empreinte: &str, adresse: &str) -> Propose {
        let v = serde_json::json!({ "nom": "meteo", "titre": "M", "version": version,
            "empreinte": empreinte, "adresse": adresse, "description": "", "licence": "MIT",
            "poids": 1, "ouvre": [] });
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn a_new_version_takes_the_place_of_the_last_one() {
        let b = Banc::new();
        let depot = b.depot();
        let publier = |nom: &str, version: &str, dossier: &str| {
            let adresse = Some(format!("https://a.fr/{dossier}/{nom}-{version}.zip"));
            let z = zipper(&plugin(nom, version), "");
            let f = depot.examiner_zip(z, adresse).unwrap();
            let le = format!("2026-{version}");
            depot.installer(&f.empreinte, le).unwrap().fiche
        };
        let un = publier("meteo", "1.0.0", "p");
        let deux = publier("meteo", "1.1.0", "p");
        let trois = publier("meteo", "1.2.0", "p");
        let ailleurs = publier("meteo", "0.9.0", "autre");
        let avion = publier("avion", "1.0.0", "p");
        let (suit, garde, eteint) = (b.projet(), b.projet(), b.projet());
        let regler = |p: &ProjectInfo, f: &Fiche, allume| {
            let e = Some(f.empreinte.as_str());
            depot.regler(&p.id, &f.nom, e, allume).unwrap();
        };
        regler(&suit, &trois, true);
        regler(&suit, &avion, true);
        regler(&garde, &deux, true);
        regler(&eteint, &trois, false);
        depot
            .allumer_partout("meteo", Some(&trois.empreinte))
            .unwrap();

        let neuve = "https://a.fr/p/meteo-2.zip";
        let remplacee = |p: &Propose| depot.remplacee_par(p).map(|f| f.version);
        let inconnue = "b".repeat(64);
        let p = propose("1.2.0", &inconnue, neuve);
        assert_eq!(remplacee(&p).as_deref(), Some("1.2.0"), "refaite");
        let p = propose("1.1.9", &inconnue, neuve);
        assert_eq!(remplacee(&p), None, "plus ancienne");
        let p = propose("2.0.0", &inconnue, "https://b.fr/p/m.zip");
        assert_eq!(remplacee(&p), None, "d'ailleurs");
        let p = propose("2.0.0", &un.empreinte, neuve);
        assert_eq!(remplacee(&p), None, "déjà là");

        let quatre = publier("meteo", "2.0.0", "p");
        depot.remplacer(&trois, &quatre).unwrap();
        let retenu = |p: &ProjectInfo| {
            let l = b.relu(p).plugins;
            let r = l.into_iter().find(|r| r.nom == "meteo").unwrap();
            assert_eq!(
                depot.installe("meteo", &r.empreinte).unwrap().fiche.version,
                r.version
            );
            (r.version, r.allume)
        };
        assert_eq!(retenu(&suit), ("2.0.0".into(), true));
        assert_eq!(retenu(&garde), ("1.1.0".into(), true), "gardée exprès");
        assert_eq!(retenu(&eteint), ("2.0.0".into(), false));
        assert_eq!(b.relu(&suit).plugins.len(), 2);
        assert_eq!(depot.partout()[0].empreinte, quatre.empreinte);
        assert_eq!(depot.partout()[0].adresse, quatre.adresse);
        // La première ne sert plus ; celle d'avant et celles des autres restent.
        assert!(depot.installe("meteo", &un.empreinte).is_none());
        for f in [&deux, &trois, &quatre, &ailleurs, &avion] {
            assert!(
                depot.installe(&f.nom, &f.empreinte).is_some(),
                "{}",
                f.version
            );
        }
    }

    #[test]
    fn the_same_package_is_set_aside_by_several_at_once() {
        let b = Banc::new();
        let depot = b.depot();
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    for _ in 0..40 {
                        let z = zipper(&plugin("meteo", "1.0.0"), "");
                        let f = depot.examiner_zip(z, None).unwrap();
                        depot.oublier(&f.empreinte);
                    }
                });
            }
        });
    }

    #[test]
    fn a_version_comes_alone_only_once_its_rights_are_read() {
        use super::super::maj::sans_accord;
        let b = Banc::new();
        let depot = b.depot();
        let mettre = |version: &str| {
            let adresse = Some(format!("https://a.fr/p/meteo-{version}.zip"));
            let z = zipper(&plugin("meteo", version), "");
            depot.examiner_zip(z, adresse).unwrap()
        };
        let un = mettre("1.0.0");
        depot.installer(&un.empreinte, "2026".into()).unwrap();
        let deux = mettre("1.1.0");
        let p = propose("1.1.0", &deux.empreinte, deux.adresse.as_deref().unwrap());
        assert!(sans_accord(&depot, &p));
        depot.oublier(&deux.empreinte);
        assert!(depot.remplacee_par(&p).is_some());
        assert!(!sans_accord(&depot, &p));
    }

    #[test]
    fn the_last_catalogue_is_kept() {
        let b = Banc::new();
        assert!(b.depot().catalogue().is_none());
        let p = propose("1.0.0", &"a".repeat(64), "https://a.fr/p/m.zip");
        b.depot().garder_catalogue(&[p]).unwrap();
        assert_eq!(b.depot().catalogue().unwrap()[0].nom, "meteo");
        assert_eq!(b.depot().installes(), []);
    }

    #[test]
    fn nothing_outside_the_folder_is_reached_by_a_name() {
        let b = Banc::new();
        let e = b.installer("meteo", "1.0");
        let depot = b.depot();
        for (nom, e) in [
            ("../.plugins/meteo", e.as_str()),
            ("meteo", "."),
            ("..", &e),
        ] {
            assert!(depot.installe(nom, e).is_none());
            assert!(depot.contenu(nom, e).is_none());
            assert!(depot.retirer(nom, e).is_err());
        }
        depot.oublier("..");
        assert!(depot.contenu("meteo", &e).is_some());
    }

    #[test]
    fn a_project_turns_a_plugin_on_and_off() {
        let b = Banc::new();
        let p = b.projet();
        let un = b.installer("meteo", "1.0");
        let deux = b.installer("meteo", "2.0");
        let depot = b.depot();
        let version = || {
            b.relu(&p)
                .plugins
                .first()
                .map(|r| (r.version.clone(), r.allume))
        };
        assert_eq!(
            b.etat(&p, "meteo"),
            Etat::Eteint,
            "installé, éteint partout"
        );
        assert_eq!(b.etat(&p, "inconnu"), Etat::Absent);
        assert!(depot.modeles(&b.relu(&p)).is_empty());

        // Sans version dite : la dernière installée.
        depot.regler(&p.id, "meteo", None, true).unwrap();
        assert_eq!(version(), Some(("2.0".into(), true)));
        depot.regler(&p.id, "meteo", Some(&un), true).unwrap();
        assert_eq!(version(), Some(("1.0".into(), true)));
        assert_eq!(
            depot.pour_la_carte(&b.relu(&p), "meteo"),
            (Etat::Pret, Some(un.clone()))
        );
        let ids: Vec<String> = depot
            .modeles(&b.relu(&p))
            .into_iter()
            .map(|(n, m)| {
                assert_eq!(n, Niveau::Plugin);
                m.id
            })
            .collect();
        assert_eq!(ids, ["meteo:carte", "meteo:tout", "meteo:tri"]);

        // Éteint puis rallumé : la même version.
        depot.regler(&p.id, "meteo", None, false).unwrap();
        assert_eq!(
            (version(), b.etat(&p, "meteo")),
            (Some(("1.0".into(), false)), Etat::Eteint)
        );
        assert!(depot.modeles(&b.relu(&p)).is_empty());
        depot.regler(&p.id, "meteo", None, true).unwrap();
        assert_eq!(version(), Some(("1.0".into(), true)));

        depot.retirer("meteo", &un).unwrap();
        assert_eq!(b.etat(&p, "meteo"), Etat::Absent);
        assert!(depot.modeles(&b.relu(&p)).is_empty());
        depot.examiner_dossier(&b.dossier("meteo", "1.0")).unwrap();
        assert_eq!(b.etat(&p, "meteo"), Etat::EnAttente);

        depot.suivre(&p.id, "meteo").unwrap();
        assert_eq!(version(), None);
        assert!(depot.regler(&p.id, "inconnu", None, true).is_err());
        assert!(depot.regler(&p.id, "meteo", Some(&un), true).is_err());
        assert!(depot.regler("absent", "meteo", Some(&deux), true).is_err());
    }

    #[test]
    fn a_plugin_may_be_on_everywhere_except_here() {
        let b = Banc::new();
        let (p, autre) = (b.projet(), b.projet());
        let un = b.installer("meteo", "1.0");
        let deux = b.installer("meteo", "2.0");
        b.installer("avion", "1");
        let depot = b.depot();
        depot.allumer_partout("meteo", Some(&un)).unwrap();
        depot.allumer_partout("meteo", Some(&deux)).unwrap();
        assert_eq!(depot.partout().len(), 1);
        assert_eq!(b.etat(&p, "meteo"), Etat::Pret);
        depot.regler(&p.id, "meteo", None, false).unwrap();
        depot.regler(&p.id, "avion", None, true).unwrap();
        assert_eq!(b.etat(&p, "meteo"), Etat::Eteint);
        assert_eq!(b.etat(&autre, "meteo"), Etat::Pret);
        let doc = b.store.load_doc(&p.id).unwrap();
        let vus = |p: &ProjectInfo| -> Vec<_> {
            depot
                .du_projet(&b.relu(p), &doc)
                .into_iter()
                .map(|x| {
                    (
                        x.retenu.nom,
                        x.retenu.allume,
                        x.herite,
                        x.utilise,
                        x.fiche.is_some(),
                    )
                })
                .collect()
        };
        assert_eq!(
            vus(&p),
            [
                ("avion".into(), true, false, true, true),
                ("meteo".into(), false, false, false, true)
            ]
        );
        assert_eq!(vus(&autre), [("meteo".into(), true, true, false, true)]);
        assert!(depot.allumer_partout("absent", Some(&un)).is_err());
        depot.retirer("meteo", &deux).unwrap();
        assert_eq!(depot.partout(), []);
        depot.allumer_partout("avion", None).unwrap();
        assert_eq!(depot.partout(), []);
    }

    #[test]
    fn a_project_uses_the_version_it_turned_on() {
        let b = Banc::new();
        let p = b.projet();
        let meteos = ["1.0", "2.0", "3.0"].map(|v| b.installer("meteo", v));
        let avion = b.installer("avion", "1");
        let depot = b.depot();
        let vus = || -> Vec<_> {
            let v = depot.versions(&b.relu(&p)).into_iter();
            v.map(|(f, allume)| (f.empreinte, allume)).collect()
        };
        for e in &meteos {
            depot.regler(&p.id, "meteo", Some(e), true).unwrap();
            assert_eq!(vus(), [(avion.clone(), false), (e.clone(), true)]);
            depot.regler(&p.id, "meteo", Some(e), false).unwrap();
            assert!(vus().iter().all(|(_, allume)| !allume));
        }
        // Un plugin réglé ici n'empêche pas de suivre les autres.
        depot.suivre(&p.id, "meteo").unwrap();
        depot.regler(&p.id, "avion", None, true).unwrap();
        depot.allumer_partout("meteo", Some(&meteos[0])).unwrap();
        assert_eq!(b.etat(&p, "meteo"), Etat::Pret);
        assert_eq!(vus(), [(avion, true), (meteos[0].clone(), true)]);
    }

    #[test]
    fn the_cards_say_which_plugins_are_used() {
        let b = Banc::new();
        let e = b.installer("meteo", "1.0");
        b.installer("avion", "1");
        b.installer("rien", "1");
        let m = Manifest {
            plugin: Some("avion".into()),
            ..Default::default()
        };
        let modeles = {
            let p = b.projet();
            b.depot().regler(&p.id, "meteo", Some(&e), true).unwrap();
            b.depot().modeles(&b.relu(&p))
        };
        let p = b
            .store
            .create_project_avec("Q", vec![], |doc| {
                let place = (0.0, 0.0, 300.0, 200.0);
                cartes::creer(doc, "root", place, "C", &Code::default(), &m, None)?;
                let mut copie = modeles::composer(&modeles[0], &Default::default()).unwrap();
                // Sans fichiers à lui, seul son modèle dit d'où elle vient.
                copie.manifeste.plugin = None;
                modeles::creer_carte(doc, "root", place, "D", &copie, None)?;
                Ok(())
            })
            .unwrap();
        let doc = b.store.load_doc(&p.id).unwrap();
        let vus = b.depot().du_projet(&p, &doc);
        let mut noms: Vec<_> = vus.iter().map(|x| x.retenu.nom.as_str()).collect();
        noms.sort();
        assert_eq!(noms, ["avion", "meteo"]);
        assert!(
            vus.iter()
                .all(|x| x.utilise && !x.retenu.allume && x.herite)
        );
    }
}
