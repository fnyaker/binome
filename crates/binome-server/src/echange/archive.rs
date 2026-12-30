//! L'archive d'un projet exporté (un zip), lue comme une entrée non sûre :
//! rien ne sort du dossier préparé, aucun lien, aucune taille crue sur parole.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

use binome_langue::tr;
use serde_json::Value;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

/// Ce qu'une archive peut contenir.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Bornes {
    pub entrees: usize,
    /// Un fichier, décompressé.
    pub fichier: u64,
    /// Tout, décompressé.
    pub total: u64,
    /// Décompressé, au plus tant de fois la taille du fichier reçu…
    pub rapport: u64,
    /// … ou ceci, pour une petite archive.
    pub plancher: u64,
}

const MIO: u64 = 1 << 20;

pub(crate) const BORNES: Bornes = Bornes {
    entrees: 50_000,
    fichier: 512 * MIO,
    total: 3 * 1024 * MIO,
    rapport: 100,
    plancher: 200 * MIO,
};

/// Le fichier reçu lui-même.
pub(crate) const MAX_RECU: u64 = 2 * 1024 * MIO;

/// La fin d'un zip, avec de la marge : 22 octets, au plus 65 535 de
/// commentaire, et avant eux le renvoi d'un « zip64 ». Le lecteur ne cherche pas
/// plus haut.
const FIN: u64 = 131_072;

pub(crate) struct Archive<R> {
    zip: ZipArchive<R>,
    b: Bornes,
    /// Ce qui peut encore être décompressé.
    reste: u64,
}

fn illisible(e: impl std::fmt::Display) -> String {
    tr!("Ce fichier est abîmé, ou ce n'est pas un fichier de Binome ({e}).")
}

fn trop_gros() -> String {
    tr!("Ce fichier contient plus que ce que Binome accepte de décompresser : import refusé.")
        .into()
}

/// Un chemin de l'archive, seulement s'il reste dans son dossier.
pub(crate) fn chemin_sur(nom: &str) -> Option<PathBuf> {
    if nom.is_empty() || nom.contains(['\\', '\0']) || nom.chars().any(char::is_control) {
        return None;
    }
    let morceaux: Vec<&str> = nom.trim_end_matches('/').split('/').collect();
    let bon = morceaux.len() <= 64
        && morceaux
            .iter()
            .all(|m| !m.is_empty() && *m != "." && *m != ".." && m.len() <= 255);
    let chemin: PathBuf = morceaux.iter().collect();
    // Le même avis, par la bibliothèque standard.
    (bon && chemin
        .components()
        .all(|c| matches!(c, Component::Normal(_))))
    .then_some(chemin)
}

/// Combien d'entrées l'archive annonce, avant que quoi que ce soit ne les lise :
/// une liste démesurée remplirait la mémoire.
fn annoncees<R: Read + Seek>(source: &mut R) -> Result<usize, String> {
    let taille = source.seek(SeekFrom::End(0)).map_err(illisible)?;
    source
        .seek(SeekFrom::Start(taille.saturating_sub(FIN)))
        .map_err(illisible)?;
    let mut fin = Vec::new();
    source.take(FIN).read_to_end(&mut fin).map_err(illisible)?;
    source.rewind().map_err(illisible)?;
    // Une archive « zip64 » annonce son compte ailleurs : les nôtres n'en sont pas.
    if fin.windows(4).any(|w| w == b"PK\x06\x07") {
        return Err(trop_gros());
    }
    fin.windows(12)
        .filter(|w| w.starts_with(b"PK\x05\x06"))
        .map(|w| usize::from(u16::from_le_bytes([w[10], w[11]])))
        .max()
        .ok_or_else(|| illisible(tr!("sa fin manque")))
}

impl<R: Read + Seek> Archive<R> {
    pub fn ouvrir(source: R, b: Bornes) -> Result<Self, String> {
        let mut a = Self::parcourir(source, b)?;
        a.verifier_noms()?;
        Ok(a)
    }

