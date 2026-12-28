//! Lire : la liste d'un dossier, un fichier, une image, la recherche, et
//! l'avant et l'après d'une version.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use binome_core::fichiers::{Chemin, Racine, est_image, est_texte, taille_lisible};
use binome_store::versions::{Auteur, Historique, MAX_OBJET, Version, empreinte};
use serde::Serialize;

use super::arbre::{self, Entree, MAX_OUVERT, Sorte};
use super::disque::{self, Fiche, Lu};
use super::{Code, Echec, interdit, introuvable, invalide, mesure};
use crate::fichiers::Racines;

/// Au plus autant de noms, et autant de lignes, dans une recherche.
const MAX_TROUVES: usize = 500;
/// Une ligne trouvée, en caractères.
const MAX_LIGNE: usize = 300;
/// Une recherche s'arrête là.
const DELAI: Duration = Duration::from_secs(5);

/// Où est un fichier, une fois les liens résolus : toujours dans sa racine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Lieu {
    pub(super) racine: PathBuf,
    /// Son vrai chemin dans la racine, sans lien ; vide : la racine.
    pub(super) relatif: String,
    prefixe: String,
    pub(super) ecriture: bool,
}

impl Lieu {
    pub(super) fn chemin(&self) -> String {
        format!("{}{}", self.prefixe, self.relatif)
    }

    pub(super) fn nom(&self) -> &str {
        self.relatif.rsplit('/').next().unwrap_or_default()
    }

    /// Le même lieu, ailleurs dans sa racine.
    pub(super) fn ailleurs(&self, relatif: String) -> Lieu {
        Lieu {
            relatif,
            ..self.clone()
        }
    }

    pub(super) fn ecarte(&self, dossier: bool) -> bool {
        arbre::ecarte(&self.racine, &self.relatif, dossier)
    }
}

/// `.git` ne se lit ni ne s'écrit par ici : ses crochets sont des programmes.
pub(crate) fn refuser_git(relatif: &str) -> Result<(), Echec> {
    if relatif.split('/').any(|n| n.eq_ignore_ascii_case(".git")) {
        return Err(interdit(
            "Le dossier .git ne s'ouvre pas ici : sers-toi de l'onglet Git.",
        ));
    }
    Ok(())
}

/// Le vrai chemin de `relatif` dans la racine ; ce qui n'existe pas encore
/// garde son nom. `None` : un lien mène dehors, ou nulle part.
fn resoudre(racine: &Path, relatif: &str) -> Option<String> {
    let mut reste: Vec<&str> = Vec::new();
    let mut ici = relatif;
    while !ici.is_empty() && racine.join(ici).symlink_metadata().is_err() {
        let (parent, nom) = ici.rsplit_once('/').unwrap_or(("", ici));
        reste.push(nom);
        ici = parent;
    }
    let reel = racine.join(ici).canonicalize().ok()?;
    let reel = reel.strip_prefix(racine).ok()?.to_str()?;
    let morceaux = std::iter::once(reel).chain(reste.into_iter().rev());
    let morceaux: Vec<&str> = morceaux.filter(|m| !m.is_empty()).collect();
    Some(morceaux.join("/"))
}

/// Le lieu d'un chemin de projet (un fichier, ou un dossier).
pub(super) fn situer(racines: &Racines, brut: &str) -> Result<Lieu, Echec> {
    let chemin = Chemin::lire(brut).map_err(invalide)?;
    situer_dans(racines, &chemin.racine, &chemin.relatif)
}

/// Comme [`situer`], pour y écrire.
pub(super) fn situer_pour_ecrire(racines: &Racines, brut: &str) -> Result<Lieu, Echec> {
    en_ecriture(situer(racines, brut)?)
}

pub(super) fn en_ecriture(lieu: Lieu) -> Result<Lieu, Echec> {
    if lieu.ecriture {
        return Ok(lieu);
    }
    Err(interdit(format!(
        "« {} » est dans un dossier en lecture seule.",
        lieu.chemin()
    )))
}

