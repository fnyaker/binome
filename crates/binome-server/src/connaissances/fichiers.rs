//! Lire un fichier pour l'index : du texte, un PDF, un classeur, ou un
//! document déjà converti. Aucun lien n'est suivi, rien n'est converti.

use std::path::Path;

use binome_connaissances::decoupe::{self, Passage};
use binome_core::fichiers::{DEBUT_TEXTE, est_texte};
use binome_langue::texte;
use binome_store::coffre::Masque;

use super::pdf;
use crate::code::arbre::MAX_OUVERT;
use crate::code::contenu::{Voulu, Vue};
use crate::code::disque::{self, Lu, Ouvert};
use crate::documents;
use crate::room::Room;

// Pourquoi un fichier n'a pas de passage. L'index garde ces textes en français :
// `en_mots` les traduit là où ils se montrent.
pub(super) const SECRETS: &str = texte!("fichiers de secrets");
pub(super) const REGLAGE: &str = texte!("écartés par les réglages");
pub(super) const PLEIN: &str = texte!("index plein");
pub(super) const CONVERSATIONS_EN_TROP: &str =
    texte!("conversations importées trop anciennes pour la place");
const MEDIAS: &str = texte!("images, sons et vidéos");
const BINAIRES: &str = texte!("fichiers sans texte");
const GROS: &str = texte!("textes de plus de 1 Mio");
const GROS_PDF: &str = texte!("PDF de plus de 50 Mio");
const PDF_ILLISIBLE: &str = texte!("PDF illisibles");
const PDF_VIDE: &str = texte!("PDF sans texte (numérisés)");
const CLASSEUR: &str = texte!("classeurs illisibles");
const A_CONVERTIR: &str = texte!("documents jamais ouverts dans une carte Fichier");
pub(super) const ILLISIBLE: &str = texte!("fichiers illisibles");

/// Une raison d'écarter un fichier, dans la langue de Binome.
pub(super) fn en_mots(raison: &str) -> String {
    binome_langue::traduit(raison).unwrap_or(raison).to_string()
}

/// Ce qu'un fichier donne à l'index.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Lecture {
    Passages(Vec<Passage>),
    /// Rien à chercher dedans, et pourquoi.
    Ecarte(&'static str),
    /// Il n'est plus là, ou n'est plus un fichier.
    Absent,
}

/// Un fichier à lire.
pub(super) struct ALire<'a> {
    pub(super) racine: &'a Path,
    pub(super) relatif: &'a str,
    /// Tel que le projet l'écrit : `src/a.rs`, `/dossiers/Docs/a.md`.
    pub(super) chemin: &'a str,
}

pub(super) fn lire(room: &Room, f: &ALire, masque: &Masque, arret: &dyn Fn() -> bool) -> Lecture {
    match Vue::de(f.relatif, 0, b"") {
        Vue::Image | Vue::Audio | Vue::Video => Lecture::Ecarte(MEDIAS),
        Vue::Pdf => match disque::ouvrir(f.racine, f.relatif) {
            Ok(Ouvert::Fichier(_, s)) if s.st_size as u64 > pdf::MAX_PDF => {
                Lecture::Ecarte(GROS_PDF)
            }
            Ok(Ouvert::Fichier(pdf, _)) => pages(room, pdf, masque, arret),
            Ok(_) => Lecture::Absent,
            Err(_) => Lecture::Ecarte(ILLISIBLE),
        },
        Vue::Document => match documents::converti(room, f.chemin) {
            Some(pdf) => pages(room, pdf, masque, arret),
            None => Lecture::Ecarte(A_CONVERTIR),
        },
        Vue::Classeur => {
            let v = Voulu {
                chemin: f.chemin.into(),
                version: None,
                cote: Default::default(),
            };
            match room.chat().code().feuilles_en_texte(&v) {
                Ok(feuilles) => Lecture::Passages(classeur(&feuilles, masque)),
                Err(_) => Lecture::Ecarte(CLASSEUR),
            }
        }
        _ => texte(f, masque),
    }
}

fn texte(f: &ALire, masque: &Masque) -> Lecture {
    match disque::lire(f.racine, f.relatif, MAX_OUVERT) {
        Ok(Lu::Fichier(_, Some(octets))) => {
            if !est_texte(&octets[..octets.len().min(DEBUT_TEXTE)]) {
                return Lecture::Ecarte(BINAIRES);
            }
            let texte = masque.mask(&String::from_utf8_lossy(&octets));
            Lecture::Passages(decoupe::fichier(f.relatif, &texte))
        }
        Ok(Lu::Fichier(_, None)) => {
            // Une archive de 1 Gio n'est pas un « texte trop long ».
            let debut = disque::ouvrir(f.racine, f.relatif)
                .ok()
                .and_then(|o| match o {
                    Ouvert::Fichier(f, _) => {
                        use std::io::Read;
                        let mut d = Vec::new();
                        f.take(DEBUT_TEXTE as u64).read_to_end(&mut d).ok()?;
                        Some(d)
                    }
                    _ => None,
                });
            let texte = debut.is_some_and(|d| est_texte(&d));
            Lecture::Ecarte(if texte { GROS } else { BINAIRES })
        }
        Ok(_) => Lecture::Absent,
        Err(_) => Lecture::Ecarte(ILLISIBLE),
    }
}

fn pages(room: &Room, pdf: std::fs::File, masque: &Masque, arret: &dyn Fn() -> bool) -> Lecture {
    let Some(programme) = room.chat().programme() else {
        return Lecture::Ecarte(PDF_ILLISIBLE);
    };
    match pdf::pages(&programme, pdf, arret) {
        None => Lecture::Ecarte(PDF_ILLISIBLE),
        Some(pages) => {
            let pages: Vec<String> = pages.iter().map(|p| masque.mask(p)).collect();
            let passages = decoupe::pages(&pages);
            if passages.is_empty() {
                Lecture::Ecarte(PDF_VIDE)
            } else {
                Lecture::Passages(passages)
            }
        }
    }
}

fn classeur(feuilles: &[(String, String)], masque: &Masque) -> Vec<Passage> {
    let mut out = Vec::new();
    for (nom, texte) in feuilles {
        for mut p in decoupe::simple(&masque.mask(texte)) {
            p.titre = masque.mask(nom);
            out.push(p);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_without_translation_stays_as_it_was_kept() {
        assert_eq!(en_mots(PLEIN), "index plein");
        assert_eq!(en_mots("une raison d'avant"), "une raison d'avant");
    }

    #[test]
    fn a_workbook_is_read_sheet_by_sheet_without_its_secrets() {
        let masque = Masque::new(vec![("CLE".into(), "clé-secrète-123".into())]);
        let feuilles = [
            ("Budget", "loyer\t800"),
            ("Vide", ""),
            ("clé-secrète-123", "x clé-secrète-123"),
        ];
        let feuilles = feuilles.map(|(n, t)| (n.to_string(), t.to_string()));
        let lus = classeur(&feuilles, &masque);
        let lus: Vec<_> = lus.iter().map(|p| (&*p.titre, &*p.texte)).collect();
        assert_eq!(
            lus,
            [("Budget", "loyer\t800"), ("[secret CLE]", "x [secret CLE]")]
        );
    }
}
