//! Mesurer les racines en écriture : ce qui a changé depuis la dernière fois.
//! Un fichier de même taille et de même date n'est pas relu ; un gros dossier
//! se mesure donc vite. Rien ici ne décide à qui revient un changement.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use binome_core::fichiers::est_texte;
use binome_store::StoreError;
use binome_store::versions::{Connu, Historique, MAX_OBJET, Trace, empreinte};

use super::arbre;
use super::disque::{self, Lu};
use super::fusion;
use crate::fichiers::Racines;

/// Un texte plus gros est noté sans que son contenu soit gardé.
pub(crate) const MAX_TEXTE: usize = 1024 * 1024;
/// Un fichier changé juste avant d'être lu peut l'être encore sans que sa
/// date bouge : il sera relu la prochaine fois.
const FRAIS: i64 = 50_000_000;
/// L'empreinte d'un fichier changé avant d'avoir pu être lu.
const INCONNUE: &str = "inconnue";

/// Une date, en nanosecondes depuis 1970.
pub(crate) fn nanos(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_nanos()).unwrap_or(i64::MAX))
}

/// La date à retenir d'un fichier lu à `lu_a` ; 0 : il faudra le relire.
fn date_sure(date: i64, lu_a: i64) -> i64 {
    if lu_a.saturating_sub(date) > FRAIS {
        date
    } else {
        0
    }
}

/// Le contenu de ce fichier se garde-t-il ?
pub(crate) fn se_garde(octets: &[u8]) -> bool {
    octets.len() <= MAX_TEXTE || !est_texte(octets)
}

/// L'empreinte d'un fichier trop gros pour être lu.
pub(crate) fn gros(fiche: &disque::Fiche) -> String {
    format!("gros-{}-{}", fiche.taille, fiche.date)
}

/// L'état d'un fichier du disque, son contenu gardé s'il reste de la `place`
/// (en octets). `None` : il n'existe pas (ou n'est pas un fichier).
pub(crate) fn etat(
    h: &Historique,
    racine: &Path,
    relatif: &str,
    place: &mut u64,
) -> Result<Option<Connu>, StoreError> {
    let lu_a = nanos(SystemTime::now());
    let (fiche, octets) = match disque::lire(racine, relatif, MAX_OBJET)? {
        Lu::Absent | Lu::Autre => return Ok(None),
        Lu::Fichier(f, o) => (f, o),
    };
    let empreinte = match octets {
        // Trop gros pour être lu : sa taille et sa date le désignent.
        None => gros(&fiche),
        Some(octets) => {
            let e = empreinte(&octets);
            if *place > 0 && se_garde(&octets) {
                *place = place.saturating_sub(h.garder(&e, &octets)?);
            }
            e
        }
    };
    Ok(Some(Connu {
        taille: fiche.taille,
        date: date_sure(fiche.date, lu_a),
        empreinte,
    }))
}

/// Un contenu gardé, si c'est du texte.
pub(crate) fn texte(h: &Historique, empreinte: &str) -> Result<Option<String>, StoreError> {
    let octets = h.contenu(empreinte)?.filter(|o| est_texte(o));
    Ok(octets.and_then(|o| String::from_utf8(o).ok()))
}

/// Les lignes ajoutées et retirées d'une empreinte à l'autre ; (0, 0) si l'une
/// n'est pas un texte gardé.
pub(crate) fn lignes(
    h: &Historique,
    avant: Option<&str>,
    apres: Option<&str>,
) -> Result<(u32, u32), StoreError> {
    let lire = |e: Option<&str>| match e {
        None => Ok(Some(String::new())),
        Some(e) => texte(h, e),
    };
    Ok(match (lire(avant)?, lire(apres)?) {
        (Some(a), Some(b)) => fusion::compter(&a, &b),
        _ => (0, 0),
    })
}

/// Retient l'état `neuf` d'un fichier. Rend ce qui a changé, si c'est le cas.
pub(crate) fn retenir(
    h: &Historique,
    chemin: &str,
    connu: Option<&Connu>,
    neuf: Option<&Connu>,
) -> Result<Option<Trace>, StoreError> {
    match neuf {
        Some(n) => h.retenir(chemin, n)?,
        None => h.oublier(chemin)?,
    }
    let (avant, apres) = (
        connu.map(|c| c.empreinte.as_str()),
        neuf.map(|c| c.empreinte.as_str()),
    );
    if avant == apres {
        return Ok(None);
    }
    let (plus, moins) = lignes(h, avant, apres)?;
    Ok(Some(Trace {
        chemin: chemin.into(),
        avant: avant.map(String::from),
        apres: apres.map(String::from),
        plus,
        moins,
    }))
}