    /// Sans regarder les noms de ses fichiers : seulement pour une archive dont
    /// rien n'est écrit sur le disque sous ces noms.
    pub fn parcourir(mut source: R, b: Bornes) -> Result<Self, String> {
        if annoncees(&mut source)? > b.entrees {
            return Err(trop_gros());
        }
        let taille = source.seek(SeekFrom::End(0)).map_err(illisible)?;
        source.rewind().map_err(illisible)?;
        let zip = ZipArchive::new(source).map_err(illisible)?;
        // Sa vraie liste, quoi qu'elle ait annoncé.
        if zip.len() > b.entrees {
            return Err(trop_gros());
        }
        let reste = b
            .total
            .min(b.plancher.max(taille.saturating_mul(b.rapport)));
        Ok(Self { zip, b, reste })
    }

    fn verifier_noms(&mut self) -> Result<(), String> {
        let mut vus = HashSet::new();
        for i in 0..self.zip.len() {
            let e = self.zip.by_index_raw(i).map_err(illisible)?;
            let nom = e.name().map_err(illisible)?.to_string();
            let genre = e.unix_mode().unwrap_or(0) & 0o170_000;
            // Ni lien, ni périphérique : un fichier ou un dossier.
            if ![0, 0o100_000, 0o040_000].contains(&genre) {
                return Err(tr!(
                    "« {nom} » est un lien ou un périphérique : import refusé."
                ));
            }
            let Some(chemin) = chemin_sur(&nom) else {
                return Err(tr!("Chemin interdit dans le fichier : « {nom} »."));
            };
            if !vus.insert(chemin) {
                return Err(tr!("« {nom} » y est deux fois : import refusé."));
            }
        }
        Ok(())
    }

    /// Les entrées dont le nom convient, dans l'ordre de leurs noms.
    pub fn choisir(&self, convient: impl Fn(&str) -> bool) -> Vec<usize> {
        let noms = self.zip.file_names().enumerate();
        let mut noms: Vec<_> = noms
            .filter_map(|(i, n)| Some((n.ok()?, i)))
            .filter(|(n, _)| convient(n))
            .collect();
        noms.sort_unstable();
        noms.into_iter().map(|(_, i)| i).collect()
    }

    /// Fait lire une entrée au fil de l'eau par `f`, dans ce qui reste permis.
    pub fn suivre(
        &mut self,
        i: usize,
        f: impl FnOnce(&mut dyn Read) -> Result<(), String>,
    ) -> Result<(), String> {
        let permis = self.b.fichier.min(self.reste);
        let mut entree = self.zip.by_index(i).map_err(illisible)?.take(permis + 1);
        let lue = f(&mut entree);
        if entree.limit() == 0 {
            return Err(trop_gros());
        }
        self.reste -= permis + 1 - entree.limit();
        lue
    }

    /// Décompresse une entrée, dans ce qui reste permis.
    fn copier(&mut self, i: usize, max: u64, vers: &mut impl Write) -> Result<(), String> {
        let entree = self.zip.by_index(i).map_err(illisible)?;
        let permis = max.min(self.b.fichier).min(self.reste);
        let lus = io::copy(&mut entree.take(permis + 1), vers).map_err(illisible)?;
        self.reste = match lus > permis {
            true => return Err(trop_gros()),
            false => self.reste - lus,
        };
        Ok(())
    }

    /// Une entrée en entier, si elle y est.
    pub fn octets(&mut self, nom: &str, max: u64) -> Result<Option<Vec<u8>>, String> {
        let Some(i) = self.zip.index_for_name(nom) else {
            return Ok(None);
        };
        let mut out = Vec::new();
        self.copier(i, max, &mut out)?;
        Ok(Some(out))
    }

    pub fn json(&mut self, nom: &str, max: u64) -> Result<Option<Value>, String> {
        match self.octets(nom, max)? {
            Some(o) => serde_json::from_slice(&o).map(Some).map_err(illisible),
            None => Ok(None),
        }
    }