pub(super) fn situer_dans(
    racines: &Racines,
    racine: &Racine,
    relatif: &str,
) -> Result<Lieu, Echec> {
    let (dossier, ecriture) = racines.racine(racine).map_err(interdit)?;
    let prefixe = racine.prefixe();
    let reel = resoudre(dossier, relatif).ok_or_else(|| {
        interdit(format!(
            "« {prefixe}{relatif} » est un lien qui mène hors du projet."
        ))
    })?;
    refuser_git(relatif)?;
    refuser_git(&reel)?;
    Ok(Lieu {
        racine: dossier.to_path_buf(),
        relatif: reel,
        prefixe,
        ecriture,
    })
}

/// Un dossier : vide, le dossier de travail ; `/dossiers/<nom>`, la racine
/// d'un dossier supplémentaire.
fn situer_dossier(racines: &Racines, brut: &str) -> Result<Lieu, Echec> {
    let net = brut.trim().trim_end_matches('/');
    if net.is_empty() || net == "/projet" {
        return situer_dans(racines, &Racine::Travail, "");
    }
    match net.strip_prefix("/dossiers/") {
        Some(nom) if !nom.contains('/') => situer_dans(racines, &Racine::Dossier(nom.into()), ""),
        _ => situer(racines, brut),
    }
}

/// Un fichier, tel que l'interface le montre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Fichier {
    pub(super) chemin: String,
    /// `None` : pas du texte, trop gros, ou supprimé.
    pub(super) texte: Option<String>,
    /// Vide : supprimé.
    pub(super) empreinte: String,
    pub(super) ecriture: bool,
    pub(super) sorte: Option<Sorte>,
    /// Qui l'a changé en dernier.
    pub(super) dernier: Option<Auteur>,
}

impl Fichier {
    pub(crate) fn chemin(&self) -> &str {
        &self.chemin
    }

    pub(crate) fn texte(&self) -> Option<&str> {
        self.texte.as_deref()
    }

    pub(crate) fn empreinte(&self) -> &str {
        &self.empreinte
    }
}

/// L'empreinte d'un contenu lu, comme la mesure la calcule.
pub(super) fn empreinte_de(fiche: &Fiche, octets: Option<&[u8]>) -> String {
    octets.map_or_else(|| mesure::gros(fiche), empreinte)
}

/// Ce que montre un fichier lu ; sans historique, on ne sait pas qui l'a
/// changé.
pub(super) fn montrer(
    h: Option<&Historique>,
    lieu: &Lieu,
    fiche: &Fiche,
    octets: Option<Vec<u8>>,
) -> Result<Fichier, Echec> {
    let chemin = lieu.chemin();
    let empreinte = empreinte_de(fiche, octets.as_deref());
    let mut sorte = arbre::sorte(lieu.nom(), fiche.taille, octets.as_deref().unwrap_or(b"\0"));
    let texte = octets
        .filter(|o| o.len() as u64 <= MAX_OUVERT && est_texte(o))
        .and_then(|o| String::from_utf8(o).ok());
    if sorte == Sorte::Texte && texte.is_none() {
        sorte = Sorte::Binaire;
    }
    let dernier = match h {
        Some(h) => h.versions(Some(&chemin), None, 1)?.pop(),
        None => None,
    };
    Ok(Fichier {
        texte,
        empreinte,
        ecriture: lieu.ecriture,
        sorte: Some(sorte),
        dernier: dernier.map(|v| v.auteur),
        chemin,
    })
}

/// La liste d'un dossier.
#[derive(Debug, Serialize)]
pub(crate) struct Liste {
    entrees: Vec<Entree>,
    tronque: bool,
}

/// Une ligne trouvée.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Ligne {
    chemin: String,
    ligne: usize,
    texte: String,
}

