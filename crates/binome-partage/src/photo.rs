//! Photographier un dossier : ses fichiers entrent dans le dépôt, d'un seul
//! passage. Seul ce qui a changé se relit.

use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use super::*;
use crate::disque::Trouve;
use crate::git::Import;

/// Un fichier changé il y a moins longtemps peut changer encore sans que sa
/// date bouge : on le relira. En secondes.
const RECENT: i64 = 2;
/// Une valeur du coffre plus courte se trouve partout par hasard.
const SECRET_MIN: usize = 6;
/// Le commit en cours, le temps d'en lire l'id.
const EN_COURS: &str = "refs/en-cours";

/// Un fichier déjà lu : tel qu'il était, et ce qu'il contenait.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Vu {
    /// Taille, numéro, droits, et date de changement (que rien n'antidate).
    fiche: [i64; 5],
    id: String,
}

/// Ce qu'on retient d'une photo à l'autre.
#[derive(Default)]
pub(crate) struct Memoire {
    vus: HashMap<PathBuf, HashMap<String, Vu>>,
    secrets: Vec<String>,
}

impl Memoire {
    pub(crate) fn taire(&mut self, mut secrets: Vec<String>) {
        secrets.retain(|s| s.len() >= SECRET_MIN);
        if secrets != self.secrets {
            self.secrets = secrets;
            self.vus.clear();
        }
    }

    /// Combien de fichiers de ce dossier ne se reliront pas.
    #[cfg(test)]
    pub(crate) fn combien(&self, dossier: &Path) -> usize {
        self.vus.get(dossier).map_or(0, HashMap::len)
    }

    /// Fait croire que `a` contient ce que contient `b`.
    #[cfg(test)]
    pub(crate) fn fausser(&mut self, dossier: &Path, a: &str, b: &str) -> bool {
        let vus = self.vus.get_mut(dossier).expect("déjà lu");
        let id = vus[b].id.clone();
        vus.get_mut(a).map(|v| v.id = id).is_some()
    }
}

pub(crate) struct Photo {
    pub(crate) commit: String,
    pub(crate) ecarts: Vec<Ecart>,
}

/// L'id que Git donne à un contenu.
pub(crate) fn id_de(octets: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(format!("blob {}\0", octets.len()));
    h.update(octets);
    h.finalize().iter().map(|o| format!("{o:02x}")).collect()
}

/// Ce fichier, changé à la seconde `change`, l'a-t-il été depuis assez
/// longtemps pour s'y fier ?
fn est_calme(change: i64, la: i64) -> bool {
    la.saturating_sub(change) > RECENT
}

fn maintenant() -> i64 {
    let la = SystemTime::now().duration_since(UNIX_EPOCH);
    la.unwrap_or_default().as_secs() as i64
}

fn ouvert<'a>(import: &'a mut Option<Import>, git: &Git) -> Result<&'a mut Import, Echec> {
    if import.is_none() {
        *import = Some(Import::ouvrir(git)?);
    }
    Ok(import.as_mut().expect("ouvert à l'instant"))
}

/// Un chemin tel que `fast-import` le lit.
fn entre_guillemets(chemin: &str) -> String {
    // Ni `\`, ni caractère de contrôle : `chemin_sur` les écarte.
    format!("\"{}\"", chemin.replace('"', "\\\""))
}

