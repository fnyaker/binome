//! Les copies de travail (docs/copies.md) : un agent réglé ainsi travaille
//! dans sa propre copie des fichiers du projet, et ce qu'il y fait revient
//! d'un bloc, une fois accepté. À côté de la copie, `base` garde le projet tel
//! qu'il était au départ : c'est elle qui dit ce que l'agent a changé, et ce
//! que le projet a changé depuis.
//!
//! Git n'y est pour rien : le travail en cours n'est pas toujours commité, et
//! un arbre de travail Git lierait la copie au dépôt du projet.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use axum::http::StatusCode;
use binome_core::fichiers::{Chemin, Racine, est_texte};
use binome_langue::tr;
use binome_store::versions::{Auteur, Changement, Genre, MAX_OBJET, empreinte};
use serde::{Deserialize, Serialize};

use super::actions::Geste;
use super::arbre::{self, Arbre};
use super::disque::{self, Lu};
use super::lecture::{Lieu, Paire, en_ecriture, refuser_git, situer_dans};
use super::tours::{maintenant, titre};
use super::{Code, Echec, fusion, interdit, introuvable, invalide, verrou};

/// Le nom d'une copie qui se fait, ou qui s'efface.
const EN_COURS: &str = ".en-cours-";
/// Au plus autant de fichiers nommés dans une phrase.
const MAX_NOMS: usize = 10;

/// Ce que `copie.json` retient.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Fiche {
    /// Refaite, la copie change d'id : la session de l'agent repart.
    id: String,
    /// Le nom de l'agent, pour quand il ne sera plus là.
    nom: String,
    quand: String,
    /// Ce que l'humain a fait de la copie : l'agent l'apprend à son prochain
    /// tour.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    avis: Vec<String>,
}

/// Où sont les morceaux d'une copie.
struct Place(PathBuf);

impl Place {
    fn travail(&self) -> PathBuf {
        self.0.join("travail")
    }

    fn base(&self) -> PathBuf {
        self.0.join("base")
    }

    fn existe(&self) -> bool {
        self.travail().is_dir() && self.base().is_dir()
    }

    fn fiche(&self) -> Fiche {
        std::fs::read(self.0.join("copie.json"))
            .ok()
            .and_then(|o| serde_json::from_slice(&o).ok())
            .unwrap_or_default()
    }

    fn noter(&self, fiche: &Fiche) -> Result<(), Echec> {
        let json = serde_json::to_vec(fiche).expect("des textes");
        Ok(disque::ecrire(&self.0, "copie.json", &json)?)
    }
}

/// Une copie prête pour le tour de son agent.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Preparee {
    pub(crate) id: String,
    /// Ce que l'agent doit savoir : sa copie vient d'être remise à jour.
    pub(crate) avis: Option<String>,
}

/// Une copie, telle que l'interface la montre.
#[derive(Debug, Serialize)]
pub(crate) struct Copie {
    /// L'id de son agent.
    pub(crate) id: String,
    pub(crate) nom: String,
    pub(crate) quand: String,
    /// Ce que l'agent a changé.
    pub(crate) fichiers: Vec<Changement>,
    /// Combien de fichiers du projet ont changé depuis.
    pub(crate) retard: usize,
    /// L'état montré : on n'accepte que ce que l'on a vu.
    pub(crate) sceau: String,
    /// Pourquoi rien ne se montre.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) probleme: Option<String>,
}

/// Ce qu'une mise à jour a fait de la copie.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct MiseAJour {
    /// Repris du projet, ou fusionnés sans heurt.
    pub(crate) repris: Vec<String>,
    /// Changés des deux côtés au même endroit : les marques sont dans le
    /// fichier.
    pub(crate) conflits: Vec<String>,
    /// Changés des deux côtés, impossibles à fusionner : la copie garde le
    /// sien.
    pub(crate) gardes: Vec<String>,
}