/// Ce qu'une recherche a trouvé.
#[derive(Debug, Default, Serialize)]
pub(crate) struct Trouves {
    noms: Vec<String>,
    lignes: Vec<Ligne>,
    tronque: bool,
}

/// L'avant et l'après d'un fichier dans une version.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Paire {
    pub(crate) avant: Option<String>,
    pub(crate) apres: Option<String>,
    /// Les deux se montrent (ou n'existaient pas).
    pub(super) garde: bool,
}

/// Le type d'une image, pour le navigateur.
fn type_image(nom: &str) -> Option<&'static str> {
    if !est_image(nom) {
        return None;
    }
    mime_guess::from_path(nom).first_raw()
}

impl Code {
    pub(crate) fn lister(&self, dossier: &str) -> Result<Liste, Echec> {
        let r = self.reglages()?;
        let lieu = situer_dossier(&r.racines, dossier)?;
        let (mut entrees, tronque) = arbre::lister(
            &lieu.racine,
            &lieu.relatif,
            &lieu.prefixe,
            lieu.ecriture && r.refus.is_none(),
        )?;
        if lieu.chemin().is_empty() {
            for (racine, _, ecriture) in r.racines.toutes() {
                if let Racine::Dossier(nom) = racine {
                    entrees.push(Entree {
                        chemin: format!("/dossiers/{nom}"),
                        nom,
                        dossier: true,
                        ecriture: ecriture && r.refus.is_none(),
                        taille: 0,
                        sorte: None,
                    });
                }
            }
        }
        Ok(Liste { entrees, tronque })
    }

    pub(crate) fn fichier(&self, chemin: &str) -> Result<Fichier, Echec> {
        let r = self.reglages()?;
        let lieu = situer(&r.racines, chemin)?;
        let (fiche, octets) = lire(&lieu)?;
        // La première mesure d'un gros dossier est longue : ouvrir un fichier
        // ne l'attend pas.
        let mut f = if self.occupe() {
            montrer(None, &lieu, &fiche, octets)?
        } else {
            self.avec(|h| montrer(Some(h), &lieu, &fiche, octets))?
        };
        f.ecriture &= r.refus.is_none();
        Ok(f)
    }

    /// Les octets d'une image et son type.
    pub(crate) fn image(&self, chemin: &str) -> Result<(&'static str, Vec<u8>), Echec> {
        let r = self.reglages()?;
        let lieu = situer(&r.racines, chemin)?;
        let sorte = type_image(lieu.nom())
            .ok_or_else(|| invalide(format!("« {chemin} » n'est pas une image.")))?;
        match lire(&lieu)? {
            (_, Some(octets)) => Ok((sorte, octets)),
            (fiche, None) => Err(Echec::Refus(
                StatusCode::PAYLOAD_TOO_LARGE,
                format!(
                    "Image trop grosse ({}) : {} au plus.",
                    taille_lisible(fiche.taille),
                    taille_lisible(MAX_OBJET)
                ),
            )),
        }
    }

    pub(crate) fn chercher(&self, q: &str, casse: bool) -> Result<Trouves, Echec> {
        let r = self.reglages()?;
        chercher(&r.racines, q, casse, Instant::now() + DELAI)
    }

    pub(crate) fn versions(
        &self,
        chemin: Option<&str>,
        avant: Option<i64>,
        limite: usize,
    ) -> Result<Vec<Version>, Echec> {
        // Un fichier disparu, ou d'un dossier retiré, garde ses versions.
        let chemin = match chemin.filter(|c| !c.is_empty()) {
            Some(c) => Some(Chemin::lire(c).map_err(invalide)?.texte()),
            None => None,
        };
        self.avec(|h| Ok(h.versions(chemin.as_deref(), avant, limite)?))
    }

