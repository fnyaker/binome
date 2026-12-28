//! Sauvegardes des projets : des dossiers ordinaires, lisibles sans Binome.
//!
//! ```text
//! <dossier des sauvegardes>/<id projet>/
//!   2026-12-22T06-30-05Z-automatique/
//!     sauvegarde.json  projet, date, raison, format, taille
//!     project.json, projet.loro, journal.sqlite, historique.sqlite, images/, espace-agents/…
//! ```
//!
//! Un fichier inchangé est un lien physique vers celui de la sauvegarde
//! précédente : il ne prend pas de place, et effacer l'une ne touche pas
//! l'autre. Règles et réglages dans `docs/sauvegardes.md`.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use binome_core::loro::LoroDoc;
use binome_langue::tr;
use rusqlite::{Connection, OpenFlags, params};
use serde::{Deserialize, Serialize};
use time::format_description::BorrowedFormatItem;
use time::format_description::well_known::Rfc3339;
use time::macros::format_description;
use time::{Duration, OffsetDateTime, PrimitiveDateTime};

use crate::format::lire_index;
use crate::historique::FICHIER as FICHIER_HISTORIQUE;
use crate::{
    DELETED_AT_FILE, INDEX_FILE, JOURNAL_FILE, ProjectInfo, Result, SNAPSHOT_FILE, Store,
    StoreError, TRASH_DIR, id_valide, write_atomic,
};

const FICHE: &str = "sauvegarde.json";
/// Le dossier des fichiers du projet, dans son dossier.
const FICHIERS: &str = "espace-agents";
/// Une sauvegarde en train de se faire, une restauration en train de se poser.
const EN_COURS: &str = ".en-cours";
const HORODATAGE: &[BorrowedFormatItem<'static>] =
    format_description!("[year]-[month]-[day]T[hour]-[minute]-[second]Z");
/// Au plus autant de fichiers illisibles nommés dans une fiche.
const MAX_ILLISIBLES: usize = 20;

/// Ce qui se reconstruit tout seul et ne se sauvegarde pas, par défaut.
pub const EXCLUS: [&str; 6] = [
    "node_modules",
    "target",
    ".venv",
    "venv",
    "__pycache__",
    ".cache",
];

/// Pourquoi une sauvegarde a été faite. Seules les automatiques tournent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Raison {
    Automatique,
    Manuelle,
    /// Juste avant un changement de format.
    Conversion,
    /// Juste avant qu'une restauration remplace le projet.
    AvantRestauration,
}

impl Raison {
    const TOUTES: [Raison; 4] = [
        Raison::Automatique,
        Raison::Manuelle,
        Raison::Conversion,
        Raison::AvantRestauration,
    ];

    fn mot(self) -> &'static str {
        match self {
            Raison::Automatique => "automatique",
            Raison::Manuelle => "manuelle",
            Raison::Conversion => "conversion",
            Raison::AvantRestauration => "avant-restauration",
        }
    }
}

/// Une sauvegarde, telle que sa fiche la décrit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sauvegarde {
    /// Le nom de son dossier.
    pub nom: String,
    /// Le nom du projet à ce moment.
    pub projet: String,
    pub at: String,
    pub raison: Raison,
    /// Le format du projet (voir [`crate::format`]).
    pub format: u32,
    /// Le nombre de fichiers.
    pub fichiers: u64,
    /// Ce qu'elle ajoute sur le disque : les fichiers changés, en octets.
    pub octets: u64,
    /// Les fichiers du projet (`espace-agents`) en font partie.
    pub avec_fichiers: bool,
    /// Des fichiers du projet que Binome n'a pas pu lire (les premiers).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub illisibles: Vec<String>,
}

impl Sauvegarde {
    /// Quand elle a été faite (à la seconde).
    pub fn date(&self) -> Option<OffsetDateTime> {
        lire_nom(&self.nom).map(|(date, _)| date)
    }
}

/// Ce qu'une sauvegarde contient.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// Les fichiers du projet (`espace-agents`), en plus de ses données.
    pub fichiers: bool,
    /// Noms de fichiers et de dossiers laissés de côté, à toute profondeur.
    pub exclus: Vec<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            fichiers: true,
            exclus: EXCLUS.map(String::from).to_vec(),
        }
    }
}

/// Le dossier où sont rangées les sauvegardes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Depot {
    dossier: PathBuf,
}