/// Ce qu'on reprend d'une copie.
pub(crate) struct Reprise {
    pub(crate) cle: String,
    /// Absent : tout.
    pub(crate) chemins: Option<Vec<String>>,
    /// L'état accepté ; absent : celui d'à présent.
    pub(crate) sceau: Option<String>,
    /// Ce que l'agent a fait, pour nommer la version.
    pub(crate) resume: String,
    /// Le message de l'agent d'où vient ce travail.
    pub(crate) message: Option<String>,
    /// Seulement voir si tout passerait.
    pub(crate) essai: bool,
}

/// Des noms de fichiers dans une phrase.
pub(crate) fn noms(chemins: &[String]) -> String {
    let vus: Vec<String> = chemins.iter().take(MAX_NOMS).cloned().collect();
    match chemins.len().saturating_sub(MAX_NOMS) {
        0 => vus.join(", "),
        n => tr!("{}… et {n} de plus", vus.join(", ")),
    }
}

impl MiseAJour {
    pub(crate) fn est_vide(&self) -> bool {
        self.repris.is_empty() && self.conflits.is_empty() && self.gardes.is_empty()
    }

    /// Pour l'agent.
    pub(crate) fn texte(&self) -> String {
        if self.est_vide() {
            return tr!("Ta copie est déjà à jour avec le projet.").into();
        }
        let mut out = vec![tr!("Ta copie est à jour avec le projet.").to_string()];
        let mut dire = |quoi: &str, chemins: &[String]| {
            if !chemins.is_empty() {
                out.push(format!("{quoi} : {}.", noms(chemins)));
            }
        };
        dire(
            tr!("Repris du projet, relis-les avant d'y toucher"),
            &self.repris,
        );
        dire(
            tr!(
                "Changés des deux côtés au même endroit, règle toi-même les conflits marqués dans ces fichiers"
            ),
            &self.conflits,
        );
        dire(
            tr!(
                "Changés des deux côtés sans fusion possible, ta version est gardée et remplacera celle du projet"
            ),
            &self.gardes,
        );
        out.join("\n")
    }
}

fn conflit(texte: String) -> Echec {
    Echec::Refus(StatusCode::CONFLICT, texte)
}

fn arbre_entier(racine: &Path) -> Result<Arbre, Echec> {
    let a = arbre::parcourir(racine, "")?;
    if a.tronque {
        return Err(invalide(tr!(
            "Le projet a trop de fichiers, ou des dossiers illisibles : une copie serait incomplète. Mets ce qui se fabrique dans .gitignore, ou fais travailler l'agent dans le dossier du projet."
        )));
    }
    Ok(a)
}

/// Lit un fichier ; à sa place, un dossier veut dire qu'il n'y est plus.
fn lire(racine: &Path, relatif: &str, max: u64) -> Result<Lu, Echec> {
    Ok(match disque::lire(racine, relatif, max)? {
        Lu::Autre if !est_la(racine, relatif) => Lu::Absent,
        lu => lu,
    })
}

/// Y a-t-il à ce chemin autre chose qu'un dossier ?
fn est_la(racine: &Path, relatif: &str) -> bool {
    let m = racine.join(relatif).symlink_metadata();
    m.is_ok_and(|m| !m.is_dir())
}

/// Le texte d'un fichier ; `Ok(None)` : il n'existe pas ; `Err(())` : ce n'est
/// pas du texte.
fn texte(racine: &Path, relatif: &str) -> Result<Result<Option<String>, ()>, Echec> {
    Ok(match lire(racine, relatif, MAX_OBJET)? {
        Lu::Absent => Ok(None),
        Lu::Fichier(_, Some(o)) if est_texte(&o) => String::from_utf8(o).map(Some).map_err(drop),
        _ => Err(()),
    })
}