impl Tenu<'_> {
    /// Un commit de ce que contient `dossier`. Le premier parent sert de
    /// socle : ce qui ne part pas y garde sa dernière version, au lieu de
    /// passer pour effacé. `dernier` : la photo d'avant. Rien n'a changé
    /// depuis elle, ou depuis le socle : elle ressert.
    pub(crate) fn photographier(
        &mut self,
        dossier: &Path,
        parents: &[&str],
        dernier: Option<&str>,
        message: &str,
    ) -> Result<Photo, Echec> {
        let socle = match parents.first() {
            Some(p) => self.arbre(p)?,
            None => Arbre::new(),
        };
        let dernier = match dernier {
            Some(c) => Some((c, self.arbre(c)?)),
            None => None,
        };
        let mut presents: HashSet<String> = dernier
            .iter()
            .flat_map(|(_, a)| a.values())
            .chain(socle.values())
            .map(|e| e.id.clone())
            .collect();
        let avant = self.memoire.vus.remove(dossier).unwrap_or_default();
        let mut vus = HashMap::new();
        // Ouvert au premier contenu neuf : abandonné, il laisse un fichier
        // derrière lui jusqu'au prochain ménage.
        let mut import = None;
        let git = self.git;
        let mut arbre = Arbre::new();
        let mut total = 0u64;
        let debut = maintenant();
        let (limites, secrets) = (self.limites, &self.memoire.secrets);
        let mut ecarts = parcours::parcourir(dossier, &mut |chemin, trouve| {
            let (sorte, taille, fiche, octets) = match trouve {
                Trouve::Lien(cible) if parcours::lien_sur(chemin, &cible) => {
                    (Sorte::Lien, cible.len() as u64, None, Some(cible))
                }
                Trouve::Fichier(f, s) => {
                    let m = f.metadata()?;
                    let sorte = if disque::est_executable(&s) {
                        Sorte::Executable
                    } else {
                        Sorte::Fichier
                    };
                    let fiche = [
                        m.size() as i64,
                        m.ino() as i64,
                        i64::from(m.mode()),
                        m.ctime(),
                        m.ctime_nsec(),
                    ];
                    let deja = avant
                        .get(chemin)
                        .is_some_and(|vu| vu.fiche == fiche && presents.contains(&vu.id));
                    let octets = if deja {
                        None
                    } else {
                        match disque::lire(f, limites.fichier)? {
                            None => return Ok(Some(Motif::TropGros)),
                            lus => lus,
                        }
                    };
                    (sorte, m.len(), Some(fiche), octets)
                }
                _ => return Ok(Some(Motif::Lien)),
            };
            let id = match &octets {
                None => avant[chemin].id.clone(),
                Some(octets) => {
                    let dit = |s: &String| memchr::memmem::find(octets, s.as_bytes()).is_some();
                    if secrets.iter().any(dit) {
                        return Ok(Some(Motif::Secret));
                    }
                    id_de(octets)
                }
            };
            total += taille;
            if total > limites.total {
                return Err(Echec::TropGros(total));
            }
            if let Some(octets) = &octets
                && presents.insert(id.clone())
            {
                ouvert(&mut import, git)?.donner("blob\n", octets)?;
            }
            if let Some(fiche) = fiche.filter(|f| est_calme(f[3], debut)) {
                let id = id.clone();
                vus.insert(chemin.to_string(), Vu { fiche, id });
            }
            arbre.insert(chemin.to_string(), Entree { sorte, id });
            Ok(None)
        })?;
        ecarts.sort();
        garder_les_ecarts(&mut arbre, &socle, &ecarts);
        self.memoire.vus.insert(dossier.to_path_buf(), vus);
        if let [seul] = parents
            && arbre == socle
        {
            let commit = seul.to_string();
            return Ok(Photo { commit, ecarts });
        }
        if let Some((commit, d)) = &dernier
            && arbre == *d
            && self.parents(commit)? == parents
        {
            let commit = commit.to_string();
            return Ok(Photo { commit, ecarts });
        }
        let tete = format!("commit {EN_COURS}\ncommitter Binome <binome@localhost> now\n");
        let mut import = match import {
            Some(i) => i,
            None => Import::ouvrir(git)?,
        };
        import.donner(&tete, message.as_bytes())?;
        for p in parents {
            import.ecrire(format!("merge {p}\n").as_bytes())?;
        }
        import.ecrire(b"deleteall\n")?;
        for (chemin, e) in &arbre {
            let ligne = format!(
                "M {} {} {}\n",
                e.sorte.mode(),
                e.id,
                entre_guillemets(chemin)
            );
            import.ecrire(ligne.as_bytes())?;
        }
        import.finir()?;
        let commit = self.git.ligne(&["rev-parse", "--verify", EN_COURS])?;
        Ok(Photo { commit, ecarts })
    }

    fn parents(&self, commit: &str) -> Result<Vec<String>, Echec> {
        let tous = self.git.ligne(&["rev-parse", &format!("{commit}^@")])?;
        Ok(tous.lines().map(String::from).collect())
    }
}

/// Ce qui ne part pas, mais que le socle avait, y reste tel quel.
fn garder_les_ecarts(arbre: &mut Arbre, socle: &Arbre, ecarts: &[Ecart]) {
    for e in ecarts {
        let dessous = format!("{}/", e.chemin);
        for (chemin, entree) in socle {
            if *chemin == e.chemin || chemin.starts_with(&dessous) {
                arbre.insert(chemin.clone(), entree.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_change_is_not_trusted() {
        assert!(!est_calme(100, 100) && !est_calme(100, 102));
        assert!(est_calme(100, 103));
        assert!(!est_calme(200, 100), "une horloge qui recule");
    }

    #[test]
    fn the_id_is_the_one_of_git() {
        let vide = "473a0f4c3be8a93681a267e3b1e9a7dcda1185436fe141f7749120a303721813";
        assert_eq!(id_de(b""), vide);
    }
}