    pub(crate) fn paire(&self, version: i64, chemin: &str) -> Result<Paire, Echec> {
        let chemin = Chemin::lire(chemin).map_err(invalide)?.texte();
        self.avec(|h| {
            let traces = h.traces(version)?;
            let t = traces
                .iter()
                .find(|t| t.chemin == chemin)
                .ok_or_else(|| introuvable("Cette version n'a pas changé ce fichier."))?;
            let texte = |e: &Option<String>| match e {
                Some(e) => mesure::texte(h, e),
                None => Ok(None),
            };
            let (avant, apres) = (texte(&t.avant)?, texte(&t.apres)?);
            Ok(Paire {
                garde: avant.is_some() == t.avant.is_some() && apres.is_some() == t.apres.is_some(),
                avant,
                apres,
            })
        })
    }
}

/// Lit un fichier qui doit exister.
fn lire(lieu: &Lieu) -> Result<(Fiche, Option<Vec<u8>>), Echec> {
    match disque::lire(&lieu.racine, &lieu.relatif, MAX_OBJET)? {
        Lu::Fichier(fiche, octets) => Ok((fiche, octets)),
        Lu::Absent => Err(introuvable(format!(
            "Fichier introuvable : « {} ».",
            lieu.chemin()
        ))),
        Lu::Autre => Err(invalide(format!(
            "« {} » n'est pas un fichier.",
            lieu.chemin()
        ))),
    }
}

fn chercher(racines: &Racines, q: &str, casse: bool, fin: Instant) -> Result<Trouves, Echec> {
    let mut out = Trouves::default();
    if q.trim().is_empty() {
        return Ok(out);
    }
    let plier = |t: &str| {
        if casse {
            t.to_string()
        } else {
            t.to_lowercase()
        }
    };
    let q = plier(q);
    for (racine, dossier, _) in racines.toutes() {
        // Un dossier illisible n'empêche pas de chercher ailleurs.
        let Ok(arbre) = arbre::parcourir(dossier, "") else {
            continue;
        };
        out.tronque |= arbre.tronque;
        for relatif in arbre.fichiers.keys() {
            let chemin = format!("{}{relatif}", racine.prefixe());
            if plier(relatif).contains(&q) {
                if out.noms.len() == MAX_TROUVES {
                    out.tronque = true;
                } else {
                    out.noms.push(chemin.clone());
                }
            }
            if out.lignes.len() > MAX_TROUVES {
                continue;
            }
            if fin.saturating_duration_since(Instant::now()).is_zero() {
                out.tronque = true;
                return Ok(out);
            }
            let Ok(Lu::Fichier(_, Some(octets))) = disque::lire(dossier, relatif, MAX_OUVERT)
            else {
                continue;
            };
            if !est_texte(&octets) {
                continue;
            }
            let texte = String::from_utf8_lossy(&octets);
            let lignes = texte.lines().enumerate();
            let trouvees = lignes.filter(|(_, l)| plier(l).contains(&q));
            // Une de plus que permis, pour savoir s'il en reste.
            let place = (MAX_TROUVES + 1).saturating_sub(out.lignes.len());
            out.lignes.extend(trouvees.take(place).map(|(n, l)| Ligne {
                chemin: chemin.clone(),
                ligne: n + 1,
                texte: autour(l, &q, casse),
            }));
        }
    }
    out.tronque |= out.lignes.len() > MAX_TROUVES;
    out.lignes.truncate(MAX_TROUVES);
    Ok(out)
}

/// Une ligne trop longue : le morceau où se trouve `q`.
fn autour(ligne: &str, q: &str, casse: bool) -> String {
    let ligne = ligne.trim_end();
    if ligne.chars().count() <= MAX_LIGNE {
        return ligne.to_string();
    }
    let plie = if casse {
        ligne.into()
    } else {
        ligne.to_lowercase()
    };
    let avant = plie.find(q).map_or(0, |i| plie[..i].chars().count());
    let debut = avant.saturating_sub(MAX_LIGNE / 3);
    ligne.chars().skip(debut).take(MAX_LIGNE).collect()
}

#[cfg(test)]
mod tests;