/// Fusionne un fichier changé dans la copie (`ici`) et dans le projet
/// (`la`) ; `None` : ce n'est pas du texte des deux côtés.
fn reunir(
    base: &Path,
    ici: (&Path, &str),
    la: (&Path, &str),
    relatif: &str,
) -> Result<Option<fusion::Fusion>, Echec> {
    let depart = texte(base, relatif)?;
    let (Ok(depart), Ok(Some(a)), Ok(Some(b))) =
        (depart, texte(ici.0, relatif)?, texte(la.0, relatif)?)
    else {
        return Ok(None);
    };
    let depart = depart.unwrap_or_default();
    Ok(Some(fusion::fusionner_entre(
        &depart,
        (&a, ici.1),
        (&b, la.1),
    )))
}

/// Un fichier fusionné prend de `de` le droit de s'exécuter, s'il y a changé.
fn suivre_execution(base: &Path, de: &Path, vers: &Path, relatif: &str) -> Result<(), Echec> {
    let voulu = disque::executable(de, relatif)?;
    if let Some(oui) = voulu.filter(|_| voulu != disque::executable(base, relatif).ok().flatten()) {
        disque::rendre_executable(vers, relatif, oui)?;
    }
    Ok(())
}

/// Supprime un fichier, et ses dossiers restés vides que `modele` n'a pas.
fn retirer(racine: &Path, relatif: &str, modele: &Path) -> std::io::Result<()> {
    disque::supprimer(racine, relatif)?;
    let mut ici = relatif;
    while let Some((parent, _)) = ici.rsplit_once('/') {
        if modele.join(parent).is_dir() || disque::supprimer_dossier(racine, parent).is_err() {
            break;
        }
        ici = parent;
    }
    Ok(())
}

/// Peut-on écrire un fichier à ce chemin, une fois partis les fichiers
/// `partent` ? Un fichier ne se pose ni sur un dossier, ni sous un fichier.
fn place_libre(racine: &Path, relatif: &str, partent: &[&String]) -> bool {
    let part = |c: &str| partent.iter().any(|p| *p == c);
    let sous_un_fichier = relatif
        .match_indices('/')
        .any(|(i, _)| est_la(racine, &relatif[..i]) && !part(&relatif[..i]));
    let ici = racine.join(relatif);
    let sur_un_dossier = ici.symlink_metadata().is_ok_and(|m| m.is_dir())
        && walkdir::WalkDir::new(ici).into_iter().any(|e| {
            !e.is_ok_and(|e| {
                let nom = e.path().strip_prefix(racine).ok().and_then(Path::to_str);
                e.file_type().is_dir() || nom.is_some_and(part)
            })
        });
    !sous_un_fichier && !sur_un_dossier
}

/// Met dans `vers` ce que `de` a à ce chemin, absence comprise.
fn aligner(de: &Path, vers: &Path, relatif: &str) -> Result<(), Echec> {
    if !disque::pareils(de, vers, relatif)? && !disque::copier(de, vers, relatif)? {
        retirer(vers, relatif, de)?;
    }
    Ok(())
}

/// Ce que l'agent a changé dans un fichier.
fn decrire(base: &Path, travail: &Path, relatif: &str) -> Result<Changement, Echec> {
    let (avant, apres) = (texte(base, relatif)?, texte(travail, relatif)?);
    let genre = match (&avant, &apres) {
        (Ok(None), _) => Genre::Cree,
        (_, Ok(None)) => Genre::Supprime,
        _ => Genre::Modifie,
    };
    let (plus, moins) = match (&avant, &apres) {
        (Ok(a), Ok(b)) => fusion::compter(
            a.as_deref().unwrap_or_default(),
            b.as_deref().unwrap_or_default(),
        ),
        _ => (0, 0),
    };
    Ok(Changement {
        chemin: relatif.into(),
        genre,
        plus,
        moins,
        garde: avant.is_ok() && apres.is_ok(),
    })
}

/// Ce que devient un fichier du projet.
enum Suite {
    Supprimer,
    /// Prendre celui de la copie.
    Prendre,
    Ecrire(String),
    /// Le projet a déjà ce changement.
    Rien,
}