    /// Les noms sous ce dossier, sans lui.
    pub fn sous(&self, dossier: &str) -> Vec<String> {
        self.zip
            .file_names()
            .filter_map(|n| n.ok()?.strip_prefix(dossier).map(String::from))
            .filter(|n| !n.is_empty() && !n.ends_with('/'))
            .collect()
    }

    /// Extrait ces fichiers de `dossier` dans `vers`, un dossier neuf. Seul le
    /// droit d'exécution est gardé.
    pub fn extraire(&mut self, dossier: &str, noms: &[String], vers: &Path) -> Result<(), String> {
        let ecrire = |e: io::Error| tr!("Écriture impossible : {e}.");
        for nom in noms {
            let entier = format!("{dossier}{nom}");
            let (Some(i), Some(chemin)) = (self.zip.index_for_name(&entier), chemin_sur(nom))
            else {
                return Err(illisible(entier));
            };
            let cible = vers.join(chemin);
            if let Some(parent) = cible.parent() {
                fs::create_dir_all(parent).map_err(ecrire)?;
            }
            // Jamais par-dessus un autre.
            let mut f = fs::File::create_new(&cible).map_err(ecrire)?;
            self.copier(i, u64::MAX, &mut f)?;
            let mode = self.zip.by_index_raw(i).ok().and_then(|e| e.unix_mode());
            if mode.unwrap_or(0) & 0o100 != 0 {
                use std::os::unix::fs::PermissionsExt;
                f.set_permissions(fs::Permissions::from_mode(0o755))
                    .map_err(ecrire)?;
            }
        }
        Ok(())
    }
}

/// Une archive qu'on écrit, dans les mêmes bornes : ce qui sort de Binome doit
/// pouvoir y revenir.
pub(crate) struct Ecriture<W: Write + Seek> {
    zip: ZipWriter<W>,
    b: Bornes,
    entrees: usize,
    total: u64,
}

impl<W: Write + Seek> Ecriture<W> {
    pub fn new(vers: W, b: Bornes) -> Self {
        Self {
            zip: ZipWriter::new(vers),
            b,
            entrees: 0,
            total: 0,
        }
    }

    pub fn ajouter(
        &mut self,
        nom: &str,
        source: impl Read,
        executable: bool,
    ) -> Result<(), String> {
        let panne = |e: &dyn std::fmt::Display| tr!("Export impossible : {e}.");
        let o =
            SimpleFileOptions::default().unix_permissions(if executable { 0o755 } else { 0o644 });
        self.zip.start_file(nom, o).map_err(|e| panne(&e))?;
        let lus =
            io::copy(&mut source.take(self.b.fichier + 1), &mut self.zip).map_err(|e| panne(&e))?;
        self.entrees += 1;
        self.total += lus;
        if lus > self.b.fichier || self.total > self.b.total || self.entrees > self.b.entrees {
            return Err(
                tr!("Ce projet est trop gros pour un seul fichier (3 Gio et 50 000 fichiers au plus, 512 Mio chacun) : exporte-le sans ses fichiers.")
                    .into(),
            );
        }
        Ok(())
    }

    pub fn json(&mut self, nom: &str, v: &Value) -> Result<(), String> {
        self.ajouter(nom, v.to_string().as_bytes(), false)
    }