/// Ce qu'une mesure regarde.
pub(crate) struct Regard<'a> {
    pub(crate) racines: &'a Racines,
    /// La place des versions, en octets ; 0 : ne rien mesurer.
    pub(crate) limite: u64,
    /// Un fichier changé à partir de cette date attendra la prochaine mesure.
    pub(crate) jusqua: &'a dyn Fn() -> Option<i64>,
    /// Ces fichiers attendront la prochaine mesure.
    pub(crate) laisser: &'a dyn Fn(&str) -> bool,
}

/// Mesure toutes les racines en écriture. La première mesure d'un dossier
/// retient tout sans rien dire de changé. À faire dans un
/// [`lot`](Historique::lot) : l'état retenu et les versions vont ensemble.
pub(crate) fn mesurer(h: &Historique, r: &Regard) -> Result<Vec<Trace>, StoreError> {
    if r.limite == 0 {
        h.purger(0)?;
        return Ok(Vec::new());
    }
    let ecrites: Vec<_> = r.racines.toutes();
    let ecrites: Vec<(String, &Path)> = ecrites
        .into_iter()
        .filter(|(_, _, ecriture)| *ecriture)
        .map(|(racine, chemin, _)| (racine.prefixe(), chemin))
        .collect();
    for ancienne in h.racines()? {
        if !ecrites.iter().any(|(p, _)| *p == ancienne) {
            h.oublier_racine(&ancienne)?;
        }
    }
    let mut traces = Vec::new();
    for (prefixe, chemin) in &ecrites {
        // Un dossier illisible n'empêche pas de mesurer les autres.
        match mesurer_racine(h, r, prefixe, chemin) {
            Err(StoreError::Io(e)) => {
                tracing::debug!(chemin = %chemin.display(), "mesure impossible : {e}");
            }
            autre => traces.extend(autre?),
        }
    }
    Ok(traces)
}

fn mesurer_racine(
    h: &Historique,
    r: &Regard,
    prefixe: &str,
    racine: &Path,
) -> Result<Vec<Trace>, StoreError> {
    let arbre = arbre::parcourir(racine, "")?;
    let neuve = h.poser_racine(prefixe, &racine.to_string_lossy())?;
    let connus = h.connus(prefixe)?;
    let mut place = if neuve { r.limite / 2 } else { r.limite };
    let mut changes: Vec<(&String, String, disque::Fiche)> = arbre
        .fichiers
        .iter()
        .map(|(relatif, fiche)| (relatif, format!("{prefixe}{relatif}"), *fiche))
        .filter(|(_, chemin, fiche)| {
            connus
                .get(chemin)
                .is_none_or(|c| (c.taille, c.date) != (fiche.taille, fiche.date))
        })
        .collect();
    // S'il n'y a pas la place de tout garder, les petits fichiers d'abord : ce
    // sont ceux que l'on écrit.
    changes.sort_by_key(|(_, _, f)| f.taille);
    let mut traces = Vec::new();
    for (relatif, chemin, fiche) in changes {
        let connu = connus.get(&chemin);
        if (r.laisser)(&chemin) {
            continue;
        }
        let neuf = if (r.jusqua)().is_some_and(|j| fiche.date >= j) {
            None
        } else {
            match etat(h, racine, relatif, &mut place) {
                // Illisible : on ne sait rien de plus qu'avant.
                Err(StoreError::Io(_)) | Ok(None) => continue,
                autre => autre?,
            }
        };
        match (neuf, connu) {
            (Some(neuf), _) => {
                let trace = retenir(h, &chemin, connu, Some(&neuf))?;
                traces.extend(trace.filter(|_| connu.is_some() || !neuve));
            }
            // Changé avant d'avoir pu être lu une première fois : on saura au
            // moins qu'il existait.
            (None, None) if neuve => h.retenir(&chemin, &inconnu())?,
            (None, _) => {}
        }
    }
    if !arbre.tronque {
        traces.extend(disparus(h, r, prefixe, racine, &connus, &arbre)?);
    }
    traces.sort_by(|a, b| a.chemin.cmp(&b.chemin));
    Ok(traces)
}

