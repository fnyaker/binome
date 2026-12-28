//! Ce que des dossiers prennent sur le disque (voir `docs/entretien.md` § 1).
//!
//! Un fichier que plusieurs dossiers se partagent par un lien physique (les
//! sauvegardes) n'est compté qu'une fois, et n'est rendu que si tous ses noms
//! partent ensemble. Aucun lien symbolique n'est suivi.

use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

/// La place d'un ensemble de dossiers, en octets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Poids {
    pub octets: u64,
    /// Ce que le disque retrouve si l'ensemble s'efface.
    pub rendus: u64,
}

/// Pèse ces dossiers (ou fichiers) ensemble ; un absent ne pèse rien.
pub fn peser(chemins: &[PathBuf]) -> Poids {
    // Par fichier du disque : sa taille, ses noms, et ceux vus ici.
    let mut vus: HashMap<(u64, u64), (u64, u64, u64)> = HashMap::new();
    for chemin in chemins {
        for m in walkdir::WalkDir::new(chemin)
            .into_iter()
            .flatten()
            .filter_map(|e| e.metadata().ok())
            .filter(|m| m.is_file())
        {
            vus.entry((m.dev(), m.ino()))
                .or_insert((m.len(), m.nlink(), 0))
                .2 += 1;
        }
    }
    vus.values()
        .fold(Poids::default(), |p, (taille, noms, ici)| Poids {
            octets: p.octets + taille,
            rendus: p.rendus + if ici == noms { *taille } else { 0 },
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_shared_file_counts_once_and_is_freed_with_its_last_name() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        fs::create_dir_all(a.join("sous")).unwrap();
        fs::create_dir_all(&b).unwrap();
        fs::write(a.join("sous/commun"), [0; 100]).unwrap();
        fs::write(a.join("seul"), [0; 7]).unwrap();
        fs::hard_link(a.join("sous/commun"), b.join("commun")).unwrap();
        // Un lien ne fait pas peser ce qu'il montre.
        std::os::unix::fs::symlink(a.join("seul"), b.join("lien")).unwrap();
        std::os::unix::fs::symlink(&a, b.join("dossier")).unwrap();
        let p = |octets, rendus| Poids { octets, rendus };
        assert_eq!(peser(std::slice::from_ref(&a)), p(107, 7));
        assert_eq!(peser(std::slice::from_ref(&b)), p(100, 0));
        assert_eq!(peser(&[a, b]), p(107, 107));
        assert_eq!(peser(&[d.path().join("rien")]), p(0, 0));
    }
}