/// La date et la raison que dit un nom de sauvegarde ; `None` : ce n'en est
/// pas un.
fn lire_nom(nom: &str) -> Option<(OffsetDateTime, Raison)> {
    let (date, raison) = nom.split_once("Z-")?;
    let raison = Raison::TOUTES.into_iter().find(|r| r.mot() == raison)?;
    let date = PrimitiveDateTime::parse(&format!("{date}Z"), HORODATAGE).ok()?;
    Some((date.assume_utc(), raison))
}

impl Depot {
    pub fn new(dossier: impl Into<PathBuf>) -> Self {
        Self {
            dossier: dossier.into(),
        }
    }

    pub fn dossier(&self) -> &Path {
        &self.dossier
    }

    /// Les projets qui ont au moins une sauvegarde, même supprimés.
    pub fn projets(&self) -> Vec<String> {
        let mut ids: Vec<String> = noms(&self.dossier)
            .into_iter()
            .filter(|id| !self.lister(id).is_empty())
            .collect();
        ids.sort();
        ids
    }

    /// Les sauvegardes d'un projet, la plus récente d'abord.
    pub fn lister(&self, id: &str) -> Vec<Sauvegarde> {
        if !id_valide(id) {
            return Vec::new();
        }
        let dossier = self.dossier.join(id);
        let mut out: Vec<Sauvegarde> = noms(&dossier)
            .into_iter()
            .filter(|nom| lire_nom(nom).is_some())
            .filter_map(|nom| {
                let brut = fs::read(dossier.join(&nom).join(FICHE)).ok()?;
                let fiche = serde_json::from_slice::<Sauvegarde>(&brut).ok()?;
                Some(Sauvegarde { nom, ..fiche })
            })
            .collect();
        out.sort_by(|a, b| b.nom.cmp(&a.nom));
        out
    }

    /// Le dossier d'une sauvegarde qui existe, et sa fiche. Un nom qui n'est
    /// pas dans la liste est refusé : il ne sort jamais du dépôt.
    fn trouver(&self, id: &str, nom: &str) -> Result<(PathBuf, Sauvegarde)> {
        self.lister(id)
            .into_iter()
            .find(|s| s.nom == nom)
            .map(|s| (self.dossier.join(id).join(nom), s))
            .ok_or_else(|| StoreError::NotFound(nom.to_string()))
    }

    pub fn supprimer(&self, id: &str, nom: &str) -> Result<()> {
        let (dossier, _) = self.trouver(id, nom)?;
        Ok(fs::remove_dir_all(dossier)?)
    }

    /// Les sauvegardes automatiques d'un projet sauf la dernière : ce que le
    /// nettoyage peut retirer sans laisser le projet sans copie récente.
    pub fn anciennes(&self, id: &str) -> Vec<Sauvegarde> {
        let automatiques = self.lister(id).into_iter();
        automatiques
            .filter(|s| s.raison == Raison::Automatique)
            .skip(1)
            .collect()
    }

    /// Le dossier de chacune de ces sauvegardes.
    pub fn dossiers(&self, id: &str, liste: &[Sauvegarde]) -> Vec<PathBuf> {
        let base = self.dossier.join(id);
        liste.iter().map(|s| base.join(&s.nom)).collect()
    }

    /// Retire les sauvegardes automatiques trop anciennes : restent celles
    /// des dernières 24 h, la dernière de chacun des `jours` derniers jours et
    /// celle de chacune des `semaines` dernières semaines qui en ont une.
    /// Rend le nombre retiré.
    pub fn tourner(&self, id: &str, jours: u32, semaines: u32) -> Result<usize> {
        let automatiques: Vec<(OffsetDateTime, String)> = self
            .lister(id)
            .into_iter()
            .filter(|s| s.raison == Raison::Automatique)
            .filter_map(|s| Some((s.date()?, s.nom)))
            .collect();
        let Some((derniere, _)) = automatiques.first() else {
            return Ok(0);
        };
        let derniere = *derniere;
        let (mut vus, mut vues) = (HashSet::new(), HashSet::new());
        let mut retirees = 0;
        for (date, nom) in automatiques {
            let (annee, semaine, _) = date.date().to_iso_week_date();
            let jour = vus.len() < jours as usize && vus.insert(date.date());
            let semaine = vues.len() < semaines as usize && vues.insert((annee, semaine));
            if !(jour || semaine || derniere - date < Duration::DAY) {
                self.supprimer(id, &nom)?;
                retirees += 1;
            }
        }
        Ok(retirees)
    }
}

/// Les noms d'un dossier (aucun s'il est illisible).
fn noms(dossier: &Path) -> Vec<String> {
    fs::read_dir(dossier)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect()
}