fn inconnu() -> Connu {
    Connu {
        taille: 0,
        date: 0,
        empreinte: INCONNUE.into(),
    }
}

/// Les fichiers connus que le parcours n'a plus vus : supprimés, ou écartés
/// depuis par `.gitignore` (alors on les oublie sans rien dire).
fn disparus(
    h: &Historique,
    r: &Regard,
    prefixe: &str,
    racine: &Path,
    connus: &BTreeMap<String, Connu>,
    arbre: &arbre::Arbre,
) -> Result<Vec<Trace>, StoreError> {
    let mut traces = Vec::new();
    for (chemin, connu) in connus {
        let relatif = &chemin[prefixe.len()..];
        if arbre.fichiers.contains_key(relatif) || (r.laisser)(chemin) {
            continue;
        }
        if existe(racine, relatif)? {
            h.oublier(chemin)?;
        } else {
            traces.extend(retenir(h, chemin, Some(connu), None)?);
        }
    }
    Ok(traces)
}

fn existe(racine: &Path, relatif: &str) -> io::Result<bool> {
    Ok(matches!(disque::lire(racine, relatif, 0)?, Lu::Fichier(..)))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::PathBuf;
    use std::time::Duration;

    use binome_store::versions::Genre;

    use super::*;

    struct Banc {
        _d: tempfile::TempDir,
        travail: PathBuf,
        docs: PathBuf,
        h: Historique,
        limite: u64,
    }

    impl Banc {
        fn new() -> Banc {
            let d = tempfile::tempdir().unwrap();
            let (travail, docs) = (d.path().join("travail"), d.path().join("docs"));
            std::fs::create_dir_all(&travail).unwrap();
            std::fs::create_dir_all(&docs).unwrap();
            let h = Historique::ouvrir(&d.path().join("versions")).unwrap();
            Banc {
                _d: d,
                travail,
                docs,
                h,
                limite: 10_000_000,
            }
        }

        fn ecrire(&self, chemin: &str, octets: impl AsRef<[u8]>) {
            let p = self.travail.join(chemin);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, octets).unwrap();
        }

        fn mesurer_avec(
            &self,
            docs_ecriture: bool,
            jusqua: Option<i64>,
            laisser: &str,
        ) -> Vec<(String, Genre, u32, u32)> {
            let dossiers = [("Docs".to_string(), self.docs.clone(), docs_ecriture)];
            let racines = Racines::nouvelles(&self.travail, &dossiers).unwrap();
            let regard = Regard {
                racines: &racines,
                limite: self.limite,
                jusqua: &|| jusqua,
                laisser: &|c| c == laisser,
            };
            mesurer(&self.h, &regard)
                .unwrap()
                .iter()
                .map(|t| (t.chemin.clone(), t.genre(), t.plus, t.moins))
                .collect()
        }

        fn mesurer(&self) -> Vec<(String, Genre, u32, u32)> {
            self.mesurer_avec(true, None, "")
        }

        /// Attend que la date des fichiers écrits soit sûre, puis la retient.
        fn reposer(&self) {
            std::thread::sleep(Duration::from_millis(80));
            assert!(self.mesurer().is_empty());
        }
    }

    fn t(chemin: &str, genre: Genre, plus: u32, moins: u32) -> (String, Genre, u32, u32) {
        (chemin.into(), genre, plus, moins)
    }

    #[test]
    fn the_first_measure_says_nothing_then_each_change_is_seen_once() {
        let b = Banc::new();
        b.ecrire("a.rs", "un\ndeux\n");
        b.ecrire("perdu.rs", "x\n");
        std::fs::write(b.docs.join("n.md"), "n\n").unwrap();
        assert!(b.mesurer().is_empty());
        assert!(b.mesurer().is_empty());
        b.ecrire("a.rs", "un\nDEUX\ntrois\n");
        b.ecrire("neuf/b.rs", "b\n");
        b.ecrire("bin", b"a\0b");
        std::fs::remove_file(b.travail.join("perdu.rs")).unwrap();
        std::fs::write(b.docs.join("n.md"), "n\nm\n").unwrap();
        assert_eq!(
            b.mesurer(),
            [
                t("a.rs", Genre::Modifie, 2, 1),
                t("bin", Genre::Cree, 0, 0),
                t("neuf/b.rs", Genre::Cree, 1, 0),
                t("perdu.rs", Genre::Supprime, 0, 1),
                t("/dossiers/Docs/n.md", Genre::Modifie, 1, 0),
            ]
        );
        assert!(b.mesurer().is_empty());
        // L'avant et l'après sont gardés.
        let c = b.h.connu("a.rs").unwrap().unwrap();
        assert_eq!(
            texte(&b.h, &c.empreinte).unwrap().unwrap(),
            "un\nDEUX\ntrois\n"
        );
        assert!(b.h.garde(&empreinte(b"un\ndeux\n")).unwrap());
        assert_eq!(texte(&b.h, &empreinte(b"a\0b")).unwrap(), None);
        assert!(b.h.garde(&empreinte(b"a\0b")).unwrap());
    }

    #[test]
    fn an_unchanged_file_is_not_read_again() {
        let b = Banc::new();
        b.ecrire("a", "un");
        b.mesurer();
        b.reposer();
        let c = b.h.connu("a").unwrap().unwrap();
        assert!(c.date > 0);
        // On fausse ce qu'on sait de lui : s'il était relu, on le verrait.
        let faux = Connu {
            empreinte: "autre".into(),
            ..c.clone()
        };
        b.h.retenir("a", &faux).unwrap();
        assert!(b.mesurer().is_empty());
        // Même contenu réécrit : relu, mais rien n'a changé.
        b.h.retenir("a", &c).unwrap();
        b.ecrire("a", "un");
        assert!(b.mesurer().is_empty());
        // Même taille, autre contenu.
        b.ecrire("a", "de");
        assert_eq!(b.mesurer(), [t("a", Genre::Modifie, 1, 1)]);
    }

    #[test]
    fn a_fresh_date_is_not_trusted() {
        assert_eq!(date_sure(1000, 1000 + FRAIS), 0);
        assert_eq!(date_sure(1000, 1001 + FRAIS), 1000);
        assert_eq!(date_sure(5000, 1000), 0, "une horloge reculée");
        assert_eq!(nanos(UNIX_EPOCH + Duration::from_micros(3)), 3000);
    }

    #[test]
    fn a_folder_that_leaves_or_changes_says_nothing() {
        let b = Banc::new();
        std::fs::write(b.docs.join("n.md"), "n").unwrap();
        b.mesurer();
        assert_eq!(b.h.racines().unwrap(), ["", "/dossiers/Docs/"]);
        // En lecture seule : plus mesuré, et rien n'est « supprimé ».
        assert!(b.mesurer_avec(false, None, "").is_empty());
        assert_eq!(b.h.racines().unwrap(), [""]);
        assert!(b.mesurer().is_empty(), "revenu : une première mesure");
    }

    #[test]
    fn a_file_newly_ignored_is_forgotten() {
        let b = Banc::new();
        b.ecrire("a.log", "x");
        b.mesurer();
        b.ecrire(".gitignore", "*.log\n");
        assert_eq!(b.mesurer(), [t(".gitignore", Genre::Cree, 1, 0)]);
        assert_eq!(b.h.connu("a.log").unwrap(), None);
    }

    #[test]
    fn a_file_can_wait_for_the_next_measure() {
        let b = Banc::new();
        b.ecrire("a", "a\n");
        b.ecrire("s", "s\n");
        b.mesurer();
        b.ecrire("a", "b\n");
        std::fs::remove_file(b.travail.join("s")).unwrap();
        assert_eq!(
            b.mesurer_avec(true, None, "a"),
            [t("s", Genre::Supprime, 0, 1)]
        );
        let Lu::Fichier(f, _) = disque::lire(&b.travail, "a", 9).unwrap() else {
            panic!()
        };
        assert!(b.mesurer_avec(true, Some(f.date), "").is_empty());
        assert_eq!(
            b.mesurer_avec(true, Some(f.date + 1), ""),
            [t("a", Genre::Modifie, 1, 1)]
        );
        // Un fichier supprimé attend aussi.
        std::fs::remove_file(b.travail.join("a")).unwrap();
        assert!(b.mesurer_avec(true, None, "a").is_empty());
        assert_eq!(b.mesurer(), [t("a", Genre::Supprime, 0, 1)]);
    }

    #[test]
    fn a_first_measure_overtaken_still_knows_the_file_was_there() {
        let b = Banc::new();
        b.ecrire("a", "a\n");
        assert!(b.mesurer_avec(true, Some(0), "").is_empty());
        assert_eq!(b.mesurer(), [t("a", Genre::Modifie, 0, 0)]);
        // Après la première mesure, un fichier neuf attend sans être retenu.
        b.ecrire("b", "b\n");
        assert!(b.mesurer_avec(true, Some(0), "").is_empty());
        assert_eq!(b.mesurer(), [t("b", Genre::Cree, 1, 0)]);
    }

    #[test]
    fn a_big_file_is_noted_without_its_content() {
        let b = Banc::new();
        let garde = |chemin: &str| {
            let c = b.h.connu(chemin).unwrap().unwrap();
            b.h.garde(&c.empreinte).unwrap()
        };
        b.ecrire("texte-1", "a".repeat(MAX_TEXTE));
        b.ecrire("texte-2", "a".repeat(MAX_TEXTE + 1));
        b.ecrire("binaire-1", vec![0; MAX_OBJET as usize]);
        b.ecrire("binaire-2", vec![0; MAX_OBJET as usize + 1]);
        b.mesurer();
        assert!(garde("texte-1") && garde("binaire-1"));
        assert!(!garde("texte-2") && !garde("binaire-2"));
        b.ecrire("binaire-2", vec![1; MAX_OBJET as usize + 1]);
        b.ecrire("texte-2", "b".repeat(MAX_TEXTE + 1));
        assert_eq!(
            b.mesurer(),
            [
                t("binaire-2", Genre::Modifie, 0, 0),
                t("texte-2", Genre::Modifie, 0, 0)
            ]
        );
    }

    #[test]
    fn the_first_measure_keeps_the_small_files_first() {
        let mut b = Banc::new();
        // Des octets qui ne se compressent pas.
        let bruit = |n: usize| -> Vec<u8> {
            let mut x = 2_463_534_242u32;
            let mut suivant = || {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x as u8
            };
            (0..n).map(|_| suivant()).collect()
        };
        for (nom, n) in [("a", 3000), ("b", 200), ("c", 2000)] {
            b.ecrire(nom, bruit(n));
        }
        b.limite = 3000;
        b.mesurer();
        let garde = |nom: &str| {
            let c = b.h.connu(nom).unwrap().unwrap();
            b.h.garde(&c.empreinte).unwrap()
        };
        // 1500 octets pour la première mesure : le deuxième les dépasse.
        assert!(garde("b") && garde("c") && !garde("a"));
    }

    #[test]
    fn zero_keeps_nothing() {
        let mut b = Banc::new();
        b.ecrire("a", "a");
        b.mesurer();
        b.limite = 0;
        assert!(b.mesurer().is_empty());
        assert_eq!(b.h.connu("a").unwrap(), None);
        assert_eq!(b.h.place().unwrap(), 0);
    }

    #[test]
    fn a_truncated_walk_does_not_delete() {
        let b = Banc::new();
        b.ecrire("a", "a");
        b.mesurer();
        let fond = ["d"; 65].join("/");
        b.ecrire(&format!("{fond}/f"), "");
        std::fs::remove_file(b.travail.join("a")).unwrap();
        assert!(b.mesurer().is_empty());
        std::fs::remove_dir_all(b.travail.join("d")).unwrap();
        assert_eq!(b.mesurer(), [t("a", Genre::Supprime, 0, 1)]);
    }

    #[test]
    fn a_link_put_in_place_of_a_folder_leads_nowhere() {
        let b = Banc::new();
        b.ecrire("src/passwd", "à nous\n");
        b.mesurer();
        let dehors = tempfile::tempdir().unwrap();
        std::fs::write(dehors.path().join("passwd"), "secret\n").unwrap();
        std::fs::remove_dir_all(b.travail.join("src")).unwrap();
        std::os::unix::fs::symlink(dehors.path(), b.travail.join("src")).unwrap();
        assert_eq!(b.mesurer(), [t("src/passwd", Genre::Supprime, 0, 1)]);
        assert!(!b.h.garde(&empreinte(b"secret\n")).unwrap());
    }

    #[test]
    fn the_cutoff_is_read_for_each_file() {
        let b = Banc::new();
        let appels = Cell::new(0);
        b.ecrire("a", "a");
        b.ecrire("b", "b");
        let racines = Racines::nouvelles(&b.travail, &[]).unwrap();
        let regard = Regard {
            racines: &racines,
            limite: 1000,
            jusqua: &|| {
                appels.set(appels.get() + 1);
                None
            },
            laisser: &|_| false,
        };
        mesurer(&b.h, &regard).unwrap();
        assert_eq!(appels.get(), 2);
    }
}