impl Code {
    pub(crate) fn dossier_copies(&self) -> PathBuf {
        self.dossier.with_file_name(binome_store::versions::COPIES)
    }

    fn place(&self, cle: &str) -> Result<Place, Echec> {
        let sure = |c: char| c.is_ascii_alphanumeric() || ['-', '_', '@'].contains(&c);
        if cle.is_empty() || !cle.chars().all(sure) {
            return Err(introuvable(tr!("Cette copie n'existe pas.")));
        }
        Ok(Place(self.dossier_copies().join(cle)))
    }

    fn place_existante(&self, cle: &str) -> Result<Place, Echec> {
        let p = self.place(cle)?;
        if p.existe() {
            return Ok(p);
        }
        Err(introuvable(tr!("Cette copie n'existe pas.")))
    }

    /// Où travaille l'agent `cle` quand il a sa copie, faite ou non.
    pub(crate) fn dossier_copie(&self, cle: &str) -> Result<PathBuf, Echec> {
        Ok(self.place(cle)?.travail())
    }

    /// Un projet qui se ferme n'attend pas la fin d'une copie.
    fn continuer(&self) -> Result<(), Echec> {
        if self.est_ferme() {
            return Err(interdit(tr!("Le projet est fermé.")));
        }
        Ok(())
    }

    /// Les fichiers qui ne sont pas les mêmes dans deux dossiers.
    fn ecarts(&self, a: &Path, b: &Path) -> Result<Vec<String>, Echec> {
        let mut tous: BTreeSet<String> = arbre_entier(a)?.fichiers.into_keys().collect();
        tous.extend(arbre_entier(b)?.fichiers.into_keys());
        let mut out = Vec::new();
        for relatif in tous {
            self.continuer()?;
            if !disque::pareils(a, b, &relatif)? {
                out.push(relatif);
            }
        }
        Ok(out)
    }

    /// Prépare la copie de l'agent `cle` : la crée, ou la remet à jour si
    /// l'agent n'y a rien changé.
    pub(crate) fn preparer_copie(&self, cle: &str, nom: &str) -> Result<Preparee, Echec> {
        let _seul = verrou(&self.copies);
        let projet = self.reglages()?.racines.travail().to_path_buf();
        let place = self.place(cle)?;
        if !place.existe() {
            self.jeter(&place.0);
            let fiche = self.creer(&projet, &place, nom)?;
            self.annoncer_copies();
            return Ok(Preparee {
                id: fiche.id,
                avis: None,
            });
        }
        let mut fiche = place.fiche();
        let mut avis = std::mem::take(&mut fiche.avis);
        if fiche.nom != nom || !avis.is_empty() {
            fiche.nom = nom.into();
            place.noter(&fiche)?;
        }
        if self.ecarts(&place.travail(), &place.base())?.is_empty() {
            let fait = self.avancer(&projet, &place)?;
            if !fait.est_vide() {
                avis.push(fait.texte());
                self.annoncer_copies();
            }
        }
        Ok(Preparee {
            id: fiche.id,
            avis: (!avis.is_empty()).then(|| format!("[Binome] {}", avis.join("\n"))),
        })
    }

    fn creer(&self, projet: &Path, place: &Place, nom: &str) -> Result<Fiche, Echec> {
        let arbre = arbre_entier(projet)?;
        let fiche = Fiche {
            id: binome_core::new_id(),
            nom: nom.into(),
            quand: maintenant(),
            avis: Vec::new(),
        };
        let neuve = Place(
            self.dossier_copies()
                .join(format!("{EN_COURS}{}", fiche.id)),
        );
        let fait = self
            .remplir(projet, &neuve, &arbre)
            .and_then(|()| neuve.noter(&fiche))
            .and_then(|()| Ok(std::fs::rename(&neuve.0, &place.0)?));
        if let Err(e) = fait {
            let _ = std::fs::remove_dir_all(&neuve.0);
            return Err(e);
        }
        Ok(fiche)
    }