/// Le suivi d'une copie.
struct Copie<'a> {
    /// La sauvegarde précédente, où trouver les fichiers inchangés.
    precedente: Option<PathBuf>,
    exclus: &'a [String],
    fichiers: u64,
    octets: u64,
    /// Au moins un fichier a changé.
    change: bool,
    illisibles: Vec<String>,
}

impl Copie<'_> {
    /// Copie le contenu de `source` dans `cible` ; `chemin` est relatif au
    /// projet. Un fichier illisible est noté, il n'arrête pas la sauvegarde.
    fn dossier(&mut self, source: &Path, cible: &Path, chemin: &Path) -> Result<()> {
        fs::create_dir_all(cible)?;
        let entrees = match fs::read_dir(source) {
            Ok(entrees) => entrees,
            Err(_) => {
                self.illisible(chemin);
                return Ok(());
            }
        };
        for entree in entrees.flatten() {
            let nom = entree.file_name();
            if self.exclus.iter().any(|e| nom == e.as_str()) {
                continue;
            }
            let (source, cible, chemin) = (entree.path(), cible.join(&nom), chemin.join(&nom));
            let Ok(genre) = entree.file_type() else {
                continue;
            };
            if genre.is_dir() {
                self.dossier(&source, &cible, &chemin)?;
            } else if genre.is_file() {
                self.fichier(&source, &cible, &chemin)?;
            } else if genre.is_symlink() {
                let vers = fs::read_link(&source)?;
                std::os::unix::fs::symlink(vers, &cible)?;
            }
        }
        Ok(())
    }

    /// Un fichier : lié à la sauvegarde précédente s'il a la même taille et la
    /// même date, copié sinon.
    fn fichier(&mut self, source: &Path, cible: &Path, chemin: &Path) -> Result<()> {
        let ancien = self.precedente.as_ref().map(|p| p.join(chemin));
        let lu = fs::metadata(source).and_then(|m| Ok((m.len(), m.modified()?)));
        let Ok((taille, date)) = lu else {
            self.illisible(chemin);
            return Ok(());
        };
        let pareil = |a: &PathBuf| {
            fs::symlink_metadata(a)
                .is_ok_and(|m| m.is_file() && m.len() == taille && m.modified().ok() == Some(date))
        };
        if ancien
            .filter(pareil)
            .is_some_and(|a| fs::hard_link(a, cible).is_ok())
        {
            self.fichiers += 1;
            return Ok(());
        }
        if fs::File::open(source).is_err() {
            self.illisible(chemin);
            return Ok(());
        }
        // L'écriture qui échoue (disque plein) arrête la sauvegarde.
        fs::copy(source, cible)?;
        if let Ok(f) = fs::File::options().write(true).open(cible) {
            // Une date refusée ne coûte qu'une copie de plus la prochaine fois.
            let _ = f.set_modified(date);
        }
        self.compter(taille);
        Ok(())
    }

    /// Une donnée de Binome déjà écrite dans `cible` : la remplace par un lien
    /// si elle est la même que la précédente.
    fn donnee(&mut self, cible: &Path, nom: &str) -> Result<()> {
        let nouveau = fs::read(cible)?;
        let ancien = self.precedente.as_ref().map(|p| p.join(nom));
        if let Some(ancien) = ancien.filter(|a| fs::read(a).is_ok_and(|v| v == nouveau)) {
            fs::remove_file(cible)?;
            if fs::hard_link(&ancien, cible).is_err() {
                fs::write(cible, &nouveau)?;
            }
            self.fichiers += 1;
        } else {
            self.compter(nouveau.len() as u64);
        }
        Ok(())
    }

    fn compter(&mut self, taille: u64) {
        self.fichiers += 1;
        self.octets += taille;
        self.change = true;
    }

    fn illisible(&mut self, chemin: &Path) {
        if self.illisibles.len() < MAX_ILLISIBLES {
            self.illisibles.push(chemin.display().to_string());
        }
    }
}