    pub fn finir(self) -> Result<W, String> {
        self.zip
            .finish()
            .map_err(|e| tr!("Export impossible : {e}."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const PETITES: Bornes = Bornes {
        entrees: 3,
        fichier: 100,
        total: 150,
        rapport: 1,
        plancher: 150,
    };

    fn zip(entrees: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        for (nom, octets) in entrees {
            z.start_file(*nom, SimpleFileOptions::default()).unwrap();
            z.write_all(octets).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    fn ouvrir(octets: Vec<u8>, b: Bornes) -> Result<Archive<Cursor<Vec<u8>>>, String> {
        Archive::ouvrir(Cursor::new(octets), b)
    }

    fn refus(octets: Vec<u8>, b: Bornes) -> String {
        ouvrir(octets, b)
            .err()
            .expect("l'archive devait être refusée")
    }

    #[test]
    fn the_limits_are_those_told_to_the_human() {
        const GIO: u64 = 1_073_741_824;
        assert_eq!(MAX_RECU, 2 * GIO);
        assert_eq!((BORNES.fichier, BORNES.total), (GIO / 2, 3 * GIO));
        assert_eq!((BORNES.entrees, BORNES.plancher), (50_000, 209_715_200));
    }

    #[test]
    fn a_path_never_leaves_its_folder() {
        for bon in ["a", "a/b.txt", "é/..b", "dossier/"] {
            assert!(chemin_sur(bon).is_some(), "{bon}");
        }
        let profond = vec!["a"; 65].join("/");
        for mauvais in [
            "",
            "/etc/passwd",
            "../a",
            "a/../../b",
            "a//b",
            "./a",
            "a\\b",
            "a\0b",
            "a\nb",
            "/",
            &profond,
            &"n".repeat(256),
        ] {
            assert!(chemin_sur(mauvais).is_none(), "{mauvais}");
            if !mauvais.is_empty() {
                assert!(
                    refus(zip(&[(mauvais, b"x")]), BORNES).contains("interdit"),
                    "{mauvais}"
                );
            }
        }
        assert!(chemin_sur(&vec!["a"; 64].join("/")).is_some());
        assert!(chemin_sur(&"n".repeat(255)).is_some());
    }

    #[test]
    fn links_are_refused() {
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        z.add_symlink("fichiers/lien", "/etc/passwd", SimpleFileOptions::default())
            .unwrap();
        let e = refus(z.finish().unwrap().into_inner(), BORNES);
        assert!(e.contains("est un lien"), "{e}");
        // Un périphérique : le mode Unix est au bout de la fiche de l'entrée.
        let avec_mode = |mode: u32| {
            let mut z = zip(&[("fichiers/x", b"x")]);
            let fiche = z.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
            z.splice(fiche + 38..fiche + 42, (mode << 16).to_le_bytes());
            z
        };
        assert!(ouvrir(avec_mode(0o100_644), BORNES).is_ok());
        assert!(refus(avec_mode(0o020_644), BORNES).contains("périphérique"));
    }

    #[test]
    fn only_the_end_of_the_archive_counts_its_entries() {
        // Un vrai zip64 rangé dans le projet, loin de la fin, n'y change rien.
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        let brut = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        z.start_file("a", brut).unwrap();
        z.write_all(b"PK\x06\x07").unwrap();
        z.write_all(&[0; 131_072]).unwrap();
        assert!(ouvrir(z.finish().unwrap().into_inner(), BORNES).is_ok());
    }

    #[test]
    fn the_same_file_twice_is_refused() {
        // « a » et « a/ » donnent le même chemin.
        let e = refus(zip(&[("a", b"1"), ("a/", b"")]), BORNES);
        assert!(e.contains("deux fois"), "{e}");
    }

    #[test]
    fn what_is_not_an_archive_is_said() {
        for octets in [Vec::new(), b"bonjour".to_vec(), b"PK\x05\x06".to_vec()] {
            assert!(refus(octets, BORNES).contains("abîmé"));
        }
        let mut coupee = zip(&[("a", &[7; 50])]);
        coupee.drain(..20);
        assert!(refus(coupee, BORNES).contains("abîmé"));
    }

    #[test]
    fn too_many_entries_are_refused_before_reading_them() {
        let noms = [("a", &b""[..]), ("b", b""), ("c", b""), ("d", b"")];
        assert!(ouvrir(zip(&noms[..3]), PETITES).is_ok());
        assert_eq!(refus(zip(&noms), PETITES), trop_gros());
        assert!(trop_gros().ends_with("accepte de décompresser : import refusé."));
        // Un compte zip64 n'est même pas lu.
        let mut z = zip(&noms[..1]);
        let fin = z.len() - 22;
        z.splice(fin..fin, *b"PK\x06\x07");
        assert_eq!(refus(z, BORNES), trop_gros());
    }

    #[test]
    fn an_archive_cannot_hide_its_entries() {
        let z = zip(&[("a", b""), ("b", b""), ("c", b""), ("d", b"")]);
        let fin = z.len() - 22;
        let liste = z.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        // Un zip64 dont le renvoi est juste avant le plus long des commentaires.
        let mut cachee = z[..fin].to_vec();
        cachee.extend(b"PK\x06\x06");
        cachee.extend(44u64.to_le_bytes());
        cachee.extend([45, 0, 45, 0]);
        cachee.extend([0; 8]);
        for n in [4, 4, fin - liste, liste] {
            cachee.extend((n as u64).to_le_bytes());
        }
        cachee.extend(b"PK\x06\x07");
        cachee.extend([0; 4]);
        cachee.extend((fin as u64).to_le_bytes());
        cachee.extend(1u32.to_le_bytes());
        cachee.extend(b"PK\x05\x06");
        cachee.extend([0, 0, 0, 0, 1, 0, 1, 0]);
        cachee.extend([255; 8]);
        cachee.extend(u16::MAX.to_le_bytes());
        cachee.extend([0; 65_535]);
        let lue = ZipArchive::new(Cursor::new(cachee.clone())).unwrap();
        assert_eq!(lue.len(), 4, "elle s'ouvre bien ainsi");
        assert_eq!(refus(cachee, PETITES), trop_gros());

        // Une fausse fin, que le lecteur écarte pour la vraie, plus haut.
        let mut fausse = z;
        fausse.extend([0; 60_000]);
        fausse.extend(b"PK\x05\x06");
        fausse.extend([1, 0, 0, 0, 1, 0, 1, 0]);
        fausse.extend([0; 10]);
        let lue = ZipArchive::new(Cursor::new(fausse.clone())).unwrap();
        assert_eq!(lue.len(), 4);
        assert_eq!(refus(fausse, PETITES), trop_gros());
    }

    #[test]
    fn a_bomb_stops_at_the_limit() {
        // Un fichier trop gros, puis un total trop gros.
        let mut a = ouvrir(zip(&[("a", &[0; 101])]), PETITES).unwrap();
        assert_eq!(a.octets("a", 1000), Err(trop_gros()));
        let mut a = ouvrir(
            zip(&[("a", &[0; 100]), ("b", &[0; 50]), ("c", &[0; 1])]),
            PETITES,
        )
        .unwrap();
        assert_eq!(a.octets("a", 1000).unwrap().unwrap().len(), 100);
        assert_eq!(a.octets("b", 49), Err(trop_gros()));
        assert_eq!(a.octets("b", 50).unwrap().unwrap().len(), 50);
        assert_eq!(a.octets("c", 1000), Err(trop_gros()));
        // Le rapport : une petite archive ne gonfle pas au-delà du plancher.
        let serre = Bornes {
            plancher: 10,
            fichier: 1 << 20,
            total: 1 << 20,
            ..PETITES
        };
        let mut a = ouvrir(zip(&[("a", &[0; 100_000])]), serre).unwrap();
        assert_eq!(a.octets("a", 1 << 20), Err(trop_gros()));
    }

    #[test]
    fn an_entry_is_followed_within_the_limits() {
        let (cent, moitie) = ([b'a'; 100], [b'b'; 50]);
        let z = || zip(&[("z/b", &cent), ("a\nb", &moitie), ("c", b"x")]);
        // Un nom interdit ne gêne pas : rien ne sera écrit sous ce nom.
        assert!(refus(z(), BORNES).contains("interdit"));
        let mut a = Archive::parcourir(Cursor::new(z()), PETITES).unwrap();
        assert_eq!(a.choisir(|n| n != "c"), [1, 0]);
        let mut lire = |i: usize, combien: u64| {
            let mut lus = Vec::new();
            a.suivre(i, |r| {
                r.take(combien).read_to_end(&mut lus).unwrap();
                Ok(())
            })
            .map(|()| lus.len())
        };
        assert_eq!(lire(0, 1000), Ok(100));
        assert_eq!(lire(1, 10), Ok(10));
        assert_eq!(lire(1, 1000).unwrap_err(), trop_gros());
        assert_eq!(lire(2, 1000), Ok(1));
        assert_eq!(a.suivre(2, |_| Err("non".into())), Err("non".into()));
        assert_eq!(a.reste, PETITES.total - 100 - 10 - 1);
        let mut a = Archive::parcourir(Cursor::new(zip(&[("a", &[0; 101])])), PETITES).unwrap();
        let tout = |r: &mut dyn Read| r.read_to_end(&mut Vec::new()).map(drop).map_err(illisible);
        assert_eq!(a.suivre(0, tout), Err(trop_gros()));
        assert!(Archive::parcourir(Cursor::new(b"rien".to_vec()), BORNES).is_err());
    }

    #[test]
    fn files_come_out_in_their_folder() {
        let d = tempfile::tempdir().unwrap();
        let mut e = Ecriture::new(Cursor::new(Vec::new()), BORNES);
        e.ajouter("fichiers/a/b.txt", &b"bonjour"[..], false)
            .unwrap();
        e.ajouter("fichiers/go.sh", &b"#!"[..], true).unwrap();
        // Des dossiers, comme en écrivent d'autres outils : pas des fichiers.
        e.ajouter("fichiers/", &b""[..], false).unwrap();
        e.ajouter("fichiers/vide/", &b""[..], false).unwrap();
        e.json("binome.json", &serde_json::json!({ "version": 1 }))
            .unwrap();
        let mut a = ouvrir(e.finir().unwrap().into_inner(), BORNES).unwrap();
        assert_eq!(a.json("binome.json", 100).unwrap().unwrap()["version"], 1);
        assert_eq!(a.json("absent", 100).unwrap(), None);
        let mut noms = a.sous("fichiers/");
        noms.sort();
        assert_eq!(noms, ["a/b.txt", "go.sh"]);
        a.extraire("fichiers/", &noms, d.path()).unwrap();
        assert_eq!(fs::read(d.path().join("a/b.txt")).unwrap(), b"bonjour");
        use std::os::unix::fs::PermissionsExt;
        let mode = |n: &str| fs::metadata(d.path().join(n)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode("go.sh"), 0o755);
        assert_eq!(mode("a/b.txt") & 0o111, 0);
        // Rien n'est écrit par-dessus.
        assert!(
            a.extraire("fichiers/", &noms, d.path())
                .unwrap_err()
                .contains("Écriture")
        );
        assert!(a.extraire("fichiers/", &["zz".into()], d.path()).is_err());
    }

    #[test]
    fn an_export_keeps_to_the_limits_of_an_import() {
        let neuve = || Ecriture::new(Cursor::new(Vec::new()), PETITES);
        assert!(neuve().ajouter("a", &[0u8; 100][..], false).is_ok());
        assert!(
            neuve()
                .ajouter("a", &[0u8; 101][..], false)
                .unwrap_err()
                .contains("trop gros")
        );
        let mut e = neuve();
        e.ajouter("a", &[0u8; 100][..], false).unwrap();
        e.ajouter("b", &[0u8; 50][..], false).unwrap();
        assert!(e.ajouter("c", &[0u8; 1][..], false).is_err());
        let mut e = neuve();
        for nom in ["a", "b", "c"] {
            e.ajouter(nom, &b""[..], false).unwrap();
        }
        assert!(e.ajouter("d", &b""[..], false).is_err());
    }
}
