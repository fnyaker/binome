//! Poser des fichiers dans un dossier, sans rien écraser que le dépôt ne
//! connaisse déjà.

use std::io::ErrorKind;

use super::*;
use crate::disque::Trouve;

/// Ce qu'il y a vraiment à un chemin.
enum Etat {
    Rien,
    Connu(Entree),
    Dossier,
    /// Un fichier trop gros, un tube, ou un chemin barré.
    Autre,
}

fn etat(dossier: &Path, chemin: &str, max: u64) -> Result<Etat, Echec> {
    let trouve = match disque::chercher(dossier, chemin) {
        Err(e) if e.kind() == ErrorKind::NotADirectory => return Ok(Etat::Autre),
        autre => autre?,
    };
    let (sorte, octets) = match trouve {
        Trouve::Rien => return Ok(Etat::Rien),
        Trouve::Dossier => return Ok(Etat::Dossier),
        Trouve::Autre => return Ok(Etat::Autre),
        Trouve::Lien(cible) => (Sorte::Lien, cible),
        Trouve::Fichier(f, s) => {
            let Some(octets) = disque::lire(f, max)? else {
                return Ok(Etat::Autre);
            };
            let sorte = if disque::est_executable(&s) {
                Sorte::Executable
            } else {
                Sorte::Fichier
            };
            (sorte, octets)
        }
    };
    let id = photo::id_de(&octets);
    Ok(Etat::Connu(Entree { sorte, id }))
}

/// Ce dossier partira-t-il avec ses fichiers ? Un dossier vide, lui, reste.
fn se_videra(dossier: &Path, chemin: &str, partent: &BTreeSet<&str>) -> bool {
    std::fs::read_dir(dossier.join(chemin)).is_ok_and(|liste| {
        let mut liste = liste.peekable();
        liste.peek().is_some()
            && liste.all(|e| {
                e.is_ok_and(|e| {
                    let sous = format!("{chemin}/{}", e.file_name().to_string_lossy());
                    match e.file_type() {
                        Ok(t) if t.is_dir() => se_videra(dossier, &sous, partent),
                        _ => partent.contains(sous.as_str()),
                    }
                })
            })
    })
}

impl Tenu<'_> {
    /// Fait passer un dossier de `avant` à `apres`, et rend ce qui a changé.
    /// Tout est vérifié d'abord : un fichier qui n'est pas dans l'état
    /// `avant`, et rien n'est touché.
    pub(crate) fn poser(
        &self,
        dossier: &Path,
        avant: &Arbre,
        apres: &Arbre,
    ) -> Result<Vec<String>, Echec> {
        let changes = ecarts_entre(avant, apres);
        let partent: BTreeSet<&str> = changes
            .iter()
            .map(String::as_str)
            .filter(|c| avant.contains_key(*c))
            .collect();
        let sous_un_partant =
            |c: &str| c.match_indices('/').any(|(i, _)| partent.contains(&c[..i]));
        let (mut a_faire, mut occupes) = (Vec::new(), Vec::new());
        for chemin in &changes {
            let voulu = apres.get(chemin);
            let libre = match etat(dossier, chemin, self.limites.fichier)? {
                Etat::Connu(e) if Some(&e) == voulu => continue,
                Etat::Rien if voulu.is_none() => continue,
                Etat::Connu(e) => avant.get(chemin) == Some(&e),
                Etat::Rien => !avant.contains_key(chemin),
                Etat::Dossier => {
                    !avant.contains_key(chemin) && se_videra(dossier, chemin, &partent)
                }
                Etat::Autre => sous_un_partant(chemin),
            };
            if libre {
                a_faire.push(chemin);
            } else {
                occupes.push(chemin.clone());
            }
        }
        if !occupes.is_empty() {
            return Err(Echec::Occupe(occupes));
        }
        // D'abord ce qui part : un dossier peut prendre la place d'un fichier.
        for chemin in &a_faire {
            let lien = |a: &Arbre| a.get(*chemin).is_some_and(|e| e.sorte == Sorte::Lien);
            if avant.contains_key(*chemin) && (!apres.contains_key(*chemin) || lien(apres)) {
                disque::supprimer(dossier, chemin)?;
                disque::ranger(dossier, chemin);
            }
        }
        let a_ecrire: Vec<(&String, &Entree)> = a_faire
            .iter()
            .filter_map(|c| Some((*c, apres.get(*c)?)))
            .collect();
        let ids: Vec<&str> = a_ecrire.iter().map(|(_, e)| e.id.as_str()).collect();
        self.git.contenus(&ids, |i, octets| {
            let (chemin, entree) = a_ecrire[i];
            match entree.sorte {
                Sorte::Lien if !parcours::lien_sur(chemin, &octets) => {
                    return Err(Echec::Refuse(chemin.clone()));
                }
                Sorte::Lien => disque::lier(dossier, chemin, &octets)?,
                sorte => {
                    disque::ecrire(dossier, chemin, &octets, sorte == Sorte::Executable)?;
                }
            }
            Ok(())
        })?;
        Ok(changes)
    }
}