/// Relit les données d'une sauvegarde : l'index, le document et le journal.
fn verifier(dossier: &Path) -> Result<()> {
    let lire = || -> Result<()> {
        lire_index(&fs::read(dossier.join(INDEX_FILE))?)?;
        LoroDoc::new()
            .import(&fs::read(dossier.join(SNAPSHOT_FILE))?)
            .map_err(|e| StoreError::Loro(e.to_string()))?;
        let conn = Connection::open_with_flags(
            dossier.join(JOURNAL_FILE),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let etat: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        if etat != "ok" {
            return Err(StoreError::Abimee(etat));
        }
        Ok(())
    };
    lire().map_err(|e| StoreError::Abimee(e.to_string()))
}

impl Store {
    /// Sauvegarde un projet et relit la copie. Une sauvegarde automatique où
    /// rien n'a changé depuis la précédente n'est pas gardée (`None`).
    pub fn sauvegarder(
        &self,
        depot: &Depot,
        id: &str,
        raison: Raison,
        options: &Options,
        maintenant: OffsetDateTime,
    ) -> Result<Option<Sauvegarde>> {
        let info = self.project(id)?;
        let source = self.dir(id)?;
        let dossier = depot.dossier.join(id);
        fs::create_dir_all(&dossier)?;
        let en_cours = dossier.join(EN_COURS);
        // Reste d'une sauvegarde coupée.
        let _ = fs::remove_dir_all(&en_cours);
        let faite = self.copier(
            depot, &info, &source, &en_cours, raison, options, maintenant,
        );
        if !matches!(faite, Ok(Some(_))) {
            let _ = fs::remove_dir_all(&en_cours);
        }
        faite
    }

    #[allow(clippy::too_many_arguments)]
    fn copier(
        &self,
        depot: &Depot,
        info: &ProjectInfo,
        source: &Path,
        en_cours: &Path,
        raison: Raison,
        options: &Options,
        maintenant: OffsetDateTime,
    ) -> Result<Option<Sauvegarde>> {
        fs::create_dir(en_cours)?;
        let dossier = depot.dossier.join(&info.id);
        let precedente = depot.lister(&info.id).into_iter().next();
        let mut copie = Copie {
            precedente: precedente.as_ref().map(|s| dossier.join(&s.nom)),
            exclus: &options.exclus,
            fichiers: 0,
            octets: 0,
            change: false,
            illisibles: Vec::new(),
        };
        // Le journal d'abord : une copie cohérente, même pendant qu'il s'écrit.
        Connection::open(source.join(JOURNAL_FILE))?.execute(
            "VACUUM INTO ?1",
            params![en_cours.join(JOURNAL_FILE).to_string_lossy()],
        )?;
        for nom in [SNAPSHOT_FILE, INDEX_FILE] {
            fs::copy(source.join(nom), en_cours.join(nom))?;
        }
        verifier(en_cours)?;
        for nom in [JOURNAL_FILE, SNAPSHOT_FILE, INDEX_FILE] {
            copie.donnee(&en_cours.join(nom), nom)?;
        }
        // Les conversations importées : l'archive d'origine n'est peut-être plus là.
        if self.copier_historique(&info.id, &en_cours.join(FICHIER_HISTORIQUE))? {
            copie.donnee(&en_cours.join(FICHIER_HISTORIQUE), FICHIER_HISTORIQUE)?;
        }
        // Les images jointes aux messages sont des données de Binome : toujours
        // copiées, après le journal qui les cite.
        let images = source.join(crate::images::DOSSIER);
        if images.is_dir() {
            copie.dossier(
                &images,
                &en_cours.join(crate::images::DOSSIER),
                Path::new(crate::images::DOSSIER),
            )?;
        }
        let fichiers = source.join(FICHIERS);
        if options.fichiers && fichiers.is_dir() {
            copie.dossier(&fichiers, &en_cours.join(FICHIERS), Path::new(FICHIERS))?;
        }
        let nouveau = copie.change
            || precedente.as_ref().is_none_or(|p| {
                (p.fichiers, p.avec_fichiers) != (copie.fichiers, options.fichiers)
            });
        if raison == Raison::Automatique && !nouveau {
            return Ok(None);
        }
        // Deux sauvegardes dans la même seconde : la suivante, pour que la
        // liste garde leur ordre.
        let prises: Vec<_> = depot
            .lister(&info.id)
            .iter()
            .filter_map(Sauvegarde::date)
            .collect();
        let mut date = maintenant.replace_nanosecond(0).unwrap_or(maintenant);
        while prises.contains(&date) {
            date += Duration::SECOND;
        }
        let nom = format!(
            "{}-{}",
            date.format(HORODATAGE).unwrap_or_default(),
            raison.mot()
        );
        let fiche = Sauvegarde {
            nom,
            projet: info.name.clone(),
            at: maintenant.format(&Rfc3339).unwrap_or_default(),
            raison,
            format: info.format,
            fichiers: copie.fichiers,
            octets: copie.octets,
            avec_fichiers: options.fichiers,
            illisibles: copie.illisibles,
        };
        write_atomic(&en_cours.join(FICHE), &serde_json::to_vec_pretty(&fiche)?)?;
        fs::rename(en_cours, dossier.join(&fiche.nom))?;
        Ok(Some(fiche))
    }

    /// Prépare une restauration : relit la sauvegarde et la copie à côté des
    /// projets. Rien n'est encore remplacé (voir [`Restauration::poser`]).
    pub fn preparer_restauration(
        &self,
        depot: &Depot,
        id: &str,
        nom: &str,
    ) -> Result<Restauration> {
        let (source, fiche) = depot.trouver(id, nom)?;
        verifier(&source)?;
        let pret = self.root.join(format!("{EN_COURS}-{id}"));
        let _ = fs::remove_dir_all(&pret);
        let mut copie = Copie {
            precedente: None,
            exclus: &[FICHE.to_string()],
            fichiers: 0,
            octets: 0,
            change: false,
            illisibles: Vec::new(),
        };
        let restauration = Restauration {
            store: self.clone(),
            id: id.to_string(),
            avec_fichiers: fiche.avec_fichiers,
            pret,
        };
        copie.dossier(&source, &restauration.pret, Path::new(""))?;
        match copie.illisibles.first() {
            Some(f) => Err(StoreError::Abimee(tr!("{f} est illisible"))),
            None => Ok(restauration),
        }
    }

    /// Remplace un projet (ou le ramène s'il a disparu) par une sauvegarde.
    pub fn restaurer(&self, depot: &Depot, id: &str, nom: &str) -> Result<ProjectInfo> {
        self.preparer_restauration(depot, id, nom)?.poser()
    }
}

/// Une sauvegarde recopiée, prête à prendre la place du projet. Abandonnée,
/// elle s'efface.
pub struct Restauration {
    store: Store,
    id: String,
    avec_fichiers: bool,
    pret: PathBuf,
}

impl Restauration {
    /// Met le projet en cours à la corbeille (30 jours) et prend sa place.
    /// L'appelant a fermé le projet.
    pub fn poser(self) -> Result<ProjectInfo> {
        let place = self.store.dir(&self.id)?;
        if place.exists() {
            let corbeille = self.store.root.join(TRASH_DIR);
            fs::create_dir_all(&corbeille)?;
            let ancien = corbeille.join(format!("{}-{}", self.id, binome_core::new_id()));
            fs::rename(&place, &ancien)?;
            fs::write(ancien.join(DELETED_AT_FILE), crate::now())?;
            // Une sauvegarde sans les fichiers du projet les laisse en place.
            let fichiers = ancien.join(FICHIERS);
            if !self.avec_fichiers && fichiers.is_dir() {
                fs::rename(fichiers, self.pret.join(FICHIERS))?;
            }
            // Les versions des fichiers, celles montrées et les copies de travail
            // des agents ne se sauvegardent pas : elles suivent le projet, et
            // la restauration devient une version.
            for dossier in [
                crate::versions::DOSSIER,
                crate::versions::COPIES,
                crate::apercus::DOSSIER,
            ] {
                let garde = ancien.join(dossier);
                if garde.is_dir() {
                    fs::rename(garde, self.pret.join(dossier))?;
                }
            }
        }
        fs::rename(&self.pret, &place)?;
        self.store.project(&self.id)
    }
}

impl Drop for Restauration {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.pret);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_files_are_named_up_to_a_limit() {
        let mut c = Copie {
            precedente: None,
            exclus: &[],
            fichiers: 0,
            octets: 0,
            change: false,
            illisibles: Vec::new(),
        };
        for i in 0..=MAX_ILLISIBLES {
            c.illisible(Path::new(&format!("f{i}")));
        }
        assert_eq!(c.illisibles.len(), MAX_ILLISIBLES);
        assert_eq!(c.illisibles[0], "f0");
    }

    #[test]
    fn a_name_says_its_date_and_reason() {
        for r in Raison::TOUTES {
            let (date, lu) = lire_nom(&format!("2026-01-02T03-04-05Z-{}", r.mot())).unwrap();
            assert_eq!(lu, r);
            assert_eq!(date.to_string(), "2026-01-02 3:04:05.0 +00:00:00");
            // Le même mot dans la fiche.
            assert_eq!(serde_json::to_value(r).unwrap(), r.mot());
        }
        assert!(lire_nom("2026-13-02T03-04-05Z-manuelle").is_none());
    }
}