    fn remplir(&self, projet: &Path, neuve: &Place, arbre: &Arbre) -> Result<(), Echec> {
        let (travail, base) = (neuve.travail(), neuve.base());
        std::fs::create_dir_all(&base)?;
        for dossier in &arbre.dossiers {
            std::fs::create_dir_all(travail.join(dossier))?;
        }
        for relatif in arbre.fichiers.keys() {
            self.continuer()?;
            // La base vient de la copie : le projet peut changer pendant ce
            // temps-là, elles non.
            disque::copier(projet, &travail, relatif)?;
            disque::copier(&travail, &base, relatif)?;
        }
        for lien in &arbre.liens {
            disque::copier_lien(projet, &travail, lien)?;
        }
        self.copier_git(&projet.join(".git"), &travail.join(".git"))
    }

    /// Le dépôt vient avec, pour que l'agent retrouve l'historique ; ses
    /// commits restent dans la copie. Un `.git` qui n'est pas un dossier
    /// (sous-module, arbre lié) mène ailleurs : il ne se copie pas.
    fn copier_git(&self, de: &Path, vers: &Path) -> Result<(), Echec> {
        if !de.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Ok(());
        }
        // Les objets en dernier, lus à ce moment-là : une branche copiée a
        // toujours les siens.
        let entrees = walkdir::WalkDir::new(de)
            .sort_by_key(|e| Path::new(e.file_name()).starts_with("objects"));
        for entree in entrees {
            self.continuer()?;
            let entree = entree.map_err(std::io::Error::from)?;
            let relatif = entree.path().strip_prefix(de).unwrap_or(Path::new(""));
            let Some(relatif) = relatif.to_str() else {
                continue;
            };
            if relatif.ends_with(".lock") {
                continue;
            }
            if entree.file_type().is_dir() {
                std::fs::create_dir_all(vers.join(relatif))?;
            } else if entree.file_type().is_file() {
                disque::copier(de, vers, relatif)?;
            }
        }
        Ok(())
    }

    /// Amène la copie à l'état du projet, sans rien perdre de l'agent.
    fn avancer(&self, projet: &Path, place: &Place) -> Result<MiseAJour, Echec> {
        let (travail, base) = (place.travail(), place.base());
        let mut out = MiseAJour::default();
        for relatif in partis_d_abord(projet, self.ecarts(projet, &base)?) {
            self.continuer()?;
            if disque::pareils(&travail, &base, &relatif)? && place_libre(&travail, &relatif, &[]) {
                aligner(projet, &travail, &relatif)?;
                out.repris.push(relatif.clone());
            } else if !disque::pareils(&travail, projet, &relatif)? {
                let (ici, la) = ((&*travail, tr!("ta copie")), (projet, tr!("le projet")));
                match reunir(&base, ici, la, &relatif)? {
                    None => out.gardes.push(relatif.clone()),
                    Some(f) => {
                        disque::ecrire(&travail, &relatif, f.texte.as_bytes())?;
                        suivre_execution(&base, projet, &travail, &relatif)?;
                        let liste = if f.conflits > 0 {
                            &mut out.conflits
                        } else {
                            &mut out.repris
                        };
                        liste.push(relatif.clone());
                    }
                }
            }
            aligner(projet, &base, &relatif)?;
        }
        for liste in [&mut out.repris, &mut out.conflits, &mut out.gardes] {
            liste.sort();
        }
        Ok(out)
    }

    /// Reprend dans la copie ce que le projet a changé depuis.
    pub(crate) fn mettre_a_jour_copie(&self, cle: &str) -> Result<MiseAJour, Echec> {
        let _seul = verrou(&self.copies);
        let projet = self.reglages()?.racines.travail().to_path_buf();
        let fait = self.avancer(&projet, &self.place_existante(cle)?)?;
        self.annoncer_copies();
        Ok(fait)
    }

    /// Dit à l'agent, à son prochain tour, ce que l'humain a fait de sa copie.
    pub(crate) fn prevenir_copie(&self, cle: &str, avis: String) -> Result<(), Echec> {
        let _seul = verrou(&self.copies);
        let place = self.place_existante(cle)?;
        let mut fiche = place.fiche();
        fiche.avis.push(avis);
        place.noter(&fiche)
    }

    /// Les copies du projet, par nom d'agent.
    pub(crate) fn copies(&self) -> Result<Vec<Copie>, Echec> {
        let _seul = verrou(&self.copies);
        let projet = self.reglages()?.racines.travail().to_path_buf();
        let mut out: Vec<Copie> = self
            .cles()
            .into_iter()
            .map(|cle| self.montrer_copie(&projet, cle))
            .collect();
        out.sort_by(|a, b| (&a.nom, &a.id).cmp(&(&b.nom, &b.id)));
        Ok(out)
    }

    /// La copie de l'agent `cle`.
    pub(crate) fn copie(&self, cle: &str) -> Result<Copie, Echec> {
        let _seul = verrou(&self.copies);
        let projet = self.reglages()?.racines.travail().to_path_buf();
        self.place_existante(cle)?;
        Ok(self.montrer_copie(&projet, cle.into()))
    }

    pub(crate) fn cles(&self) -> Vec<String> {
        let entrees = std::fs::read_dir(self.dossier_copies());
        let noms = entrees.into_iter().flatten().filter_map(Result::ok);
        noms.filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| self.place_existante(n).is_ok())
            .collect()
    }

    fn montrer_copie(&self, projet: &Path, cle: String) -> Copie {
        let place = Place(self.dossier_copies().join(&cle));
        let fiche = place.fiche();
        let lire = || {
            let (travail, base) = (place.travail(), place.base());
            let changes = self.ecarts(&travail, &base)?;
            let fichiers: Result<Vec<_>, Echec> = changes
                .iter()
                .map(|c| decrire(&base, &travail, c))
                .collect();
            let retard = self.ecarts(projet, &base)?.len();
            Ok((fichiers?, retard, sceller(&travail, &changes)?))
        };
        let (lu, probleme) = match lire() {
            Ok(lu) => (lu, None),
            Err(e) => (Default::default(), Some(Echec::texte(&e))),
        };
        let (fichiers, retard, sceau) = lu;
        Copie {
            nom: if fiche.nom.is_empty() {
                cle.clone()
            } else {
                fiche.nom
            },
            id: cle,
            quand: fiche.quand,
            fichiers,
            retard,
            sceau,
            probleme,
        }
    }

    /// L'avant et l'après d'un fichier de la copie.
    pub(crate) fn paire_copie(&self, cle: &str, chemin: &str) -> Result<Paire, Echec> {
        let place = self.place_existante(cle)?;
        let chemin = Chemin::lire(chemin).map_err(invalide)?;
        if chemin.racine != Racine::Travail {
            return Err(invalide(tr!("Une copie n'a que les fichiers du projet.")));
        }
        refuser_git(&chemin.relatif)?;
        let avant = texte(&place.base(), &chemin.relatif)?;
        let apres = texte(&place.travail(), &chemin.relatif)?;
        Ok(Paire {
            garde: avant.is_ok() && apres.is_ok(),
            avant: avant.unwrap_or_default(),
            apres: apres.unwrap_or_default(),
        })
    }

    /// Met dans le projet ce que la copie a changé : tout, ou rien si le
    /// projet a changé au même endroit. Rend les fichiers repris.
    pub(crate) fn reprendre_copie(&self, r: &Reprise) -> Result<Vec<String>, Echec> {
        let _seul = verrou(&self.copies);
        let place = self.place_existante(&r.cle)?;
        let (travail, base) = (place.travail(), place.base());
        let mut choisis = self.ecarts(&travail, &base)?;
        if r.sceau.is_some() && r.sceau != Some(sceller(&travail, &choisis)?) {
            return Err(conflit(
                tr!("La copie a changé entre-temps : regarde à nouveau avant d'accepter.").into(),
            ));
        }
        if let Some(voulus) = &r.chemins {
            if let Some(c) = voulus.iter().find(|c| !choisis.contains(c)) {
                return Err(introuvable(tr!("La copie n'a pas changé « {c} ».")));
            }
            choisis.retain(|c| voulus.contains(c));
        }
        if choisis.is_empty() {
            return Err(invalide(tr!(
                "Rien à reprendre : la copie n'a rien changé."
            )));
        }
        let nom = place.fiche().nom;
        let auteur = Auteur::agent(crate::chat::Instance::de_cle(&r.cle).agent(), &nom);
        let projet = self.agir_comme(auteur, r.message.clone(), |g| {
            let projet = g.r.racines.travail().to_path_buf();
            let suites = prevoir(g, &place, &nom, &choisis)?;
            if r.essai {
                return Ok((projet, None));
            }
            for (lieu, suite) in suites {
                g.appliquer_suite(&lieu, suite, &place)?;
            }
            Ok((projet, Some((titre(&r.resume), false))))
        })?;
        if r.essai {
            return Ok(choisis);
        }
        for relatif in partis_d_abord(&projet, choisis.clone()) {
            aligner(&projet, &travail, &relatif)?;
            aligner(&projet, &base, &relatif)?;
        }
        self.annoncer_copies();
        Ok(choisis)
    }

    /// Efface une copie, avec ce que l'agent y a fait.
    pub(crate) fn effacer_copie(&self, cle: &str) -> Result<(), Echec> {
        let _seul = verrou(&self.copies);
        self.reglages()?;
        self.jeter(&self.place_existante(cle)?.0);
        self.annoncer_copies();
        Ok(())
    }

    /// Efface les copies dont personne ne se sert plus, sauf si elles ont un
    /// travail à reprendre. `utile` : celle-ci sert-elle encore ?
    pub(crate) fn trier_copies(&self, utile: impl Fn(&str) -> bool) {
        let _seul = verrou(&self.copies);
        let restes = std::fs::read_dir(self.dossier_copies());
        for e in restes.into_iter().flatten().filter_map(Result::ok) {
            if e.file_name().to_string_lossy().starts_with(EN_COURS) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
        for cle in self.cles().into_iter().filter(|c| !utile(c)) {
            let place = Place(self.dossier_copies().join(cle));
            let ecarts = self.ecarts(&place.travail(), &place.base());
            if ecarts.is_ok_and(|e| e.is_empty()) {
                self.jeter(&place.0);
                self.annoncer_copies();
            }
        }
    }

    /// Efface un dossier de copie. Écarté d'abord : à moitié effacé, il ne
    /// passe jamais pour une copie.
    fn jeter(&self, dossier: &Path) {
        let ecarte = self
            .dossier_copies()
            .join(format!("{EN_COURS}{}", binome_core::new_id()));
        if std::fs::rename(dossier, &ecarte).is_ok() {
            // Ce qui résiste partira à la prochaine ouverture du projet.
            let _ = std::fs::remove_dir_all(&ecarte);
        }
    }
}

/// Ce qui n'est plus dans `racine` d'abord, le plus profond en premier : un
/// dossier peut laisser sa place à un fichier.
fn partis_d_abord(racine: &Path, chemins: Vec<String>) -> Vec<String> {
    let (restes, mut partis): (Vec<_>, Vec<_>) =
        chemins.into_iter().partition(|c| est_la(racine, c));
    partis.reverse();
    partis.extend(restes);
    partis
}

/// Ce qui désigne l'état de ces fichiers.
fn sceller(travail: &Path, chemins: &[String]) -> Result<String, Echec> {
    let mut tout = String::new();
    for c in chemins {
        let etat = match lire(travail, c, 0)? {
            Lu::Fichier(f, _) => format!("{} {}", f.taille, f.date),
            _ => "absent".into(),
        };
        tout.push_str(&format!("{c}\n{etat}\n"));
    }
    Ok(empreinte(tout.as_bytes()))
}

/// Ce que devient chaque fichier du projet, sans rien écrire encore : s'il y
/// a un conflit, rien ne change.
fn prevoir(
    g: &Geste,
    place: &Place,
    nom: &str,
    choisis: &[String],
) -> Result<Vec<(Lieu, Suite)>, Echec> {
    let projet = g.r.racines.travail();
    let (travail, base) = (place.travail(), place.base());
    let (mut suites, mut heurts, mut marques) = (Vec::new(), Vec::new(), Vec::new());
    let partent = choisis.iter().filter(|c| !est_la(&travail, c));
    let partent: Vec<&String> = partent.collect();
    for relatif in partis_d_abord(&travail, choisis.to_vec()) {
        if let Ok(Some(t)) = texte(&travail, &relatif)? {
            let avant = texte(&base, &relatif)?.ok().flatten().unwrap_or_default();
            if fusion::marques(&t) > fusion::marques(&avant) {
                marques.push(relatif.clone());
            }
        }
        let lieu = en_ecriture(situer_dans(&g.r.racines, &Racine::Travail, &relatif)?)?;
        if lieu.relatif != relatif || !place_libre(projet, &relatif, &partent) {
            // Un de ses dossiers est devenu un lien, un fichier un dossier…
            heurts.push(relatif);
            continue;
        }
        g.relever(&lieu)?;
        let suite = if disque::pareils(projet, &base, &relatif)? {
            match lire(&travail, &relatif, 0)? {
                Lu::Absent => Some(Suite::Supprimer),
                Lu::Fichier(..) => Some(Suite::Prendre),
                Lu::Autre => {
                    return Err(invalide(tr!(
                        "« {relatif} » n'est plus un fichier dans la copie : Binome ne reprend que des fichiers."
                    )));
                }
            }
        } else if disque::pareils(projet, &travail, &relatif)? {
            Some(Suite::Rien)
        } else {
            reunir(&base, (projet, tr!("le projet")), (&travail, nom), &relatif)?
                .filter(|f| f.conflits == 0)
                .map(|f| Suite::Ecrire(f.texte))
        };
        match suite {
            Some(s) => suites.push((lieu, s)),
            None => heurts.push(relatif),
        }
    }
    if !marques.is_empty() {
        return Err(conflit(tr!(
            "Des conflits restent à régler dans la copie : {}.",
            noms(&marques)
        )));
    }
    if !heurts.is_empty() {
        heurts.sort();
        return Err(conflit(tr!(
            "Le projet a changé au même endroit depuis : {}. Mets d'abord la copie à jour, puis règle les conflits.",
            noms(&heurts)
        )));
    }
    Ok(suites)
}

impl Geste<'_> {
    fn appliquer_suite(&mut self, lieu: &Lieu, s: Suite, place: &Place) -> Result<(), Echec> {
        let travail = &place.travail();
        let relatif = &lieu.relatif;
        match s {
            Suite::Rien => Ok(()),
            Suite::Ecrire(texte) => {
                self.ecrire(lieu, texte.as_bytes())?;
                suivre_execution(&place.base(), travail, &lieu.racine, relatif)
            }
            Suite::Supprimer => {
                retirer(&lieu.racine, relatif, travail)?;
                self.suivre(lieu, None)
            }
            Suite::Prendre => {
                disque::copier(travail, &lieu.racine, relatif)?;
                match disque::lire(&lieu.racine, relatif, MAX_OBJET)? {
                    Lu::Fichier(_, Some(octets)) => self.suivre(lieu, Some(&octets)),
                    _ => self.suivre_gros(lieu),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
